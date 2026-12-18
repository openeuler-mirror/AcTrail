# Troubleshoot plugins

> This guide explains how to diagnose plugins that are missing from discovery, fail to load, prevent daemon startup, or produce no output at runtime.

## Plugin missing from discovery

**Check** that the candidate package is an immediate subdirectory of a directory listed in `plugins.discovery.directory` and contains exactly one `*.plugin.toml` manifest. An empty array disables discovery. AcTrail skips missing directories. Check whether the total number of candidates across all directories exceeds `max_packages`.

**Resolution.** Keep the manifest, artifact, configuration schema, and alert schema in the same package directory. Remove duplicate manifests and any paths that resolve outside the package directory.

For a given `plugin_id`, AcTrail lists only the first package in directory order. Within a directory, it sorts packages by subdirectory path. If an expected package is hidden, check earlier directories for a package with the same ID. Even a package that fails to load hides later packages if its manifest provides a nonempty, parseable ID. Fix or remove the higher-priority package, or change the directory order and restart the Web service.

## Plugin load rejected

**Check** the structured error by running the load command directly. Compare the host capabilities declared in the manifest with the `--grant` options you supplied.

**Resolution.** Grant all required capabilities and only those declared in the manifest. Limit parameterized grants for environment variables, rule types, and paths to the scope the plugin needs. The plugin configuration must pass validation against the schema declared in the manifest.

## A startup plugin prevents the daemon from starting

**Check** `plugins.startup.failure_policy` and the failed entry's policy, manifest path, configuration path, and grants.

**Resolution.** Fix any required governance plugins that enforce the security boundary. Use `continue` only for explicitly optional plugins. Keep `fail-fast` for controls that the deployment depends on.

## Instance is active but produces no output

**Check** that the release binary is on `PATH`. Replace the configuration path and instance name in the command with your actual values.

```bash
sudo actraild --config /etc/actrail/actraild.conf plugin status \
  --instance my.instance
```

The `active` state confirms only that a runtime instance exists. Also check `last_error`, the drop and retry counters, queue pressure, and whether the downstream service is reachable.

**Resolution.** Restore the downstream service or correct the exporter configuration. Avoid loading an already active instance again. Repeated loads obscure the original failure and discard the bounded state held in memory at runtime.

## File changes have no effect

**Check** whether the instance came from the startup list or was loaded at runtime. Plugins read the manifest, artifact, and plugin-specific configuration at load time.

**Resolution.** Explicitly unload and reload instances loaded at runtime. Restart the daemon to apply startup list changes. Use only one mechanism to manage each instance, either the startup list or a persisted runtime registration.

For routine lifecycle operations, see [Manage plugins](../plugins/manage.md). The plugin API defines the exact interface contracts.
