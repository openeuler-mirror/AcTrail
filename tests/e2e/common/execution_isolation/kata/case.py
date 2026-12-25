"""Resolve isolation prerequisites and run the shared Kata scenario."""
from __future__ import annotations

from dataclasses import replace

from tests.e2e.common.kata_runtime.process import SubprocessRunner
from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.kata_runtime.local_inputs import MissingPrerequisite, load_machine
from tests.e2e.common.runner import TestingContextSingleton

from .config import KataExecutionIsolationConfig
from .prerequisites import KataExecutionIsolationPrerequisites
from .scenario.runtime import KataExecutionIsolationScenario


class KataExecutionIsolationCase(TestCase):
    kata_case = True
    config_type: type[KataExecutionIsolationConfig]

    def __init__(self, directories: TestRunDirectories) -> None:
        self._directories = directories
        self._config = self.config_type.from_environment(directories)
        self._validator = (
            directories.repo
            / "tests/e2e/regression/virtual_container/validate-runtime-config.py"
        )

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        try:
            machine = load_machine(self._directories, isolation_backend=self._config.BACKEND)
            self._config = replace(
                self._config, ctr_runtime=machine.inputs.runtime,
                image_archive=machine.inputs.workload_image_archive,
            )
            machine.check_host()
            problem = KataExecutionIsolationPrerequisites(self._config).check(machine.path)
            if problem is not None:
                return problem
            deployment = machine.prepare()
        except MissingPrerequisite as error:
            return TestResult(TestStatus.SKIPPED, str(error))
        context = test_context
        with context.case(f"{self._config.IDENTITY.DISPLAY} observation path") as case:
            with case.step("Validate the Kata deployment"):
                validation = SubprocessRunner(search_path=machine.path).run(
                    (str(self._validator), "--backend", self._config.BACKEND,
                     "--require-kernel-config", "--require-ebpf",
                     str(deployment.data_config)),
                    timeout=self._config.command_timeout_seconds,
                )
                context.output.command_output(validation.stdout, validation.stderr)
                if validation.returncode != 0:
                    raise AssertionError(f"{self._config.IDENTITY.DISPLAY} data config is invalid")
            KataExecutionIsolationScenario(self._config, deployment, search_path=machine.path).run(case)
        return case.result
