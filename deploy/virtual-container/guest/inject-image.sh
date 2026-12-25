#!/usr/bin/env bash
# Copy a partitioned Kata rootfs image and inject the AcTrail guest service.
set -Eeuo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=otel-endpoint.sh
source "$SCRIPT_DIR/otel-endpoint.sh"
SOURCE_IMAGE=""
SOURCE_SHA256=""
OUTPUT_IMAGE=""
BUNDLE=""
OTEL_ENDPOINT=""
OTEL_ENDPOINT_CONFIGURED="false"
EGRESS_MODE="network"
OTEL_ATTRIBUTE_MODE="metadata-only"
VSOCK_PORT=""
STARTUP_DEPENDENCY="optional"
WITH_VIEWER=0
WITH_SANDBOX_OBSERVER=0
SECCOMP_NOTIFY="disabled"
SOCKET_GID=39000
GROW_MIB=0
LOOP_DEVICE=""
MOUNT_DIR=""
IMAGE_INJECTION_STAGE="initialization"

usage() {
  cat <<'EOF'
Usage: inject-image.sh --source-image FILE --output-image FILE --bundle DIR [options]

Options:
  --source-sha256 HEX          Verify the private image copy before modifying it
  --otel-endpoint URL          Enable OTLP/HTTP export to this Guest-reachable URL
  --egress-mode MODE           Export path: network or vsock-bridge (default: network)
  --otel-attribute-mode MODE   otel-http attribute_mode: metadata-only or full (default: metadata-only)
  --vsock-port PORT            Host AF_VSOCK port for vsock-bridge egress (default: 43180)
  --startup-dependency POLICY  optional or required (default: optional)
  --with-viewer                Also install actrailviewer into the guest image
  --with-sandbox-observer      Install actrail-sb as a Guest system service
  --seccomp-notify MODE        AcTrail seccomp user-notify: disabled, auto or required (default: disabled)
  --socket-gid GID             Numeric GID shared with workloads (default: 39000)
  --grow-mib N                 Grow the copied image and ext4 rootfs by N MiB
  -h, --help                   Show this help

The source image is never mounted or modified. The output path must not exist.
The image may contain an ext4 filesystem directly or in partition 1.

Without --otel-endpoint, the image stores observations only in Guest-local
SQLite. When supplied, the endpoint must use http:// or https:// and name a
receiver reachable from inside the Guest. Its path must end in /v1/traces;
query strings, fragments and placeholder endpoints are rejected before copy.

The startup dependency controls only kata-agent systemd ordering/readiness.
It does not select Agent observation failure behavior.
EOF
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

image_injection_stage() {
  IMAGE_INJECTION_STAGE="$1"
  echo "image_injection_stage=$IMAGE_INJECTION_STAGE"
}

report_unexpected_error() {
  local rc="$1"
  local line="$2"
  local command="$3"
  trap - ERR
  echo "FAIL: guest image injection failed: stage=$IMAGE_INJECTION_STAGE line=$line exit=$rc command=$command" >&2
  return "$rc"
}

trap 'report_unexpected_error "$?" "$LINENO" "$BASH_COMMAND"' ERR

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --source-image)
      [[ "$#" -ge 2 ]] || fail "--source-image requires a value"
      SOURCE_IMAGE="$2"
      shift 2
      ;;
    --source-sha256)
      [[ "$#" -ge 2 && "$2" =~ ^[0-9a-f]{64}$ ]] || fail "--source-sha256 requires a SHA-256 digest"
      SOURCE_SHA256="$2"
      shift 2
      ;;
    --output-image)
      [[ "$#" -ge 2 ]] || fail "--output-image requires a value"
      OUTPUT_IMAGE="$2"
      shift 2
      ;;
    --bundle)
      [[ "$#" -ge 2 ]] || fail "--bundle requires a value"
      BUNDLE="$2"
      shift 2
      ;;
    --otel-endpoint)
      [[ "$#" -ge 2 ]] || fail "--otel-endpoint requires a value"
      OTEL_ENDPOINT="$2"
      shift 2
      ;;
    --egress-mode)
      [[ "$#" -ge 2 ]] || fail "--egress-mode requires a value"
      EGRESS_MODE="$2"
      shift 2
      ;;
    --otel-attribute-mode)
      [[ "$#" -ge 2 ]] || fail "--otel-attribute-mode requires a value"
      OTEL_ATTRIBUTE_MODE="$2"
      shift 2
      ;;
    --vsock-port)
      [[ "$#" -ge 2 ]] || fail "--vsock-port requires a value"
      VSOCK_PORT="$2"
      shift 2
      ;;
    --startup-dependency)
      [[ "$#" -ge 2 ]] || fail "--startup-dependency requires a value"
      STARTUP_DEPENDENCY="$2"
      shift 2
      ;;
    --with-viewer)
      WITH_VIEWER=1
      shift
      ;;
    --with-sandbox-observer)
      WITH_SANDBOX_OBSERVER=1
      shift
      ;;
    --seccomp-notify)
      [[ "$#" -ge 2 ]] || fail "--seccomp-notify requires a value"
      SECCOMP_NOTIFY="$2"
      shift 2
      ;;
    --socket-gid)
      [[ "$#" -ge 2 ]] || fail "--socket-gid requires a value"
      [[ "$2" =~ ^[0-9]+$ ]] || fail "--socket-gid must be an integer"
      SOCKET_GID="$((10#$2))"
      shift 2
      ;;
    --grow-mib)
      [[ "$#" -ge 2 ]] || fail "--grow-mib requires a value"
      [[ "$2" =~ ^[0-9]+$ ]] || fail "--grow-mib must be an integer"
      GROW_MIB="$((10#$2))"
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

