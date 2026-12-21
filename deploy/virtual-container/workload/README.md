# Kata workload 接入契约

> 完整部署步骤以 [虚机容器部署](../../../docs/zh/operations/deployment/virtual_container.md) 为准；本页说明该组件的原理、参数和边界。

本目录说明 **guest 根中的 `actraild` 如何被非 root workload 使用**。workload
通过只读挂载获得客户端、TLS probe 和 control socket。启用 TLS sync 时还提供 TLS event socket。

> 当前 `actrailctl launch` 使用共享的通用 launch 语义，观测建立失败仍可能阻止
> Agent。当前实现不提供 Kata 专用的 fail-open；普通容器与 Kata 的共享 launcher
> fail-open、seccomp 运行期接管和显式 Required observation 均尚未实现。

## 边界与路径

```text
Kata guest root
├── actraild (root:actrail)
├── /run/actrail/private/       0700，仅 daemon 可见
│   ├── actrail.sqlite
│   ├── actraild.log
│   └── export/
└── /dev/actrail/               0750，guest 侧稳定挂载源
    ├── control.sock            0660 root:actrail
    └── tls-sync.sock           启用 TLS sync 时提供，0660 root:actrail

workload mount namespace (UID 1000，GID 39000)
├── /opt/actrail/               只读：actrailctl、probe、依赖和配置
│   ├── cli/actrailctl          用户命令入口，已加入镜像的 PATH
│   ├── bin/actrailctl          原始客户端程序
│   └── bin/actrailctl-private  仅为 actrailctl 应用 bundle 私有动态库搜索路径
└── /run/actrail/               只读挂载 guest /dev/actrail
    ├── control.sock
    └── tls-sync.sock           启用 TLS sync 时提供
```

