# Agent 行为模型

> 本文说明如何启用基于有限状态自动机的 Agent 行为模型、查看构建状态，以及通过 Web 和 `actrailviewer` 使用和解读结果。

`[behavior_analysis]` 是可选功能，默认关闭。关闭时 daemon 不启动后台构建线程、不创建模型数据库，Web 的 Stats → Agent Overview 也不显示行为模型卡片；采集和 recording 热路径不受影响。

开启后，`actraild` 在后台读取终态 trace 的语义 action，构建直接跟随自动机，并写入独立的 SQLite 模型库。模型构建使用单独的只读 storage 连接；Web 只读该模型库，不参与写入。

## 启用

在 daemon operator 配置（默认 `/etc/actrail/actraild.conf`）中设置：

```toml
[behavior_analysis]
enabled = true
granularity = "command"
```

步长固定为 `tool-call`：每个 LLM/MCP 工具调用或命令调用意图计为一步，`unit` 配置已移除。旧配置中的 `unit = "tool-call"` 仍会被接受并忽略；其他值会在启动时报错，需要删除该字段。

旧配置中的 `[fsm]` 仍可作为兼容别名解析；新配置应使用 `[behavior_analysis]`。

修改后重启 daemon：

```bash
sudo actraild restart
```

常用字段：

| 字段 | 默认值 | 含义 |
| --- | --- | --- |
| `enabled` | `false` | 启用后台构建、控制面重建和 Web 卡片 |
| `db_path` | `/var/lib/actrail/analysis/fsm.sqlite` | 模型、构建状态和活动模型指针 |
| `granularity` | `tool` | 符号粒度：`category`、`kind`、`tool`、`command` |
| `filter_rare` | `true` | 丢弃只出现一次的转移（仅当它不是唯一后继） |
| `exclude_kinds` | `[]` | 排除的 kind、符号或类别 glob，例如 `cmd:git` |
| `trace_names` | `[]` | 只使用这些 display name 的 trace；空表示全部 |
| `include_active_traces` | `false` | 是否纳入未终态 trace |
| `rebuild_policy` | `on-change` | `on-change` 复用未变化模型；`always` 每次启动重建 |

完整字段、取值和默认值见 [daemon 配置参考](../reference/configuration/daemon.md)。

### 粒度选择

`granularity` 决定 action 如何变成状态符号。步长固定为 `tool-call` 时，只有 LLM tool call、MCP tool call 和 command invocation 三种意图进入序列，因此实际差异集中在这些类型上：

| 值 | 符号 | 示例 |
| --- | --- | --- |
| `category` | 语义 action 的宽泛类别 | `tool`、`command` |
| `kind` | 精确的语义 action 类型 | `llm.tool_call`、`mcp.tool_call`、`command.invocation` |
| `tool` | 工具名，或 shell 命令的类别 | `tool:bash`、`mcp:read_file`、`cmd:vcs` |
| `command` | shell 命令的第一个 token | `cmd:git`、`cmd:node` |

`category` 不是 `vcs`/`package`/`build` 这样的命令类别；命令类别出现在 `tool` 粒度的 `cmd:*` 符号中。需要区分具体可执行文件时使用 `command`。

### 构建与复用

daemon 启动时先做一次只读元数据扫描（不读取 semantic action），计算源签名：trace 数量、trace ID 集合哈希、终态元数据哈希、配置哈希和 extractor 版本。

- `rebuild_policy = "on-change"` 且签名与活动模型一致：复用现有模型，状态写为 `ready/reused`。
- 签名变化或 `rebuild_policy = "always"`：在后台线程重建；模型写入使用独立事务并原子切换 `active_model_id`。
- Web 卡片的 **Rebuild model** 按钮通过 control socket 触发重建，要求与插件管理相同的控制面权限（host root 对端）。

构建状态可以通过 Web 卡片或本地 API 查看：

```bash
curl -fsS http://127.0.0.1:18080/api/stats/fsm/overview \
  | jq '{enabled, state, reused, source, model, rebuild}'
```

`state` 为 `missing`、`building`、`ready` 或 `error`；`source.trace_count` 是本次签名使用的 trace 数。

## Web

Web 必须读取与 daemon 相同的配置，才能使用同一模型库和控制面。以默认配置启动：

```bash
actrailweb --config /etc/actrail/actraild.conf
```

打开 **Stats → Agent Overview**，页面底部显示 **Agent behavior model** 卡片：

- **Behavior signals**：cycle rate、Predictability/CE（mean 与 p90）、Peak surprise、High-surprise rate、Self-loop rate。
- **Behavior automaton**：标题行显示 Granularity、States、Transitions 和 Corpus fitness；图中节点为状态，箭头为转移，边上标注转移概率。
- 点击节点可查看访问次数和出边；右侧 `?` 提供该状态的说明。自环节点带 `↻` 标记。
- 只有稀有转移、没有存活边的状态不会画在图中；States 计数仍按模型状态数（`init` + 活动标签数）显示。

如果 `actrailweb` 以 `--fsm-db` 单独启动而没有 operator 配置，重建按钮不可用，因为 Web 不知道 control socket 地址。

