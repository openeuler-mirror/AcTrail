"""Shared Kata build options and artifact preparation."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from argparse_types import positive_int
from v2_artifacts import ArtifactPreparer

from . import BIN_DIR, ROOT, STATE_DIR
from .backend import kata_backend, shared_filesystem_backends
from .metadata import default_tool_inputs, infer_runtime_path
from .model import PreparationInputs


CURRENT_LINKS = STATE_DIR / "current"


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(
        description="Prepare a Kata deployment package from installed or prebuilt AcTrail binaries.",
        allow_abbrev=False,
    )
    result.add_argument("--backend", choices=shared_filesystem_backends(), default="stratovirt")
    # Both pairs appeared in the original network and vsock deployment guides.
    for role in ("base", "data"):
        for key in ("image-source", "config-source", "kernel"):
            result.add_argument(f"--{role}-{key}", type=Path, help=argparse.SUPPRESS)
    result.add_argument("--data-vcpus", type=positive_int, help=argparse.SUPPRESS)
    result.add_argument("--image-source", type=Path,
                        help="Guest image to copy and inject, built by guest/build-openeuler-image.sh")
    add_build_options(result)
    return result


def add_build_options(result: argparse.ArgumentParser) -> None:
    result.add_argument("--runtime", default="io.containerd.kata332.v2")
    result.add_argument("--kata-prefix", type=Path, default=Path("/opt/kata"))
    result.add_argument("--config-source", type=Path)
    result.add_argument("--hypervisor", type=Path)
    result.add_argument("--kernel", type=Path)
    result.add_argument("--virtiofsd", type=Path)
    result.add_argument("--bin-dir", type=Path, default=BIN_DIR)
    result.add_argument("--output-root", type=Path, default=STATE_DIR / "artifacts")
    result.add_argument(
        "--activate", action="store_true",
        help="after preparation, point current/<backend>-<network|vsock> at this package",
    )
    result.add_argument(
        "--workload-image",
        default="docker.io/library/actrail-openeuler-workload:24.03",
    )
    result.add_argument("--workload-image-archive", type=Path)
    result.add_argument(
        "--image-pull-policy",
        choices=("never", "missing", "always"),
        default="never",
    )
    result.add_argument(
        "--otel-endpoint",
        help=(
            "optional OTLP/HTTP traces URL reachable from inside the Kata Guest; "
            "when omitted, keep observations in Guest-local SQLite only"
        ),
    )
    result.add_argument(
        "--egress-mode",
        choices=("network", "vsock-bridge"),
        default="network",
        help="export path used when --otel-endpoint is set",
    )
    result.add_argument(
        "--vsock-port",
        type=positive_int,
        help=(
            "Host AF_VSOCK port the Guest bridge connects to, 1027-65535 "
            "(default: 43180; vsock-bridge only). The Host bridge must "
            "listen on the same port"
        ),
    )
    result.add_argument(
        "--otel-attribute-mode",
        choices=("metadata-only", "full"),
        default="metadata-only",
        help=(
            "otel-http attribute_mode written into the Guest; full also exports "
            "command lines, model names, token counts and message previews "
            "(requires --otel-endpoint)"
        ),
    )
    result.add_argument("--socket-gid", type=positive_int, default=39000)
    result.add_argument("--vcpus", type=positive_int)
    result.add_argument(
        "--seccomp-notify",
        choices=("disabled", "auto", "required"),
        default="disabled",
        help=(
            "AcTrail seccomp user-notify for the Guest daemon and the workload "
            "launcher; auto degrades when the launch probe fails, required "
            "stops the workload instead"
        ),
    )
    result.add_argument(
        "--check-only",
        action="store_true",
        help="validate matching artifacts without rebuilding or activating",
    )
    result.add_argument(
        "--skip-workload-image",
        action="store_true",
        help="do not inspect/import/pull the containerd workload image",
    )


def build_inputs(arguments: argparse.Namespace) -> PreparationInputs:
    for key in ("image_source", "config_source", "kernel"):
        base = getattr(arguments, f"base_{key}")
        data = getattr(arguments, f"data_{key}")
        if base is None and data is None:
            continue
        option = key.replace("_", "-")
        if base is None or data is None or base.resolve() != data.resolve():
            raise ValueError(f"--base-{option} and --data-{option} must both specify the same file")
        value = getattr(arguments, key)
        if value is not None and value.resolve() != data.resolve():
            raise ValueError(f"--{option} conflicts with --data-{option}")
        setattr(arguments, key, data)
    if not arguments.image_source:
        raise ValueError("--image-source is required")
    if arguments.data_vcpus and arguments.vcpus and arguments.data_vcpus != arguments.vcpus:
        raise ValueError("--vcpus conflicts with --data-vcpus")
    backend = kata_backend(arguments.backend)
    default_config = (
        arguments.kata_prefix / "share/defaults/kata-containers" / backend.default_config_name
    )
    config = _source_path(arguments.config_source or default_config)
    source = _source_path(arguments.image_source)
    kernel = _source_path(arguments.kernel or infer_runtime_path(config, backend.name, "kernel"))
    virtiofsd = arguments.virtiofsd
    if virtiofsd is None and backend.supports_shared_filesystem:
        virtiofsd = infer_runtime_path(config, backend.name, "virtio_fs_daemon")
    return PreparationInputs(
        repo=ROOT,
        bin_dir=_source_directory(arguments.bin_dir),
        output_root=arguments.output_root.resolve(),
        backend=backend.name,
        runtime_only=True,
        runtime=arguments.runtime,
        kata_prefix=_source_directory(arguments.kata_prefix),
        base_config_source=config,
        data_config_source=config,
        base_image_source=source,
        data_image_source=source,
        hypervisor=_source_path(arguments.hypervisor or infer_runtime_path(config, backend.name, "path")),
        base_kernel=kernel,
        data_kernel=kernel,
        virtiofsd=_source_path(virtiofsd) if virtiofsd is not None else None,
        xiaoo=None,
        workload_image=arguments.workload_image,
        workload_image_archive=(
            _source_path(arguments.workload_image_archive)
            if arguments.workload_image_archive is not None
            else None
        ),
        image_pull_policy=arguments.image_pull_policy,
        otel_endpoint=arguments.otel_endpoint,
        egress_mode=arguments.egress_mode,
        vsock_port=arguments.vsock_port,
        otel_attribute_mode=arguments.otel_attribute_mode,
        socket_gid=arguments.socket_gid,
        data_vcpus=arguments.vcpus or arguments.data_vcpus or 2,
        seccomp_notify=arguments.seccomp_notify,
        tool_inputs=default_tool_inputs(ROOT, runtime_only=True),
    )


def prepare(arguments: argparse.Namespace) -> int:
    try:
        ArtifactPreparer(build_inputs(arguments)).prepare(
            check_only=arguments.check_only,
            ensure_workload_image=not arguments.skip_workload_image,
            current_root=CURRENT_LINKS if arguments.activate else None,
        )
    except (OSError, RuntimeError, ValueError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    return 0


def _source_path(path: Path) -> Path:
    resolved = path.resolve()
    if not resolved.is_file():
        raise ValueError(f"input file does not exist: {resolved}")
    return resolved


def _source_directory(path: Path) -> Path:
    resolved = path.resolve()
    if not resolved.is_dir():
        raise ValueError(f"input directory does not exist: {resolved}")
    return resolved
