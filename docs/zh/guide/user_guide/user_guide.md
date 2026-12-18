# AcTrail 使用介绍

## 引言

AcTrail 是面向 Linux 环境的 AI Agent 系统级可观测与治理工具。它采集 Agent 及其子进程的进程、文件、网络、标准输入输出与模型对话轨迹，支持通过标准 OpenTelemetry（OTLP）接口导出 Trace 对接外部观测与运维系统，并提供策略控制与插件扩展。

AcTrail 提供四个命令行工具，执行命令时需要 `sudo` 权限。

| 工具 | 用途 |
| --- | --- |
| `actraild` | 后台守护进程，负责轨迹采集、策略执行、本地存储与插件管理 |
| `actrailctl` | 生成配置、启动受观测进程、查询活跃轨迹并检查运行状态 |
| `actrailviewer` | 查询轨迹明细、主机和工作负载资源采样，导出 JSON 或 OTLP JSON 轨迹 |
| `actrailweb` | 本地 Web 控制台，提供轨迹分析、统计报表与插件管理界面 |

已有部署时，可从[日常使用](#日常使用)开始，并在工具名后添加 `--config '<该实例的配置文件路径>'`，沿用部署时的配置。普通容器的采集服务和查询工具在宿主机运行；Kata 工作负载中的启动与诊断继续使用[虚机容器部署](../deploy_guide/virtual_container.md#启动与检查)定义的 `actrail_ctl`。

## 快速上手

以下步骤在命令行中完成默认配置初始化、启动守护进程、运行单条测试命令并查看第一条轨迹。

### 1. 生成默认配置

生成默认配置文件 `/etc/actrail/actraild.conf`：

```bash
sudo actrailctl init
```

若配置文件已存在且需要重新生成，追加 `--force`：

```bash
sudo actrailctl init --force
```

### 2. 启动守护进程并检查状态

启动后台守护进程：

```bash
sudo actraild start
```

查看守护进程运行状态：

```bash
sudo actraild status
```

检查控制面与本地存储是否就绪：

```bash
sudo actrailctl doctor
```

输出包含 `storage_ready=true` 表示守护进程已就绪。

### 3. 运行受观测命令

运行一条测试命令验证采集效果：

```bash
sudo actrailctl launch --name quickstart -- bash -lc 'echo ACTRAIL_QUICKSTART_OK; id >/dev/null; ls /etc/hosts >/dev/null'
```

终端会输出 `trace trace-<N> entered Active` 与 `ACTRAIL_QUICKSTART_OK`。后续查询中的 `<TRACE_ID>` 可填数字 `<N>`，也可直接填 `trace-<N>`。

### 4. 查看结果

列出已记录的轨迹：

```bash
sudo actrailviewer traces
```

将 `<TRACE_ID>` 替换为轨迹编号，查看轨迹摘要：

```bash
sudo actrailviewer summary --trace-id <TRACE_ID>
```

查看进程成员：

```bash
sudo actrailviewer processes --trace-id <TRACE_ID>
```

查看语义动作：

```bash
sudo actrailviewer actions --trace-id <TRACE_ID>
```

查看诊断记录：

```bash
sudo actrailviewer diagnostics --trace-id <TRACE_ID>
```

### 5. 停止守护进程

```bash
sudo actraild stop
```

`actraild stop` 会等待活跃轨迹收尾与数据落盘后再退出。

## 日常使用

日常使用围绕四类操作展开：跟踪 Agent 与进程、使用 Web 控制台、使用 CLI 查询与导出、管理守护进程。

### 跟踪 Agent 与进程

`actrailctl launch` 在执行目标命令前登记轨迹，观测启动的进程及其后代。目标命令退出后，`launch` 请求守护进程收尾并返回目标命令的退出状态。

#### 启动 Agent

在目标工作目录将 `<AGENT_COMMAND>` 替换为对应 Agent 的启动命令，并指定轨迹名称：

```bash
sudo actrailctl launch --name <NAME> -- <AGENT_COMMAND>
```

AcTrail 支持的 Agent 包括 xiaoO、Pi、Claude Code、Codex CLI、OpenCode、Grok、deepagents-code、Qoder CLI、zcode 与 openclaw。

#### 查询活跃轨迹

在 Agent 运行期间，从另一终端列出守护进程当前跟踪的轨迹。

```bash
sudo actrailctl list-traces
```

按名称筛选活跃轨迹：

```bash
sudo actrailctl list-traces --name <NAME>
```

结束 Agent 后，用 `actrailviewer traces` 查看已记录的轨迹，再按轨迹编号查询明细。

### 使用 Web 控制台

Web 控制台用于交互式分析轨迹、查看统计报表与管理插件。

#### 工作区一览

| 分组 | 工作区 | 主要功能 |
| --- | --- | --- |
| 观测 | 仪表盘 | 查看守护进程与 Web 状态、活跃轨迹数、任务与 Token 趋势、模型占比与最新告警 |
| 观测 | 统计 | 查看 Agent概览、LLM Requests（概览、Token 消耗、延迟、对比、设置）、耗时归因与告警 |
| 观测 | 追踪 | 查看单条轨迹的执行（火焰图、动作、LLM 轨迹、命令、进程、进程树、时间与瀑布）、活动（时间线、事件、文件、网络、载荷、资源）与健康（告警、诊断） |
| 控制 | 配置 | 查看启动快照，编辑并保存当前配置 |
| 控制 | 插件 | 扫描发现目录、加载与卸载插件、校验并更新插件配置、执行插件命令 |

#### 启动与访问

使用默认配置 `/etc/actrail/actraild.conf` 启动本地 Web 服务，监听 `127.0.0.1:18080`：

```bash
sudo actrailweb
```

在浏览器打开 `http://127.0.0.1:18080`，选择左侧导航的**追踪**查看火焰图、进程树、时间线、文件活动、网络请求、命令执行与资源占用。在运行 `actrailweb` 的终端按 `Ctrl+C` 停止 Web 服务。

![Web 控制台追踪界面](./pictures/web_ui_trace_flame_graph.png)

指定监听地址与端口：

```bash
sudo actrailweb --addr <ADDR> --port <PORT>
```

仅指定 SQLite 文件进行离线只读浏览（四项参数均须提供）：

```bash
sudo actrailweb \
  --storage-path <STORAGE_PATH> \
  --addr <ADDR> \
  --port <PORT> \
  --request-read-timeout-ms <MS|disabled>
```

### 使用 CLI 查询与导出

除基础轨迹概览外，`actrailviewer` 支持按条件查询明细、查看资源指标及离线导出轨迹。

#### 查询明细

按类型筛选语义动作（`--kind` 可重复传入，例如 `llm.call`、`command.invocation`）：

```bash
sudo actrailviewer actions --trace-id <TRACE_ID> --kind <KIND>
```

查看底层事件：

```bash
sudo actrailviewer events --trace-id <TRACE_ID> --head <N>
```

查看网络事件：

```bash
sudo actrailviewer network --trace-id <TRACE_ID> --head <N>
```

#### 查看资源指标

查看主机 CPU 与内存采样：

```bash
sudo actrailviewer host-resources --limit <N>
```

查看单条轨迹的工作负载资源采样：

```bash
sudo actrailviewer workload-resources --trace-id <TRACE_ID> --limit <N>
```

#### 导出离线轨迹

导出为 JSON 关系图：

```bash
sudo actrailviewer export-json \
  --trace-id <TRACE_ID> \
  --output <OUTPUT_PATH>
```

导出为 OpenTelemetry OTLP JSON：

```bash
sudo actrailviewer export-otel \
  --trace-id <TRACE_ID> \
  --output <OUTPUT_PATH>
```

### 管理守护进程

以下命令默认读取 `/etc/actrail/actraild.conf`。使用自定义配置文件时，在命令中加入 `--config <PATH>`。`start`、`status` 与 `stop` 的命令用法同「快速上手」。

| 命令 | 行为 |
| --- | --- |
| `actraild start` | 后台启动，等待控制套接字与本地存储就绪后返回 |
| `actraild run` | 前台运行，便于观察输出或调试 |
| `actraild status` | 输出守护进程运行状态与 PID |
| `actraild restart` | 优雅收尾后重新加载配置并启动 |
| `actraild stop` | 停止接收新请求并等待轨迹与告警落盘后退出 |
| `actrailctl clean` | 删除配置指向的本地运行产物（需先停止守护进程） |

重启守护进程：

```bash
sudo actraild restart
```

前台运行守护进程：

```bash
sudo actraild run
```

在守护进程停止后清理本地运行产物：

```bash
sudo actrailctl clean
```

## 配置

AcTrail 默认使用 `/etc/actrail/actraild.conf`，以下介绍配置文件的生成方式与 23 项配置字段。

### 生成与修改配置文件

生成默认配置文件 `/etc/actrail/actraild.conf`：

```bash
sudo actrailctl init
```

**升级 AcTrail 后，需执行 `sudo actrailctl init -f` 重新生成配置文件。** 该命令会覆盖原配置。

生成的默认配置文件内容如下：

```toml
[control]
socket_path = "/run/actrail/control.sock"
pid_file = "/run/actrail/actraild.pid"
log_path = "/var/log/actrail/actraild.log"
diagnostic_log_level = "info"

[storage.sqlite]
path = "/var/lib/actrail/actrail.sqlite"
busy_timeout_ms = 5000

[web]
listen_addr = "127.0.0.1:18080"

[plugins.discovery]
directory = [
    "~/.actrail/plugins",
    "/usr/share/actrail/plugins",
]

[payload.tls]
redaction_policy = "disabled"
sync_event_socket_path = "/run/actrail/tls-sync.sock"

[payload.stdio]
redaction_policy = "disabled"

[payload.socket]
redaction_policy = "disabled"

[file_observation.collection.read]
observed = false
counts = false
bytes = false

[file_observation.collection.write]
observed = false
counts = false
bytes = false

[file_observation.bulk_read]
enabled = true

[file_observation.enumerate]
enabled = false

[resource_profiling.collection.workload.cgroup.v1.managed]
root_name = "actrail"

[resource_profiling.collection.workload.cgroup.v2.managed]
root = "/sys/fs/cgroup/actrail"

[resource_profiling.storage.database.sqlite]
path = "./actrail-resources.sqlite"
```

修改配置时可在 Web 控制台的**配置**页编辑并保存，或直接编辑 `/etc/actrail/actraild.conf`；修改后重启 `actraild` 与 `actrailweb` 生效。

### 配置项说明

| 配置项 | 默认值 | 可选值或格式 | 说明 |
| --- | --- | --- | --- |
| `control.socket_path` | `"/run/actrail/control.sock"` | 绝对路径 | 守护进程控制套接字路径 |
| `control.pid_file` | `"/run/actrail/actraild.pid"` | 绝对路径 | 后台守护进程 PID 文件路径 |
| `control.log_path` | `"/var/log/actrail/actraild.log"` | 绝对路径 | 守护进程日志文件路径 |
| `control.diagnostic_log_level` | `"info"` | `"off"`、`"info"`、`"debug"` | 诊断日志级别 |
| `storage.sqlite.path` | `"/var/lib/actrail/actrail.sqlite"` | 绝对路径 | 主轨迹 SQLite 数据库路径 |
| `storage.sqlite.busy_timeout_ms` | `5000` | 正整数（毫秒） | SQLite 锁等待超时时间 |
| `web.listen_addr` | `"127.0.0.1:18080"` | `<IP>:<PORT>`（IPv6 为 `[<IP>]:<PORT>`） | Web 控制台默认监听地址 |
| `plugins.discovery.directory` | `["~/.actrail/plugins", "/usr/share/actrail/plugins"]` | 绝对路径、`~` 或 `~/子路径` 的数组 | 按列表顺序发现插件。服务进程未设置 `HOME` 时使用列表中的绝对路径，非空列表须至少包含一个绝对路径。空数组关闭发现 |
| `payload.tls.redaction_policy` | `"disabled"` | `"disabled"`、`"authorization-header"` | TLS 载荷脱敏策略 |
| `payload.tls.sync_event_socket_path` | `"/run/actrail/tls-sync.sock"` | 绝对路径 | TLS 同步事件套接字路径 |
| `payload.stdio.redaction_policy` | `"disabled"` | `"disabled"`、`"authorization-header"` | 标准输入输出载荷脱敏策略 |
| `payload.socket.redaction_policy` | `"disabled"` | `"disabled"`、`"authorization-header"` | Socket 载荷脱敏策略 |
| `file_observation.collection.read.observed` | `false` | 布尔值 | 记录文件读取是否发生 |
| `file_observation.collection.read.counts` | `false` | 布尔值 | 统计文件读取次数 |
| `file_observation.collection.read.bytes` | `false` | 布尔值 | 统计实际读取的字节数 |
| `file_observation.collection.write.observed` | `false` | 布尔值 | 记录文件写入是否发生 |
| `file_observation.collection.write.counts` | `false` | 布尔值 | 统计文件写入次数 |
| `file_observation.collection.write.bytes` | `false` | 布尔值 | 统计实际写入的字节数 |
| `file_observation.bulk_read.enabled` | `true` | 布尔值 | 聚合已采集的批量文件读取 |
| `file_observation.enumerate.enabled` | `false` | 布尔值 | 聚合目录枚举 |
| `resource_profiling.collection.workload.cgroup.v1.managed.root_name` | `"actrail"` | 单个目录名，可含英文字母、数字、`_` 和 `-` | 各 cgroup v1 层级挂载点下的托管根目录名 |
| `resource_profiling.collection.workload.cgroup.v2.managed.root` | `"/sys/fs/cgroup/actrail"` | 除 `/` 外的绝对路径 | cgroup v2 托管根路径 |
| `resource_profiling.storage.database.sqlite.path` | `"./actrail-resources.sqlite"` | 绝对或相对文件路径 | 资源采样 SQLite 数据库路径，相对路径以配置文件所在目录为基准 |

## 插件管理

AcTrail 通过预装插件扩展实时导出、异常告警与动态策略能力，支持在 Web 控制台或命令行进行管理。

### 预装插件一览

系统在 `/usr/share/actrail/plugins/` 下预装了 9 个官方插件。插件初始处于未加载状态，按需通过 Web 控制台**插件**页或 `actraild plugin` 命令加载。

| 插件 ID | 用途 | 配置文件 |
| --- | --- | --- |
| `otel-http` | 实时将语义动作以 OTLP/HTTP 导出到外部 Collector | 必填 `otel-http.config.toml` |
| `otel-jsonl` | 实时将语义动作导出为本地 JSONL 文件或 JSON-RPC HTTP | 必填 `otel-jsonl.config.toml` |
| `actrail.activity-anomaly` | 检测模型请求与响应体积异常增长及 Agent 长耗时命令并告警 | 必填 `activity-anomaly.config.json` |
| `actrail.file-leakage` | 检测轨迹结束时残留于允许目录之外的文件写入并告警 | 必填 `file-leakage.config.json` |
| `tool-consecutive-failure-alert` | 检测同一工具连续失败达到阈值并告警 | 可选 TOML（内置默认阈值 3 次） |
| `actrail.tool-frequent-failure-alert` | 在时间窗内按工具统计失败次数或失败率并告警 | 可选 JSON（内置默认 60 秒内 3 次） |
| `wasm.file-policy-dynamic` | 运行时动态管理文件访问规则 | 必填 `file-policy-dynamic.config.json` |
| `wasm.command-policy-dynamic` | 运行时动态管理命令执行规则 | 必填 `command-policy-dynamic.config.json` |
| `wasm.network-policy-dynamic` | 运行时动态管理网络连接规则 | 必填 `network-policy-dynamic.config.json` |

加载异常检测插件 `actrail.activity-anomaly` 时须显式授予活动读取与告警写入权限，并按业务基线调整请求、响应体积与命令时长阈值，配置与加载细节见[启用 activity-anomaly](../../operations/plugins/activity_anomaly.md)。

### 在 Web 控制台配置插件

在 Web 控制台左侧导航选择**插件**，可查看全部已发现的插件、加载或卸载实例，并在右侧面板直接编辑插件运行配置（以 `otel-http` 为例）：

![Web 控制台插件配置界面](./pictures/web_ui_plugin_config.png)

### 运行时加载、检查与卸载

以下以 `otel-http` 插件为例说明命令行管理流程。加载前在 `/usr/share/actrail/plugins/otel-http/otel-http.config.toml` 中填写目标 Collector 地址，也可以在 Web 控制台的**插件**页直接编辑并更新插件配置。

加载 `otel-http` 插件实例：

```bash
sudo actraild plugin load \
  --manifest /usr/share/actrail/plugins/otel-http/otel-http.plugin.toml \
  --plugin-config /usr/share/actrail/plugins/otel-http/otel-http.config.toml \
  --instance <INSTANCE_ID>
```

需要守护进程重启后自动恢复该实例时，在 `plugin load` 命令中追加 `--persist`。

列出运行中的全部插件实例：

```bash
sudo actraild plugin list
```

查看该插件实例的状态与指标：

```bash
sudo actraild plugin status --instance <INSTANCE_ID>
```

卸载插件实例（若加载时使用了 `--persist`，卸载时同步追加 `--persist`）：

```bash
sudo actraild plugin unload --instance <INSTANCE_ID>
```

涉及多目录发现优先级、最小授权（`--grant`）范围、随守护进程自动启动的插件清单或插件包升级流程时，参阅[管理插件](../../operations/plugins/manage.md)。

## OTLP Trace 导出

AcTrail 支持通过标准 OpenTelemetry（OTLP）接口导出轨迹数据，覆盖实时 OTLP/HTTP 推送、实时 OTLP JSON 交付与离线 OTLP JSON 导出三种方式。

| 入口 | 输出 | 用途 |
| --- | --- | --- |
| `otel-http` | OTLP/HTTP Trace 请求（Protobuf 或 OTLP JSON） | 运行中将允许导出的语义动作转为 Span，分批推送至 Trace 接收端 |
| `otel-jsonl` | 本地 OTLP JSONL 文件（`exporter = "file"`）或经 HTTP(S) 发送的 JSON-RPC 2.0 请求（`exporter = "json_rpc_http"`） | 写入本地逐行记录（默认 `/var/lib/actrail/export/live-spans.otlp.jsonl`），或交付给 JSON-RPC 接收端 |
| `actrailviewer export-otel` | OTLP JSON 文件 | 按本地 Trace 编号导出轨迹快照，用于归档或离线导入 |

下文以 `otel-http` 为例介绍对接 OpenTelemetry Collector 与 Prometheus 的流程；若需使用 `otel-jsonl` 写入本地 JSONL 文件或对接 JSON-RPC 2.0 接收端（含覆写策略、失败隔离与重试幂等说明），参阅[启用 otel-jsonl](../../operations/plugins/otel_jsonl.md)。

### 对接 OpenTelemetry Collector 与 Prometheus

通过 OpenTelemetry Collector 接收 `otel-http` 推送的 Span，可同时将 Trace 写入文件并转换为指标供 Prometheus 查询，按以下五步完成对接。

本节以 AcTrail、Collector 和 Prometheus 在同一主机运行为例。开始前需满足：

- 已安装 OpenTelemetry Collector Contrib、Prometheus（含 `promtool`），并准备好 `otelcol-contrib` 和 `prometheus` 两个 systemd 服务。
- 已准备 `/etc/otelcol-contrib`、`/etc/prometheus` 配置目录，以及 `/var/lib/otelcol-contrib` 数据目录；Collector 服务的运行用户可以写入该数据目录。

#### 1. 配置 Collector

将以下 YAML 保存到 `/etc/otelcol-contrib/config.yaml`。Collector 将收到的 Span 写入文件，同时按动作类型计数，供 Prometheus 查询：

```yaml
extensions:
  health_check:
    endpoint: 127.0.0.1:13133
receivers:
  otlp:
    protocols:
      http:
        endpoint: 127.0.0.1:14318
connectors:
  spanmetrics:
    namespace: spanmetrics
    metrics_flush_interval: 5s
    histogram:
      unit: s
    dimensions:
      - name: actrail.trace.id
      - name: actrail.trace.display_name
      - name: actrail.action.kind
exporters:
  file/acceptance:
    path: /var/lib/otelcol-contrib/traces.jsonl
    format: json
    append: true
  prometheus:
    endpoint: 127.0.0.1:18889
    translation_strategy: UnderscoreEscapingWithSuffixes
service:
  extensions: [health_check]
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [file/acceptance, spanmetrics]
    metrics:
      receivers: [spanmetrics]
      exporters: [prometheus]
```

#### 2. 配置 Prometheus

将以下抓取配置保存到 `/etc/prometheus/prometheus.yml`，抓取任务 `otel-spanmetrics` 每 5 秒从 Collector 的 `18889` 端口读取动作计数：

```yaml
global:
  scrape_interval: 5s
  scrape_timeout: 4s
scrape_configs:
  - job_name: otel-spanmetrics
    static_configs:
      - targets: ['127.0.0.1:18889']
```

#### 3. 启动 Collector 与 Prometheus

检查两个配置文件，校验通过后重启服务：

```bash
sudo otelcol-contrib validate --config=/etc/otelcol-contrib/config.yaml && \
  sudo promtool check config /etc/prometheus/prometheus.yml && \
  sudo systemctl restart otelcol-contrib prometheus
```

在浏览器打开 `http://127.0.0.1:9090/targets`（如修改了 Prometheus 监听地址，替换为实际地址），`otel-spanmetrics` 显示 `UP` 表示 Prometheus 已正常抓取 Collector 提供的指标。

#### 4. 配置并启用 `otel-http`

在 Web 控制台的**插件**页加载 `otel-http`，打开该实例的**配置**面板并展开**配置**表单，按下表设置后点击**测试配置**，校验通过后点击**更新配置**。使用 CLI 时，编辑 `/usr/share/actrail/plugins/otel-http/otel-http.config.toml` 后按「运行时加载、检查与卸载」加载实例。

| 配置项 | Web 字段 | 默认值 | 设置方法 |
| --- | --- | --- | --- |
| `endpoint` | Endpoint | 占位 URL | 填写可访问的 Trace 接收地址，如上述 Collector 地址 `http://127.0.0.1:14318/v1/traces` 或 `https://<HOST>:<PORT>/v1/traces` |
| `allow_insecure` | Allow plaintext HTTP | `true` | 使用明文 `http://` 时设为 `true`；使用 `https://` 时设为 `false` |
| `encoding` | Encoding | `"protobuf"` | 按接收端支持的编码选择 `"protobuf"` 或 `"json"` |
| `compression` | Compression | `"none"` | 按接收端支持的请求体压缩方式选择 `"none"` 或 `"gzip"` |
| `attribute_mode` | Outbound action attributes | `"metadata-only"` | `metadata-only` 导出结构化元数据；`full` 导出守护进程已生成的属性 |
| `[action_kinds]` | Outbound action kinds | `default = false`，部分动作已启用 | 保持 `default = false`，逐项启用允许导出的动作类型 |

生产环境使用 HTTPS/mTLS、自定义请求头，或需要导出模型与工具正文、调整终态去重容量并排查丢弃指标时，参阅[启用 otel-http](../../operations/plugins/otel_http.md)。

#### 5. 在 Prometheus 中查询指标

使用以下 PromQL 按动作类型统计指定 Trace 的 Span 数量，将 `<TRACE_NAME>` 替换为运行时的 `--name`：

```promql
sum by (actrail_action_kind) (spanmetrics_calls_total{actrail_trace_display_name="<TRACE_NAME>"})
```

## 沙箱场景观测

AcTrail 支持在容器沙箱与 VM 沙箱中观测 Agent 的进程、命令、文件、网络与模型调用活动。启动 Agent 时指定唯一的 Trace 名称，便于后续查询对应行为及退出状态。

### 容器沙箱观测

以 Docker 为例，`actraild` 与本地存储位于宿主机，容器内通过 `actrailctl` 连接宿主机守护进程。

按[容器部署](../deploy_guide/container.md)进入容器内的 **root Bash**，沿用部署时传入的 `CONF`，检查启动条件与守护进程连接状态：

```bash
actrailctl --config "$CONF" probe --json
```

在容器内启动受观测 Agent（将 `<NAME>` 替换为本次 Trace 名称，`<AGENT_COMMAND>` 替换为容器内 Agent 启动命令及参数）：

```bash
export PATH="/opt/agent:$PATH"
cd /workspace
actrailctl --config "$CONF" launch --name <NAME> \
  --host-ebpf required --seccomp-notify disabled -- <AGENT_COMMAND>
```

执行任务后，在宿主机运行 `actrailviewer traces`，按名称找到该任务的轨迹编号。使用该编号查询明细，或在宿主机的 Web **追踪**页查看进程、命令、文件、网络与退出状态。

### VM 沙箱观测

以 Kata 虚机容器为例，Agent 运行在 Guest 内的工作负载容器中，`actraild` 与本地存储位于 Guest。

沿用[虚机容器部署](../deploy_guide/virtual_container.md)中已定义 `actrail_ctl` 的 **容器 actrail 用户终端**，将 `<NAME>` 与 `<AGENT_COMMAND>` 替换为本次 Trace 名称与 Agent 启动命令：

```bash
actrail_ctl launch --name <NAME> \
  --host-ebpf required --seccomp-notify disabled --exit-settle -- <AGENT_COMMAND>
```

查看观测数据时有两种方式：

- **Guest 本地查看**：在虚拟机存续期间，在 Guest 内使用 `actrailviewer` 查询本次轨迹（需先安装同版本程序及其运行库）。
- **宿主机汇总查看**：启用 `otel-http` 并配置 OTLP/HTTP 端点后，Guest 内的 Trace 可经 CNI 网络或 VSOCK 通道外送至宿主机 Collector，随后在宿主机 Collector 输出或下游观测系统中按 Trace 名称核对行为与退出记录。

## 命令参考

以下按四个命令行工具汇总全局选项与子命令。

### `actraild`

全局选项：`--config <PATH>`（默认 `/etc/actrail/actraild.conf`）、`-h, --help`；顶层选项：`-V, --version`。

| 子命令 | 用法 | 说明 |
| --- | --- | --- |
| `start` | `actraild start` | 后台启动守护进程 |
| `run` | `actraild run` | 前台运行守护进程 |
| `stop` | `actraild stop` | 停止后台守护进程并等待落盘 |
| `restart` | `actraild restart` | 重启后台守护进程 |
| `status` | `actraild status` | 查看守护进程运行状态 |
| `plugin load` | `actraild plugin load --manifest <PATH> --instance <ID> [--plugin-config <PATH>] [--grant <GRANT>]... [--persist]` | 加载插件实例，可逐项授予清单要求的主机能力 |
| `plugin unload` | `actraild plugin unload --instance <ID> [--persist]` | 卸载插件实例 |
| `plugin list` | `actraild plugin list` | 列出运行中的插件实例 |
| `plugin status` | `actraild plugin status --instance <ID>` | 查看单个插件实例状态 |
| `plugin cmd` | `actraild plugin cmd --instance <ID> -- <ARGS...>` | 向插件实例发送管理命令 |

### `actrailctl`

全局选项：`--config <PATH>`（默认 `/etc/actrail/actraild.conf`）、`--socket-path <PATH>`、`--request-id <ID>`、`-h, --help`。

`init` 的 `--mode` 接受 `complete`（别名 `c`）与 `profile`（别名 `p`）；目标配置文件已存在时，传入 `--mode` 或 `--patch` 须同时指定 `--force`。`launch` 和 `probe` 的 `--host-ebpf`、`--seccomp-notify` 接受 `auto`、`required`、`disabled`。

| 子命令 | 用法与主要选项 | 说明 |
| --- | --- | --- |
| `init` | `actrailctl init [--output <PATH>] [-f\|--force] [--mode <MODE>] [--patch <PATH>]...` | 生成默认配置文件（`--output` 与 `--config` 互斥；`--mode profile` 与 `--patch` 可叠加额外配置节） |
| `launch` | `actrailctl launch [--name <NAME>] [--tag <TAG>]... [--host-ebpf <POLICY>] [--seccomp-notify <POLICY>] [--exit-settle] [--exit-settle-deadline-ms <MS>] -- <COMMAND>...` | 启动受观测子进程，分隔符后的命令和参数原样传给子进程 |
| `list-traces` | `actrailctl list-traces [--trace-id <ID> \| --root-pid <PID> \| --name <NAME> \| --tag-selector <TAG>]` | 列出守护进程当前管理的轨迹 |
| `doctor` | `actrailctl doctor` | 检查控制面与本地存储就绪状态 |
| `probe` | `actrailctl probe [--json \| --suggest-config] [--skip-daemon] [--host-ebpf <POLICY>] [--seccomp-notify <POLICY>]` | 检查本地启动条件和守护进程状态（`--suggest-config` 输出建议配置） |
| `clean` | `actrailctl clean` | 清理配置指向的本地运行产物（需先停止守护进程） |

### `actrailviewer`

全局选项：`--config <PATH>`（默认 `/etc/actrail/actraild.conf`）、`--storage-path <PATH>`、`--storage-config <PATH>`（与 `--storage-path` 互斥）、`--output-format <table|json>`（默认 `table`）、`-h, --help`。不带子命令时默认执行 `summary`。

| 子命令 | 主要选项 | 说明 |
| --- | --- | --- |
| `traces` | `[--head <N> \| --tail <N>]` | 列出存储中的轨迹 |
| `summary` | `[--trace-id <ID>]` | 显示轨迹摘要 |
| `processes` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | 列出轨迹中的进程成员 |
| `actions` | `[--trace-id <ID>] [--head <N> \| --tail <N>] [--kind <KIND>]...` | 列出语义动作 |
| `events` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | 列出底层事件 |
| `network` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | 列出网络事件 |
| `payloads` | `[--trace-id <ID>] [--head <N> \| --tail <N>] [--direction outbound\|inbound]` | 列出载荷分段摘要 |
| `payload` | `[--trace-id <ID>] --segment-id <ID> [--format text\|hex]` | 读取单条载荷内容 |
| `diagnostics` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | 列出轨迹诊断记录 |
| `tls-flow` | `[--trace-id <ID>]` | 查看 TLS 流控诊断 |
| `host-resources` | `[--boot-id <ID>] [--since <SEC>] [--until <SEC>] [--limit <N>]` | 查询主机资源采样 |
| `workload-resources` | `[--trace-id <ID>] [--limit <N>]` | 查询工作负载资源采样 |
| `export-json` | `[--trace-id <ID>] [--output <PATH>]` | 导出为 JSON 关系图 |
| `export-otel` | `[--trace-id <ID>] [--output <PATH>]` | 导出为 OTLP JSON |

### `actrailweb`

| 用法 | 说明 |
| --- | --- |
| `actrailweb [--config <PATH>] [--storage-path <PATH>] [--addr <ADDR>] [--port <PORT>] [--request-read-timeout-ms <MS\|disabled>]` | 读取配置文件启动 Web 控制台；默认配置文件 `/etc/actrail/actraild.conf`，默认监听 `127.0.0.1:18080`；提供 `--config` 时可单独用 `--storage-path` 覆盖存储路径 |
| `actrailweb --storage-path <PATH> --addr <ADDR> --port <PORT> --request-read-timeout-ms <MS\|disabled>` | 无配置文件的纯存储只读模式，四项参数均须提供 |
| `actrailweb -h \| --help` | 查看 Web 启动选项 |

## 环境诊断与常见问题

遇到运行异常时，先用诊断命令定位原因，再按常见问题表排查。

### 诊断命令

检查运行环境与守护进程状态：

```bash
sudo actrailctl probe
```

守护进程尚未启动时，仅检查本地运行环境：

```bash
sudo actrailctl probe --skip-daemon
```

排查一次模型调用时，通过 `actrailctl launch` 启动已配置模型和认证的 Agent，完成一次真实请求并记下轨迹编号。用该编号查看采集诊断和已记录的 TLS 流控异常。

```bash
sudo actrailviewer diagnostics --trace-id <TRACE_ID>
sudo actrailviewer tls-flow --trace-id <TRACE_ID>
```

### 常见问题

| 现象 | 常见原因 | 处理方式 |
| --- | --- | --- |
| 执行命令报 `Permission denied` | 未使用提权身份执行 | 使用 `sudo` 执行命令 |
| `sudo actraild start` 失败或超时 | 端口或套接字冲突、配置文件有无效值或运行环境未就绪 | 查看 `/var/log/actrail/actraild.log`，并执行 `sudo actrailctl probe --skip-daemon` 排查 |
| 轨迹中缺少进程、载荷或 `llm.call`、`llm.request` 动作 | 目标进程未执行预期请求、TLS 采集失败或数据保留策略限制 | 对同一轨迹依次查询 `processes`、`payloads` 和 `actions`，再用 `diagnostics` 与 `tls-flow` 查看采集端记录的异常 |
| 插件未被发现、加载报授权不匹配或运行无输出 | 目录优先级遮蔽、缺少或多余 `--grant`、配置未重新加载或下游交付异常 | 核对 `*.plugin.toml` 中 `[host].capabilities` 与传入的 `--grant`，完整排查步骤见[插件故障排查](../../operations/troubleshooting/plugins.md) |
| 需要清空本地历史轨迹与运行文件 | 本地测试后需要重置数据 | 先执行 `sudo actraild stop`，再执行 `sudo actrailctl clean` |
