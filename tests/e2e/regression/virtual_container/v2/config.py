from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

from tests.e2e.common.core import CommonTestConfig, TestRunDirectories
from tests.e2e.common.kata_runtime.environment import (
    bounded_environment_int,
    positive_environment_int,
)
from tests.e2e.common.kata_runtime.image import PullPolicy

from .constants import CASE_CONSTANTS


@dataclass(frozen=True)
class VirtualContainerConfig(CommonTestConfig):
    scope: str
    runtime_timeout_seconds: int
    ready_timeout_seconds: int
    image: str
    image_pull_policy: PullPolicy
    image_archive: Path | None
    settle_seconds: int
    workload_uid: int
    workload_gid: int
    ctr_runtime: str
    hypervisor: Path | None = None
    search_path: str | None = None
    cni_config: Path | None = None
    collector_traces_file: Path | None = None
    collector_timeout_seconds: int = 30
    network_namespace_helper: Path | None = None

    @classmethod
    def from_environment(
        cls,
        directories: TestRunDirectories,
    ) -> VirtualContainerConfig:
        common = CommonTestConfig.from_environment(directories, "VIRTUAL_CONTAINER")
        _validate_common_timeouts(common)

        scope = os.environ.get("VIRTUAL_CONTAINER_E2E_SCOPE", CASE_CONSTANTS.scope)
        if scope not in {"auto", "all", "contracts"}:
            raise ValueError(
                "VIRTUAL_CONTAINER_E2E_SCOPE must be auto, all or contracts"
            )

        runtime_timeout_seconds = positive_environment_int(
            "VIRTUAL_CONTAINER_E2E_RUNTIME_TIMEOUT_SECONDS",
            str(CASE_CONSTANTS.runtime_timeout_seconds),
        )
        ready_timeout_seconds = positive_environment_int(
            "VIRTUAL_CONTAINER_E2E_READY_TIMEOUT_SECONDS",
            str(CASE_CONSTANTS.ready_timeout_seconds),
        )
        settle_seconds = bounded_environment_int(
            "VIRTUAL_CONTAINER_E2E_SETTLE_SECONDS",
            str(CASE_CONSTANTS.settle_seconds),
            minimum=0,
            maximum=300,
        )
        workload_uid = bounded_environment_int(
            "VIRTUAL_CONTAINER_E2E_WORKLOAD_UID",
            str(CASE_CONSTANTS.workload_uid),
            minimum=0,
            maximum=2147483647,
        )
        workload_gid = bounded_environment_int(
            "VIRTUAL_CONTAINER_E2E_WORKLOAD_GID",
            str(CASE_CONSTANTS.workload_gid),
            minimum=0,
            maximum=2147483647,
        )

        return cls(
            **common.as_kwargs(),
            scope=scope,
            runtime_timeout_seconds=runtime_timeout_seconds,
            ready_timeout_seconds=ready_timeout_seconds,
            image=CASE_CONSTANTS.image,
            image_pull_policy=PullPolicy("never"),
            image_archive=None,
            settle_seconds=settle_seconds,
            workload_uid=workload_uid,
            workload_gid=workload_gid,
            ctr_runtime="io.containerd.kata332.v2",
            collector_timeout_seconds=bounded_environment_int(
                "VIRTUAL_CONTAINER_E2E_COLLECTOR_TIMEOUT_SECONDS",
                "30",
                minimum=1,
                maximum=600,
            ),
        )


def _validate_common_timeouts(config: CommonTestConfig) -> None:
    if config.command_timeout_seconds <= 0:
        raise ValueError(
            "VIRTUAL_CONTAINER_E2E_COMMAND_TIMEOUT_SECONDS must be positive"
        )
    if config.launch_timeout_seconds <= 0:
        raise ValueError(
            "VIRTUAL_CONTAINER_E2E_LAUNCH_TIMEOUT_SECONDS must be positive"
        )
    if config.drain_attempts <= 0 or config.drain_interval_seconds <= 0:
        raise ValueError("VIRTUAL_CONTAINER_E2E drain settings must be positive")
