from __future__ import annotations

import json
import os
import shutil
import signal
import sqlite3
import subprocess
import time
from pathlib import Path
from typing import Callable

from tests.e2e.common.core import TestCase, TestRunDirectories, TestResult, TestStatus
from tests.e2e.common.runner import TestingContextSingleton
from tests.e2e.common.resource_storage_assertion import (
    assert_restart_storage, assert_workload_columns, profile_snapshot,
)
from tests.e2e.common.patch_builder import PatchBuilder
from tests.e2e.regression.resource_metrics_cgroup.cgroup_v1 import (
    ResourceMetricsCgroupV1Scenario,
)
from tests.e2e.regression.resource_storage_retention.case import ResourceStorageRetentionCase

from .constants import CASE_CONSTANTS
from .resource_api import assert_resource_api


PATCH_CONFIG = Path(__file__).with_name("patch_config.toml")


class ResourceMetricsCase(TestCase):
    """Release-binary acceptance for daemon-owned cgroup-v2 trace scopes."""

    def __init__(self, directories: TestRunDirectories, *, patch_configs: tuple[Path, ...]) -> None:
        self._directories = directories
        self._patch_configs = patch_configs
        self._unit = f"actrail-resource-metrics-v2-{os.getpid()}"
        self._service = f"{self._unit}.service"
        self._config = directories.work_dir / "actraild.conf"
        self._socket = directories.work_dir / "run/control.sock"
        self._pid_file = directories.work_dir / "run/actraild.pid"
        self._database = directories.work_dir / "data/actrail.sqlite"
        self._cgroup = Path("/sys/fs/cgroup/system.slice") / self._service
        self._v1: ResourceMetricsCgroupV1Scenario | None = None

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        # cgroup v1 hosts run the managed v1 scenarios instead.
        if not Path("/sys/fs/cgroup/cgroup.controllers").is_file():
            self._v1 = ResourceMetricsCgroupV1Scenario(self._directories)
            return self._v1.run(test_context)
        problem = self._prerequisite_problem()
        if problem is not None:
            return TestResult(TestStatus.SKIPPED, problem)
        results: dict[str, TestResult] = {}
        current = "setup"
        try:
            self._prepare_config()
            self._start_daemon()
            self._assert_hierarchy()
            for current, check in (
                ("exact", self._run_exact_case),
                ("restart", self._run_restart_case),
                ("timeout", self._run_timeout_case),
                ("lost", self._run_lost_scope_case),
                ("column_storage", lambda: assert_workload_columns(
                    self._config.parent / "actrail-resources.sqlite", 1, self._resource_samples(1),
                )),
                ("resource_api", lambda: assert_resource_api(
                    self._directories, self._config, {trace: self._resource_samples(trace) for trace in (1, 2)},
                )),
            ):
                with test_context.step({
                    'exact': 'Check resource sample accuracy',
                    'isolation': 'Check resource isolation between traces',
                    'restart': 'Check resource sampling after daemon restart',
                    'timeout': 'Check resource sampling timeout',
                    'lost': 'Check handling of a lost cgroup',
                    'column_storage': 'Check stored resource columns',
                    'resource_api': 'Check resource API results',
                }[current]) as progress_step:
                    results[current] = TestResult(TestStatus.PASSED, check())
                    progress_step.details[str(current)] = results[current]
            return TestResult(
                TestStatus.COMPOSITE, "cgroup-v2 resource metrics", results,
            )
        except Exception as error:
            results[current] = TestResult(TestStatus.FAILED, str(error))
            return TestResult(TestStatus.COMPOSITE, "cgroup-v2 resource metrics", results)
        finally:
            self._stop_units()

    def cleanup(self, test_context: TestingContextSingleton) -> TestResult | None:
        if self._v1 is not None:
            return self._v1.cleanup(test_context)
        del test_context
        self._stop_units()
        return None

    def _prerequisite_problem(self) -> str | None:
        if os.geteuid() != 0:
            return "resource_metrics_cgroup requires root for delegated cgroup setup"
        if not Path("/sys/fs/cgroup/cgroup.controllers").is_file():
            return "unified cgroup v2 is unavailable"
        if not Path("/run/systemd/system").is_dir():
            return "systemd is not the active service manager"
        missing = [
            name
            for name in ("systemctl", "systemd-run")
            if shutil.which(name) is None
        ]
        binaries = [
            self._binary("actraild"),
            self._binary("actrailctl"),
            self._binary("actrailviewer"),
            self._binary("actrailweb"),
        ]
        missing.extend(str(path) for path in binaries if not path.is_file())
        if missing:
            return (
                "missing required commands or release binaries: "
                + ", ".join(missing)
            )
        version = self._command(("systemd-run", "--version")).stdout.splitlines()[0]
        try:
            systemd_version = int(version.split()[1])
        except (IndexError, ValueError):
            return f"could not parse systemd version: {version!r}"
        if systemd_version < CASE_CONSTANTS.minimum_systemd_version:
            return "systemd DelegateSubgroup support requires systemd 254 or newer"
        return None

    def _prepare_config(self) -> None:
        for directory in ("run", "data", "log", "export", "plugins"):
            (self._directories.work_dir / directory).mkdir(parents=True, exist_ok=True)
        patch = self._directories.work_dir / "operator.patch.toml"
        PatchBuilder().with_values(self._operator_values()).build().save(patch)
        self._command(
            (
                str(self._binary("actrailctl")),
                "--config",
                str(self._config),
                "init",
                "--force",
                "--patch",
                str(patch),
                *(argument for path in self._patch_configs for argument in ("--patch", str(path))),
            )
        )

    def _operator_values(self) -> dict[str, object]:
        work = self._directories.work_dir
        return {
            "control": {
                "socket_path": str(self._socket),
                "pid_file": str(self._pid_file),
                "log_path": str(work / "log/actraild.log"),
            },
            "storage": {"sqlite": {"path": str(self._database)}},
            "export": {"snapshot": {"directory": str(work / "export")}},
            "plugins": {"discovery": {"directory": [str(work / "plugins")]}},
            "payload": {"tls": {"sync_event_socket_path": str(work / "run/tls-sync.sock")}},
            "resource_profiling": {"collection": {"workload": {"cgroup": {"v2": {
                "managed": {"root": str(self._cgroup)},
            }}}}},
        }

    def _start_daemon(self) -> None:
        self._command(
            (
                "systemd-run",
                f"--unit={self._unit}",
                "--property=Delegate=yes",
                "--property=DelegateSubgroup=daemon",
                "--property=Type=exec",
                "--property=KillMode=process",
                "--property=Restart=on-failure",
                f"--property=RestartSec={CASE_CONSTANTS.service_restart_milliseconds}ms",
                f"--property=WorkingDirectory={self._directories.repo}",
                str(self._binary("actraild")),
                "--config",
                str(self._config),
                "run",
            )
        )
        self._wait_until(
            lambda: self._service_pid() > 0 and self._doctor_ok(),
            "daemon did not become ready",
        )

    def _assert_hierarchy(self) -> None:
        daemon_pid = self._service_pid()
        membership = Path(f"/proc/{daemon_pid}/cgroup").read_text(encoding="utf-8")
        if not membership.rstrip().endswith(f"/{self._service}/daemon"):
            raise AssertionError(f"daemon is not in delegated leaf: {membership!r}")
        root_processes = (self._cgroup / "cgroup.procs").read_text(encoding="utf-8")
        traces_processes = (self._cgroup / "traces/cgroup.procs").read_text(
            encoding="utf-8"
        )
        if root_processes.strip() or traces_processes.strip():
            raise AssertionError("managed hierarchy contains an internal-node process")

    def _run_exact_case(self) -> str:
        process = self._launch_process("exact", child_seconds=CASE_CONSTANTS.run_exact_case_child_seconds, parent_seconds=CASE_CONSTANTS.run_exact_case_parent_seconds)
        self._wait_until(lambda: (self._directories.work_dir / "child-cgroup-exact").exists(),
                         "exact workload did not start")
        scope = self._trace_scope_path(1)
        (scope / "workload/nested/leaf").mkdir(parents=True)
        process.communicate(timeout=CASE_CONSTANTS.run_exact_case_timeout)
        if process.returncode != 0:
            raise AssertionError("exact workload launch failed")
        self._wait_for_trace(1, "finalized")
        self._wait_until(lambda: not scope.exists(), "nested empty cgroup cleanup did not finish")
        payloads = self._resource_payloads(1)
        self._assert_launch_membership("exact")
        self._assert_final(payloads, coverage="exact")
        peak = max(payload["memory_peak_bytes"] or 0 for payload in payloads)
        if peak < CASE_CONSTANTS.minimum_peak_bytes:
            raise AssertionError(f"kernel memory peak was unexpectedly low: {peak}")
        if max(payload["pids_peak"] or 0 for payload in payloads) < 2:
            raise AssertionError("kernel pids.peak did not observe the descendant")
        alerted_rss = [
            payload
            for payload in payloads
            if (payload["process_rss_sum_kb"] or 0) >= 1
            and payload["metadata"].get("alert") == "true"
        ]
        if not alerted_rss:
            raise AssertionError("configured RSS alert did not fire for cgroup samples")
        return f"events={len(payloads)},peak={peak}"

    def _run_restart_case(self) -> str:
        process = self._launch_process("restart", child_seconds=CASE_CONSTANTS.run_restart_case_child_seconds, parent_seconds=CASE_CONSTANTS.run_restart_case_parent_seconds)
        self._wait_until(
            lambda: (self._directories.work_dir / "child-cgroup-restart").is_file(),
            "restart workload did not start",
        )
        self._wait_until(
            lambda: self._event_count(2) > 0,
            "initial sample was not stored",
        )
        before = self._event_count(2)
        database = self._config.parent / "actrail-resources.sqlite"
        before_profile = profile_snapshot(database, 2)
        before_samples = self._resource_samples(2)
        # Simulate a crash after trace-1's atomic final-event/scope commit but
        # before its separate trace terminal-state write.
        with sqlite3.connect(self._database) as connection:
            connection.execute(
                "UPDATE traces SET lifecycle_state = 'draining', completed_at = NULL "
                "WHERE trace_id = 1"
            )
        orphan = self._cgroup / "traces/trace-999-00000000000000000000000000000000"
        (orphan / "workload").mkdir(parents=True)
        previous_pid = self._service_pid()
        os.kill(previous_pid, signal.SIGKILL)
        self._wait_until(
            lambda: self._service_pid() not in (0, previous_pid) and self._doctor_ok(),
            "daemon did not restart after SIGKILL",
        )
        self._wait_until(
            lambda: self._event_count(2) > before,
            "sampling did not resume",
        )
        self._wait_until(
            lambda: self._trace_state(1) == ("completed", "finalized"),
            "persisted final barrier did not repair the trace state",
        )
        self._wait_until(
            lambda: not orphan.exists(),
            "empty startup orphan was not removed",
        )
        process.communicate(timeout=CASE_CONSTANTS.run_restart_case_timeout)
        self._wait_for_trace(2, "finalized")
        samples = self._resource_samples(2)
        payloads = [sample["payload"] for sample in samples]
        self._assert_launch_membership("restart")
        self._assert_final(payloads, coverage="exact")
        storage = assert_restart_storage(database, 2, before_profile, before_samples, samples)
        return f"events={len(payloads)},restarted_pid={self._service_pid()}; {storage}"

    def _run_timeout_case(self) -> str:
        self._launch("timeout", child_seconds=CASE_CONSTANTS.run_timeout_case_child_seconds, parent_seconds=CASE_CONSTANTS.run_timeout_case_parent_seconds)
        child_pid = int(
            (self._directories.work_dir / "child-pid-timeout").read_text(encoding="utf-8")
        )
        self._wait_for_trace(3, "orphaned")
        if not Path(f"/proc/{child_pid}").exists():
            raise AssertionError("finalization timeout killed the descendant")
        payloads = self._resource_payloads(3)
        self._assert_final(payloads, coverage="partial", timed_out=True)
        self._wait_until(
            lambda: (self._directories.work_dir / "child-done-timeout").is_file(),
            "timeout descendant did not finish naturally",
            timeout=CASE_CONSTANTS.run_timeout_case_timeout,
        )
        self._wait_until(
            lambda: not self._trace_scope_path(3).exists(),
            "empty timed-out scope was not cleaned",
        )
        return f"events={len(payloads)},descendant={child_pid}"

    def _run_lost_scope_case(self) -> str:
        process = self._launch_process("lost", child_seconds=CASE_CONSTANTS.run_lost_scope_case_child_seconds, parent_seconds=CASE_CONSTANTS.run_lost_scope_case_parent_seconds)
        self._wait_until(lambda: self._event_count(4) > 0, "lost-scope workload did not sample")
        old_pid = self._service_pid()
        os.kill(old_pid, signal.SIGSTOP)
        try:
            self._wait_until(lambda: (self._directories.work_dir / "child-done-lost").exists(),
                             "lost-scope workload did not exit")
            scope = self._trace_scope_path(4)
            # This is the exact disposable scope created by this acceptance run.
            # Remove it while the daemon is stopped to emulate external removal.
            (scope / "workload").rmdir()
            scope.rmdir()
        finally:
            os.kill(old_pid, signal.SIGKILL)
        self._wait_until(lambda: self._service_pid() not in (0, old_pid) and self._doctor_ok(),
                         "daemon did not recover from lost scope")
        process.communicate(timeout=CASE_CONSTANTS.run_lost_scope_case_timeout)
        self._wait_for_trace(4, "orphaned")
        payloads = self._resource_payloads(4)
        self._assert_final(payloads, coverage="partial")
        final = next(p for p in payloads if p["sample_kind"] == "final")
        if "recovery_scope_error" not in final["metadata"]:
            raise AssertionError("lost-scope final sample has no recovery diagnostic")
        with sqlite3.connect(self._database) as connection:
            health = connection.execute("SELECT health FROM traces WHERE trace_id=4").fetchone()
        if health != ("degraded",):
            raise AssertionError(f"lost scope did not degrade the trace: {health}")
        # New live events after startup must not reuse recovery event IDs.
        self._launch("after-lost", child_seconds=CASE_CONSTANTS.recovery_child_seconds, parent_seconds=CASE_CONSTANTS.recovery_parent_seconds)
        self._wait_for_trace(5, "finalized")
        self._assert_final(self._resource_payloads(5), coverage="exact")
        return f"events={len(payloads)},post_recovery_trace=5"

    def _launch(self, suffix: str, child_seconds: float, parent_seconds: float) -> None:
        completed = self._launch_process(suffix, child_seconds, parent_seconds)
        completed.communicate(timeout=CASE_CONSTANTS.launch_timeout)
        if completed.returncode != 0:
            raise RuntimeError(f"launch {suffix} failed rc={completed.returncode}")

    def _launch_process(
        self, suffix: str, child_seconds: float, parent_seconds: float
    ) -> subprocess.Popen[str]:
        return subprocess.Popen(
            (
                str(self._binary("actrailctl")),
                "launch",
                "--config",
                str(self._config),
                "--name",
                f"resource-cgroup-{suffix}",
                "--host-ebpf",
                "disabled",
                "--seccomp-notify",
                "disabled",
                "--",
                shutil.which("python3") or "python3",
                str(Path(__file__).with_name("workload.py")),
                str(self._directories.work_dir),
                suffix,
                str(child_seconds),
                str(parent_seconds),
            ),
            cwd=self._directories.repo,
            text=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

    def _assert_launch_membership(self, suffix: str) -> None:
        parent = (self._directories.work_dir / f"parent-cgroup-{suffix}").read_text(
            encoding="utf-8"
        )
        child = (self._directories.work_dir / f"child-cgroup-{suffix}").read_text(
            encoding="utf-8"
        )
        if parent != child or "/traces/trace-" not in parent or not parent.endswith(
            "/workload"
        ):
            raise AssertionError(
                "launch was not admitted before exec: "
                f"parent={parent!r}, child={child!r}"
            )

    @staticmethod
    def _assert_final(
        payloads: list[dict[str, object]],
        *,
        coverage: str,
        timed_out: bool = CASE_CONSTANTS.assert_final_timed_out,
    ) -> None:
        finals = [payload for payload in payloads if payload["sample_kind"] == "final"]
        if len(finals) != 1:
            raise AssertionError(
                f"expected exactly one final sample, got {len(finals)}"
            )
        final = finals[0]
        if final["accounting_method"] != "cgroup_v2":
            raise AssertionError(f"unexpected accounting method: {final!r}")
        if final["accounting_coverage"] != coverage:
            raise AssertionError(f"unexpected accounting coverage: {final!r}")
        metadata = final["metadata"]
        if timed_out and metadata.get("finalization_timeout") != "true":
            raise AssertionError(f"timeout marker is absent: {final!r}")

    def _wait_for_trace(self, trace_id: int, scope_state: str) -> None:
        expected_states = {("completed", scope_state), ("exited", scope_state)}
        self._wait_until(
            lambda: self._trace_state(trace_id) in expected_states,
            f"trace-{trace_id} did not reach completed or exited with scope {scope_state}",
            timeout=CASE_CONSTANTS.wait_for_trace_timeout,
        )

    def _trace_state(self, trace_id: int) -> tuple[str, str] | None:
        if not self._database.is_file():
            return None
        with sqlite3.connect(self._database) as connection:
            row = connection.execute(
                "SELECT traces.lifecycle_state, trace_resource_scopes.lifecycle_state "
                "FROM traces JOIN trace_resource_scopes USING(trace_id) "
                "WHERE trace_id = ?",
                (trace_id,),
            ).fetchone()
        return None if row is None else (str(row[0]), str(row[1]))

    def _trace_scope_path(self, trace_id: int) -> Path:
        with sqlite3.connect(self._database) as connection:
            row = connection.execute(
                "SELECT relative_path FROM trace_resource_scopes WHERE trace_id = ?",
                (trace_id,),
            ).fetchone()
        if row is None:
            raise AssertionError(f"trace-{trace_id} resource scope is missing")
        return self._cgroup / str(row[0])

    def _event_count(self, trace_id: int) -> int:
        database = self._config.parent / "actrail-resources.sqlite"
        if not database.is_file():
            return 0
        with sqlite3.connect(database) as connection:
            row = connection.execute(
                "SELECT COUNT(*) FROM resource_workload_samples WHERE trace_id = ?",
                (trace_id,),
            ).fetchone()
        return int(row[0]) if row is not None else 0

    def _resource_payloads(self, trace_id: int) -> list[dict[str, object]]:
        return [sample["payload"] for sample in self._resource_samples(trace_id)]

    def _resource_samples(self, trace_id: int) -> list[dict[str, object]]:
        result = self._command(
            (
                str(self._binary("actrailviewer")),
                "--config", str(self._config),
                "--output-format", "json",
                "workload-resources", "--trace-id", f"trace-{trace_id}",
                "--limit", str(CASE_CONSTANTS.limit),
            )
        )
        return json.loads(result.stdout)

    def _doctor_ok(self) -> bool:
        result = subprocess.run(
            (
                str(self._binary("actrailctl")),
                "doctor",
                "--config",
                str(self._config),
            ),
            cwd=self._directories.repo,
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        return result.returncode == 0

    def _service_pid(self) -> int:
        result = subprocess.run(
            ("systemctl", "show", "--property=MainPID", "--value", self._service),
            check=False,
            capture_output=True,
            text=True,
        )
        try:
            return int(result.stdout.strip())
        except ValueError:
            return 0

    def _stop_units(self) -> None:
        subprocess.run(
            ("systemctl", "stop", self._service),
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        subprocess.run(
            ("systemctl", "reset-failed", self._service),
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

    def _binary(self, name: str) -> Path:
        directory = self._directories.bin_dir
        if not directory.is_absolute():
            directory = self._directories.repo / directory
        return directory / name

    def _command(self, command: tuple[str, ...]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            command,
            cwd=self._directories.repo,
            check=True,
            capture_output=True,
            text=True,
            timeout=CASE_CONSTANTS.command_timeout,
        )

    @staticmethod
    def _wait_until(
        condition: Callable[[], bool],
        message: str,
        *,
        timeout: float = CASE_CONSTANTS.wait_until_timeout,
    ) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if condition():
                return
            time.sleep(CASE_CONSTANTS.wait_until_poll_seconds)
        raise TimeoutError(message)


class ResourceMetricsCgroupCase(ResourceMetricsCase):
    case_id = 'resource_metrics_cgroup'
    description = 'Validate release-binary exact, timeout, and restart cgroup-v2 resource accounting, or managed cgroup-v1 scopes on v1 hosts, plus resource SQLite retention'


    def __init__(self, directories: TestRunDirectories) -> None:
        super().__init__(directories, patch_configs=(PATCH_CONFIG,))

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        result = super().run(test_context)
        if result.effective_status() is not TestStatus.PASSED:
            return result
        directories = TestRunDirectories(
            repo=self._directories.repo,
            bin_dir=self._directories.bin_dir,
            work_dir=self._directories.work_dir / "retention",
        )
        with test_context.step("Check resource data retention") as progress_step:
            result.details["retention"] = ResourceStorageRetentionCase(directories).run(test_context)
            progress_step.status = result.details["retention"].effective_status()
            return result
