# 回归测试

需要 Python 3.11 或更高版本。

## 运行入口

| 操作 | 命令 |
| --- | --- |
| 列出测例 | `python3 tests/e2e/regression/test_all.py --list` |
| 运行默认集合 | `sudo -E python3 tests/e2e/regression/test_all.py` |
| 运行指定测例 | `sudo -E python3 tests/e2e/regression/test_all.py --case probe_claude_llm` |
| 查看参数 | `python3 tests/e2e/regression/test_all.py --help` |
| 独立运行 | `sudo -E python3 tests/e2e/regression/<测例目录>/run_e2e.py` |

## 常用参数

| 参数 | 用途 |
| --- | --- |
| `--case NAME` | 选择测例，可重复指定 |
| `--bin-dir PATH` | 指定非 Kata 用例的 AcTrail 二进制目录 |
| `--profile PATH` | 只为非 Kata 用例加载指定 JSON 配置 |
| `--fail-fast` | 首个失败后停止 |
| `--no-cleanup` | 保留运行数据和日志 |
| `--log-dir PATH` | 指定日志目录 |
| `--work-root PATH` | 指定运行目录 |

## 结果

| 结果 | 含义 |
| --- | --- |
| 通过 | 测例检查通过 |
| 失败 | 执行或检查失败，详细原因见日志 |
| 跳过 | 未满足运行条件，输出中显示原因 |

非 Kata 用例的日志位于 `<log-dir>/<case>.log`，使用 `--no-cleanup` 保留。

## Kata 回归

在仓库根目录使用具备项目构建工具链的 Linux root 环境，Python 版本须为 3.11 或更高。仅选择下列 Kata 用例时，执行器按需用 Cargo 构建当前工作区的程序，不运行系统安装脚本。混跑其他用例仍会调用 `scripts/install-release.sh`，可能写入系统目录。两种模式都根据本轮 Cargo 输出选择 Kata 程序，支持 `target/release` 和显式本机目标的 `target/<host-triple>/release`。构建输出缺失、跨平台或来自多个目录时停止。实际目录见 `kata_bin_dir`。只列出用例可使用 `--list`，无需 root、机器配置或 KVM。

### 首次配置

只在回归机上复制一次[配置模板](../common/kata_runtime/kata-test.toml.example)。核对文件中的绝对路径，切换分支和工作目录可共用这份配置。普通部署不需要这个文件。

```bash
if [ ! -e /etc/actrail/kata-test.toml ]; then
  install -D -m 0600 tests/e2e/common/kata_runtime/kata-test.toml.example /etc/actrail/kata-test.toml
fi
test -r /dev/kvm && test -w /dev/kvm
ctr -n default images ls -q | grep -Fx docker.io/library/actrail-openeuler-workload:24.03
```

