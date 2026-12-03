# 生成和维护 daemon 配置

> 本文说明如何从内置模板生成可审计的 daemon 配置，并在启动前确认路径、采集与治理边界。

## 生成配置

以下命令假设 release binary 已安装到 `PATH`。从源码 checkout 运行时，可将命令替换为对应的 `./target/release/<binary>`。

系统级配置使用默认路径：

```bash
sudo actrailctl init
```

本地或独立实例使用显式路径：

```bash
mkdir -p local
actrailctl init --output local/operator.conf
```

`whitelist.toml` 随程序编译。修改清单后，重新构建并部署相应程序。[配置与 CLI 白名单](../../../../crates/core/config_export_filter/whitelist.toml)

| 构建方式 | `[default].enabled` | CLI | `actrailctl init` 基础模板 |
| --- | --- | --- | --- |
| 默认 | `false` | 按程序原生定义解析子命令和选项 | 各模块的完整默认配置 |
| 发布版 | `true` | 公开各程序 `cli` 表列出的子命令和命名选项 | `actraild.config` 列出的字段 |

发布版的 `<程序>.cli` 表按命令路径嵌套。`enabled` 列出直属子命令，`options` 列出本层声明的命名选项，两个数组默认为空。例如，公开 `actraild plugin load` 要在 `[actraild.cli]` 中列出 `plugin`，在 `[actraild.cli.plugin]` 中列出 `load`。省略整个程序的 `cli` 表时，该程序只提供内置帮助。

选项有长名时填写长名，短名和别名一起生效，例如 `--force` 和 `-f`。只有短名时填写短名。全局选项在声明处列一次，由子命令继承。发布版在 CLI 启动时核对命令和选项。公开命令须列出全部必填命名选项，并为每个必填参数组保留至少一个成员。`--help` 显示该命令公开的子命令和选项。

Web 配置编辑器按 `actraild.config` 展示和保存字段。表名与 `actraild.conf` 对应，`enabled` 列出直属字段。例如，`[actraild.config.storage.sqlite]` 中的 `"path"` 对应 `storage.sqlite.path`。各配置模块定义字段类型、默认值和校验规则。随附白名单包含以下字段。

| 配置项 | 配置路径 |
| --- | --- |
| 控制套接字 | `control.socket_path` |
| PID 文件 | `control.pid_file` |
| 日志文件 | `control.log_path` |
| 诊断日志级别 | `control.diagnostic_log_level` |
| 插件发现目录列表 | `plugins.discovery.directory` |
| SQLite 数据库位置 | `storage.sqlite.path` |
| SQLite 繁忙等待超时 | `storage.sqlite.busy_timeout_ms` |
| Web 监听地址 | `web.listen_addr` |
| TLS 同步事件套接字 | `payload.tls.sync_event_socket_path` |
| TLS 脱敏策略 | `payload.tls.redaction_policy` |
| 标准输入输出脱敏策略 | `payload.stdio.redaction_policy` |
| 套接字脱敏策略 | `payload.socket.redaction_policy` |
| 资源采样 SQLite 数据库路径 | `resource_profiling.storage.database.sqlite.path` |
| cgroup v1 托管根目录名 | `resource_profiling.collection.workload.cgroup.v1.managed.root_name` |
| cgroup v2 托管根路径 | `resource_profiling.collection.workload.cgroup.v2.managed.root` |

生成配置模板和初始化 Web 编辑器时都会对照默认模板校验表名和字段名。每个选定字段在所属表中列一次，可以是叶子值或整个数组。

配置文件可手工添加隐藏字段。加载配置时，省略字段采用所属模块默认值；手写字段按原有规则校验并生效。Web 编辑器按策略展示字段，保存可见字段时保留文件中已有隐藏字段及其值。复杂数组使用 TOML 文本控件，填写单个 TOML 值，保存时由所属模块校验。

Web 只读启动快照展示启动时读取的配置文件原文。Web 命令行覆盖作用于运行配置，摘要根据启动时的生效配置生成。保存配置会更新文件，快照和摘要在重启 Web 后重新生成。

