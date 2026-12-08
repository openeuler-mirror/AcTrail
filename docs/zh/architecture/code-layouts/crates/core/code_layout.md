状态标记：`[ ]` 待实现，`[/]` 修改中，`[x]` 已完成，`[-]` 待删除或迁移。

```text
[x] crates/core/ # 领域状态与运行协调；应用组合具体采集器、存储和传输端口。
├── [x] config/ # 组合 operator 配置，生成默认文档并校验采集能力及模块配置。
├── [x] config_export_filter/ # 选择初始化与 Web 编辑使用的配置字段，控制发布版公开的子命令和命名选项。
│   ├── [x] Cargo.toml # 声明 clap、serde 和保留键顺序的 TOML 依赖。
│   ├── [x] whitelist.toml # 定义发布版开关、各程序的 CLI 清单和 daemon 配置字段清单。
│   ├── [x] build.rs # 构建时校验内嵌策略的结构和受管程序名。
│   └── [x] src/ # 策略校验、CLI 子命令和选项筛选、选定配置字段的查询与投影。
│       ├── [x] lib.rs # 导出配置字段筛选和 CLI 注册、解析接口。
│       ├── [x] policy.rs # 读取编译内嵌的策略并在进程内共享。
│       ├── [x] cli.rs # 默认按 clap 原生定义解析参数，发布版使用 CLI 白名单。
│       ├── [x] cli_selection.rs # 校验 CliCommands 注册的子命令组，按发布版清单选取命令。
│       ├── [x] cli_options.rs # 在发布版按声明位置选取命名选项，校验必填选项和参数组。
│       └── [x] filter.rs # 数组整体选择，按输入文档顺序投影叶子字段。
│           └── [x] struct ConfigExportFilter # 保存经所属模块模板校验的白名单路径集合。
│               ├── [x] for_web # 按 actraild.config 选择 Web 可读写的字段。
│               ├── [x] project_defaults # 校验全部白名单路径后按 default.enabled 返回完整模板或白名单字段。
│               ├── [x] project # 按文档顺序复制白名单字段及其父表。
│               ├── [x] paths # 按路径顺序迭代选定字段，供调用方构建编辑字段目录。
│               └── [x] allows # 查询字段是否属于当前选定集合。
├── [x] model/ # 定义跨采集、语义、控制和存储边界传递的领域值。
│   └── [x] src/ # 身份、trace、事件、能力、载荷与诊断模型。
├── [x] process_identity/ # 将不同 PID 坐标收敛到稳定身份；身份解析不拥有 trace membership。
│   └── [x] src/ # 来源端口、身份分配及索引维护。
│       ├── [x] lib.rs # 导出身份读取、号段分配、登记和进程树观察能力。
│       ├── [x] service.rs # 构造并持有唯一身份管理器、读取来源、快照来源和长期号段分配入口。
│       │   └── [x] struct ProcessService # 为接入、实时事件和治理提供相同的进程状态及完整登记操作。
│       ├── [x] access.rs # 定义注册身份的查询、代际核验和更新能力。
│       │   ├── [x] trait ProcessIdentityLookup # 查询记录、观察匹配和活跃宿主 PID 索引。
│       │   └── [x] trait ProcessIdentityAccess # 登记身份并处理退出，号段补充由服务完成。
│       ├── [x] contract.rs # 定义身份、任务所属进程和启动代际读取，以及存活检查端口。
│       │   ├── [x] trait ProcessIdentityReader # 根据可见 PID 返回身份观测或明确的读取错误。
│       │   └── [x] trait ProcessLiveness # 确认已知坐标对应进程是否消失或代际被替换。
│       ├── [x] registration.rs # 登记进程观察，号段耗尽后补充分配并继续登记。
│       ├── [x] target.rs # 定义 namespace 目标选择和 launch 描述符校验承诺。
│       │   ├── [x] struct ProcessSelector # 使用 PID namespace 和其中可见的 PID 定位进程。
│       │   └── [x] trait ProcessTargetResolver # 解析目标、读取容器身份，并检查借用的pidfd是否指向该目标。
│       ├── [x] targets/ # 完整目标观察契约。
│       │   └── [x] observation.rs # ProcessTargetObserver通过可选launch pidfd定点核验根目标，再登记进程树并返回容器元数据和身份事实。
│       ├── [x] tree.rs # 扫描进程树，登记根和父子身份，汇总本次观察涉及的完整记录。
│       │   ├── [x] ObservedProcessTree # 使用进程树契约返回身份、父子关系、工作目录及本次完整进程记录。
│       │   └── [x] observe_tree # 使用唯一身份管理器整理观察结果，保留扫描期间已登记的事实。
│       └── [x] manager.rs # 维护身份记录及精确坐标索引，处理 alias 补充和活跃 PID 复用。
│           ├── [x] struct ProcessIdentityManager # 拥有身份分配区间、记录、代际索引和活跃 PID 索引。
│           │   ├── [x] resolve_or_create # 查找唯一候选，分配或补充身份，并返回被替换的活跃映射。
│           │   ├── [x] install_reserved_block # 在当前区间耗尽后接入连续预留的 ID 区间。
│           │   └── [x] mark_exited # 移除活跃坐标映射并保留可供历史关联的身份记录。
│           ├── [x] struct ProcessResolution # 返回身份、是否创建或补充及被置换的活跃身份。
│           └── [x] enum ProcessIdentityError # 区分 ID 耗尽、多个候选和 observer 坐标冲突。
├── [x] trace_runtime/ # 管理运行中的 trace、进程归属与生命周期，通过仓储端口提交接入记录。
│   └── [x] src/ # 生命周期注册表、membership 索引与采集能力协商。
│       ├── [x] lib.rs # 导出 TraceRuntime 及各运行时协作模块。
│       ├── [x] contracts/ # 定义接入请求、结果和原子持久化能力。
│       │   ├── [x] mod.rs # 导出公开接入契约。
│       │   └── [x] admission.rs # 接入开始与完成请求、记录集合、结果和仓储端口。
│       ├── [x] admission.rs # 创建含初始成员的Starting条目；提交成功后发布Active状态，提交失败标为Failed。
│       ├── [x] entry.rs # 私有构造Trace元数据、随机令牌与根成员。
│       ├── [x] registry.rs # 拥有活跃 trace，公开元数据、计划能力和可采集身份查询，并依据成员状态推进生命周期。
│       │   ├── [x] struct TraceRuntime # 持有 trace ID 分配器、collector 描述和 TraceEntry 注册表。
│       │   │   ├── [x] create_starting_trace # 创建 trace、根 membership、告警令牌和导出 trace 身份。
│       │   │   ├── [x] activate_trace # 将已准入 trace 及其初始 membership 转为活跃状态。
│       │   │   ├── [x] insert_observed_child # 登记已发生的 fork 关系，不因后续传播开关变化拒绝历史事实。
│       │   │   ├── [x] track_remove_root # 关闭根进程采集及传播，依据剩余成员推进收尾。
│       │   │   └── [x] complete_after_resource_barrier # 在资源控制完成后结束 draining trace，开放成员使健康状态降级。
│       │   ├── [x] struct TraceEntry # 聚合 TraceRecord、固定 profile、sensor plan、membership 与 owner。
│       │   └── [x] struct TraceOwnerPrincipal # 记录准入主体 UID、PID namespace 和 mount namespace。
│       ├── [x] membership.rs # 按稳定 ProcessIdentity 查找和维护 trace 内进程归属。
│       │   └── [x] struct MembershipIndex # 保存根与后代 membership，提供活跃采集成员判定。
│       ├── [x] sensor_plan.rs # 将 profile 能力分配给支持它们的 collector，并按原请求顺序和模式提供绑定请求。
│       │   ├── [x] struct SensorPlan # 保存 profile 名称、collector 能力分配及未绑定的可选能力。
│       │   └── [x] struct NegotiationFailure # 说明无法满足的能力与失败原因，交准入方处理。
│       ├── [x] state_machine.rs # 校验 trace 状态迁移，分别维护生命周期和健康状态。
│       │   └── [x] struct StateTransitionError # 返回非法迁移的原状态和目标状态。
│       └── [x] commands.rs # 接收创建 trace 与移除根进程的领域请求。
│           ├── [x] struct TrackTraceRequest # 携带根身份、profile 快照、标签及初始环境事实。
│           └── [x] struct RootRemovalRequest # 指定待停止传播的 trace 及发生时间。
├── [x] attach_runtime/ # 编排完整接入：目标校验、采集准备、进程观察、Trace创建、绑定、持久化和失败收尾。
│   └── [x] src/ # 完整接入操作与组件协作步骤。
│       ├── [x] lib.rs # 导出 AttachRuntime 及公开接入契约。
│       ├── [x] contracts/ # 完整接入的公开请求、等待操作、结果和组件构造端口。
│       │   ├── [x] mod.rs # 导出完整接入契约，内部计划与阶段数据仅在crate内可见。
│       │   ├── [x] admission.rs # 定义接入模式、已授权的profile快照、采集计划和明确的失败阶段。
│       │   ├── [x] completion.rs # 定义构造时的组件借用、原子提交和失败状态持久化端口，以及内部完成阶段输入。
│       │   ├── [x] initialization.rs # 内部已规划请求和Starting阶段事实，不向调用方暴露阶段编排。
│       │   └── [x] operation.rs # 定义完整请求、opaque等待操作、完成报告及保留类型的进程错误。
│       │       ├── [x] struct AttachmentOperation # 独立拥有本次计划、pidfd和采集准备，不持有长期组件借用。
│       │       └── [x] enum AttachmentProgress # 返回等待操作或已完成的接入结果。
│       ├── [x] runtime.rs # 构造时借用唯一组件实例，内部校验接入模式和协商采集能力。
│       ├── [x] operation.rs # begin/advance统一推进准备、观察、Trace创建和完成操作；TLS准备复用pidfd核验结果，准备文件保活至绑定返回。
│       ├── [x] completion.rs # 安排资源准入、Collector绑定、Trace原子提交和资源激活；失败时协调中止、解绑和失败状态保存。
│       └── [x] initialization.rs # 调用Process完整观察并创建Starting Trace，保留元数据和初始成员来源。
├── [x] ingest_runtime/ # 将 collector 事件转为带身份、策略及 provider 分类的领域事件。
│   └── [x] src/ # 单事件摄入步骤；应用提供精确归属及记录 ID。
│       ├── [x] lib.rs # 组合规范化、观测策略与 provider 分类，返回事件和诊断。
│       │   ├── [x] struct IngestPipeline # 持有策略评估器并借用 provider classifier，组织一次处理。
│       │   │   └── [x] process # 缺少匹配时仅产身份诊断；策略允许后生成领域事件及可选标签事件。
│       │   ├── [x] struct IngestMatch # 由调用方确认的 trace、进程身份和可选父身份。
│       │   └── [x] struct IngestOutcome # 一次摄入生成的事件与诊断集合，交调用方继续投影和记录。
│       ├── [x] match_event.rs # 根据稳定身份解析事件对应的 membership。
│       ├── [x] normalize.rs # 将 raw collector 内容与已匹配身份组装为 DomainEvent。
│       ├── [x] policy_gate.rs # 对观测内容应用记录策略，形成允许、丢弃等结果。
│       ├── [x] classify.rs # 从已规范化事件提取 provider 证据并生成标签事件。
│       └── [x] diagnostics.rs # 为身份匹配失败及观测策略决定生成诊断记录。
├── [x] semantic_action_runtime/ # 将事件及明文协议投影为语义动作、关系、内容和 lineage。
├── [x] plugin_system/ # 定义插件能力、授权、宿主端口与 Sandbox 消费者注册表。
├── [x] plugin_wasm_runtime/ # 承载 WASM 实例、受限宿主调用与 observation/control/codec 适配。
├── [x] resource_profiling/ # 拥有 Host/Workload 资源采集、指标、存储、告警及配置。
├── [x] idle_detector/ # 读取 agent 的执行状态，按持续时间产生空闲告警与恢复事件。
│   └── [x] src/ # 检测配置、空闲片段状态及告警输出。
│       ├── [x] lib.rs # 导出 IdleDetector、配置和告警类型。
│       ├── [x] config.rs # 定义检测开关、轮询周期与空闲阈值。
│       │   └── [x] struct IdleDetectionConfig # 提供默认值并校验检测时间参数。
│       ├── [x] runtime.rs # 拥有轮询时钟及每个执行实例的空闲片段；执行事实来自 ExecutionStates。
│       │   ├── [x] struct IdleDetector # 依据权威执行状态计算空闲与恢复，不独立维护执行状态。
│       │   │   ├── [x] poll # 到期后扫描执行状态，输出本轮告警；未知状态不作为恢复依据。
│       │   │   └── [x] finish_trace # 清理已结束 trace 的空闲片段。
│       │   └── [x] struct Episode # 保存空闲起点的单调时刻和事件墙钟时间。
│       └── [x] alert.rs # 将检测结果转换为告警契约中的事件。
│           └── [x] struct IdleAlert # 关联 trace 和告警草稿；草稿携带执行实例、空闲时刻、阈值及恢复事件种类。
├── [x] checkpoint/ # 拥有 checkpoint 的 scope 规划、按 Trace 调度和 backend 组装；经端口调用记录库与进程控制。
├── [x] tls_payload_sync/ # 定义 TLS-sync 计划、注入环境、帧协议及事件发送客户端。
├── [x] sandbox_agent_runtime/ # 协调 Guest 采样线程、工作单元会话和有界观测投递。
├── [x] vsock_gateway_runtime/ # 将多个 Guest 的 VSOCK 连接转发到 daemon TCP 上游，限制会话与待发送帧。
│   └── [x] src/ # 网关生命周期、连接注册与上游发送队列。
│       ├── [x] lib.rs # 导出网关配置、运行时和状态快照。
│       ├── [x] config.rs # 校验监听、上游、帧长度、连接和线程资源限制。
│       │   └── [x] struct GatewayConfig # 持有 VSOCK 监听、TCP 上游及转发预算。
│       ├── [x] runtime.rs # 建立上游、监听 Guest 并管理接收线程及关闭流程。
│       │   ├── [x] struct GatewayRuntime # 拥有会话注册表、上游链路、停止信号和 accept 线程。
│       │   │   ├── [x] start # 校验配置并建立上游和监听，启动连接处理。
│       │   │   └── [x] shutdown # 通知线程退出，停止接收并回收上游运行资源。
│       │   ├── [x] struct SbConnectionWorker # 处理单个 Guest 的握手、帧校验和转发。
│       │   └── [x] struct GatewaySnapshot # 展示当前 gateway ID、活跃 Guest 数和转发计数。
│       ├── [x] session.rs # 将 Guest 会话接入与释放集中在同一注册表。
│       │   └── [x] struct SessionRegistry # 在容量限制内分配和释放 sb 会话身份。
│       └── [x] upstream.rs # 维护 TCP 上游与有界发送工作线程。
│           ├── [x] struct UpstreamLink # 拥有上游身份、发送端和工作线程的生命周期。
│           ├── [x] struct UpstreamSender # 将带会话来源的帧提交到发送队列。
│           ├── [x] struct SessionForwardQuota # 限制单 Guest 尚未发送的转发工作量。
│           └── [x] struct SessionForwardPermit # 随队列项生命周期归还会话额度。
├── [x] gateway_ingest_runtime/ # daemon 侧网关连接准入与批次交付；通过 sink 接入应用的兴趣路由。
│   └── [x] src/ # 连接生命周期、交付端口与运行计数。
│       ├── [x] lib.rs # 导出摄入运行时、连接句柄、sink 和状态快照。
│       ├── [x] runtime.rs # 用共享状态维护连接配额、网关 ID 分配及关闭请求。
│       │   ├── [x] struct GatewayIngestRuntime # 持有共享 RuntimeState，提供线程安全准入和状态读取。
│       │   │   ├── [x] try_open # 检查关闭状态及连接上限，分配非零 gateway ID。
│       │   │   └── [x] request_shutdown # 停止新连接准入，由传输层结束已接入连接。
│       │   ├── [x] struct GatewayConnection # 拥有一次连接的 gateway ID，释放时归还连接配额。
│       │   │   └── [x] deliver # 携带 gateway ID 和 sb ID 调用 sink，并累计成功或失败计数。
│       │   └── [x] enum GatewayOpenError # 区分配置非法、配额满、关闭中及 ID 耗尽。
│       ├── [x] sink.rs # 由应用实现的 Sandbox 观测交付边界。
│       │   ├── [x] trait SandboxObservationSink # 接收来源坐标与 ObservationBatch，返回局部交付结果。
│       │   └── [x] struct SinkDeliveryError # 保存交付失败阶段和说明。
│       └── [x] status.rs # 输出连接、心跳、批次数量及交付失败统计。
│           └── [x] struct GatewayIngestStatus # 运行计数的只读快照，供控制和诊断展示。
├── [x] linux_cgroup/ # 操作 Linux cgroup v1/v2 层级、目录及计数文件，向资源组件提供内核访问能力。
│   └── [x] src/ # 共同计数模型及按版本组织的文件系统适配。
│       ├── [x] lib.rs # 导出共同类型与 v1/v2 内核适配接口。
│       ├── [x] common.rs # 共同计数、范围路径、目录扫描、错误及文件读取辅助逻辑。
│       │   ├── [x] struct CgroupCounters # 汇总资源计数及各可选计数的可用情况。
│       │   ├── [x] struct TraceScopePaths # 描述一个 trace 的相对路径、aggregate 与 workload 路径。
│       │   ├── [x] struct ManagedScopeDirectory # 关联扫描出的 trace ID、nonce 与范围路径。
│       │   └── [x] enum CgroupError # 区分内核访问、目录结构与计数解析错误。
│       ├── [x] v1.rs # v1 层级发现、managed 范围生命周期与计数读取。
│       │   ├── [x] struct ManagedCgroupV1 # 在各 controller 层级创建范围、迁移进程、恢复并清理目录。
│       │   ├── [x] struct CgroupV1CounterReader # 读取 v1 CPU、内存及可选 pids/blkio 计数。
│       │   ├── [x] struct V1Hierarchy # 保存已发现的 controller 挂载层级。
│       │   └── [x] struct V1PreflightReport # 返回 v1 层级与 managed 能力预检结果。
│       └── [x] v2.rs # v2 委派预检、managed 范围生命周期与计数读取。
│           ├── [x] struct ManagedCgroupV2 # 持有受管根路径，创建和回收 trace 对应的内核目录。
│           │   ├── [x] prepare_hierarchy # 检查委派并准备 controller 层级。
│           │   ├── [x] create_trace_scope # 创建 aggregate 与 workload 目录。
│           │   ├── [x] move_pid # 将目标进程写入 workload 的成员列表。
│           │   ├── [x] scan_managed_scopes # 在数量预算内扫描可恢复的 trace 范围。
│           │   └── [x] remove_empty_trace_scope # 删除已无成员的 trace 范围。
│           ├── [x] struct CgroupV2CounterReader # 保留绑定目录句柄和 memory.peak 读取句柄，持续读取同一目录对象。
│           │   ├── [x] from_open_directory # 接收已核验目录句柄，避免通过显示路径重新绑定对象。
│           │   └── [x] read_counters # 读取 CPU、内存、I/O 及 populated 状态。
│           ├── [x] struct UnifiedHierarchy # 保存 cgroup2 挂载根和当前进程所属层级路径。
│           └── [x] struct CgroupPreflightReport # 返回委派所有权、controller、daemon 位置和探测结果。
└── [x] linux_platform/ # 提供 Linux 能力预检和 seccomp 系统调用映射，供控制与采集适配器使用。
    └── [x] src/ # 平台检查及架构相关系统调用编号转换。
        ├── [x] lib.rs # 导出平台模块，并将 linux_cgroup 重导出为 cgroup_v2。
        ├── [x] capability_probe.rs # 检查 Unix socket 与 no_new_privs 能力。
        │   └── [x] struct CapabilityStatus # 返回能力名称、是否可用和检查详情。
        ├── [x] file_seccomp.rs # 将配置中的文件系统调用映射为内核编号及路径参数位置。
        │   └── [x] enum KernelFileSeccompSyscall # 标识受支持的内核文件调用，解析 seccomp_data 中的调用类型。
        └── [x] process_seccomp.rs # 将进程控制配置展开为架构支持的内核系统调用。
            └── [x] enum KernelProcessSyscall # 转换进程调用编号和配置名称，统一调用匹配语义。
```
