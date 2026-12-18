# Choose a deployment mode

Choose a deployment mode based on where the agent runs. If this is your first deployment and you run the agent directly on a server, start with a host deployment.

```mermaid
flowchart TD
    Start{"Where does the agent run?"}
    Start -->|"openEuler host"| Host["Host deployment<br/>Agent and daemon on the same host"]
    Start -->|"Docker / Podman container"| Docker["Container deployment<br/>Agent in the container connects to the host daemon"]
    Start -->|"Kata virtual container"| Kata["Virtual container deployment<br/>Agent and daemon use the guest kernel"]
```

| Deployment mode | Agent location | Collection daemon and records | What to prepare | Instructions |
| --- | --- | --- | --- | --- |
| Host | openEuler host | Same host | Kernel collection interfaces, programs, and service configuration | [Host deployment](host.md) |
| Container (Docker or Podman) | Container on the host | Host | Docker or Podman, a runtime image, and mounts for the control channel and agent directory | [Container deployment](container.md) |
| Virtual container (Kata) | Workload container inside a VM | The guest collects records and exports them to a receiver on the host | KVM, Kata, a guest kernel and image, networking, and a receiver | [Virtual container deployment](virtual_container.md) |

If you encounter problems, see [Common issues and troubleshooting](trouble_shooting.md).
