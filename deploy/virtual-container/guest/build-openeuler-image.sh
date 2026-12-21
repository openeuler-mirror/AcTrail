#!/usr/bin/env bash
# Build a clean systemd openEuler 24.03 Kata guest image without loop mounts.
# AcTrail is not installed here: prepare-artifacts.py injects it into a copy.
set -euo pipefail

ROOTFS=""
OUTPUT_IMAGE=""
KATA_INITRD=""
EXPECTED_AGENT_VERSION=""
REQUIRE_AGENT_POLICY=0
SIZE_MIB=1024
TEMP_DIR=""

usage() {
  cat <<'EOF'
Usage:
  build-openeuler-image.sh \
    --output-image FILE \
    --kata-initrd FILE [options]

Options:
  --rootfs DIR                Keep the unpacked rootfs here for inspection
  --expected-agent-version V  Require `kata-agent --version` to contain V
  --require-agent-policy      Require and install default-policy.rego from initrd
  --size-mib N                First-partition ext4 size in MiB (default: 1024);
                              the partition table adds 1 MiB to the disk image
  -h, --help                  Show this help

Builds a clean openEuler 24.03 Kata guest image: a systemd rootfs from the
openEuler repositories plus the Kata agent, its systemd units and policy taken
from the given Kata release initrd. AcTrail is not installed;
prepare-artifacts.py injects it into a copy of this image.

Run as root on an openEuler 24.03 host or container. The image must not exist.
The default installroot is temporary. An explicit rootfs must be absent or empty
and is never removed by the builder. The script uses
dnf --installroot, `mkfs.ext4 -d`, sfdisk, and dd; it never mounts a filesystem
and does not require a privileged container. The ext4 filesystem is placed in
the first partition for Kata's `root=/dev/vda1` layout.
EOF
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --rootfs)
      [[ "$#" -ge 2 ]] || fail "--rootfs requires a value"
      ROOTFS="$2"
      shift 2
      ;;
    --output-image)
      [[ "$#" -ge 2 ]] || fail "--output-image requires a value"
      OUTPUT_IMAGE="$2"
      shift 2
      ;;
    --kata-initrd)
      [[ "$#" -ge 2 ]] || fail "--kata-initrd requires a value"
      KATA_INITRD="$2"
      shift 2
      ;;
    --expected-agent-version)
      [[ "$#" -ge 2 ]] || fail "--expected-agent-version requires a value"
      EXPECTED_AGENT_VERSION="$2"
      shift 2
      ;;
    --require-agent-policy)
      REQUIRE_AGENT_POLICY=1
      shift
      ;;
    --size-mib)
      [[ "$#" -ge 2 ]] || fail "--size-mib requires a value"
      [[ "$2" =~ ^[0-9]+$ ]] || fail "--size-mib must be an integer"
      SIZE_MIB="$((10#$2))"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      fail "unknown argument: $1"
      ;;
  esac
done

[[ "$(id -u)" -eq 0 ]] || fail "run this script as root"
[[ -r /etc/os-release ]] || fail "cannot identify the build OS"
# shellcheck disable=SC1091
. /etc/os-release
[[ "${ID:-}" == "openEuler" ]] \
  || fail "build environment must be openEuler, found ID=${ID:-unknown}"
case "${VERSION_ID:-}" in
  24.03*) ;;
  *) fail "build environment must be openEuler 24.03, found VERSION_ID=${VERSION_ID:-unknown}" ;;
esac

[[ -n "$OUTPUT_IMAGE" ]] || fail "--output-image is required"
[[ -n "$KATA_INITRD" ]] || fail "--kata-initrd is required"
[[ -f "$KATA_INITRD" ]] || fail "Kata initrd not found: $KATA_INITRD"
(( SIZE_MIB >= 512 )) || fail "--size-mib must be at least 512"

for command_name in \
  cpio dd dnf file gzip install ln mkfs.ext4 mktemp readlink rm sfdisk truncate; do
  command -v "$command_name" >/dev/null 2>&1 \
    || fail "missing build command: $command_name"
done

[[ ! -L "$OUTPUT_IMAGE" ]] || fail "output image must not be a symlink: $OUTPUT_IMAGE"
OUTPUT_IMAGE="$(readlink -m "$OUTPUT_IMAGE")"
KATA_INITRD="$(readlink -f "$KATA_INITRD")"
[[ ! -e "$OUTPUT_IMAGE" ]] || fail "output image already exists: $OUTPUT_IMAGE"
[[ -d "$(dirname "$OUTPUT_IMAGE")" ]] \
  || fail "output image directory does not exist: $(dirname "$OUTPUT_IMAGE")"

