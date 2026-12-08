from __future__ import annotations

import os
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.docker import probe_docker_server
from tests.e2e.common.runner import TestingContextSingleton

from .config import ContainerAgentXiaooConfig
from .llm_evidence import ContainerLlmEvidence
from .constants import CASE_CONSTANTS


class ContainerAgentXiaooCase(TestCase):
    case_id = 'container_agent_xiaoo'
    description = 'Run actraild in a nested PID namespace with two real Docker xiaoO agents'


    def __init__(self, directories: TestRunDirectories) -> None:
        config = ContainerAgentXiaooConfig.from_environment(directories)
        self._config = config
        self._runtime: Path | None = None
        case_dir = Path(__file__).resolve().parent
        self._script = case_dir / "nested_observer_scenario.py"
        self._inner_script = case_dir / "xiaoo_scenario.py"

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        with test_context.step("Check Docker, release binaries and XiaoO") as progress_step:
            artifact_error = self._artifact_error()
            if artifact_error is not None:
                phase_result = TestResult(TestStatus.FAILED, artifact_error)
                progress_step.status = phase_result.effective_status()
                return phase_result

            prerequisite_error = self._external_prerequisite_error()
            if prerequisite_error is not None:
                phase_result = TestResult(TestStatus.SKIPPED, prerequisite_error)
                progress_step.status = phase_result.effective_status()
                return phase_result

        assert self._config.xiaoo_bin is not None
        self._runtime = Path(
            tempfile.mkdtemp(prefix="actrail-nested-observer.", dir="/tmp")
        )
        test_context.output.command_output(f"nested_observer_runtime={self._runtime}\n", "")
        command = [
            sys.executable,
            str(self._script),
            "--bin-dir",
            str(self._config.bin_dir.resolve()),
            "--image",
            self._config.image,
            "--xiaoo-bin",
            str(self._config.xiaoo_bin.resolve()),
            "--runtime",
            str(self._runtime),
        ]
        if self._config.rebuild_image:
            command.append("--rebuild-image")
        with test_context.step("Run XiaoO in two containers") as progress_step:
            process = subprocess.Popen(
                command,
                cwd=self._config.repo,
                env=os.environ.copy(),
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                start_new_session=True,
            )
            try:
                stdout, stderr = process.communicate(
                    timeout=self._config.timeout_seconds
                )
            except subprocess.TimeoutExpired:
                stdout, stderr = self._terminate_process_group(process)
                test_context.output.command_output(stdout, stderr)
                phase_result = TestResult(
                    TestStatus.FAILED,
                    f"timed out after {self._config.timeout_seconds}s",
                )
                progress_step.status = phase_result.effective_status()
                return phase_result

            test_context.output.command_output(stdout, stderr)
            if process.returncode != 0:
                phase_result = TestResult(
                    TestStatus.FAILED,
                    "real xiaoO container E2E exited with status "
                    f"{process.returncode}:\n{self._failure_report(stderr)}",
                )
                progress_step.status = phase_result.effective_status()
                return phase_result
        with test_context.step("Check captured task bodies and request pairs") as progress_step:
            ContainerLlmEvidence(
                self._runtime / "scenario", self._config.bin_dir / "actrailviewer"
            ).require()
            phase_result = TestResult(
                TestStatus.PASSED,
                "real xiaoO multi-container acceptance completed",
            )
            progress_step.status = phase_result.effective_status()
            return phase_result

    def cleanup(self, test_context: TestingContextSingleton) -> None:
        if self._runtime is not None:
            shutil.rmtree(self._runtime)
            self._runtime = None

    def _artifact_error(self) -> str | None:
        required = (
            self._config.bin_dir / "actraild",
            self._config.bin_dir / "actrailctl",
            self._config.bin_dir / "actrailviewer",
            self._script,
            self._inner_script,
            Path(__file__).resolve().parent / "patch_config.toml",
        )
        missing = [str(path) for path in required if not path.is_file()]
        if missing:
            return "required artifact(s) missing: " + ", ".join(missing)
        return None

    def _failure_report(self, stderr: str) -> str:
        lines = stderr.rstrip().splitlines()
        diagnostic_lines = lines[-CASE_CONSTANTS.diagnostic_tail_lines:]
        diagnostic = "\n".join(diagnostic_lines)
        if len(diagnostic) > CASE_CONSTANTS.diagnostic_tail_characters:
            diagnostic = diagnostic[-CASE_CONSTANTS.diagnostic_tail_characters:]
        return diagnostic or "scenario produced no stderr diagnostics"

    def _external_prerequisite_error(self) -> str | None:
        missing_commands = [
            command
            for command in ("docker", "dockerd", "unshare", "bpftool", "ip")
            if shutil.which(command) is None
        ]
        if missing_commands:
            return (
                "external nested-container prerequisite is unavailable: "
                + ", ".join(missing_commands)
            )
        if self._config.xiaoo_bin is None:
            return (
                "real xiaoO executable is unavailable; set "
                "CONTAINER_AGENT_XIAOO_BINARY"
            )
        if not self._config.xiaoo_bin.is_file() or not os.access(
            self._config.xiaoo_bin,
            os.X_OK,
        ):
            return (
                "real xiaoO executable is unavailable: "
                f"{self._config.xiaoo_bin}"
            )
        probe = probe_docker_server(None, CASE_CONSTANTS.docker_info_timeout_seconds)
        if probe.version is None:
            return (
                "external container prerequisite is unavailable: Docker daemon: "
                + probe.diagnostic
            )
        return None

    def _terminate_process_group(
        self,
        process: subprocess.Popen[str],
    ) -> tuple[str, str]:
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            return process.communicate(
                timeout=self._config.cleanup_grace_seconds
            )
        except subprocess.TimeoutExpired:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            return process.communicate()
