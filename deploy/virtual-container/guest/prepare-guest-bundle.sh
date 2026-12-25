#!/usr/bin/env bash
# Assemble the AcTrail guest bundle: release binaries, their private library
# closure and the otel-http plugin assets. inject-image.sh installs it into the
# Guest image; the V2 data cases also mount it read-only for its openssl client.
set -euo pipefail

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="${ACTRAIL_REPO_ROOT:-$(cd -- "$SCRIPT_DIR/../../.." && pwd)}"
BUNDLE_DIR="${BUNDLE_DIR:-$ROOT_DIR/.actrail-guest-bundle}"
OTEL_PLUGIN_DIR="${ACTRAIL_OTEL_PLUGIN_DIR:-$ROOT_DIR/examples/plugins/builtin/otel-http}"
BUNDLE_SYSROOT="${BUNDLE_SYSROOT:-/}"
BUNDLE_TARGET_GLIBC="${BUNDLE_TARGET_GLIBC:-}"
BUNDLE_OPENSSL="${BUNDLE_OPENSSL:-}"
BUNDLE_MAX_SYMLINK_DEPTH="${BUNDLE_MAX_SYMLINK_DEPTH:-40}"
BUILD_PROFILE="${BUILD_PROFILE:-release}"
CARGO_TARGET_SUBDIRECTORY="${CARGO_TARGET_SUBDIRECTORY:-target}"
ACTRAIL_BUILD="${ACTRAIL_BUILD:-1}"
COPY_OPENSSL="${COPY_OPENSSL:-1}"
COPY_MUSL_PROBE="${COPY_MUSL_PROBE:-1}"
EBPF_TRANSPORT="${EBPF_TRANSPORT:-auto}"

for command_name in find install mktemp readelf readlink realpath sha256sum; do
  command -v "$command_name" >/dev/null 2>&1 || fail "missing command: $command_name"
done

case "$EBPF_TRANSPORT" in
  auto|perf-buffer|ring-buffer) ;;
  *) fail "EBPF_TRANSPORT must be auto, perf-buffer, or ring-buffer; got $EBPF_TRANSPORT" ;;
esac
case "$ACTRAIL_BUILD" in
  0|1) ;;
  *) fail "ACTRAIL_BUILD must be 0 or 1; got $ACTRAIL_BUILD" ;;
esac
case "$COPY_MUSL_PROBE" in
  0|1) ;;
  *) fail "COPY_MUSL_PROBE must be 0 or 1" ;;
esac
case "$COPY_OPENSSL" in
  0|1) ;;
  *) fail "COPY_OPENSSL must be 0 or 1; got $COPY_OPENSSL" ;;
esac

[[ -d "$BUNDLE_SYSROOT" ]] || fail "BUNDLE_SYSROOT is not a directory: $BUNDLE_SYSROOT"
BUNDLE_SYSROOT="$(readlink -f "$BUNDLE_SYSROOT")"

FINAL_BUNDLE_DIR="$(realpath -ms "$BUNDLE_DIR")"
case "$FINAL_BUNDLE_DIR" in
  /|'') fail "unsafe BUNDLE_DIR: $FINAL_BUNDLE_DIR" ;;
esac
[[ ! -L "$FINAL_BUNDLE_DIR" ]] || fail "BUNDLE_DIR must not be a symbolic link: $FINAL_BUNDLE_DIR"

elf_machine() {
  LC_ALL=C readelf -h "$1" 2>/dev/null \
    | awk -F: '/^[[:space:]]*Machine:/ {
        sub(/^[[:space:]]+/, "", $2)
        print $2
        exit
      }'
}

elf_needed() {
  LC_ALL=C readelf -d "$1" 2>/dev/null \
    | sed -n 's/.*Shared library: \[\([^]]*\)\].*/\1/p'
}

elf_interpreter() {
  LC_ALL=C readelf -l "$1" 2>/dev/null \
    | sed -n 's/.*Requesting program interpreter: \([^]]*\).*/\1/p'
}

elf_max_glibc() {
  LC_ALL=C readelf --version-info "$1" 2>/dev/null \
    | grep -o 'GLIBC_[0-9][0-9.]*' \
    | sed 's/^GLIBC_//' \
    | sort -Vu \
    | tail -1
}

