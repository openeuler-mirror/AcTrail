# Virtual container deployment

The agent runs in a Kata workload container. AcTrail collects data in the guest (the operating system inside the VM), and the Collector on the host receives and stores the records. The supported VM backends are **StratoVirt and Cloud Hypervisor (CH)**. This guide uses StratoVirt by default. Both backends support record export over a **CNI network** or **vsock**.

After deployment, you should be able to complete a task with the agent in the workload container and find the exported records for that task in the Collector's output file on the host. See [Verify the deployment](#verify-the-deployment).

```mermaid
flowchart LR
    subgraph Host["Linux host"]
        Runtime["containerd / Kata<br/>StratoVirt or Cloud Hypervisor"]
        Collector["Record receiver<br/>OpenTelemetry Collector"]
        Saved[("Exported records")]
        subgraph GuestA["Guest A with its own Linux kernel"]
            DaemonA["Full collection daemon<br/>actraild"]
            LocalA[("Records in guest A")]
            subgraph WorkloadA["Workload container A"]
                CtlA["Task control tool"]
                TaskA["Agent A and child processes"]
                CtlA -->|"Launch"| TaskA
            end
            CtlA -->|"Shared control socket"| DaemonA
            TaskA -->|"Activity in guest A's kernel"| DaemonA
            DaemonA -->|"Save"| LocalA
        end
        subgraph GuestB["Guest B with its own Linux kernel"]
            DaemonB["Full collection daemon<br/>actraild"]
            LocalB[("Records in guest B")]
            subgraph WorkloadB["Workload container B"]
                CtlB["Task control tool"]
                TaskB["Agent B and child processes"]
                CtlB -->|"Launch"| TaskB
            end
            CtlB -->|"Shared control socket"| DaemonB
            TaskB -->|"Activity in guest B's kernel"| DaemonB
            DaemonB -->|"Save"| LocalB
        end
        Runtime -->|"Create"| GuestA
        Runtime -->|"Create"| GuestB
        DaemonA -->|"OTLP via network<br/>or vsock"| Collector
        DaemonB -->|"OTLP via network<br/>or vsock"| Collector
        Collector -->|"Save"| Saved
    end
```

## Requirements

- Both the host and guest must run openEuler 24.03 on x86_64 or aarch64. The host requires root access, a working `/dev/kvm`, at least 16 GiB of memory, and at least 40 GiB of disk space.
- All packages, the Kata static archive, the guest kernel, and the images must match the host architecture. The host must have access to OS repositories, release files, image registries, and the model service.
- Open two **root Bash sessions** on the host. Keep terminal A open for deployment, startup, verification, and cleanup. Use terminal B to enter the workload container and run the agent.

## Dependencies and sources

