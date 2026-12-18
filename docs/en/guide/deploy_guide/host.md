# Host deployment

AcTrail and xiaoO run on the same host, which stores the records locally.

After deployment, you should be able to launch xiaoO through AcTrail, complete a task, and query its command activity and model interactions locally. See [Verify the deployment](#verify-the-deployment).

## Requirements

- An openEuler 24.03 LTS host running on x86_64 or aarch64, with RPMs that match the host architecture.
- Root access, kernel BTF, tracefs, and the permissions required for the collection features you select.
- openEuler repositories configured for your OS version, with access to RPM downloads and the model service.
- The AcTrail package for your host architecture from the releases page. Check the RPM metadata for the version. The examples use xiaoO 0.2.3.

## Dependencies and sources

| Dependency | Source | Purpose |
| --- | --- | --- |
| AcTrail RPM | [AcTrail releases](https://gitcode.com/openeuler/AcTrail/releases/latest/) | Installs AcTrail programs, runtime libraries, and plugins |
| xiaoO RPM | [xiaoO project](https://gitcode.com/openeuler/xiaoO) | Installs the agent used in this example |
| Runtime libraries such as glibc, OpenSSL, and libelf | openEuler 24.03 repositories for the host OS | DNF installs these libraries as RPM dependencies |
| Bash, coreutils, util-linux, curl, ca-certificates | openEuler repositories | Run deployment commands, create directories, and access HTTPS services |

The AcTrail RPM includes the following key programs and files.

| Component | Location and purpose |
| --- | --- |
| `actraild` | The collection daemon at `/usr/bin/actraild` |
| `actrailctl` | `/usr/bin/actrailctl` generates configuration files, checks the daemon, and launches tasks |
| `actrailviewer` and `actrailweb` | The query tool and Web service in `/usr/bin/` |
| TLS capture runtime library | `/usr/bin/libactrail_tls_payload_probe_sync{,-musl}.so` from the same RPM version as the programs |
| Plugins | Located in `/usr/share/actrail/plugins/` and enabled through configuration |

## Installation and configuration

Run the following commands in the same **root Bash session** on the host.

### Install the basic tools

Install the deployment tools from the openEuler repositories. The subsequent `dnf install` command automatically installs the runtime libraries for AcTrail and xiaoO.

```bash
dnf install -y bash coreutils util-linux curl ca-certificates
```

### Prepare the deployment directory and packages

Download the AcTrail and xiaoO RPMs for your host architecture from the sources in the dependency table and place them in the same directory. Fill in the actual directory and filenames. Set `SB` to a new directory for this deployment.

```bash
INPUT='<absolute path to the RPM directory>'
RPM_NAME='<AcTrail RPM filename>'
XIAOO_RPM_NAME='<xiaoO RPM filename>'
RPM="$INPUT/$RPM_NAME"
XIAOO_RPM="$INPUT/$XIAOO_RPM_NAME"
SB=/opt/actrail-host
CONF="$SB/host/actraild.conf"
WORKDIR="$SB/workspace"
umask 022
install -d "$SB/host" "$SB/run" "$SB/data" "$WORKDIR"
```

### Install AcTrail and the agent

First check the package names, versions, and architectures. The package names should be `AcTrail` and `xiaoO`, and the architectures should match the output of `uname -m`.

```bash
uname -m
rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$RPM" "$XIAOO_RPM"
dnf install -y "$RPM" "$XIAOO_RPM"
rpm -q AcTrail xiaoO
```

### Configure the collection daemon

Set the storage directory and socket paths, enable file read and write statistics and directory enumeration, and redact the Authorization request header.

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
[file_observation.collection.write]
observed = true
counts = true
bytes = true
[file_observation.enumerate]
enabled = true
[payload.tls]
redaction_policy = "authorization-header"
sync_event_socket_path = "$SB/run/tls-sync.sock"
EOF
actrailctl init --output "$CONF" --patch "$SB/host/paths.toml"
```

All other settings retain their defaults. If `CONF` already exists, review the current configuration first and avoid overwriting it directly. For configuration basics, see [Using AcTrail](../user_guide/user_guide.md#configuration).

## Startup and verification

### Start the collection daemon

```bash
actraild --config "$CONF" start
```

### Launch the agent

Follow the xiaoO documentation to sign in and configure the model and API key for the current user. Then launch the agent.

```bash
cd "$WORKDIR"
actrailctl --config "$CONF" launch --host-ebpf required --seccomp-notify disabled xiaoo
```

Note the trace ID in the startup message `trace <ID> entered ...`. You will need it to query the records.

### Verify the deployment

Complete a real task in the agent, then exit the agent. In the original host terminal, check the daemon and records. Replace `<TRACE_ID>` with the trace ID printed at startup.

```bash
actrailctl --config "$CONF" doctor
actrailviewer --config "$CONF" traces
actrailviewer --config "$CONF" actions --trace-id '<TRACE_ID>'
```

`doctor` should report `storage_ready=true`. The query results should include the task's command activity and model interactions.

### Start the Web UI (optional)

In the original host terminal, start the Web service in the background and open `http://127.0.0.1:18869/`.

```bash
actrailweb --config "$CONF" --addr 127.0.0.1 --port 18869 &
WEB_PID=$!
```

For remote access, set up SSH port forwarding on your computer, then open the same address.

```bash
ssh -N -L 18869:127.0.0.1:18869 '<SSH_USER>@<HOST>'
```

## Stop and uninstall AcTrail

Exit the agent first. If you started the Web service, run `kill "$WEB_PID"` in the original host terminal. Then stop the collection daemon.

```bash
actraild --config "$CONF" stop
actraild --config "$CONF" status
```

Once you confirm that the daemon has stopped, back up `SB` and any other data you need to keep at the configured paths. Save the main SQLite file together with its WAL and SHM files. Uninstall AcTrail once no instances are using it.

```bash
dnf remove AcTrail
rpm -q AcTrail
```

Removing the RPM leaves the deployment directory created here intact. Keep the records and the agent's working directory as needed.
