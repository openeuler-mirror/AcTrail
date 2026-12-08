from __future__ import annotations

import time
from typing import Any

from tests.e2e.common.core import TestRunDirectories, TestResult, TestStatus
from tests.e2e.common.runner import TestingContextSingleton
from tests.e2e.common.testing_env import AgentBinaryDiscovery
from tests.e2e.common.llm_trajectory.assertion import (
    ProductAssertionFailure,
    ScenarioPreconditionFailure,
)
from tests.e2e.common.llm_trajectory.case import TrajectoryCaseSupport
from tests.e2e.common.llm_trajectory.environment import (
    TrajectoryTestEnvironment,
)

from .assertion import ProjectSubagentEvidence, ProjectSubagentTrajectoryAssertion
from .agent import ProjectSubagentAgent
from .config import ProjectSubagentTrajectoryConfig
from .scenario import ProjectSubagentTrajectoryScenario
from .web.assertion import PersistedTrajectoryWebAssertion


class ProjectSubagentTrajectoryCase(TrajectoryCaseSupport):
    case_id = 'project_subagent_trajectory'
    description = 'Verify sorting-subagent LLM projection and trajectory graph API'


    _TRAJECTORY_ID = "llm.request.trajectory_id"

    def __init__(self, directories: TestRunDirectories) -> None:
        config = ProjectSubagentTrajectoryConfig.from_environment(directories)
        super().__init__(directories)
        self._config = config

    def run(self, test_context: TestingContextSingleton) -> TestResult:
        results: dict[str, TestResult] = {}
        try:
            discovery = AgentBinaryDiscovery(self._config.repo)
            agent = self._select_agent(test_context, discovery)
            if agent is None:
                return TestResult(
                    TestStatus.SKIPPED,
                    "no available real subagent-capable agent in "
                    + "/".join(
                        ProjectSubagentAgent.candidates(self._config.agent_binary)
                    ),
                )

            with test_context.step("Start the observation services") as progress_step:
                self._environment = TrajectoryTestEnvironment(
                    self._config,
                    test_context.output,
                )
                self._environment.prepare()
                self._environment.configure_buffered_export(
                    {"llm.request", "llm.response"}
                )
                results["infrastructure"] = TestResult(
                    TestStatus.PASSED,
                    "daemon and complete request/response export are ready",
                )
                progress_step.details['infrastructure'] = results['infrastructure']

                scenario = ProjectSubagentTrajectoryScenario(
                    self._environment.runtime,
                    agent,
                    self._config.work_dir / "sorting-workspace",
                    self._config.launch_timeout_seconds,
                    self._config.trace_random_bytes,
                )
            with test_context.step("Run the sorting and benchmark task with subagents") as progress_step:
                scenario.run()
                trace_id = self._wait_for_trace_id(scenario.trace_name)
                self._wait_for_terminal_trace(trace_id)
                results["agent-run"] = TestResult(
                    TestStatus.PASSED,
                    f"trace-{trace_id} completed the delegated run",
                )
                progress_step.details['agent-run'] = results['agent-run']

                assertion = ProjectSubagentTrajectoryAssertion(
                    self._environment,
                    trace_id,
                )
            with test_context.step("Check delegation and model call relationships") as progress_step:
                evidence = self._wait_for_scenario(assertion, trace_id)
                trajectory_ids = assertion.require_trajectories(evidence)
                results["semantic-projection"] = TestResult(
                    TestStatus.PASSED,
                    f"{len(evidence.pairs)} complete exchanges have consistent "
                    f"trajectory lineage for {agent.name}",
                )
                progress_step.details['semantic-projection'] = results['semantic-projection']
                graph = assertion.require_graph(evidence)
                results["trajectory-graph-api"] = TestResult(
                    TestStatus.PASSED,
                    f"graph returned {graph.node_count} nodes, {graph.edge_count} "
                    f"edges, and {graph.trajectory_count} trajectories with "
                    "lineage-derived fields and statistics",
                )
                progress_step.details['trajectory-graph-api'] = results['trajectory-graph-api']
            with test_context.step("Compare the Web trajectory with stored calls") as progress_step:
                nodes = PersistedTrajectoryWebAssertion(self._environment, trace_id).require()
                results["web-persisted-trajectory"] = TestResult(
                    TestStatus.PASSED,
                    f"Web layout preserves {nodes} recorded requests and persisted lineage edges",
                )
                progress_step.details['web-persisted-trajectory'] = results['web-persisted-trajectory']
                analysis = assertion.require_real_analysis_scenario()
                results["web-analysis-scenario"] = TestResult(
                    TestStatus.PASSED,
                    f"observed {analysis.independent_context_count} independent "
                    f"contexts, {analysis.continuous_context_count} continuous "
                    "contexts, increasing tool results, and interleaved trajectories",
                )
                progress_step.details['web-analysis-scenario'] = results['web-analysis-scenario']

            with test_context.step("Flush and verify exported requests and responses") as progress_step:
                self._environment.finish_buffered_export()
                spans = self._wait_for_all_llm_spans(
                    scenario.trace_name,
                    evidence,
                )
                self._require_all_llm_spans(evidence, trajectory_ids, spans)
                results["otel-export"] = TestResult(
                    TestStatus.PASSED,
                    "every paired request and response was exported exactly once",
                )
                progress_step.details['otel-export'] = results['otel-export']
                phase_result = TestResult(
                    TestStatus.COMPOSITE,
                    f"{agent.name} project subagent LLM projection regression",
                    results,
                )
                progress_step.status = phase_result.effective_status()
                return phase_result
        except (ScenarioPreconditionFailure, ProductAssertionFailure) as error:
            results["product-assertion-failure"] = TestResult(
                TestStatus.FAILED,
                str(error),
            )
        except Exception as error:
            results["infrastructure-failure"] = TestResult(
                TestStatus.FAILED,
                str(error),
            )
        return TestResult(
            TestStatus.COMPOSITE,
            f"{self._config.agent_binary or 'auto'} sorting-subagent LLM "
            "projection regression",
            results,
        )

    def _select_agent(
        self,
        test_context: TestingContextSingleton,
        discovery: AgentBinaryDiscovery,
    ) -> ProjectSubagentAgent | None:
        for name in ProjectSubagentAgent.candidates(self._config.agent_binary):
            with test_context.step(f"Check {name} availability") as step:
                agent = ProjectSubagentAgent.resolve(name, discovery)
                if agent is None:
                    step.status = TestStatus.SKIPPED
                    step.report_progress("Executable not found; trying the next candidate")
                    continue
                if test_context.check_agent_availability(
                    name, agent.binary, agent.environment,
                ):
                    return agent
                step.status = TestStatus.SKIPPED
                step.report_progress("Agent unavailable; trying the next candidate")
        return None

    def _wait_for_trace_id(self, trace_name: str) -> int:
        last_matches: list[dict[str, Any]] = []
        for _ in range(self._config.drain_attempts):
            document = self._viewer_json(["traces"])
            traces = document.get("traces")
            if not isinstance(traces, list):
                raise RuntimeError("actrailviewer traces returned no traces array")
            last_matches = [
                trace
                for trace in traces
                if isinstance(trace, dict) and trace.get("name") == trace_name
            ]
            if len(last_matches) == 1:
                trace_id = last_matches[0].get("trace_id_raw")
                if isinstance(trace_id, int):
                    return trace_id
                raise RuntimeError(f"trace {trace_name} has no numeric trace id")
            time.sleep(self._config.drain_interval_seconds)
        raise RuntimeError(
            f"expected one persisted trace named {trace_name}, found {len(last_matches)}"
        )

    def _wait_for_all_llm_spans(
        self,
        trace_name: str,
        evidence: ProjectSubagentEvidence,
    ) -> list[dict[str, Any]]:
        required_ids = {
            str(action["action_id"])
            for pair in evidence.pairs
            for action in (pair.request, pair.response)
        }
        observed_ids: set[str] = set()
        spans: list[dict[str, Any]] = []
        for _ in range(self._config.drain_attempts):
            spans = self._marker_spans(trace_name)
            observed_ids = {
                action_id
                for span in spans
                if (action_id := self._otel_attribute(span, "actrail.action.id"))
            }
            if required_ids.issubset(observed_ids):
                return spans
            time.sleep(self._config.drain_interval_seconds)
        missing = sorted(required_ids.difference(observed_ids))
        raise ProductAssertionFailure(
            "OTel HTTP did not export all paired LLM actions; missing="
            + ", ".join(missing)
        )

    def _require_all_llm_spans(
        self,
        evidence: ProjectSubagentEvidence,
        trajectory_ids: dict[str, str],
        spans: list[dict[str, Any]],
    ) -> None:
        spans_by_action: dict[str, list[dict[str, Any]]] = {}
        for span in spans:
            action_id = self._otel_attribute(span, "actrail.action.id")
            if action_id:
                spans_by_action.setdefault(action_id, []).append(span)
        for pair in evidence.pairs:
            request_id = str(pair.request["action_id"])
            response_id = str(pair.response["action_id"])
            self._require_one_span(spans_by_action, request_id, "llm.request")
            self._require_one_span(spans_by_action, response_id, "llm.response")
            request_span = spans_by_action[request_id][0]
            if self._otel_attribute(
                request_span,
                self._TRAJECTORY_ID,
            ) != trajectory_ids[request_id]:
                raise ProductAssertionFailure(
                    f"OTel request {request_id} has inconsistent trajectory id"
                )

    def _require_one_span(
        self,
        spans_by_action: dict[str, list[dict[str, Any]]],
        action_id: str,
        expected_kind: str,
    ) -> None:
        matches = spans_by_action.get(action_id, [])
        if len(matches) != 1:
            raise ProductAssertionFailure(
                f"OTel expected one {expected_kind} span for {action_id}, "
                f"found {len(matches)}"
            )
        if self._otel_attribute(matches[0], "actrail.action.kind") != expected_kind:
            raise ProductAssertionFailure(
                f"OTel action {action_id} is not {expected_kind}"
            )
