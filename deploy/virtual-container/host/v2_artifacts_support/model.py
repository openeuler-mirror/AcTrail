from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

from .backend import supported_backends
from .runtime_config import (
    REQUIRED_EBPF_KERNEL_CONFIG,
    discover_kernel_config,
    missing_kernel_config_entries,
)


EXPECTED_KATA_VERSION = "3.32.0"


def validate_kata_version(prefix: Path) -> str:
    version_file = prefix / "VERSION"
    try:
        installed = version_file.read_text(encoding="utf-8").strip()
    except OSError as error:
        raise ValueError(f"cannot read Kata VERSION from {version_file}: {error}") from error
    if installed != EXPECTED_KATA_VERSION:
        raise ValueError(f"Kata prefix is {installed!r}, expected {EXPECTED_KATA_VERSION}")
    return installed


RUNTIME_RELEASE_FILES = {
    "actraild_sha256": "actraild",
    "actrailctl_sha256": "actrailctl",
    "actrailviewer_sha256": "actrailviewer",
    "tls_probe_sha256": "libactrail_tls_payload_probe_sync.so",
}
GUEST_RELEASE_FILES = {**RUNTIME_RELEASE_FILES, "actrail_sb_sha256": "actrail-sb"}
RELEASE_FILES = {
    **GUEST_RELEASE_FILES,
    "actrail_vsock_gateway_sha256": "actrail-vsock-gateway",
}
HOST_ALERT_DIR = "examples/plugins/builtin/sandbox-resource-alert"
HOST_ALERT_FILES = {
    "sandbox_resource_alert_manifest_sha256": "sandbox-resource-alert.plugin.toml",
    "sandbox_resource_alert_config_sha256": "sandbox-resource-alert.config.json",
    "sandbox_resource_alert_schema_sha256": "sandbox-resource-alert.config.v1.schema.json",
}
# Host AF_VSOCK port of the Guest bridge; guest-bridge.sh and host-bridge.sh
# use the same default.
DEFAULT_VSOCK_PORT = 43180


def release_files_for(*, observer: bool, base: bool) -> dict[str, str]:
    if observer:
        return RELEASE_FILES
    return GUEST_RELEASE_FILES if base else RUNTIME_RELEASE_FILES


