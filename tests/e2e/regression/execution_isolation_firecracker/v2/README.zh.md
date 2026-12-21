# Firecracker / Kata 执行隔离真实 xiaoO 测例

## 测试目标

验证 Firecracker / Kata Guest 中真实 xiaoO 的资源与文件活动能形成完整的采集、存储和告警投递链路。

## 场景设计

由 containerd/Kata 启动 Firecracker VM，等待 Guest system observer 就绪后显式连接 Host gateway，再启动非特权 xiaoO 工作负载。使用资源与文件活动触发五类告警，对照独立 SQLite 和公开 subscriber 的结果。

## 测试依赖

| 依赖 | 要求 | 用途 |
| --- | --- | --- |
| Python | Python ≥ 3.11 | 运行测试执行器 |
| AcTrail | 当前 release 产物 | 采集、存储和查询观测记录 |
| 主机 | Linux、root、KVM、containerd、Kata 与所选 VMM | 创建和管理虚机容器 |
| 部署产物 | 与当前 checkout 匹配的 Guest 镜像、配置、manifest 和机器配置 | 启动 Guest 采集环境 |
| Guest observer | artifact 注入 actrail-sb 服务，Guest kernel 支持 BTF/eBPF | 采集 Guest 活动 |
| xiaoO | artifact manifest 指定真实 CLI | 执行文件读写任务 |

## 测试步骤摘要

1. 检查宿主能力和对应 backend 的机器配置与隔离制品。
2. 启动 VM，等待 observer control socket 和 ready marker，确认初始未连接。
3. 启动 Host gateway，等待传输端点就绪，再执行 Guest actrail-sb connect。
4. 以 workload 身份启动真实 xiaoO，完成文件读写及资源告警场景。
5. 对照告警数据库与公开 subscriber 的同次记录。
6. 清理 workload、gateway、VM、daemon 和 alert proxy。

| 检查项 | 条件 | 预期结果 |
| --- | --- | --- |
| 连接顺序 | Guest observer 就绪，Host gateway 已监听 | 显式 connect 成功后启动 workload |
| 实际任务 | 真实 xiaoO 运行 | 完成一次文件读取和一次文件写入 |
| 告警覆盖 | 资源和文件场景完成 | 产生 high_cpu、oom_killed、oom_risk、high_read、high_write 五类告警 |
| 告警一致性 | SQLite 已落盘且 subscriber 收到记录 | 五类告警均属于本轮握手的 `gateway_id` 和 `sb_id`，两端的 source 与 extras 一致 |
| 外部条件 | KVM、Kata/containerd 或所选 VMM 不可用 | 报告 SKIPPED 并说明原因 |
| 测试配置 | 未创建 `/etc/actrail/kata-test.toml` | 报告 SKIPPED 并提示配置路径 |

## 快速运行

按 [Kata 回归](../../README.md#kata-回归)完成首次配置，在仓库根目录用 root 运行。

```bash
python3.11 tests/e2e/regression/test_all.py --case execution_isolation_firecracker
```

## 手动测试

检查 `[firecracker]` 中的 VMM、同目录的 `jailer` 以及 containerd devmapper 状态。只有 devmapper 可用才能完成真实 VM 验收。首次准备或 workload 源镜像更新后导出归档。以下以 arm64 为例，其他架构需替换平台。

```bash
ctr plugins ls | grep devmapper
ctr -n default images export --platform linux/arm64 \
  /opt/actrail-images/workload.docker.tar \
  docker.io/library/actrail-openeuler-workload:24.03
```

将 `workload_image_archive` 指向导出的文件。归档需要单平台 Docker `manifest.json` 和匹配的镜像名、操作系统及架构。若 `ctr` 没有写入 `LayerSources`，则需有完整的 OCI 索引和镜像描述。带 `LayerSources` 的归档仅支持未压缩层。无 `LayerSources` 且具备完整 OCI 描述时也支持 gzip 层，同时校验层摘要和解压后的 diffID。只含 OCI 索引的转运包无法用于此步骤。

用例将 xiaoO 预装到派生镜像。工作文件通过 `ctr exec` 传输，不需要共享挂载。核对 gateway 的 `--uds-path` 和 VSOCK 端口。镜像生成成功只说明制品就绪。

查看 `kata_logs` 下的 `execution_isolation_firecracker.log`。确认 Guest `actrail-sb` 已就绪且起初未连接，随后 Host gateway 监听、Guest 显式连接成功，最后启动 xiaoO。按本轮沙箱标识对照文件操作和五类告警，检查 SQLite 与 subscriber 记录中的来源及附加字段。结束后检查 VM、gateway 和代理的清理结果。