version_gt() {
  local left="$1"
  local right="$2"
  [[ "$left" != "$right" ]] \
    && [[ "$(printf '%s\n%s\n' "$left" "$right" | sort -V | tail -1)" == "$left" ]]
}

resolve_sysroot_path() {
  local current="$1"
  local link=""
  local count=0

  current="$(realpath -ms "$current")"
  if [[ "$BUNDLE_SYSROOT" != "/" && "$current" != "$BUNDLE_SYSROOT"/* ]]; then
    return 1
  fi
  while [[ -L "$current" ]]; do
    count=$((count + 1))
    [[ "$count" -le "$BUNDLE_MAX_SYMLINK_DEPTH" ]] || return 1
    link="$(readlink "$current")"
    if [[ "$link" == /* ]]; then
      current="$(realpath -ms "$BUNDLE_SYSROOT$link")"
    else
      current="$(realpath -ms "$(dirname "$current")/$link")"
    fi
    if [[ "$BUNDLE_SYSROOT" != "/" && "$current" != "$BUNDLE_SYSROOT"/* ]]; then
      return 1
    fi
  done
  [[ -e "$current" ]] || return 1
  printf '%s\n' "$current"
}

LIBRARY_SEARCH_ROOTS=()
for relative_path in lib lib64 usr/lib usr/lib64; do
  candidate_root="$BUNDLE_SYSROOT/$relative_path"
  resolved_root="$(resolve_sysroot_path "$candidate_root" || true)"
  if [[ -n "$resolved_root" && -d "$resolved_root" ]]; then
    LIBRARY_SEARCH_ROOTS+=("$resolved_root")
  fi
done
[[ "${#LIBRARY_SEARCH_ROOTS[@]}" -gt 0 ]] \
  || fail "no library search directories found under BUNDLE_SYSROOT=$BUNDLE_SYSROOT"

find_library() {
  local soname="$1"
  local machine="$2"
  local candidate=""
  local resolved=""
  local candidate_machine=""

  while IFS= read -r candidate; do
    resolved="$(resolve_sysroot_path "$candidate" || true)"
    [[ -n "$resolved" ]] || continue
    candidate_machine="$(elf_machine "$resolved")"
    if [[ "$candidate_machine" == "$machine" ]]; then
      printf '%s\n' "$resolved"
      return 0
    fi
  done < <(
    find "${LIBRARY_SEARCH_ROOTS[@]}" \
      \( -type f -o -type l \) -name "$soname" -print 2>/dev/null \
      | LC_ALL=C sort -u
  )
  return 1
}

is_base_runtime_library() {
  case "$1" in
    ld-linux*.so*|ld64.so*|libc.so.*|libdl.so.*|libgcc_s.so.*|libm.so.*|\
libpthread.so.*|libresolv.so.*|librt.so.*|libutil.so.*|linux-vdso.so.*)
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

validate_elf() {
  local path="$1"
  local expected_machine="$2"
  local label="$3"
  local actual_machine=""
  local required_glibc=""

  actual_machine="$(elf_machine "$path")"
  [[ -n "$actual_machine" ]] || fail "$label is not a readable ELF file: $path"
  [[ "$actual_machine" == "$expected_machine" ]] \
    || fail "$label architecture mismatch: expected '$expected_machine', got '$actual_machine' ($path)"

  required_glibc="$(elf_max_glibc "$path" || true)"
  if [[ -n "$required_glibc" && -n "$TARGET_GLIBC_MAX" ]] \
    && version_gt "$required_glibc" "$TARGET_GLIBC_MAX"; then
    fail "$label requires GLIBC_$required_glibc but target limit is GLIBC_$TARGET_GLIBC_MAX ($path)"
  fi
}

# scripts/build-tls-sync-runtimes.sh can leave its output behind after an ABI
# check fails. Apply the same checks before hashing or copying the optional probe.
musl_probe_compatible() {
  LC_ALL=C readelf -h -d -Ws "$1" 2>/dev/null | awk -v machine="$TARGET_MACHINE" '
    $1 == "Type:" { shared = ($2 == "DYN") }
    $1 == "Machine:" {
      sub(/^[[:space:]]*Machine:[[:space:]]*/, "")
      arch_ok = ($0 == machine)
    }
    $2 == "(NEEDED)" && /libc\.so\.6|ld-linux|libgcc_s/ { bad = 1 }
    $7 == "UND" && $8 ~ /_dl_find_object|_Unwind_|@GLIBC_/ { bad = 1 }
    END { exit !(shared && arch_ok && !bad) }
  '
}

