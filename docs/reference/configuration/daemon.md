# Daemon 配置参考

> 本文说明 `actraild.conf` 中生命周期、存储、保留和本地接口字段的职责与默认值。

当前版本的完整字段、注释和值域由运行中版本内置模板定义。生成一份不影响系统配置的参考文件：

```bash
actrailctl init --output /tmp/actraild.reference.conf
```

始终用部署版本的 binary 生成模板。未知字段、无效值和缺少的必需关系会在启动时失败。

## `[file_observation.collection]`

文件采集需求由下列字段指定，并与文件观测、语义投影和实际采集能力共同决定是否启用。原事件的 `raw_event_retention` 只控制留存，不启用采集需求。

| 字段 | 默认值 | 所需输出 |
| --- | --- | --- |
| `writable_open` | `true` | 可写、创建或截断打开的意图及结果；打开成功不代表实际发生写入 |
| `path_mutations` | `true` | rename、unlink、mkdir、rmdir、truncate 等路径修改及结果 |
| `fd_mutations` | `false` | ftruncate、共享可写 mmap 等需要 FD 路径关联的修改及结果 |

`[file_observation.collection.read]` 和 `[file_observation.collection.write]` 分别声明读取和写入需求：

| 字段 | 默认值 | 所需输出 |
| --- | --- | --- |
| `observed` | `false` | 文件上发生相应 I/O 的事实 |
| `counts` | `false` | I/O 次数摘要 |
| `bytes` | `false` | 实际读取或写入的字节数摘要 |
| `errors` | `false` | 相应 I/O 的错误信息 |

四项表达下游需求；任意一项启用才需要相应 I/O 采集。当前读取和写入分别按四项的合并需求启停。

P 模板采用上述默认值。C 模板显式开启 FD 修改及读取、写入需求，用于文件动作与统计展示。即使普通文件 I/O 全关，路径修改所需的目录 FD 与 cwd 上下文仍按需维护。

`file_observation.tty.enabled` 和 `file_observation.enumerate.enabled` 默认及 P 模板均为 `false`，C 模板显式开启。目录枚举消费目录打开与关闭事实，独立于普通文件读取；TTY 的读取、写入分析需要显式启用对应方向的 collection 需求。文件观测与 TTY 启用时，`tty.operations` 包含 `read/readv` 而读取需求全关，或包含 `write/writev` 而写入需求全关，均在启动时拒绝；不会自动开启 I/O。

## `[file_observation.summary]`

读取和写入在内核按实际文件对象累计，并按进程归属输出摘要。摘要适用于任意程序的单个或多个文件。

| 字段 | 默认值 | 含义 |
| --- | --- | --- |
| `flush_interval_ms` | `100` | 用户态读取内核 I/O 累计状态的间隔，单位毫秒 |
| `max_entries` | `16384` | 内核文件 I/O 累计条目容量 |
| `object_max_entries` | `16384` | 内核文件对象身份条目容量 |

三个值均须大于零。`collection.read/write` 的 `observed`、`counts`、`bytes`、`errors` 独立控制所需事实、次数、字节和错误输出；全部关闭的方向不启动 I/O 汇总。`raw_event_retention` 控制原始事件留存，采集需求由 `collection.read/write` 决定。`bulk_read` 消费文件摘要形成跨文件路径集合。

TTY 同样使用此刷新间隔。`tty.operations` 默认且仅允许 `read/readv/write/writev`，其他操作在启动时拒绝。`read` 或 `readv` 任意一项选择读取方向，`write` 或 `writev` 任意一项选择写入方向；摘要不区分这两种 syscall。只请求 `errors` 时输出错误发生事实与 errno，不输出未请求的次数。

## `[control]`

| 字段 | 当前默认值 | 含义 |
| --- | --- | --- |
| `socket_path` | `/run/actrail/control.sock` | ctl 与 daemon 的本地 Unix socket |
| `socket_mode_octal` | `660` | socket 文件 mode |
| `pending_connection_max` | `256` | 同时等待处理的 control client 上限 |
| `active_trace_max` | `128` | 同时非终态 trace 的 admission 上限 |
| `pid_file` | `/run/actrail/actraild.pid` | `start/stop/status/restart` 使用的 PID 文件 |
| `log_path` | `/var/log/actrail/actraild.log` | 后台 daemon stdout/stderr 日志 |
| `diagnostic_log_level` | `info` | `off`、`info` 或 `debug` |

