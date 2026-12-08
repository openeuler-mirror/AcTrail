# 容器部署

Agent 在容器中运行，AcTrail 在宿主机采集并保存记录，通过 Web 或命令行查询。容器通过挂载的 socket 连接宿主机 AcTrail。

完成部署后，应能在容器中运行 Agent 完成任务，并在宿主机 Web 页面查看本次任务的活动记录。具体检查见[部署检查](#部署检查)。

```mermaid
flowchart LR
    subgraph Host["Docker / Podman 宿主机"]
        subgraph ContainerA["工作负载容器 A"]
            CtlA["任务控制<br/>actrailctl"]
            TaskA["Agent A 与子进程"]
            CtlA -->|"启动"| TaskA
        end
        subgraph ContainerB["工作负载容器 B"]
            CtlB["任务控制<br/>actrailctl"]
            TaskB["Agent B 与子进程"]
            CtlB -->|"启动"| TaskB
        end
        Sockets["共享通信目录<br/>control / TLS sync socket"]
        Daemon["采集服务<br/>actraild"]
        Store[("宿主机记录")]
        View["Web / 命令行"]
        CtlA -->|"只读挂载 socket 目录"| Sockets
        CtlB -->|"只读挂载 socket 目录"| Sockets
        Sockets --> Daemon
        TaskA -->|"共享内核中的活动"| Daemon
        TaskB -->|"共享内核中的活动"| Daemon
        Daemon -->|"保存"| Store
        Store -->|"查询结果"| View
    end
```

## 环境要求

- openEuler 24.03 LTS 宿主，支持 x86_64 或 aarch64，具备 root 权限；内核要求见[主机环境要求](host.md#环境要求)。
- 软件包与镜像使用宿主机对应的架构；宿主能访问 openEuler 软件源、Docker Hub 和模型服务。
- 容器以 root 用户运行，使用宿主网络。
- 后续宿主命令在同一个 **root Bash** 中执行，直到明确提示进入容器。

## 依赖仓库说明

| 依赖 | 来源与用途 |
| --- | --- |
| AcTrail RPM | [AcTrail 发布页](https://gitcode.com/openeuler/AcTrail/releases/latest/)，提供采集服务、控制工具、Web、TLS 运行库和插件 |
| 容器工具（二选一） | openEuler 软件源；Docker 安装 `moby-engine`、`moby-client`，Podman 安装 `podman` |
| 工作负载基础镜像 | `docker.io/openeuler/openeuler:24.03-lts`，提供 Agent 的运行环境 |
| xiaoO RPM | [xiaoO 项目](https://gitcode.com/openeuler/xiaoO)，本页使用 0.2.3 |
| OpenCode、Claude Code（按需） | npm 包 `opencode-ai@1.19.5`、`@anthropic-ai/claude-code@2.1.325` |

## 安装与配置

### 安装 AcTrail 与容器工具

先安装两种方式共用的 AcTrail 和基础工具，再选择一种容器工具。

#### 安装 AcTrail 与基础工具

从上方 AcTrail 发布页下载与宿主机架构匹配的 RPM，填写软件包目录与文件名后安装。运行库依赖由 DNF 自动安装；`nodejs`、`npm` 用于安装 npm 版 Agent。

```bash
INPUT='<RPM 包目录的绝对路径>'
RPM_NAME='<AcTrail RPM 包文件名>'
RPM="$INPUT/$RPM_NAME"
dnf install -y "$RPM"
dnf install -y nodejs npm \
  bash coreutils util-linux ca-certificates curl jq python3 bpftool
```

下面两组命令只执行一组。`CONTAINER_ENGINE` 保存所选工具，供后续构建镜像和启动容器使用。

#### 安装 Docker

安装 Docker 并启动服务：

```bash
dnf install -y moby-engine moby-client
systemctl start docker
CONTAINER_ENGINE=docker
```

#### 安装 Podman

安装 Podman 后即可使用：

```bash
dnf install -y podman
CONTAINER_ENGINE=podman
```

### 准备部署目录与工作负载镜像

使用前面选定的容器工具构建镜像，后续用该镜像[启动工作负载容器](#启动工作负载容器)。`SB` 保存本次部署的配置、数据和 Agent 工作目录；需要固定位置时，将第一行替换为 `export SB='<新部署目录的绝对路径>'`。

```bash
export SB=$(mktemp -d /var/tmp/actrail-container.XXXXXX)
install -d -m 0755 "$SB"
export CONF="$SB/host/actraild.conf"
export IMAGE=localhost/actrail-workload:24.03
WORKDIR="$SB/workspace"
install -d "$SB/build" "$SB/host" "$SB/run" "$SB/data" "$WORKDIR"
```

下面的 `Containerfile` 适用于 Docker 和 Podman。构建时拉取基础镜像并安装容器内的工具与运行库；Agent 程序在启动容器时挂载。

```bash
cat > "$SB/build/Containerfile" <<'EOF'
FROM docker.io/openeuler/openeuler:24.03-lts
RUN dnf install -y bash ca-certificates curl nodejs npm python3 util-linux shadow \
    coreutils openssl-libs elfutils-libelf zlib libgcc \
    && groupadd -g 39000 actrail \
    && useradd -u 1000 -g 39000 -m actrail \
    && dnf clean all
CMD ["/bin/bash"]
EOF
"$CONTAINER_ENGINE" build -f "$SB/build/Containerfile" -t "$IMAGE" "$SB/build"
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

### 配置并启动宿主服务

设置数据路径，开启文件读写统计、目录枚举，并对 Authorization 请求头脱敏。

```bash
cat > "$SB/host/paths.toml" <<EOF
[control]
socket_path = "$SB/run/control.sock"
pid_file = "$SB/run/actraild.pid"
log_path = "$SB/host/actraild.log"
[storage.sqlite]
path = "$SB/data/actrail.sqlite"
[resource_profiling.storage.database.sqlite]
path = "$SB/data/resources.sqlite"
[file_observation.collection.read]
observed = true
counts = true
bytes = true
errors = true
[file_observation.collection.write]
observed = true
counts = true
bytes = true
errors = true
[file_observation.enumerate]
enabled = true
[payload.tls]
redaction_policy = "authorization-header"
sync_runtime_library_path = "/usr/bin/libactrail_tls_payload_probe_sync.so"
sync_event_socket_path = "$SB/run/tls-sync.sock"
[plugins.discovery]
directory = ["/usr/share/actrail/plugins"]
EOF
actrailctl init --output "$CONF" --patch "$SB/host/paths.toml"
actraild --config "$CONF" start
actrailweb --config "$CONF" --addr 127.0.0.1 --port 18869 &
```

在宿主机浏览器打开 `http://127.0.0.1:18869`，通过 Traces 页面查看任务记录。

## 启动与检查

先在宿主机使用所选工具启动容器，再进入容器配置模型并运行 Agent。

### 启动工作负载容器

控制工具和 TLS 运行库使用宿主机同一 AcTrail RPM 的版本；配置与 socket 按原路径挂载，`/workspace` 对应宿主机的 `WORKDIR`。

```bash
TASK_NAME="actrail-$AGENT-$(date +%Y%m%d-%H%M%S)"
"$CONTAINER_ENGINE" run -d --name "$TASK_NAME" --user 0:0 --network host \
  --env "CONF=$CONF" --env "AGENT_COMMAND=$AGENT_COMMAND" \
  --env "TRACE=container-$TASK_NAME" \
  -v "$SB/host:$SB/host:ro" \
  -v "$SB/run:$SB/run:ro" \
  -v /usr/bin/actrailctl:/usr/bin/actrailctl:ro \
  -v /usr/bin/libactrail_tls_payload_probe_sync.so:/usr/bin/libactrail_tls_payload_probe_sync.so:ro \
  -v /usr/bin/libactrail_tls_payload_probe_sync-musl.so:/usr/bin/libactrail_tls_payload_probe_sync-musl.so:ro \
  -v "$SB/agents/$AGENT:/opt/agent:ro" \
  -v "$WORKDIR:/workspace:rw" \
  "$IMAGE" sleep infinity
"$CONTAINER_ENGINE" exec -it "$TASK_NAME" /bin/bash
```

### 启动 Agent

在 **容器内的 root Bash** 中，按所选 Agent 的说明配置模型地址、模型名和 API key。xiaoo 使用 `$HOME/.config/xiaoo/config.toml`，OpenCode 使用 `$HOME/.config/opencode/opencode.json`；Claude Code 按其登录或模型配置方式设置。

配置完成后，通过 AcTrail 启动 Agent：

```bash
export PATH="/opt/agent:$PATH"
cd /workspace
actrailctl --config "$CONF" launch --name "$TRACE" \
  --host-ebpf required --seccomp-notify disabled "$AGENT_COMMAND"
```

### 部署检查

完成一次实际任务后，退出 Agent，留在容器内的 root Bash 中检查服务连接：

```bash
actrailctl --config "$CONF" doctor
```

应报告 `storage_ready=true`。在宿主机 Web 的 Traces 页面找到 `container-TASK_NAME` 对应的任务，打开后应看到本次任务的活动记录。
