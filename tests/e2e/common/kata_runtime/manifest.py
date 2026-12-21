"""Checks specific to Kata regression fixtures, independent of the public CLI."""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any, ClassVar

from v2_artifacts_support.containerd_image import firecracker_workload_reference
from v2_artifacts_support.manifest import (
    RuntimeArtifacts, _artifact_path, _object, _required_object, _required_sha256,
    _required_string, _verified_bundle, verify_file_digest,
)
from v2_artifacts_support.model import GUEST_RELEASE_FILES, HOST_ALERT_DIR, HOST_ALERT_FILES


_FIRECRACKER_XIAOO_PATH = "/opt/actrail-execution/xiaoo-real"


def needs_guest_bundle(*, base: bool, observer: bool, backend: str) -> bool:
    return base or (observer and backend != "firecracker")


@dataclass(frozen=True)
class DeploymentArtifacts(RuntimeArtifacts):
    runtime_only: ClassVar[bool] = False
    guest_bundle: Path | None
    host_bundle: Path | None
    base_image: Path | None
    base_config: Path | None
    xiaoo: Path | None
    preinstalled_xiaoo_path: str | None
    preinstalled_xiaoo_sha256: str | None

    @classmethod
    def extra_assets(
        cls, root, document, images, configs, *, require_xiaoo=False,
        require_preinstalled_xiaoo=False, require_sandbox_observer=False,
    ) -> dict[str, Any]:
        backend = document["backend"]
        observer = document.get("sandbox_observer_enabled", False)
        if require_sandbox_observer and not observer:
            raise RuntimeError("artifact does not contain the Guest system sandbox observer")
        input_files = document["inputs"]["files"]
        cache_key = document["cache_key"]
        workload_image_document = _required_object(document, "workload_image")
        workload_image = _required_string(workload_image_document, "reference")
        guest = host = None
        if needs_guest_bundle(base="base" in configs, observer=observer, backend=backend):
            guest = _guest_bundle(root, document, document["release"])
            if "base" in configs:
                _verify_tls_fixture(guest)
        if observer:
            host = _host_bundle(root, document, document["release"])
        archive_value = workload_image_document.get("archive")
        archive_sha256_value = workload_image_document.get("archive_sha256")
        if (archive_value is None) != (archive_sha256_value is None):
            raise RuntimeError(
                "artifact workload image archive path and digest must be declared "
                "together"
            )
        workload_image_archive = None
        workload_image_archive_sha256 = None
        if archive_value is not None:
            if backend != "firecracker" or not workload_image_document.get("preinstalled_xiaoo_path"):
                raise RuntimeError("only a derived Firecracker workload may supply a packaged archive")
            workload_image_archive = _artifact_path(
                root,
                _required_string(workload_image_document, "archive"),
                kind="file",
            )
            workload_image_archive_sha256 = _required_sha256(
                workload_image_document,
                "archive_sha256",
            )
            verify_file_digest(
                workload_image_archive,
                workload_image_archive_sha256,
                "workload image archive",
            )

        preinstalled_path_value = workload_image_document.get(
            "preinstalled_xiaoo_path"
        )
        preinstalled_sha256_value = workload_image_document.get(
            "preinstalled_xiaoo_sha256"
        )
        if (preinstalled_path_value is None) != (
            preinstalled_sha256_value is None
        ):
            raise RuntimeError(
                "artifact preinstalled xiaoO path and digest must be declared "
                "together"
            )
        preinstalled_xiaoo_path = None
        preinstalled_xiaoo_sha256 = None
        if preinstalled_path_value is not None:
            preinstalled_xiaoo_path = _required_string(
                workload_image_document,
                "preinstalled_xiaoo_path",
            )
            preinstalled_xiaoo_sha256 = _required_sha256(
                workload_image_document,
                "preinstalled_xiaoo_sha256",
            )
            if backend != "firecracker":
                raise RuntimeError(
                    "preinstalled xiaoO workload metadata is only valid for "
                    "Firecracker artifacts"
                )
            if preinstalled_xiaoo_path != _FIRECRACKER_XIAOO_PATH:
                raise RuntimeError(
                    "artifact preinstalled xiaoO path must be "
                    f"{_FIRECRACKER_XIAOO_PATH}"
                )
            if workload_image_archive is None:
                raise RuntimeError(
                    "artifact preinstalled xiaoO requires a workload image archive"
                )
            expected_workload_image = firecracker_workload_reference(cache_key)
            if workload_image != expected_workload_image:
                raise RuntimeError(
                    "artifact preinstalled xiaoO workload image reference does "
                    "not match its cache_key: "
                    f"expected={expected_workload_image} actual={workload_image}"
                )
            _required_sha256(input_files, "workload_image_archive")

        xiaoo_document = document.get("xiaoo")
        xiaoo = None
        xiaoo_sha256 = None
        if xiaoo_document is not None:
            xiaoo_object = _object(xiaoo_document, "xiaoo")
            xiaoo = _artifact_path(
                root,
                _required_string(xiaoo_object, "path"),
                kind="file",
            )
            xiaoo_sha256 = _required_sha256(xiaoo_object, "sha256")
            verify_file_digest(
                xiaoo,
                xiaoo_sha256,
                "xiaoO executable",
            )
            if xiaoo_sha256 != _required_sha256(input_files, "xiaoo"):
                raise RuntimeError("xiaoO does not match the hashed input")
            if not xiaoo.stat().st_mode & 0o111:
                raise RuntimeError(f"xiaoO artifact is not executable: {xiaoo}")
        if require_xiaoo and xiaoo is None:
            raise RuntimeError(
                "artifact manifest does not contain the xiaoO executable"
            )
        if preinstalled_xiaoo_sha256 is not None:
            if xiaoo_sha256 is None:
                raise RuntimeError(
                    "artifact preinstalled xiaoO has no matching xiaoO executable"
                )
            if preinstalled_xiaoo_sha256 != xiaoo_sha256:
                raise RuntimeError(
                    "artifact preinstalled xiaoO digest does not match the "
                    "xiaoO executable"
                )
        if require_preinstalled_xiaoo and preinstalled_xiaoo_path is None:
            raise RuntimeError(
                "artifact manifest does not contain a preinstalled xiaoO "
                "workload image"
            )

        return dict(
            guest_bundle=guest, host_bundle=host, base_image=images.get("base"),
            base_config=configs.get("base"), xiaoo=xiaoo,
            workload_image_archive=workload_image_archive,
            workload_image_archive_sha256=workload_image_archive_sha256,
            preinstalled_xiaoo_path=preinstalled_xiaoo_path,
            preinstalled_xiaoo_sha256=preinstalled_xiaoo_sha256,
        )


