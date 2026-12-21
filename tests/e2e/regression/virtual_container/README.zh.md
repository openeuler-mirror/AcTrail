# 虚机容器回归测试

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

1. 检查当前 release，运行部署契约。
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

按 [Kata 回归](../README.md#kata-回归)完成首次配置，在仓库根目录用 root 运行。

```bash
python3.11 tests/e2e/regression/test_all.py --case virtual_container
```

## 手动测试

参见 [V2 逐项验证与排障](v2/README.zh.md#手动测试)。
