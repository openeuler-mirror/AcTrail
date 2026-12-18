# Using AcTrail

## Introduction

AcTrail provides system-level observability and governance for AI agents on Linux. It traces process, file, network, and standard I/O activity and model conversations for agents and their child processes. It can export traces to external observability and operations systems using the standard OpenTelemetry Protocol (OTLP). It also supports policy enforcement and plugin extensions.

AcTrail provides four command-line tools. Running the commands requires `sudo` privileges.

| Tool | Purpose |
| --- | --- |
| `actraild` | Background daemon that collects traces, enforces policies, stores data locally, and manages plugins |
| `actrailctl` | Generates configuration files, launches processes under observation, queries active traces, and checks runtime status |
| `actrailviewer` | Queries trace details and host and workload resource samples, and exports traces as JSON or OTLP JSON |
| `actrailweb` | Local Web UI for trace analysis, statistical reports, and plugin management |

If you have already deployed AcTrail, start with [Everyday use](#everyday-use). Add `--config '<path to the configuration file for this instance>'` after the tool name to reuse your deployment configuration. For standard containers, the collection daemon and query tools run on the host. In Kata workloads, continue to use `actrail_ctl` as defined in [Virtual container deployment](../deploy_guide/virtual_container.md#startup-and-verification) for startup and diagnostics.

## Quick start

Follow these steps on the command line to initialize the default configuration, start the daemon, run a single test command, and inspect your first trace.

### 1. Generate the default configuration

Generate the default configuration file at `/etc/actrail/actraild.conf`.

```bash
sudo actrailctl init
```

If the file already exists and you need to regenerate it, add `--force`.

```bash
sudo actrailctl init --force
```

### 2. Start the daemon and check its status

Start the daemon in the background.

```bash
sudo actraild start
```

Check the daemon's status.

```bash
sudo actraild status
```

Check that the control plane and local storage are ready.

```bash
sudo actrailctl doctor
```

If the output includes `storage_ready=true`, the daemon is ready.

### 3. Run a command under observation

Run a test command to verify data collection.

```bash
sudo actrailctl launch --name quickstart -- bash -lc 'echo ACTRAIL_QUICKSTART_OK; id >/dev/null; ls /etc/hosts >/dev/null'
```

The terminal prints `trace trace-<N> entered Active` and `ACTRAIL_QUICKSTART_OK`. In subsequent queries, replace `<TRACE_ID>` with either the number `<N>` or the full ID `trace-<N>`.

### 4. View the results

List the recorded traces.

```bash
sudo actrailviewer traces
```

Replace `<TRACE_ID>` with the trace ID to view the trace summary.

```bash
sudo actrailviewer summary --trace-id <TRACE_ID>
```

View the processes in the trace.

```bash
sudo actrailviewer processes --trace-id <TRACE_ID>
```

View semantic actions.

```bash
sudo actrailviewer actions --trace-id <TRACE_ID>
```

View diagnostic records.

```bash
sudo actrailviewer diagnostics --trace-id <TRACE_ID>
```

### 5. Stop the daemon

```bash
sudo actraild stop
```

`actraild stop` waits for active traces to finish and data to be written to disk before exiting.

## Everyday use

This section covers four everyday tasks. You can track agents and processes, use the Web UI, query and export data with the CLI, and manage the daemon.

### Track agents and processes

`actrailctl launch` registers a trace before running the target command and observes the new process and its descendants. When the target command exits, `launch` asks the daemon to finalize the trace and returns the command's exit status.

#### Launch an agent

In the target working directory, replace `<AGENT_COMMAND>` with the agent's launch command and specify a trace name.

```bash
sudo actrailctl launch --name <NAME> -- <AGENT_COMMAND>
```

Supported agents include xiaoO, Pi, Claude Code, Codex CLI, OpenCode, Grok, deepagents-code, Qoder CLI, zcode, and openclaw.

#### Query active traces

While the agent is running, open another terminal to list the traces the daemon is currently tracking.

```bash
sudo actrailctl list-traces
```

Filter active traces by name.

```bash
sudo actrailctl list-traces --name <NAME>
```

After the agent exits, run `actrailviewer traces` to view the recorded traces, then query the details by trace ID.

### Use the Web UI

Use the Web UI to analyze traces interactively, view statistical reports, and manage plugins.

#### Workspaces

| Group | Workspace | Main features |
| --- | --- | --- |
| Observe | Dashboard | Check daemon and Web service status, the active trace count, task and token trends, usage share by model, and the latest alerts |
| Observe | Stats | View Agent Overview, LLM Requests (Overview, Token Consumption, Latency, Compare, Settings), Time Attribution, and Alerts |
| Observe | Traces | Inspect a single trace under Execution (Flame Graph, Actions, LLM Trajectory, Commands, Processes, Process Tree, Time & Waterfall), Activity (Timeline, Events, Files, Network, Payloads, Resources), and Health (Alerts, Diagnostics) |
| Control | Config | View the startup snapshot and edit and save the current configuration |
| Control | Plugins | Scan discovery directories, load and unload plugins, validate and update plugin configurations, and run plugin commands |

#### Start and access the Web UI

Start the local Web service with the default configuration file `/etc/actrail/actraild.conf`. It listens on `127.0.0.1:18080`.

```bash
sudo actrailweb
```

Open `http://127.0.0.1:18080` in a browser and select **Traces** in the left navigation pane to view the flame graph, process tree, timeline, file activity, network requests, command execution, and resource usage. To stop the Web service, press `Ctrl+C` in the terminal running `actrailweb`.

![Traces workspace in the Web UI](./pictures/web_ui_trace_flame_graph.png)

Specify the listening address and port.

```bash
sudo actrailweb --addr <ADDR> --port <PORT>
```

To browse a SQLite file offline in read-only mode without a configuration file, provide all four arguments.

```bash
sudo actrailweb \
  --storage-path <STORAGE_PATH> \
  --addr <ADDR> \
  --port <PORT> \
  --request-read-timeout-ms <MS|disabled>
```

### Query and export data with the CLI

In addition to viewing trace summaries, you can use `actrailviewer` to filter trace details, inspect resource metrics, and export traces for offline use.

#### Query trace details

Filter semantic actions by type. You can specify `--kind` multiple times with values such as `llm.call` and `command.invocation`.

```bash
sudo actrailviewer actions --trace-id <TRACE_ID> --kind <KIND>
```

View the underlying events.

```bash
sudo actrailviewer events --trace-id <TRACE_ID> --head <N>
```

View network events.

```bash
sudo actrailviewer network --trace-id <TRACE_ID> --head <N>
```

#### View resource metrics

View host CPU and memory samples.

```bash
sudo actrailviewer host-resources --limit <N>
```

View workload resource samples for a single trace.

```bash
sudo actrailviewer workload-resources --trace-id <TRACE_ID> --limit <N>
```

#### Export traces for offline use

Export a relationship graph in JSON format.

```bash
sudo actrailviewer export-json \
  --trace-id <TRACE_ID> \
  --output <OUTPUT_PATH>
```

Export in OpenTelemetry OTLP JSON format.

```bash
sudo actrailviewer export-otel \
  --trace-id <TRACE_ID> \
  --output <OUTPUT_PATH>
```

### Manage the daemon

The following commands read `/etc/actrail/actraild.conf` by default. To use a custom configuration file, add `--config <PATH>` to the command. Use `start`, `status`, and `stop` as shown in “Quick start.”

| Command | Behavior |
| --- | --- |
| `actraild start` | Starts the daemon in the background and returns when the control socket and local storage are ready |
| `actraild run` | Runs the daemon in the foreground so you can inspect output or debug it |
| `actraild status` | Prints the daemon's status and PID |
| `actraild restart` | Shuts down gracefully, reloads the configuration, and starts the daemon again |
| `actraild stop` | Stops accepting new requests and waits for traces and alerts to be written to disk before exiting |
| `actrailctl clean` | Deletes local runtime artifacts at the configured paths. Stop the daemon first |

Restart the daemon.

```bash
sudo actraild restart
```

Run the daemon in the foreground.

```bash
sudo actraild run
```

After stopping the daemon, remove local runtime artifacts.

```bash
sudo actrailctl clean
```

## Configuration

AcTrail uses `/etc/actrail/actraild.conf` by default. This section explains how to generate the configuration file and describes its 23 settings.

### Generate and edit the configuration file

Generate the default configuration file at `/etc/actrail/actraild.conf`.

```bash
sudo actrailctl init
```

**After upgrading AcTrail, you must run `sudo actrailctl init -f` to regenerate the configuration file.** This command overwrites the existing configuration.

The generated file contains the following default settings.

```toml
[control]
socket_path = "/run/actrail/control.sock"
pid_file = "/run/actrail/actraild.pid"
log_path = "/var/log/actrail/actraild.log"
diagnostic_log_level = "info"

[storage.sqlite]
path = "/var/lib/actrail/actrail.sqlite"
busy_timeout_ms = 5000

[web]
listen_addr = "127.0.0.1:18080"

[plugins.discovery]
directory = [
    "~/.actrail/plugins",
    "/usr/share/actrail/plugins",
]

[payload.tls]
redaction_policy = "disabled"
sync_event_socket_path = "/run/actrail/tls-sync.sock"

[payload.stdio]
redaction_policy = "disabled"

[payload.socket]
redaction_policy = "disabled"

[file_observation.collection.read]
observed = false
counts = false
bytes = false

[file_observation.collection.write]
observed = false
counts = false
bytes = false

[file_observation.bulk_read]
enabled = true

[file_observation.enumerate]
enabled = false

[resource_profiling.collection.workload.cgroup.v1.managed]
root_name = "actrail"

[resource_profiling.collection.workload.cgroup.v2.managed]
root = "/sys/fs/cgroup/actrail"

[resource_profiling.storage.database.sqlite]
path = "./actrail-resources.sqlite"
```

Edit and save the settings on the **Config** page in the Web UI, or edit `/etc/actrail/actraild.conf` directly. Restart `actraild` and `actrailweb` for the changes to take effect.

### Configuration reference

| Setting | Default | Allowed values or format | Description |
| --- | --- | --- | --- |
| `control.socket_path` | `"/run/actrail/control.sock"` | Absolute path | Path to the daemon's control socket |
| `control.pid_file` | `"/run/actrail/actraild.pid"` | Absolute path | Path to the background daemon's PID file |
| `control.log_path` | `"/var/log/actrail/actraild.log"` | Absolute path | Path to the daemon log file |
| `control.diagnostic_log_level` | `"info"` | `"off"`, `"info"`, `"debug"` | Diagnostic log level |
| `storage.sqlite.path` | `"/var/lib/actrail/actrail.sqlite"` | Absolute path | Path to the main SQLite trace database |
| `storage.sqlite.busy_timeout_ms` | `5000` | Positive integer (milliseconds) | How long SQLite waits for a lock before timing out |
| `web.listen_addr` | `"127.0.0.1:18080"` | `<IP>:<PORT>` or `[<IP>]:<PORT>` for IPv6 | Default listening address for the Web UI |
| `plugins.discovery.directory` | `["~/.actrail/plugins", "/usr/share/actrail/plugins"]` | Array of absolute paths, `~`, or `~/subpath` | AcTrail searches for plugins in the order listed. If the service process has no `HOME` set, it uses the absolute paths in the list. A nonempty list must include at least one absolute path. An empty array disables discovery |
| `payload.tls.redaction_policy` | `"disabled"` | `"disabled"`, `"authorization-header"` | Redaction policy for TLS payloads |
| `payload.tls.sync_event_socket_path` | `"/run/actrail/tls-sync.sock"` | Absolute path | Path to the TLS sync event socket |
| `payload.stdio.redaction_policy` | `"disabled"` | `"disabled"`, `"authorization-header"` | Redaction policy for standard I/O payloads |
| `payload.socket.redaction_policy` | `"disabled"` | `"disabled"`, `"authorization-header"` | Redaction policy for socket payloads |
| `file_observation.collection.read.observed` | `false` | Boolean | Record whether a file read occurred |
| `file_observation.collection.read.counts` | `false` | Boolean | Count file reads |
| `file_observation.collection.read.bytes` | `false` | Boolean | Count bytes actually read |
| `file_observation.collection.write.observed` | `false` | Boolean | Record whether a file write occurred |
| `file_observation.collection.write.counts` | `false` | Boolean | Count file writes |
| `file_observation.collection.write.bytes` | `false` | Boolean | Count bytes actually written |
| `file_observation.bulk_read.enabled` | `true` | Boolean | Aggregate captured bulk file reads |
| `file_observation.enumerate.enabled` | `false` | Boolean | Aggregate directory enumeration events |
| `resource_profiling.collection.workload.cgroup.v1.managed.root_name` | `"actrail"` | Single directory name containing only English letters, digits, `_`, and `-` | Name of the managed root directory under each cgroup v1 hierarchy mount point |
| `resource_profiling.collection.workload.cgroup.v2.managed.root` | `"/sys/fs/cgroup/actrail"` | Absolute path other than `/` | Managed root path for cgroup v2 |
| `resource_profiling.storage.database.sqlite.path` | `"./actrail-resources.sqlite"` | Absolute or relative file path | Path to the SQLite database for resource samples. Relative paths are resolved from the directory containing the configuration file |

## Plugin management

AcTrail's preinstalled plugins extend real-time export, anomaly alerts, and dynamic policy management. You can manage them in the Web UI or from the command line.

### Preinstalled plugins

AcTrail comes with nine official plugins in `/usr/share/actrail/plugins/`. They are initially unloaded. Load them as needed from the **Plugins** page in the Web UI or with `actraild plugin`.

| Plugin ID | Purpose | Configuration file |
| --- | --- | --- |
| `otel-http` | Export semantic actions to an external Collector over OTLP/HTTP in real time | `otel-http.config.toml` (required) |
| `otel-jsonl` | Export semantic actions in real time to a local JSONL file or via JSON-RPC over HTTP | `otel-jsonl.config.toml` (required) |
| `actrail.activity-anomaly` | Alert on unusual growth in model request or response size and long-running agent commands | `activity-anomaly.config.json` (required) |
| `actrail.file-leakage` | Alert on files written outside allowed directories that remain when the trace ends | `file-leakage.config.json` (required) |
| `tool-consecutive-failure-alert` | Alert when consecutive failures of the same tool reach the threshold | Optional TOML (default threshold of 3 failures) |
| `actrail.tool-frequent-failure-alert` | Track failure counts or rates per tool over a time window and raise alerts | Optional JSON (default of 3 failures in 60 seconds) |
| `wasm.file-policy-dynamic` | Manage file access rules dynamically at runtime | `file-policy-dynamic.config.json` (required) |
| `wasm.command-policy-dynamic` | Manage command execution rules dynamically at runtime | `command-policy-dynamic.config.json` (required) |
| `wasm.network-policy-dynamic` | Manage network connection rules dynamically at runtime | `network-policy-dynamic.config.json` (required) |

When loading the `actrail.activity-anomaly` plugin, explicitly grant permission to read activity and write alerts. Adjust the thresholds for request size, response size, and command duration to match your workload's baseline. For configuration and loading details, see [Enable activity-anomaly](../../operations/plugins/activity_anomaly.md).

### Configure plugins in the Web UI

Select **Plugins** in the left navigation pane to see all discovered plugins, load or unload instances, and edit runtime settings directly in the right pane. The example shows `otel-http`.

![Plugin configuration in the Web UI](./pictures/web_ui_plugin_config.png)

### Load, inspect, and unload plugins at runtime

The following example shows how to manage `otel-http` from the command line. Before loading the plugin, enter the target Collector address in `/usr/share/actrail/plugins/otel-http/otel-http.config.toml`. You can also edit and update the configuration directly on the **Plugins** page in the Web UI.

Load an instance of `otel-http`.

```bash
sudo actraild plugin load \
  --manifest /usr/share/actrail/plugins/otel-http/otel-http.plugin.toml \
  --plugin-config /usr/share/actrail/plugins/otel-http/otel-http.config.toml \
  --instance <INSTANCE_ID>
```

To restore the instance automatically when the daemon restarts, add `--persist` to the `plugin load` command.

List all running plugin instances.

```bash
sudo actraild plugin list
```

View the status and metrics of this plugin instance.

```bash
sudo actraild plugin status --instance <INSTANCE_ID>
```

Unload the plugin instance. If you used `--persist` when loading the instance, also specify `--persist` when unloading it.

```bash
sudo actraild plugin unload --instance <INSTANCE_ID>
```

For discovery precedence across directories, the minimum permissions to grant with `--grant`, the list of plugins that start automatically with the daemon, or plugin package upgrades, see [Manage plugins](../../operations/plugins/manage.md).

## OTLP trace export

AcTrail supports three ways to export trace data using the standard OpenTelemetry Protocol (OTLP). You can push traces over OTLP/HTTP in real time, deliver OTLP JSON in real time, or export OTLP JSON offline.

| Tool or plugin | Output | Purpose |
| --- | --- | --- |
| `otel-http` | OTLP/HTTP trace requests (Protobuf or OTLP JSON) | Convert semantic actions allowed for export into spans at runtime and send them to a trace receiver in batches |
| `otel-jsonl` | Local OTLP JSONL file (`exporter = "file"`) or JSON-RPC 2.0 requests over HTTP(S) (`exporter = "json_rpc_http"`) | Write one record per line to a local file (default `/var/lib/actrail/export/live-spans.otlp.jsonl`) or deliver records to a JSON-RPC receiver |
| `actrailviewer export-otel` | OTLP JSON file | Export a trace snapshot by local trace ID for archiving or offline import |

The following example uses `otel-http` to integrate with OpenTelemetry Collector and Prometheus. To use `otel-jsonl` to write a local JSONL file or send data to a JSON-RPC 2.0 receiver, see [Enable otel-jsonl](../../operations/plugins/otel_jsonl.md). That guide also covers overwrite policies, failure isolation, and retry idempotency.

### Integrate with OpenTelemetry Collector and Prometheus

OpenTelemetry Collector can receive spans from `otel-http`, write traces to a file, and simultaneously convert them into metrics that you can query in Prometheus. Follow these five steps to set up the integration.

This example runs AcTrail, the Collector, and Prometheus on the same host. Before you begin, make sure the following requirements are met.

- Install OpenTelemetry Collector Contrib and Prometheus (including `promtool`), and set up the `otelcol-contrib` and `prometheus` systemd services.
- Prepare the configuration directories `/etc/otelcol-contrib` and `/etc/prometheus` and the data directory `/var/lib/otelcol-contrib`. The user running the Collector service must have write access to the data directory.

#### 1. Configure the Collector

Save the following YAML to `/etc/otelcol-contrib/config.yaml`. The Collector writes incoming spans to a file and counts them by action kind for Prometheus queries.

```yaml
extensions:
  health_check:
    endpoint: 127.0.0.1:13133
receivers:
  otlp:
    protocols:
      http:
        endpoint: 127.0.0.1:14318
connectors:
  spanmetrics:
    namespace: spanmetrics
    metrics_flush_interval: 5s
    histogram:
      unit: s
    dimensions:
      - name: actrail.trace.id
      - name: actrail.trace.display_name
      - name: actrail.action.kind
exporters:
  file/acceptance:
    path: /var/lib/otelcol-contrib/traces.jsonl
    format: json
    append: true
  prometheus:
    endpoint: 127.0.0.1:18889
    translation_strategy: UnderscoreEscapingWithSuffixes
service:
  extensions: [health_check]
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [file/acceptance, spanmetrics]
    metrics:
      receivers: [spanmetrics]
      exporters: [prometheus]
```

#### 2. Configure Prometheus

Save the following scrape configuration to `/etc/prometheus/prometheus.yml`. The `otel-spanmetrics` job reads action counts from the Collector on port `18889` every 5 seconds.

```yaml
global:
  scrape_interval: 5s
  scrape_timeout: 4s
scrape_configs:
  - job_name: otel-spanmetrics
    static_configs:
      - targets: ['127.0.0.1:18889']
```

#### 3. Start the Collector and Prometheus

Validate both configuration files and restart the services if both checks pass.

```bash
sudo otelcol-contrib validate --config=/etc/otelcol-contrib/config.yaml && \
  sudo promtool check config /etc/prometheus/prometheus.yml && \
  sudo systemctl restart otelcol-contrib prometheus
```

Open `http://127.0.0.1:9090/targets` in a browser. If you changed the Prometheus listening address, use the actual address. If `otel-spanmetrics` shows `UP`, Prometheus is successfully scraping metrics from the Collector.

#### 4. Configure and enable `otel-http`

Load `otel-http` on the **Plugins** page in the Web UI. Click **Configure** for the instance and expand the **Configuration** form in the panel. Enter the settings in the table below and click **Test configuration**. If validation succeeds, click **Update configuration**. To use the CLI, edit `/usr/share/actrail/plugins/otel-http/otel-http.config.toml`, then load the instance as described in “Load, inspect, and unload plugins at runtime.”

| Setting | Web UI field | Default | How to configure |
| --- | --- | --- | --- |
| `endpoint` | Endpoint | Placeholder URL | Enter a reachable trace receiver URL, such as the Collector address `http://127.0.0.1:14318/v1/traces` used above or `https://<HOST>:<PORT>/v1/traces` |
| `allow_insecure` | Allow plaintext HTTP | `true` | Set to `true` for plaintext `http://` and `false` for `https://` |
| `encoding` | Encoding | `"protobuf"` | Choose `"protobuf"` or `"json"` based on the encodings the receiver supports |
| `compression` | Compression | `"none"` | Choose `"none"` or `"gzip"` based on the request body compression methods the receiver supports |
| `attribute_mode` | Outbound action attributes | `"metadata-only"` | `metadata-only` exports structured metadata. `full` exports the attributes the daemon has already generated |
| `[action_kinds]` | Outbound action kinds | `default = false` with some actions enabled | Keep `default = false` and enable each action kind you want to allow for export |

For HTTPS/mTLS and custom request headers in production, exporting model and tool content, tuning the deduplication capacity for terminal actions, or troubleshooting dropped-record metrics, see [Enable otel-http](../../operations/plugins/otel_http.md).

#### 5. Query metrics in Prometheus

Use the following PromQL query to count spans by action kind for a specific trace. Replace `<TRACE_NAME>` with the value you passed to `--name` at launch.

```promql
sum by (actrail_action_kind) (spanmetrics_calls_total{actrail_trace_display_name="<TRACE_NAME>"})
```

## Sandbox observation

AcTrail can observe agent processes, commands, file activity, network activity, and model calls in container and VM sandboxes. Assign a unique trace name when launching the agent so you can look up its actions and exit status later.

### Observe a container sandbox

In this Docker example, `actraild` and local storage reside on the host. Inside the container, `actrailctl` connects to the host daemon.

Follow [Container deployment](../deploy_guide/container.md) to open a **root Bash session** in the container. Use the `CONF` value passed in during deployment to check the launch prerequisites and the connection to the daemon.

```bash
actrailctl --config "$CONF" probe --json
```

Launch the agent under observation inside the container. Replace `<NAME>` with the trace name for this run and `<AGENT_COMMAND>` with the agent's launch command and arguments inside the container.

```bash
export PATH="/opt/agent:$PATH"
cd /workspace
actrailctl --config "$CONF" launch --name <NAME> \
  --host-ebpf required --seccomp-notify disabled -- <AGENT_COMMAND>
```

After the task runs, execute `actrailviewer traces` on the host and look up the task's trace ID by name. Query the details using that ID, or open the **Traces** page in the host's Web UI to review processes, commands, files, network activity, and exit status.

### Observe a VM sandbox

In this Kata virtual container example, the agent runs in a workload container inside the guest. The guest also hosts `actraild` and local storage.

Use the same **actrail user session inside the container** where you defined `actrail_ctl` in [Virtual container deployment](../deploy_guide/virtual_container.md). Replace `<NAME>` and `<AGENT_COMMAND>` with the trace name and the agent's launch command for this run.

```bash
actrail_ctl launch --name <NAME> \
  --host-ebpf required --seccomp-notify disabled --exit-settle -- <AGENT_COMMAND>
```

You can view the collected data in two ways.

- **Locally in the guest.** While the VM is running, query the trace with `actrailviewer` inside the guest. First install the matching version of the program and its runtime libraries.
- **Aggregated on the host.** Once you enable `otel-http` and configure an OTLP/HTTP endpoint, the guest can export traces over the CNI network or VSOCK to the Collector on the host. Use the trace name to check actions and exit records in the Collector output on the host or in a downstream observability system.

## Command reference

This section summarizes the global options and subcommands for each of the four command-line tools.

### `actraild`

The global options are `--config <PATH>` (default `/etc/actrail/actraild.conf`) and `-h, --help`. The top-level option is `-V, --version`.

| Subcommand | Usage | Description |
| --- | --- | --- |
| `start` | `actraild start` | Start the daemon in the background |
| `run` | `actraild run` | Run the daemon in the foreground |
| `stop` | `actraild stop` | Stop the background daemon and wait for data to be written to disk |
| `restart` | `actraild restart` | Restart the background daemon |
| `status` | `actraild status` | Check the daemon's status |
| `plugin load` | `actraild plugin load --manifest <PATH> --instance <ID> [--plugin-config <PATH>] [--grant <GRANT>]... [--persist]` | Load a plugin instance and optionally grant the host capabilities required by the manifest one at a time |
| `plugin unload` | `actraild plugin unload --instance <ID> [--persist]` | Unload a plugin instance |
| `plugin list` | `actraild plugin list` | List running plugin instances |
| `plugin status` | `actraild plugin status --instance <ID>` | Check the status of a single plugin instance |
| `plugin cmd` | `actraild plugin cmd --instance <ID> -- <ARGS...>` | Send a management command to a plugin instance |

### `actrailctl`

The global options are `--config <PATH>` (default `/etc/actrail/actraild.conf`), `--socket-path <PATH>`, `--request-id <ID>`, and `-h, --help`.

For `init`, `--mode` accepts `complete` (alias `c`) or `profile` (alias `p`). If the target configuration file already exists, you must include `--force` when using `--mode` or `--patch`. For `launch` and `probe`, both `--host-ebpf` and `--seccomp-notify` accept `auto`, `required`, or `disabled`.

| Subcommand | Usage and main options | Description |
| --- | --- | --- |
| `init` | `actrailctl init [--output <PATH>] [-f\|--force] [--mode <MODE>] [--patch <PATH>]...` | Generate the default configuration file. `--output` and `--config` are mutually exclusive. Use `--mode profile` and `--patch` to layer additional configuration sections |
| `launch` | `actrailctl launch [--name <NAME>] [--tag <TAG>]... [--host-ebpf <POLICY>] [--seccomp-notify <POLICY>] [--exit-settle] [--exit-settle-deadline-ms <MS>] -- <COMMAND>...` | Launch a child process under observation. The command and arguments after the separator pass to the child process unchanged |
| `list-traces` | `actrailctl list-traces [--trace-id <ID> \| --root-pid <PID> \| --name <NAME> \| --tag-selector <TAG>]` | List traces currently managed by the daemon |
| `doctor` | `actrailctl doctor` | Check whether the control plane and local storage are ready |
| `probe` | `actrailctl probe [--json \| --suggest-config] [--skip-daemon] [--host-ebpf <POLICY>] [--seccomp-notify <POLICY>]` | Check local launch prerequisites and daemon status. `--suggest-config` prints a suggested configuration |
| `clean` | `actrailctl clean` | Remove local runtime artifacts at the configured paths. Stop the daemon first |

### `actrailviewer`

The global options are `--config <PATH>` (default `/etc/actrail/actraild.conf`), `--storage-path <PATH>`, `--storage-config <PATH>` (mutually exclusive with `--storage-path`), `--output-format <table|json>` (default `table`), and `-h, --help`. If you omit the subcommand, `summary` runs by default.

| Subcommand | Main options | Description |
| --- | --- | --- |
| `traces` | `[--head <N> \| --tail <N>]` | List stored traces |
| `summary` | `[--trace-id <ID>]` | Show a trace summary |
| `processes` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | List the processes in the trace |
| `actions` | `[--trace-id <ID>] [--head <N> \| --tail <N>] [--kind <KIND>]...` | List semantic actions |
| `events` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | List the underlying events |
| `network` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | List network events |
| `payloads` | `[--trace-id <ID>] [--head <N> \| --tail <N>] [--direction outbound\|inbound]` | List payload segment summaries |
| `payload` | `[--trace-id <ID>] --segment-id <ID> [--format text\|hex]` | Read the contents of a single payload |
| `diagnostics` | `[--trace-id <ID>] [--head <N> \| --tail <N>]` | List diagnostic records for the trace |
| `tls-flow` | `[--trace-id <ID>]` | View TLS flow-control diagnostics |
| `host-resources` | `[--boot-id <ID>] [--since <SEC>] [--until <SEC>] [--limit <N>]` | Query host resource samples |
| `workload-resources` | `[--trace-id <ID>] [--limit <N>]` | Query workload resource samples |
| `export-json` | `[--trace-id <ID>] [--output <PATH>]` | Export a relationship graph in JSON format |
| `export-otel` | `[--trace-id <ID>] [--output <PATH>]` | Export in OTLP JSON format |

### `actrailweb`

| Usage | Description |
| --- | --- |
| `actrailweb [--config <PATH>] [--storage-path <PATH>] [--addr <ADDR>] [--port <PORT>] [--request-read-timeout-ms <MS\|disabled>]` | Start the Web UI using a configuration file. The default file is `/etc/actrail/actraild.conf`, and the default listening address is `127.0.0.1:18080`. With `--config`, you can use `--storage-path` to override just the storage path |
| `actrailweb --storage-path <PATH> --addr <ADDR> --port <PORT> --request-read-timeout-ms <MS\|disabled>` | Open storage in read-only mode without a configuration file. All four arguments are required |
| `actrailweb -h \| --help` | View Web service startup options |

## Environment diagnostics and common issues

If AcTrail behaves unexpectedly, use the diagnostic commands to identify the cause, then consult the table of common issues.

### Diagnostic commands

Check the runtime environment and daemon status.

```bash
sudo actrailctl probe
```

If the daemon is not running yet, check only the local runtime environment.

```bash
sudo actrailctl probe --skip-daemon
```

To troubleshoot a model call, use `actrailctl launch` to start an agent with the model and authentication already configured. Make a real request and note the trace ID. Use that ID to inspect collection diagnostics and recorded TLS flow-control errors.

```bash
sudo actrailviewer diagnostics --trace-id <TRACE_ID>
sudo actrailviewer tls-flow --trace-id <TRACE_ID>
```

### Common issues

| Symptom | Common causes | Resolution |
| --- | --- | --- |
| A command returns `Permission denied` | The command ran without elevated privileges | Run the command with `sudo` |
| `sudo actraild start` fails or times out | Port or socket conflict, invalid configuration values, or an environment that is not ready | Check `/var/log/actrail/actraild.log` and run `sudo actrailctl probe --skip-daemon` |
| A trace is missing processes, payloads, or `llm.call` or `llm.request` actions | The target process did not make the expected request, TLS capture failed, or the data retention policy limited the available data | For the same trace, query `processes`, `payloads`, and `actions` in order. Then use `diagnostics` and `tls-flow` to review errors recorded during collection |
| A plugin is missing from discovery, reports a permission mismatch on load, or produces no output | A higher-priority directory hides the plugin, `--grant` options are missing or excessive, the configuration was not reloaded, or downstream delivery failed | Compare `[host].capabilities` in `*.plugin.toml` with the supplied `--grant` options. For the full procedure, see [Troubleshoot plugins](../../operations/troubleshooting/plugins.md) |
| You need to clear local trace history and runtime files | Data needs to be reset after local testing | Run `sudo actraild stop`, then `sudo actrailctl clean` |
