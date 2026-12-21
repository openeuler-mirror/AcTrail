"""Offline lifecycle contract using the same fake ctr as the container tests."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Sequence

from tests.e2e.common.kata_runtime.capabilities import CtrCapabilities
from tests.e2e.common.kata_runtime.container import KataTestContainer
from tests.e2e.common.kata_runtime.process import CommandResult
from tests.e2e.common.kata_runtime.requirements import (
    KataCreateSpec,
    PreparePolicy,
    RequirementCheck,
    ResolvedImage,
)


class FakeImageRequirement:
    def __init__(self) -> None:
        self.ensure_policies: list[PreparePolicy] = []
        self.refresh_reasons: list[str] = []

    def ensure(self, policy: PreparePolicy) -> ResolvedImage:
        self.ensure_policies.append(policy)
        return ResolvedImage(
            reference="example.test/actrail-workload@sha256:1111",
            digest="sha256:1111",
        )

    def refresh(self, reason: str) -> ResolvedImage:
        self.refresh_reasons.append(reason)
        return ResolvedImage(
            reference="example.test/actrail-workload@sha256:2222",
            digest="sha256:2222",
        )


class PassingRequirements:
    name_prefix = "lifecycle"
    prepare_policy = PreparePolicy.MISSING

    def __init__(self) -> None:
        self.image = FakeImageRequirement()

    def validate_static(self) -> None:
        return None

    def create_spec(self, image: ResolvedImage) -> KataCreateSpec:
        return KataCreateSpec(
            namespace="default",
            runtime="io.containerd.kata332.v2",
            runtime_config=Path("/etc/kata/configuration.toml"),
            image=image,
            command=("/bin/sh", "-c", "sleep 600"),
            uid=1000,
            gid=39000,
            ready_timeout_seconds=1,
        )

    def validate_running(
        self,
        container: KataTestContainer,
    ) -> RequirementCheck:
        if not container.is_running():
            return RequirementCheck.not_ready(
                "Kata task is not running",
                refreshable=False,
            )
        return RequirementCheck.ready_check()

    def refresh(self, reason: str) -> ResolvedImage:
        return self.image.refresh(reason)


class FakeCtrRunner:
    """Small in-memory adapter for the external ctr command seam."""

    def __init__(self) -> None:
        self.containers: dict[str, dict[str, str]] = {}
        self.tasks: set[str] = set()
        self.host_processes: dict[int, tuple[int, str]] = {}
        self.leak_host_processes = False
        self.started_images: list[str] = []
        self.run_commands: list[tuple[str, ...]] = []
        self.exec_commands: list[tuple[str, ...]] = []
        self.exec_inputs: list[str | None] = []
        self.started_exec_commands: list[tuple[str, ...]] = []

    def run(
        self,
        argv: Sequence[str],
        *,
        timeout: float | None = None,
        input_text: str | None = None,
    ) -> CommandResult:
        command = tuple(str(value) for value in argv)
        del timeout

        if "run" in command:
            self.run_commands.append(command)
            run_index = command.index("run")
            run_args = command[run_index + 1 :]
            image_index = next(
                index
                for index, value in enumerate(run_args)
                if value.startswith("example.test/actrail-workload@")
            )
            container_id = run_args[image_index + 1]
            labels: dict[str, str] = {}
            for index, value in enumerate(run_args):
                if value == "--label":
                    key, label_value = run_args[index + 1].split("=", 1)
                    labels[key] = label_value
            self.containers[container_id] = labels
            self.tasks.add(container_id)
            self.host_processes = {
                3001: (1, f"containerd-shim-kata-v2 -id {container_id}"),
                3002: (3001, "/usr/bin/stratovirt --api-channel fd=3"),
            }
            self.started_images.append(run_args[image_index])
            return CommandResult(command, 0, "", "")

        if "containers" in command and "info" in command:
            container_id = command[-1]
            labels = self.containers.get(container_id)
            if labels is None:
                return CommandResult(command, 1, "", "container not found")
            return CommandResult(
                command,
                0,
                json.dumps({"ID": container_id, "Labels": labels}),
                "",
            )

        if command[3:5] == ("tasks", "list"):
            rows = "".join(
                f"{container_id} 1234 RUNNING\n"
                for container_id in sorted(self.tasks)
            )
            return CommandResult(
                command,
                0,
                "TASK PID STATUS\n" + rows,
                "",
            )

        if "tasks" in command and "exec" in command:
            self.exec_commands.append(command)
            self.exec_inputs.append(input_text)
            return CommandResult(command, 0, "uid=123 gid=456\n", "")

        if "tasks" in command and "rm" in command:
            self.tasks.discard(command[-1])
            if not self.leak_host_processes:
                self.host_processes.clear()
            return CommandResult(command, 0, "", "")

        if "containers" in command and "rm" in command:
            self.containers.pop(command[-1], None)
            return CommandResult(command, 0, "", "")

        if command[:2] == ("ps", "-eo"):
            rows = "".join(
                f"{pid} {ppid} {arguments}\n"
                for pid, (ppid, arguments) in sorted(self.host_processes.items())
            )
            return CommandResult(command, 0, rows, "")

        return CommandResult(command, 1, "", f"unsupported fake command: {command}")

    def start(
        self,
        argv: Sequence[str],
        *,
        cwd: Path | None = None,
        environment: dict[str, str] | None = None,
    ) -> FakeManagedProcess:
        del cwd, environment
        command = tuple(argv)
        self.started_exec_commands.append(command)
        return FakeManagedProcess(command)


class FakeManagedProcess:
    def __init__(self, command: tuple[str, ...]) -> None:
        self.command = command
        self.terminated = False

    def wait(
        self,
        *,
        timeout: float | None = None,
        terminate_grace_seconds: float = 2,
    ) -> CommandResult:
        del timeout, terminate_grace_seconds
        return CommandResult(self.command, 0, "agent complete\n", "")

    def poll(self) -> int | None:
        return -15 if self.terminated else None

    def terminate(self, *, grace_seconds: float = 2) -> CommandResult:
        del grace_seconds
        self.terminated = True
        return CommandResult(self.command, -15, "", "")


def check_lifecycle() -> None:
    """Exercise the real lifecycle without KVM, containerd or a test runner."""
    runner = FakeCtrRunner()
    caps = CtrCapabilities(True, True, True)

    class Interrupted(Exception):
        pass

    for fail in (False, True):
        try:
            with KataTestContainer(PassingRequirements(), runner, caps) as container:
                if not container.is_running():
                    raise RuntimeError("no running task after Kata startup")
                if fail:
                    raise Interrupted()
        except Interrupted:
            pass
        else:
            if fail:
                raise RuntimeError("Kata lifecycle swallowed a scenario failure")
        if runner.containers or runner.tasks or runner.host_processes:
            raise RuntimeError("Kata lifecycle left owned resources after exit")

    foreign = KataTestContainer(PassingRequirements(), runner, caps).start()
    name = foreign.container_id
    runner.containers[name]["io.actrail.test.run"] = "another-run"
    try:
        foreign.close()
    except RuntimeError as error:
        if "not owned by this run" not in str(error):
            raise
    else:
        raise RuntimeError("Kata lifecycle accepted another run's container")
    if name not in runner.tasks or name not in runner.containers:
        raise RuntimeError("Kata lifecycle removed another run's resources")
