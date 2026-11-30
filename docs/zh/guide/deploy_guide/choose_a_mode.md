# 部署方式选择

根据 Agent 的运行位置选择部署方式。首次部署、直接在服务器使用 Agent 时，可从主机方式开始。

```mermaid
flowchart TD
    Start{"Agent 在哪里运行？"}
    Start -->|"openEuler 主机"| Host["主机部署<br/>Agent 与采集服务在同一主机"]
    Start -->|"Docker / Podman 容器"| Docker["容器部署<br/>容器内 Agent 接入宿主采集服务"]
    Start -->|"Kata 虚机容器"| Kata["虚机容器部署<br/>Agent 与采集服务使用 Guest 内核"]
```

| 部署方式 | Agent 运行位置 | 采集服务与记录位置 | 主要准备 | 部署入口 |
| --- | --- | --- | --- | --- |
| 主机 | openEuler 主机 | 同一主机 | 内核采集接口、程序与服务配置 | [主机部署](host.md) |
| 容器（Docker，也支持 Podman） | 宿主机上的容器 | 宿主机 | Docker 或 Podman、运行镜像、控制通道和 Agent 目录挂载 | [容器部署](container.md) |
| 虚机容器（Kata） | 虚拟机内的工作负载容器 | Guest 内采集，向宿主接收端外送记录 | KVM、Kata、Guest 内核与镜像、网络和接收端 | [虚机容器部署](virtual_container.md) |

遇到问题时，查阅[常见问题和故障排查](trouble_shooting.md)。
