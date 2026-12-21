from __future__ import annotations

import hashlib
import json
import os
import secrets
import shutil
import socket
import sys
import time
from pathlib import Path

from tests.e2e.common.kata_runtime import (
    CtrCapabilities,
    DeploymentArtifacts,
    GuestConsole,
    KataContainerRequirements,
    KataMount,
    KataRequirementsBuilder,
    KataTestContainer,
    RequirementCheck,
)
from tests.e2e.common.kata_runtime.process import ManagedProcess, SubprocessRunner
from tests.e2e.common.core import TestResult, TestStatus
from tests.e2e.common.core.loopback_port import resolve_test_port
from tests.e2e.common.runner import TestingContextSingleton

from tests.e2e.regression.virtual_container.v2.assertions import (
    PeerTraceError,
    find_clean_trace,
    parse_summary_counts,
    reject_markers,
    require_markers,
    require_file_action,
)

from .config import VirtualContainerXiaooConcurrencyConfig

from .constants import CASE_CONSTANTS


DUAL_VM_INSTANCES = CASE_CONSTANTS.dual_vm_instances
OPENCODE_GUEST_PROXY_PORT = CASE_CONSTANTS.opencode_guest_proxy_port
OPENCODE_VSOCK_PORT = CASE_CONSTANTS.opencode_vsock_port


