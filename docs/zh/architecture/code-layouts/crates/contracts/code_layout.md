状态标记：`[ ]` 待实现，`[/]` 修改中，`[x]` 已完成，`[-]` 待删除或迁移。

```text
[x] crates/contracts/ # 按采集、控制、语义、存储与隔离传输划分共享数据和能力接口
├── [x] collector/ # 活跃采集器的能力声明、trace 绑定、事件批次与统计
│   ├── [x] instance/ # 采集器实例生命周期接口
│   │   └── [x] src/ # 实例契约定义
│   │       ├── [x] preparation.rs # 定义TLS准备输入、非阻塞开始/继续、等待通知及固定文件生命周期承诺
│   │       │   ├── [x] trait TlsPreparation # 由采集实现负责发现、去重和固定探针文件，失败不改变已有绑定
│   │       │   ├── [x] trait PendingPreparation # 暴露操作存活期间有效的完成描述符
│   │       │   └── [x] trait PreparedTlsProbes # 提供可绑定计划，计划路径在准备结果释放前有效
│   │       └── [x] lib.rs # 采集器绑定、轮询和刷新传输接口
│   │           ├── [x] trait CollectorInstance # 绑定、轮询、停止并交付指定Trace的已采集尾批次；清理失败保留队列，pending查询覆盖无绑定时的待交付事件
│   │           ├── [x] trait PreparedTraceCollector # 完整准备后绑定及内部失败清理，复用实例的解绑与末尾事件接口
│   │           └── [x] struct CollectorPollBatch # 携带原始观测、明文段和明文流关闭记录
│   ├── [x] binding/ # trace 采集绑定数据
│   │   └── [x] src/ # 绑定请求和返回句柄
│   │       ├── [x] prepared.rs # 定义完整绑定输入、运行中或launch目标、TLS计划和初始成员
│   │       └── [x] lib.rs # 定义请求的进程范围及生效绑定，导出完整绑定契约
│   │           ├── [x] struct TraceBindingRequest # 携带 trace、根进程坐标及能力请求
│   │           └── [x] struct TraceBindingHandle # 表达已建立的 trace 绑定
│   ├── [x] capability/ # 描述采集器支持范围与能力绑定失败
│   │   └── [x] src/ # 能力声明模型
│   │       └── [x] lib.rs # 采集器描述与失败详情
│   │           └── [x] struct CollectorDescriptor # 描述采集器名称和可提供的能力
│   ├── [x] event/ # 尚未完成用户态归属的原始事实
│   │   └── [x] src/ # 原始事件与来源封装
│   │       └── [x] lib.rs # 定义事件身份、信封和载荷
│   │           ├── [x] struct RawCollectorEvent # 携带采集得到的原始事件
│   │           ├── [x] struct RawEventEnvelope # 保留采集侧事件身份与公共字段
│   │           └── [x] enum RawObservationPayload # 区分各类原始观测载荷
│   └── [x] stats/ # 活跃绑定数与事件丢弃统计
│       └── [x] src/ # 采集统计模型
│           └── [x] lib.rs # 统计快照与丢弃计数
│               └── [x] struct CollectorStats # 表达采集器当前绑定和丢弃情况
├── [x] payload/ # TLS、socket 和 stdio 明文采集的能力及输入模型
│   ├── [x] binding/ # 明文采集绑定条件
│   │   └── [x] src/ # 明文绑定请求
│   │       └── [x] lib.rs # 定义目标与明文采集要求
│   │           └── [x] struct PayloadBindingRequest # 携带明文绑定所需的目标和选项
│   ├── [x] capability/ # 明文后端的能力类型与共享限额常量
│   │   └── [x] src/ # 明文能力定义
│   │       └── [x] capability.rs # 明文能力枚举
│   │           └── [x] enum PayloadCapability # 表达可请求的明文采集能力
│   └── [x] event/ # 明文段及流结束事实
│       └── [x] src/ # 原始明文输入模型
│           └── [x] segment.rs # 定义原始段与流关闭记录
│               ├── [x] struct RawPayloadSegment # 保留来源、流标识和采集字节
│               └── [x] struct RawPayloadStreamClose # 表达采集侧明文流结束
├── [x] storage/ # 存储后端选择、SQLite 配置和共享保留限额，仅依赖领域模型
│   └── [x] src/ # 配置定义、解析和默认值
│       ├── [x] lib.rs # 导出共享配置类型和常量
│       ├── [x] config.rs # 存储后端选择与配置构造
│       │   ├── [x] enum StorageBackendKind # 标识 SQLite 或 noop 后端
│       │   └── [x] enum StorageConfig # 保存所选后端的完整配置
│       ├── [x] parser.rs # StorageConfig 的文本解析入口与配置项读取
│       ├── [x] constants.rs # SQLite 默认值、配置键前缀和大小上限
│       ├── [x] sqlite.rs # SQLite 打开参数和专属配置解析
│       │   ├── [x] struct SqliteStorageConfig # 保存路径、超时、压缩、布局和保留配置
│       │   └── [x] enum EventRecordLayout # 选择事件记录的持久化布局
│       └── [x] payload_retention.rs # 各明文来源的独立保留限额
│           └── [x] struct PayloadRetentionLimits # 按 TLS、socket 和 stdio 来源提供限额
├── [x] checkpoint_core/ # 协调器、SQLite catalog 与 Web 共享的记录和能力接口
│   └── [x] src/ # checkpoint 数据和端口契约
│       ├── [x] lib.rs # 公开记录模型和能力接口
│       ├── [x] model.rs # Trace、checkpoint、operation、边界、失败和查询条件
│       │   ├── [x] struct TraceRecord # 保存所有者、根进程、scope、结束和断开结果
│       │   ├── [x] struct CheckpointRecord # 保存快照来源、失效和删除状态
│       │   ├── [x] struct OperationRecord # 保存操作阶段、结果和 LLM 请求边界
│       │   ├── [x] struct Failure # 保存失败代码和消息
│       │   ├── [x] struct ContextStatus # 表达当前协调器暂停和工作状态
│       │   └── [x] struct SnapshotContext # 标识 checkpoint 调用所属的 Trace
│       └── [x] ports.rs # catalog 读写、独立读取连接和进程暂停恢复接口
│           ├── [x] trait CheckpointCatalog # 读写记录并提交操作结果
│           ├── [x] trait CatalogReader # 提供独立连接上的历史查询
│           └── [x] trait ProcessControl # 暂停和恢复指定 Trace 的进程
├── [x] plugin_system/ # 插件运行时、控制平面和 UDS 传输共享的数据契约，仅依赖 std 和 serde
│   └── [x] src/ # 插件用途、运行形式与实例状态定义
│       ├── [x] lib.rs # 导出共享插件类型
│       ├── [x] http.rs # 插件和灰度代理共用的 HTTP 端点权限与传输限额
│       │   └── [x] struct PluginHttpDeclaration # 保存允许访问的 URL、超时和报文大小限制
│       ├── [x] kind.rs # 插件用途和运行形式及其编码转换
│       │   ├── [x] enum PluginPurpose # 区分 observation、control 和 codec 等职责
│       │   └── [x] enum PluginRuntimeKind # 区分内置、WASM 和动态库实例
│       └── [x] status.rs # 生命周期和运行状态快照
│           ├── [x] enum PluginLifecycleState # 表达 active、draining、stopped 和 failed 状态
│           ├── [x] struct PluginHostcallMetrics # 汇总宿主调用指标快照
│           ├── [x] struct PluginPayloadReadMetrics # 表达 payload 读取计数和延迟
│           └── [x] struct PluginInstanceStatus # 携带插件身份、状态、授权和指标快照
├── [x] control_plane/ # ctl 与 daemon 的进程注册、生命周期上报及插件管理命令
│   └── [x] src/ # 控制命令、响应和 trace 选择器
│       ├── [x] command.rs # 定义管理请求及 launch 相关输入
│       │   ├── [x] enum ControlCommand # 汇集进程跟踪、查询、插件和 Agent 生命周期命令
│       │   ├── [x] struct TrackAddCommand # 表达新增跟踪目标及 launch 上下文
│       │   └── [x] struct LaunchTlsProbePlan # 携带 launch 采用的 TLS 探针计划
│       ├── [x] reply.rs # 定义控制成功响应与错误
│       │   ├── [x] enum ControlReply # 区分跟踪、查询、诊断与插件操作结果
│       │   └── [x] struct LaunchTlsPlanReply # 返回 launch TLS 计划解析结果
│       ├── [x] checkpoint.rs # checkpoint 保存、恢复与查询命令及回复
│       │   ├── [x] struct LaunchCheckpointConfig # 随 TrackAdd 交给 daemon 的 scope，来自 --checkpoint 文件
│       │   ├── [x] struct CheckpointCommand # 携带 request_id 和一个 CheckpointAction
│       │   ├── [x] enum CheckpointAction # Save、Restore、Delete、Disconnect、Force、Resume、Status、List、Operations、Operation；List 带一个 CheckpointFilterMode，Status 查询当前 daemon 的暂停和工作线程状态
│       │   ├── [x] enum CheckpointFilterMode # List 选全部、最新若干个，或某个创建时间范围内的 checkpoint
│       │   ├── [x] enum CheckpointReply # operation 编号、受理确认、当前 held/busy 状态、checkpoint 历史、operation 列表或单个 operation
│       │   ├── [x] struct CheckpointView # checkpoint 的 object、失效与删除状态
│       │   └── [x] struct OperationView # operation 的阶段、结果、目标、边界和失效记录
│       └── [x] selector.rs # 选择控制操作作用的 trace
│           └── [x] enum TraceSelector # 表达支持的 trace 选择方式
├── [x] checkpoint/ # core 与集成动态库共用的同步 abi_stable 契约
│   ├── [x] Cargo.toml # 声明 ABI 类型与 trait 生成所需依赖
│   └── [x] src/ # 同步操作、ABI 对象、快照标识与错误
│       ├── [x] lib.rs # 精确导出公共契约
│       ├── [x] backend.rs # 同步 backend trait、统一 ABI 对象类型与动态库创建入口声明
│       │   ├── [x] trait RestorableCheckpointBackend # connect/disconnect 管理对接；snapshot/restore/delete 管理快照；restore 成功或失败都报告失效的快照
│       │   ├── [x] type CheckpointBackend # sabi_trait 生成的稳定对象；跨动态库直接传递
│       │   └── [x] struct CheckpointModule # 动态库入口表，create 按配置创建 backend，kind 声明类型
│       ├── [x] types.rs # ABI 稳定的 BackendKind、BackendConfig、SnapshotContext、TraceProcess、SnapshotScope 与 SnapshotId
│       │   └── [x] struct SnapshotContext # connect 时绑定的内容：Trace 编号、根进程和这个实例负责的 scope
│       └── [x] error.rs # ABI 稳定的 BackendError、BackendErrorKind 与 RestoreFailure
├── [x] agent_lifecycle/ # Agent 轮次、用户交互、工作单元和会话结束事件
│   └── [x] src/ # Agent 生命周期模型
│       └── [x] model.rs # 定义生命周期种类及其关联字段
│           ├── [x] struct TurnLifecycleEvent # 表达 Agent 轮次变化
│           ├── [x] struct UserInteractionEvent # 表达用户交互状态变化
│           └── [x] struct WorkLifecycleEvent # 表达工作单元类型及运行状态
├── [x] process/ # 共享进程身份值、进程树读取与遍历契约
│   ├── [x] identity/ # 进程身份共享数据与号段分配契约
│   │   └── [x] src/ # 身份、坐标和解析状态
│   │       ├── [x] lib.rs # 导出共享身份值与分配端口
│   │       ├── [x] allocation.rs # 定义长期持有的号段分配能力
│   │       │   └── [x] trait ProcessIdAllocator # 从权威序列预留连续身份号段
│   │       └── [x] model.rs # 保存进程身份值及其纯值操作
│   │           ├── [x] struct NamespaceIdentity # 标识 PID namespace
│   │           ├── [x] struct ProcessIdentity # 表达稳定的进程数值 ID
│   │           ├── [x] struct HostProcessCoordinates # 保存宿主 PID、开始时间和线程信息
│   │           ├── [x] struct NamespaceProcessCoordinates # 保存 namespace 内坐标和进程代际
│   │           ├── [x] struct ProcessObservation # 携带宿主和 namespace 观测坐标
│   │           ├── [x] enum ProcessResolutionState # 表达临时、已解析或冲突状态
│   │           └── [x] struct ProcessRecord # 保存身份、坐标、alias 和解析状态
│   └── [x] tree_snapshot/ # 捕获进程快照并按指定顺序遍历
│       └── [x] src/ # 进程快照模型和查询接口
│           ├── [x] registered.rs # 定义已登记身份的父子观察与本次完整进程记录，供进程和Trace组件交换数据
│           ├── [x] snapshot.rs # 使用共享身份值定义进程树观察和获取入口
│           │   ├── [x] struct TreeSnapshot # 保存扫描期间观察到的进程树
│           │   └── [x] trait ProcessTreeSnapshotter # 提供进程树快照
│           └── [x] traversal.rs # 定义快照遍历顺序
│               └── [x] trait SnapshotTraversal # 按指定顺序访问树中的进程
├── [x] provider_label/ # 依据观测证据识别模型服务提供方
│   ├── [x] evidence/ # 分类输入证据
│   │   └── [x] src/ # 证据集合模型
│   │       └── [x] lib.rs # 汇集 provider 判定所需证据
│   │           └── [x] struct EvidenceBundle # 保存供分类器使用的观测证据
│   └── [x] label/ # 分类结果与分类器接口
│       └── [x] src/ # 提供方标签模型
│           └── [x] lib.rs # 定义标签、置信度和分类入口
│               ├── [x] struct ProviderLabelRecord # 保存 provider 名称、置信度和依据
│               └── [x] trait ProviderClassifier # classify 将证据转换为提供方标签
├── [x] semantic_action/ # 语义行为、证据关系、正文和请求轨迹的共享模型
│   └── [x] src/ # 语义数据、解析扩展和持久化端口
│       ├── [x] attr_keys.rs # 定义语义行为属性键。
│       ├── [x] evidence_roles.rs # 定义语义证据角色。
│       ├── [x] link_roles.rs # 定义语义关系角色。
│       ├── [x] model.rs # 定义行为、链接、证据及正文记录
│       │   ├── [x] struct SemanticAction # 表达行为身份、类型、时序、状态和证据
│       │   ├── [x] struct SemanticActionLink # 表达行为间关系、来源与角色
│       │   ├── [x] struct LlmRequestContentWrite # 携带 LLM 请求正文写入数据
│       │   └── [x] struct LlmRequestLineageWrite # 携带请求轨迹延续、分叉及起点依据
│       ├── [x] model/ # 语义种类及行为关联规则。
│       ├── [x] update.rs # 定义已建立行为的增量变化、终态原因和属性补充
│       │   ├── [x] struct SemanticActionUpdate # 携带一次行为更新
│       │   └── [x] enum SemanticActionChange # 区分语义字段与生命周期变化
│       ├── [x] llm.rs # 定义模型响应解析和流式消费接口
│       │   ├── [x] trait LlmProviderResponseParser # 解析 JSON 响应并创建流式响应解析器
│       │   ├── [x] trait LlmProviderResponseStreamParser # 增量处理模型响应事件
│       │   └── [x] struct LlmParsedResponse # 保存文本、工具调用和 token 用量结果
│       ├── [x] content_node.rs # 表达按节点读取的嵌套正文
│       │   ├── [x] enum ContentNode # 区分正文节点类型
│       │   └── [x] struct ContentNodePage # 携带节点分页结果
│       └── [x] store.rs # 定义语义行为及附属内容的存取能力
│           ├── [x] trait SemanticActionWriteStore # 写入行为、链接及正文关联
│           └── [x] trait SemanticActionReadStore # 查询行为、链接及正文
├── [x] graph/ # 可导出的图节点、边和完整性模型
│   └── [x] src/ # 图文档与关系定义
│       ├── [x] document.rs # 表达导出图内容
│       │   └── [x] struct GraphDocument # 聚合 GraphNode 与 GraphEdge
│       └── [x] relationships.rs # 图关系类型
│           └── [x] enum GraphRelationship # 区分图边表达的关系
├── [x] policy/ # 策略评估输入和决策接口
│   └── [x] evaluate/ # 根据观测与上下文产生策略决策
│       └── [x] src/ # 策略输入、评估能力和结果
│           ├── [x] evaluate.rs # 定义评估入口
│           │   └── [x] trait PolicyEvaluator # 将 PolicyInput 转换为策略结果
│           └── [x] decision.rs # 策略输出模型
│               └── [x] struct PolicyDecision # 携带策略决策和相关依据
├── [x] store/ # 按读写、事务、快照和保留策略拆分存储能力
│   ├── [x] read/ # trace、原始事件、payload 与诊断查询
│   │   └── [x] src/ # 各类记录的读取端口
│   │       ├── [x] traces.rs # trace 查询接口
│   │       │   └── [x] trait TraceReadStore # 读取 trace 记录
│   │       ├── [x] events.rs # 原始事件查询接口
│   │       │   └── [x] trait EventReadStore # 读取事实事件
│   │       └── [x] payloads.rs # 明文段过滤与预算查询
│   │           └── [x] trait PayloadReadStore # 按 PayloadSegmentQuery 读取明文段
│   ├── [x] write/ # trace、membership、事件、payload 与诊断写入
│   │   └── [x] src/ # 各类记录的写入端口
│   │       ├── [x] traces.rs # trace 状态写入接口
│   │       │   └── [x] trait TraceWriteStore # 保存 trace 记录
│   │       ├── [x] memberships.rs # trace 成员关系写入接口
│   │       │   └── [x] trait MembershipWriteStore # 保存进程与 trace 成员关系
│   │       └── [x] events.rs # 原始事件写入接口
│   │           └── [x] trait EventWriteStore # 保存事实事件
│   ├── [x] tx/ # 可独立提交或回滚的存储事务
│   │   └── [x] src/ # 事务边界接口
│   │       └── [x] boundary.rs # 定义事务创建与结束能力
│   │           ├── [x] trait TransactionBoundary # 创建写入事务
│   │           └── [x] trait StorageTransaction # 提交或回滚事务
│   ├── [x] snapshot/ # 读取一致快照及控制 trace 租约
│   │   └── [x] src/ # 快照视图与租约模型
│   │       ├── [x] view.rs # 导出快照读取接口
│   │       │   └── [x] trait SnapshotStore # 建立和读取 SnapshotView
│   │       └── [x] lease.rs # 快照期间的 trace 保留租约
│   │           └── [x] trait SnapshotLeaseStore # 管理 TraceLease 的获取与释放
│   └── [x] retention/ # trace 过期候选、删除与墓碑
│       └── [x] src/ # 清理能力与删除记录
│           └── [x] cleanup.rs # 定义保留策略执行入口
│               └── [x] trait RetentionStore # 查询并清理符合条件的 trace
├── [x] alert/ # 插件产生的通用告警定义和读写能力
│   └── [x] src/ # 告警模型、存储端口与错误
│       ├── [x] model.rs # 告警定义、草稿、记录及严重程度
│       │   ├── [x] struct AlertDefinition # 定义告警类型和说明
│       │   └── [x] struct AlertRecord # 保存已提交告警
│       └── [x] store.rs # 告警定义管理、写入与读取接口
│           ├── [x] trait AlertWriteStore # 提交告警记录
│           └── [x] trait AlertReadStore # 查询告警记录
├── [x] alert_delivery/ # daemon→代理的内部协议与外部订阅协议
│   └── [x] src/ # 告警传输模型与有界帧编解码
│       ├── [x] alert.rs # 统一转发告警及 Brain-side、Hand-side 来源
│       │   └── [x] struct ForwardAlert # 携带类别、严重程度、内容和来源
│       ├── [x] internal/ # 生产方握手、心跳和告警传输
│       │   ├── [x] codec.rs # ATAP 内部帧编解码与大小限制
│       │   │   └── [x] struct AtapCodec # 编码和解码内部协议消息
│       │   └── [x] stream.rs # 从连续字节恢复完整内部帧
│       │       └── [x] struct AtapStreamDecoder # 保留未完整接收的帧内容
│       └── [x] subscriber/ # 外部订阅客户端的握手与过滤请求
│           ├── [x] codec.rs # 长度限定 JSON 帧编码与增量解码
│           │   └── [x] struct JsonFrameDecoder # 从输入流中提取 JSON 请求帧
│           └── [x] model.rs # 定义握手、订阅、心跳与外部告警
│               └── [x] struct SubscriptionFilter # 描述订阅的类别与严重程度过滤条件
├── [x] sandbox_control/ # actrail-sb 与 Guest CLI 的连接、状态查询和拒绝结果契约
│   └── [x] src/ # Guest 本地控制请求与端口
│       ├── [x] command.rs # 定义连接与管理命令
│       │   └── [x] enum SandboxControlCommand # 表达 Guest 本地控制操作
│       ├── [x] port.rs # 本地管理服务接口
│       │   └── [x] trait SandboxControlPort # 处理 Guest 控制命令并返回响应
│       └── [x] status.rs # Guest daemon 与上游连接状态
│           └── [x] struct SandboxControlStatus # 汇集 daemon 和连接状态
├── [x] sandbox_link/ # Guest→gateway 与 gateway→daemon 的有界帧协议
│   ├── [x] vsock/ # Guest→gateway 握手、观测批次和流解码
│   │   └── [x] src/ # Guest 链路帧及批次编码
│   │       ├── [x] batch_codec.rs # 观测批次的紧凑编码
│   │       │   └── [x] struct ObservationBatchCodec # 编码和解码 ObservationBatch
│   │       ├── [x] frame.rs # 帧头、消息类型和 Guest 欢迎信息
│   │       │   └── [x] struct Frame # 携带单个 Guest 链路协议帧
│   │       └── [x] stream.rs # 按边界恢复完整帧
│   │           └── [x] struct FrameDecoder # 保存待补全帧并执行大小限制
│   └── [x] upstream/ # gateway→daemon 的会话封装与转发帧
│       └── [x] src/ # 上游协议与增量解码
│           ├── [x] frame.rs # 网关欢迎消息和 Guest 帧封装
│           │   └── [x] struct ForwardedSbFrame # 保留转发的 Guest 帧及上游关联信息
│           └── [x] stream.rs # 恢复完整上游帧
│               └── [x] struct FrameDecoder # 对上游字节流执行有界增量解码
├── [x] sandbox_observation/ # Guest 来源的进程 I/O、资源、压力和 OOM 观测
│   └── [x] src/ # 隔离观测批次及领域模型
│       ├── [x] observation.rs # 统一观测种类与批次
│       │   ├── [x] enum Observation # 区分隔离观测的实际载荷
│       │   └── [x] struct ObservationBatch # 聚合一批 Guest 观测
│       ├── [x] process.rs # Guest 启动身份与进程标记
│       │   └── [x] struct ProcessMarker # 表达 Guest 域中的进程身份坐标
│       ├── [x] resource.rs # Guest CPU 与内存采样
│       │   └── [x] struct GuestResourceSnapshot # 保存 Guest 整体资源快照
│       └── [x] workload.rs # cgroup 与容器工作负载采样
│           └── [x] struct WorkloadCgroupResourceSnapshot # 保存工作负载标识和 cgroup 计数
├── [x] sandbox_plugin_delivery/ # 逐 observation 兴趣匹配、路由计划和插件消费
│   └── [x] src/ # 来源、描述符、路由与投递结果
│       ├── [x] matcher.rs # 查询插件对观测的兴趣
│       │   └── [x] trait SandboxPluginIntentMatcher # 根据描述符生成兴趣查询结果
│       ├── [x] route_plan.rs # 记录消费者与注册代际的匹配计划
│       │   └── [x] struct SandboxRoutePlan # 保存观测到消费者的投递关系
│       └── [x] publisher.rs # 传递匹配后的观测批次
│           ├── [x] trait SandboxObservationConsumer # 消费分配给本插件的观测
│           └── [x] trait SandboxPluginPublisher # 按路由计划发布观测并报告结果
├── [x] sandbox_evidence_store/ # 无插件兴趣的隔离观测证据存储
│   └── [x] src/ # 证据批次、来源与读写端口
│       ├── [x] record.rs # 校验无兴趣批次并保留来源
│       │   └── [x] struct NoInterestEvidenceBatch # 携带应存入证据库的观测
│       ├── [x] write.rs # 有界写入接收接口
│       │   └── [x] trait SandboxEvidenceWritePort # 接收证据批次并返回准入结果
│       └── [x] read.rs # 证据查询接口
│           └── [x] trait SandboxEvidenceReadPort # 按来源与条件读取已存证据
└── [x] sandbox_alert_store/ # 插件产生的隔离告警独立存储
    └── [x] src/ # 告警来源、类型、写入与读取端口
        ├── [x] record.rs # 告警来源与载荷模型
        │   └── [x] struct SandboxAlertRecord # 保存单条隔离告警及其观测来源
        ├── [x] write.rs # 有界告警接收接口
        │   └── [x] trait SandboxAlertWritePort # 接收待存储告警
        ├── [x] commit.rs # 告警提交确认接口
        │   └── [x] trait SandboxAlertCommitPort # 对告警提交提供完成边界
        └── [x] read.rs # 告警查询接口
            └── [x] trait SandboxAlertReadPort # 读取已保存的隔离告警
```
