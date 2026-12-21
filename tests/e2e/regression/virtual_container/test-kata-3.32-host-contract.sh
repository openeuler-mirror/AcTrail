#!/usr/bin/env bash
# Static contract for the pinned, side-by-side Kata 3.32 installation on the
# officially released architectures.
set -euo pipefail

ROOT_DIR="${ACTRAIL_REPO_ROOT:-$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)}"
INSTALLER="$ROOT_DIR/deploy/virtual-container/host/install-kata-3.32.sh"
CONFIGURATOR="$ROOT_DIR/deploy/virtual-container/host/prepare-kata-config.py"
PREPARER="$ROOT_DIR/deploy/virtual-container/host/prepare-artifacts.py"
PREPARER_MODULE="$ROOT_DIR/deploy/virtual-container/host/v2_artifacts.py"
BUILDER="$ROOT_DIR/deploy/virtual-container/guest/build-openeuler-image.sh"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

bash -n "$INSTALLER" || fail "Kata 3.32 installer has invalid shell syntax"
prepare_help="$("$PREPARER" --help)"
for option in '--backend {stratovirt,cloud-hypervisor}' '--egress-mode {network,vsock-bridge}' \
  --image-source --otel-endpoint --vsock-port --activate --check-only; do
  grep -Fq -- "$option" <<<"$prepare_help" || fail "deployment CLI is missing $option"
done
python3 - "$CONFIGURATOR" "$PREPARER" "$PREPARER_MODULE" <<'PY' \
  || fail "virtual-container host tools have invalid Python syntax"
from pathlib import Path
import sys

for name in sys.argv[1:]:
    source = Path(name).read_text(encoding="utf-8")
    compile(source, name, "exec")
PY
grep -Fqx 'VERSION="3.32.0"' "$INSTALLER" \
  || fail "installer does not pin Kata 3.32.0"
grep -Fqx \
  'ARM64_ARCHIVE_SHA256="8736c054d9223974735394f822000823baef509e1c33405ec798240fa9b6e4b5"' \
  "$INSTALLER" \
  || fail "installer does not pin the official ARM64 archive digest"
grep -Fqx \
  'AMD64_ARCHIVE_SHA256="1449ecea50bd91fa73a94648db195d18950fe869ba4b1f12d05f55f1fa7c1b01"' \
  "$INSTALLER" \
  || fail "installer does not pin the official x86_64 archive digest"
grep -Fq 'ELF_MACHINE="ARM aarch64"' "$INSTALLER" \
  || fail "installer does not check the ARM64 ELF machine"
grep -Fq 'ELF_MACHINE="x86-64"' "$INSTALLER" \
  || fail "installer does not check the x86_64 ELF machine"
grep -Fq 'unsupported host architecture' "$INSTALLER" \
  || fail "installer does not reject architectures it has no digest for"
if grep -Fq 'requires an aarch64 host' "$INSTALLER"; then
  fail "installer still refuses every non-ARM64 host"
fi
"$INSTALLER" --help | grep -Fq 'arm64' \
  || fail "installer help does not name the ARM64 archive"
"$INSTALLER" --help | grep -Fq 'amd64' \
  || fail "installer help does not name the x86_64 archive"
grep -Fqx 'PREFIX="/opt/kata-$VERSION"' "$INSTALLER" \
  || fail "installer does not preserve a versioned side-by-side prefix"
grep -Fq '/usr/local/bin/containerd-shim-kata-v2' "$INSTALLER" \
  || fail "installer does not activate shim-v2 through /usr/local"
grep -Fq 'VERSIONED_SHIM="containerd-shim-kata332-v2"' "$INSTALLER" \
  || fail "installer does not provide an unambiguous Kata 3.32 shim alias"
grep -Fq 'VERSIONED_RUNTIME="io.containerd.kata332.v2"' "$INSTALLER" \
  || fail "installer does not publish the versioned containerd runtime name"
grep -Fq 'configuration-clh.toml' "$INSTALLER" \
  || fail "installer does not validate the Cloud Hypervisor configuration"
grep -Fq 'bin/cloud-hypervisor' "$INSTALLER" \
  || fail "installer does not validate the Cloud Hypervisor binary"
grep -Fq 'configuration-fc.toml' "$INSTALLER" \
  || fail "installer does not validate the Firecracker configuration"
grep -Fq 'bin/firecracker' "$INSTALLER" \
  || fail "installer does not validate the Firecracker binary"
grep -Fq 'bin/jailer' "$INSTALLER" \
  || fail "installer does not validate the Firecracker jailer"
grep -Fq 'vmlinux.container' "$INSTALLER" \
  || fail "installer does not validate the uncompressed Firecracker kernel"
grep -Fq 'kata-containers.img' "$INSTALLER" \
  || fail "installer does not validate the Firecracker guest rootfs image"
if grep -Eq "(^|[[:space:]])(mv|install|ln)[[:space:]].*[/]usr/bin" "$INSTALLER"; then
  fail "installer must not overwrite distro-owned /usr/bin Kata binaries"
fi
grep -Fq 'existing prefix has the wrong Kata version' "$INSTALLER" \
  || fail "installer does not protect an existing versioned prefix"
grep -Fq -- '--image-config-path' "$CONFIGURATOR" \
  || fail "configurator cannot publish a config from a staging image"
for setting in \
  valid_hypervisor_paths \
  valid_virtio_fs_daemon_paths \
  default_vcpus \
  debug_console_enabled; do
  grep -Fq "$setting" "$CONFIGURATOR" \
    || fail "configurator does not control $setting"
done
grep -Fq -- '--require-agent-policy' "$BUILDER" \
  || fail "openEuler guest builder does not require the 3.32 policy asset"
grep -Fq 'sbin/init' "$BUILDER" \
  || fail "openEuler guest builder does not extract the 3.32 agent"

echo "KATA_3_32_HOST_CONTRACT_OK"
