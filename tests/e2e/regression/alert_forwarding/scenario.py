from __future__ import annotations

import json
import re
import secrets
import time
import uuid
from typing import Any

from tests.e2e.common.agents import AgentFactory
from tests.e2e.common.actrail_runtime import LaunchOptions
from tests.e2e.common.core import TestResult, TestStatus
from tests.e2e.common.runner import TestingContextSingleton

from .environment import ALERT_CATEGORY, AlertForwardingEnvironment

from .constants import CASE_CONSTANTS


class AlertForwardingScenario:
    def __init__(
        self,
        environment: AlertForwardingEnvironment,
        test_context: TestingContextSingleton,
    ):
        self._environment = environment
        self._test_context = test_context

    def run(self, case) -> dict[str, TestResult]:
        with case.step("Connect both alert subscribers"):
            first = self._environment.connect_subscriber("alert-e2e-a")
            second = self._environment.connect_subscriber("alert-e2e-b")
            first.wait_for_heartbeat(self._environment.config.alert_timeout_seconds)
            second.wait_for_heartbeat(self._environment.config.alert_timeout_seconds)
        with case.step("Run the failing command to trigger an alert"):
            marker = "ALERT_FORWARDING_SCRIPT_" + secrets.token_hex(CASE_CONSTANTS.marker_random_bytes)
            trace_id, _ = self._environment.launch_trigger(marker)
            predicate = lambda alert: alert.get("source", {}).get("trid") == f"trace-{trace_id}"
            first_alert = first.wait_for_alert(
                self._environment.config.alert_timeout_seconds,
                predicate,
            )
            second_alert = second.wait_for_alert(
                self._environment.config.alert_timeout_seconds,
                predicate,
            )
            self._assert_external_alert(first_alert, trace_id)
            self._assert_external_alert(second_alert, trace_id)
            self._assert_stored_source(trace_id, first_alert)
            results = {
                "auto-launch-and-handshake": TestResult(
                    TestStatus.PASSED,
                    "daemon auto-launched the proxy and both subscribers completed v1 setup",
                ),
                "script-alert-forwarded": TestResult(
                    TestStatus.PASSED,
                    f"trace-{trace_id} crossed threshold one and reached both subscribers",
                ),
                "storage-forwarding-match": TestResult(
                    TestStatus.PASSED,
                    "stored and forwarded alerts share trace, category, title, and stable payload",
                ),
            }
        with case.step("Check alert forwarding by category"):
            self._environment.configure_forwarding(["unmatched.e2e.category"])
            filtered_trace, _ = self._environment.launch_trigger(
                "ALERT_FORWARDING_FILTERED_" + secrets.token_hex(CASE_CONSTANTS.marker_random_bytes)
            )
            self._wait_for_stored(filtered_trace)
            first.assert_no_alert(self._environment.config.negative_window_seconds)
            results["category-filter"] = TestResult(
                TestStatus.PASSED,
                f"trace-{filtered_trace} was stored but not forwarded by the category filter",
            )
        with case.step("Check recovery after the alert proxy disconnects"):
            previous_pid = self._environment.profile.require_running()
            self._environment.profile.terminate()
            self._environment.wait_until_disabled()
            first.close()
            second.close()
            recovered_pid = self._environment.restart_forwarding()
            if recovered_pid == previous_pid:
                raise AssertionError("forwarding restart did not create a fresh proxy process")
            recovered = self._environment.connect_subscriber("alert-e2e-recovered")
            recovered.wait_for_heartbeat(self._environment.config.alert_timeout_seconds)
            recovery_trace, _ = self._environment.launch_trigger(
                "ALERT_FORWARDING_RECOVERY_" + secrets.token_hex(CASE_CONSTANTS.marker_random_bytes)
            )
            recovery_alert = recovered.wait_for_alert(
                self._environment.config.alert_timeout_seconds,
                lambda value: value.get("source", {}).get("trid")
                == f"trace-{recovery_trace}",
            )
            self._assert_external_alert(recovery_alert, recovery_trace)
            results["disconnect-disable-reenable"] = TestResult(
                TestStatus.PASSED,
                "disconnect disabled forwarding and Web enable auto-launched a fresh proxy",
            )
        with case.step("Check alerts from commands run by an Agent") as step:
            result = self._run_real_agent(recovered, case)
            step.status, step.message = result.status, result.message
            step.details.update(result.details)
        return results

    def _run_real_agent(self, subscriber, case) -> TestResult:
        with case.step("Select an Agent"):
            agent = AgentFactory.auto(
                self._environment.config.repo,
                self._test_context,
            )
        if agent is None:
            return TestResult(
                TestStatus.SKIPPED,
                "no available Agent among the default candidates",
            )
        missing = f"/actrail-alert-agent-{secrets.token_hex(CASE_CONSTANTS.marker_random_bytes)}"
        prompt = (
            "Execute exactly this shell command once, then report its result: "
            f"ls {missing}"
        )
        options = LaunchOptions(
            name="ALERT_FORWARDING_AGENT_" + secrets.token_hex(CASE_CONSTANTS.marker_random_bytes),
        )
        with case.step(f"Run the task with {agent.kind}"):
            with self._environment.runtime.launch_scope(options):
                with agent.launchWithAcTrailCtl(stream_mode=False) as running:
                    running.run(prompt)
                    running.join_all(self._environment.config.launch_timeout_seconds)
                    trace_id = running.launch_result.trace_id
        with case.step("Read the Agent command records"):
            actions = self._environment.viewer_actions(trace_id)
        if not self._agent_executed_command(actions, missing):
            return TestResult(
                TestStatus.SKIPPED,
                f"real agent {agent.kind} did not execute the requested failing command",
            )
        with case.step("Wait for the Agent alert to be forwarded"):
            alert = subscriber.wait_for_alert(
                self._environment.config.alert_timeout_seconds,
                lambda value: (
                    value.get("source", {}).get("trid") == f"trace-{trace_id}"
                    and value.get("extras", {}).get("tool_name") == "ls"
                ),
            )
            self._assert_external_alert(alert, trace_id)
        return TestResult(
            TestStatus.PASSED,
            f"real agent {agent.kind} trace-{trace_id} produced a forwarded alert",
        )

    @staticmethod
    def _agent_executed_command(
        actions: list[dict[str, Any]],
        missing_path: str,
    ) -> bool:
        for action in actions:
            if not isinstance(action, dict):
                continue
            if action.get("kind") != "command.invocation":
                continue
            attributes = action.get("attributes") or {}
            executable = str(attributes.get("process.executable", ""))
            command_line = str(attributes.get("command.line", ""))
            if executable.endswith("/ls") and missing_path in command_line:
                return True
        return False

    def _wait_for_stored(self, trace_id: int) -> list[dict[str, Any]]:
        deadline = time.monotonic() + self._environment.config.alert_timeout_seconds
        while time.monotonic() < deadline:
            stored = self._environment.stored_alerts(trace_id)
            if stored:
                return stored
            time.sleep(self._environment.config.drain_interval_seconds)
        raise AssertionError(f"trace-{trace_id} has no stored alert")

    def _assert_stored_source(self, trace_id: int, external: dict[str, Any]) -> None:
        stored = self._wait_for_stored(trace_id)
        extras = external["extras"]
        for alert in stored:
            payload = json.loads(alert["payload_json"])
            stable_payload = dict(payload)
            stable_extras = dict(extras)
            stable_payload.pop("timestamp", None)
            stable_extras.pop("timestamp", None)
            if (
                alert["category"] == external["cat"]
                and alert["title"] == external["description"]
                and alert["severity_code"] == 4
                and stable_payload == stable_extras
            ):
                return
        raise AssertionError(
            f"trace-{trace_id} stored alerts do not match external alert: {stored}"
        )

    @staticmethod
    def _assert_external_alert(alert: dict[str, Any], trace_id: int) -> None:
        required = {
            "id",
            "ts",
            "source",
            "s",
            "cat",
            "description",
            "labels",
            "extras",
        }
        if set(alert) != required:
            raise AssertionError(f"external alert skeleton mismatch: {alert}")
        try:
            uuid.UUID(str(alert["id"]))
        except ValueError as error:
            raise AssertionError(f"external alert id is not a UUID: {alert}") from error
        if not isinstance(alert["ts"], int) or not re.fullmatch(
            r"\d{13}", str(alert["ts"])
        ):
            raise AssertionError(f"external alert ts is not epoch milliseconds: {alert}")
        expected = {
            "source": {"trid": f"trace-{trace_id}"},
            "s": "warning",
            "cat": ALERT_CATEGORY,
            "description": "同一工具连续失败告警",
            "labels": {},
        }
        for key, value in expected.items():
            if alert.get(key) != value:
                raise AssertionError(
                    f"external alert {key}={alert.get(key)!r}, expected {value!r}"
                )
        if not isinstance(alert["extras"], dict) or not alert["extras"]:
            raise AssertionError(f"external alert extras must be a nonempty object: {alert}")
        evidence = alert["extras"].get("evidence_action_ids")
        if not isinstance(evidence, list) or not any(
            isinstance(action_id, str) and action_id.endswith(":process.exit")
            for action_id in evidence
        ):
            raise AssertionError(f"external alert has no process.exit evidence: {alert}")