find_openssl() {
  local candidate=""
  local executable_root=""
  local resolved_root=""
  if [[ -n "$BUNDLE_OPENSSL" ]]; then
    [[ -f "$BUNDLE_OPENSSL" ]] || fail "BUNDLE_OPENSSL does not exist: $BUNDLE_OPENSSL"
    printf '%s\n' "$BUNDLE_OPENSSL"
    return 0
  fi
  if [[ "$BUNDLE_SYSROOT" == "/" ]] && command -v openssl >/dev/null 2>&1; then
    command -v openssl
    return 0
  fi
  for executable_root in usr/bin bin; do
    resolved_root="$(resolve_sysroot_path "$BUNDLE_SYSROOT/$executable_root" || true)"
    [[ -n "$resolved_root" && -d "$resolved_root" ]] || continue
    candidate="$resolved_root/openssl"
    if [[ -e "$candidate" ]]; then
      resolve_sysroot_path "$candidate"
      return
    fi
  done
  return 1
}

case "$BUILD_PROFILE" in
  debug)
    CARGO_PROFILE_ARGS=()
    TARGET_SUBDIR="debug"
    ;;
  release)
    CARGO_PROFILE_ARGS=(--release)
    TARGET_SUBDIR="release"
    ;;
  *)
    CARGO_PROFILE_ARGS=(--profile "$BUILD_PROFILE")
    TARGET_SUBDIR="$BUILD_PROFILE"
    ;;
esac

TARGET_BASE="${CARGO_TARGET_DIR:-$ROOT_DIR/$CARGO_TARGET_SUBDIRECTORY}"
TARGET_DIR="${ACTRAIL_BIN_DIR:-$TARGET_BASE/$TARGET_SUBDIR}"

if [[ "${1:-}" == --print-inputs ]]; then
  ACTRAIL_BUILD=0
  exec 3>&1 1>&2
fi
echo "== prepare AcTrail guest bundle =="
echo "root=$ROOT_DIR"
echo "bundle=$FINAL_BUNDLE_DIR"
echo "profile=$BUILD_PROFILE"
echo "sysroot=$BUNDLE_SYSROOT"
echo "ebpf_transport=$EBPF_TRANSPORT"

artifacts=(actraild actrailctl actrailviewer libactrail_tls_payload_probe_sync.so)
packages=(-p daemon -p ctl -p view -p tls_payload_probe_sync)
if [[ "${BUNDLE_RUNTIME_ONLY:-0}" == 0 ]]; then
  artifacts+=(actrail-sb)
  packages+=(-p sb)
elif [[ "$BUNDLE_RUNTIME_ONLY" == 1 ]]; then
  COPY_OPENSSL=0
else
  fail "BUNDLE_RUNTIME_ONLY must be 0 or 1"
fi
if [[ "$ACTRAIL_BUILD" == "1" ]]; then
  ACTRAIL_EBPF_EVENT_TRANSPORT="$EBPF_TRANSPORT" \
    cargo build "${CARGO_PROFILE_ARGS[@]}" "${packages[@]}"
fi

for name in "${artifacts[@]}"; do
  [[ -f "$TARGET_DIR/$name" ]] || fail "build artifact missing: $TARGET_DIR/$name"
done

