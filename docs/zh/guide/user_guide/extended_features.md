# AcTrail 扩展功能使用介绍

## 引言

本文介绍 AcTrail 的扩展功能，包括多节点集群聚合、隔离沙箱观测、告警外发、动态灰名单裁决、文件与上下文快照回滚及独立 TLS 诊断工具。执行命令行操作时需要 `sudo` 权限。

| 功能 | 组件 | 用途 |
| --- | --- | --- |
| 集群聚合 | `actrailcluster`、`actrailweb cluster` | 打包、上报、接收并聚合查看多节点轨迹 |
| 隔离沙箱观测 | `actrail-sb`、`actrail-vsock-gateway`、`actrail.sandbox-resource-alert` | 采集沙箱内进程 I/O、资源与内存压力并生成独立告警 |
| 告警外发 | `actraild-alert-proxy`、`actrail.alert-forwarding` | 将守护进程告警转发给经令牌认证的外部 TCP 订阅方 |
| 动态灰名单裁决 | `actraild-grey-proxy`、`grey_forwarding` | 命中灰名单规则时向外部 HTTP 安全服务请求同步裁决 |
| 快照与回滚 | `actrailctl checkpoint` | 为运行中轨迹保存文件与对话上下文快照并按需回滚 |
| 独立 TLS 诊断 | `tls-probe-point-finder`、`tls-payload-probe`、`tls-payload-probe-sync` | 离线定位 TLS 探针地址与单独验证明文捕获 |

## 集群聚合与中心视图

`actrailcluster` 将单节点轨迹打包为 `ACTRAIL-BUNDLE-V2` 归档并上报至中心节点，再由 `actrailweb cluster` 提供跨节点统一浏览视图。

### 配置说明

在 `/etc/actrail/actraild.conf` 中按节点角色配置以下核心字段：

| 配置项 | 说明 |
| --- | --- |
| `cluster.cluster_id`、`node_id`、`node_name`、`node_ip` | 节点标识信息，启用 `[cluster]` 时四项均须填写 |
| `cluster.report.center_host`、`center_port` | 中心接收服务地址与端口 |
| `cluster.report.interval_secs` | 周期上报间隔（秒），默认 `43200` |
| `cluster.report.terminal_only` | 是否仅上报已结束轨迹，默认 `true` |
| `cluster.center.listen_host`、`listen_port` | 中心接收服务监听地址与端口 |
| `cluster.center.root_dir` | 中心节点轨迹归档与索引根目录，默认 `/var/lib/actrail-cluster` |
| `auth_token_file` | 鉴权令牌文件路径（可选） |

上报节点配置示例：

```toml
[cluster]
enabled = true
cluster_id = "<CLUSTER_ID>"
node_id = "<NODE_ID>"
node_name = "<NODE_NAME>"
node_ip = "<NODE_IP>"

[cluster.report]
enabled = true
center_host = "<CENTER_HOST>"
center_port = <CENTER_PORT>
scheme = "http"
interval_secs = 43200
terminal_only = true
auth_token_file = "<TOKEN_FILE>"
```

中心节点配置示例：

```toml
[cluster.center]
enabled = true
listen_host = "<LISTEN_HOST>"
listen_port = <LISTEN_PORT>
root_dir = "/var/lib/actrail-cluster"
auth_token_file = "<TOKEN_FILE>"
```

### 常用命令

| 子命令 | 说明 |
| --- | --- |
| `actrailcluster pack --trace-id <TRACE_ID> --output <OUTPUT_PATH> [--allow-active]` | 将单条轨迹打包为归档文件 |
| `actrailcluster upload-once` | 打包并上传当前待上报轨迹后退出 |
| `actrailcluster upload-loop` | 按 `interval_secs` 持续循环上报 |
| `actrailcluster serve` | 启动中心接收服务，监听 `POST /api/v1/trace-bundles` |
| `actrailcluster import <BUNDLE_PATH> [--replace]` | 离线导入轨迹归档到中心索引库 |
| `actrailcluster list` | 列出中心节点已导入的轨迹 |

在中心节点启动接收服务：

```bash
sudo actrailcluster serve
```

在中心节点启动集群 Web 控制台：

```bash
sudo actrailweb cluster --cluster-root <CLUSTER_ROOT>
```

在工作节点执行单次上报：

```bash
sudo actrailcluster upload-once
```

在工作节点启动持续上报：

```bash
sudo actrailcluster upload-loop
```

## 隔离沙箱观测与告警

在隔离沙箱环境中，Guest 内运行 `actrail-sb` 采集进程 I/O、资源与内存压力，经 `actrail-vsock-gateway` 转发至宿主机 `actraild`，并由 `actrail.sandbox-resource-alert` 插件将异常写入独立沙箱告警库 `/var/lib/actrail/sandbox-alerts.sqlite`。

执行以下命令前，需启用宿主机的 `hand_observation` 和 `sandbox_alerts`，并加载 `actrail.sandbox-resource-alert` 插件。

### 宿主机 VSOCK 网关