`--mode` 选择初始化预设，名称不区分大小写：

| 模式 | 别名 | 配置内容 |
| --- | --- | --- |
| `complete`（默认） | `C`、`c` | TLS/socket 使用 `bpf-copy`，seccomp-notify 关闭；按默认规则保留 LLM 内容和工具语义，保留默认 LSM 治理设置 |
| `profile` | `P`、`p` | 保留 LLM 身份、关联、时序和结束状态；关闭请求/响应正文、工具动作记录、用量统计、执行轨迹、MCP、文件读写统计及独立 SSE/HTTP2 明细 |

Profile 模式的具体设置：

- **采集与治理**：使用 TLS/socket `bpf-copy`，关闭 seccomp-notify、文件/命令/网络治理及相应治理 capability。
- **文件观察**：文件路径变更和可写打开观察仍启用。
- **TLS 发现**：动态 TLS 发现沿用默认设置。
- **上下文压缩**：关闭依赖轨迹和正文的通用压缩推断。
- **采集上限**：TLS 单段和单次操作捕获上限均为 65535 字节，限采仍按实际完整性记录。
- **存储与路径**：存储后端和运行路径沿用产品默认。

```bash
actrailctl init --mode P --output local/profile.conf
actrailctl init --mode complete --output local/complete.conf
```

- **生效时间**：模式在生成配置时生效。
- **默认值**：`complete` 沿用产品默认值。
- `init` 先生成基础模板，再应用显式指定的 `--mode` 预设，最后按顺序合并 `--patch`。表中的字段递归合并，数组整体替换，后面的补丁覆盖同名值。
- 预设和补丁可以写入白名单外的字段。生成的文件保留显式指定的值，包括与默认值相同的值。Profile 预设还会写入裁剪后的治理 capability 数组。
- **配置校验**：全部 patch 合并后校验最终配置，再写入目标文件。
- **文件写入**：在目标同目录的临时文件中完成写入后提交；新建时不覆盖已占用的路径，`--force` 原子替换普通文件并保留权限位及所属用户、组。符号链接保留，更新其实际目标；设备节点、FIFO 等特殊文件拒绝覆盖。提交前发生写入或权限设置错误时，原文件保持完整，临时文件清理。该操作要求目标父目录可写；新文件权限遵循进程 umask。
- **seccomp 后端**：需要 seccomp 补采或治理后端时，在 patch 中显式开启 `[seccomp_notify] enabled = true` 并选择对应后端。

若目标文件已存在，普通 `init` 会校验已有文件。对已有文件应用 `--mode` 或 `--patch` 时，使用 `--force` 重建配置。下面的示例将两份补丁依次写入新配置。

```bash
actrailctl init \
  --mode profile \
  --output local/operator.conf \
  --patch local/runtime.patch.toml \
  --patch local/patch_config.toml
```

## 启动前检查

至少审查以下边界：

- `[control]`：socket、PID、日志和并发 trace 数。
- `[storage]` 与 `[storage.retention]`：观测存储后端、SQLite 路径和清理周期。
- `[capture]`：该实例必须提供的采集能力。
- `[payload.*]` 与 `[semantic_retention]`：明文采集、容量、脱敏和各层内容保留规则。
- `[enforcement]`、`[command_control]`、`[network_control]`：是否会主动改变工作负载。
- `[export.snapshot]` 与插件 exporter：哪些数据可以离开存储。
- `[supervision]`：启动、停止和轮询时间预算。

- **实例隔离**：同一主机的多个 daemon 实例必须使用不同的 control socket、PID、日志、SQLite、导出目录和 TLS sync socket。
- **配置校验**：启动前补齐所需配置、修正无效值，并确认必需采集能力可用。

