# Container deployment

The agent runs in a container. AcTrail collects and stores records on the host, where you can query them from the Web UI or CLI. The container connects to AcTrail on the host through a mounted socket.

After deployment, you should be able to complete a task with the agent in the container and view its activity in the host's Web UI. See [Verify the deployment](#verify-the-deployment).

```mermaid
flowchart LR
    subgraph Host["Docker / Podman host"]
        subgraph ContainerA["Workload container A"]
            CtlA["Task control<br/>actrailctl"]
            TaskA["Agent A and child processes"]
            CtlA -->|"Launch"| TaskA
        end
        subgraph ContainerB["Workload container B"]
            CtlB["Task control<br/>actrailctl"]
            TaskB["Agent B and child processes"]
            CtlB -->|"Launch"| TaskB
        end
        Sockets["Shared socket directory<br/>Control and TLS sync"]
        Daemon["Collection daemon<br/>actraild"]
        Store[("Records on the host")]
        View["Web UI / CLI"]
        CtlA -->|"Read-only mount"| Sockets
        CtlB -->|"Read-only mount"| Sockets
        Sockets --> Daemon
        TaskA -->|"Activity in the shared kernel"| Daemon
        TaskB -->|"Activity in the shared kernel"| Daemon
        Daemon -->|"Save"| Store
        Store -->|"Query results"| View
    end
```

## Requirements

