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
- Run the following host commands in the same **root Bash session** until instructed to enter the workload container.

## Dependencies and sources

| Dependency | Source and purpose |
| --- | --- |
| AcTrail RPM | [AcTrail releases](https://gitcode.com/openeuler/AcTrail/releases/latest/) provide the programs, TLS runtime libraries, and plugins |
| AcTrail source code | Get the version that matches the RPM from the [AcTrail repository](https://gitcode.com/openeuler/AcTrail) for the guest base image build tools and configuration templates |
| Host runtime and tools | containerd, StratoVirt, CNI plugins, Podman, socat, Squid, and image build tools from the openEuler repositories |
| Kata | Extract the [3.32.0 static archive](https://github.com/kata-containers/kata-containers/releases/tag/3.32.0) to `/opt/kata` for the runtime, shim, kata-agent, Cloud Hypervisor, and configuration templates |
| Guest kernel | `6.18.56-208-debug` or a compatible kernel that supports eBPF collection, virtio-fs file sharing, and vsock communication |
| Guest base image | Build an openEuler 24.03 LTS SP3 image using the repository tools and the Kata static archive |
| Collector | Install the [OpenTelemetry Collector Contrib 0.157.0](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/tag/v0.157.0) RPM for your host architecture |
| Agent | [xiaoO 0.2.3 RPM](https://gitcode.com/openeuler/xiaoO) or one of two npm packages, `opencode-ai@1.19.5` and `@anthropic-ai/claude-code@2.1.325` |

## Deployment workflow

**Choose CNI or vsock for record export when you [configure networking](#configure-networking-and-record-export). Both options require a CNI workload network for the agent to access the model.** CNI export connects directly to the Collector on the host. For vsock export, also start forwarding on the host and configure a forwarding service in the guest. The remaining preparation, daemon installation, and verification steps are the same for both options.

```mermaid
flowchart LR
    Input["Gather prerequisites<br/>RPMs / Kata / kernel / image"] --> Runtime["Install the host runtime<br/>Prepare the guest base image"]
    Runtime --> Net["Assign subnet and addresses<br/>Set up network, agent, proxy, and Collector"]
    Net --> Guest["Install the guest daemon<br/>Configure the service and export"]
    Guest --> Task["Start the workload<br/>Run the agent"]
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
  socat squid firewalld nodejs npm curl jq python3 bpftool \
  iproute util-linux parted e2fsprogs cpio gzip tar zstd file findutils \
  bash coreutils ca-certificates glibc-common kmod systemd-udev
```

If you use only CH, you can omit `stratovirt` from the DNF command. The Kata static archive in the next step provides the CH executable.

**Install Collector Contrib.** Download the **Linux Contrib RPM for version 0.157.0** from the Collector releases page in the dependency table and save it in the directory specified by `INPUT`.

```bash
COLLECTOR_RPM_NAME='<otelcol-contrib RPM filename>'
dnf install -y "$INPUT/$COLLECTOR_RPM_NAME"
```

You will use `otelcol-contrib` to configure and start the receiver later. See [Configure and start the host services](#configure-and-start-the-host-services).

### Prepare the deployment directory and Kata runtime

The `SB` directory holds the images, configuration, and working directory for this deployment. The following commands create a new directory. To use a fixed location, replace the first line with `export SB='<absolute path to a new deployment directory>'`. Download the source version that matches the RPM from the AcTrail repository above and extract it. Set `SRC` to the extracted source directory.

```bash
export SB=$(mktemp -d /var/tmp/actrail-kata.XXXXXX)
install -d -m 0755 "$SB"
SRC='<absolute path to the AcTrail source directory>'
export DEPLOY="$SRC/deploy/virtual-container"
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
    coreutils glibc-common libgcc \
    && groupadd -g 39000 actrail \
    && useradd -u 1000 -g 39000 -m -s /bin/bash actrail \
    && dnf clean all
CMD ["/bin/bash"]
EOF
podman build --format oci -t "$IMAGE" "$SB/build"
podman save --format oci-archive -o "$SB/workload.tar" "$IMAGE"
ctr -n default images import "$SB/workload.tar"
```

### Prepare the guest kernel and base image

Enter the path to a guest kernel that matches the host architecture and the selected backend. For CH, use a `vmlinux` kernel that CH can load. The kernel must support eBPF, BTF, system call tracing, perf, kprobes, uprobes, virtio-fs, and vsock. If any of these features use kernel modules, make sure the corresponding modules are available in the guest and load them before use.

```bash
export KERNEL='<absolute path to the guest kernel file>'
```

The following tool uses DNF to install basic guest dependencies such as systemd and socat. It extracts kata-agent and its associated services and policies from the Kata initrd and builds an openEuler 24.03 LTS SP3 base disk image with an ext4 root partition at `/dev/vda1`. You will install AcTrail in a copy of this image later.

```bash
bash "$DEPLOY/guest/build-openeuler-image.sh" \
  --rootfs "$SB/rootfs" \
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
export CNI_CONFIG="$SB/cni.json"
ip link add "$BR" type bridge
ip addr add "$GW/24" dev "$BR"
ip link set "$BR" up
cat > "$CNI_CONFIG" <<EOF
{
  "cniVersion":"0.4.0", "name":"actrail-test", "type":"bridge",
  "bridge":"$BR", "isGateway":true, "ipMasq":false,
  "ipam":{"type":"host-local","ranges":[[{"subnet":"$SUBNET","gateway":"$GW"}]]}
}
EOF
CNI_BRIDGE=$(rpm -ql containernetworking-plugins | awk '/\/bridge$/ {print; exit}')
export CNI_PATH=$(dirname "$CNI_BRIDGE")
```

Configure a firewall zone for the new bridge to allow the guest to access the host proxy. If the `actrail-test` zone already exists, skip the command that creates it.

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
export MODE=network
export OTEL_ENDPOINT="http://$GW:$COL_PORT/v1/traces"
firewall-cmd --permanent --zone=actrail-test --add-port="$COL_PORT/tcp"
firewall-cmd --reload
```

#### Option 2 — Export over vsock

A local relay in the guest forwards records over vsock to the Collector on the host. If you choose this option, skip the CNI export commands above and run the following commands.

```bash
export MODE=vsock
export VSOCK_PORT=43180
export OTEL_ENDPOINT="http://127.0.0.1:$GUEST_PORT/v1/traces"
```

#### Prepare the common directory for the image and configuration

**Complete this section after choosing either CNI or vsock export.** Use the selected `MODE` to create a directory for the guest image and configuration. The remaining steps use this directory.

```bash
ART="$SB/$MODE"
install -d "$ART"
```

### Prepare the agent and mount directory

Choose an agent, install it on the host, and copy its executable to the mount directory. For npm installations, the host must have access to the npm registry and package download URLs.

**xiaoO** — Place the xiaoO 0.2.3 RPM for your host architecture in the `INPUT` directory and fill in the actual filename.

```bash
AGENT=xiaoo
AGENT_COMMAND=xiaoo
XIAOO_RPM_NAME='<xiaoO RPM filename>'
dnf install -y "$INPUT/$XIAOO_RPM_NAME"
install -D -m 0755 /usr/bin/xiaoo "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**OpenCode**

```bash
AGENT=opencode
AGENT_COMMAND=opencode.exe
npm install -g opencode-ai@1.19.5
install -D -m 0755 "$(npm root -g)/opencode-ai/bin/opencode.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**Claude Code**

```bash
AGENT=claude
AGENT_COMMAND=claude.exe
npm install -g @anthropic-ai/claude-code@2.1.325
install -D -m 0755 "$(npm root -g)/@anthropic-ai/claude-code/bin/claude.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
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

Host forwarding is required only for `MODE=vsock`. CNI export connects directly to the Collector. StratoVirt uses an AF_VSOCK listener on the host.

```bash
if [[ "$MODE" == vsock && "$BACKEND" == stratovirt ]]; then
  modprobe vhost_vsock
  socat -d -d VSOCK-LISTEN:$VSOCK_PORT,fork TCP4:127.0.0.1:$COL_PORT \
    >"$SB/vsock.log" 2>&1 &
fi
```

**Export over vsock with CH.** Each VM uses a separate Unix socket at `/run/vc/vm/<sandbox>/clh.sock_$VSOCK_PORT`. On the host, install the forwarding scripts and systemd units from the source tree, set the ports used in this guide, and enable the directory watcher. It starts and stops the corresponding forwarding instance as each VM starts and stops.

```bash
if [[ "$MODE" == vsock && "$BACKEND" == cloud-hypervisor ]]; then
  CH_EGRESS="$DEPLOY/vsock-egress"
  CH_DROPIN=/etc/systemd/system/actrail-vsock-host-cloud-hypervisor@.service.d
  install -d /usr/local/libexec/actrail-vsock-egress "$CH_DROPIN"
  install -m 0755 "$CH_EGRESS/host-bridge.sh" "$CH_EGRESS/ch-reconcile.sh" \
    /usr/local/libexec/actrail-vsock-egress/
  install -m 0644 "$CH_EGRESS"/systemd/actrail-vsock-host-cloud-hypervisor* \
    /etc/systemd/system/
  cat > "$CH_DROPIN/ports.conf" <<EOF
[Service]
ExecStart=
ExecStart=/usr/local/libexec/actrail-vsock-egress/host-bridge.sh --backend cloud-hypervisor --clh-vsock-socket /run/vc/vm/%I/clh.sock --vsock-port $VSOCK_PORT --collector-port $COL_PORT
EOF
  systemctl daemon-reload
  systemctl enable --now actrail-vsock-host-cloud-hypervisor-reconcile.path
fi
```

For guest forwarding on either backend, see “Configure services to start at guest boot” below.

### Install and configure the collection daemon in the guest

On the host, work on a copy of the guest image. Use the programs, TLS runtime libraries, and plugins from the installed AcTrail RPM.

#### Copy the programs and runtime libraries

Mount a copy of the base image, install the collection daemon in the guest, and place the client in `workload-bundle`. Use `ldd` to find the paths of the shared libraries to copy.

```bash
BUNDLE="$ART/workload-bundle"
MOUNT_DIR="$ART/mnt"
install -d "$BUNDLE/bin" "$BUNDLE/lib" "$BUNDLE/etc/actrail" "$MOUNT_DIR"
cp --sparse=always --reflink=auto "$BASE_IMAGE" "$ART/guest.img"
LOOP_DEV=$(losetup --find --show --partscan "$ART/guest.img")
trap 'if mountpoint -q "$MOUNT_DIR"; then umount "$MOUNT_DIR"; fi; losetup -d "$LOOP_DEV"' EXIT
udevadm settle
mount "$LOOP_DEV"p1 "$MOUNT_DIR"
GUEST_CONF="$MOUNT_DIR/etc/actrail"
UNITS="$MOUNT_DIR/usr/lib/systemd/system"
install -d "$GUEST_CONF/plugins/otel-http" \
  "$MOUNT_DIR/usr/local/bin" "$MOUNT_DIR/usr/local/lib/actrail"
install -m 0755 /usr/bin/actraild /usr/bin/actrailctl "$MOUNT_DIR/usr/local/bin/"
install -m 0755 /usr/bin/actrailctl "$BUNDLE/bin/"
install -m 0755 /usr/bin/libactrail_tls_payload_probe_sync{,-musl}.so "$BUNDLE/lib/"
ldd /usr/bin/actraild /usr/bin/actrailctl /usr/bin/libactrail_tls_payload_probe_sync.so \
  > "$ART/dependencies.txt"
while read -r LIB; do
  case "$(basename "$LIB")" in
    libc.so.*|libpthread.so.*|libdl.so.*|libm.so.*|libgcc_s.so.*|librt.so.*|libresolv.so.*) continue ;;
  esac
  install -m 0644 "$LIB" "$BUNDLE/lib/"
done < <(awk '$2=="=>" && $3 ~ /^\// {print $3}' "$ART/dependencies.txt" | sort -u)
cp -a "$BUNDLE/lib/." "$MOUNT_DIR/usr/local/lib/actrail/"
chroot "$MOUNT_DIR" groupadd -g 39000 actrail
```

#### Generate the collection and client configurations

Use the `guest/operator.conf` template to generate the collection configuration, enable file observation and request header redaction, and set the export endpoint selected during [network configuration](#configure-networking-and-record-export).

```bash
cp "$DEPLOY/guest/operator.conf" "$ART/guest.patch.toml"
cat >> "$ART/guest.patch.toml" <<'EOF'

[checkpoint]
catalog_path = "/run/actrail/private/checkpoint.db"
[plugins.startup]
enabled = true
[[plugins.startup.load]]
instance = "kata-guest.otel-http"
manifest = "/usr/share/actrail/plugins/otel-http/otel-http.plugin.toml"
plugin_config = "/etc/actrail/plugins/otel-http/otel-http.config.toml"
EOF
actrailctl init --output "$GUEST_CONF/operator.conf" --patch "$ART/guest.patch.toml"
sed -e 's|/dev/actrail/|/run/actrail/|g' \
  -e 's|/usr/local/lib/actrail/|/opt/actrail/lib/|g' \
  "$GUEST_CONF/operator.conf" > "$BUNDLE/etc/actrail/operator.conf"
chmod 0644 "$BUNDLE/etc/actrail/operator.conf"
PLUGIN=/usr/share/actrail/plugins/otel-http
install -d "$MOUNT_DIR/usr/share/actrail/plugins"
cp -a "$PLUGIN" "$MOUNT_DIR/usr/share/actrail/plugins/"
sed -E '/^"(file\.(modify|read|write|bulk_read)|fs\.enumerate|http\.message)" *=/s/= .*/= true/' \
  "$PLUGIN/otel-http.config.toml" > "$GUEST_CONF/plugins/otel-http/otel-http.config.toml"
sed -i -E "s|^endpoint = .*|endpoint = \"$OTEL_ENDPOINT\"|" \
  "$GUEST_CONF/plugins/otel-http/otel-http.config.toml"
```

#### Configure services to start at guest boot

Configure the collection daemon to start at boot and prepare writable directories for the runtime configuration and records. The daemon runs as `root:actrail`. To access the shared sockets, the `actrail` group must have the same GID in the guest and container (39000 in this example).

```bash
install -d "$MOUNT_DIR/usr/lib/tmpfiles.d" "$UNITS/kata-agent.service.d"
cat > "$MOUNT_DIR/usr/lib/tmpfiles.d/actrail.conf" <<'EOF'
d /dev/actrail 0750 root actrail -
EOF
cat > "$UNITS/actraild.service" <<'EOF'
[Unit]
Description=AcTrail Guest observation service
After=local-fs.target
[Service]
User=root
Group=actrail
Environment=LD_LIBRARY_PATH=/usr/local/lib/actrail
RuntimeDirectory=actrail
RuntimeDirectoryMode=0750
ExecStartPre=/usr/bin/mkdir -p /run/actrail/private
ExecStartPre=/usr/bin/chmod 0700 /run/actrail/private
ExecStartPre=/usr/bin/systemd-tmpfiles --create --prefix=/dev/actrail
ExecStartPre=/usr/bin/cp -r /etc/actrail/. /run/actrail/private/conf
ExecStart=/usr/local/bin/actraild --config /run/actrail/private/conf/operator.conf run
TimeoutStartSec=60
TimeoutStopSec=30
Restart=on-failure
[Install]
WantedBy=multi-user.target kata-containers.target
EOF
cat > "$UNITS/kata-agent.service.d/10-actrail-interface.conf" <<'EOF'
[Service]
ExecStartPre=/usr/bin/systemd-tmpfiles --create --prefix=/dev/actrail
EOF
systemctl --root="$MOUNT_DIR" enable actraild.service
```

Only vsock mode requires the following forwarding service in the guest.

```bash
if [[ "$MODE" == vsock ]]; then
  cat > "$UNITS/actrail-vsock-guest-bridge.service" <<EOF
[Unit]
Description=AcTrail Guest record relay
After=local-fs.target
[Service]
ExecStart=/usr/bin/socat -d -d TCP4-LISTEN:$GUEST_PORT,bind=127.0.0.1,reuseaddr,fork VSOCK-CONNECT:2:$VSOCK_PORT
Restart=on-failure
[Install]
WantedBy=multi-user.target kata-containers.target
EOF
  systemctl --root="$MOUNT_DIR" enable actrail-vsock-guest-bridge.service
fi
```

#### Finalize the image and Kata configuration

Unmount the guest image, then copy the Kata configuration template for the selected `BACKEND`.

```bash
umount "$MOUNT_DIR"
losetup -d "$LOOP_DEV"
trap - EXIT
case "$BACKEND" in
  stratovirt) KATA_TEMPLATE=configuration-stratovirt.toml ;;
  cloud-hypervisor) KATA_TEMPLATE=configuration-clh.toml ;;
esac
cp "/opt/kata/share/defaults/kata-containers/$KATA_TEMPLATE" \
  "$ART/configuration-data.toml"
```

Edit `$ART/configuration-data.toml`. Update only the group of fields below that corresponds to your backend and leave the rest of the template unchanged. Set `kernel` to the actual path specified by `KERNEL` earlier and `image` to the actual path of `$ART/guest.img` for this deployment. Enter full paths in the TOML file without shell variables.

**StratoVirt**

```toml
[hypervisor.stratovirt]
path = "/usr/bin/stratovirt"
valid_hypervisor_paths = ["/usr/bin/stratovirt"]
kernel = "<absolute path to the guest kernel file>"
image = "<absolute path to guest.img for this deployment>"
initrd = ""
rootfs_type = "ext4"
```

**Cloud Hypervisor (CH)**

```toml
[hypervisor.clh]
path = "/opt/kata/bin/cloud-hypervisor"
valid_hypervisor_paths = ["/opt/kata/bin/cloud-hypervisor"]
kernel = "<absolute path to the CH guest kernel file>"
image = "<absolute path to guest.img for this deployment>"
initrd = ""
rootfs_type = "ext4"
```

## Startup and verification

### Start the workload container

In the original host terminal, create a network namespace, connect it to the CNI bridge, and start the Kata workload.

```bash
TASK_NAME="actrail-$AGENT-$(date +%Y%m%d-%H%M%S)"
export CNI_CONTAINERID="$TASK_NAME"
export CNI_NETNS="/run/netns/$TASK_NAME"
export CNI_IFNAME=eth0
ip netns add "$TASK_NAME"
CNI_COMMAND=ADD "$CNI_PATH/bridge" < "$CNI_CONFIG"
ctr -n default run --rm -t --runtime io.containerd.kata332.v2 \
  --runtime-config-path "$ART/configuration-data.toml" \
  --with-ns "network:$CNI_NETNS" \
  --env TERM=xterm-256color --env "TRACE=$MODE-$TASK_NAME" \
  --env "AGENT_COMMAND=$AGENT_COMMAND" \
  --env "HTTP_PROXY=http://$GW:$PROXY_PORT" --env "HTTPS_PROXY=http://$GW:$PROXY_PORT" \
  --env "http_proxy=http://$GW:$PROXY_PORT" --env "https_proxy=http://$GW:$PROXY_PORT" \
  --env "NO_PROXY=127.0.0.1,localhost,$GW" --env "no_proxy=127.0.0.1,localhost,$GW" \
  --mount "type=bind,src=$BUNDLE,dst=/opt/actrail,options=rbind:ro" \
  --mount type=bind,src=/dev/actrail,dst=/run/actrail,options=rbind:ro \
  --mount "type=bind,src=$SB/agents/$AGENT,dst=/opt/agent,options=rbind:ro" \
  --mount "type=bind,src=$WORKDIR,dst=/workspace,options=rbind:rw" \
  "$IMAGE" "$TASK_NAME" /bin/bash
```

The mount source `/dev/actrail` belongs to the guest OS. The container accesses it at `/run/actrail`.

### Launch the agent

You are now **root inside the workload container**. Wait for the guest service to create the shared socket, then switch to the workload user.

```bash
timeout 60 bash -c 'until test -S /run/actrail/control.sock; do sleep 1; done'
runuser --pty -u actrail -- /bin/bash
```

As the **actrail user inside the container**, follow the instructions for your agent to configure the model endpoint, model name, and API key. xiaoO uses `$HOME/.config/xiaoo/config.toml`, and OpenCode uses `$HOME/.config/opencode/opencode.json`. For Claude Code, follow its sign-in or model configuration instructions.

Launch the agent using the mounted client and its runtime libraries.

```bash
export PATH="/opt/agent:$PATH"
cd /workspace
case "$(uname -m)" in
  x86_64) LOADER=/lib64/ld-linux-x86-64.so.2 ;;
  aarch64) LOADER=/lib/ld-linux-aarch64.so.1 ;;
esac
actrail_ctl() {
  "$LOADER" --library-path /opt/actrail/lib /opt/actrail/bin/actrailctl \
    --config /opt/actrail/etc/actrail/operator.conf "$@"
}
actrail_ctl launch --name "$TRACE" \
  --host-ebpf required --seccomp-notify disabled --exit-settle "$AGENT_COMMAND"
```

The host stores exported records in `$SB/collector/traces.jsonl` and the agent's working files in `WORKDIR`.

### Verify the deployment

Complete a real task and exit the agent. Stay in the container's `actrail` user session and check the connection to the daemon using the command defined above.

```bash
actrail_ctl doctor
```

The command should report `storage_ready=true`. Search the records file on the host for this run's trace name (`MODE-TASK_NAME`) to confirm that the records were exported. You can run the following command in another host terminal after filling in the actual values for this run.

```bash
grep -F '<value of TRACE for this run>' '<absolute path to SB for this deployment>/collector/traces.jsonl'
```

You should see records containing the trace name for this run. Records may take a little time to appear. If you see no output, try again shortly.