TARGET_MACHINE="$(elf_machine "$TARGET_DIR/actraild")"
[[ -n "$TARGET_MACHINE" ]] || fail "cannot determine target architecture from $TARGET_DIR/actraild"
PROGRAM_INTERPRETER="$(elf_interpreter "$TARGET_DIR/actrailctl")"
case "$PROGRAM_INTERPRETER" in
  /*) ;;
  *) fail "cannot determine an absolute ELF interpreter for $TARGET_DIR/actrailctl" ;;
esac
interpreter_source="$(
  resolve_sysroot_path "$BUNDLE_SYSROOT$PROGRAM_INTERPRETER" || true
)"
[[ -n "$interpreter_source" && -x "$interpreter_source" ]] \
  || fail "actrailctl ELF interpreter is unavailable in target sysroot: $PROGRAM_INTERPRETER"

if [[ -n "$BUNDLE_TARGET_GLIBC" ]]; then
  [[ "$BUNDLE_TARGET_GLIBC" =~ ^[0-9]+(\.[0-9]+)*$ ]] \
    || fail "BUNDLE_TARGET_GLIBC must be a numeric version such as 2.34"
  TARGET_GLIBC_MAX="$BUNDLE_TARGET_GLIBC"
else
  target_libc="$(find_library libc.so.6 "$TARGET_MACHINE" || true)"
  [[ -n "$target_libc" ]] \
    || fail "cannot find target libc.so.6 for '$TARGET_MACHINE' under BUNDLE_SYSROOT=$BUNDLE_SYSROOT"
  TARGET_GLIBC_MAX="$(elf_max_glibc "$target_libc" || true)"
  [[ -n "$TARGET_GLIBC_MAX" ]] \
    || fail "cannot determine target GLIBC version from $target_libc"
fi
validate_elf "$interpreter_source" "$TARGET_MACHINE" "actrailctl ELF interpreter"

echo "target_machine=$TARGET_MACHINE"
echo "target_glibc_max=$TARGET_GLIBC_MAX"
echo "program_interpreter=$PROGRAM_INTERPRETER"

# Resolve once per invocation. The host can request this same dependency
# closure without creating a staging directory or writing a bundle.
ELF_INPUTS=()
dependencies=()
# Keep the standalone path list. The host also needs each copy's destination:
# a resolved library filename can differ from the SONAME used in the bundle.
record_input() {
  dependencies+=("$1")
  if [[ "$include_targets" == 1 ]]; then
    dependencies+=("${2:-}")
  fi
}
include_targets=0
if [[ "${2:-}" == --with-targets ]]; then
  include_targets=1
fi
record_input "$interpreter_source"
libraries=()
openssl_source=""
if [[ -n "${target_libc:-}" && -z "$BUNDLE_TARGET_GLIBC" ]]; then
  record_input "$target_libc"
fi
for name in "${artifacts[@]}"; do
  validate_elf "$TARGET_DIR/$name" "$TARGET_MACHINE" "bundle artifact"
  ELF_INPUTS+=("$TARGET_DIR/$name")
done
# The optional musl probe is loaded by traced workloads, not by the glibc daemon.
musl_probe="$TARGET_DIR/libactrail_tls_payload_probe_sync-musl.so"
if [[ "$COPY_MUSL_PROBE" == 0 || ! -f "$musl_probe" ]]; then
  musl_probe=""
elif musl_probe_compatible "$musl_probe"; then
  record_input "$musl_probe" "lib/${musl_probe##*/}"
else
  echo "warning: skipping incompatible musl TLS probe: $musl_probe" >&2
  musl_probe=""
fi
if [[ "$COPY_OPENSSL" == "1" ]]; then
  openssl_source="$(find_openssl || true)"
  if [[ -n "$openssl_source" ]]; then
    validate_elf "$openssl_source" "$TARGET_MACHINE" "openssl"
    ELF_INPUTS+=("$openssl_source")
    record_input "$openssl_source" openssl
  else
    echo "warning: openssl not found in BUNDLE_SYSROOT; guest image must provide it" >&2
  fi
fi

declare -a dependency_queue=()
declare -A dependency_seen=()

