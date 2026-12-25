from __future__ import annotations

import os
from dataclasses import replace
from pathlib import Path

from tests.e2e.common.kata_runtime import DeploymentArtifacts
from tests.e2e.common.kata_runtime.backend import require_data_config
from tests.e2e.common.kata_runtime.process import SubprocessRunner
from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.kata_runtime.local_inputs import MissingPrerequisite, load_machine
from tests.e2e.common.runner import TestingContextSingleton

from .config import VirtualContainerXiaooConcurrencyConfig
from .scenario import DualKataXiaooScenario


class VirtualContainerXiaooConcurrencyCase(TestCase):
    kata_case = True
    skip_if_skipped = ('virtual_container',)
    case_id = 'virtual_container_xiaoo_concurrency'
    description = 'Run two overlapping xiaoO workloads in two independently managed Kata VMs'

    def __init__(self, directories: TestRunDirectories) -> None:
        self._directories = directories
        config = VirtualContainerXiaooConcurrencyConfig.from_environment(directories)
        self._config = config
        self._validator = (
            config.repo
            / "tests/e2e/regression/virtual_container/validate-runtime-config.py"
        )
        self._provider = (
            config.repo / "tests/e2e/common/llm-http-proxy/provider_proxy.py"
        )
        self._workload = Path(__file__).resolve().parent / "workload.sh"

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        try:
            machine = load_machine(self._directories, concurrency=True)
            if self._config.opencode_free_model and machine.inputs.backend != "stratovirt":
                raise ValueError("OpenCode free-model VSOCK smoke currently requires stratovirt")
            self._config = replace(
                self._config, backend=machine.inputs.backend, ctr_runtime=machine.inputs.runtime,
                image_archive=machine.inputs.workload_image_archive,
            )
            machine.check_host()
            deployment = machine.prepare()
        except MissingPrerequisite as error:
            return TestResult(TestStatus.SKIPPED, str(error))
        with test_context.step("Check concurrency deployment assets") as progress_step:
            problem = self._prerequisite_problem(deployment)
            if problem is not None:
                phase_result = problem
                progress_step.status = phase_result.effective_status()
                return phase_result
            runtime_config = deployment.data_config

        with test_context.step("Check the data profile and guest kernel") as progress_step:
            validation = SubprocessRunner(search_path=machine.path).run(
                [
                    str(self._validator),
                    "--backend",
                    self._config.backend,
                    "--require-kernel-config",
                    "--require-ebpf",
                    str(runtime_config),
                ],
                timeout=self._config.command_timeout_seconds,
            )
            test_context.output.command_output(validation.stdout, validation.stderr)
            if validation.returncode != 0:
                phase_result = TestResult(
                    TestStatus.FAILED,
                    "Kata data runtime configuration is invalid",
                )
                progress_step.status = phase_result.effective_status()
                return phase_result
        return DualKataXiaooScenario(
            self._config,
            test_context,
            deployment,
            search_path=machine.path,
        ).run()

    def _prerequisite_problem(self, deployment: DeploymentArtifacts) -> TestResult | None:
        runtime_config = deployment.data_config
        workload_bundle = deployment.workload_bundle
        xiaoo_binary = deployment.xiaoo
        if workload_bundle is None:
            return TestResult(TestStatus.FAILED, "deployment is missing workload-bundle")
        project_files = (
            self._provider,
            self._workload,
            self._validator,
            workload_bundle / "MANIFEST.sha256",
        )
        if self._config.opencode_free_model is not None:
            project_files += (
                self._config.repo
                / "deploy/virtual-container/host/connect_proxy.py",
                self._config.repo
                / "deploy/virtual-container/vsock-egress/guest-bridge.sh",
                self._config.repo
                / "deploy/virtual-container/vsock-egress/host-bridge.sh",
            )
        missing = [path for path in project_files if not path.is_file()]
        if runtime_config is None:
            missing.append(Path("<Kata data runtime configuration>"))
        elif not runtime_config.is_file():
            missing.append(runtime_config)
        if missing:
            return TestResult(
                TestStatus.FAILED,
                "required deployment artifact(s) missing: "
                + ", ".join(str(path) for path in missing),
            )
        if xiaoo_binary is None or not (
            xiaoo_binary.is_file() and os.access(xiaoo_binary, os.X_OK)
        ):
            return TestResult(
                TestStatus.FAILED,
                "external xiaoO prerequisite is unavailable: "
                f"{xiaoo_binary or '<not configured>'}",
            )

        assert runtime_config is not None
        try:
            require_data_config(runtime_config, self._config.backend)
        except RuntimeError as error:
            return TestResult(TestStatus.FAILED, str(error))
        return None
