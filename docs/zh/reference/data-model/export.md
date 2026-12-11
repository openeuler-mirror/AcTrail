# 导出 action 模型

> 本文说明语义 action 的完成边界、持久化和异步导出行为。

AcTrail 异步导出已经完成的语义事实。导出失败不能阻塞观测、治理或主存储写入。

## Action 类型

| Action | 完成边界 | 持久化与导出行为 |
| --- | --- | --- |
| `process.exec` | 一次 exec 尝试完成，包含成功或失败 | 持久化一个语义事实，并提交一次在线导出 |
| `command.invocation` | 成功 exec 进入新的命令上下文 | 持久化一个语义事实，并提交一次在线导出；失败 exec 保留原命令上下文 |
| `llm.request` | 一次完成且已保留的 LLM request | 持久化一个语义事实，并提交一次在线导出 |
| `agent.identity` | 首次确认 Agent identity | 只导出一次；后续 request 不刷新它 |
| `process.exit` | Process 终止 | 持久化退出动作及原始事件引用，按配置提交一次在线导出 |
| `agent.exit` | Agent 终止 | 持久化退出动作、原始事件与 Agent 身份引用，按配置提交一次在线导出 |
| `file.read` | File lifecycle close 或其他显式 terminal boundary | 每个 read direction 产生一个有界 aggregate |
| `file.write` | File lifecycle close 或其他显式 terminal boundary | 每个 write direction 产生一个有界 aggregate |

持久化与异步导出是相互独立的 best-effort 结果，即系统会尝试完成两者，但两者之间不保证原子性或顺序。Queue 满时丢弃新的 export record，不替换较早的 queued record；失败必须产生结构化 diagnostic 和 counter。

失败 `process.exec` 可通过 `command.contains_process_exec` 归属当时已观测、且起始时间不晚于失败尝试的同进程命令。无法证明归属时保留独立失败事实，不使用祖先当前命令推定继承关系，不等待未来命令回填；原始返回值、参数与证据继续可查询。

## File I/O 聚合

同一 open/close lifecycle 内，read 与 write direction 分别聚合。有界 summary 包含 open、first I/O、last I/O、close、total bytes、operation count 和 error count；任一 I/O 失败都会使 terminal status 成为 error。

Close 是正常边界。Process exit、trace finalization、graceful shutdown 和 file descriptor replacement 可以把现有 state 作为 partial 结束，但不能伪造 close evidence。Capacity eviction 不是 lifecycle boundary，不能据此生成 partial action。

规范性行为见 [语义 action delivery](../../specifications/export/action_delivery.md) 和 [File I/O terminal action](../../specifications/export/file_io_terminal_actions.md)。