cleanup() {
  local rc=$?
  set +e
  [[ -z "$TEMP_DIR" ]] || rm -rf -- "$TEMP_DIR"
  exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Keep all builder-owned files on the output filesystem. The final link
# publishes a complete disk without overwriting an image created concurrently.
TEMP_DIR="$(mktemp -d "$(dirname "$OUTPUT_IMAGE")/.actrail-guest.XXXXXX")"
if [[ -n "$ROOTFS" ]]; then
  ROOTFS="$(readlink -m "$ROOTFS")"
  [[ "$ROOTFS" != "/" ]] || fail "refusing to use / as the rootfs"
else
  ROOTFS="$TEMP_DIR/rootfs"
fi
if [[ -e "$ROOTFS" ]]; then
  [[ -d "$ROOTFS" ]] || fail "rootfs path is not a directory: $ROOTFS"
  [[ -z "$(find "$ROOTFS" -mindepth 1 -print -quit)" ]] \
    || fail "rootfs directory must be empty: $ROOTFS"
else
  install -d -m 0755 "$ROOTFS"
fi

echo "== create openEuler 24.03 guest installroot =="
# socat carries the VSOCK egress bridge; it is always installed so that one
# image serves both egress modes.
dnf -y \
  --installroot="$ROOTFS" \
  --releasever=24.03-LTS-SP3 \
  --setopt=install_weak_deps=False \
  --setopt=keepcache=False \
  install \
    bash \
    ca-certificates \
    chrony \
    coreutils \
    glibc \
    iproute \
    iptables \
    kmod \
    libgcc \
    libseccomp \
    openssl \
    procps-ng \
    shadow \
    socat \
    systemd \
    util-linux
dnf -y --installroot="$ROOTFS" clean all
rm -rf -- "$ROOTFS/var/cache/dnf"

echo "== extract matching Kata agent assets from the reference initrd =="
gzip -t "$KATA_INITRD" \
  || fail "only a gzip-compressed Kata initrd is supported"
(
  cd "$TEMP_DIR"
  gzip -dc "$KATA_INITRD" | cpio -idm --quiet \
    init \
    sbin/init \
    'etc/kata-opa/*' \
    usr/lib/systemd/system/kata-agent.service \
    usr/lib/systemd/system/kata-containers.target
)

# Older minimal initrds use /init as kata-agent. Current systemd initrds use
# /init -> /sbin/init and store kata-agent itself at /sbin/init. Never follow
# an absolute /init symlink into the build environment's own root filesystem.
agent_source=""
if [[ -f "$TEMP_DIR/sbin/init" && -x "$TEMP_DIR/sbin/init" ]]; then
  agent_source="$TEMP_DIR/sbin/init"
elif [[ -f "$TEMP_DIR/init" && -x "$TEMP_DIR/init" && ! -L "$TEMP_DIR/init" ]]; then
  agent_source="$TEMP_DIR/init"
fi
[[ -n "$agent_source" ]] \
  || fail "Kata initrd does not contain a recognizable agent executable"
agent_version="$("$agent_source" --version 2>&1 || true)"
[[ "$agent_version" == *"kata-agent version"* ]] \
  || fail "reference initrd executable is not a recognizable Kata agent"
if [[ -n "$EXPECTED_AGENT_VERSION" ]]; then
  [[ "$agent_version" == *"kata-agent version $EXPECTED_AGENT_VERSION"* ]] \
    || fail "Kata agent version mismatch: $agent_version"
fi
echo "$agent_version"

agent_unit_source="$TEMP_DIR/usr/lib/systemd/system/kata-agent.service"
agent_target_source="$TEMP_DIR/usr/lib/systemd/system/kata-containers.target"
[[ -f "$agent_unit_source" ]] \
  || fail "reference initrd does not contain kata-agent.service"
[[ -f "$agent_target_source" ]] \
  || fail "reference initrd does not contain kata-containers.target"

agent_policy_source="$TEMP_DIR/etc/kata-opa/default-policy.rego"
if [[ "$REQUIRE_AGENT_POLICY" == "1" && ! -e "$agent_policy_source" ]]; then
  fail "reference initrd does not contain a usable default-policy.rego"
fi

unit_dir="$ROOTFS/usr/lib/systemd/system"
install -d -m 0755 "$ROOTFS/usr/bin" "$unit_dir" "$ROOTFS/etc/systemd/system"
install -m 0755 "$agent_source" "$ROOTFS/usr/bin/kata-agent"
install -m 0644 \
  "$agent_unit_source" \
  "$unit_dir/kata-agent.service"
install -m 0644 \
  "$agent_target_source" \
  "$unit_dir/kata-containers.target"
agent_policy="absent"
if [[ -e "$agent_policy_source" ]]; then
  install -d -m 0755 "$ROOTFS/etc/kata-opa"
  # Dereference the release initrd's default-policy symlink so the generated
  # openEuler rootfs has one self-contained policy file.
  install -m 0644 "$agent_policy_source" \
    "$ROOTFS/etc/kata-opa/default-policy.rego"
  agent_policy="installed"
fi
ln -sfn /usr/lib/systemd/system/kata-containers.target \
  "$ROOTFS/etc/systemd/system/default.target"
rm -f -- "$ROOTFS/etc/machine-id"
install -m 0644 /dev/null "$ROOTFS/etc/machine-id"

echo "== create partitioned sparse ext4 guest image without mounting =="
rootfs_image="$TEMP_DIR/kata-rootfs.ext4"
truncate -s "${SIZE_MIB}M" "$rootfs_image"
mkfs.ext4 -F -L kataRootfs -d "$ROOTFS" "$rootfs_image"

# Keep the runtime's standard root=/dev/vda1 command line by placing the
# filesystem at a 1 MiB aligned first partition.
disk_image="$TEMP_DIR/guest.img"
truncate -s "$((SIZE_MIB + 1))M" "$disk_image"
sfdisk "$disk_image" >/dev/null <<'EOF'
label: dos
unit: sectors

start=2048, type=83
EOF
dd \
  if="$rootfs_image" \
  of="$disk_image" \
  bs=1M \
  seek=1 \
  conv=notrunc,sparse \
  status=none
chmod 0644 "$disk_image"
ln -T -- "$disk_image" "$OUTPUT_IMAGE"

echo "ACTRAIL_OPENEULER_GUEST_IMAGE_READY"
echo "builder_os=${PRETTY_NAME:-openEuler 24.03}"
if [[ "$ROOTFS" != "$TEMP_DIR/rootfs" ]]; then
  echo "rootfs=$ROOTFS"
fi
echo "output_image=$OUTPUT_IMAGE"
echo "rootfs_partition_size_mib=$SIZE_MIB"
echo "disk_image_size_mib=$((SIZE_MIB + 1))"
echo "root_device=/dev/vda1"
echo "agent=$agent_version"
echo "agent_policy=$agent_policy"