`[control.workload_diagnostics]` 默认关闭，`interval_ms = 1000`。`[control.finalization]` 控制 trace settle 与 shutdown drain；当前 `shutdown_drain_timeout_ms = 30000`。`[control.finalization.post_trace]` 为 post-trace broker、执行与 drain 提供彼此显式的容量和时间预算。

## `[storage]`

| 字段 | 当前默认值 | 含义 |
| --- | --- | --- |
| `backend` | `sqlite` | `sqlite` 保存观测历史；`noop` 丢弃观测写入、历史查询为空，不创建主 SQLite |
| `[storage.sqlite].path` | `/var/lib/actrail/actrail.sqlite` | SQLite 主文件 |
| `busy_timeout_ms` | `5000` | 遇到暂时 lock 时的等待时间 |
| `cold_field_compression_min_bytes` | `64` | cold attribute 启用 zstd 的最小序列化大小；`0` 关闭 |
| `cold_field_zstd_level` | `3` | zstd level |
| `event_payload_dictionary_cache_bytes` | `33554432` | 单次 daemon 会话内的事件 payload 精确去重缓存近似上限；不扫描历史库，`0` 禁用并全部 inline |
| `event_path_dictionary_cache_bytes` | `8388608` | 单 writer、按 trace 的统一 path interner 缓存上限；event 与 semantic path 共用 `path_id`，容量耗尽只降低缓存命中率，不改变持久化格式 |
| `event_record_layout` | `rows` | 原始事件物理布局；`rows` 保持逐行存储，`blocks` 启用无损事件块，两种布局读取时可共存 |
| `event_record_block_max_events` | `256` | `blocks` 模式单块最大逻辑事件数，范围 `1..=65536` |
| `event_record_block_max_uncompressed_bytes` | `1048576` | `blocks` 模式单块及每 trace 未满尾块的编码前字节上限；范围 `1..=67108864`，单事件超过上限时该次写入 fail-local |
| `event_record_block_zstd_level` | `3` | `blocks` 模式 zstd level，范围 `-7..=22` |

SQLite 使用 WAL 时，备份和恢复必须包含配套 WAL/SHM 状态或在 daemon 安全停止后取得一致副本。

事件块仅改变 SQLite 物理布局：`event_id`、时间、顺序、进程、payload、policy 与 semantic evidence 引用保持完整。未满块以每 trace 有界的 pending frame 持久化，跨事务继续填充；达到事件数/字节边界或 trace 进入 terminal 状态时，在同一事务中原子压块。提交后的 pending event 可立即查询，重启后也能继续填充。未知 codec 或越过安全边界的损坏记录会使该次 trace 读取失败，不会让 daemon 进程崩溃。`blocks` 直接压缩完整 payload，因此 `event_payload_dictionary_cache_bytes` 只作用于 `rows`。默认继续使用 `rows`，便于按部署显式启用并测量写入与查询成本。

`[storage.retention]` 当前默认启用：`max_trace_age = "7d"`、`sweep_interval = "1m"`、`min_terminal_age = "30s"`、每轮最多 `10` 个 trace，并保护 tag `retain` 和 `pinned`。生产环境应按调查保留期、磁盘容量和合规要求调整。

## `[web]` 与 `[export.snapshot]`

Web 默认监听 `127.0.0.1:18080`，request read timeout 为 `1000` ms。Web 还可能执行本地插件管理，不能直接暴露到不可信网络。

