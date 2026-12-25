# Virtual Container xiaoO Concurrency V2

## 测试目标

验证两台 Kata VM 中真实 xiaoO 的并发执行、观测隔离和 VM 生命周期隔离。

## 场景设计

两台独立 data VM 各自运行 Guest daemon、本地 Provider 和 xiaoO。等待两个 Provider 就绪后统一释放 barrier，建立真实重叠窗口，分别保存 A/B 的实际回复，以回复正文、实际文件内容和 trace 身份验证隔离，再删除 VM A 检查 VM B。

## 测试依赖

| 依赖 | 要求 | 用途 |
| --- | --- | --- |
| Python | Python ≥ 3.11 | 运行测试执行器 |
| AcTrail | 当前 release 产物 | 采集、存储和查询观测记录 |
| 主机 | Linux、root、KVM、containerd、Kata 与所选 VMM | 创建和管理虚机容器 |
| 部署产物 | 与当前 checkout 匹配的 Guest 镜像、配置、manifest 和机器配置 | 启动 Guest 采集环境 |
| xiaoO | artifact 包含真实 xiaoO | 运行两个独立任务 |
| 资源 | 同时运行两台 VM，每台至少 2 vCPU | 建立并发窗口 |

## 测试步骤摘要

1. 检查宿主能力、机器配置和包含 xiaoO 的 artifact。
2. 启动两台 data VM，确认 workload 环境和各自 Provider 就绪。
3. 两个 Provider 就绪后启动 xiaoO。等待两边的 Bash 工具都进入任务，再同时放行读写操作。
4. 完成任务，保存 A/B 的完整实际回复和文件内容，再按各自 trace 身份核对观测。
5. 删除 VM A，在 VM B 中以 workload 身份新建、读取并删除文件，再清理本轮资源。

| 检查项 | 条件 | 预期结果 |
| --- | --- | --- |
| 真实并发 | 两个 Provider 就绪后释放 barrier | 两台 VM 同时 Ready，两个 xiaoO 在同一窗口 Active |
| 观测隔离 | 已保存两个 Agent 的实际回复与文件操作结果 | 各自 trace 的响应包含对应 Agent 的完整实际回复，文件事件匹配本实例路径，输出文件逐字节匹配输入和本轮标记 |
| trace 完整性 | 采集完成 | 两条 trace 均 Completed/Clean，包含 eBPF/network 证据 |
| 生命周期隔离 | 删除 VM A | VM B 继续运行 |
| 可选 OpenCode | 启用免费模型 smoke，分别取得两个 Agent 的实际回复 | 对应 trace 的采集响应包含各自完整实际回复，归属与 workload 身份一致 |

## 快速运行

按 [Kata 回归](../../README.md#kata-回归)完成首次配置，在仓库根目录用 root 运行。

```bash
python3.11 tests/e2e/regression/test_all.py --case virtual_container_xiaoo_concurrency
```

## 手动测试

1. 在机器配置中核对 `xiaoo`、`backend` 和 Data 输入。该用例使用两台各至少 2 vCPU 的 Data VM，不需要 Base 或 `guest-bundle/`。
2. 检查本轮 `virtual_container_xiaoo_concurrency.log`，确认两个 Provider 都就绪才释放等待，两个任务的实际运行区间有重叠。仅同时存在两个容器不足以证明并发。
3. 分别对照 A 和 B 的实际回复、文件内容、trace 和 workload 身份。删除 A 后，B 仍应能够继续工作。最后检查两个 VM 和临时进程的清理结果。

默认使用本地 Provider。需要额外验证 OpenCode 时，运行前将 `VIRTUAL_CONTAINER_XIAOO_CONCURRENCY_E2E_OPENCODE_FREE_MODEL` 设为可用的 `opencode/*-free` 模型，检查两个任务各自的完整回复和 trace。
