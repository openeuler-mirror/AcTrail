# 常见问题和故障排查

先按故障现象选择检查入口，再确认命令应在宿主机、Guest 还是工作负载容器中执行。命令中的目录和变量使用本次部署的实际值；Kata 的内核与采集服务需要在 Guest 中检查。

| 现象 | 检查入口 |
| --- | --- |
| RPM 安装失败、动态库缺失或配置不一致 | [软件包与配置](#软件包与配置) |
| 采集服务连接失败、启动异常或采集能力不足 | [采集服务](#采集服务) |
| Agent 无法启动、模型连接或认证失败 | [启动与模型配置](#启动与模型配置) |
| Docker/Podman 容器退出或无法接入宿主服务 | [普通容器接入](#普通容器接入) |
| Kata 虚拟机启动、共享 socket 或记录外送异常 | [虚机容器](#虚机容器) |
| Web 页面打不开或读取记录失败 | [页面访问](#页面访问) |

## 软件包与配置

- **RPM 安装或动态库错误**：核对软件包架构、系统版本和软件源；用 `ldd <程序路径>` 定位缺失的运行库。
- **配置不一致**：采集服务与客户端需使用同一实例的配置；程序、TLS 运行库和插件使用同一 RPM 版本。

## 采集服务

在主机或容器宿主机的 root 终端，填写部署时的实际目录：

```bash
SB='<本次部署目录的绝对路径>'
CONF="$SB/host/actraild.conf"
actrailctl --config "$CONF" doctor
tail -n 50 "$SB/host/actraild.log"
```

`doctor` 应报告 `storage_ready=true`。连接失败时，检查采集进程、配置中的 socket 路径和目录权限；启动失败时先处理日志中的首个错误。

Kata Guest 中使用 `journalctl -u actraild.service -n 50 --no-pager` 查看采集服务日志。

### 内核与权限检查

日志或诊断提示内核采集能力或权限问题时，在采集服务所在系统的 root 终端执行；Kata 需要进入 Guest：

```bash
id -u
test -r /sys/kernel/btf/vmlinux && echo BTF_OK
findmnt -t tracefs
```

- `id -u` 应为 `0`，BTF 检查应输出 `BTF_OK`；缺少 BTF 时，使用带 BTF 的内核。
- `findmnt` 应显示 tracefs。未挂载时执行 `mount -t tracefs tracefs /sys/kernel/tracing`。
- 仍提示权限不足时，检查 tracefs 是否可写，以及日志中指出的能力限制或系统安全策略。

## 启动与模型配置

- **找不到程序**：检查 Agent 是否安装；容器中检查 `/opt/agent` 挂载和 `PATH`。
- **模型连接或认证失败**：在实际运行用户下核对模型地址、API key 和代理设置。主机、Docker/Podman 示例使用 root，Kata 工作负载使用 `actrail` 用户。
- **工作目录不可写**：检查挂载是否可写，目录属主是否与实际运行用户匹配。

## 普通容器接入

下面以 Docker 为例。Podman 使用相同排查思路，将 `docker` 命令替换为 `podman`。

- **容器退出**：用 `docker logs <容器名>` 查看原因。
- **无法连接宿主服务**：配置和 socket 目录应按宿主原路径挂载，并允许容器用户访问。
- **程序或运行库缺失**：检查 `actrailctl`、TLS 运行库和 Agent 程序的挂载，以及容器内动态库。

## 虚机容器

| 现象 | 主要检查项 |
| --- | --- |
| VM 无法启动 | 查看 `journalctl -u containerd -n 50 --no-pager`，核对 KVM、Kata shim，以及 `$SB/$MODE/configuration-data.toml` 中的程序、内核和镜像路径；`MODE` 为 `network` 或 `vsock` |
| 等待 socket 超时或权限被拒绝 | 在 Guest 检查 `actraild.service`；Guest 与容器的 `actrail` 组 GID 应一致，共享目录权限为 0750，socket 权限为 0660 |
| 模型网络或 CNI 外送不通 | 核对网桥、网段、防火墙、代理变量和 Squid 允许的域名；外送还需核对 Collector 监听地址与插件端点 |
| StratoVirt 的 vsock 外送失败 | 查看宿主 `ss -l --vsock -p` 和 `$SB/vsock.log`，核对转发端口 |
| CH 的 vsock 外送失败 | 检查 `actrail-vsock-host-cloud-hypervisor-reconcile.path`、对应 VM 的转发服务日志及 `clh.sock_<端口>` Unix socket |
| 服务正常但查不到记录 | 完成一次实际任务后，按本次 Trace 名称（`MODE-TASK_NAME`）查找记录；查看 `$SB/collector/service.log` 和 Guest 插件日志 |

两种 vsock 方式都需要 Guest 转发服务，可用 `journalctl -u actrail-vsock-guest-bridge.service -n 50 --no-pager` 查看日志。

## 页面访问

- **无法打开页面**：检查 Web 进程、监听端口和端口占用；远程访问 `127.0.0.1` 上的 Web 服务时，需要 SSH 端口转发。
- **记录或数据库异常**：Web 与采集服务使用同一配置，并具备数据库读取权限。