def _verify_tls_fixture(guest: Path) -> None:
    # The preparer runs as root. os.access() would test the wrong identity.
    # Require traversal and reads for every class, including a non-owner UID.
    lib = guest / "lib"
    for directory in (guest, lib):
        if not directory.is_dir() or directory.stat().st_mode & 0o111 != 0o111:
            raise RuntimeError(f"TLS fixture directory not traversable: {directory}")
    for path in (guest / "openssl", guest / "openssl.cnf", *lib.iterdir()):
        required = 0o555 if path == guest / "openssl" else 0o444
        if not path.is_file() or path.stat().st_mode & required != required:
            raise RuntimeError(f"TLS fixture missing or inaccessible to workload: {path}")


def _guest_bundle(
    root: Path, document: dict[str, Any], release: dict[str, Any]
) -> Path:
    guest = _required_object(document, "guest_bundle")
    guest_bundle = _verified_bundle(root, guest, "guest")
    for digest_name, filename in GUEST_RELEASE_FILES.items():
        verify_file_digest(
            guest_bundle / filename,
            _required_sha256(release, digest_name),
            f"guest bundle {filename}",
        )
    guest_sb = guest_bundle / "actrail-sb"
    if not guest_sb.stat().st_mode & 0o111:
        raise RuntimeError(f"Guest actrail-sb is not executable: {guest_sb}")

    return guest_bundle


def _host_bundle(root: Path, document: dict[str, Any], release: dict[str, Any]) -> Path:
    host = _required_object(document, "host_bundle")
    host_bundle = _verified_bundle(root, host, "host")
    gateway = host_bundle / "actrail-vsock-gateway"
    gateway_sha256 = _required_sha256(host, "gateway_sha256")
    verify_file_digest(gateway, gateway_sha256, "host bundle gateway")
    if gateway_sha256 != _required_sha256(
        release,
        "actrail_vsock_gateway_sha256",
    ):
        raise RuntimeError(
            "host bundle gateway does not match the current release"
        )
    if not gateway.stat().st_mode & 0o111:
        raise RuntimeError(f"host bundle gateway is not executable: {gateway}")
    plugin_directory = host_bundle / "sandbox-resource-alert"
    for field, name in HOST_ALERT_FILES.items():
        expected = _required_sha256(host, field)
        if expected != document["inputs"]["files"].get(f"tool.{HOST_ALERT_DIR}/{name}"):
            raise RuntimeError(f"host plugin differs from artifact input: {name}")
        verify_file_digest(
            plugin_directory / name,
            expected,
            f"host bundle sandbox resource alert {name}",
        )

    return host_bundle
