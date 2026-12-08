# 主机部署

AcTrail 和 xiaoo 在同一台主机运行，记录保存在本机。

完成部署后，应能通过 AcTrail 启动 xiaoo 完成任务，并在本机查询到该任务的命令活动和模型交互。具体检查见[部署检查](#部署检查)。

## 环境要求

- openEuler 24.03 LTS，x86_64 或 aarch64；RPM 与宿主机架构匹配。
- 具备 root 权限、内核 BTF、tracefs 和所选采集功能需要的权限。
- 已配置与系统版本匹配的 openEuler 软件源，能够下载 RPM 并访问模型服务。
- AcTrail 使用发布页提供、与宿主架构匹配的软件包，版本以 RPM 元数据为准。本页以 xiaoO 0.2.3 为例。

## 依赖仓库说明

| 依赖 | 来源 | 用途 |
| --- | --- | --- |
| AcTrail RPM | [AcTrail 发布页](https://gitcode.com/openeuler/AcTrail/releases/latest/) | 安装 AcTrail 程序、运行库和插件 |
| xiaoO RPM | [xiaoO 项目](https://gitcode.com/openeuler/xiaoO) | 安装本页运行的 Agent |
| glibc、OpenSSL、libelf 等运行库 | 与宿主系统匹配的 openEuler 24.03 软件源 | 由 DNF 根据 RPM 依赖安装 |
| Bash、coreutils、util-linux、curl、ca-certificates | openEuler 软件源 | 执行部署命令、准备目录和访问 HTTPS 服务 |

RPM 中的主要程序与文件：

| 内容 | 位置与用途 |
| --- | --- |
| `actraild` | `/usr/bin/actraild`，采集服务 |
| `actrailctl` | `/usr/bin/actrailctl`，生成配置、检查服务、启动任务 |
| `actrailviewer`、`actrailweb` | `/usr/bin/` 下的查询工具和 Web 服务 |
| TLS 采集运行库 | `/usr/bin/libactrail_tls_payload_probe_sync{,-musl}.so`，与程序使用同一 RPM 版本 |
| 插件 | `/usr/share/actrail/plugins/`，按配置启用 |

## 安装与配置

以下命令在同一个宿主机 **root Bash** 中执行。

### 安装基础工具

通过 openEuler 软件源安装部署工具；AcTrail 和 xiaoO 的运行库由后续 `dnf install` 自动安装。

```bash
dnf install -y bash coreutils util-linux curl ca-certificates
```

### 准备部署目录与软件包

准备与本机架构匹配的 AcTrail 和 xiaoO RPM，放到同一目录；软件来源见上方依赖表。填写实际目录和文件名，`SB` 使用本次部署的新目录。

```bash
INPUT='<RPM 包目录的绝对路径>'
RPM_NAME='<AcTrail RPM 包文件名>'
XIAOO_RPM_NAME='<xiaoO RPM 包文件名>'
RPM="$INPUT/$RPM_NAME"
XIAOO_RPM="$INPUT/$XIAOO_RPM_NAME"
SB=/opt/actrail-host
CONF="$SB/host/actraild.conf"
WORKDIR="$SB/workspace"
umask 022
install -d "$SB/host" "$SB/run" "$SB/data" "$WORKDIR"
```

### 安装 AcTrail 与 Agent

先核对包名、版本和架构。AcTrail 包名应为 `AcTrail`，Agent 包名应为 `xiaoO`，架构与 `uname -m` 一致。

```bash
uname -m
rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$RPM" "$XIAOO_RPM"
dnf install -y "$RPM" "$XIAOO_RPM"
rpm -q AcTrail xiaoO
```

### 配置采集服务

设置记录目录和 socket，开启文件读写统计、目录枚举，并对 Authorization 请求头脱敏。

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
sync_event_socket_path = "$SB/run/tls-sync.sock"
EOF
actrailctl init --output "$CONF" --patch "$SB/host/paths.toml"
```

其余设置沿用程序默认值。`CONF` 已存在时先检查现有配置，不直接覆盖；基本配置说明见[使用介绍](../user_guide/user_guide.md#配置)。

## 启动与检查

### 启动采集服务

```bash
actraild --config "$CONF" start
```

### 启动 Agent

按 xiaoO 自身文档完成当前用户的登录、模型和 API key 配置，再启动：

```bash
cd "$WORKDIR"
actrailctl --config "$CONF" launch --host-ebpf required --seccomp-notify disabled xiaoo
```

记下启动输出中 `trace <编号> entered ...` 的任务编号，用于查询记录。

### 部署检查

在 Agent 中完成一次实际任务，退出后在原宿主终端检查服务和记录。`<TRACE_ID>` 填写启动时输出的任务编号：

```bash
actrailctl --config "$CONF" doctor
actrailviewer --config "$CONF" traces
actrailviewer --config "$CONF" actions --trace-id '<TRACE_ID>'
```

`doctor` 应报告 `storage_ready=true`，查询结果应包含该任务的命令活动和模型交互。

### 启动 Web（可选）

在原宿主终端后台启动 Web，打开 `http://127.0.0.1:18869/`：

```bash
actrailweb --config "$CONF" --addr 127.0.0.1 --port 18869 &
WEB_PID=$!
```

远程访问时，在自己的电脑建立 SSH 转发，再打开同一地址：

```bash
ssh -N -L 18869:127.0.0.1:18869 '<SSH_USER>@<HOST>'
```

## 停止与卸载

先退出 Agent；启动过 Web 时，在原宿主终端执行 `kill "$WEB_PID"`。然后停止采集服务：

```bash
actraild --config "$CONF" stop
actraild --config "$CONF" status
```

确认服务停止后，备份 `SB` 及配置中其他需要保留的数据；SQLite 主文件与 WAL、SHM 一起保存。不再有实例使用 AcTrail 时卸载：

```bash
dnf remove AcTrail
rpm -q AcTrail
```

RPM 卸载不会清理本页新建的部署目录。按需要保留记录和 Agent 工作目录。
