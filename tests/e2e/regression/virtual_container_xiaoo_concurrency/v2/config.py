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
class VirtualContainerXiaooConcurrencyConfig(CommonTestConfig):
    backend: str
    ctr_runtime: str
    image_pull_policy: PullPolicy
    image_archive: Path | None
    opencode_free_model: str | None
    runtime_timeout_seconds: int
    ready_timeout_seconds: int
    overlap_timeout_seconds: int
    workload_uid: int
    workload_gid: int

    @classmethod
    def from_environment(
        cls,
        directories: TestRunDirectories,
    ) -> VirtualContainerXiaooConcurrencyConfig:
        common = CommonTestConfig.from_environment(
            directories,
            "VIRTUAL_CONTAINER_XIAOO_CONCURRENCY",
        )
        prefix = "VIRTUAL_CONTAINER_XIAOO_CONCURRENCY_E2E_"
        opencode_free_model = os.environ.get(
            f"{prefix}OPENCODE_FREE_MODEL",
            "",
        ).strip()
        if opencode_free_model and not (
            opencode_free_model.startswith("opencode/")
            and opencode_free_model.endswith("-free")
        ):
            raise ValueError(
                f"{prefix}OPENCODE_FREE_MODEL must use an "
                "opencode/*-free model"
            )

        return cls(
            **common.as_kwargs(),
            backend=CASE_CONSTANTS.backend,
            ctr_runtime="io.containerd.kata332.v2",
            image_pull_policy=PullPolicy("never"),
            image_archive=None,
            opencode_free_model=opencode_free_model or None,
            runtime_timeout_seconds=positive_environment_int(
                f"{prefix}RUNTIME_TIMEOUT_SECONDS",
                str(CASE_CONSTANTS.runtime_timeout_seconds),
            ),
            ready_timeout_seconds=positive_environment_int(
                f"{prefix}READY_TIMEOUT_SECONDS",
                str(CASE_CONSTANTS.ready_timeout_seconds),
            ),
            overlap_timeout_seconds=positive_environment_int(
                f"{prefix}OVERLAP_TIMEOUT_SECONDS",
                str(CASE_CONSTANTS.overlap_timeout_seconds),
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