[[ -n "$SOURCE_IMAGE" ]] || fail "--source-image is required"
[[ -n "$OUTPUT_IMAGE" ]] || fail "--output-image is required"
[[ -n "$BUNDLE" ]] || fail "--bundle is required"
actrail_validate_guest_otel_selection "$OTEL_ENDPOINT" "$EGRESS_MODE" \
  || fail "$ACTRAIL_GUEST_OTEL_ENDPOINT_ERROR"
actrail_validate_guest_otel_attribute_mode "$OTEL_ATTRIBUTE_MODE" "$OTEL_ENDPOINT" \
  || fail "$ACTRAIL_GUEST_OTEL_ENDPOINT_ERROR"
actrail_resolve_guest_vsock_port "$VSOCK_PORT" "$EGRESS_MODE" \
  || fail "$ACTRAIL_GUEST_OTEL_ENDPOINT_ERROR"
VSOCK_PORT="$ACTRAIL_GUEST_VSOCK_PORT"
if [[ -n "$OTEL_ENDPOINT" ]]; then
  OTEL_ENDPOINT_CONFIGURED="true"
fi
[[ -f "$SOURCE_IMAGE" ]] || fail "source image not found: $SOURCE_IMAGE"
[[ -d "$BUNDLE" ]] || fail "bundle not found: $BUNDLE"
case "$STARTUP_DEPENDENCY" in
  optional|required) ;;
  *) fail "--startup-dependency must be optional or required" ;;
esac
(( SOCKET_GID > 0 && SOCKET_GID <= 2147483647 )) \
  || fail "--socket-gid must be between 1 and 2147483647"
(( GROW_MIB >= 0 && GROW_MIB <= 4096 )) \
  || fail "--grow-mib must be between 0 and 4096"

for command_name in cp ln rm losetup mktemp mount mountpoint readlink rmdir seq sha256sum sleep sync umount; do
  command -v "$command_name" >/dev/null 2>&1 || fail "missing command: $command_name"
done
if (( GROW_MIB > 0 )); then
  for command_name in e2fsck parted partprobe resize2fs truncate; do
    command -v "$command_name" >/dev/null 2>&1 \
      || fail "--grow-mib requires command: $command_name"
  done
fi