enqueue_dependencies() {
  local path="$1"
  local soname=""
  while IFS= read -r soname; do
    [[ -n "$soname" ]] || continue
    is_base_runtime_library "$soname" && continue
    [[ "$soname" != */* ]] || fail "unsafe ELF dependency name '$soname' in $path"
    if [[ -z "${dependency_seen[$soname]+x}" ]]; then
      dependency_seen["$soname"]=queued
      dependency_queue+=("$soname")
    fi
  done < <(elf_needed "$path")
}

for artifact in "${ELF_INPUTS[@]}"; do
  enqueue_dependencies "$artifact"
done

dependency_index=0
while [[ "$dependency_index" -lt "${#dependency_queue[@]}" ]]; do
  soname="${dependency_queue[$dependency_index]}"
  dependency_index=$((dependency_index + 1))
  library_source="$(find_library "$soname" "$TARGET_MACHINE" || true)"
  [[ -n "$library_source" ]] \
    || fail "cannot resolve dependency $soname for '$TARGET_MACHINE' under BUNDLE_SYSROOT=$BUNDLE_SYSROOT"
  validate_elf "$library_source" "$TARGET_MACHINE" "dependency $soname"
  record_input "$library_source" "lib/$soname"
  libraries+=("$library_source")
  dependency_seen["$soname"]=copied
  enqueue_dependencies "$library_source"
done

if [[ "${1:-}" == --print-inputs ]]; then
  printf '%s\0' "${dependencies[@]}" >&3
  exit 0
fi

bundle_parent="$(dirname "$FINAL_BUNDLE_DIR")"
mkdir -p "$bundle_parent"
STAGING_DIR="$(mktemp -d "$bundle_parent/.actrail-guest-bundle.XXXXXX")"
# The published bundle is mounted directly into unprivileged workloads.  Keep
# mktemp's private parent behavior during setup, but make the bundle root
# traversable before files are assembled and atomically published.
chmod 0755 "$STAGING_DIR"
cleanup_staging() {
  [[ -n "${STAGING_DIR:-}" && -d "$STAGING_DIR" ]] && rm -rf "$STAGING_DIR"
}
trap cleanup_staging EXIT

BUNDLE_DIR="$STAGING_DIR"
install -d -m 0755 \
  "$BUNDLE_DIR/lib" \
  "$BUNDLE_DIR/plugins/otel-http"
for name in "${artifacts[@]}"; do
  install -m 0755 "$TARGET_DIR/$name" "$BUNDLE_DIR/$name"
done

for plugin_file in \
  otel-http.plugin.toml \
  otel-http.config.toml \
  otel-http.config.v1.schema.json; do
  install -m 0644 \
    "$OTEL_PLUGIN_DIR/$plugin_file" \
    "$BUNDLE_DIR/plugins/otel-http/$plugin_file"
done

if [[ -n "$musl_probe" ]]; then
  install -m 0644 "$musl_probe" "$BUNDLE_DIR/lib/"
fi
if [[ -n "$openssl_source" ]]; then
  install -m 0755 "$openssl_source" "$BUNDLE_DIR/openssl"
fi
for index in "${!libraries[@]}"; do
  install -m 0644 "${libraries[$index]}" "$BUNDLE_DIR/lib/${dependency_queue[$index]}"
done

if [[ "${BUNDLE_RUNTIME_ONLY:-0}" == 0 ]]; then
  cat >"$BUNDLE_DIR/openssl.cnf" <<'EOF'
openssl_conf = openssl_init

[openssl_init]
providers = provider_sect

[provider_sect]
default = default_sect

[default_sect]
activate = 1
EOF
  chmod 0644 "$BUNDLE_DIR/openssl.cnf"
fi

cat >"$BUNDLE_DIR/BUNDLE-INFO" <<EOF
format=1
target_machine=$TARGET_MACHINE
target_glibc_max=$TARGET_GLIBC_MAX
program_interpreter=$PROGRAM_INTERPRETER
dependency_sysroot=$BUNDLE_SYSROOT
ebpf_transport_request=$EBPF_TRANSPORT
ebpf_transport_build_applied=$ACTRAIL_BUILD
build_profile=$BUILD_PROFILE
EOF

(
  cd "$BUNDLE_DIR"
  while IFS= read -r path; do
    sha256sum "$path"
  done < <(find . -type f ! -name MANIFEST.sha256 -print | LC_ALL=C sort)
) >"$BUNDLE_DIR/MANIFEST.sha256"

backup_dir="${FINAL_BUNDLE_DIR}.previous.$$"
[[ ! -e "$backup_dir" ]] || fail "temporary backup path already exists: $backup_dir"
if [[ -e "$FINAL_BUNDLE_DIR" ]]; then
  mv "$FINAL_BUNDLE_DIR" "$backup_dir"
fi
if mv "$STAGING_DIR" "$FINAL_BUNDLE_DIR"; then
  STAGING_DIR=""
  rm -rf "$backup_dir"
else
  [[ ! -e "$FINAL_BUNDLE_DIR" && -e "$backup_dir" ]] \
    && mv "$backup_dir" "$FINAL_BUNDLE_DIR"
  fail "failed to publish bundle at $FINAL_BUNDLE_DIR"
fi
trap - EXIT

echo "bundle_ready=$FINAL_BUNDLE_DIR"
find "$FINAL_BUNDLE_DIR" -maxdepth 2 -type f | sort
