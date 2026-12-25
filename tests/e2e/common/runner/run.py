from __future__ import annotations

import argparse
import os
import shutil
import signal
import threading
import tempfile
from time import monotonic
import traceback
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from pathlib import Path
from typing import TextIO

from ..core import (
    CaseProgressReporter,
    TestCase,
    TestRunDirectories,
    TestOutput,
    TestResult,
    TestStatus,
)
from .environment_probe import EnvironmentProbe
from .factory import TestCaseFactory
from .testing_context import TestingContextSingleton

from .constants import DEFAULTS
from ..core.constants import DEFAULTS as COMMON_DEFAULTS


class Tee:
    def __init__(self, *streams: TextIO):
        self._streams = streams

    def write(self, value: str) -> int:
        for stream in self._streams:
            stream.write(value)
        return len(value)

    def flush(self) -> None:
        for stream in self._streams:
            stream.flush()


DEFAULT_LOG_DIR = Path(
    os.environ.get("ACTRAIL_TEST_LOG_DIR", str(DEFAULTS.log_dir))
)
DEFAULT_WORK_ROOT = Path(
    os.environ.get("ACTRAIL_TEST_WORK_ROOT", str(DEFAULTS.work_root))
)
DEFAULT_LOCK_PATH = Path(
    os.environ.get(
        "ACTRAIL_TEST_LOCK_PATH",
        str(DEFAULTS.lock_path),
    )
)


def add_common_arguments(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "--bin-dir",
        type=Path,
        default=Path(os.environ.get("ACTRAIL_BIN_DIR", str(DEFAULTS.bin_dir))),
        help="directory containing release AcTrail binaries",
    )
    parser.add_argument(
        "--color",
        choices=("auto", "always", "never"),
        default=COMMON_DEFAULTS.color_mode,
        help="colored result symbols (default: auto)",
    )
    parser.add_argument(
        "--log-dir",
        type=Path,
        default=DEFAULT_LOG_DIR,
        help=f"directory for per-case logs (default: {DEFAULT_LOG_DIR})",
    )
    parser.add_argument(
        "--work-root",
        type=Path,
        default=DEFAULT_WORK_ROOT,
        help=f"root directory for isolated per-case state (default: {DEFAULT_WORK_ROOT})",
    )
    parser.add_argument(
        "--cleanup",
        action=argparse.BooleanOptionalAction,
        default=DEFAULTS.cleanup,
        help="run case cleanup hooks (default: enabled; use --no-cleanup to preserve state)",
    )
    parser.add_argument(
        "--lock-path",
        type=Path,
        default=DEFAULT_LOCK_PATH,
        help=(
            "global regression lock path "
            f"(default: {DEFAULT_LOCK_PATH}; env: ACTRAIL_TEST_LOCK_PATH)"
        ),
    )
    parser.add_argument(
        "--lock-timeout-seconds",
        type=float,
        default=os.environ.get("ACTRAIL_TEST_LOCK_TIMEOUT_SECONDS", str(DEFAULTS.lock_timeout_seconds)),
        help=(
            "maximum total wait for another regression thread or process "
            "(default: 900; env: ACTRAIL_TEST_LOCK_TIMEOUT_SECONDS)"
        ),
    )
    parser.add_argument(
        "--lock-poll-seconds",
        type=float,
        default=os.environ.get("ACTRAIL_TEST_LOCK_POLL_SECONDS", str(DEFAULTS.lock_poll_seconds)),
        help=(
            "regression lock polling interval "
            "(default: 1; env: ACTRAIL_TEST_LOCK_POLL_SECONDS)"
        ),
    )


def run_one(
    definition: type[TestCase],
    repo: Path,
    argv: list[str] | None = None,
) -> int:
    parser = argparse.ArgumentParser(description=definition.description)
    add_common_arguments(parser)
    arguments = parser.parse_args(argv)
    return run_selected(
        [definition],
        repo,
        arguments.bin_dir,
        arguments.color,
        arguments.log_dir,
        arguments.work_root,
        show_details=True,
        cleanup_cases=arguments.cleanup,
        lock_path=arguments.lock_path,
        lock_timeout_seconds=arguments.lock_timeout_seconds,
        lock_poll_seconds=arguments.lock_poll_seconds,
    )


@contextmanager
def _case_environment(values: dict[str, str] | None):
    if not values:
        yield
        return
    previous = os.environ.copy()
    try:
        os.environ.update(values)
        yield
    finally:
        for key in os.environ.keys() - previous.keys():
            del os.environ[key]
        os.environ.update(previous)


