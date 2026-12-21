from __future__ import annotations

from dataclasses import replace

from tests.e2e.common.core import TestCase, TestResult, TestRunDirectories, TestStatus
from tests.e2e.common.kata_runtime.local_inputs import MissingPrerequisite, load_machine
from tests.e2e.common.runner import TestingContextSingleton

from .config import VirtualContainerConfig
from .prerequisites import VirtualContainerPrerequisites
from .scenario import VirtualContainerScenario


class VirtualContainerCase(TestCase):
    kata_case = True
    case_id = "virtual_container"
    description = "Validate deployment contracts and run the reusable Kata V2 interface/data matrix"

    def __init__(self, directories: TestRunDirectories) -> None:
        self._directories = directories
        self._config = VirtualContainerConfig.from_environment(directories)

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        results: dict[str, TestResult] = {}
        acceptance = TestResult(TestStatus.COMPOSITE, "virtual-container V2 acceptance", results)
        prerequisites = VirtualContainerPrerequisites(self._config)
        release_problem = prerequisites.release_problem()
        if release_problem is not None:
            return release_problem

        try:
            with test_context.step("Check deployment contracts") as step:
                contracts = VirtualContainerScenario(self._config, test_context).run_contracts()
                results["contracts"] = step.details["contracts"] = contracts
            if contracts.effective_status() != TestStatus.PASSED:
                return acceptance
            if self._config.scope == "contracts":
                return TestResult(
                    TestStatus.SKIPPED,
                    "contracts passed; KVM runtime acceptance was not run",
                    results,
                )

            with test_context.step("Check deployment artifacts") as step:
                machine = load_machine(self._directories)
                machine.check_host()
                deployment = machine.prepare()
                backend = prerequisites.resolve_backend(deployment)
                config = replace(
                    self._config, ctr_runtime=deployment.runtime, image=deployment.workload_image,
                    image_archive=machine.inputs.workload_image_archive, search_path=machine.path,
                    hypervisor=machine.inputs.hypervisor,
                    collector_traces_file=machine.collector, cni_config=machine.cni,
                    network_namespace_helper=(
                        self._directories.repo / "deploy/virtual-container/host/cni-netns.sh"
                        if machine.cni else None
                    ),
                )
                results["artifact_manifest"] = step.details["artifact_manifest"] = TestResult(
                    TestStatus.PASSED, f"validated artifact {deployment.cache_key}"
                )

            scenario = VirtualContainerScenario(config, test_context, deployment)
            with test_context.step(f"Run the {backend.name} VM checks") as step:
                result = scenario.run_backend(backend)
                results[backend.name] = step.details[backend.name] = result
            if result.effective_status() == TestStatus.SKIPPED:
                return TestResult(TestStatus.SKIPPED, result.message, results)
        except MissingPrerequisite as error:
            return TestResult(TestStatus.SKIPPED, str(error), results)
        except Exception as error:
            results["failure"] = TestResult(TestStatus.FAILED, str(error) or type(error).__name__)
        return acceptance