- An openEuler 24.03 LTS host running on x86_64 or aarch64, with root access. For kernel requirements, see [Host requirements](host.md#requirements).
- Packages and images that match the host architecture. The host must have access to the openEuler repositories, Docker Hub, and the model service.
- The container must run as root and use host networking.
- Run the following host commands in the same **root Bash session** until instructed to enter the container.

## Dependencies and sources

| Dependency | Source and purpose |
| --- | --- |
| AcTrail RPM | [AcTrail releases](https://gitcode.com/openeuler/AcTrail/releases/latest/) provide the collection daemon, control tool, Web service, TLS runtime library, and plugins |
| Container engine (choose one) | From the openEuler repositories, install `moby-engine` and `moby-client` for Docker or `podman` for Podman |
| Workload base image | `docker.io/openeuler/openeuler:24.03-lts` provides the agent's runtime environment |
| xiaoO RPM | [xiaoO project](https://gitcode.com/openeuler/xiaoO). This example uses 0.2.3 |
| OpenCode and Claude Code (optional) | npm packages `opencode-ai@1.19.5` and `@anthropic-ai/claude-code@2.1.325` |

## Installation and configuration

### Install AcTrail and a container engine

First install AcTrail and the basic tools common to both engines, then choose a container engine.

#### Install AcTrail and the basic tools

Download the RPM for your host architecture from the AcTrail releases page above. Fill in the package directory and filename, then install the package. DNF installs the required runtime libraries automatically. Use `nodejs` and `npm` to install agents distributed through npm.

```bash
INPUT='<absolute path to the RPM directory>'
RPM_NAME='<AcTrail RPM filename>'
RPM="$INPUT/$RPM_NAME"
dnf install -y "$RPM"
dnf install -y nodejs npm \
  bash coreutils util-linux ca-certificates curl jq python3 bpftool
```

Run only one of the following two sets of commands. `CONTAINER_ENGINE` stores your choice for building the image and starting the container later.

#### Install Docker

Install Docker and start the service.

```bash
dnf install -y moby-engine moby-client
systemctl start docker
CONTAINER_ENGINE=docker
```

#### Install Podman

Podman is ready to use as soon as you install it.

```bash
dnf install -y podman
CONTAINER_ENGINE=podman
```

### Prepare the deployment directory and workload image

Use the container engine you selected to build the image. You will use this image to [start the workload container](#start-the-workload-container). The `SB` directory holds the configuration, data, and agent working directory for this deployment. To use a fixed location, replace the first line with `export SB='<absolute path to a new deployment directory>'`.

```bash
export SB=$(mktemp -d /var/tmp/actrail-container.XXXXXX)
install -d -m 0755 "$SB"
export CONF="$SB/host/actraild.conf"
export IMAGE=localhost/actrail-workload:24.03
WORKDIR="$SB/workspace"
install -d "$SB/build" "$SB/host" "$SB/run" "$SB/data" "$WORKDIR"
```

The following `Containerfile` works with Docker and Podman. The build pulls the base image and installs the tools and runtime libraries inside the container. The agent executable is mounted when the container starts.

```bash
cat > "$SB/build/Containerfile" <<'EOF'
FROM docker.io/openeuler/openeuler:24.03-lts
RUN dnf install -y bash ca-certificates curl nodejs npm python3 util-linux shadow \
    coreutils openssl-libs elfutils-libelf zlib libgcc \
    && groupadd -g 39000 actrail \
    && useradd -u 1000 -g 39000 -m actrail \
    && dnf clean all
CMD ["/bin/bash"]
EOF
"$CONTAINER_ENGINE" build -f "$SB/build/Containerfile" -t "$IMAGE" "$SB/build"
```

### Prepare the agent and mount directory

Choose an agent, install it on the host, and copy its executable to the mount directory. For npm installations, the host must have access to the npm registry and package download URLs.

**xiaoO** — Place the xiaoO 0.2.3 RPM for your host architecture in the `INPUT` directory and fill in the actual filename.

```bash
AGENT=xiaoo
AGENT_COMMAND=xiaoo
XIAOO_RPM_NAME='<xiaoO RPM filename>'
dnf install -y "$INPUT/$XIAOO_RPM_NAME"
install -D -m 0755 /usr/bin/xiaoo "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**OpenCode**

```bash
AGENT=opencode
AGENT_COMMAND=opencode.exe
npm install -g opencode-ai@1.19.5
install -D -m 0755 "$(npm root -g)/opencode-ai/bin/opencode.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
```

**Claude Code**

```bash
AGENT=claude
AGENT_COMMAND=claude.exe
npm install -g @anthropic-ai/claude-code@2.1.325
install -D -m 0755 "$(npm root -g)/@anthropic-ai/claude-code/bin/claude.exe" \
  "$SB/agents/$AGENT/$AGENT_COMMAND"
```

### Configure and start the host services

Set the data paths, enable file read and write statistics and directory enumeration, and redact the Authorization request header.

```bash
cat > "$SB/host/paths.toml" <<EOF
[control]
socket_path = "$SB/run/control.sock"
pid_file = "$SB/run/actraild.pid"
log_path = "$SB/host/actraild.log"
[storage.sqlite]
path = "$SB/data/actrail.sqlite"
[resource_profiling.storage.database.sqlite]
path = "$SB/data/resources.sqlite"
[file_observation.collection.read]
observed = true
counts = true
bytes = true
errors = true
[file_observation.collection.write]
observed = true
counts = true
bytes = true
errors = true
[file_observation.enumerate]
enabled = true
[payload.tls]
redaction_policy = "authorization-header"
sync_runtime_library_path = "/usr/bin/libactrail_tls_payload_probe_sync.so"
sync_event_socket_path = "$SB/run/tls-sync.sock"
[plugins.discovery]
directory = ["/usr/share/actrail/plugins"]
EOF
actrailctl init --output "$CONF" --patch "$SB/host/paths.toml"
actraild --config "$CONF" start
actrailweb --config "$CONF" --addr 127.0.0.1 --port 18869 &
```

Open `http://127.0.0.1:18869` in a browser on the host and go to the Traces page to view task records.

## Startup and verification

Start the container on the host using the selected engine. Then enter the container to configure the model and run the agent.

### Start the workload container

Use the control tool and TLS runtime libraries from the same AcTrail RPM as the host. Mount the configuration and sockets at their original paths. The container's `/workspace` maps to `WORKDIR` on the host.

```bash
TASK_NAME="actrail-$AGENT-$(date +%Y%m%d-%H%M%S)"
"$CONTAINER_ENGINE" run -d --name "$TASK_NAME" --user 0:0 --network host \
  --env "CONF=$CONF" --env "AGENT_COMMAND=$AGENT_COMMAND" \
  --env "TRACE=container-$TASK_NAME" \
  -v "$SB/host:$SB/host:ro" \
  -v "$SB/run:$SB/run:ro" \
  -v /usr/bin/actrailctl:/usr/bin/actrailctl:ro \
  -v /usr/bin/libactrail_tls_payload_probe_sync.so:/usr/bin/libactrail_tls_payload_probe_sync.so:ro \
  -v /usr/bin/libactrail_tls_payload_probe_sync-musl.so:/usr/bin/libactrail_tls_payload_probe_sync-musl.so:ro \
  -v "$SB/agents/$AGENT:/opt/agent:ro" \
  -v "$WORKDIR:/workspace:rw" \
  "$IMAGE" sleep infinity
"$CONTAINER_ENGINE" exec -it "$TASK_NAME" /bin/bash
```

### Launch the agent

In the **root Bash session inside the container**, follow the instructions for your agent to configure the model endpoint, model name, and API key. xiaoO uses `$HOME/.config/xiaoo/config.toml`, and OpenCode uses `$HOME/.config/opencode/opencode.json`. For Claude Code, follow its sign-in or model configuration instructions.

Once configured, launch the agent through AcTrail.

```bash
export PATH="/opt/agent:$PATH"
cd /workspace
actrailctl --config "$CONF" launch --name "$TRACE" \
  --host-ebpf required --seccomp-notify disabled "$AGENT_COMMAND"
```

### Verify the deployment

Complete a real task and exit the agent. Stay in the root Bash session inside the container to check the connection to the daemon.

```bash
actrailctl --config "$CONF" doctor
```

The command should report `storage_ready=true`. On the Traces page in the host's Web UI, find the task corresponding to `container-TASK_NAME` and open it. You should see the activity recorded for this task.