普通 guest `/run` 不会自动出现在 workload mount namespace。Kata 对源路径位于
`/dev` 下的设备 bind mount 有 guest 侧处理，因此本实现使用 `/dev/actrail` 作为
稳定源，再映射到 workload 的 `/run/actrail`。这是显式 runtime 集成，不是 daemon
启动后任意 workload 都能自动看到 socket。依据：
[Kata Containers Limitations - device handling](https://github.com/kata-containers/kata-containers/blob/main/docs/Limitations.md)。

主线固定使用 Kata 3.32.0。发行版 RPM 中较旧的 Kata 3.2.0 对该挂载的
路径分类逻辑过旧，会在宿主解析 guest-only 的 `/dev/actrail` 并报
`Could not resolve symlink for source /dev/actrail`。本项目不再为 3.2 创建宿主
`/dev` 标记目录；host runtime、guest agent 和配置必须一起对齐到 3.32.0。安装器
额外提供 `io.containerd.kata332.v2`（对应
`/usr/local/bin/containerd-shim-kata332-v2`），避免 containerd 优先命中发行版的
`/usr/bin/containerd-shim-kata-v2`。

固定数值 GID `39000` 是当前单 workload MVP 的授权边界：

- guest rootfs 安装时创建 `actrail:x:39000:`；名称或数值冲突会直接中止；
- workload 必须以主 GID 或 supplemental GID `39000` 运行；
- 工具和 socket 目录均只读挂载，workload 不能替换客户端、删除 socket 或读取
  daemon 的 SQLite、日志和导出文件；
- 拥有该 GID 的进程可以调用 control API，也可以发送 TLS 事件。多租户 sandbox
  不能把这个 GID 无差别授予所有容器，后续需按容器拆 socket/凭据或增加鉴权代理。

采集运行时已支持多 PID namespace 并发；当前每个 Kata sandbox 只声明支持一个
workload 容器，是因为共享 GID 和 socket 尚不能实现逐 workload 授权隔离，不是
eBPF 采集路由限制。

## 构建

workload 镜像基于 openEuler 24.03 构建，并安装提供 `setpriv` 的 `util-linux`。
镜像还固定安装 OpenCode CLI `1.18.18`，并创建 UID `1000`、GID `39000` 的
`actrail` passwd/group 条目；后者保证 OpenCode/Bun 在非 root Kata workload 中能
解析可写 HOME，而不是回退到 `/`。基础镜像不含 xiaoO。共享文件系统后端只读挂载 xiaoO。Firecracker 隔离测试使用预装 xiaoO 的派生镜像，详见 [Firecracker 操作说明](../../../tests/e2e/regression/execution_isolation_firecracker/v2/README.zh.md)。Provider 密钥仅在启动时传入。

这既保证容器内部 `/etc/os-release` 是 openEuler，也兼容没有 `ctr run --user`
的 openEuler containerd 1.6：

构建和导入命令见[虚机容器部署](../../../docs/zh/operations/deployment/virtual_container.md) 3.7：

```bash
podman build --network=host --format oci --build-arg BASE_IMAGE=docker.io/openeuler/openeuler:24.03-lts \
  -f deploy/virtual-container/workload/Containerfile.openEuler \
  -t docker.io/library/actrail-openeuler-workload:24.03 deploy/virtual-container/workload
```

OpenCode 免费模型 smoke 使用独立的临时 HOME/XDG 目录，不读取宿主或构建机的
`auth.json`。测试配置只接受 `opencode/*-free`，避免误选付费模型；免费模型列表是
外部服务状态，运行前仍应以 `opencode models opencode` 的实时结果为准。无 CNI 的
StratoVirt 验收通过专用 VSOCK 端口连接 Host 上目标白名单为 `opencode.ai:443` 和
`models.opencode.ai:443` 的临时 HTTP CONNECT 代理，不为 workload 开放通用网络出口。
CLI 本体和同版本 `@opencode-ai/plugin` 都在镜像构建时固定安装，构建时也缓存最新的
OpenCode 模型目录；每次验收将这些只读 bootstrap 缓存复制到隔离 HOME，因此运行时
无需访问 npm registry，也无需重新下载完整模型目录。

正式部署由 `host/prepare-artifacts.py` 自动生成版本配套的 `workload-bundle/`。源码版读取
`target/release/`，RPM 版读取 `/usr/bin/`。同目录的可选 musl TLS 探针通过架构和 ABI
检查后才纳入缓存校验和客户端目录。检查失败时会告警并跳过该探针，仍可部署 glibc 版本。
[RPM 部署手册](../../../docs/zh/guide/deploy_guide/virtual_container.md)
说明了如何挂载它。仅在单独开发和验证组件时执行以下命令。

```bash
./deploy/virtual-container/guest/prepare-guest-bundle.sh
./deploy/virtual-container/workload/prepare-bundle.sh
./tests/e2e/regression/virtual_container/test-prepare-workload-bundle.sh
```

`prepare-bundle.sh` 会校验 guest manifest、重写 workload socket/probe 路径、用真实
`actrailctl` 解析生成的配置，再原子替换输出目录。默认输出为
`.actrail-workload-bundle/`。

`WORKLOAD-INTERFACE` 记录 `actrailctl` 的 ELF `program_interpreter`。
`actrailctl-private` 先用 loader 的 `--verify` 检查 ELF/架构，再用
`--library-path /opt/actrail/lib --list` 验证运行时依赖，最后才执行客户端。ABI、
interpreter 或 glibc/共享库不兼容会在 Agent 启动前给出明确诊断。本实现不捆绑私有
基础 glibc/loader，也不承诺任意 workload 发行版兼容。

私有 library path 只应用于 `actrailctl`，不会导出或覆盖 `LD_LIBRARY_PATH`。因此
Agent 保留调用前的动态库环境，不会优先加载 AcTrail bundle 中的 OpenSSL 等依赖。

## Kata 验证

配置和命令见 [Kata 回归](../../../tests/e2e/regression/README.md#kata-回归)。

V2 runner 默认使用 `docker.io/library/actrail-openeuler-workload:24.03`，并断言
`/etc/os-release` 中 `ID=openEuler`。其他发行版属于独立 Profile，必须重新生成
artifact manifest，不能通过关闭 OS 门禁复用 openEuler 验收结论。

接口矩阵的四个 cell 分别证明：

| 模式 | 通过条件 |
|---|---|
| `verify` | 非 root workload 可读两条只读挂载、连接 daemon、发现 TLS probe |
| `deny` | 错误 GID 在访问 socket 前被拒绝，并返回预期权限诊断 |
| `launch` | workload 通过 guest-root daemon 创建并完成 trace |
| `namespace` | daemon 返回的 root PID namespace 与 workload 的 `/proc/self/ns/pid` 一致 |

`namespace` 在 trace 建立后读取 workload 自身的 `/proc/self/ns/pid`，再通过只在
V2 namespace 模式挂载的测试工具调用 `list-traces`，与 daemon 返回的 root PID
namespace 比较。该断言工具不进入正式 workload bundle。公共生命周期管理器为每轮
生成唯一 container ID，并用 ownership label 约束定向清理；该 ID 不参与授权，也不
作为测试通过判据。

**采集配置**：Guest 使用默认 eBPF 采集，关闭 enforcement。`actrailctl launch` 默认使用
`--seccomp-notify disabled`。`prepare-bundle.sh --seccomp-notify auto|required` 会在
workload 配置中启用 `[seccomp_notify]` 和 `[process_seccomp]` 并把该档位写入 `WORKLOAD-INTERFACE`，必须与 Guest 镜像安装时
的 `--seccomp-notify` 一致；通过 `host/prepare-artifacts.py --seccomp-notify` 准备时两者
自动保持一致。

workload 镜像将 `/opt/actrail/cli` 和 `/opt/agent` 加入 `PATH`，可直接运行
`actrailctl doctor`、`actrailctl probe` 或 `actrailctl launch --name demo -- xiaoo`。
只有 `launch` 会先校验接口，再用 `exec` 启动客户端。作为容器主进程（OCI init）时，
launch 的退出码就是容器的退出码。

`actrailctl launch` 默认不等待轨迹导出。若它作为容器主进程，退出后虚机会立即停止，
建议在 `--` 前加上 `--exit-settle`，避免最后一批记录来不及发出。
启用后，workload 退出时，`actrailctl` 发出的 `TrackRemove` 由 `actraild`
延后应答，直到该 trace 完成 finalization、内置导出插件把此前收到的记录全部发出，或到达
`--exit-settle-deadline-ms`（默认 5000 毫秒）为止。Collector 正常时这一步只增加数百毫秒；
握手失败或超时只在标准错误输出告警，不改变 workload 的退出码。Wasm 与 NativeDylib 插件
有各自的队列，不参与这次冲刷。

这依赖 Guest 内核包含 virtiofs 子挂载卸载修复（上游提交 `06b41351779e`
「virtiofs: fix UAF on submount umount」，稳定版自 6.18.37 起包含，CVE-2026-53381，
kata-containers issue 12589）。Kata 3.32.0 自带的 6.18.35 不含该修复：容器主进程退出时
Guest 内核在 virtiofs 的工作线程里 Oops，kata-agent 不再响应，主机约 30 秒后报
`CheckRequest timed out`/`Dead agent` 并强制停止沙箱，容器退出码变为 255；aarch64 上
几乎必现，x86_64 上偶发。部署使用 Kata 4.3.1 静态包中的 6.18.56 调试版 Guest 内核，
见部署文档 3.5。早期版本用独立的 `actrail-init` PID 1 包装层和 2 秒退出等待规避这一问题，
两者均已移除。导出仍是尽力而为：Collector 在期限内不可达时，尾部记录按丢弃计入
插件状态。

这套 V2 矩阵是 `ctr` 级接口证据。后续 Kubernetes 集成层只需遵守本目录定义的
接口契约：用 RuntimeClass/CRI 配置两条只读 mount 和 GID，并向 AcTrail 提供
Pod UID 与 sandbox 退出通知。本模块不维护 Kubernetes 部署资产。

矩阵、证据、手动复现和日志说明集中在
[V2 测试文档](../../../tests/e2e/regression/virtual_container/v2/README.zh.md)，本页只维护
workload 接口与打包约束。
