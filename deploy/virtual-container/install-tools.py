#!/usr/bin/env python3
"""Stage the Kata deployment tools for the AcTrail RPM's %install step."""

import os
import shutil
from pathlib import Path


# Keep the installed tree independent of checkout contents and build products.
EXECUTABLES = (
    "host/cni-netns.sh",
    "host/prepare-artifacts.py",
    "host/prepare-kata-config.py",
    "guest/build-openeuler-image.sh",
    "guest/prepare-guest-bundle.sh",
    "guest/inject-image.sh",
    "guest/install-rootfs.sh",
    "guest/verify-rootfs.sh",
    "workload/prepare-bundle.sh",
    "workload/actrailctl.sh",
    "workload/actrailctl-private",
    "workload/verify-interface.sh",
    "vsock-egress/guest-bridge.sh",
    "vsock-egress/host-bridge.sh",
    "vsock-egress/ch-reconcile.sh",
)
DATA = (
    "host/argparse_types.py",
    "host/v2_artifacts.py",
    "host/v2_artifacts_support/__init__.py",
    "host/v2_artifacts_support/backend.py",
    "host/v2_artifacts_support/checksums.py",
    "host/v2_artifacts_support/cli.py",
    "host/v2_artifacts_support/containerd_image.py",
    "host/v2_artifacts_support/io.py",
    "host/v2_artifacts_support/manifest.py",
    "host/v2_artifacts_support/metadata.py",
    "host/v2_artifacts_support/model.py",
    "host/v2_artifacts_support/runtime_config.py",
    "host/v2_artifacts_support/store.py",
    "guest/actrail-tmpfiles.conf",
    "guest/actraild.service",
    "guest/operator.conf",
    "guest/otel-endpoint.sh",
    "guest/otel-http-startup.toml",
    "guest/seccomp-disabled.toml",
    "guest/seccomp-notify.toml",
    "guest/systemd/required/kata-agent.service.d/20-actrail-required.conf",
    "guest/systemd/workload-interface/kata-agent.service.d/10-actrail-workload-interface.conf",
    "vsock-egress/systemd/actrail-vsock-guest-bridge.service",
    "vsock-egress/systemd/actrail-vsock-host-stratovirt.service",
    "vsock-egress/systemd/actrail-vsock-host-cloud-hypervisor-reconcile.path",
    "vsock-egress/systemd/actrail-vsock-host-cloud-hypervisor-reconcile.service",
    "vsock-egress/systemd/actrail-vsock-host-cloud-hypervisor@.service",
)


# Never render the Guest configuration from the host operator's live plugin.
GUEST_PLUGIN = (
    "otel-http.plugin.toml",
    "otel-http.config.toml",
    "otel-http.config.v1.schema.json",
)


def main() -> None:
    dest = Path(os.environ.get("DESTDIR", ""))
    if not dest.is_absolute() or dest.is_symlink() or dest.resolve() == Path("/"):
        raise SystemExit("DESTDIR must be an absolute staging directory other than /")
    source = Path(__file__).resolve().parent
    root = dest.resolve() / "usr/libexec/actrail/kata"
    os.umask(0o022)
    files = {name: source / name for name in (*EXECUTABLES, *DATA)}
    plugin = source.parents[1] / "examples/plugins/builtin/otel-http"
    files.update({f"guest/otel-http/{name}": plugin / name for name in GUEST_PLUGIN})
    for name, src in files.items():
        target = root / name
        if src.is_symlink() or not src.is_file():
            raise SystemExit(f"missing or linked deployment file: {src}")
        if target.resolve() != target or (
            target.exists() and (not target.is_file() or target.stat().st_nlink > 1)
        ):
            raise SystemExit(f"refusing linked installation path: {target}")
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, target)
        target.chmod(0o755 if name in EXECUTABLES else 0o644)


if __name__ == "__main__":
    main()
