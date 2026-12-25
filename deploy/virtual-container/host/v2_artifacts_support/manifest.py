"""Validate a published content-addressed virtual-container artifact."""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import Any, ClassVar, TypeVar

from .checksums import sha256_file
from .metadata import cache_key_for
from .model import EXPECTED_KATA_VERSION, GUEST_RELEASE_FILES, release_files_for
from .runtime_config import (
    REQUIRED_EBPF_KERNEL_CONFIG,
    discover_kernel_config,
    load_hypervisor_table,
    missing_kernel_config_entries,
)


_MANIFEST_LINE = re.compile(r"^([0-9a-fA-F]{64})[ \t]+(.+)$")
_SHA256 = re.compile(r"^[0-9a-f]{64}$")
_EGRESS_MODES = {"network", "vsock-bridge"}
_Artifact = TypeVar("_Artifact", bound="RuntimeArtifacts")


@dataclass(frozen=True)
class RuntimeArtifacts:
    """Launch assets validated before publication or cache reuse."""

    runtime_only: ClassVar[bool] = True
    manifest_format: ClassVar[int] = 2
    manifest: Path
    cache_key: str
    source_commit: str
    backend: str
    runtime: str
    egress_mode: str
    otel_export_enabled: bool
    sandbox_observer_enabled: bool
    workload_bundle: Path | None
    data_image: Path
    data_config: Path
    workload_image: str
    workload_image_archive: Path | None
    workload_image_archive_sha256: str | None

    @classmethod
    def read_manifest(cls, manifest: Path) -> dict[str, Any]:
        """Only known package types and formats are eligible for reuse or repair."""
        document = _read_json_object(manifest, "artifact manifest")
        if document.get("format") != cls.manifest_format:
            raise RuntimeError(f"artifact manifest format must be {cls.manifest_format}")
        if document.get("runtime_only") is not cls.runtime_only:
            raise RuntimeError("runtime-only packages and full V2 test artifacts are not interchangeable")
        return document

    @classmethod
    def load(
        cls: type[_Artifact],
        manifest: Path,
        *,
        bin_dir: Path | None,
        expected_backend: str,
        expected_runtime: str,
        destination: Path | None = None,
        **requirements: bool,
    ) -> _Artifact:
        if not manifest.is_absolute():
            raise ValueError(f"artifact manifest path must be absolute: {manifest}")
        if manifest.is_symlink() or manifest.parent.is_symlink():
            raise RuntimeError(f"artifact manifest or directory is a symlink: {manifest}")
        try:
            manifest = manifest.resolve(strict=True)
        except OSError as error:
            raise RuntimeError(f"artifact manifest is missing: {manifest}") from error
        if not manifest.is_file():
            raise RuntimeError(f"artifact manifest is not a file: {manifest}")
        root = manifest.parent
        # During repair the checked configuration already names the final disk.
        target = destination or root
        document = cls.read_manifest(manifest)
        cache_key = _required_sha256(document, "cache_key")
        if target.name != cache_key:
            raise RuntimeError(
                "artifact digest directory does not match manifest cache_key: "
                f"directory={target.name} cache_key={cache_key}"
            )
        source_commit = _required_string(document, "source_commit")
        backend = _required_string(document, "backend")
        runtime = _required_string(document, "runtime")
        egress_mode_value = document.get("egress_mode", "network")
        if not isinstance(egress_mode_value, str) or not egress_mode_value:
            raise RuntimeError("artifact manifest egress_mode must be a string")
        egress_mode = egress_mode_value
        if egress_mode not in _EGRESS_MODES:
            raise RuntimeError(
                "artifact manifest egress_mode must be network or vsock-bridge"
            )
        otel_export_enabled = document.get("otel_export_enabled", True)
        if not isinstance(otel_export_enabled, bool):
            raise RuntimeError("artifact manifest otel_export_enabled must be boolean")
        if egress_mode == "vsock-bridge" and not otel_export_enabled:
            raise RuntimeError(
                "artifact manifest cannot select vsock-bridge without OTLP export"
            )
        sandbox_observer_enabled = document.get(
            "sandbox_observer_enabled",
            False,
        )
        if not isinstance(sandbox_observer_enabled, bool):
            raise RuntimeError(
                "artifact manifest sandbox_observer_enabled must be boolean"
            )
        if backend != expected_backend:
            raise RuntimeError(
                "artifact backend mismatch: "
                f"expected={expected_backend} actual={backend}"
            )
        if runtime != expected_runtime:
            raise RuntimeError(
                "artifact runtime mismatch: "
                f"expected={expected_runtime} actual={runtime}"
            )

        release = _required_object(document, "release")
        configs = _required_object(document, "runtime_configs")
        release_files = release_files_for(observer=sandbox_observer_enabled, base="base" in configs)
        recorded = _required_object(_required_object(document, "inputs"), "files")
        for digest_name, filename in release_files.items():
            expected = _required_sha256(release, digest_name)
            if expected != recorded.get(f"release.{digest_name}"):
                raise RuntimeError(f"release digest differs from artifact input: {filename}")
            if bin_dir is not None:
                verify_file_digest(bin_dir / filename, expected, f"current release {filename}")

        workload_bundle = None
        if backend != "firecracker":
            workload = _required_object(document, "workload_bundle")
            workload_bundle = _verified_bundle(root, workload, "workload")
            _validate_workload_clients(workload_bundle, release, document["inputs"])
            workload_actrailctl = workload_bundle / "bin/actrailctl"
            workload_actrailctl_sha256 = _required_sha256(
                workload,
                "actrailctl_sha256",
            )
            verify_file_digest(
                workload_actrailctl,
                workload_actrailctl_sha256,
                "workload bundle actrailctl",
            )
            if workload_actrailctl_sha256 != _required_sha256(
                release,
                "actrailctl_sha256",
            ):
                raise RuntimeError(
                    "workload bundle actrailctl does not match the current release"
                )

        images = _required_object(document, "images")
        integrity = _required_object(document, "integrity")
        profiles = ("base", "data") if "base" in configs else ("data",)
        if cls.runtime_only and (profiles != ("data",) or backend == "firecracker" or sandbox_observer_enabled):
            raise RuntimeError("invalid deployment package")
        inputs = _required_object(document, "inputs")
        if inputs.get("runtime_only") is not cls.runtime_only or cache_key_for(inputs) != cache_key:
            raise RuntimeError("manifest inputs do not match the artifact cache_key")
        for key in ("backend", "runtime", "egress_mode", "vsock_port", "otel_attribute_mode", "seccomp_notify"):
            if document.get(key) != inputs.get(key):
                raise RuntimeError(f"manifest {key} differs from artifact inputs")
        if (sandbox_observer_enabled is not inputs.get("sandbox_observer")
                or otel_export_enabled != bool(inputs.get("otel_endpoint"))):
            raise RuntimeError("manifest services differ from artifact inputs")
        if inputs.get("profiles") != list(profiles) or set(images) != set(configs) or set(configs) != set(profiles):
            raise RuntimeError("artifact roles do not match inputs")
        image_paths = {
            name: _artifact_path(root, _required_string(images, name), kind="file")
            for name in profiles
        }
        config_paths = {
            name: _artifact_path(root, _required_string(configs, name), kind="file")
            for name in profiles
        }
        for config in config_paths.values():
            relative = config.relative_to(root).as_posix()
            verify_file_digest(config, _required_sha256(integrity, relative), f"runtime config {relative}")
        for image in set(image_paths.values()):
            relative = image.relative_to(root).as_posix()
            verify_file_digest(image, _required_sha256(integrity, relative), f"guest image {relative}")
        if cls.runtime_only and (
            image_paths["data"] != root / "guest.img"
            or config_paths["data"] != root / "configuration-data.toml"
            or workload_bundle != root / "workload-bundle"
        ):
            raise RuntimeError("unexpected deployment package layout")
        if inputs.get("kata_version") != EXPECTED_KATA_VERSION:
            raise RuntimeError("artifact was prepared for an unverified Kata release")
        if inputs.get("format") != 1:
            raise RuntimeError("artifact manifest inputs format must be 1")
        input_files = _required_object(inputs, "files")
        input_paths = _required_object(inputs, "paths")
        runtime_input_names = ["hypervisor", *(f"{name}_kernel" for name in profiles)]
        if backend != "firecracker":
            runtime_input_names.append("virtiofsd")
        else:
            runtime_input_names.append("jailer")
        if not cls.runtime_only:
            runtime_input_names.append("data_kernel_config")
        runtime_inputs = {
            name: _verified_external_input(input_files, input_paths, name)
            for name in runtime_input_names
        }
        if "data_kernel_config" in runtime_inputs:
            data_kernel_config = runtime_inputs["data_kernel_config"]
            discovered_config = discover_kernel_config(
                runtime_inputs["data_kernel"]
            )
            if (
                discovered_config is None
                or discovered_config.resolve() != data_kernel_config
            ):
                raise RuntimeError(
                    "artifact data_kernel_config does not match the data "
                    f"kernel: kernel={runtime_inputs['data_kernel']} "
                    f"config={data_kernel_config}"
                )
            try:
                configured_lines = data_kernel_config.read_text(
                    encoding="utf-8"
                ).splitlines()
            except OSError as error:
                raise RuntimeError(
                    "cannot read artifact data kernel config "
                    f"{data_kernel_config}: {error}"
                ) from error
            missing = missing_kernel_config_entries(
                configured_lines,
                REQUIRED_EBPF_KERNEL_CONFIG,
            )
            if missing:
                raise RuntimeError(
                    "artifact sandbox observer data kernel config is missing "
                    f"required eBPF capabilities: {', '.join(missing)}"
                )
        for name in profiles:
            _verify_runtime_config_assets(
                config_paths[name],
                backend=backend,
                profile=name,
                expected_image=target / image_paths[name].relative_to(root),
                expected_hypervisor=runtime_inputs["hypervisor"],
                expected_kernel=runtime_inputs[f"{name}_kernel"],
                expected_virtiofsd=runtime_inputs.get("virtiofsd"),
                expected_jailer=runtime_inputs.get("jailer"),
            )
        workload_image_document = _required_object(document, "workload_image")
        workload_image = _required_string(workload_image_document, "reference")
        derived = backend == "firecracker" and workload_image_document.get("preinstalled_xiaoo_path")
        if not derived and workload_image != inputs.get("workload_image"):
            raise RuntimeError("workload image reference differs from artifact inputs")
        assets = cls.extra_assets(root, document, image_paths, config_paths, **requirements)
        registered = {manifest, *image_paths.values(), *config_paths.values()}
        if workload_bundle:
            registered.add(workload_bundle)
        registered.update(item for item in assets.values() if isinstance(item, Path))
        if set(root.iterdir()) != registered or any(path.is_mount() for path in registered):
            raise RuntimeError(f"unclassified or mounted artifact content: {root}")
        return cls(
            manifest=manifest,
            cache_key=cache_key,
            source_commit=source_commit,
            backend=backend,
            runtime=runtime,
            egress_mode=egress_mode,
            otel_export_enabled=otel_export_enabled,
            sandbox_observer_enabled=sandbox_observer_enabled,
            workload_bundle=workload_bundle,
            data_image=image_paths["data"],
            data_config=config_paths["data"],
            workload_image=workload_image,
            **assets,
        )

    @classmethod
    def extra_assets(cls, root, document, images, configs) -> dict[str, Any]:
        return dict(workload_image_archive=None, workload_image_archive_sha256=None)


