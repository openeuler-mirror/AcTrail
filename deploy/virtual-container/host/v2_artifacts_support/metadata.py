from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
from pathlib import Path
from typing import Any, TextIO

from . import INSTALLED, OTEL_PLUGIN, TOOLS
from .checksums import sha256_file
from .model import HOST_ALERT_DIR, HOST_ALERT_FILES, PreparationInputs, validate_kata_version
from .runtime_config import runtime_path


def bundle_dependencies(output: str) -> dict[str, Path]:
    """Read NUL-separated (source, destination) pairs. The loader and libc aren't copied."""
    fields = output.removesuffix("\0").split("\0")
    if not output or len(fields) % 2 or not output.endswith("\0"):
        raise RuntimeError("incomplete Guest dependency list")
    dependencies = {}
    for index in range(0, len(fields), 2):
        source, target = fields[index:index + 2]
        key = f"bundle_copy.{target}" if target else f"bundle_dependency.{index // 2}"
        if not source or key in dependencies:
            raise RuntimeError(f"invalid Guest dependency: {key}")
        dependencies[key] = Path(source).resolve(strict=True)
    return dependencies


def build_input_document(inputs: PreparationInputs, *, dependencies: dict[str, Path] | None = None) -> dict[str, Any]:
    inputs.validate()
    files: dict[str, str] = {}
    version = validate_kata_version(inputs.kata_prefix)
    named_inputs = inputs.source_files()
    if dependencies:
        named_inputs.update(dependencies)
    if inputs.virtiofsd is not None:
        named_inputs["virtiofsd"] = inputs.virtiofsd
    if not inputs.runtime_only and inputs.data_kernel_config is not None:
        named_inputs["data_kernel_config"] = inputs.data_kernel_config
    if inputs.jailer is not None:
        named_inputs["jailer"] = inputs.jailer
    if inputs.xiaoo is not None:
        named_inputs["xiaoo"] = inputs.xiaoo
    if inputs.workload_image_archive is not None:
        named_inputs["workload_image_archive"] = inputs.workload_image_archive
    # The base and data profiles usually share the same large source image.
    digests: dict[Path, str] = {}
    for name, path in sorted(named_inputs.items()):
        if path not in digests:
            digests[path] = sha256_file(path)
        files[name] = digests[path]
    for digest_name, filename in inputs.release_files.items():
        files[f"release.{digest_name}"] = sha256_file(inputs.bin_dir / filename)
    for path in sorted(inputs.tool_inputs, key=lambda item: str(item)):
        if path.is_file():
            relative = display_path(path, inputs.repo)
            files[f"tool.{relative}"] = sha256_file(path)
    if inputs.sandbox_observer:
        for name in HOST_ALERT_FILES.values():
            key = f"tool.{HOST_ALERT_DIR}/{name}"
            if key not in files:
                files[key] = sha256_file(inputs.repo / HOST_ALERT_DIR / name)
    return {
        "format": 1,
        "kata_version": version,
        "bundle_environment": {
            name: os.environ.get(name) or default
            for name, default in (
                ("BUNDLE_SYSROOT", "/"), ("BUNDLE_TARGET_GLIBC", ""), ("EBPF_TRANSPORT", "auto"),
            )
        },
        "runtime_only": inputs.runtime_only,
        "profiles": list(inputs.profiles),
        "backend": inputs.backend,
        "runtime": inputs.runtime,
        "otel_endpoint": inputs.otel_endpoint,
        "egress_mode": inputs.egress_mode,
        "vsock_port": inputs.guest_vsock_port,
        "otel_attribute_mode": inputs.otel_attribute_mode,
        "socket_gid": inputs.socket_gid,
        "data_vcpus": inputs.data_vcpus,
        "sandbox_observer": inputs.sandbox_observer,
        "seccomp_notify": inputs.seccomp_notify,
        "workload_image": inputs.workload_image,
        "image_pull_policy": inputs.image_pull_policy,
        "files": files,
        "paths": {
            name: str(path.resolve())
            for name, path in sorted(named_inputs.items())
        },
    }


