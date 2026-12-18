# Manage plugins

> This guide shows plugin administrators how to install plugin packages, grant the minimum required permissions, and manage plugin instances with runtime commands or a startup list.

This guide assumes you have a working `actraild` installation and an operator configuration.
Plugin management commands connect to the daemon through the control socket specified in that configuration.
The socket requires the connecting process to run as root on the host, so most deployments require `sudo`.

## Four plugin states

- **Installed.** The package is in a plugin directory and has yet to receive permission to run.
- **Discovered.** The Web UI has identified a candidate package during a bounded scan of the directories in `plugins.discovery.directory`. Scanning never loads a plugin.
- **Loaded.** The daemon has validated the manifest, configuration, grants, and runtime and created an active instance.
- **Persisted.** AcTrail has saved the runtime registration and restores it when the daemon restarts. A startup list is a better fit for fixed deployments.

```mermaid
flowchart LR
    Package[Installed package] -->|Refresh in Web UI| Candidate[Discovered candidate]
    Package -->|Load by path in CLI| Validate[Validate at load time]
    Candidate -->|Load explicitly in Web UI| Validate
    Startup[Startup list] -->|Daemon startup| Validate
    Registry[Persistent registration] -->|Restore on restart| Validate
    Validate -->|Pass| Instance[Loaded instance]
    Validate -->|Fail| Reject[Reject load]
    Instance -->|load --persist| Registry
    Instance -->|Explicit unload| Candidate
    Instance -->|unload --persist| Remove[Unload and remove registration]
```

By default, AcTrail searches both user and system directories for plugins. You can edit this list on the Config page.

```toml
[plugins.discovery]
directory = ["~/.actrail/plugins", "/usr/share/actrail/plugins"]
```

Each array entry must be a nonempty absolute path, `~`, or a path starting with `~/`. Both `~` and `~/` resolve to `HOME`. AcTrail expands `~/subpath` relative to `HOME`.

If `HOME` is unset, AcTrail skips paths that depend on `HOME` and scans the remaining directories in order. In this case, a nonempty array must contain at least one absolute path or AcTrail reports a configuration error. If `HOME` is set, it must be a nonempty absolute path for `~` expansion to work.

Set `directory = []` to disable discovery. AcTrail skips missing directories and scans paths that resolve to the same canonical directory only once. All directories share the `max_packages` limit. Shadowed candidates and entries whose type cannot be read count toward the limit. Diagnostics for root directories do not count toward it.

Directory order determines plugin precedence. For each `plugin_id`, AcTrail lists only the first package it finds. By default, a package in the user directory takes precedence over a system package with the same ID. Within a directory, AcTrail sorts packages by subdirectory path. If AcTrail can parse a nonempty ID for the first package but its assets or other checks fail, it still displays that package and its errors. Later packages with the same ID remain hidden. Fix or remove the first package, then refresh the list. If AcTrail cannot parse an ID from the manifest, it displays only the error and never infers the ID from the directory name.

AcTrail lists an entry as an error and prevents it from loading if it cannot read the entry type, if the candidate is deleted or becomes unreadable during inspection, or if the name cannot be represented in UTF-8. If a root directory is inaccessible or traversal fails without identifying a specific entry, AcTrail shows a single diagnostic for that root as a non-loadable entry. After a traversal failure, AcTrail retains the entries already collected and continues with the remaining roots. Other packages remain available for discovery and loading. AcTrail returns all diagnostics through `issue`. Exceeding the global candidate limit still fails the current request.

Each candidate package must be an immediate subdirectory of a discovery directory and contain exactly one `*.plugin.toml` file. The artifact,
configuration schema, and alert payload schema must stay inside the package. Relative paths must resolve within it. To load a package, the Web UI
submits only the candidate key. The backend rescans the directories and resolves the path, so the browser cannot specify an arbitrary manifest path. The key is the full package directory path. Only the package currently selected by precedence can load. If a plugin with the same ID is already loaded, the daemon rejects another load request.

