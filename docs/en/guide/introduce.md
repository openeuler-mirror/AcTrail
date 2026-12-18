# Introduction to AcTrail

## Product overview

AcTrail (Agent Credible Trail) lets you **observe, control, and analyze** AI agent execution. You can see what a task did, enforce rules as it runs, and use execution records to diagnose problems.

- **Inspect execution.** Correlate process, file, network, and model interaction records to see what the agent actually did.
- **Control task behavior.** Allow or deny file access, command execution, and network operations according to configured rules and record each decision.
- **Analyze results.** Query tasks in the Web UI or on the command line to review activity, resource usage, and anomalies.

For example, after an agent changes code, you can check which commands it ran, which files it accessed, and which control rules it triggered. If AcTrail captured model interactions, you can also review requests, responses, and tool calls to understand how the task proceeded.

## Supported platforms

This guide uses openEuler 24.03 LTS for deployment. The table lists the supported architectures, deployment modes, and agents.

| Category | Supported options |
| --- | --- |
| Operating system | openEuler 24.03 LTS |
| Processor architectures | x86_64 (x86-64), aarch64 (ARM64) |
| Deployment modes | Host, container, virtual container |
| Supported agents | xiaoO, Pi, Claude Code, Codex CLI, OpenCode, Grok, deepagents-code, Qoder CLI, zcode, openclaw |

- **Host requirements.** The environment must provide the kernel features, libraries, and permissions required for the collection and control features you select.
- **Container requirements.** For Docker or Podman, prepare both the host and container environments. For Kata, also prepare a VM image, kernel, and runtime.
- **Detailed requirements.** [Choose a deployment mode](deploy_guide/choose_a_mode.md) based on where the task runs, then review the requirements for that mode.

## Features

AcTrail combines the activity of a task and its child processes into a single **execution record (trace)**. The following three groups of features let you observe execution, control access, and query and analyze the results using that trace.

### Execution observation

AcTrail correlates system activity, model interactions, and resource usage so you can inspect how the agent actually ran.

- **System activity.** Review the processes and commands the task started, file reads and writes, and network connections and communications.
- **Model interactions.** AcTrail parses supported model traffic and correlates requests, responses, and tool calls. The details available depend on application and protocol support, collection settings, and retention settings.
- **Resource usage.** AcTrail collects host and task metrics so you can check CPU, memory, and other resource usage during execution.

### Access control

AcTrail applies the configured rules as the task runs and records access decisions for later review.

- **Enforce rules.** Allow or deny file access, command execution, and network operations.
- **Extend rules with plugins.** Use policy plugins to help make decisions and configure rules and permissions for each task.
- **Enable controls for your environment.** Verify that the kernel and runtime permissions meet the requirements of the control mechanism, then enable and test the rules you need.

### Queries and analysis

Start with the task record to trace a result back to specific activity and supporting evidence.

- **Web UI.** Browse task records, examine processes, actions, model interactions, and resource usage charts, and open the details to inspect supporting evidence.
- **CLI queries.** Use the trace ID to retrieve the task summary, processes, actions, network activity, and diagnostics. Export the records you need.
- **Plugin analysis and export.** Load anomaly detection or export plugins as needed to analyze task behavior or send records to an external observability system.

You can configure collection scope, retention period, and export scope independently.

## Architecture overview

Separate AcTrail components handle task registration, continuous collection, and queries. They work together on the same trace.

### Core components and how they interact

**The control tool launches or attaches to tasks. The collection daemon processes activity, enforces controls, and stores records. The query tools display the results.** Plugins contribute to policy decisions, analysis, and export as needed.

```mermaid
flowchart LR
    Task["Observed task<br/>Agent and child processes"]
    subgraph AcTrail["AcTrail"]
        Ctl["Task control<br/>actrailctl"]
        Daemon["Collection and control<br/>actraild"]
        Store[("Local traces")]
        Web["Web queries and management<br/>actrailweb"]
        Viewer["CLI queries and export<br/>actrailviewer"]
        Plugins["Policy, analysis, and export plugins<br/>Configured and loaded as needed"]
    end
    Ctl -->|"Launch or attach"| Task
    Ctl -->|"Control requests"| Daemon
    Task -->|"System activity and communications"| Daemon
    Daemon -->|"Enforce configured controls"| Task
    Daemon -->|"Save records"| Store
    Store -->|"Query results"| Web
    Store -->|"Query results"| Viewer
    Web -->|"Management requests"| Daemon
    Daemon -.->|"Invoke as needed"| Plugins
```

