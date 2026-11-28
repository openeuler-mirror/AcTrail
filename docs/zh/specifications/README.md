# 规范

> 本文说明 AcTrail contract 的必需行为、负责人、范围和实现状态。

每份规范先声明状态、负责人和范围，再定义实现必须满足的行为与约束。

- 观测：[沙箱观测](observation/sandbox_observation.md)、[MCP stdio](observation/mcp_stdio.md)、[流式解析器](observation/streaming_parser.md)和[探针检测器](observation/probe_detector.md)
- 身份：[launch trace 注册](identity/launch_trace_registration.md)
- 执行隔离：[运行时生命周期](isolation/runtime_lifecycle.md)和[告警交付](isolation/alert_delivery.md)
- 导出：[动作交付](export/action_delivery.md)和[File I/O 终态动作](export/file_io_terminal_actions.md)
- [插件](plugins/)
- Checkpoint：[保存与恢复](checkpoint/save_and_restore.md)