`actrail-vsock-gateway init` 支持 `firecracker`、`cloud-hypervisor` 与 `native` 三种后端。

生成网关配置文件：

```bash
sudo actrail-vsock-gateway init \
  --output <GATEWAY_CONFIG_PATH> \
  --backend <BACKEND> \
  --cid <CID> \
  --port <PORT> \
  --daemon-address <DAEMON_ADDR>
```

启动网关：

```bash
sudo actrail-vsock-gateway --config <GATEWAY_CONFIG_PATH>
```

### Guest 端沙箱采集器

在 Guest 内生成 `actrail-sb` 配置：

```bash
sudo actrail-sb init \
  --output <SB_CONFIG_PATH> \
  --root-process-name <PROCESS_NAME> \
  --control-socket <CONTROL_SOCKET_PATH>
```

在 Guest 内启动沙箱采集守护进程：

```bash
sudo actrail-sb daemon --config <SB_CONFIG_PATH>
```

在 Guest 内建立到宿主机网关的实时连接：

```bash
sudo actrail-sb connect \
  --control-socket <CONTROL_SOCKET_PATH> \
  --host-cid <HOST_CID> \
  --port <PORT>
```

### 超时与队列参数约定

| 约束项 | 约定关系 |
| --- | --- |
| Guest 静默间隔与网关超时 | `actrail-sb` 的 `sender.max_silence_interval_ms`（默认 `5000`）须小于网关 `sb_peer_idle_timeout_ms`（默认 `15000`） |
| 网关上行心跳与守护进程超时 | 网关 `upstream_heartbeat_interval_ms`（默认 `5000`）须小于守护进程 `hand_observation.connection_idle_timeout_ms`（默认 `30000`） |
| 网关发送队列容量 | `outbound_queue_capacity`（默认 `1024`）须大于等于 `max_sb_connections`（默认 `64`）乘以 `per_sb_forward_quota`（默认 `16`） |

### 沙箱资源告警默认阈值

`actrail.sandbox-resource-alert` 插件按以下默认阈值生成独立沙箱告警：

| 指标 | 默认告警阈值 |
| --- | --- |
| CPU 占用 | 达到 `90%` |
| 可用内存 | 低于 `512 MiB` |
| 内存压力（`some avg10`） | 达到 `30%`，且可用内存低于 `512 MiB` |
| 单周期读写量 | 读取量或写入量分别超过 `256 MiB` |

- Firecracker 网关初始化时，`--uds-path` 填 VMM 的基础 Unix socket 路径，不手工追加端口；Guest 目标端口 `P` 会映射到宿主的 `<uds_path>_<P>`。
- 启动顺序为宿主 `actraild` 与网关、Guest 采集服务，最后执行 `actrail-sb connect`。
- 内存压力采集要求 Guest 内核启用 `CONFIG_PSI`；若使用 `CONFIG_PSI_DEFAULT_DISABLED=y`，还需内核启动参数 `psi=1`。

## 告警外发代理

`actraild-alert-proxy` 与 `actrail.alert-forwarding` 插件配合，将守护进程产生的告警经本地套接字广播给通过令牌认证的外部 TCP 订阅方。

### 配置说明

1. 编辑 `/etc/actrail/actraild-alert-proxy.toml`：
   - 在 `[daemon_ingress]` 中确认 `socket_path`（默认 `/run/actrail/alert-proxy.sock`）以及允许接入的 UID 与 GID。
   - 在 `[subscriber]` 中设置监听地址（默认 `127.0.0.1:9573`），并将 `allowed_tokens` 中的占位值替换为实际令牌。
2. 编辑 `/etc/actrail/plugins/alert-forwarding/alert-forwarding.config.json`，指定需要外发的告警类别：

```json
{
  "enabled": true,
  "all_categories": false,
  "categories": ["<ALERT_KIND>"]
}
```

需要转发全部告警类别时，将 `"all_categories"` 设为 `true` 并将 `"categories"` 置为 `[]`。

### 运行命令

启动告警代理：

```bash
sudo actraild-alert-proxy --config /etc/actrail/actraild-alert-proxy.toml
```

加载 `actrail.alert-forwarding` 插件：

```bash
sudo actraild plugin load \
  --manifest <ALERT_FORWARDING_MANIFEST> \
  --plugin-config /etc/actrail/plugins/alert-forwarding/alert-forwarding.config.json \
  --instance <INSTANCE_ID>
```

## 动态灰名单裁决

策略规则命中灰名单时，控制插件通过 `actraild-grey-proxy` 读取同轨迹历史行为并向外部 HTTP 安全服务发送 `PUT` 请求，根据返回的 `{"verdict": "allow" | "deny"}` 同步放行或拦截。`actraild-grey-proxy` 由插件运行时自动拉起。

在 `/etc/actrail/actraild.conf` 中配置动态灰名单运行模式：

```toml
[access_control.backends.lsm.grey]
mode = "<MODE>"
device_path = "/dev/actrail_lsm_grey"
workers = 4
```