配置项的完整路径、类型、默认值和必填条件见[配置布局](../../architecture/config_layout.md)。表中默认值表示省略字段时采用的模型默认值；`profile` 模式和用户 patch 按上面的顺序覆盖这些值。字段的使用方式见 [daemon 配置参考](../../reference/configuration/daemon.md) 和 [采集配置参考](../../reference/configuration/collection.md)。

## 网络拒绝告警

seccomp 网络规则拒绝在首次收到时生成告警，后续拒绝按
`network_control.alert_window_ms` 汇总，默认 60000 毫秒；trace 结束和正常停机也会提交
剩余增量。`network_control.alert_max_groups` 默认 256，限制每窗口跨 trace 新准入的
规则、revision 和决策来源分组；trace 结束后准入额度保留至窗口结束。每组最多产生首次
和增量两条告警，每窗口最多尝试提交两倍分组上限的告警，超出分组容量的拒绝数量会记录
汇总日志。载荷中的端点、进程和原因取自该增量的首条拒绝；`received_denials` 表示收到的
拒绝数。两项配置均须大于 0。

这两项配置只控制 seccomp 网络告警聚合，独立于 `access_control.backends.lsm` 聚合参数和
`network_control.audit_enabled`。关闭审计仍会生成规则拒绝告警。默认裁决、故障回退和
上下文捕获失败继续使用各自的审计或错误日志表达。

## LSM 动态裁决

自定义 LSM grey 模块允许受控线程等待用户态插件的裁决。安装脚本尝试编译并安装当前内核的模块。daemon 根据实际启用的后端和以下模式决定是否加载：

```toml
[access_control.backends.lsm.grey]
mode = "auto"
device_path = "/dev/actrail_lsm_grey"
workers = 4
```

`auto` 是默认模式。只有启用了 LSM 后端才尝试加载模块。模块、设备或 grey BPF 加载不可用时，启动日志记录原因，并使用普通 LSM，grey 规则直接采用各自的 fallback。普通 LSM 自身不可用仍会启动失败。

`required` 要求动态 grey 可用，否则启动失败。`disabled` 跳过模块加载和设备 worker。使用其他控制后端时，这三个模式都不会触发模块加载。配置和策略错误仍会启动失败。

动态 grey 要求 daemon 以 root 运行，并在挂载 LSM 程序前独占打开设备。黑白名单由内核直接裁决。
支持睡眠的 hook 命中 grey 后，由 worker 调用规则指定的控制插件。插件可以请求独立的
本地安全服务。服务进程应在受控 agent 的 trace 范围外启动，服务规则库和模板目录按服务自身权限访问。

请求等待、并发上限和截止时间由内核模块管理。插件执行时长限制为该请求的剩余时间。
插件不存在或执行期间被卸载时拒绝访问。插件错误、超时及不支持睡眠的 hook 按规则的
fallback 裁决。最终结果通过 LSM 审计通道记录。

LSM 插件请求提供真实的访问目标、操作、trace 和进程身份。进程 PID 使用 daemon 所在
命名空间可见的 observer_tgid，generation 为进程启动的 BOOTTIME 纳秒值。命令 grey 请求的
command_execution_context 包含执行路径和当前 exec 采集的完整 argv。
模块参数 argv_max_count 和 argv_arg_max_bytes 控制采集上限。插件通过
command-execution.current-context-query 查询该上下文。file_policy_context 和
network_action_context 仍为空，通用 decision summary 提供访问目标和操作。

## 仅在线处理

默认观测存储为 SQLite。需要丢弃观测写入时，在 patch 中设置：

```toml
[storage]
backend = "noop"
```

- **数据库**：NoOp 不创建主 SQLite 数据库。
- **在线处理**：在线采集、分析和已配置的在线输出继续运行。
- **历史查询**：历史列表为空，显式 payload 读取返回 NotFound，依赖历史的快照与离线查询不能提供已丢弃的数据。

`sandbox_alerts.enabled` 和 `hand_observation.enabled` 默认均为 `false`。显式启用这两个独立功能时，其 `sandbox-alerts.sqlite`、`sandbox-evidence.sqlite` 仍按各自配置创建。