## 命令行

`actrailviewer fsm` 提供离线训练、查看和回放命令：

| 命令 | 用途 |
| --- | --- |
| `train` | 从 storage 读取 trace 并写入模型库 |
| `show` | 显示活动模型的 alphabet、转移、rare 丢弃项和监控阈值 |
| `report` | 输出每个 trace 的 steps、fitness、cycle rate、CE、peak surprise 等信号 |
| `monitor` | 按运行时规则回放单条 trace |
| `predict` | 给定符号前缀，输出概率最高的后续活动 |

示例：

```bash
# 查看 daemon 当前活动模型
sudo actrailviewer fsm show --config /etc/actrail/actraild.conf

# 每个 trace 的行为信号
sudo actrailviewer fsm report --config /etc/actrail/actraild.conf --limit 20

# 回放一条 trace
sudo actrailviewer fsm monitor --config /etc/actrail/actraild.conf --trace-id 38

# 预测前缀之后的活动
actrailviewer fsm predict \
  --config /etc/actrail/actraild.conf \
  --prefix "cmd:git,cmd:node" \
  --top-k 5

# 用独立模型库做离线实验，避免覆盖活动模型
actrailviewer fsm train \
  --config /etc/actrail/actraild.conf \
  --fsm-db /tmp/fsm-experiment.sqlite \
  --granularity command
```

所有命令都接受 `--config`、`--fsm-db`、`--storage-path`、`--storage-config` 和 `--output-format table|json`。`predict --prefix` 使用逗号分隔符号；符号格式取决于 `granularity`，例如 `command` 为 `cmd:git`，`tool` 为 `tool:bash`。

## 指标解读

| 指标 | 含义 |
| --- | --- |
| Steps | 参与建模的 tool-call 意图数 |
| Corpus fitness | trace 在遇到未见转移前可回放的平均比例；`1.0` 表示全部熟悉 |
| Cycle rate | 重新访问已出现状态的步数比例；UI 显示 mean 与 p90 百分比 |
| Self-loop rate | 相邻相同活动（`a → a`）的比例；UI 显示百分比 |
| Predictability / CE | 每步平均惊讶度，单位 bit；越低表示下一步越符合模型预期 |
| Peak surprise | 语料中最大的单步惊讶度，单位 bit |
| High-surprise rate | 惊讶度达到监控阈值（默认 6 bit）的步数比例 |

Bit 是 `-log₂P(下一步 | 当前状态)`：1 bit 对应 50%，6 bit 约 1.6%，10 bit 约 0.1%。Peak surprise 是最大值，容易被单个罕见转移或平滑参数放大，应结合 mean/p90 CE 和 High-surprise rate 一起看。

低 CE 不一定代表行为质量高：大量重复的内部命令也会让模型显得“可预测”。高 cycle rate/self-loop rate 同样可能来自运行时内部命令，而不是 Agent 的决策循环。判断异常前先确认图里的主要转移是否来自 Agent 自身行为。

## 注意事项

- 默认只使用终态 trace；需要纳入运行中的 trace 时设置 `include_active_traces = true`。
- `command` 粒度会把 shell 命令的第一个 token 作为符号，可能包含 Agent 运行时内部的辅助命令（例如快照、PATH 探测）。用 `exclude_kinds` 或 `trace_names` 过滤后再解读 cycle/self-loop 指标。
- `filter_rare` 会删除只出现一次的转移。对应符号仍保留在 alphabet 中，但没有存活边的状态不会显示在图上。
- 模型默认混合所有 trace display name。只分析某一类 Agent 时用 `trace_names` 限定语料。
- 源签名未变化时不会自动重建；需要强制刷新时点击 **Rebuild model**，或临时使用 `rebuild_policy = "always"` 后重启。
- 模型库独立于主存储；备份或清理时不要删除 `/var/lib/actrail/analysis/fsm.sqlite`，除非准备重新构建。

## 排错

| 现象 | 检查 |
| --- | --- |
| Web 不显示行为模型卡片 | `enabled` 是否为 `true`；Web 是否读取同一份 operator 配置 |
| 一直处于 `building` | daemon 日志中的构建进度；storage 是否可读；trace 数量和模型库路径权限 |
| **Rebuild model** 按钮不可用 | Web 是否以 `--fsm-db` 启动且没有 control socket；daemon 控制面是否可用 |
| 重启后模型仍是旧的 | `rebuild_policy = "on-change"` 且源签名未变；使用按钮或 `always` 强制重建 |
| 图为空或状态很少 | 是否有终态 trace 和 action summary；`granularity`、`include_kinds`、`exclude_kinds` 是否过滤过度 |
| 某个节点异常突出 | 检查该节点的出边和命令标题，可能是运行时内部命令；增加排除规则或限定 `trace_names` |
| `fsm show` 找不到模型 | 功能未启用或模型尚未构建；先启动 daemon 或运行 `fsm train` |

实现与算法说明见 [fsm_monitor](../../../crates/core/fsm_monitor/README.md)。