@dataclass(frozen=True)
class PreparationInputs:
    repo: Path
    bin_dir: Path
    output_root: Path
    backend: str
    runtime: str
    kata_prefix: Path
    base_config_source: Path
    data_config_source: Path
    base_image_source: Path
    data_image_source: Path
    hypervisor: Path
    base_kernel: Path
    data_kernel: Path
    virtiofsd: Path | None
    xiaoo: Path | None
    workload_image: str
    workload_image_archive: Path | None
    image_pull_policy: str
    otel_endpoint: str | None
    socket_gid: int
    data_vcpus: int
    sandbox_observer: bool = False
    egress_mode: str = "network"
    vsock_port: int | None = None
    otel_attribute_mode: str = "metadata-only"
    seccomp_notify: str = "disabled"
    tool_inputs: tuple[Path, ...] = ()
    runtime_only: bool = False

    @property
    def release_files(self) -> dict[str, str]:
        return release_files_for(observer=self.sandbox_observer, base="base" in self.profiles)

    @property
    def profiles(self) -> tuple[str, ...]:
        if self.runtime_only or self.sandbox_observer or self.xiaoo is not None:
            return ("data",)
        return ("base", "data")

    def source_files(self) -> dict[str, Path]:
        files = {
            "hypervisor": self.hypervisor,
            "data_config_source": self.data_config_source,
            "data_image_source": self.data_image_source,
            "data_kernel": self.data_kernel,
        }
        if "base" in self.profiles:
            files.update(
                base_config_source=self.base_config_source,
                base_image_source=self.base_image_source,
                base_kernel=self.base_kernel,
            )
        return files

    @property
    def guest_vsock_port(self) -> int | None:
        """Host AF_VSOCK port of the Guest bridge; None outside vsock-bridge."""
        if self.egress_mode != "vsock-bridge":
            return None
        if self.vsock_port is None:
            return DEFAULT_VSOCK_PORT
        return self.vsock_port

    @property
    def jailer(self) -> Path | None:
        if self.backend != "firecracker":
            return None
        return self.hypervisor.resolve().with_name("jailer").resolve()

    @property
    def data_kernel_config(self) -> Path | None:
        return discover_kernel_config(self.data_kernel)

    def validate(self) -> None:
        if self.runtime_only and (self.sandbox_observer or self.xiaoo is not None or self.backend == "firecracker"):
            raise ValueError("runtime packages cannot include sandbox observer, xiaoO or Firecracker assets")
        if self.backend not in supported_backends():
            raise ValueError(f"unsupported artifact backend: {self.backend}")
        if not self.runtime:
            raise ValueError("containerd runtime must not be empty")
        if self.image_pull_policy not in {"never", "missing", "always"}:
            raise ValueError("image pull policy must be never, missing or always")
        if self.egress_mode not in {"network", "vsock-bridge"}:
            raise ValueError("egress mode must be network or vsock-bridge")
        if self.otel_endpoint is not None:
            if not self.otel_endpoint or any(c in self.otel_endpoint for c in "@?#\r\n"):
                raise ValueError("Guest OTLP/HTTP endpoint must be non-empty and contain no credentials, query or fragment")
        if self.egress_mode == "vsock-bridge" and self.otel_endpoint is None:
            raise ValueError("vsock-bridge egress requires a Guest OTLP/HTTP endpoint")
        if self.vsock_port is not None:
            if self.egress_mode != "vsock-bridge":
                raise ValueError("--vsock-port requires --egress-mode vsock-bridge")
            if not 1027 <= self.vsock_port <= 65535:
                raise ValueError("VSOCK port must be between 1027 and 65535")
        if self.otel_attribute_mode not in {"metadata-only", "full"}:
            raise ValueError("OTLP attribute mode must be metadata-only or full")
        if self.otel_attribute_mode != "metadata-only" and self.otel_endpoint is None:
            raise ValueError("OTLP attribute mode full requires a Guest OTLP/HTTP endpoint")
        if self.seccomp_notify not in {"disabled", "auto", "required"}:
            raise ValueError("seccomp-notify must be disabled, auto or required")
        if not 1 <= self.socket_gid <= 2_147_483_647:
            raise ValueError("socket GID must be between 1 and 2147483647")
        if self.data_vcpus < 2:
            raise ValueError("data vCPUs must be at least 2")
        if not isinstance(self.sandbox_observer, bool):
            raise ValueError("sandbox observer selection must be boolean")
        if self.backend == "firecracker" and not self.sandbox_observer:
            raise ValueError(
                "Firecracker artifacts require the Guest sandbox observer"
            )
        for name, path in (
            ("repository", self.repo),
            ("release directory", self.bin_dir),
            ("output root parent", self.output_root.parent),
        ):
            if not path.is_absolute():
                raise ValueError(f"{name} path must be absolute: {path}")
        for name, path in self.source_files().items():
            if not path.is_absolute() or not path.is_file():
                raise ValueError(f"{name.replace('_', ' ')} must be an existing absolute file: {path}")
        if not self.runtime_only:
            kernel_config = self.data_kernel_config
            if kernel_config is None:
                raise ValueError(
                    "data kernel config is missing for "
                    f"{self.data_kernel}; select a bootable "
                    "BTF/eBPF kernel and KERNEL.config or config-VERSION sidecar"
                )
            try:
                configured_lines = kernel_config.read_text(
                    encoding="utf-8"
                ).splitlines()
            except OSError as error:
                raise ValueError(
                    "data kernel config is unreadable: "
                    f"{kernel_config}: {error}"
                ) from error
            missing = missing_kernel_config_entries(
                configured_lines,
                REQUIRED_EBPF_KERNEL_CONFIG,
            )
            if missing:
                raise ValueError(
                    "data kernel config "
                    f"{kernel_config} is missing required eBPF capabilities: "
                    f"{', '.join(missing)}; select a bootable "
                    "BTF/eBPF kernel"
                )
        if not os.access(self.hypervisor, os.X_OK):
            raise ValueError(f"hypervisor must be executable: {self.hypervisor}")
        if self.jailer is not None:
            if not self.jailer.is_absolute() or not self.jailer.is_file():
                raise ValueError(
                    "Firecracker jailer must be an existing hypervisor sibling: "
                    f"{self.jailer}"
                )
            if not os.access(self.jailer, os.X_OK):
                raise ValueError(
                    f"Firecracker jailer must be executable: {self.jailer}"
                )
        if self.virtiofsd is None:
            if self.backend != "firecracker":
                raise ValueError(
                    f"virtiofsd is required for artifact backend: {self.backend}"
                )
        elif not self.virtiofsd.is_absolute() or not self.virtiofsd.is_file():
            raise ValueError(
                "virtiofsd must be an existing absolute file: "
                f"{self.virtiofsd}"
            )
        elif not os.access(self.virtiofsd, os.X_OK):
            raise ValueError(f"virtiofsd must be executable: {self.virtiofsd}")
        if self.xiaoo is not None:
            if not self.xiaoo.is_absolute() or not self.xiaoo.is_file():
                raise ValueError(
                    f"xiaoO must be an existing absolute file: {self.xiaoo}"
                )
            if not os.access(self.xiaoo, os.X_OK):
                raise ValueError(f"xiaoO must be executable: {self.xiaoo}")
            if (
                self.backend == "firecracker"
                and self.workload_image_archive is None
            ):
                raise ValueError(
                    "Firecracker xiaoO artifacts require "
                    "workload_image_archive so xiaoO can be preinstalled"
                )
        if self.workload_image_archive is not None and not (
            self.workload_image_archive.is_absolute()
            and self.workload_image_archive.is_file()
        ):
            raise ValueError(
                "workload image archive must be an existing absolute file: "
                f"{self.workload_image_archive}"
            )
        for filename in self.release_files.values():
            path = self.bin_dir / filename
            if not path.is_file():
                raise ValueError(f"release artifact is missing: {path}")
