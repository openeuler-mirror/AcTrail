# 虚机容器部署

Agent 在 Kata 工作负载容器中运行，AcTrail 在 Guest（虚拟机内的系统）中采集，宿主机的 Collector 接收并保存记录。虚拟机后端支持 **StratoVirt 和 Cloud Hypervisor（CH）**，本页默认使用 StratoVirt；两种后端均支持 **CNI 网络**和 **vsock** 记录外送。

完成部署后，应能在工作负载容器中运行 Agent 完成任务，并在宿主机 Collector 的记录文件中找到本次任务的外送记录。具体检查见[部署检查](#部署检查)。

```mermaid
flowchart LR
    subgraph Host["Linux 宿主机"]
        Runtime["containerd / Kata<br/>StratoVirt 或 Cloud Hypervisor"]
        Collector["记录接收端<br/>OpenTelemetry Collector"]
        Saved[("外送记录")]
        subgraph GuestA["Guest A：独立 Linux 内核"]
            DaemonA["完整采集服务<br/>actraild"]
            LocalA[("Guest A 内记录")]
            subgraph WorkloadA["工作负载容器 A"]
                CtlA["任务控制工具"]
                TaskA["Agent A 与子进程"]
                CtlA -->|"启动"| TaskA
            end
            CtlA -->|"共享的控制 socket"| DaemonA
            TaskA -->|"Guest A 内核中的活动"| DaemonA
            DaemonA -->|"保存"| LocalA
        end
        subgraph GuestB["Guest B：独立 Linux 内核"]
            DaemonB["完整采集服务<br/>actraild"]
            LocalB[("Guest B 内记录")]
            subgraph WorkloadB["工作负载容器 B"]
                CtlB["任务控制工具"]
                TaskB["Agent B 与子进程"]
                CtlB -->|"启动"| TaskB
            end
            CtlB -->|"共享的控制 socket"| DaemonB
            TaskB -->|"Guest B 内核中的活动"| DaemonB
            DaemonB -->|"保存"| LocalB
        end
        Runtime -->|"创建"| GuestA
        Runtime -->|"创建"| GuestB
        DaemonA -->|"OTLP，经网络或 vsock"| Collector
        DaemonB -->|"OTLP，经网络或 vsock"| Collector
        Collector -->|"保存"| Saved
    end
```

## 环境要求

- 宿主与 Guest 使用 openEuler 24.03，支持 x86_64、aarch64；宿主具备 root 权限、可用的 `/dev/kvm`，至少 16 GiB 内存和 40 GiB 磁盘空间。
- 软件包、Kata 静态包、Guest 内核和镜像均使用宿主机对应的架构；宿主能访问系统软件源、发布文件、镜像仓库和模型服务。
- 后续宿主命令在同一个 **root Bash** 中执行，直到明确提示进入工作负载容器。

## 依赖仓库说明

| 依赖 | 来源与用途 |
| --- | --- |
| AcTrail RPM | [AcTrail 发布页](https://gitcode.com/openeuler/AcTrail/releases/latest/)，提供程序、TLS 运行库和插件 |
| AcTrail 源码 | [AcTrail 仓库](https://gitcode.com/openeuler/AcTrail)，准备与 RPM 对应版本的源码，使用其中的 Guest 基础镜像制作工具和配置模板 |
| 宿主运行时与工具 | openEuler 软件源中的 containerd、StratoVirt、CNI 插件、Podman、socat、Squid 和镜像制作工具 |
| Kata | [3.32.0 静态包](https://github.com/kata-containers/kata-containers/releases/tag/3.32.0)，解压到 `/opt/kata`，提供运行时、shim、kata-agent、Cloud Hypervisor 和配置模板 |
| Guest 内核 | `6.18.56-208-debug`，或满足 eBPF 采集、virtio-fs 文件共享和 vsock 通信要求的兼容内核 |
| Guest 基础镜像 | 使用仓库工具和 Kata 静态包制作 openEuler 24.03 LTS SP3 镜像 |
| Collector | [OpenTelemetry Collector Contrib 0.157.0](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/tag/v0.157.0)，安装与宿主机架构匹配的 RPM |
| Agent | [xiaoO 0.2.3 RPM](https://gitcode.com/openeuler/xiaoO)，或 npm 包 `opencode-ai@1.19.5`、`@anthropic-ai/claude-code@2.1.325` |

## 部署流程

**记录外送在[配置网络](#配置网络与记录外送)时选择 CNI 或 vsock，两种路径都需要配置供 Agent 访问模型的 CNI 业务网络。** CNI 外送直接连接宿主 Collector；vsock 外送还需启动宿主转发，并在 Guest 中配置转发服务。其他准备、采集服务安装和验证步骤共用。

```mermaid
flowchart LR
    Input["准备材料<br/>RPM / Kata / 内核 / 镜像"] --> Runtime["安装宿主运行时<br/>准备 Guest 基础镜像"]
    Runtime --> Net["分配网段与地址<br/>准备网络 / Agent / 代理 / Collector"]
    Net --> Guest["安装 Guest 采集程序<br/>配置服务与外送"]
    Guest --> Task["启动工作负载<br/>运行 Agent"]
```

## 安装与配置

### 安装 AcTrail 与宿主工具

从上方 AcTrail 发布页下载与宿主机架构匹配的 RPM，填写目录和文件名后安装。RPM 的运行库依赖由 DNF 自动安装，虚拟化、网络和镜像制作工具从 openEuler 软件源安装。

```bash
INPUT='<RPM 包目录的绝对路径>'
RPM_NAME='<AcTrail RPM 包文件名>'
export RPM="$INPUT/$RPM_NAME"
dnf install -y "$RPM"
dnf install -y containerd stratovirt containernetworking-plugins podman \
  socat squid firewalld nodejs npm curl jq python3 bpftool \
  iproute util-linux parted e2fsprogs cpio gzip tar zstd file findutils \
  bash coreutils ca-certificates glibc-common kmod systemd-udev
```

仅使用 CH 时，DNF 安装命令中可省略 `stratovirt`；CH 程序由下一步的 Kata 静态包提供。

**安装 Collector Contrib。** 从上方依赖表中的 Collector 发布页下载 **0.157.0 的 Linux Contrib RPM**，保存到 `INPUT` 指定的目录。

```bash
COLLECTOR_RPM_NAME='<otelcol-contrib RPM 包文件名>'
dnf install -y "$INPUT/$COLLECTOR_RPM_NAME"
```

后续使用 `otelcol-contrib` 配置并启动接收服务，见[配置并启动宿主服务](#配置并启动宿主服务)。

### 准备部署目录与 Kata 运行时

`SB` 保存本次部署的镜像、配置和工作目录。下面新建一个目录；需要固定位置时，将第一行替换为 `export SB='<新部署目录的绝对路径>'`。从上方 AcTrail 仓库下载与 RPM 对应版本的源码并解压，`SRC` 填解压后的源码目录。

```bash
export SB=$(mktemp -d /var/tmp/actrail-kata.XXXXXX)
install -d -m 0755 "$SB"
SRC='<AcTrail 源码目录的绝对路径>'
export DEPLOY="$SRC/deploy/virtual-container"
export BACKEND=stratovirt  # 使用 Cloud Hypervisor 时改为 cloud-hypervisor
export IMAGE=localhost/actrail-workload:24.03
export BASE_IMAGE="$SB/base.img"
export RAW="$SB/collector/traces.jsonl"
WORKDIR="$SB/workspace"
install -d "$SB/build" "$SB/collector" "$WORKDIR"
```

从上方 Kata 发布页下载 3.32.0 静态包：`x86_64` 选择 `kata-static-3.32.0-amd64.tar.zst`，`aarch64` 选择 `kata-static-3.32.0-arm64.tar.zst`。填写压缩包路径并解压，文件会安装到 `/opt/kata`；已有相同版本的安装时可跳过解压。

```bash
tar --zstd -xf '<Kata 静态压缩包的绝对路径>' -C /
```

为 containerd 注册 `io.containerd.kata332.v2` 对应的 shim，并设置服务的程序查找路径。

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

### 准备工作负载镜像

构建 Agent 的运行镜像并创建 `actrail` 用户。Podman 会拉取基础镜像，并按 `Containerfile` 安装容器内的工具与运行库。下一步另行准备 Guest 磁盘镜像。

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

### 准备 Guest 内核与基础镜像

填写与宿主机架构及所选后端匹配的 Guest 内核路径；CH 使用其可加载的 `vmlinux` 内核。内核需具备 eBPF、BTF、系统调用跟踪、perf、kprobe、uprobe，以及 virtio-fs 和 vsock 支持；使用模块时，Guest 也需具备对应模块并在使用前加载。

```bash
export KERNEL='<Guest 内核文件的绝对路径>'
```

下面的工具通过 DNF 安装 Guest 的 systemd、socat 等基础依赖，从 Kata 的 initrd 提取 kata-agent 及配套服务、策略，生成 openEuler 24.03 LTS SP3 基础磁盘镜像，ext4 根分区为 `/dev/vda1`。后续在镜像副本中安装 AcTrail。

```bash
bash "$DEPLOY/guest/build-openeuler-image.sh" \
  --rootfs "$SB/rootfs" \
  --output-image "$BASE_IMAGE" \
  --kata-initrd /opt/kata/share/kata-containers/kata-containers-initrd.img \
  --expected-agent-version 3.32.0 --require-agent-policy
```

### 配置网络与记录外送

模型访问与记录外送分别配置：Agent 通过 CNI 网络和宿主 Squid 代理访问模型；记录可以通过 CNI 网络直接发送，也可以通过 vsock 在虚拟机与宿主之间转发。

已有 CNI 网络且能访问 Collector 时，可直接使用 CNI 外送；需要记录通道独立于 Guest 业务网络配置时，可选择 vsock。

```mermaid
flowchart LR
    subgraph Guest["Kata Guest"]
        Task["工作负载容器"]
        Daemon["actraild"]
        Relay["Guest socat<br/>仅 vsock 模式"]
    end
    subgraph Host["宿主机"]
        Bridge["CNI 网桥"]
        Proxy["HTTP CONNECT 代理<br/>需要访问外网时配置"]
        HostRelay["宿主转发<br/>StratoVirt：AF_VSOCK<br/>CH：每台 VM 的 Unix socket"]
        Collector["Collector"]
    end
    Task -->|"HTTPS 请求"| Bridge
    Bridge --> Proxy --> Model["模型服务 / 任务网站"]
    Daemon -->|"network：OTLP"| Bridge
    Bridge --> Collector
    Daemon -->|"vsock：本地 OTLP"| Relay
    Relay -->|"vsock"| HostRelay --> Collector
```

#### 配置共用的业务网络

为 Guest 配置业务网络。**CNI 和 vsock 两种外送方式均需执行本节**，随后选择记录外送路径。

以下使用 `/24` 网段，`BR`、`SUBNET` 和端口应使用本机未占用的值。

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

为新建网桥配置防火墙区域，允许 Guest 访问宿主代理。已有 `actrail-test` 区域时，跳过创建区域的命令。

```bash
systemctl enable --now firewalld
firewall-cmd --permanent --new-zone=actrail-test
firewall-cmd --permanent --zone=actrail-test --add-interface="$BR"
firewall-cmd --permanent --zone=actrail-test --add-port="$PROXY_PORT/tcp"
firewall-cmd --reload
```

#### 路径一：CNI 网络外送

Guest 通过网卡将记录直接发送到宿主 Collector。选择本路径时执行：

```bash
export MODE=network
export OTEL_ENDPOINT="http://$GW:$COL_PORT/v1/traces"
firewall-cmd --permanent --zone=actrail-test --add-port="$COL_PORT/tcp"
firewall-cmd --reload
```

#### 路径二：vsock 外送

记录经 Guest 本地转发，通过 vsock 送到宿主 Collector。选择本路径时执行，跳过上面的 CNI 外送命令：

```bash
export MODE=vsock
export VSOCK_PORT=43180
export OTEL_ENDPOINT="http://127.0.0.1:$GUEST_PORT/v1/traces"
```

#### 准备共用的镜像与配置目录

**选择 CNI 或 vsock 外送后，都需执行本节。** 使用选定的 `MODE` 创建 Guest 镜像与配置目录，后续步骤使用此目录：

```bash
ART="$SB/$MODE"
install -d "$ART"
```

### 准备 Agent 与挂载目录

选择一种 Agent，在宿主机安装并复制其程序到挂载目录。使用 npm 安装时，宿主机需能访问 npm 仓库及包的下载地址。

**xiaoo：** 将本机架构对应的 xiaoO 0.2.3 RPM 放到 `INPUT` 目录，并填写实际文件名。

```bash
AGENT=xiaoo
AGENT_COMMAND=xiaoo
XIAOO_RPM_NAME='<xiaoO RPM 包文件名>'
dnf install -y "$INPUT/$XIAOO_RPM_NAME"
install -D -m 0755 /usr/bin/xiaoo "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**OpenCode：**

```bash
AGENT=opencode
AGENT_COMMAND=opencode.exe
npm install -g opencode-ai@1.19.5
install -D -m 0755 "$(npm root -g)/opencode-ai/bin/opencode.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**Claude Code：**

```bash
AGENT=claude
AGENT_COMMAND=claude.exe
npm install -g @anthropic-ai/claude-code@2.1.325
install -D -m 0755 "$(npm root -g)/@anthropic-ai/claude-code/bin/claude.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
```

让工作负载用户可以写入工作目录：

```bash
chown 1000:39000 "$WORKDIR"
```

### 配置并启动宿主服务

#### 启动模型访问代理

将 `<MODEL_DOMAIN>` 替换为实际模型域名，需要访问的其他 HTTPS 域名以空格分隔追加。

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

#### 启动 Collector

Collector 接收两条路径送来的 OTLP 记录，写入宿主机的 `$RAW` 文件。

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

#### 启动宿主 vsock 转发

仅 `MODE=vsock` 时需要宿主转发；CNI 网络外送直接连接 Collector。StratoVirt 使用宿主 AF_VSOCK 监听：

```bash
if [[ "$MODE" == vsock && "$BACKEND" == stratovirt ]]; then
  modprobe vhost_vsock
  socat -d -d VSOCK-LISTEN:$VSOCK_PORT,fork TCP4:127.0.0.1:$COL_PORT \
    >"$SB/vsock.log" 2>&1 &
fi
```

**CH 的 vsock 外送：** 每台 VM 使用独立的 Unix socket `/run/vc/vm/<sandbox>/clh.sock_$VSOCK_PORT`。在宿主机安装源码中已有的转发脚本和 systemd 单元，设置本页的端口，然后启用目录监视服务；它会随 VM 启停对应的转发实例。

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

两种后端的 Guest 转发配置均见下文「设置 Guest 开机服务」。

### 安装并配置 Guest 采集服务

在宿主机操作 Guest 镜像副本，程序、TLS 运行库和插件均取自已安装的 AcTrail RPM。

#### 复制程序和运行库

挂载基础镜像的副本，将采集服务装入 Guest，并将客户端放入 `workload-bundle`。`ldd` 用于取得需要复制的动态库路径。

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

#### 生成采集配置和客户端配置

用 `guest/operator.conf` 模板生成采集配置，开启文件观测和请求头脱敏，并设置[网络配置阶段](#配置网络与记录外送)选定的外送地址。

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

#### 设置 Guest 开机服务

配置采集服务开机启动，并为运行配置和记录准备可写目录。服务使用 `root:actrail`，Guest 与容器的 `actrail` 组 GID 必须一致（示例为 39000），才能访问共享 socket。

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

仅 vsock 模式需要以下 Guest 转发服务。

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

#### 完成镜像与 Kata 配置

卸载 Guest 镜像，再按 `BACKEND` 复制对应的 Kata 配置模板：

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

编辑 `$ART/configuration-data.toml`，按所选后端修改下面对应的一组字段，其余模板内容保留。`kernel` 填前面 `KERNEL` 的实际路径，`image` 填本次 `$ART/guest.img` 的实际路径；TOML 文件中填写完整路径，不使用 Shell 变量。

**StratoVirt：**

```toml
[hypervisor.stratovirt]
path = "/usr/bin/stratovirt"
valid_hypervisor_paths = ["/usr/bin/stratovirt"]
kernel = "<Guest 内核文件的绝对路径>"
image = "<本次 guest.img 的绝对路径>"
initrd = ""
rootfs_type = "ext4"
```

**Cloud Hypervisor（CH）：**

```toml
[hypervisor.clh]
path = "/opt/kata/bin/cloud-hypervisor"
valid_hypervisor_paths = ["/opt/kata/bin/cloud-hypervisor"]
kernel = "<CH Guest 内核文件的绝对路径>"
image = "<本次 guest.img 的绝对路径>"
initrd = ""
rootfs_type = "ext4"
```

## 启动与检查

### 启动工作负载容器

在原宿主终端创建网络命名空间，连接 CNI 网桥，再启动 Kata 工作负载。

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

挂载源 `/dev/actrail` 属于 Guest 系统，容器通过 `/run/actrail` 访问它。

### 启动 Agent

当前终端是 **工作负载容器的 root 用户**。等待 Guest 服务创建共享 socket，再切换到工作负载用户：

```bash
timeout 60 bash -c 'until test -S /run/actrail/control.sock; do sleep 1; done'
runuser --pty -u actrail -- /bin/bash
```

在 **容器的 actrail 用户** 下，按所选 Agent 的说明配置模型地址、模型名和 API key。xiaoo 使用 `$HOME/.config/xiaoo/config.toml`，OpenCode 使用 `$HOME/.config/opencode/opencode.json`；Claude Code 按其登录或模型配置方式设置。

使用挂载的客户端和配套运行库启动 Agent：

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

外送记录保存在宿主机的 `$SB/collector/traces.jsonl`，Agent 工作文件保存在宿主机的 `WORKDIR`。

### 部署检查

完成一次实际任务后，退出 Agent，留在容器的 `actrail` 用户终端，沿用上面定义的命令检查服务连接：

```bash
actrail_ctl doctor
```

应报告 `storage_ready=true`。在宿主机的记录文件中查找本次 Trace 名称（`MODE-TASK_NAME`），确认记录已外送。可在另一个宿主终端执行，填写本次的实际值：

```bash
grep -F '<本次 TRACE 的值>' '<本次 SB 的绝对路径>/collector/traces.jsonl'
```

应出现包含本次 Trace 名称的记录；记录可能稍晚于任务产生，无输出时稍后重试。
