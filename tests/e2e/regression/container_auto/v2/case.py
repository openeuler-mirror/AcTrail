from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.docker import probe_docker_server
from tests.e2e.common.runner import TestingContextSingleton

from .config import ContainerAutoConfig
from .auto_scenario import ContainerAutoScenario

from .constants import CASE_CONSTANTS


class ContainerAutoCase(TestCase):
    case_id = 'container_auto'
    description = 'Verify Docker host-eBPF and seccomp-notify auto-selection'


    def __init__(self, directories: TestRunDirectories) -> None:
        config = ContainerAutoConfig.from_environment(directories)
        self._config = config
        self._case_dir = Path(__file__).resolve().parent
        self._scenario_path = self._case_dir / "auto_scenario.py"
        self._deployment_test_path = self._case_dir / "test_deployment.py"

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        with test_context.step("Check container deployment contracts") as progress_step:
            contract_problem = self._deployment_contract_problem()
            if contract_problem is not None:
                phase_result = contract_problem
                progress_step.status = phase_result.effective_status()
                return phase_result
            problem = self._prerequisite_problem()
            if problem is not None:
                phase_result = problem
                progress_step.status = phase_result.effective_status()
                return phase_result
        with test_context.step("Run the container permission matrix"):
            ContainerAutoScenario(self._config, test_context).run()
        return TestResult(
            TestStatus.PASSED,
            "container permission auto-selection matrix completed",
        )

    def _deployment_contract_problem(self) -> TestResult | None:
        if not self._deployment_test_path.is_file():
            return TestResult(
                TestStatus.FAILED,
                f"deployment contract is missing: {self._deployment_test_path}",
            )
        environment = os.environ.copy()
        environment["TMPDIR"] = str(self._config.work_dir)
        completed = subprocess.run(
            [sys.executable, str(self._deployment_test_path), "-q"],
            cwd=self._config.repo,
            env=environment,
            text=True,
            capture_output=True,
            timeout=CASE_CONSTANTS.deployment_contract_problem_timeout_seconds,
            check=False,
        )
        if completed.returncode == 0:
            return None
        diagnostic = (completed.stderr + completed.stdout).strip()
        return TestResult(
            TestStatus.FAILED,
            "container deployment contract failed: "
            + (diagnostic or f"exit={completed.returncode}"),
        )

    def _prerequisite_problem(self) -> TestResult | None:
        required = (
            self._config.bin_dir / "actraild",
            self._config.bin_dir / "actrailctl",
            self._config.bin_dir / "actrailviewer",
            self._config.bin_dir / "libactrail_tls_payload_probe_sync.so",
            self._scenario_path,
            self._case_dir / "Dockerfile",
            self._case_dir / "patch_config.toml",
            self._case_dir / "tls-only/patch_config.toml",
            self._case_dir / "seccomp/actrail-notify.json",
        )
        missing = [str(path) for path in required if not path.is_file()]
        if missing:
            return TestResult(
                TestStatus.FAILED,
                "required artifact(s) missing: " + ", ".join(missing),
            )
        if shutil.which("docker") is None:
            return TestResult(TestStatus.SKIPPED, "docker is unavailable")
        probe = probe_docker_server(None, CASE_CONSTANTS.docker_info_timeout_seconds)
        if probe.version is None:
            return TestResult(
                TestStatus.SKIPPED,
                f"Docker daemon is unavailable: {probe.diagnostic}",
            )
        return None