| Component | Main responsibilities | When and where it runs |
| --- | --- | --- |
| Collection and control daemon `actraild` | Collects activity, associates it with task records, enforces controls, and writes records to storage | Runs continuously in the operating system under observation |
| Task control tool `actrailctl` | Launches or attaches to tasks and checks the daemon status | Run commands as needed |
| Web service `actrailweb` | Provides a Web UI for querying and visualizing records and managing configuration | Start when you need the Web UI |
| CLI query tool `actrailviewer` | Reads stored records, retrieves details and diagnostics, and exports results | Run commands as needed |
| TLS capture runtime library | Captures payloads from encrypted connections in supported applications | Use as required by the target application and capture method |
| Policy, analysis, and export plugins | Extend rule evaluation, anomaly analysis, and data export | Configure, authorize, and load as needed |

### Local deployment example

In host and standard container deployments, **the collection daemon and storage reside on the host**. The agent can run directly on the host or in a Docker or Podman container. The diagram shows where the workload, AcTrail services, and host kernel run.

<!-- Exported from images/readme-deployment-local.svg in the repository. -->
![Core AcTrail features and system components in a local deployment](pictures/actrail-system-overview.png)

The kernel collector captures system activity such as process, file, and network events. TLS-sync, shown in the diagram, is one way to capture payloads in supported applications before encryption or after decryption. The collection daemon correlates and stores related activity for queries from the Web UI and CLI.

## How AcTrail works

The choice between launching a task and attaching to it affects which collection and control features are available. The deployment mode determines where the collection daemon runs and where records are stored.

### Task registration and recording

AcTrail can launch a task or attach to it after it starts. In either case, the workflow is **collect activity and enforce controls → save records → query results**.

```mermaid
flowchart LR
    Start["Launch or attach to a task"] -->|"Create a trace"| Observe["Collect activity<br/>Enforce configured controls"]
    Observe -->|"Correlate and save"| Record["Trace and evidence"]
    Record -->|"Query during or after execution"| View["Web UI / CLI"]
```

| Method | How it works | When to use it and limitations |
| --- | --- | --- |
| Launch | AcTrail launches the agent, creating a task record and preparing collection and control before execution | Use this method for features that require setup before the program starts |
| Attach to a running process | AcTrail begins observing the process and recording activity as soon as it attaches | Earlier activity is unavailable. The process state and control settings limit which features are available |

- **Inspect a running task.** You can query saved records while the task runs.
- **Analyze a completed task.** After the task exits, you can still query and export records for as long as the configured retention policy keeps them.

### Deployment modes

Host, container, and virtual container deployments differ primarily in **which operating system runs the task and the collection daemon, and where records are stored**.

| Deployment mode | Task location | Collection daemon and records | Environment |
| --- | --- | --- | --- |
| Host | Linux host | Same host | The task, collection daemon, and query tools run directly on the host |
| Container (Docker or Podman) | Container on the host | Host | The container shares the host kernel and connects to the daemon through a mounted communication directory |
| Virtual container (Kata) | Workload container inside a VM | Guest operating system inside the VM | The guest has its own kernel and runs the collection daemon |

- For host and Docker or Podman deployments, traces are stored on the host. Query them using the Web UI or CLI on the host.
- For Kata, traces are stored in the guest. To access them after the VM shuts down, export them or send them to an external receiver.

## Related documentation

For your first deployment, choose a mode and follow the corresponding installation and verification steps. If you have already deployed AcTrail, go directly to “Using AcTrail.”

| Goal | Document |
| ---------------------- | ------------------------------------------- |
| Choose a deployment mode | [Choose a deployment mode](deploy_guide/choose_a_mode.md) |
| Run tasks on a Linux host | [Host deployment](deploy_guide/host.md) |
| Run tasks in Docker or Podman containers | [Container deployment](deploy_guide/container.md) |
| Run tasks in Kata virtual containers | [Virtual container deployment](deploy_guide/virtual_container.md) |
| Troubleshoot installation, startup, or verification problems | [Common issues and troubleshooting](deploy_guide/trouble_shooting.md) |
| Learn about everyday use, configuration, and plugin management | [Using AcTrail](user_guide/user_guide.md) |