- `runtime` 的格式为 `io.containerd.<handler>.v2`，默认值为 `io.containerd.kata332.v2`。执行器先校验格式再探测 KVM。格式错误时报告 `FAILED`，并指出配置文件、字段和错误值。
- 基础和并发按 `backend` 选用 `stratovirt` 或 `cloud-hypervisor`。隔离用例固定使用各自的后端。只需配置要用的后端。检查 containerd、Kata runtime、匹配的 shim、VMM 和共享文件系统所需的 virtiofsd。x86_64 的 StratoVirt 在 `[stratovirt]` 中指定 `vmlinuz`，Cloud Hypervisor 和 aarch64 使用 `vmlinux`。执行器优先使用 `kata_prefix/bin/kata-runtime`，再从 `/usr/local/bin` 查找安装器创建的版本化 shim 别名，随后补充所选 VMM、virtiofsd 的目录和登录 PATH。三类用例均在启动前核对 shim 版本，并记录解析出的程序路径。
- `image_source`、`kernel` 和可选的 `config_source` 按公共配置、后端段、角色段的顺序覆盖。通常 Base 与 Data 共用一份镜像。要分开时只在 `[base]` 或 `[data]` 覆盖不同的字段。并发只读 Data。隔离优先读取 `isolation_image_source`，忽略角色覆盖。
- Data 内核旁需要匹配的 `<内核文件名>.config` 或 `config-<版本>`，用于检查 BTF 和 eBPF 能力。StratoVirt 和 Cloud Hypervisor 回归只检查 containerd 的 `default` 命名空间中已有的 workload 镜像，忽略 `workload_image_archive`，不会自动导入或拉取。缺少镜像时按[源码部署手册](../../../docs/zh/operations/deployment/virtual_container.md)第 3.7 节构建并导入。
- 并发和隔离需要 `xiaoo` 指向可执行文件。Firecracker 另外需要 jailer、devmapper 和[单平台 workload 归档](execution_isolation_firecracker/v2/README.zh.md#手动测试)。镜像更新后需重新导出该归档。

### 日常执行

单跑基础回归使用 `python3.11 tests/e2e/regression/test_all.py --case virtual_container`。全部五项可以一次选择，按需删去不测的 `--case` 行。

```bash
python3.11 tests/e2e/regression/test_all.py \
  --case virtual_container \
  --case virtual_container_xiaoo_concurrency \
  --case execution_isolation_stratovirt \
  --case execution_isolation_cloud_hypervisor \
  --case execution_isolation_firecracker \
  --log-dir "$PWD/local/kata/logs" --color never
```

首次运行会在 `local/kata/test-artifacts/<摘要>/` 生成所需制品。之后会校验并复用，输入变化或制品损坏时重新构建。无需手动准备包、传入 `--profile` 或激活部署链接。回归包只使用本轮构建的 TLS 探针，忽略输出目录中残留的可选 musl 探针。基础回归先执行部署契约和模拟 `ctr` 的生命周期检查，再用两台先后启动的 VM 分别验证 Base 和 Data。

### 日志和结果

控制台的 `kata_logs=` 指向本轮唯一目录。默认在 `/tmp/actrail-regression/logs/` 下，上述命令改为 `local/kata/logs/`。单跑和混跑都会在 `release.log` 中记录 Kata 构建信息。缺少 Git 或仓库元数据时，日志会记录原因并标注 `source_commit=unknown`。检查 `release.log` 和各个 `<case>.log` 中的构建结果、`artifact_cache`、摘要、阶段和清理记录。默认保留这些日志，同时清理 VM、进程和工作目录。`--no-cleanup` 可保留执行器创建的用例目录。场景内部依然关闭 VM、子进程和网络命名空间。

没有机器配置或缺少外部虚拟化能力时会跳过，并在日志中说明原因。devmapper 不可用只影响 Firecracker。已配置的必填项缺失、路径错误、构建或断言失败、清理失败均需修复后重跑。应逐项确认结果，退出码为零也可能包含跳过项。

回归制品在 `local/kata/test-artifacts/` 下跨轮次复用。清理旧包前应停止相关回归，确认没有进程、挂载或配置引用相应的摘要目录。损坏包、旧备份和归属不明的文件需要人工核实。保留正在使用的版本和原始输入。

## 测例操作文档

| 测例 | 中文操作文档 |
| --- | --- |
| `checkpoint_btrfs` | [`checkpoint_btrfs/README.zh.md`](checkpoint_btrfs/README.zh.md) |
| `probe_claude_llm` | [`probe_claude_llm/README.zh.md`](probe_claude_llm/README.zh.md) |
| `probe_claude_mcp` | [`probe_claude_mcp/README.zh.md`](probe_claude_mcp/README.zh.md) |
| `probe_codex_llm` | [`probe_codex_llm/README.zh.md`](probe_codex_llm/README.zh.md) |
| `probe_codex_mcp` | [`probe_codex_mcp/README.zh.md`](probe_codex_mcp/README.zh.md) |
| `probe_dcode_llm` | [`probe_dcode_llm/README.zh.md`](probe_dcode_llm/README.zh.md) |
| `probe_pi_llm` | [`probe_pi_llm/README.zh.md`](probe_pi_llm/README.zh.md) |
| `probe_qodercli_llm` | [`probe_qodercli_llm/README.zh.md`](probe_qodercli_llm/README.zh.md) |
| `probe_xiaoo_llm` | [`probe_xiaoo_llm/README.zh.md`](probe_xiaoo_llm/README.zh.md) |
| `command_policy_xiaoo` | [`command_policy_xiaoo/README.zh.md`](command_policy_xiaoo/README.zh.md) |
| `virtual_container` | [`virtual_container/README.zh.md`](virtual_container/README.zh.md) |
| `virtual_container_xiaoo_concurrency` | [`virtual_container_xiaoo_concurrency/README.zh.md`](virtual_container_xiaoo_concurrency/README.zh.md) |
| `sandbox_resource_alert_host` | [`sandbox_resource_alert_host/README.zh.md`](sandbox_resource_alert_host/README.zh.md) |
| `sandbox_oom_killed_alert_host` | [`sandbox_oom_killed_alert_host/README.zh.md`](sandbox_oom_killed_alert_host/README.zh.md) |
| `resource_metrics_cgroup` | [`resource_metrics_cgroup/README.zh.md`](resource_metrics_cgroup/README.zh.md) |
| `resource_storage_retention` | [`resource_storage_retention/README.zh.md`](resource_storage_retention/README.zh.md) |
| `execution_isolation_firecracker` | [`execution_isolation_firecracker/v2/README.zh.md`](execution_isolation_firecracker/v2/README.zh.md) |
| `execution_isolation_stratovirt` | [`execution_isolation_stratovirt/v2/README.zh.md`](execution_isolation_stratovirt/v2/README.zh.md) |
| `execution_isolation_cloud_hypervisor` | [`execution_isolation_cloud_hypervisor/v2/README.zh.md`](execution_isolation_cloud_hypervisor/v2/README.zh.md) |
| `container_auto` | [`container_auto/README.zh.md`](container_auto/README.zh.md) |
| `container_agent_xiaoo` | [`container_agent_xiaoo/README.zh.md`](container_agent_xiaoo/README.zh.md) |
| `semantic_action_boundaries` | [`semantic_action_boundaries/README.zh.md`](semantic_action_boundaries/README.zh.md) |
| `otel_jsonl_action_filter` | [`otel_jsonl_action_filter/README.zh.md`](otel_jsonl_action_filter/README.zh.md) |
| `otel_http` | [`otel_http/README.zh.md`](otel_http/README.zh.md) |
| `project_subagent_trajectory` | [`project_subagent_trajectory/README.zh.md`](project_subagent_trajectory/README.zh.md) |
| `plugin_activity_anomaly` | [`activity_anomaly/README.zh.md`](activity_anomaly/README.zh.md) |
| `alert_forwarding` | [`alert_forwarding/README.zh.md`](alert_forwarding/README.zh.md) |
| `tool_consecutive_failure_alert` | [`tool_consecutive_failure_alert/README.zh.md`](tool_consecutive_failure_alert/README.zh.md) |
| `context_compact` | [`context_compact/README.zh.md`](context_compact/README.zh.md) |

## 添加测例

在测例目录的 `case.py` 定义 `TestCase` 的具体子类，声明唯一的 `case_id` 和 `description`，并实现构造函数与 `run()`。元类在导入时自动登记，Factory 按 `case_id` 找到测例类并调用构造函数。`case.py` 可以 re-export 子目录里的具体类。

所有测例通过同一个构造接口接收运行目录（`Case(directories: TestRunDirectories)`）。目录信息包含仓库目录（`repo`）、AcTrail 二进制目录（`bin_dir`）和本测例工作目录（`work_dir`）。测例在内部结合目录、环境变量和默认值构造自己的配置，配置解析由所属测例的 Config 类负责。Factory 传递目录信息，测例配置字段的变化由测例内部处理。

总入口自动导入各测例目录的 `case.py`。新测例默认加入默认集合，需要显式选择运行的测例设置 `default_enabled = False`。`--list` 列出全部登记测例，`--case` 按 `case_id` 选择。

测例标识是抽象接口（`TestCase.case_id`），具体测例通过类属性实现。元类只登记已实现全部抽象接口的类。抽象基类可保留未实现的接口，由具体子类补齐。重复标识会使启动失败。采集、查询等工具类以及由测例调用的场景对象按各自职责实现，无须继承 `TestCase`。

执行按 `case_id` 排序，`skip_if_skipped` 声明的前置测例排在使用它的测例之前。显式选择测例时只运行所选集合，跳过传播依据本次已完成的结果。

### 选择与启动 Agent

需要自动选择 Agent 的测例调用 `AgentFactory.auto(repo, test_context)`。Factory 按候选顺序查找程序，通过真实模型请求检查可用性，返回第一个可用的 Agent 实例。用 `kinds` 指定候选类型及顺序。所有候选均不可用时返回 `None`，测例据此报告跳过（`SKIPPED`）。测试目标指定了 Agent 类型时，直接使用 `AgentFactory.xiaoo(...)` 等构造入口。

同一次回归运行复用可用性检查的成功与失败结果（`AgentAvailability`）。结果按 Agent 类型和可执行路径索引，测试上下文结束后释放。该次运行期间保持模型与认证配置稳定。每轮任务创建新的 Agent 实例，共享同一测试上下文中的可用性结果。

### 设置工具权限与轮次

根据场景需要，在一次受观测启动的配置（`LaunchOptions`）中设置工具权限和轮次上限，并通过 `runtime.launch_scope(options)` 应用。

| 场景要求 | 启动配置 |
| --- | --- |
| 只读取和检索文件 | `tool_access=ToolAccess.READ_ONLY` |
| 允许修改文件 | `tool_access=ToolAccess.WRITABLE` |
| 完成纯文本任务 | `tool_access=ToolAccess.NONE` |
| 设置模型轮次上限 | `max_turns` 为正整数 |
| 沿用 Agent 构造参数 | 对应字段为 `None`，也是未设置时的值 |

显式设置的启动选项覆盖适配器中对应的工具或轮次参数，作用域退出后恢复外层配置。各 Agent 按 CLI 实际支持的能力应用选项。需要强制限制工具或轮次的测例，应选择能够应用相应限制的 Agent。

#### Agent 能力对应

| Agent | 只读工具 | 可写工具 | 无工具 | 最大轮次 |
| --- | --- | --- | --- | --- |
| XiaoO | `file_read`、`glob`、`grep` | CLI 默认工具 | `--no-tools` | `--max-turns` |
| Claude | `Read`、`Glob`、`Grep` | 默认工具 | 空工具集合 | `--max-turns` |
| Pi | `read`、`grep`、`find`、`ls`，关闭 MCP | 内置工具集合 | `--no-tools`，关闭 MCP | CLI 默认 |
| Codex | `read-only` sandbox | `workspace-write` sandbox | CLI 默认 | CLI 默认 |
| Qoder CLI | `Read`、`Glob`、`Grep` | 默认工具 | 空工具集合 | CLI 默认 |
| Dcode | CLI 默认 | CLI 默认 | CLI 默认 | 单次非交互模式支持 `--max-turns` |
| OpenCode | CLI 默认 | CLI 默认 | CLI 默认 | CLI 默认 |
| Grok ACP | CLI 默认 | CLI 默认 | CLI 默认 | CLI 默认 |

表中的 CLI 默认表示适配器沿用该 CLI 的现有行为。
