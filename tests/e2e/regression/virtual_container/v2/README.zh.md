# Virtual Container V2

## 测试目标

验证 Kata 虚机容器中的启动接口、权限和身份边界，以及 Guest 内 TLS 与 eBPF 观测的采集、落库和查询。

## 场景设计

所选后端顺序启动 base VM 和 data VM。base VM 覆盖 verify、deny、launch、namespace，data VM 覆盖 TLS、eBPF 和组合采集，分别核对实际工作负载及其观测结果。

## 测试依赖

| 依赖 | 要求 | 用途 |
| --- | --- | --- |
| Python | Python ≥ 3.11 | 运行测试执行器 |
| AcTrail | 当前 release 产物 | 采集、存储和查询观测记录 |
| 主机 | Linux、root、KVM、containerd、Kata 与所选 VMM | 创建和管理虚机容器 |
| 部署产物 | 与当前 checkout 匹配的 Guest 镜像、配置、manifest 和机器配置 | 启动 Guest 采集环境 |

## 测试步骤摘要

1. 检查当前 release，运行部署契约，用模拟的 `ctr` 验证启停、异常回收和外来资源保护。
2. 按执行范围决定是否继续校验回归包和后端，随后执行 runtime、VMM、配置和 cgroup 的 preflight。
3. 启动 base VM，依次执行接口、拒绝、启动和 namespace 场景。
4. 启动 data VM，完成 TLS 首次发现交互后执行三个数据场景。
5. 通过 viewer 核对 Guest 观测记录及归属。
6. 停止 VM 并检查本轮资源清理。

| 检查项 | 条件 | 预期结果 |
| --- | --- | --- |
| 接口与权限 | base VM 运行四个接口场景 | Guest root daemon 与非 root workload 的允许、拒绝和身份行为符合接口契约 |
| TLS 采集 | data VM 完成 TLS 工作负载 | TLS 明文被采集并可从所属 trace 查询 |
| eBPF 采集 | data VM 完成进程及网络工作负载 | 对应 eBPF 数据可落库和查询 |
| 组合采集 | TLS 与 eBPF 同时启用 | 同一条 trace 的 TLS 明文符合预期，事件总数和网络事件数均大于 0 |
| 部署条件 | 外部 KVM 或 backend 能力缺失 | 报告 SKIPPED 并说明缺少的条件 |

## 快速运行

按 [Kata 回归](../../README.md#kata-回归)完成首次配置，在仓库根目录用 root 运行。

```bash
python3.11 tests/e2e/regression/test_all.py --case virtual_container
```

## 手动测试

执行器先运行部署和生命周期契约，随后执行所选后端的预检。只检查契约时运行下列命令。仅运行契约时，契约失败会报 `FAILED`，全部通过后因未启动 VM 报 `SKIPPED`。

```bash
VIRTUAL_CONTAINER_E2E_SCOPE=contracts python3.11 tests/e2e/regression/test_all.py --case virtual_container
```

完整回归按以下顺序查阅本轮 `virtual_container.log`。

1. 从 `artifact_manifest` 核对 `configuration-base.toml` 和 `configuration-data.toml`。共用源镜像且注入内容相同时，两份配置可指向同一个只读镜像。Base VM 关闭或网络命名空间清理失败时，本轮停止，不启动 Data。
2. Base 逐项检查 `verify`、`deny`、`launch`、`namespace`。权限拒绝必须来自预期的接口检查。
3. Data 使用带 BTF 的内核，`[agent.kata]` 中的 `debug_console_enabled` 须为 `true`，所选 VMM 表中的 `default_vcpus` 须为不小于 2 的整数。`guest-bundle/` 供 TLS 挂载使用。排除预热记录后，按本轮任务和 trace 分别检查 `tls-only`、`ebpf-only`、`combo`。
4. 默认只检查 Guest 记录。验证外送时在机器配置顶层指定 `otel_endpoint` 和 `collector_traces_file`。使用 CNI 时可指定 `cni_config`。选择 `egress_mode = "vsock-bridge"` 时，确认 Host 转发服务已监听。若宿主使用自定义 VSOCK 端口，在顶层填写相同的整数，例如 `vsock_port = 45001`（默认 43180，范围 1027–65535）。`otel_endpoint` 中的 TCP 端口仍是 Guest 本地监听端口。只统计本轮通过检查的任务。Collector 记录的标题和 `actrail.trace.id` 必须与同一条 Guest 记录的标题和 `trace_id_raw` 匹配，OTLP `traceId` 须为 32 位十六进制且非全零。
