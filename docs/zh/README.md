# AcTrail 文档

AcTrail 观测并治理 AI Agent 的真实活动，提供行为证据、语义视图、资源指标和安全控制。

首次使用见下表的“快速开始”，系统设计见“架构设计”。

| 文档 | 内容 |
| --- | --- |
| [Agent 观测对比](comparison/agent_observation.md) | 日志、SDK tracing、代理、系统观测与 Langfuse 能力表 |
| [Agent 治理对比](comparison/agent_governance.md) | Docker＋iptables、Landlock、nsjail、bubblewrap 与 BPF LSM 策略能力表 |
| [快速开始](getting-started/quickstart.md) | 启动 daemon、运行 Agent、查询观测结果 |
| [使用介绍](guide/user_guide/user_guide.md) | AcTrail 日常使用手册，覆盖核心命令、默认配置、插件、OTLP 导出、沙箱与诊断 |
| [扩展功能使用介绍](guide/user_guide/extended_features.md) | 集群聚合、隔离沙箱观测、告警外发、动态灰名单裁决、快照回滚与独立 TLS 诊断 |
| [快照与回滚接入](operations/checkpoint.md) | 配置、启动与回滚操作，支持 Btrfs、AgentNS 和 Xiaoo 后端 |
| [能力概览](concepts/capabilities.md)与[采集清单](concepts/collection_observation_checklist.md) | 安全调查能力、证据来源与输出 |
| [运行模型](concepts/runtime_model.md)与[安全模型](concepts/security_model.md) | trace、数据、身份与权限边界 |
| [架构设计](architecture/README.md) | 总体设计、静态结构、动态流程及组件专题 |
| [架构图](architecture/c4_graphs.md)与[运行时序](architecture/sequence_graphs.md) | 系统上下文、进程、部署与跨组件交互 |
| [代码布局](architecture/code_layout.md)与[可折叠页面](architecture/code_layout.html) | 工程代码目录、文件和主要定义的职责与状态 |
| [文档布局](architecture/doc_layout.md) | 文档目录、文件及用途 |
| [配置布局](architecture/config_layout.md) | 配置项的完整路径、类型、默认值、必填条件与所属模块 |
| [运维指南](operations/README.md) | 部署、运行、插件接入和故障排查 |
| [参考资料](reference/README.md) | 平台、配置字段、数据模型、协议和插件 API |
| [行为规范](specifications/README.md) | 实现与评审必须满足的行为 |