SOURCE_IMAGE="$(readlink -f "$SOURCE_IMAGE")"
[[ ! -L "$OUTPUT_IMAGE" ]] || fail "output image must not be a symlink: $OUTPUT_IMAGE"
OUTPUT_IMAGE="$(readlink -m "$OUTPUT_IMAGE")"
BUNDLE="$(readlink -f "$BUNDLE")"
[[ "$SOURCE_IMAGE" != "$OUTPUT_IMAGE" ]] || fail "source and output images must differ"
[[ ! -e "$OUTPUT_IMAGE" ]] || fail "output image already exists: $OUTPUT_IMAGE"
[[ -d "$(dirname "$OUTPUT_IMAGE")" ]] || fail "output directory does not exist: $(dirname "$OUTPUT_IMAGE")"

sudo_cmd=(command)
if [[ "$(id -u)" != "0" ]]; then
  command -v sudo >/dev/null 2>&1 || fail "root or sudo is required for loop mounting"
  sudo_cmd=(sudo)
fi

IMAGE_WORK=""
cleanup() {
  local rc=$?
  trap - EXIT ERR
  trap '' INT TERM
  if [[ -n "$MOUNT_DIR" ]] && mountpoint -q "$MOUNT_DIR"; then
    "${sudo_cmd[@]}" umount "$MOUNT_DIR" || {
      echo "FAIL: cannot unmount $MOUNT_DIR (loop=$LOOP_DEVICE, image=$IMAGE_WORK/disk)" >&2
      exit 1
    }
  fi
  if [[ -n "$MOUNT_DIR" ]]; then
    rmdir "$MOUNT_DIR" || rc=1
  fi
  if [[ -n "$LOOP_DEVICE" ]]; then
    "${sudo_cmd[@]}" losetup -d "$LOOP_DEVICE" || {
      echo "FAIL: cannot detach $LOOP_DEVICE, retaining $IMAGE_WORK/disk" >&2
      exit 1
    }
  fi
  if [[ -n "$IMAGE_WORK" ]]; then
    rm -f -- "$IMAGE_WORK/disk" || rc=1
    rmdir "$IMAGE_WORK" || rc=1
  fi
  exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

image_injection_stage copy-image
IMAGE_WORK="$(mktemp -d "$(dirname "$OUTPUT_IMAGE")/.inject.XXXXXX")"
cp --reflink=auto --sparse=always "$SOURCE_IMAGE" "$IMAGE_WORK/disk"
if [[ -n "$SOURCE_SHA256" ]]; then
  image_injection_stage verify-source-image
  checksum="$(sha256sum < "$IMAGE_WORK/disk")"
  [[ "$checksum" == "$SOURCE_SHA256 "* ]] || fail "source image checksum mismatch: $SOURCE_IMAGE"
fi
if (( GROW_MIB > 0 )); then
  image_injection_stage grow-image-file
  truncate -s "+${GROW_MIB}M" "$IMAGE_WORK/disk"
fi
image_injection_stage attach-loop-device
LOOP_DEVICE="$("${sudo_cmd[@]}" losetup --find --show --partscan "$IMAGE_WORK/disk")"

image_injection_stage discover-rootfs-partition
partition="$LOOP_DEVICE"
for _ in $(seq 1 50); do
  if [[ -b "${LOOP_DEVICE}p1" ]]; then
    partition="${LOOP_DEVICE}p1"
    break
  fi
  sleep 0.1
done

if (( GROW_MIB > 0 )); then
  image_injection_stage refresh-loop-capacity
  "${sudo_cmd[@]}" losetup -c "$LOOP_DEVICE"
  if [[ "$partition" != "$LOOP_DEVICE" ]]; then
    image_injection_stage resize-partition
    "${sudo_cmd[@]}" parted --fix --script "$LOOP_DEVICE" \
      resizepart 1 100%
    image_injection_stage probe-partition
    "${sudo_cmd[@]}" partprobe "$LOOP_DEVICE"
  fi
  image_injection_stage check-filesystem
  set +e
  "${sudo_cmd[@]}" e2fsck -fy "$partition"
  e2fsck_rc=$?
  set -e
  (( e2fsck_rc <= 1 )) \
    || fail "e2fsck failed before rootfs growth: exit=$e2fsck_rc"
  image_injection_stage grow-filesystem
  "${sudo_cmd[@]}" resize2fs "$partition"
fi

image_injection_stage create-mount-directory
MOUNT_DIR="$(mktemp -d /tmp/actrail-kata-rootfs.XXXXXX)"
image_injection_stage mount-rootfs
"${sudo_cmd[@]}" mount -o rw "$partition" "$MOUNT_DIR"

install_args=(
  --rootfs "$MOUNT_DIR"
  --bundle "$BUNDLE"
  --egress-mode "$EGRESS_MODE"
  --startup-dependency "$STARTUP_DEPENDENCY"
  --socket-gid "$SOCKET_GID"
)
if [[ -n "$OTEL_ENDPOINT" ]]; then
  install_args+=(--otel-endpoint "$OTEL_ENDPOINT")
  install_args+=(--otel-attribute-mode "$OTEL_ATTRIBUTE_MODE")
fi
if [[ -n "$VSOCK_PORT" ]]; then
  install_args+=(--vsock-port "$VSOCK_PORT")
fi
if [[ "$WITH_VIEWER" == "1" ]]; then
  install_args+=(--with-viewer)
fi
if [[ "$WITH_SANDBOX_OBSERVER" == "1" ]]; then
  install_args+=(--with-sandbox-observer)
fi
install_args+=(--seccomp-notify "$SECCOMP_NOTIFY")
image_injection_stage install-rootfs
"${sudo_cmd[@]}" "$SCRIPT_DIR/install-rootfs.sh" "${install_args[@]}"
verify_args=(
  --rootfs "$MOUNT_DIR"
  --egress-mode "$EGRESS_MODE"
  --socket-gid "$SOCKET_GID"
  --startup-dependency "$STARTUP_DEPENDENCY"
)
if [[ -n "$OTEL_ENDPOINT" ]]; then
  verify_args+=(--otel-endpoint "$OTEL_ENDPOINT")
  verify_args+=(--otel-attribute-mode "$OTEL_ATTRIBUTE_MODE")
fi
if [[ -n "$VSOCK_PORT" ]]; then
  verify_args+=(--vsock-port "$VSOCK_PORT")
fi
if [[ "$WITH_SANDBOX_OBSERVER" == "1" ]]; then
  verify_args+=(--with-sandbox-observer)
fi
verify_args+=(--seccomp-notify "$SECCOMP_NOTIFY")
image_injection_stage verify-rootfs
"${sudo_cmd[@]}" "$SCRIPT_DIR/verify-rootfs.sh" "${verify_args[@]}"
image_injection_stage sync-rootfs
sync
image_injection_stage unmount-rootfs
"${sudo_cmd[@]}" umount "$MOUNT_DIR"
image_injection_stage detach-loop-device
"${sudo_cmd[@]}" losetup -d "$LOOP_DEVICE"
LOOP_DEVICE=""
image_injection_stage remove-mount-directory
rmdir "$MOUNT_DIR"
MOUNT_DIR=""
# Publish only the detached and verified image. A racing creator wins
# without having its file overwritten.
ln -T -- "$IMAGE_WORK/disk" "$OUTPUT_IMAGE"
rm -- "$IMAGE_WORK/disk"
rmdir "$IMAGE_WORK"
IMAGE_WORK=""
trap - EXIT INT TERM

echo "ACTRAIL_GUEST_IMAGE_READY"
echo "source_image=$SOURCE_IMAGE"
echo "output_image=$OUTPUT_IMAGE"
echo "guest_startup_dependency=$STARTUP_DEPENDENCY"
echo "guest_egress_mode=$EGRESS_MODE"
echo "guest_vsock_port=${VSOCK_PORT:-none}"
echo "workload_socket_gid=$SOCKET_GID"
echo "image_grow_mib=$GROW_MIB"
echo "sandbox_observer_installed=$WITH_SANDBOX_OBSERVER"
echo "seccomp_notify=$SECCOMP_NOTIFY"
echo "otel_endpoint_configured=$OTEL_ENDPOINT_CONFIGURED"
echo "otel_attribute_mode=$OTEL_ATTRIBUTE_MODE"