def verify_guest_inputs(bundle: Path, files: dict[str, str], *, otel_source: str) -> None:
    """Check staged bytes before the injector consumes the temporary Guest bundle."""
    for digest, name in GUEST_RELEASE_FILES.items():
        key = f"release.{digest}"
        if key in files:
            verify_file_digest(bundle / name, files[key], f"Guest {name}")
    _verify_bundle_copies(bundle, files, workload=False)
    # The bundle's own manifest describes what was copied, which may differ
    # from the source or RPM templates hashed before the build started.
    for name in ("otel-http.config.toml", "otel-http.plugin.toml", "otel-http.config.v1.schema.json"):
        digest = _required_sha256(files, f"tool.{otel_source}/{name}")
        verify_file_digest(bundle / "plugins/otel-http" / name, digest, f"Guest {name}")


def _verify_bundle_copies(bundle: Path, files: dict[str, str], *, workload: bool) -> None:
    expected = {
        key.removeprefix("bundle_copy."): digest
        for key, digest in files.items() if key.startswith("bundle_copy.")
    }
    actual = {f"lib/{path.name}" for path in (bundle / "lib").iterdir()}
    if workload:
        # Workloads mount the private libraries plus the release TLS probe, without openssl.
        expected.pop("openssl", None)
        actual.discard("lib/libactrail_tls_payload_probe_sync.so")
    elif (bundle / "openssl").exists():
        actual.add("openssl")
    label = "workload" if workload else "Guest"
    if actual != expected.keys():
        changed = sorted(actual ^ expected.keys())
        raise RuntimeError(f"{label} dependency set changed after hashing: {changed}")
    for name, digest in expected.items():
        verify_file_digest(bundle / name, digest, f"{label} dependency {name}")


