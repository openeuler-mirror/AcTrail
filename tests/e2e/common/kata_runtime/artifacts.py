"""Artifact checks used by the Kata lifecycle manager."""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

from v2_artifacts_support.manifest import verify_directory_manifest

from .requirements import ArtifactRequirement, PreparePolicy


@dataclass(frozen=True)
class DirectoryManifestRequirement:
    directory: Path

    def ensure(self, policy: PreparePolicy) -> None:
        if not self.directory.is_absolute():
            raise ValueError(f"artifact directory must be absolute: {self.directory}")
        verify_directory_manifest(self.directory, self.directory / "MANIFEST.sha256")


@dataclass(frozen=True)
class CompositeArtifactRequirement:
    requirements: tuple[ArtifactRequirement, ...]

    def ensure(self, policy: PreparePolicy) -> None:
        for requirement in self.requirements:
            requirement.ensure(policy)
