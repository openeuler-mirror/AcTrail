from __future__ import annotations

import shutil
import tempfile
import time
import tomllib
from pathlib import Path

from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.docker import probe_docker_server
from tests.e2e.common.process import CommandResult, SubprocessRunner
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
        try:
            self._config.work_dir.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=self._config.work_dir) as directory:
                self._check_deployment(Path(directory).resolve())
        except (OSError, ValueError, RuntimeError) as error:
            return TestResult(
                TestStatus.FAILED,
                f"container deployment contract failed: {error}",
            )
        return None

    def _check_deployment(self, work: Path) -> None:
        repo = self._config.repo.resolve()
        deploy = repo / "deploy/container-auto"
        runner = SubprocessRunner()
        deadline = time.monotonic() + CASE_CONSTANTS.deployment_contract_problem_timeout_seconds

        def run(script: str, *args: str) -> CommandResult:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"deployment checks timed out before {script}")
            return runner.run(
                [str(deploy / script), *args],
                cwd=repo,
                environment={"TMPDIR": str(work)},
                timeout=remaining,
            )

        for option, value, message, expected_code in (
            ("--otel-attribute-mode", "full", "requires --otel-endpoint", 2),
            ("--otel-endpoint", "http://COLLECTOR_HOST:4318/v1/traces", "concrete Collector address", None),
            ("--distro", "fedora", "unsupported distro: fedora", 2),
        ):
            result = run("deploy.sh", option, value, "--print-plan")
            rejected = result.returncode != 0 if expected_code is None else result.returncode == expected_code
            if not rejected or message not in result.stderr:
                raise RuntimeError(
                    f"expected {option} {value} to fail with {message!r}, "
                    f"got exit {result.returncode}: {result.diagnostic}"
                )

        template = repo / "examples/plugins/builtin/otel-http/otel-http.config.toml"

        def render(output: Path, endpoint: str, mode: str) -> CommandResult:
            return run(
                "render-otel-http-config.sh",
                "--template", str(template),
                "--output", str(output),
                "--endpoint", endpoint,
                "--attribute-mode", mode,
            )

        for endpoint, mode, insecure in (
            ("http://127.0.0.1:4318/v1/traces", "metadata-only", True),
            ("https://collector.example:4318/v1/traces", "full", False),
        ):
            output = work / f"{mode}.toml"
            result = render(output, endpoint, mode)
            if result.returncode:
                raise RuntimeError(f"rendering {mode} failed: {result.diagnostic}")
            if output.stat().st_mode & 0o777 != 0o640:
                raise RuntimeError(f"{output.name} must have permissions 0640")
            with output.open("rb") as stream:
                config = tomllib.load(stream)
            if (
                config.get("endpoint") != endpoint
                or config.get("allow_insecure") is not insecure
                or config.get("attribute_mode") != mode
            ):
                raise RuntimeError(f"unexpected OTLP configuration in {output.name}")

        invalid = work / "invalid.toml"
        result = render(
            invalid, 'http://127.0.0.1:4318/v1/traces"\nqueue_capacity = 1', "metadata-only"
        )
        if result.returncode == 0 or invalid.exists():
            raise RuntimeError("renderer accepted an unsafe endpoint or wrote an output file")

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