def _validate_workload_clients(bundle: Path, release: dict[str, Any], inputs: dict[str, Any]) -> None:
    for name in ("cli/actrailctl", "bin/actrailctl", "bin/actrailctl-private", "bin/verify-interface"):
        executable = bundle / name
        mode = executable.stat().st_mode if executable.is_file() else 0
        if mode & 0o022 or mode & 0o555 != 0o555:
            raise RuntimeError(f"missing, writable or non-executable workload client: {executable}")
    # A workload may match the owner or group after sudo ownership restoration.
    # Its launcher reads MANIFEST.sha256 and every listed file.
    for path in (bundle, *bundle.rglob("*")):
        mode = path.stat().st_mode
        required = 0o111 if path.is_dir() else 0o444
        if mode & 0o022 or mode & required != required:
            raise RuntimeError(f"inaccessible or writable workload asset: {path}")
    interface = bundle / "WORKLOAD-INTERFACE"
    config = bundle / "etc/actrail/operator.conf"
    if not config.is_file():
        raise RuntimeError(f"missing workload configuration: {config}")
    settings = dict(line.split("=", 1) for line in interface.read_text(encoding="utf-8").splitlines())
    if (not settings.get("program_interpreter", "").startswith("/")
            or settings.get("socket_gid") != str(inputs.get("socket_gid"))
            or settings.get("seccomp_notify") != inputs.get("seccomp_notify")):
        raise RuntimeError(f"workload interface differs from deployment inputs: {interface}")
    verify_file_digest(
        bundle / "lib/libactrail_tls_payload_probe_sync.so",
        _required_sha256(release, "tls_probe_sha256"), "workload TLS probe",
    )
    _verify_bundle_copies(bundle, inputs["files"], workload=True)