| Dependency | Source and purpose |
| --- | --- |
| AcTrail RPM | Select a build with the Kata tools, templates, programs, TLS runtime libraries and plugins from [AcTrail releases](https://gitcode.com/openeuler/AcTrail/releases/latest/) |
| Host runtime and tools | containerd, StratoVirt, CNI plugins, Podman, socat, Squid, and image build tools from the openEuler repositories |
| Kata | Extract the [3.32.0 static archive](https://github.com/kata-containers/kata-containers/releases/tag/3.32.0) to `/opt/kata` for the runtime, shim, kata-agent, Cloud Hypervisor, and configuration templates |
| Guest kernel | `6.18.56-208-debug` or a compatible kernel that supports eBPF collection, virtio-fs file sharing, and vsock communication |
| Guest base image | Build an openEuler 24.03 LTS SP3 image using the tools in the RPM and the Kata static archive |
| Collector | Install the [OpenTelemetry Collector Contrib 0.157.0](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/tag/v0.157.0) RPM for your host architecture |
| Agent | [xiaoO 0.2.3 RPM](https://gitcode.com/openeuler/xiaoO) or one of two npm packages, `opencode-ai@1.19.5` and `@anthropic-ai/claude-code@2.1.325` |

## Deployment workflow

**Choose CNI or vsock for record export when you [configure networking](#configure-networking-and-record-export). Both options require a CNI workload network for the agent to access the model.** CNI export connects directly to the Collector on the host. For vsock export, also start forwarding on the host and configure a forwarding service in the guest. The remaining preparation, daemon installation, and verification steps are the same for both options.

```mermaid
flowchart LR
    Input["Gather prerequisites<br/>RPMs / Kata / kernel / image"] --> Runtime["Install the host runtime<br/>Prepare the guest base image"]
    Runtime --> Net["Assign subnet and addresses<br/>Set up network, agent, proxy, and Collector"]
    Net --> Guest["Install the guest daemon<br/>Configure the service and export"]
    Guest --> Task["A starts the background container<br/>B runs the agent"]
```

## Installation and configuration

### Install AcTrail and the host tools

Download the RPM for your host architecture from the AcTrail releases page above. Fill in the directory and filename, then install the package. DNF installs the required runtime libraries automatically. Install the virtualization, networking, and image build tools from the openEuler repositories.

```bash
INPUT='<absolute path to the RPM directory>'
RPM_NAME='<AcTrail RPM filename>'
export RPM="$INPUT/$RPM_NAME"
dnf install -y "$RPM"
dnf install -y containerd stratovirt containernetworking-plugins podman \
  socat squid firewalld nodejs npm curl jq python3 bpftool binutils gawk sed grep \
  iproute util-linux parted e2fsprogs cpio gzip tar zstd file findutils \
  bash coreutils ca-certificates glibc-common kmod systemd-udev
```

If you use only CH, you can omit `stratovirt` from the DNF command. The Kata static archive in the next step provides the CH executable.

Use an AcTrail RPM that includes the Kata deployment tools. If this check fails, obtain a package containing the tools before continuing.

```bash
export DEPLOY=/usr/libexec/actrail/kata
test -x "$DEPLOY/host/cni-netns.sh" && echo cni-netns-ready
python3 "$DEPLOY/host/prepare-artifacts.py" --help
```

**Install Collector Contrib.** Download the **Linux Contrib RPM for version 0.157.0** from the Collector releases page in the dependency table and save it in the directory specified by `INPUT`.

```bash
COLLECTOR_RPM_NAME='<otelcol-contrib RPM filename>'
dnf install -y "$INPUT/$COLLECTOR_RPM_NAME"
```

You will use `otelcol-contrib` to configure and start the receiver later. See [Configure and start the host services](#configure-and-start-the-host-services).

### Prepare the deployment directory and Kata runtime

`SB` holds the base image, export configuration and workspace. The RPM provides the deployment tools and templates.

```bash
export SB=$(mktemp -d /var/tmp/actrail-kata.XXXXXX)
install -d -m 0755 "$SB"
export BACKEND=stratovirt  # For Cloud Hypervisor, change this to cloud-hypervisor
export IMAGE=localhost/actrail-workload:24.03
export BASE_IMAGE="$SB/base.img"
export RAW="$SB/collector/traces.jsonl"
WORKDIR="$SB/workspace"
install -d "$SB/build" "$SB/collector" "$WORKDIR"
```

Download the 3.32.0 static archive from the Kata releases page above. Choose `kata-static-3.32.0-amd64.tar.zst` for `x86_64` or `kata-static-3.32.0-arm64.tar.zst` for `aarch64`. Enter the archive path and extract it to install the files under `/opt/kata`. Skip extraction if the same version is already installed.

```bash
tar --zstd -xf '<absolute path to the Kata static archive>' -C /
```

Register the shim for `io.containerd.kata332.v2` with containerd and set the service's executable search path.

```bash
install -d /usr/local/bin /etc/systemd/system/containerd.service.d
SHIM=/usr/local/bin/containerd-shim-kata332-v2
if [[ ! -e "$SHIM" && ! -L "$SHIM" ]]; then
  ln -s /opt/kata/bin/containerd-shim-kata-v2 "$SHIM"
fi
cat > /etc/systemd/system/containerd.service.d/10-kata-path.conf <<'EOF'
[Service]
Environment="PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin"
EOF
systemctl daemon-reload
systemctl restart containerd
```

### Prepare the workload image

Build the agent's runtime image and create the `actrail` user. Podman pulls the base image and installs the tools and runtime libraries in the container as specified in the `Containerfile`. You will prepare the guest disk image separately in the next step.

```bash
cat > "$SB/build/Containerfile" <<'EOF'
FROM docker.io/openeuler/openeuler:24.03-lts
RUN dnf install -y bash ca-certificates curl nodejs npm python3 util-linux shadow \
    coreutils gawk grep sed glibc-common libgcc \
    && groupadd -g 39000 actrail \
    && useradd -u 1000 -g 39000 -m -s /bin/bash actrail \
    && dnf clean all
ENV PATH="/opt/actrail/cli:${PATH}:/opt/agent"
CMD ["/bin/bash"]
EOF
podman build --format oci -t "$IMAGE" "$SB/build"
(
  set -e
  tmp=$(mktemp -d "$SB/build/import.XXXXXX")
  trap 'rm -f -- "$tmp/workload.tar" && rmdir -- "$tmp"' EXIT
  podman save --format oci-archive -o "$tmp/workload.tar" "$IMAGE"
  ctr -n default images import "$tmp/workload.tar"
)
```

### Prepare the guest kernel and base image

Enter the path to a guest kernel that matches the host architecture and the selected backend. For CH, use a `vmlinux` kernel that CH can load. The kernel must support eBPF, BTF, system call tracing, perf, kprobes, uprobes, virtio-fs, and vsock. If any of these features use kernel modules, make sure the corresponding modules are available in the guest and load them before use.

```bash
export KERNEL='<absolute path to the guest kernel file>'
```

The following tool uses DNF to install basic guest dependencies such as systemd and socat. It extracts kata-agent and its associated services and policies from the Kata initrd and builds an openEuler 24.03 LTS SP3 base disk image with an ext4 root partition at `/dev/vda1`. You will install AcTrail in a copy of this image later.

```bash
bash "$DEPLOY/guest/build-openeuler-image.sh" \
  --output-image "$BASE_IMAGE" \
  --kata-initrd /opt/kata/share/kata-containers/kata-containers-initrd.img \
  --expected-agent-version 3.32.0 --require-agent-policy
```

### Configure networking and record export

Configure model access and record export separately. The agent accesses the model through the CNI network and the Squid proxy on the host. Records can go directly over the CNI network or through a vsock relay between the VM and the host.

If you already have a CNI network that can reach the Collector, use CNI export directly. Choose vsock if the export channel needs to be independent of the guest's workload network configuration.

```mermaid
flowchart LR
    subgraph Guest["Kata Guest"]
        Task["Workload container"]
        Daemon["actraild"]
        Relay["socat in the guest<br/>vsock mode only"]
    end
    subgraph Host["Host"]
        Bridge["CNI bridge"]
        Proxy["HTTP CONNECT proxy<br/>For external network access"]
        HostRelay["Host forwarding<br/>StratoVirt via AF_VSOCK<br/>CH via a Unix socket per VM"]
        Collector["Collector"]
    end
    Task -->|"HTTPS requests"| Bridge
    Bridge --> Proxy --> Model["Model service / task websites"]
    Daemon -->|"OTLP over the network"| Bridge
    Bridge --> Collector
    Daemon -->|"Local OTLP for vsock"| Relay
    Relay -->|"vsock"| HostRelay --> Collector
```

#### Configure the shared workload network

Configure the workload network for the guest. **Complete this section for both CNI and vsock export**, then choose how to export records.

The example uses a `/24` subnet. Choose values for `BR`, `SUBNET`, and the ports that are available on the host.

```bash
export BR=actrail-cni0 GW=10.89.77.1 SUBNET=10.89.77.0/24
export PROXY_PORT=3128 COL_PORT=4318 GUEST_PORT=14318
export ACTRAIL_TEST_CNI_CONFIG="$SB/cni.json"
ip link add "$BR" type bridge
ip addr add "$GW/24" dev "$BR"
ip link set "$BR" up
cat > "$ACTRAIL_TEST_CNI_CONFIG" <<EOF
{
  "cniVersion":"0.4.0", "name":"actrail-test", "type":"bridge",
  "bridge":"$BR", "isGateway":true, "ipMasq":false,
  "ipam":{"type":"host-local","ranges":[[{"subnet":"$SUBNET","gateway":"$GW"}]]}
}
EOF
CNI_BRIDGE=$(rpm -ql containernetworking-plugins | awk '/\/bridge$/ {print; exit}')
export ACTRAIL_TEST_CNI_PATH="${CNI_BRIDGE%/*}"
test -x "$CNI_BRIDGE" && test -x "$ACTRAIL_TEST_CNI_PATH/host-local" && echo cni-plugins-ready
```

After `cni-plugins-ready` appears, configure a firewall zone for the new bridge to allow the guest to access the host proxy. If the `actrail-test` zone already exists, skip the command that creates it.

```bash
systemctl enable --now firewalld
firewall-cmd --permanent --new-zone=actrail-test
firewall-cmd --permanent --zone=actrail-test --add-interface="$BR"
firewall-cmd --permanent --zone=actrail-test --add-port="$PROXY_PORT/tcp"
firewall-cmd --reload
```

#### Option 1 — Export over the CNI network

The guest sends records directly to the Collector on the host through its network interface. Run the following commands if you choose this option.

```bash
export EGRESS=network
export OTEL_ENDPOINT="http://$GW:$COL_PORT/v1/traces"
firewall-cmd --permanent --zone=actrail-test --add-port="$COL_PORT/tcp"
firewall-cmd --reload
```

#### Option 2 — Export over vsock

A local relay in the guest forwards records over vsock to the Collector on the host. If you choose this option, skip the CNI export commands above and run the following commands.

```bash
export EGRESS=vsock
export VSOCK_PORT=43180
export OTEL_ENDPOINT="http://127.0.0.1:$GUEST_PORT/v1/traces"
```

### Prepare the agent and mount directory

Choose an agent, install it on the host, and copy its executable to the mount directory. For npm installations, the host must have access to the npm registry and package download URLs.

**xiaoO** — Place the xiaoO 0.2.3 RPM for your host architecture in the `INPUT` directory and fill in the actual filename.

```bash
AGENT=xiaoo
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=xiaoo
XIAOO_RPM_NAME='<xiaoO RPM filename>'
dnf install -y "$INPUT/$XIAOO_RPM_NAME"
install -D -m 0755 /usr/bin/xiaoo "$AGENT_DIR/$AGENT_COMMAND"
```

**OpenCode**

```bash
AGENT=opencode
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=opencode.exe
npm install -g opencode-ai@1.19.5
install -D -m 0755 "$(npm root -g)/opencode-ai/bin/opencode.exe" \
  "$AGENT_DIR/$AGENT_COMMAND"
```

**Claude Code**

```bash
AGENT=claude
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=claude.exe
npm install -g @anthropic-ai/claude-code@2.1.325
install -D -m 0755 "$(npm root -g)/@anthropic-ai/claude-code/bin/claude.exe" \
  "$AGENT_DIR/$AGENT_COMMAND"
```

Give the workload user write access to the working directory.

```bash
chown 1000:39000 "$WORKDIR"
```

### Configure and start the host services

#### Start the proxy for model access

Replace `<MODEL_DOMAIN>` with the actual model domain. Append any other HTTPS domains the agent needs to access, separated by spaces.

```bash
ALLOW_HOSTS='<MODEL_DOMAIN> openeuler.org www.openeuler.org'
install -d -o squid -g squid "$SB/proxy"
cat > "$SB/squid.conf" <<EOF
http_port $GW:$PROXY_PORT
acl guest src $SUBNET
acl targets dstdomain $ALLOW_HOSTS
acl tunnel method CONNECT
acl tls_port port 443
http_access allow guest tunnel tls_port targets
http_access deny all
cache deny all
pid_filename $SB/proxy/squid.pid
cache_log $SB/proxy/cache.log
access_log stdio:$SB/proxy/access.log
EOF
squid -n actrail-test -f "$SB/squid.conf"
```

#### Start the Collector

The Collector receives OTLP records over either path and writes them to the `$RAW` file on the host.

```bash
COLLECTOR=$(command -v otelcol-contrib)
cat > "$SB/collector.yaml" <<EOF
receivers:
  otlp:
    protocols:
      http:
        endpoint: 0.0.0.0:$COL_PORT
exporters:
  file:
    path: $RAW
    format: json
    append: true
service:
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [file]
EOF
"$COLLECTOR" --config="$SB/collector.yaml" >"$SB/collector/service.log" 2>&1 &
```

#### Start vsock forwarding on the host

Host forwarding is required only for `EGRESS=vsock`. CNI export connects directly to the Collector. StratoVirt uses an AF_VSOCK listener on the host.

```bash
if [[ "$EGRESS" == vsock && "$BACKEND" == stratovirt ]]; then
  modprobe vhost_vsock
  socat -d -d VSOCK-LISTEN:$VSOCK_PORT,fork TCP4:127.0.0.1:$COL_PORT \
    >"$SB/vsock.log" 2>&1 &
fi
```

**Export over vsock with CH.** Each VM uses a separate Unix socket at `/run/vc/vm/<sandbox>/clh.sock_$VSOCK_PORT`. On the host, configure the systemd units to use the forwarding scripts in the RPM, set the ports, and enable the directory watcher. It starts and stops the corresponding forwarding instance as each VM starts and stops.

```bash
if [[ "$EGRESS" == vsock && "$BACKEND" == cloud-hypervisor ]]; then
  CH_EGRESS="$DEPLOY/vsock-egress"
  CH_DROPIN=/etc/systemd/system/actrail-vsock-host-cloud-hypervisor@.service.d
  install -d "$CH_DROPIN"
  for unit in "$CH_EGRESS"/systemd/actrail-vsock-host-cloud-hypervisor*; do
    sed "s|/usr/local/libexec/actrail-vsock-egress/|$CH_EGRESS/|g" "$unit" > "/etc/systemd/system/$(basename "$unit")"
  done
  cat > "$CH_DROPIN/ports.conf" <<EOF
[Service]
ExecStart=
ExecStart=$CH_EGRESS/host-bridge.sh --backend cloud-hypervisor --clh-vsock-socket /run/vc/vm/%I/clh.sock --vsock-port $VSOCK_PORT --collector-port $COL_PORT
EOF
  systemctl daemon-reload
  systemctl enable --now actrail-vsock-host-cloud-hypervisor-reconcile.path
fi
```

### Prepare and activate the deployment

Run the following commands on the host after setting `EGRESS`, `BACKEND`, `OTEL_ENDPOINT` and `KERNEL`. The tool reads the programs, runtime libraries and dedicated Guest OTEL plugin template from the RPM, installs the collection service into a copy of the base image, and prepares the client directory and Kata configuration.

```bash
unset ART
case "$BACKEND" in
  stratovirt) HV=/usr/bin/stratovirt ;;
  cloud-hypervisor) HV=/opt/kata/bin/cloud-hypervisor ;;
esac
case "$EGRESS" in
  network) EGRESS_ARGS=(--egress-mode network) ;;
  vsock) EGRESS_ARGS=(--egress-mode vsock-bridge --vsock-port "$VSOCK_PORT") ;;
esac
python3 "$DEPLOY/host/prepare-artifacts.py" \
  --backend "$BACKEND" --hypervisor "$HV" --kernel "$KERNEL" \
  --image-source "$BASE_IMAGE" --workload-image "$IMAGE" --image-pull-policy never \
  "${EGRESS_ARGS[@]}" --otel-endpoint "$OTEL_ENDPOINT" --activate &&
  ART=$(readlink -e "/var/lib/actrail/kata/current/$BACKEND-$EGRESS")
```

Continue only if the command succeeds and prints `ACTRAIL_ARTIFACTS_READY`. On failure, resolve the error before proceeding to avoid using an older deployment. Each version contains `guest.img`, `configuration-data.toml`, `workload-bundle/` and `manifest.json`. The tool reuses a valid cached package when its inputs match. Each backend and export mode pair has one `current` link. The `--activate` option updates it after successful preparation. Activation leaves older packages on disk. Monitor free space and remove old packages only during offline maintenance after checking all links, configuration, processes and mounts for references. A read-only mount provides the client and its libraries to the workload.

## Startup and verification

### Terminal A · Start the workload container on the host

Use the session where you completed deployment. `EGRESS` selects the trace export path. `CID` names both the container and its network namespace. Both export paths use `cni-netns.sh add` to set up the agent's network. Pass the returned path to `ctr run --with-ns`.

```bash
CID="actrail-$AGENT-$(date +%Y%m%d-%H%M%S)-$(cut -c1-8 /proc/sys/kernel/random/uuid)"
TRACE="$EGRESS-$CID"
(
  set -e
  test -f "${ART:?}/manifest.json"
  test -x "$AGENT_DIR/$AGENT_COMMAND"
  CNI_NETNS=$("$DEPLOY/host/cni-netns.sh" add "$CID")
  trap '"$DEPLOY/host/cni-netns.sh" del "$CID"' EXIT
  ctr -n default run -d --runtime io.containerd.kata332.v2 \
    --runtime-config-path "$ART/configuration-data.toml" \
    --with-ns "network:$CNI_NETNS" \
    --env TERM=xterm-256color --env HOME=/home/actrail \
    --env "TRACE=$TRACE" --env "AGENT_COMMAND=$AGENT_COMMAND" \
    --env "HTTP_PROXY=http://$GW:$PROXY_PORT" --env "HTTPS_PROXY=http://$GW:$PROXY_PORT" \
    --env "http_proxy=http://$GW:$PROXY_PORT" --env "https_proxy=http://$GW:$PROXY_PORT" \
    --env "NO_PROXY=127.0.0.1,localhost,$GW" --env "no_proxy=127.0.0.1,localhost,$GW" \
    --mount "type=bind,src=$ART/workload-bundle,dst=/opt/actrail,options=rbind:ro" \
    --mount type=bind,src=/dev/actrail,dst=/run/actrail,options=rbind:ro \
    --mount "type=bind,src=$AGENT_DIR,dst=/opt/agent,options=rbind:ro" \
    --mount "type=bind,src=$WORKDIR,dst=/workspace,options=rbind:rw" \
    "$IMAGE" "$CID" /bin/sleep 14400 < /dev/null
  trap - EXIT
  echo "CID=$CID"
)
```

If startup fails, the command releases the namespace it created. On success, it prints `CID=...`. The container runs in the background for up to four hours. The container accesses the guest's `/dev/actrail` directory at `/run/actrail`. The client and agent mounts are read-only. The writable `/workspace` maps to `$WORKDIR` on the host.

In terminal A, wait up to 60 seconds for the guest control socket. Continue when you see `control.sock-ready`. A timeout leaves the container running. Diagnose the problem and retry the check, or follow the cleanup steps below.

```bash
ctr -n default tasks exec --exec-id "ready-$(date +%s)" --user 1000:39000 "$CID" \
  /usr/bin/timeout 60 /bin/bash -c 'until test -S /run/actrail/control.sock; do sleep 1; done; echo control.sock-ready' \
  < /dev/null
```

### Terminal B · Enter the container and launch the agent

In a second root shell on the same host, paste and run the entire `CID=...` line printed by terminal A. Then enter the workload container as `actrail`.

```bash
ctr -n default tasks exec -t --exec-id "tui-$(date +%s)" --user 1000:39000 "${CID:?}" /bin/bash
```

Inside the container, configure the model endpoint, model name, and API key. xiaoO uses `$HOME/.config/xiaoo/config.toml` and OpenCode uses `$HOME/.config/opencode/opencode.json`. For Claude Code, follow its sign-in or model configuration instructions. Then launch the agent and send a test message.

```bash
cd /workspace
actrailctl launch --name "$TRACE" --host-ebpf required -- "$AGENT_COMMAND"
```

### Verify the deployment

**Terminal B, inside the container.** After receiving a reply, exit the agent and check the connection to the guest daemon.

```bash
actrailctl doctor
```

Look for `storage_ready=true`. Run `exit` to return to the host. The container keeps running in the background.

**Terminal A, on the host.** Count the spans the Collector received for this run's `$TRACE`.

```bash
jq -r --arg trace "${TRACE:?}" '
  .resourceSpans[]?
  | select(any(.resource.attributes[]?; .key == "actrail.trace.display_name" and .value.stringValue == $trace))
  | .scopeSpans[]?.spans[]? | 1
' "${RAW:?}" | awk 'END { print "spans =", NR; exit (NR == 0) }'
```

`spans = N` with `N > 0` confirms the export. Records arrive in batches. If there is no match yet, wait a few seconds and retry.

### Terminal A · Clean up the task

After leaving the container in terminal B, stop the task, remove the container, and release the network namespace using the original CNI configuration. The workspace and exported records remain on the host.

```bash
ctr -n default tasks rm -f "${CID:?}" &&
  ctr -n default containers rm "$CID" &&
  "$DEPLOY/host/cni-netns.sh" del "$CID"
```