The **manifest** identifies the plugin and lists its permission requests. A **capability** is a type of host functionality that the plugin declares it needs.
A **grant** is the administrator's authorization to use that capability. A declaration alone confers no permissions.

```mermaid
flowchart LR
    Package[Plugin package<br/>manifest + artifact + config] -->|Declare capabilities| Loader[daemon loader]
    Admin[Administrator] -->|Supply minimal grants| Loader
    Loader --> Check{Do declarations, grants,<br/>configuration, and resource limits match?}
    Check -->|No| Reject[Reject load]
    Check -->|Yes| Instance[Restricted plugin instance]
    Instance -->|Authorized hostcalls only| Host[AcTrail host capabilities]
    Instance -.->|No direct access| Ungranted[Ungranted capabilities]
```

## Manage plugins at runtime

Load a plugin that requires a configuration file.

```bash
sudo target/release/actraild --config operator.conf plugin load \
  --manifest /absolute/path/my-plugin.plugin.toml \
  --plugin-config /absolute/path/my-plugin.config.toml \
  --instance my.instance
```

If the manifest declares host capabilities, grant the minimum permissions required for each one explicitly.

```bash
sudo target/release/actraild --config operator.conf plugin load \
  --manifest /absolute/path/my-plugin.plugin.toml \
  --instance my.instance \
  --grant context-query
```

Loading fails if a required grant is missing or if you grant a capability that the manifest does not declare. For parameterized permissions,
specify the scope in the grant. Limit access to the environment variables, rule types, and paths the plugin actually needs.

```bash
sudo target/release/actraild --config operator.conf plugin list
sudo target/release/actraild --config operator.conf plugin status --instance my.instance
sudo target/release/actraild --config operator.conf plugin unload --instance my.instance
```

Start with `plugin status` to check runtime health. The value `state=active` confirms only that a runtime instance exists. For asynchronous
exporters, also check `last_error` and the drop and retry metrics for downstream failures.

To restore a runtime registration after a daemon restart, add `--persist` when loading and unloading the instance. On unload,
`--persist` also removes the saved registration.

```bash
sudo target/release/actraild --config operator.conf plugin unload \
  --instance my.instance --persist
```

## Startup list for fixed deployments

For fixed deployments, declare the instances to load at startup in the operator configuration.

```toml
[plugins.startup]
enabled = true
failure_policy = "fail-fast"

[[plugins.startup.load]]
instance = "live-observer"
enabled = true
failure_policy = "continue"
manifest = "/etc/actrail/plugins/observer/observer.plugin.toml"
plugin_config = "/etc/actrail/plugins/observer/observer.config.toml"
host_grants = []
```

Both global and per-entry `failure_policy` settings support the following values.

- `fail-fast` makes daemon startup fail if the plugin fails to load. Use this for governance and control plugins.
- `continue` logs the error and lets startup proceed. Use this for optional observation exporters.

The startup list and `--persist` manage instance ownership in different ways. Use only one of them for each instance.
Restart the daemon to apply changes to the startup list.

## Update and unload plugins

Plugins read the manifest, artifact, and plugin configuration only when they load. Follow these steps to update the files.

1. If the plugin analyzes traces in their final state, wait for the relevant traces to finish.
2. Explicitly unload the instance.
3. Deploy the complete new plugin package atomically.
4. Reload the plugin with the same minimal grants.
5. Check `plugin status`.

After an unload, the new instance does not retroactively process unfinished traces. Removing a discovered package leaves any active instance running.
Explicitly unload the instance before removing the package.

## Management interface security

- Keep the daemon's plugin management socket and any Web management interface with equivalent privileges off untrusted networks.
- To load or unload plugins, run the Web backend as a local administrator who passes the host's root peer check.
- Built-in plugins also require candidate discovery or explicit loading by path. Compiling a plugin into the daemon does not enable it by default.
- Plugin-specific configuration is separate from the operator configuration. Supply it through `--plugin-config` or the startup list.