| `mode` 值 | 行为 |
| --- | --- |
| `"auto"`（默认） | 动态裁决设备可用时启用，不可用时回退至规则 fallback |
| `"required"` | 要求动态裁决设备必须可用，不可用时启动失败 |
| `"disabled"` | 禁用动态灰名单裁决 |

## 文件与上下文快照回滚

`actrailctl checkpoint` 支持为受保护轨迹保存文件与对话上下文快照，并在需要时回滚到指定快照。

### 配置示例

在 `/etc/actrail/actraild.conf` 中启用快照并注册后端：

```toml
[checkpoint]
enabled = true
catalog_path = "/var/lib/actrail/checkpoint.db"

[[checkpoint.backends]]
name = "<BACKEND_NAME>"
library = "<BACKEND_LIBRARY_PATH>"
config = "<BACKEND_CONFIG_PATH>"
```

编写任务级快照配置文件（传入 `--checkpoint`）：

```toml
[[backends]]
name = "<BACKEND_NAME>"

[[scopes]]
id = "<SCOPE_ID>"
root = "<WORKSPACE_PATH>"
exclude = []
backend_instance = "<BACKEND_NAME>"
```

先准备所选后端的动态库和配置文件；任务中的后端名称须与守护进程注册的名称一致。

| 后端 | 必要前提 |
| --- | --- |
| Btrfs | 工作目录为独立子卷，快照目录与工作目录位于同一 Btrfs 文件系统 |
| AgentNS | 已安装配套 RNS 内核模块、`rnsctl` 和 `librns.so`；任务以 root 运行，scope 根为 `/` |
| Xiaoo | Agent 支持 checkpoint socket，并在 Agent 配置与任务后端配置中使用同一 socket 地址 |

### 启动受保护轨迹

在目标工作目录使用 `--checkpoint` 启动目标命令或 Agent：

```bash
sudo actrailctl launch \
  --name <NAME> \
  --checkpoint <CHECKPOINT_CONFIG_PATH> \
  -- <COMMAND>
```

### 常用快照操作

保存当前快照：

```bash
sudo actrailctl checkpoint save <TRACE_ID>
```

查看最近快照列表：

```bash
sudo actrailctl checkpoint list <TRACE_ID> --last <N>
```

恢复到指定快照：

```bash
sudo actrailctl checkpoint restore <TRACE_ID> <CHECKPOINT_ID>
```

查看操作记录与状态：

```bash
sudo actrailctl checkpoint operations <TRACE_ID>
```

### `actrailctl checkpoint` 命令参考

| 子命令 | 用法 | 说明 |
| --- | --- | --- |
| `save` | `actrailctl checkpoint save <TRACE_ID>` | 立即为运行中轨迹保存全部受保护范围快照 |
| `list` | `actrailctl checkpoint list <TRACE_ID> [--last <N>] [--since <SEC>] [--until <SEC>]` | 列出轨迹的快照列表（含已删除记录） |
| `restore` | `actrailctl checkpoint restore <TRACE_ID> <CHECKPOINT_ID>` | 将轨迹恢复到指定快照（运行中轨迹在下次模型请求边界执行） |
| `force` | `actrailctl checkpoint force <OPERATION_ID>` | 立即执行等待模型请求边界的恢复操作 |
| `resume` | `actrailctl checkpoint resume <TRACE_ID>` | 恢复因回滚失败而处于暂停状态的进程 |
| `delete` | `actrailctl checkpoint delete <TRACE_ID> <CHECKPOINT_ID>` | 删除单个快照并释放底层存储 |
| `disconnect` | `actrailctl checkpoint disconnect <TRACE_ID>` | 放弃该轨迹的快照能力并删除剩余快照 |
| `operations` | `actrailctl checkpoint operations <TRACE_ID>` | 列出该轨迹全部保存与恢复操作记录 |
| `operation` | `actrailctl checkpoint operation <OPERATION_ID>` | 查看单次保存或恢复操作的进度与结果 |

## 独立 TLS 诊断工具

AcTrail 提供三个独立 TLS 诊断工具，用于在脱离 `actraild` 的场景下定位探针地址或单独验证明文捕获。

| 工具 | 常用子命令 | 用途 |
| --- | --- | --- |
| `tls-probe-point-finder` | `detect`、`fast`、`pattern` | 扫描二进制或共享库并输出 OpenSSL、BoringSSL、Rustls、Go、GnuTLS、NSS 的探针挂点 |
| `tls-payload-probe` | `probe <COMMAND>...` | 独立捕获目标命令的 TLS 明文 |
| `tls-payload-probe-sync` | `probe [--replace-text ...] <COMMAND>...` | 同步捕获或替换目标命令的 TLS 明文 |

检测指定二进制的 TLS 探针挂点（`--provider` 支持 `auto`、`openssl`、`boringssl`、`rustls`、`go`、`gnutls`、`nss`）：

```bash
tls-probe-point-finder fast --provider <PROVIDER> <BINARY_PATH>
```
