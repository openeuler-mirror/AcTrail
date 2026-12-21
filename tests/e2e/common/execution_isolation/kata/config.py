from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path
from typing import ClassVar, Self

from tests.e2e.common.core import CommonTestConfig, TestRunDirectories
from tests.e2e.common.kata_runtime.environment import (
    absolute_path,
    bounded_environment_int,
    positive_environment_int,
)
from tests.e2e.common.kata_runtime.image import PullPolicy

from .identity import ExecutionIsolationIdentity

from .constants import CASE_CONSTANTS


@dataclass(frozen=True)
class KataExecutionIsolationConfig(CommonTestConfig):
    CONFIG_NAMESPACE: ClassVar[str]
    ENVIRONMENT_PREFIX: ClassVar[str]
    BACKEND: ClassVar[str]
    DEFAULT_VM_ROOT: ClassVar[str]
    SUPPORTED_ARCHITECTURES: ClassVar[frozenset[str]]
    IDENTITY: ClassVar[type[ExecutionIsolationIdentity]]

    ctr_runtime: str
    image: str
    image_pull_policy: PullPolicy
    image_archive: Path | None
    vm_root: Path
    vsock_host_cid: int
    vsock_port: int
    runtime_timeout_seconds: int
    ready_timeout_seconds: int
    root_discovery_settle_seconds: int
    workload_uid: int
    workload_gid: int

    @classmethod
    def from_environment(
        cls,
        directories: TestRunDirectories,
    ) -> Self:
        common = CommonTestConfig.from_environment(
            directories,
            cls.CONFIG_NAMESPACE,
        )
        prefix = cls.ENVIRONMENT_PREFIX
        return cls(
            **common.as_kwargs(),
            ctr_runtime="io.containerd.kata332.v2",
            image=CASE_CONSTANTS.image,
            image_pull_policy=PullPolicy("never"),
            image_archive=None,
            vm_root=absolute_path(
                os.environ.get(f"{prefix}VM_ROOT", cls.DEFAULT_VM_ROOT),
                f"{prefix}VM_ROOT",
            ),
            vsock_host_cid=bounded_environment_int(
                f"{prefix}VSOCK_HOST_CID",
                str(CASE_CONSTANTS.vsock_host_cid),
                minimum=0,
                maximum=4_294_967_294,
            ),
            vsock_port=bounded_environment_int(
                f"{prefix}VSOCK_PORT",
                str(CASE_CONSTANTS.vsock_port),
                minimum=1027,
                maximum=65535,
            ),
            runtime_timeout_seconds=positive_environment_int(
                f"{prefix}RUNTIME_TIMEOUT_SECONDS",
                str(CASE_CONSTANTS.runtime_timeout_seconds),
            ),
            ready_timeout_seconds=positive_environment_int(
                f"{prefix}READY_TIMEOUT_SECONDS",
                str(CASE_CONSTANTS.ready_timeout_seconds),
            ),
            root_discovery_settle_seconds=positive_environment_int(
                f"{prefix}ROOT_DISCOVERY_SETTLE_SECONDS",
                str(CASE_CONSTANTS.root_discovery_settle_seconds),
            ),
            workload_uid=bounded_environment_int(
                f"{prefix}WORKLOAD_UID",
                str(CASE_CONSTANTS.workload_uid),
                minimum=0,
                maximum=2147483647,
            ),
            workload_gid=bounded_environment_int(
                f"{prefix}WORKLOAD_GID",
                str(CASE_CONSTANTS.workload_gid),
                minimum=0,
                maximum=2147483647,
            ),
        )