def cache_key_for(input_document: dict[str, Any]) -> str:
    encoded = json.dumps(
        input_document,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def infer_runtime_path(config: Path, backend: str, key: str) -> Path:
    try:
        return runtime_path(config, backend, key)
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise ValueError(f"cannot read runtime config {config}: {error}") from error


# Files whose content ends up in an artifact: the guest, host and workload
# bundles, the files injected into the Guest images, the Kata configs and the
# manifest writers. Documentation and the builders of the separately
# supplied source Guest image and workload image are not artifact inputs.
_TOOL_INPUT_ROOTS = (
    "guest",
    "workload",
    "vsock-egress/guest-bridge.sh",
    "vsock-egress/systemd/actrail-vsock-guest-bridge.service",
    "host/argparse_types.py",
    "host/prepare-kata-config.py",
    "host/prepare-artifacts.py",
    "host/v2_artifacts.py",
    "host/v2_artifacts_support",
)
_NOT_TOOL_INPUTS = {
    TOOLS / "guest/build-openeuler-image.sh",
    TOOLS / "workload/Containerfile.openEuler",
}


def default_tool_inputs(repo: Path, *, runtime_only: bool = False) -> tuple[Path, ...]:
    roots = [TOOLS / name for name in _TOOL_INPUT_ROOTS]
    if not INSTALLED:
        roots.append(OTEL_PLUGIN)  # Installed templates are already under guest/.
    if not runtime_only:
        roots.append(repo / HOST_ALERT_DIR)
    files: list[Path] = []
    for root in roots:
        if root.is_file():
            candidates = [root]
        elif root.is_dir():
            candidates = [path for path in root.rglob("*") if path.is_file()]
        else:
            continue
        files.extend(
            path
            for path in candidates
            if path.suffix not in {".md", ".pyc"}
            and "__pycache__" not in path.parts
            and path not in _NOT_TOOL_INPUTS
        )
    return tuple(files)


def source_commit(repo: Path, *, log: TextIO | None = None) -> str:
    if INSTALLED:
        return "unknown"
    try:
        result = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD"],
            text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
        )
    except OSError as error:
        reason = str(error)
    else:
        if result.returncode == 0 and result.stdout.strip():
            return result.stdout.strip()
        reason = f"git rev-parse exited {result.returncode}"
    if log is not None:
        print(f"Git revision unavailable: {reason}", file=log)
    return "unknown"


def restore_invoking_user_ownership(
    output_root: Path,
    manifest: Path,
) -> None:
    if INSTALLED or os.geteuid() != 0:
        return
    try:
        uid = int(os.environ["SUDO_UID"])
        gid = int(os.environ["SUDO_GID"])
    except (KeyError, ValueError):
        return
    if uid == 0:
        return
    chown_tree(output_root, uid, gid, recursive=False)
    chown_tree(manifest.parent, uid, gid, recursive=True)


def chown_tree(path: Path, uid: int, gid: int, *, recursive: bool) -> None:
    if not path.exists() and not path.is_symlink():
        return
    if recursive and path.is_dir():
        for directory, directory_names, filenames in os.walk(
            path,
            topdown=False,
            followlinks=False,
        ):
            parent = Path(directory)
            for name in filenames:
                os.chown(parent / name, uid, gid, follow_symlinks=False)
            for name in directory_names:
                os.chown(parent / name, uid, gid, follow_symlinks=False)
    os.chown(path, uid, gid, follow_symlinks=False)


def fsync_tree(directory: Path) -> None:
    for path in directory.rglob("*"):
        if path.is_file():
            with path.open("rb") as source:
                os.fsync(source.fileno())
    descriptor = os.open(directory, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def shell_display(value: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9_./:=+,-]+", value):
        return value
    return json.dumps(value)


def display_path(path: Path, repo: Path) -> str:
    try:
        return path.resolve().relative_to(repo.resolve()).as_posix()
    except ValueError:
        return str(path.resolve())
