from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

from tests.e2e.common.kata_runtime import DeploymentArtifacts
from tests.e2e.common.kata_runtime.backend import require_data_config
from tests.e2e.common.core import TestResult, TestStatus

from .config import VirtualContainerConfig


@dataclass(frozen=True)
class ResolvedBackend:
    name: str
    base_config: Path
    data_config: Path


class VirtualContainerPrerequisites:
    def __init__(self, config: VirtualContainerConfig) -> None:
        self._config = config

    def release_problem(self) -> TestResult | None:
        required = (
            "actraild",
            "actrailctl",
            "actrail-sb",
            "actrailviewer",
            "libactrail_tls_payload_probe_sync.so",
        )
        missing = [
            self._config.bin_dir / name
            for name in required
            if not (self._config.bin_dir / name).is_file()
        ]
        if not missing:
            return None
        return TestResult(
            TestStatus.FAILED,
            "required AcTrail release artifact(s) missing: "
            + ", ".join(str(path) for path in missing),
        )

    @staticmethod
    def resolve_backend(deployment: DeploymentArtifacts) -> ResolvedBackend:
        if deployment.base_config is None or deployment.guest_bundle is None:
            raise RuntimeError("interface and TLS tests require Base and Guest fixtures")
        require_data_config(deployment.data_config, deployment.backend)
        return ResolvedBackend(deployment.backend, deployment.base_config, deployment.data_config)
