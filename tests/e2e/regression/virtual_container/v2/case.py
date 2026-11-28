from __future__ import annotations

from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult, TestStatus
from tests.e2e.common.runner import TestingContextSingleton

from .config import VirtualContainerConfig
from .prerequisites import VirtualContainerPrerequisites
from .scenario import VirtualContainerScenario


class VirtualContainerCase(TestCase):
    case_id = 'virtual_container'
    description = 'Validate deployment contracts and run the reusable Kata V2 interface/data matrix'


    def __init__(self, directories: TestRunDirectories) -> None:
        config = VirtualContainerConfig.from_environment(directories)
        self._config = config

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        results: dict[str, TestResult] = {}
        skipped_backends: list[str] = []
        executed_backends = 0
        prerequisites = VirtualContainerPrerequisites(self._config)
        if self._config.scope != "contracts" and not prerequisites.kvm_available():
            return TestResult(
                TestStatus.SKIPPED,
                "readable/writable /dev/kvm is unavailable, so runtime acceptance "
                "was not run",
            )
        release_problem = prerequisites.release_problem()
        if release_problem is not None:
            return release_problem

        scenario = VirtualContainerScenario(self._config, test_context)
        try:
            with test_context.step("Check deployment and VM lifecycle contracts") as progress_step:
                results["contracts"] = scenario.run_contracts()
                progress_step.details['contracts'] = results['contracts']
                if results["contracts"].has_failure():
                    phase_result = TestResult(
                        TestStatus.COMPOSITE,
                        "virtual-container V2 acceptance",
                        results,
                    )
                    progress_step.status = phase_result.effective_status()
                    return phase_result
                if self._config.scope == "contracts":
                    phase_result = TestResult(
                        TestStatus.SKIPPED,
                        "contracts passed; KVM runtime acceptance was not run",
                        results,
                    )
                    progress_step.status = phase_result.effective_status()
                    return phase_result
            with test_context.step("Check deployment artifacts") as progress_step:
                deployment, deployment_problem = prerequisites.resolve_deployment()
                if deployment_problem is not None:
                    results["artifact_manifest"] = deployment_problem
                    phase_result = TestResult(
                        TestStatus.COMPOSITE,
                        "virtual-container V2 acceptance",
                        results,
                    )
                    progress_step.status = phase_result.effective_status()
                    return phase_result
                if deployment is None:
                    results["artifact_manifest"] = TestResult(
                        TestStatus.PASSED,
                        "deprecated mutable paths match the current release",
                    )
                    progress_step.details['artifact_manifest'] = results['artifact_manifest']
                    test_context.output.line('deprecated legacy paths in use; prepare a format 2 profile')
                else:
                    results["artifact_manifest"] = TestResult(
                        TestStatus.PASSED,
                        f"content-addressed cache hit {deployment.cache_key}",
                    )
                    progress_step.details['artifact_manifest'] = results['artifact_manifest']
                scenario = VirtualContainerScenario(
                    self._config,
                    test_context,
                    deployment,
                )

            with test_context.step("Resolve the selected VM backends") as progress_step:
                for name, backend in prerequisites.resolve_backends(
                    deployment
                ).items():
                    if backend.problem is not None:
                        results[name] = backend.problem
                        progress_step.details[name] = backend.problem
                        if backend.problem.status is TestStatus.SKIPPED:
                            skipped_backends.append(name)
                        continue
                    executed_backends += 1
                    results[name] = scenario.run_backend(backend)
                    progress_step.details[str(name)] = results[name]
        except Exception as error:
            results["failure"] = TestResult(TestStatus.FAILED, str(error))
        acceptance = TestResult(
            TestStatus.COMPOSITE,
            "virtual-container V2 acceptance",
            results,
        )
        if skipped_backends and executed_backends == 0 and not acceptance.has_failure():
            return TestResult(
                TestStatus.SKIPPED,
                "KVM runtime acceptance was not run for: "
                + ", ".join(skipped_backends),
                results,
            )
        return acceptance