def run_selected(
    definitions: list[type[TestCase]],
    repo: Path,
    bin_dir: Path,
    color_mode: str,
    log_dir: Path,
    work_root: Path,
    *,
    show_details: bool,
    case_environment: dict[str, str] | None = None,
    cleanup_cases: bool = DEFAULTS.cleanup,
    fail_fast: bool = DEFAULTS.fail_fast,
    lock_path: Path = DEFAULT_LOCK_PATH,
    lock_timeout_seconds: float = DEFAULTS.lock_timeout_seconds,
    lock_poll_seconds: float = DEFAULTS.lock_poll_seconds,
) -> int:
    console = TestOutput(color_mode=color_mode)
    if os.geteuid() != 0:
        console.summary(
            "privilege check",
            TestResult(TestStatus.FAILED, "this eBPF E2E must run as root"),
        )
        return 1

    try:
        context = TestingContextSingleton(
            lock_path=lock_path,
            lock_timeout_seconds=lock_timeout_seconds,
            lock_poll_seconds=lock_poll_seconds,
            output=console,
        )
    except (OSError, TimeoutError, ValueError) as error:
        console.result(
            "regression_lock",
            TestResult(TestStatus.FAILED, str(error)),
        )
        return 1
    try:
        EnvironmentProbe(console, repo).print_summary()
    except Exception as error:
        console.line(f"environment_probe=failed: {error}")
    previous_sigterm = None
    if threading.current_thread() is threading.main_thread():
        previous_sigterm = signal.signal(signal.SIGTERM, _terminate)
    try:
        work_root = work_root.resolve()
        _validate_work_root(work_root, repo.resolve())
        created_roots = [path for path in (log_dir, work_root) if not path.exists()]
        log_dir.mkdir(parents=True, exist_ok=True)
        kata = [case for case in definitions if case.kata_case]
        kata_logs = None
        kata_bin = bin_dir
        try:
            if kata:
                from ..kata_runtime.release import build_release, record_revision

                kata_logs = Path(tempfile.mkdtemp(prefix="kata-", dir=log_dir.resolve()))
                console.line(f"kata_logs={kata_logs}")
                build_log = kata_logs / "release.log"
                commit = record_revision(repo, build_log)
            if not kata or len(kata) != len(definitions):
                if kata:
                    console.line("Mixed suite includes non-Kata cases: running scripts/install-release.sh")
                with _case_environment(case_environment):
                    context.prepare_release(repo)
            if kata:
                # A mixed suite's installer does not return Cargo artifact paths.
                # Resolve the selected Kata outputs outside the non-Kata profile.
                console.line(f"Building Kata release (log: {build_log})")
                kata_bin = build_release(repo, {case.case_id for case in kata}, build_log, commit)
                console.line(f"kata_bin_dir={kata_bin}")
        except (OSError, RuntimeError) as error:
            console.result("release", TestResult(TestStatus.FAILED, str(error)))
            if kata_logs is not None:
                try:
                    with (kata_logs / "release.log").open("a", encoding="utf-8") as log:
                        print(f"release failed: {error}", file=log)
                except OSError as log_error:
                    console.line(f"Cannot write {kata_logs / 'release.log'}: {log_error}")
            return 1
        failed = False
        completed_results: dict[str, TestResult] = {}
        for definition in definitions:
            case_started_at = monotonic()
            case_work_dir = None
            if show_details:
                console.heading(f"▶ {definition.case_id}")
            else:
                console.progress(definition.case_id)
            is_kata = definition.kata_case
            directory = kata_logs if is_kata else log_dir
            log_path = directory / f"{definition.case_id}.log"
            overrides = None if is_kata else case_environment
            with _case_environment(overrides), log_path.open("w", encoding="utf-8") as log:
                if is_kata:
                    log.write(f"source_commit={commit}\n")
                log.write(f"test: {definition.case_id}\n")
                log.write(f"description: {definition.description}\n")
                runtime_stream = Tee(log, console.stream) if show_details else log
                case_output = TestOutput(color_mode="never", stream=runtime_stream)
                log_output = TestOutput(color_mode="never", stream=log)
                progress_reporter = CaseProgressReporter(
                    console,
                    log_output,
                    detailed=show_details,
                )
                with context.output_scope(
                    case_output
                ), context.progress_scope(
                    progress_reporter
                ), redirect_stdout(
                    runtime_stream
                ), redirect_stderr(
                    runtime_stream
                ):
                    case: TestCase | None = None
                    result: TestResult | None = None
                    try:
                        try:
                            result = _dependency_skip_result(
                                definition,
                                completed_results,
                            )
                            if result is None:
                                work_root.mkdir(parents=True, exist_ok=True)
                                # Short names leave room for AF_UNIX sockets under the work directory.
                                case_work_dir = Path(tempfile.mkdtemp(prefix="case-", dir=work_root))
                                log.write(f"work_dir={case_work_dir}\n")
                                case = TestCaseFactory.create(
                                    definition.case_id,
                                    TestRunDirectories(
                                        repo, kata_bin if is_kata else bin_dir, case_work_dir
                                    ),
                                )
                                result = case.run(context)
                        except Exception as error:
                            traceback.print_exc(file=runtime_stream)
                            result = TestResult(TestStatus.FAILED, str(error))
                    finally:
                        if cleanup_cases and case is not None:
                            try:
                                with context.step("Clean up test resources") as cleanup_step:
                                    cleanup_result = case.cleanup(context)
                                    if cleanup_result is not None:
                                        cleanup_step.status = cleanup_result.effective_status()
                            except Exception as error:
                                traceback.print_exc(file=runtime_stream)
                                cleanup_result = TestResult(
                                    TestStatus.FAILED, str(error)
                                )
                            if (
                                result is not None
                                and cleanup_result is not None
                                and cleanup_result.has_failure()
                            ):
                                result = TestResult(
                                    TestStatus.COMPOSITE,
                                    result.message,
                                    {
                                        "test": result,
                                        "cleanup": cleanup_result,
                                    },
                                )
                        if cleanup_cases and case_work_dir is not None:
                            try:
                                shutil.rmtree(case_work_dir)
                            except Exception as error:
                                traceback.print_exc(file=runtime_stream)
                                if result is not None:
                                    result = TestResult(
                                        TestStatus.COMPOSITE,
                                        result.message,
                                        {
                                            "test": result,
                                            "workspace_cleanup": TestResult(
                                                TestStatus.FAILED,
                                                str(error),
                                            ),
                                        },
                                    )
                    if result is None:
                        raise RuntimeError(
                            f"test case returned no result: {definition.case_id}"
                        )
                # Include case construction, execution and resource cleanup;
                # every case is timed here, including those without CaseScope.
                result.duration_seconds = monotonic() - case_started_at
                TestOutput(color_mode="never", stream=log).result(
                    definition.case_id,
                    result,
                )
            if cleanup_cases and not is_kata:
                try:
                    if log_path.exists():
                        log_path.unlink()
                except Exception as error:
                    result = TestResult(
                        TestStatus.COMPOSITE,
                        result.message,
                        {
                            "test": result,
                            "log_cleanup": TestResult(
                                TestStatus.FAILED,
                                str(error),
                            ),
                        },
                        duration_seconds=result.duration_seconds,
                    )
            if show_details:
                console.result(definition.case_id, result)
            else:
                console.progress_result(result)
                if cleanup_cases and result.has_failure():
                    console.result(definition.case_id, result)
            case_failed = result.has_failure()
            completed_results[definition.case_id] = result
            failed = failed or case_failed
            if fail_fast and case_failed:
                break
        if cleanup_cases:
            for directory in created_roots:
                try:
                    directory.rmdir()
                except OSError:
                    pass
        return 1 if failed else 0
    finally:
        if previous_sigterm is not None:
            signal.signal(signal.SIGTERM, previous_sigterm)
        context.close()


def _terminate(signum, frame):
    raise SystemExit(128 + signum)


def _dependency_skip_result(
    definition: type[TestCase],
    completed_results: dict[str, TestResult],
) -> TestResult | None:
    skipped = [
        name
        for name in definition.skip_if_skipped
        if name in completed_results
        and completed_results[name].effective_status() is TestStatus.SKIPPED
    ]
    if not skipped:
        return None
    return TestResult(
        TestStatus.SKIPPED,
        "prerequisite case skipped: " + ", ".join(skipped),
    )


def _validate_work_root(work_root: Path, repo: Path) -> None:
    forbidden = {Path("/"), Path.home().resolve(), repo}
    if work_root in forbidden:
        raise RuntimeError(f"refusing unsafe test work root: {work_root}")
