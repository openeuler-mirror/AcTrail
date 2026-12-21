#!/bin/bash
# Kata's public actrailctl. Internal checks always call bin/actrailctl-private
# directly, so doctor and probe cannot recurse through this entry point.
set -e

root=${ACTRAIL_WORKLOAD_ROOT:-/opt/actrail}
config=(--config "$root/etc/actrail/operator.conf")
args=()
subcommand=
requested_mode=
help=false

# Stop at "--" or the first positional argument to launch.
# The rest belongs to the Agent, even if it looks like a client option.
while (( $# )); do
  case "$1" in
    --) break ;;
    -h|--help) help=true ;;
    --config|--config=*) config=() ;;
    --seccomp-notify) requested_mode=${2-} ;;
    --seccomp-notify=*) requested_mode=${1#*=} ;;
    -*) ;;
    *)
      [[ $subcommand != launch ]] || break
      if [[ -z $subcommand ]]; then subcommand=$1; fi
      ;;
  esac
  args+=("$1")
  case "$1" in
    --config|--socket-path|--request-id|--name|--tag|--host-ebpf|--seccomp-notify|\
    --agent-host-config|--checkpoint|--exit-settle-deadline-ms)
      if (( $# > 1 )) && [[ $2 != -- ]]; then
        shift
        args+=("$1")
      fi
      ;;
  esac
  shift
done

if [[ $subcommand == init ]]; then
  # init --output and --config are mutually exclusive.
  config=()
elif [[ $subcommand == launch && $help == false ]]; then
  "$root/bin/verify-interface"
  mode=$(sed -n 's/^seccomp_notify=//p' "$root/WORKLOAD-INTERFACE")
  case "$mode" in
    disabled|auto|required) ;;
    *) echo "Invalid seccomp_notify in WORKLOAD-INTERFACE" >&2; exit 1 ;;
  esac
  if [[ -z $requested_mode ]]; then
    args+=(--seccomp-notify "$mode")
  elif [[ $requested_mode != "$mode" ]]; then
    echo "Kata deployment requires --seccomp-notify $mode" >&2
    exit 2
  fi
fi

exec "$root/bin/actrailctl-private" "${config[@]}" "${args[@]}" "$@"
