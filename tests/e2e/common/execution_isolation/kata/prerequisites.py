from __future__ import annotations

import os
import platform

from tests.e2e.common.core import TestResult, TestStatus
from tests.e2e.common.process import CommandRunner, SubprocessRunner

from .backends import ExecutionIsolationBackend
from .config import KataExecutionIsolationConfig


class KataExecutionIsolationPrerequisites:
    """Fail-fast repository checks and skip-only external capability checks."""

    def __init__(
        self,
        config: KataExecutionIsolationConfig,
        runner: CommandRunner | None = None,
    ) -> None:
        self._config = config
        self._backend = ExecutionIsolationBackend(config.BACKEND)
        self._runner = runner

    def check(self, search_path: str) -> TestResult | None:
        return self._release_problem() or self._external_problem(search_path)

    def _release_problem(self) -> TestResult | None:
        required = (
            "actraild",
            "actrailctl",
            "actraild-alert-proxy",
            "actrail-sb",
            "actrail-vsock-gateway",
        )
        missing = [
            self._config.bin_dir / name
            for name in required
            if not (
                (self._config.bin_dir / name).is_file()
                and os.access(self._config.bin_dir / name, os.X_OK)
            )
        ]
        if not missing:
            return None
        return TestResult(
            TestStatus.FAILED,
            self._config.IDENTITY.failure(
                "current release is missing binary artifact(s): "
                + ", ".join(str(path) for path in missing)
            ),
        )

    def _external_problem(self, search_path: str | None = None) -> TestResult | None:
        reasons: list[str] = []
        architecture = platform.machine()
        if architecture not in self._config.SUPPORTED_ARCHITECTURES:
            supported = ", ".join(sorted(self._config.SUPPORTED_ARCHITECTURES))
            reasons.append(
                f"host architecture {architecture} is not one of: {supported}"
            )
        if not reasons:
            backend_problem = self._backend.external_problem(
                self._runner or SubprocessRunner(search_path=search_path),
                self._config.command_timeout_seconds, search_path=search_path,
            )
            if backend_problem is not None:
                reasons.append(backend_problem)
        if not reasons:
            return None
        return TestResult(
            TestStatus.SKIPPED,
            self._config.IDENTITY.failure(
                "external prerequisite unavailable: " + "; ".join(reasons)
            ),
        )