`actrailweb` 的渐进时间线预算由启动环境设置：`ACTRAIL_WEB_TIMELINE_DEFAULT_LIMIT=250`、`ACTRAIL_WEB_TIMELINE_MAX_LIMIT=1000`、`ACTRAIL_WEB_TIMELINE_CANDIDATES=2000`、`ACTRAIL_WEB_TIMELINE_LINKS=2000`。值须为正整数，默认页大小不得超过最大页大小，最大页大小不得超过候选预算。参数与分页语义见 [Web Runtime](../../architecture/components/web-runtime.md#渐进时间线查询)。

显式 idle 查询预算由 `ACTRAIL_WEB_IDLE_DEFAULT_LIMIT=100`、`ACTRAIL_WEB_IDLE_MAX_LIMIT=500`、`ACTRAIL_WEB_IDLE_CANDIDATES=1000` 设置。值须为小于 `i64::MAX` 的正整数，并满足默认页大小不超过最大页大小、最大页大小不超过候选预算；无效设置使 Web 启动失败。

正文查询预算由 `ACTRAIL_WEB_CONTENT_MAX_BYTES=16777216`、`ACTRAIL_WEB_CONTENT_NODE_MAX_ITEMS=250`、`ACTRAIL_WEB_CONTENT_NODE_PREVIEW_BYTES=65536` 和 `ACTRAIL_WEB_CONTENT_NODE_BLOCK_BYTES=8388608` 设置，分别限制正文返回字节、节点页大小、叶子与普通 HTTP 正文默认页大小及请求内 block 读取。普通 HTTP 正文复用 block 预算限制解码量，每页重新解码相关正文，不缓存完整正文。各项须为小于 `i64::MAX` 的正整数；无效设置使 Web 启动失败。读取超过预算返回当前请求错误。字段语义见 [Web Runtime](../../architecture/components/web-runtime.md#正文查询预算)。

本地与 Cluster trace 列表使用 `ACTRAIL_WEB_TRACES_DEFAULT_LIMIT=50`、`ACTRAIL_WEB_TRACES_MAX_LIMIT=250`，须为小于 `i64::MAX` 的正整数并满足默认每页数量不超过最大每页数量；无效配置使 Web 启动失败。列表按 `page` 和 `limit` 直接查询，返回过滤后的准确总数与总页数；配置不限制计数或跳页时扫描的元数据行数。

Snapshot 默认目录为 `/var/lib/actrail/export`，当前生成配置的 `payload_bytes_enabled` 与 `payload_text_enabled` 都为 `true`。它们控制 graph JSON 的 payload 内容，不等同于 LLM semantic body export 或实时 OTEL attribute mode。

## `[behavior_analysis]`

可选的行为分析（基于有限状态自动机）。默认关闭；关闭时不启动线程、不创建模型数据库，
Web 的 Stats → Agent Overview 也不显示行为模型卡片。旧配置中的 `[fsm]` 作为兼容别名
仍可解析，新配置应使用 `[behavior_analysis]`。启用、Web/CLI 使用和指标解读见
[Agent 行为模型](../../operations/behavior-analysis.md)。

| 字段 | 默认值 | 含义 |
| --- | --- | --- |
| `enabled` | `false` | 启用后台行为模型构建与 Web 卡片 |
| `db_path` | `/var/lib/actrail/analysis/fsm.sqlite` | 独立的模型/状态 SQLite 文件 |
| `granularity` | `tool` | 符号粒度：`category`、`kind`、`tool`、`command` |
| `include_kinds` | `[]` | 保留的 kind/符号/类别 glob |
| `exclude_kinds` | `[]` | 排除的 kind/符号/类别 glob |
| `exclude_categories` | `[]` | 排除的类别 |
| `filter_rare` | `true` | 丢弃只出现一次的转移（除非是唯一后继） |
| `drop_exec_failures` | `true` | 丢弃失败的 `process.exec`/`command.invocation` |
| `max_symbol_chars` | `48` | 符号最大字符数 |
| `trace_names` | `[]` | 仅使用这些 display name 的 trace；空表示全部 |
| `include_active_traces` | `false` | 是否纳入未终态 trace；默认只用终态 trace |
| `metrics_sample_traces` | `0` | 计算指标时最多读取的 trace 数；0 表示全部 |
| `progress_update_every` | `10` | 每处理 N 条 trace 更新一次进度 |
| `rebuild_policy` | `on-change` | `on-change`：源签名未变时复用模型；`always`：每次启动重建 |

步长固定为 `tool-call`，每个工具调用意图计为一步；`unit` 已不再是配置项。旧配置中的
`unit = "tool-call"` 会被接受并忽略，其他值在启动时拒绝。

行为要点：

- `actraild` 启动时先做一次 **只读元数据扫描**（`list_traces`，不读取 semantic actions），
  计算源签名：trace 数量、trace ID 集合哈希、终态元数据哈希、配置哈希和
  extractor 版本。
- `rebuild_policy = "on-change"` 且签名与活动模型一致时，不重建，只写入
  `ready/reused` 状态；否则在后台线程重建。`always` 总是重建。
- 模型写入使用独立事务并原子切换 `active_model_id`；Web 只读读取该文件。
- 手工重建通过 control socket 命令 `fsm_rebuild_v1`；Web 卡片上的
  **Rebuild model** 按钮会调用它。该操作要求 host root 对端（与插件管理相同的
  控制面权限）。
- 行为模型构建使用独立的只读 storage 连接，不经过 recording 热路径。

## `[supervision]`

| 字段 | 当前默认值 | 含义 |
| --- | --- | --- |
| `startup_wait_ms` | `30000` | `start/restart` 等待 PID 与 control socket ready 的总预算 |
| `shutdown_wait_ms` | `5000` | supervising CLI 等待进程退出的预算 |
| `poll_interval_ms` | `100` | supervision 状态轮询间隔 |
