状态标记：`[ ]` 待实现，`[/]` 修改中，`[x]` 已完成，`[-]` 待删除或迁移。

```text
./ # AcTrail 观测、治理与开发工具
├── [x] Cargo.toml # Rust 工作空间成员、共享依赖和构建选项
├── [x] crates/ # 应用、领域运行时、契约与平台适配
├── [/] integrations/ # 集成源码；按目标环境可用性编译为动态库
│   └── [/] checkpoint/ # checkpoint 集成
│       ├── [x] filesystem/ # 文件系统快照集成
│       │   ├── [x] btrfs/ # 编译生成 libactrail_ckpt_fs_btrfs.so
│       │   └── [x] agentns/ # 编译生成 libactrail_ckpt_fs_agentns.so
│       └── [x] context/ # Agent 上下文快照集成
│           └── [x] xiaoo/ # 编译生成 libactrail_ckpt_cxt_xiaoo.so
├── [x] scripts/ # 性能测量和开发辅助工具
│   └── [x] bench/ # 按整体运行和采集链路组织性能测量
├── [x] tests/ # 按测试范围组织验证代码
│   ├── [x] unit/ # 按原模块路径组织 Rust 和前端单元测试
│   ├── [x] integration/ # 插件、存储、checkpoint 和工具集成测试
│   └── [x] e2e/ # 真实 Agent、部署和用户操作的端到端验证；公共步骤栈用 ... 显示层级，终端按列宽省略进度中间内容，日志保留完整步骤；仅步骤对象报告进度，Runtime 停机接入当前步骤栈，退出显示状态及 min/s/ms 耗时
├── [x] deploy/ # 各部署模式的运行资源与启动配置
└── [x] examples/ # 接入和使用示例
```