def _verified_bundle(root: Path, entry: dict[str, Any], name: str) -> Path:
    directory = _artifact_path(root, _required_string(entry, "path"), kind="directory")
    manifest = directory / "MANIFEST.sha256"
    verify_file_digest(
        manifest, _required_sha256(entry, "manifest_sha256"), f"{name} bundle manifest"
    )
    verify_directory_manifest(directory, manifest)
    return directory


def verify_directory_manifest(directory: Path, manifest: Path) -> str:
    try:
        content = manifest.read_bytes()
        lines = content.decode("utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as error:
        raise RuntimeError(
            f"cannot read artifact manifest {manifest}: {error}"
        ) from error
    if not lines:
        raise RuntimeError(f"artifact manifest is empty: {manifest}")
    root = directory.resolve()
    if manifest.is_symlink():
        raise RuntimeError(f"bundle manifest is a symlink: {manifest}")
    expected_paths = {manifest.relative_to(directory)}
    # A statically linked Guest may have an empty private library directory.
    if (directory / "lib").is_dir():
        expected_paths.add(Path("lib"))
    for line_number, line in enumerate(lines, start=1):
        match = _MANIFEST_LINE.fullmatch(line)
        if match is None:
            raise RuntimeError(
                f"invalid artifact manifest line {line_number}: {manifest}"
            )
        expected, raw_path = match.groups()
        raw_path = raw_path.removeprefix("*")
        relative = PurePosixPath(raw_path)
        if relative.parts[:1] == (".",):
            relative = PurePosixPath(*relative.parts[1:])
        if relative.is_absolute() or not relative.parts or ".." in relative.parts:
            raise RuntimeError(
                f"unsafe artifact path on line {line_number}: {raw_path}"
            )
        candidate = directory.joinpath(*relative.parts)
        try:
            resolved = candidate.resolve(strict=True)
        except OSError as error:
            raise RuntimeError(
                f"artifact listed by manifest is missing: {candidate}"
            ) from error
        local = candidate.relative_to(directory)
        if local in expected_paths:
            raise RuntimeError(f"duplicate bundle path: {local}")
        expected_paths.add(local)
        expected_paths.update(p for p in local.parents if p != Path("."))
        if root / local != resolved or root not in resolved.parents:
            raise RuntimeError(f"artifact path escapes bundle: {candidate}")
        if not resolved.is_file():
            raise RuntimeError(f"artifact path is not a file: {candidate}")
        actual = sha256_file(resolved)
        if actual.lower() != expected.lower():
            raise RuntimeError(
                f"artifact checksum mismatch: {candidate} "
                f"expected={expected} actual={actual}"
            )
    # Account for every child, including unlisted directories, before reuse or GC.
    for member in directory.rglob("*"):
        if (member.is_symlink() or member.is_mount()
                or member.relative_to(directory) not in expected_paths):
            raise RuntimeError(f"unclassified bundle content: {member}")
    return hashlib.sha256(content).hexdigest()


def _read_json_object(path: Path, name: str) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RuntimeError(f"cannot read {name} {path}: {error}") from error
    return _object(value, name)


def _object(value: Any, name: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise RuntimeError(f"{name} must be a JSON object")
    return value


def _required_object(document: dict[str, Any], name: str) -> dict[str, Any]:
    if name not in document:
        raise RuntimeError(f"artifact manifest is missing object: {name}")
    return _object(document[name], name)


def _required_string(document: dict[str, Any], name: str) -> str:
    value = document.get(name)
    if not isinstance(value, str) or not value:
        raise RuntimeError(f"artifact manifest field {name} must be a string")
    return value


def _required_sha256(document: dict[str, Any], name: str) -> str:
    value = _required_string(document, name).lower()
    if _SHA256.fullmatch(value) is None:
        raise RuntimeError(
            f"artifact manifest field {name} must be a SHA-256 digest"
        )
    return value


def _artifact_path(root: Path, raw_path: str, *, kind: str) -> Path:
    relative = PurePosixPath(raw_path)
    if relative.is_absolute() or not relative.parts or ".." in relative.parts:
        raise RuntimeError(f"unsafe artifact path: {raw_path}")
    candidate = root.joinpath(*relative.parts)
    try:
        resolved = candidate.resolve(strict=True)
    except OSError as error:
        raise RuntimeError(f"artifact path is missing: {candidate}") from error
    if resolved != candidate or root not in resolved.parents:
        raise RuntimeError(f"unsafe artifact path escapes digest directory: {raw_path}")
    if kind == "file" and not resolved.is_file():
        raise RuntimeError(f"artifact path is not a file: {resolved}")
    if kind == "directory" and not resolved.is_dir():
        raise RuntimeError(f"artifact path is not a directory: {resolved}")
    return resolved


def verify_file_digest(path: Path, expected: str, label: str) -> None:
    if not path.is_file():
        raise RuntimeError(f"{label} is missing: {path}")
    actual = sha256_file(path)
    if actual != expected:
        raise RuntimeError(
            f"{label} checksum mismatch: expected={expected} actual={actual}"
        )


def _verify_runtime_config_assets(
    config: Path,
    *,
    backend: str,
    profile: str,
    expected_image: Path,
    expected_hypervisor: Path,
    expected_kernel: Path,
    expected_virtiofsd: Path | None,
    expected_jailer: Path | None,
) -> None:
    try:
        settings = load_hypervisor_table(config, backend)
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise RuntimeError(f"cannot read runtime config {config}: {error}") from error
    image = _absolute_runtime_path(config, settings, "image")
    if image != expected_image.resolve():
        raise RuntimeError(
            f"runtime config {config} does not reference its manifest image: "
            f"configured={image} expected={expected_image}"
        )
    hypervisor = _absolute_runtime_path(config, settings, "path")
    kernel = _absolute_runtime_path(config, settings, "kernel")
    _verify_expected_runtime_path(config, "path", hypervisor, expected_hypervisor)
    _verify_executable(hypervisor, "runtime hypervisor")
    _verify_expected_runtime_path(
        config,
        f"{profile} kernel",
        kernel,
        expected_kernel,
    )
    if expected_virtiofsd is not None:
        virtiofsd = _absolute_runtime_path(
            config,
            settings,
            "virtio_fs_daemon",
        )
        _verify_expected_runtime_path(
            config,
            "virtio_fs_daemon",
            virtiofsd,
            expected_virtiofsd,
        )
        _verify_executable(virtiofsd, "runtime virtiofsd")
    if expected_jailer is not None:
        jailer = _absolute_runtime_path(config, settings, "jailer_path")
        _verify_expected_runtime_path(
            config,
            "jailer_path",
            jailer,
            expected_jailer,
        )
        _verify_executable(jailer, "runtime Firecracker jailer")
        valid_jailer_paths = _absolute_runtime_path_list(
            config,
            settings,
            "valid_jailer_paths",
        )
        if valid_jailer_paths != [expected_jailer.resolve()]:
            raise RuntimeError(
                f"runtime config {config} does not restrict valid_jailer_paths "
                "to its manifest jailer: "
                f"configured={valid_jailer_paths} "
                f"expected={[expected_jailer.resolve()]}"
            )


def _verified_external_input(
    input_files: dict[str, Any],
    input_paths: dict[str, Any],
    name: str,
) -> Path:
    expected = _required_sha256(input_files, name)
    path = Path(_required_string(input_paths, name)).expanduser()
    if not path.is_absolute():
        raise RuntimeError(f"artifact input path must be absolute: {name}={path}")
    verify_file_digest(path, expected, f"runtime input {name}")
    return path.resolve()


def _verify_expected_runtime_path(
    config: Path,
    name: str,
    configured: Path,
    expected: Path,
) -> None:
    if configured != expected:
        raise RuntimeError(
            f"runtime config {config} does not reference manifest input {name}: "
            f"configured={configured} expected={expected}"
        )


def _absolute_runtime_path(
    config: Path,
    settings: dict[str, Any],
    name: str,
) -> Path:
    raw_path = settings.get(name)
    if not isinstance(raw_path, str) or not raw_path:
        raise RuntimeError(
            f"runtime config does not define {name} in its hypervisor section: "
            f"{config}"
        )
    path = Path(raw_path)
    if not path.is_absolute():
        raise RuntimeError(
            f"runtime config {config} defines a non-absolute {name}: {raw_path}"
        )
    return path.resolve(strict=False)


def _absolute_runtime_path_list(
    config: Path,
    settings: dict[str, Any],
    name: str,
) -> list[Path]:
    raw_paths = settings.get(name)
    if not isinstance(raw_paths, list) or not raw_paths:
        raise RuntimeError(
            f"runtime config does not define a non-empty {name} list in its "
            f"hypervisor section: {config}"
        )
    paths: list[Path] = []
    for raw_path in raw_paths:
        if not isinstance(raw_path, str) or not raw_path:
            raise RuntimeError(
                f"runtime config {config} defines an invalid {name} entry: "
                f"{raw_path!r}"
            )
        path = Path(raw_path)
        if not path.is_absolute():
            raise RuntimeError(
                f"runtime config {config} defines a non-absolute {name} entry: "
                f"{raw_path}"
            )
        paths.append(path.resolve(strict=False))
    return paths


def _verify_executable(path: Path, label: str) -> None:
    if not path.stat().st_mode & 0o111:
        raise RuntimeError(f"{label} is not executable: {path}")