class DualKataXiaooScenario:
    def __init__(
        self,
        config: VirtualContainerXiaooConcurrencyConfig,
        context: TestingContextSingleton,
        deployment: DeploymentArtifacts,
        *, search_path: str | None = None,
    ) -> None:
        self._config = config
        self._context = context
        self._runner = SubprocessRunner(search_path=search_path)
        self._guest = GuestConsole(self._runner)
        self._case_dir = Path(__file__).resolve().parent
        self._provider_source = (
            config.repo / "tests/e2e/common/llm-http-proxy/provider_proxy.py"
        )
        self._connect_proxy = (
            config.repo / "deploy/virtual-container/host/connect_proxy.py"
        )
        self._guest_bridge = (
            config.repo / "deploy/virtual-container/vsock-egress/guest-bridge.sh"
        )
        self._host_bridge = (
            config.repo / "deploy/virtual-container/vsock-egress/host-bridge.sh"
        )
        self._runtime_config = deployment.data_config
        self._workload_bundle = deployment.workload_bundle
        self._xiaoo_binary = deployment.xiaoo
        self._image = deployment.workload_image
        self._run_token = secrets.token_hex(8)
        self._run_dir = config.work_dir / f"run-{self._run_token}"
        self._assets = self._run_dir / "assets"
        self._coord_root = self._run_dir / "coord"

    def run(self) -> TestResult:
        results: dict[str, TestResult] = {}
        containers: dict[str, KataTestContainer] = {}
        processes: dict[str, ManagedProcess] = {}
        host_services: list[ManagedProcess] = []
        outputs: dict[str, str] = {}
        cleanup_errors: list[str] = []
        try:
            if self._config.opencode_free_model is not None:
                with self._context.step("Start the CONNECT proxy and VSOCK bridge") as progress_step:
                    self._start_opencode_egress(host_services)
                    results["opencode_egress"] = TestResult(
                        TestStatus.PASSED,
                        "allow-listed OpenCode HTTPS egress is ready",
                    )
                    progress_step.details['opencode_egress'] = results['opencode_egress']
            with self._context.step("Prepare the Agent and provider fixtures"):
                self._prepare_assets()
                capabilities = CtrCapabilities.detect(self._runner)

            with self._context.step("Start two independent Kata VMs") as progress_step:
                for instance in DUAL_VM_INSTANCES:
                    container = KataTestContainer(
                        self._requirements(instance),
                        self._runner,
                        capabilities,
                    )
                    container.start()
                    containers[instance] = container
                if not all(container.is_running() for container in containers.values()):
                    raise RuntimeError("both Kata VMs did not remain Running")
                results["dual_vm_ready"] = TestResult(
                    TestStatus.PASSED,
                    "two independent Kata VMs are Running",
                )
                progress_step.details['dual_vm_ready'] = results['dual_vm_ready']

            for instance in DUAL_VM_INSTANCES:
                processes[instance] = containers[instance].start_exec(
                    (
                        "/opt/actrail/cli/actrailctl",
                        "launch",
                        "--name",
                        self._trace_title(instance),
                        "--",
                        "/bin/sh",
                        "/opt/actrail-xiaoo/workload.sh",
                    ),
                    uid=self._config.workload_uid,
                    gid=self._config.workload_gid,
                    environment=self._workload_environment(instance),
                )

            with self._context.step("Wait for both guest providers") as progress_step:
                self._wait_for_paths(
                    tuple(
                        self._coord_root / instance / "provider.ready"
                        for instance in DUAL_VM_INSTANCES
                    ),
                    processes,
                    self._config.ready_timeout_seconds,
                    "both providers to become ready",
                )
                results["provider_ready"] = TestResult(
                    TestStatus.COMPOSITE,
                    "both local providers became ready",
                    {
                        instance: TestResult(TestStatus.PASSED, "provider.ready")
                        for instance in DUAL_VM_INSTANCES
                    },
                )
                progress_step.details['provider_ready'] = results['provider_ready']

            for instance in DUAL_VM_INSTANCES:
                (self._coord_root / instance / "release").touch()
            with self._context.step("Check that both Agents run concurrently") as progress_step:
                self._wait_for_paths(
                    tuple(
                        self._coord_root / instance / "xiaoo.active"
                        for instance in DUAL_VM_INSTANCES
                    ),
                    processes,
                    self._config.overlap_timeout_seconds,
                    "both xiaoO active markers in the same polling window",
                )
                for instance in DUAL_VM_INSTANCES:
                    (self._coord_root / instance / "overlap.release").touch()
                results["agent_overlap"] = TestResult(
                    TestStatus.PASSED,
                    "both xiaoO processes overlapped",
                )
                progress_step.details['agent_overlap'] = results['agent_overlap']

            for instance in DUAL_VM_INSTANCES:
                process_result = processes[instance].wait(
                    timeout=self._config.runtime_timeout_seconds,
                    terminate_grace_seconds=CASE_CONSTANTS.workload_stop_timeout_seconds,
                )
                output = process_result.stdout + process_result.stderr
                outputs[instance] = output
                (self._run_dir / f"workload-{instance}.log").write_text(
                    output,
                    encoding="utf-8",
                )
                if process_result.returncode != 0:
                    raise RuntimeError(
                        f"xiaoO workload {instance} exited with "
                        f"{process_result.returncode}: {process_result.diagnostic}"
                    )
                self._validate_workload_output(instance, output)
                results[f"workload.{instance}"] = TestResult(
                    TestStatus.PASSED,
                    "provider and xiaoO exited cleanly",
                )

            self._validate_cross_instance_isolation(outputs)
            with self._context.step("Read the trace from each guest") as progress_step:
                validated = {}
                for instance in DUAL_VM_INSTANCES:
                    validated[instance] = self._validate_trace(containers[instance], instance)
                    results[f"trace.{instance}"] = TestResult(
                        TestStatus.PASSED,
                        "Completed/Clean with eBPF and network evidence",
                    )
                    progress_step.details[str(f'trace.{instance}')] = results[f'trace.{instance}']

                # A peer trace may have landed while the other guest was still flushing.
                for instance, trace_id in validated.items():
                    if self._read_trace(containers[instance], instance) != trace_id:
                        raise RuntimeError(f"VM {instance} trace changed during validation")
                results["cross_trace_isolation"] = TestResult(
                    TestStatus.PASSED, "each guest contains only its own trace for this run",
                )

            containers["a"].close()
            if not containers["b"].is_running():
                raise RuntimeError("removing VM A stopped or corrupted VM B")
            probe = containers["b"].exec(
                ("/bin/sh", "-ec", 'cd /run/actrail-xiaoo; echo alive > after-a; '
                 'test "$(cat after-a)" = alive; rm after-a; echo VM_B_OK'),
                uid=self._config.workload_uid, gid=self._config.workload_gid,
                timeout=self._config.ready_timeout_seconds,
            )
            if probe.returncode or "VM_B_OK" not in probe.stdout:
                raise RuntimeError(f"VM B file probe after removing A failed: {probe.diagnostic}")
            results["lifecycle_isolation"] = TestResult(
                TestStatus.PASSED,
                "VM B remained Running after VM A was removed",
            )
        except Exception as error:
            diagnostics = [str(error), *getattr(error, "__notes__", ())]
            for instance, container in containers.items():
                diagnostics.append(
                    f"VM {instance} host diagnostics:\n{container.diagnostics()}"
                )
                try:
                    guest = self._guest.capture(
                        container.container_id,
                        "systemctl --no-pager --full status actraild.service "
                        "|| true; journalctl --no-pager -u actraild.service "
                        "-n 100 || true; ls -ld /sys/kernel/btf/vmlinux "
                        "/sys/kernel/tracing /sys/kernel/debug/tracing "
                        "/sys/fs/bpf /dev/actrail /run/actrail 2>&1 || true",
                        timeout=self._config.ready_timeout_seconds,
                    )
                except Exception as diagnostic_error:
                    diagnostics.append(
                        f"VM {instance} guest diagnostics failed: "
                        f"{diagnostic_error}"
                    )
                else:
                    diagnostics.append(
                        f"VM {instance} guest diagnostics:\n{guest.stdout.strip()}"
                    )
            diagnostic = "\n".join(diagnostics)
            self._context.output.line(diagnostic)
            results["failure"] = TestResult(TestStatus.FAILED, diagnostic)
        finally:
            interrupted = sys.exception()
            for instance in reversed(DUAL_VM_INSTANCES):
                container = containers.get(instance)
                if container is None:
                    continue
                try:
                    container.close()
                except Exception as error:
                    cleanup_errors.append(f"{instance}: {error}")
            for service in reversed(host_services):
                try:
                    service.terminate(grace_seconds=CASE_CONSTANTS.service_stop_timeout_seconds)
                except Exception as error:
                    cleanup_errors.append(f"host service: {error}")
            if interrupted is not None and cleanup_errors:
                interrupted.add_note("cleanup failed: " + "; ".join(cleanup_errors))
            results["cleanup"] = TestResult(
                TestStatus.FAILED if cleanup_errors else TestStatus.PASSED,
                "; ".join(cleanup_errors) if cleanup_errors else "owned VMs removed",
            )
        return TestResult(
            TestStatus.COMPOSITE,
            "two xiaoO workloads ran concurrently in independent Kata VMs",
            results,
        )

    def _prepare_assets(self) -> None:
        assert self._xiaoo_binary is not None
        self._assets.mkdir(parents=True, exist_ok=False)
        self._coord_root.mkdir(parents=True, exist_ok=False)
        shutil.copy2(self._xiaoo_binary, self._assets / "xiaoo")
        shutil.copy2(self._provider_source, self._assets / "provider_proxy.py")
        shutil.copy2(self._case_dir / "workload.sh", self._assets / "workload.sh")
        shutil.copy2(self._guest_bridge, self._assets / "guest-bridge.sh")
        for executable in ("xiaoo", "workload.sh", "guest-bridge.sh"):
            (self._assets / executable).chmod(0o755)
        (self._assets / "provider_proxy.py").chmod(0o644)
        for instance in DUAL_VM_INSTANCES:
            (self._assets / f"xiaoo-{instance}.toml").write_text(
                self._xiaoo_config(),
                encoding="utf-8",
            )
            (self._assets / f"task-{instance}.txt").write_text(
                f"Virtual-container task {instance.upper()}\n"
                f"Validate xiaoO in independent Kata VM {instance.upper()}.\n",
                encoding="utf-8",
            )
            coord = self._coord_root / instance
            coord.mkdir(mode=0o770)
            os.chown(coord, self._config.workload_uid, self._config.workload_gid)
        self._write_manifest(self._assets)

    def _requirements(self, instance: str) -> KataContainerRequirements:
        assert self._runtime_config is not None
        builder = KataRequirementsBuilder(
            backend=self._config.backend,
            runtime=self._config.ctr_runtime,
            runtime_config=self._runtime_config,
            image=self._image,
            runner=self._runner,
            pull_policy=self._config.image_pull_policy,
            image_archive=self._config.image_archive,
            runtime_timeout_seconds=self._config.runtime_timeout_seconds,
            uid=self._config.workload_uid,
            gid=self._config.workload_gid,
            ready_timeout_seconds=self._config.ready_timeout_seconds,
        )
        return builder.build(
            name_prefix=f"xiaoo-{self._config.backend}-{instance}",
            command=("/bin/sh", "-c", f"sleep {CASE_CONSTANTS.vm_hold_seconds}"),
            mounts=(
                KataMount(
                    self._workload_bundle,
                    "/opt/actrail",
                    read_only=True,
                ),
                KataMount(
                    self._assets,
                    "/opt/actrail-xiaoo",
                    read_only=True,
                ),
                KataMount(
                    self._coord_root / instance,
                    "/run/actrail-xiaoo",
                    read_only=False,
                ),
                KataMount(Path("/dev/actrail"), "/run/actrail", read_only=True),
            ),
            artifact_directories=(self._workload_bundle, self._assets),
            labels=(("io.actrail.test.instance", instance),),
            running_validator=lambda vm: self._validate_vm_ready(vm, instance),
        )

    def _validate_vm_ready(
        self,
        vm: KataTestContainer,
        instance: str,
    ) -> RequirementCheck:
        if not vm.is_running():
            return RequirementCheck.not_ready(
                f"Kata VM {instance} task exited before readiness",
                refreshable=True,
            )
        opencode_check = ""
        if self._config.opencode_free_model is not None:
            opencode_check = (
                "command -v opencode >/dev/null; "
                "opencode --version >/dev/null; "
                "command -v socat >/dev/null; "
            )
        readiness_command = (
            ". /etc/os-release; [ \"${ID:-}\" = openEuler ]; "
            "command -v python3 >/dev/null; "
            "command -v base64 >/dev/null; "
            + opencode_check
            + "/opt/actrail-xiaoo/xiaoo --cli run --help 2>&1 | grep -q -- --tools; "
            "python3 /opt/actrail-xiaoo/provider_proxy.py --help >/dev/null; "
            f"remaining={CASE_CONSTANTS.guest_ready_attempts}; while [ $remaining -gt 0 ]; do "
            "[ -S /run/actrail/control.sock ] && exit 0; "
            f"remaining=$((remaining - 1)); sleep {CASE_CONSTANTS.guest_ready_poll_seconds}; done; exit 72"
        )
        result = vm.exec(
            (
                "/bin/sh",
                "-ec",
                readiness_command,
            ),
            timeout=self._config.ready_timeout_seconds,
        )
        if result.returncode == 0:
            return RequirementCheck.ready_check()
        diagnostic = result.diagnostic or f"Kata VM {instance} readiness failed"
        return RequirementCheck.not_ready(
            diagnostic,
            refreshable=not any(
                marker in diagnostic.lower()
                for marker in ("permission denied", "operation not permitted", "kvm")
            ),
        )

    def _workload_environment(self, instance: str) -> dict[str, str]:
        upper = instance.upper()
        environment = {
            "ACTRAIL_XIAOO_INSTANCE": instance,
            "ACTRAIL_XIAOO_BIN": "/opt/actrail-xiaoo/xiaoo",
            "ACTRAIL_XIAOO_CONFIG": f"/opt/actrail-xiaoo/xiaoo-{instance}.toml",
            "ACTRAIL_XIAOO_PROMPT": (
                f"Describe one benefit of isolating workload {instance} in its own VM."
            ),
            "ACTRAIL_XIAOO_RESPONSE_MARKER": (
                f"ACTRAIL_KATA_XIAOO_{upper}_RESPONSE_OK_{self._run_token}"
            ),
            "ACTRAIL_XIAOO_WRITE_MARKER": (
                f"ACTRAIL_KATA_XIAOO_{upper}_FILE_WRITE_OK_{self._run_token}"
            ),
            "ACTRAIL_XIAOO_COORD_DIR": "/run/actrail-xiaoo",
            "ACTRAIL_XIAOO_PROVIDER_SCRIPT": (
                "/opt/actrail-xiaoo/provider_proxy.py"
            ),
            "ACTRAIL_XIAOO_PROVIDER_PORT": str(CASE_CONSTANTS.provider_port),
            "ACTRAIL_VIRTUAL_XIAOO_API_KEY": CASE_CONSTANTS.local_api_key,
            "ACTRAIL_XIAOO_POLL_SECONDS": str(CASE_CONSTANTS.guest_poll_seconds),
            "ACTRAIL_XIAOO_READY_TIMEOUT_SECONDS": str(
                self._config.ready_timeout_seconds
            ),
            "ACTRAIL_XIAOO_PROVIDER_DELAY_SECONDS": str(CASE_CONSTANTS.provider_delay_seconds),
        }
        if self._config.opencode_free_model is not None:
            environment.update(
                {
                    "ACTRAIL_OPENCODE_TIMEOUT_SECONDS": str(CASE_CONSTANTS.opencode_timeout_seconds),
                    "ACTRAIL_OPENCODE_FREE_MODEL": (
                        self._config.opencode_free_model
                    ),
                    "ACTRAIL_OPENCODE_PROMPT": (
                        f"Explain how VM isolation protects workload {instance}."
                    ),
                    "ACTRAIL_OPENCODE_GUEST_BRIDGE": (
                        "/opt/actrail-xiaoo/guest-bridge.sh"
                    ),
                    "ACTRAIL_OPENCODE_PROXY_PORT": str(
                        OPENCODE_GUEST_PROXY_PORT
                    ),
                    "ACTRAIL_OPENCODE_VSOCK_PORT": str(OPENCODE_VSOCK_PORT),
                }
            )
        return environment

    def _start_opencode_egress(self, services: list[ManagedProcess]) -> None:
        proxy_port = resolve_test_port(
            "VIRTUAL_CONTAINER_XIAOO_CONCURRENCY_E2E_HOST_PROXY_PORT"
        )
        proxy = self._runner.start(
            (
                sys.executable,
                str(self._connect_proxy),
                "--bind-port",
                str(proxy_port),
                "--allow-host",
                "opencode.ai",
                "--allow-host",
                "models.opencode.ai",
                "--log-path",
                str(self._config.work_dir / "opencode-connect-proxy.log"),
            )
        )
        services.append(proxy)
        self._wait_host_tcp(proxy, proxy_port)
        bridge = self._runner.start(
            (
                str(self._host_bridge),
                "--backend",
                "stratovirt",
                "--collector-port",
                str(proxy_port),
                "--vsock-port",
                str(OPENCODE_VSOCK_PORT),
            )
        )
        services.append(bridge)
        time.sleep(CASE_CONSTANTS.start_opencode_egress_poll_seconds)
        if bridge.poll() is not None:
            result = bridge.wait(timeout=CASE_CONSTANTS.start_opencode_egress_timeout_seconds)
            raise RuntimeError(
                "OpenCode Host VSOCK bridge exited before readiness: "
                + result.diagnostic
            )

    def _wait_host_tcp(self, process: ManagedProcess, port: int) -> None:
        deadline = time.monotonic() + self._config.ready_timeout_seconds
        last_error = "not attempted"
        while time.monotonic() < deadline:
            if process.poll() is not None:
                result = process.wait(timeout=CASE_CONSTANTS.process_exit_timeout_seconds)
                raise RuntimeError(
                    "OpenCode Host CONNECT proxy exited before readiness: "
                    + result.diagnostic
                )
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=CASE_CONSTANTS.tcp_connect_timeout_seconds):
                    return
            except OSError as error:
                last_error = str(error)
                time.sleep(CASE_CONSTANTS.wait_host_tcp_poll_seconds)
        raise RuntimeError(
            f"OpenCode Host CONNECT proxy readiness timed out: {last_error}"
        )

    def _validate_workload_output(self, instance: str, output: str) -> None:
        upper = instance.upper()
        require_markers(
            output,
            (
                f"KATA_XIAOO_PROVIDER_READY instance={instance}",
                f"KATA_XIAOO_WORKLOAD_OK instance={instance}",
                "deployment_permissions_selected="
                "host_ebpf:enabled,seccomp_notify:disabled",
                "deployment_permissions_degraded=false",
            ),
            context=f"xiaoO workload {instance}",
        )
        if self._config.opencode_free_model is not None:
            require_markers(
                output,
                (
                    f"KATA_OPENCODE_FREE_OK instance={instance}",
                ),
                context=f"OpenCode workload {instance}",
            )
        task_output = self._coord_root / instance / f"task-output-{instance}.txt"
        original = (self._assets / f"task-{instance}.txt").read_bytes()
        marker = f"ACTRAIL_KATA_XIAOO_{upper}_FILE_WRITE_OK_{self._run_token}\n"
        if task_output.read_bytes() != original + marker.encode():
            raise RuntimeError(f"xiaoO task output mismatch in VM {instance}")

    def _validate_cross_instance_isolation(self, outputs: dict[str, str]) -> None:
        for instance, output in outputs.items():
            other = "B" if instance == "a" else "A"
            reject_markers(output, (f"ACTRAIL_KATA_XIAOO_{other}_",), context=f"VM {instance}")

    def _read_trace(self, vm: KataTestContainer, instance: str) -> str:
        # Without --head/--tail the viewer returns the complete trace list.
        traces = self._guest.capture(
            vm.container_id,
            "/usr/local/bin/actrailviewer --config /etc/actrail/operator.conf --output-format json traces",
            timeout=self._config.runtime_timeout_seconds,
        )
        if traces.returncode:
            raise RuntimeError(f"VM {instance} viewer traces failed: {traces.diagnostic}")
        (self._run_dir / f"traces-{instance}.json").write_text(traces.stdout, encoding="utf-8")
        peer = "b" if instance == "a" else "a"
        return find_clean_trace(
            traces.stdout, self._trace_title(instance), peer_title=self._trace_title(peer),
        ).trace_id

    def _validate_trace(self, vm: KataTestContainer, instance: str) -> str:
        deadline = time.monotonic() + self._config.ready_timeout_seconds
        last_error = "trace not listed"
        while time.monotonic() < deadline:
            try:
                trace_id = self._read_trace(vm, instance)
                break
            except PeerTraceError:
                raise
            except RuntimeError as error:
                last_error = str(error)
            time.sleep(CASE_CONSTANTS.validate_trace_poll_seconds)
        else:
            raise RuntimeError(f"timed out waiting for VM {instance} trace: {last_error}")
        summary = self._guest.capture(
            vm.container_id,
            "/usr/local/bin/actrailviewer --config /etc/actrail/operator.conf "
            f"summary --trace-id {trace_id}",
            timeout=self._config.runtime_timeout_seconds,
        )
        if summary.returncode != 0:
            raise RuntimeError(
                f"VM {instance} viewer summary failed: {summary.diagnostic}"
            )
        counts = parse_summary_counts(summary.stdout)
        (self._run_dir / f"summary-{instance}.txt").write_text(summary.stdout, encoding="utf-8")
        if counts.events <= 0 or counts.network_events <= 0:
            raise RuntimeError(
                f"VM {instance} trace lacks eBPF/network evidence: "
                f"events={counts.events} network_events={counts.network_events}"
            )
        self._validate_responses(vm, instance, trace_id)
        return trace_id

    def _validate_responses(self, vm: KataTestContainer, instance: str, trace_id) -> None:
        result = self._guest.capture(
            vm.container_id,
            "/usr/local/bin/actrailviewer --config /etc/actrail/operator.conf "
            f"--output-format json actions --trace-id {trace_id}",
            timeout=self._config.runtime_timeout_seconds,
        )
        if result.returncode:
            raise RuntimeError(f"VM {instance} actions query failed: {result.diagnostic}")
        document = json.loads(result.stdout)
        other = "b" if instance == "a" else "a"
        reject_markers(result.stdout, (
            f"ACTRAIL_KATA_XIAOO_{other.upper()}_", f"task-output-{other}.txt",
        ), context=f"VM {instance} trace")
        require_file_action(document["actions"], trace_id, f"/run/actrail-xiaoo/task-output-{instance}.txt")
        reply = (self._coord_root / instance / "xiaoo.stdout").read_text().strip()
        expected = f"ACTRAIL_KATA_XIAOO_{instance.upper()}_RESPONSE_OK_{self._run_token}"
        if reply != expected:
            raise RuntimeError(f"VM {instance} returned an unexpected Agent reply")
        replies = [reply]
        if self._config.opencode_free_model is not None:
            events = (self._coord_root / instance / "opencode.stdout").read_text().splitlines()
            texts = [json.loads(line) for line in events if line.strip()]
            if any(event.get("type") == "error" for event in texts):
                raise RuntimeError(f"VM {instance} OpenCode reported an error")
            replies.append("\n".join(
                event.get("part", {}).get("text", "")
                for event in texts if event.get("type") == "text"
            ).strip())
        for reply in replies:
            if not reply or not any(
                action.get("trace_id") == trace_id
                and action.get("kind") == "llm.response"
                and action.get("status") == "success"
                and action.get("completeness") == "complete"
                and reply in action.get("attributes", {}).get("llm.response.content_text", "")
                for action in document["actions"]
            ):
                raise RuntimeError(f"VM {instance} trace lacks the complete actual Agent reply")

    def _wait_for_paths(
        self,
        paths: tuple[Path, ...],
        processes: dict[str, ManagedProcess],
        timeout_seconds: int,
        description: str,
    ) -> None:
        deadline = time.monotonic() + timeout_seconds
        while time.monotonic() < deadline:
            for instance, process in processes.items():
                if process.poll() is not None:
                    result = process.wait(timeout=CASE_CONSTANTS.wait_for_paths_timeout_seconds)
                    raise RuntimeError(
                        f"xiaoO {instance} exited before {description}: "
                        + result.diagnostic
                    )
            if all(path.is_file() for path in paths):
                return
            time.sleep(CASE_CONSTANTS.wait_for_paths_poll_seconds)
        raise RuntimeError(f"timed out waiting for {description}")

    @staticmethod
    def _xiaoo_config() -> str:
        # No api_key_env: since xiaoO a26ee26d it makes xiaoO save the key next
        # to this read-only config and exit. workload.sh passes the key through
        # the provider default variable (DEEPSEEK_API_KEY) instead.
        return f"""[llm]
provider = "{CASE_CONSTANTS.llm_provider}"
model = "{CASE_CONSTANTS.llm_model}"
api_base = "http://{CASE_CONSTANTS.provider_host}:{CASE_CONSTANTS.provider_port}"
max_tokens = {CASE_CONSTANTS.llm_max_tokens}
context_window = {CASE_CONSTANTS.llm_context_window}
reasoning_effort = "{CASE_CONSTANTS.llm_reasoning_effort}"
"""

    @staticmethod
    def _write_manifest(directory: Path) -> None:
        lines = []
        for path in sorted(directory.iterdir()):
            if path.name == "MANIFEST.sha256" or not path.is_file():
                continue
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            lines.append(f"{digest}  ./{path.name}\n")
        (directory / "MANIFEST.sha256").write_text(
            "".join(lines),
            encoding="utf-8",
        )

    def _trace_title(self, instance: str) -> str:
        return f"virtual-container-xiaoo-{instance}-{self._run_token}"
