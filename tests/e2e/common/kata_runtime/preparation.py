"""Prepare the fixtures shared by Kata interface, concurrency and isolation cases."""

from __future__ import annotations

import os
import shutil
from pathlib import Path
from typing import TYPE_CHECKING, Any

from v2_artifacts import ArtifactPreparer
from .manifest import DeploymentArtifacts, needs_guest_bundle
from v2_artifacts_support.manifest import verify_file_digest
from v2_artifacts_support.model import HOST_ALERT_DIR, HOST_ALERT_FILES

from .checksums import sha256_file

if TYPE_CHECKING:
    from .firecracker_image import PreparedWorkloadImage


class RegressionArtifactPreparer(ArtifactPreparer):
    artifact_type = DeploymentArtifacts
    ready_marker = "ACTRAIL_V2_ARTIFACTS_READY"
    missing_image_hint = (
        "build and import the image into containerd namespace default "
        "(see docs/zh/operations/deployment/virtual_container.md, section 3.7)"
    )

    @staticmethod
    def extra_tool_inputs(repo: Path, backend: str) -> tuple[Path, ...]:
        shared = repo / "tests/e2e/common/kata_runtime"
        files = (shared / "preparation.py", shared / "manifest.py", shared / "local_inputs.py")
        if backend == "firecracker":
            files += (shared / "firecracker_image.py",)
        return files

    def _finish_package(self, staging: Path, document: dict[str, Any]) -> None:
        guest = staging / "guest-bundle"
        if needs_guest_bundle(
            base="base" in self.inputs.profiles, observer=self.inputs.sandbox_observer,
            backend=self.inputs.backend,
        ):
            document["guest_bundle"] = {
                "path": guest.name,
                "manifest_sha256": sha256_file(guest / "MANIFEST.sha256"),
            }
        else:
            shutil.rmtree(guest)
        if self.inputs.sandbox_observer:
            host = staging / "host-bundle"
            self._prepare_host_bundle(host, document["inputs"]["files"])
            document["host_bundle"] = {
                "path": host.name,
                "manifest_sha256": sha256_file(host / "MANIFEST.sha256"),
                "gateway_sha256": sha256_file(host / "actrail-vsock-gateway"),
                **{
                    field: document["inputs"]["files"][f"tool.{HOST_ALERT_DIR}/{name}"]
                    for field, name in HOST_ALERT_FILES.items()
                },
            }
        if self.inputs.xiaoo is not None:
            shutil.copy2(self.inputs.xiaoo, staging / "xiaoo")
            (staging / "xiaoo").chmod(0o755)
            document["xiaoo"] = {
                "path": "xiaoo",
                "sha256": sha256_file(staging / "xiaoo"),
            }
        image = self._prepare_workload_image(staging, document["cache_key"], document["inputs"])
        if image is not None:
            document["workload_image"] = {
                "reference": image.reference,
                "archive": image.archive.name,
                "archive_sha256": image.archive_sha256,
                "preinstalled_xiaoo_path": image.xiaoo_path,
                "preinstalled_xiaoo_sha256": image.xiaoo_sha256,
            }

    def _prepare_host_bundle(self, output: Path, files: dict[str, str]) -> None:
        output.mkdir()
        source = self.inputs.bin_dir / "actrail-vsock-gateway"
        destination = output / source.name
        shutil.copy2(source, destination)
        destination.chmod(0o755)
        plugin_source = self.inputs.repo / HOST_ALERT_DIR
        plugin_output = output / "sandbox-resource-alert"
        plugin_output.mkdir()
        for name in HOST_ALERT_FILES.values():
            shutil.copy2(plugin_source / name, plugin_output / name)
            verify_file_digest(plugin_output / name, files[f"tool.{HOST_ALERT_DIR}/{name}"], name)
        manifest = output / "MANIFEST.sha256"
        lines = []
        for path in sorted(output.rglob("*")):
            if not path.is_file() or path == manifest:
                continue
            relative = path.relative_to(output).as_posix()
            lines.append(f"{sha256_file(path)}  ./{relative}\n")
        manifest.write_text("".join(lines), encoding="utf-8")
        manifest.chmod(0o644)

    def _validate_published(self, manifest: Path, *, destination: Path | None = None) -> DeploymentArtifacts:
        return DeploymentArtifacts.load(
            manifest, destination=destination,
            bin_dir=self.inputs.bin_dir,
            expected_backend=self.inputs.backend,
            expected_runtime=self.inputs.runtime,
            require_sandbox_observer=self.inputs.sandbox_observer,
            require_xiaoo=self.inputs.xiaoo is not None,
            require_preinstalled_xiaoo=(
                self.inputs.backend == "firecracker" and self.inputs.xiaoo is not None
            ),
        )

    def _prepare_workload_image(
        self,
        staging: Path,
        cache_key: str,
        input_document: dict[str, Any],
    ) -> PreparedWorkloadImage | None:
        if (
            self.inputs.backend != "firecracker"
            or self.inputs.xiaoo is None
            or self.inputs.workload_image_archive is None
        ):
            return None
        from .firecracker_image import prepare_firecracker_workload_image

        files = input_document.get("files")
        if not isinstance(files, dict):
            raise RuntimeError("artifact input file digests are missing")
        archive_sha256 = files.get("workload_image_archive")
        xiaoo_sha256 = files.get("xiaoo")
        if not isinstance(archive_sha256, str) or not isinstance(
            xiaoo_sha256,
            str,
        ):
            raise RuntimeError(
                "Firecracker workload image input digests are missing"
            )
        machine = os.uname().machine.lower()
        expected_architecture = {
            "aarch64": "arm64",
            "x86_64": "amd64",
        }.get(machine, machine)
        prepared = prepare_firecracker_workload_image(
            self.inputs.workload_image_archive,
            staging / "xiaoo",
            staging / "workload-image-firecracker.docker.tar",
            cache_key,
            source_reference=self.inputs.workload_image,
            source_archive_sha256=archive_sha256,
            xiaoo_sha256=xiaoo_sha256,
            expected_architecture=expected_architecture,
        )
        if prepared.xiaoo_sha256 != xiaoo_sha256:
            raise RuntimeError(
                "prepared Firecracker workload image xiaoO digest does not "
                "match the artifact inputs"
            )
        return prepared
