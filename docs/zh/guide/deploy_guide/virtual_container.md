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
- 在宿主机打开两个 **root Bash** 终端。终端 A 负责部署、启动、验收和清理，保留到操作结束。终端 B 仅用于进入工作负载容器运行 Agent。

## 依赖仓库说明

| 依赖 | 来源与用途 |
| --- | --- |
| AcTrail RPM | [AcTrail 发布页](https://gitcode.com/openeuler/AcTrail/releases/latest/)。选择包含 Kata 部署工具、模板、程序、TLS 运行库和插件的构建 |
| 宿主运行时与工具 | openEuler 软件源中的 containerd、StratoVirt、CNI 插件、Podman、socat、Squid 和镜像制作工具 |
| Kata | [3.32.0 静态包](https://github.com/kata-containers/kata-containers/releases/tag/3.32.0)，解压到 `/opt/kata`，提供运行时、shim、kata-agent、Cloud Hypervisor 和配置模板 |
| Guest 内核 | `6.18.56-208-debug`，或满足 eBPF 采集、virtio-fs 文件共享和 vsock 通信要求的兼容内核 |
| Guest 基础镜像 | 使用 RPM 中的工具和 Kata 静态包制作 openEuler 24.03 LTS SP3 镜像 |
| Collector | [OpenTelemetry Collector Contrib 0.157.0](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/tag/v0.157.0)，安装与宿主机架构匹配的 RPM |
| Agent | [xiaoO 0.2.3 RPM](https://gitcode.com/openeuler/xiaoO)，或 npm 包 `opencode-ai@1.19.5`、`@anthropic-ai/claude-code@2.1.325` |

## 部署流程

**记录外送在[配置网络](#配置网络与记录外送)时选择 CNI 或 vsock，两种路径都需要配置供 Agent 访问模型的 CNI 业务网络。** CNI 外送直接连接宿主 Collector；vsock 外送还需启动宿主转发，并在 Guest 中配置转发服务。其他准备、采集服务安装和验证步骤共用。

```mermaid
flowchart LR
    Input["准备材料<br/>RPM / Kata / 内核 / 镜像"] --> Runtime["安装宿主运行时<br/>准备 Guest 基础镜像"]
    Runtime --> Net["分配网段与地址<br/>准备网络 / Agent / 代理 / Collector"]
    Net --> Guest["安装 Guest 采集程序<br/>配置服务与外送"]
    Guest --> Task["终端 A 启动后台容器<br/>终端 B 运行 Agent"]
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
  socat squid firewalld nodejs npm curl jq python3 bpftool binutils gawk sed grep \
  iproute util-linux parted e2fsprogs cpio gzip tar zstd file findutils \
  bash coreutils ca-certificates glibc-common kmod systemd-udev
```

仅使用 CH 时，DNF 安装命令中可省略 `stratovirt`；CH 程序由下一步的 Kata 静态包提供。

请使用包含 Kata 部署工具的 AcTrail RPM。以下检查失败时，请先获取配套的软件包。

```bash
export DEPLOY=/usr/libexec/actrail/kata
test -x "$DEPLOY/host/cni-netns.sh" && echo cni-netns-ready
python3 "$DEPLOY/host/prepare-artifacts.py" --help
```

**安装 Collector Contrib。** 从上方依赖表中的 Collector 发布页下载 **0.157.0 的 Linux Contrib RPM**，保存到 `INPUT` 指定的目录。

```bash
COLLECTOR_RPM_NAME='<otelcol-contrib RPM 包文件名>'
dnf install -y "$INPUT/$COLLECTOR_RPM_NAME"
```

后续使用 `otelcol-contrib` 配置并启动接收服务，见[配置并启动宿主服务](#配置并启动宿主服务)。

### 准备部署目录与 Kata 运行时

`SB` 存放本次部署的基础镜像、外送服务配置和工作目录。部署工具与模板由 RPM 提供。

```bash
export SB=$(mktemp -d /var/tmp/actrail-kata.XXXXXX)
install -d -m 0755 "$SB"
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

### 准备 Guest 内核与基础镜像

填写与宿主机架构及所选后端匹配的 Guest 内核路径；CH 使用其可加载的 `vmlinux` 内核。内核需具备 eBPF、BTF、系统调用跟踪、perf、kprobe、uprobe，以及 virtio-fs 和 vsock 支持；使用模块时，Guest 也需具备对应模块并在使用前加载。

```bash
export KERNEL='<Guest 内核文件的绝对路径>'
```

下面的工具通过 DNF 安装 Guest 的 systemd、socat 等基础依赖，从 Kata 的 initrd 提取 kata-agent 及配套服务、策略，生成 openEuler 24.03 LTS SP3 基础磁盘镜像，ext4 根分区为 `/dev/vda1`。后续在镜像副本中安装 AcTrail。

```bash
bash "$DEPLOY/guest/build-openeuler-image.sh" \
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

确认输出 `cni-plugins-ready` 后，为新建网桥配置防火墙区域，允许 Guest 访问宿主代理。已有 `actrail-test` 区域时，跳过创建区域的命令。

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
export EGRESS=network
export OTEL_ENDPOINT="http://$GW:$COL_PORT/v1/traces"
firewall-cmd --permanent --zone=actrail-test --add-port="$COL_PORT/tcp"
firewall-cmd --reload
```

#### 路径二：vsock 外送

记录经 Guest 本地转发，通过 vsock 送到宿主 Collector。选择本路径时执行，跳过上面的 CNI 外送命令：

```bash
export EGRESS=vsock
export VSOCK_PORT=43180
export OTEL_ENDPOINT="http://127.0.0.1:$GUEST_PORT/v1/traces"
```

### 准备 Agent 与挂载目录

选择一种 Agent，在宿主机安装并复制其程序到挂载目录。使用 npm 安装时，宿主机需能访问 npm 仓库及包的下载地址。

**xiaoo：** 将本机架构对应的 xiaoO 0.2.3 RPM 放到 `INPUT` 目录，并填写实际文件名。

```bash
AGENT=xiaoo
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=xiaoo
XIAOO_RPM_NAME='<xiaoO RPM 包文件名>'
dnf install -y "$INPUT/$XIAOO_RPM_NAME"
install -D -m 0755 /usr/bin/xiaoo "$AGENT_DIR/$AGENT_COMMAND"
```

**OpenCode：**

```bash
AGENT=opencode
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=opencode.exe
npm install -g opencode-ai@1.19.5
install -D -m 0755 "$(npm root -g)/opencode-ai/bin/opencode.exe" \
  "$AGENT_DIR/$AGENT_COMMAND"
```

**Claude Code：**

```bash
AGENT=claude
AGENT_DIR="$SB/agents/$AGENT"
AGENT_COMMAND=claude.exe
npm install -g @anthropic-ai/claude-code@2.1.325
install -D -m 0755 "$(npm root -g)/@anthropic-ai/claude-code/bin/claude.exe" \
  "$AGENT_DIR/$AGENT_COMMAND"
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

仅 `EGRESS=vsock` 时需要宿主转发；CNI 网络外送直接连接 Collector。StratoVirt 使用宿主 AF_VSOCK 监听：

```bash
if [[ "$EGRESS" == vsock && "$BACKEND" == stratovirt ]]; then
  modprobe vhost_vsock
  socat -d -d VSOCK-LISTEN:$VSOCK_PORT,fork TCP4:127.0.0.1:$COL_PORT \
    >"$SB/vsock.log" 2>&1 &
fi
```

**CH 的 vsock 外送：** 每台 VM 使用独立的 Unix socket `/run/vc/vm/<sandbox>/clh.sock_$VSOCK_PORT`。在宿主机上配置 systemd 单元，让它们直接调用 RPM 中的转发脚本。设置端口后，启用目录监视服务，由它随 VM 启停转发实例。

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

### 生成并激活部署包

在宿主机上执行。工具从 RPM 读取程序、运行库和 Guest 专用 OTEL 插件模板，将采集服务注入基础镜像的副本，生成客户端目录和 Kata 配置。确认 `EGRESS`、`BACKEND`、`OTEL_ENDPOINT` 和 `KERNEL` 已按上文设置。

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

仅在命令成功并输出 `ACTRAIL_ARTIFACTS_READY` 后继续。失败时先排查错误，避免误用上次部署。每个版本含 `guest.img`、`configuration-data.toml`、`workload-bundle/` 和 `manifest.json`。工具按输入摘要复用有效的缓存。每个后端和外送方式组合只有一个 `current` 链接，`--activate` 在准备成功后更新它。旧包保留在磁盘上，请监控可用空间。仅在停机维护时清理已确认不再被任何链接、配置、进程或挂载引用的旧包。容器通过只读挂载使用配套客户端，无需手工复制依赖。

## 启动与检查

### 终端 A · 在宿主机启动工作负载容器

在前面完成部署的终端执行。`EGRESS` 选择记录外送路径，`CID` 同时用作容器名和网络命名空间名。两种外送方式都用 `cni-netns.sh add` 为 Agent 创建业务网络，返回的路径直接传给 `ctr run --with-ns`。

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

启动失败时会回收本次创建的网络命名空间。启动成功后会输出 `CID=...`，容器在后台最多运行 4 小时。`/dev/actrail` 来自 Guest，容器通过 `/run/actrail` 访问它。客户端和 Agent 程序只读挂载，`/workspace` 对应宿主机可写的 `$WORKDIR`。

仅在启动成功后，在终端 A 等待 Guest 的控制接口，最多 60 秒。看到 `control.sock-ready` 后再进入容器。超时后容器仍在运行，可排查后重试检查，或按本节末尾的步骤清理。

```bash
ctr -n default tasks exec --exec-id "ready-$(date +%s)" --user 1000:39000 "$CID" \
  /usr/bin/timeout 60 /bin/bash -c 'until test -S /run/actrail/control.sock; do sleep 1; done; echo control.sock-ready' \
  < /dev/null
```

### 终端 B · 进入容器并启动 Agent

在同一宿主机的另一个 root 终端，先粘贴并执行终端 A 输出的整行 `CID=...`，再以 `actrail` 用户进入工作负载容器。

```bash
ctr -n default tasks exec -t --exec-id "tui-$(date +%s)" --user 1000:39000 "${CID:?}" /bin/bash
```

在容器内配置模型地址、模型名和 API key。xiaoo 使用 `$HOME/.config/xiaoo/config.toml`，OpenCode 使用 `$HOME/.config/opencode/opencode.json`。Claude Code 按其登录或模型配置方式设置。然后启动 Agent 并发送一条测试消息。

```bash
cd /workspace
actrailctl launch --name "$TRACE" --host-ebpf required -- "$AGENT_COMMAND"
```

### 部署检查

**终端 B，容器内。** 收到回复并退出 Agent 后，检查 Guest 服务连接。

```bash
actrailctl doctor
```

确认输出包含 `storage_ready=true`。执行 `exit` 返回宿主机，后台容器继续运行。

**终端 A，宿主机。** 按本次 `$TRACE` 统计 Collector 收到的 span。

```bash
jq -r --arg trace "${TRACE:?}" '
  .resourceSpans[]?
  | select(any(.resource.attributes[]?; .key == "actrail.trace.display_name" and .value.stringValue == $trace))
  | .scopeSpans[]?.spans[]? | 1
' "${RAW:?}" | awk 'END { print "spans =", NR; exit (NR == 0) }'
```

`spans = N` 且 `N > 0` 表示本次记录已外送。记录按批发送，未命中时等待几秒重试。

### 终端 A · 清理本次任务

确认终端 B 已退出容器。先停止任务、删除容器，再用原 CNI 配置释放网络命名空间。此操作保留宿主机的工作目录和采集记录。

```bash
ctr -n default tasks rm -f "${CID:?}" &&
  ctr -n default containers rm "$CID" &&
  "$DEPLOY/host/cni-netns.sh" del "$CID"
```
