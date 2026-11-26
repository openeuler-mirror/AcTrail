from __future__ import annotations

from tests.e2e.common.core import TestRunDirectories, TestCase, TestResult
from tests.e2e.common.runner import TestingContextSingleton

from .config import AlertForwardingRegressionConfig
from .environment import AlertForwardingEnvironment
from .scenario import AlertForwardingScenario


class AlertForwardingCase(TestCase):
    case_id = 'alert_forwarding'
    description = 'Verify daemon auto-launch, subscriber fanout, and a real low-threshold stored-alert forwarding path'


    def __init__(self, directories: TestRunDirectories) -> None:
        config = AlertForwardingRegressionConfig.from_environment(directories)
        self._config = config
        self._environment: AlertForwardingEnvironment | None = None

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        with test_context.case("real alert forwarding path") as case:
            with case.step("Start the observation services"):
                self._environment = AlertForwardingEnvironment(
                    self._config,
                    test_context.output,
                )
                self._environment.prepare()
            results = AlertForwardingScenario(self._environment, test_context).run(case)
            case.result.details.update(results)
        return case.result

    def cleanup(self, test_context: TestingContextSingleton) -> TestResult | None:
        del test_context
        if self._environment is None:
            return None
        return self._environment.cleanup()
