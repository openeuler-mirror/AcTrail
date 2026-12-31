# Enable activity-anomaly

> This guide shows plugin administrators how to load the activity anomaly detection plugin, configure production thresholds, and diagnose problems using plugin status and alerts.

`actrail.activity-anomaly` is an asynchronous observation plugin that runs in a WebAssembly component. It detects
growth in LLM request and response sizes and long-running top-level agent commands. To read trace activity and write alerts, it requires explicit grants for
`trace-activity-read` and `alert-write`.

## Configuration

The release package contains the following files.

```text
activity-anomaly.plugin.toml
activity-anomaly.config.json
activity-anomaly.config.v1.schema.json
actrail_activity_anomaly_plugin.wasm
```

The table lists the key settings.

| Setting | Description |
| --- | --- |
| `enabled` | Whether the corresponding rule is enabled |
| `hard_limit_bytes` | Fixed threshold in bytes for a request or response |
| `window_size` / `minimum_samples` | Historical window size and minimum sample count required to start evaluating relative growth |
| `ratio_per_mille` | Relative growth factor in parts per thousand. A value of `2000` means twice the baseline |
| `minimum_growth_bytes` / `minimum_current_bytes` | Minimum increase and minimum current size for relative growth checks |
| `maximum_duration_ms` | Duration threshold for top-level commands |

The default fixed thresholds are 2 MiB for requests, 4 MiB for responses, and 60 seconds for top-level commands. The plugin also uses the historical median
to assess growth. Start with the configuration shipped with the release when tuning thresholds. Missing fields, incorrect types, or invalid values cause loading to fail.
There are no implicit fallback thresholds. The plugin reads its configuration only at load time.

## Load the plugin

```bash
sudo actraild --config /etc/actrail/actraild.conf plugin load \
  --manifest /usr/share/actrail/plugins/activity-anomaly/activity-anomaly.plugin.toml \
  --plugin-config /usr/share/actrail/plugins/activity-anomaly/activity-anomaly.config.json \
  --grant trace-activity-read \
  --grant alert-write \
  --instance actrail.activity-anomaly \
  --persist

sudo actraild --config /etc/actrail/actraild.conf plugin status \
  --instance actrail.activity-anomaly
```

For fixed deployments, you can use `[plugins.startup]` as described in [Manage plugins](manage.md#startup-list-for-fixed-deployments).
Do not use `--persist` for the same instance.

## Behavior and updates

- The plugin submits an alert as soon as a complete LLM request or response matches a rule, without waiting for the trace to end.
- The observation worker periodically reevaluates running top-level commands and submits an alert once a command reaches the threshold.
- Findings for long-running commands still in progress use `status=in_progress` and `ended_at_ms=null`. The detection time is recorded in `observed_at_ms`.
- Each alert type has a stable idempotency key per trace. The final analysis submits only alerts that were not successfully submitted in real time.
- If argv is unavailable at detection time, the long-running command alert shows only the executable.
- Growth windows are separate for each trace, process, model, server, and URL. Containers never share windows.

To update thresholds, the WASM artifact, or the manifest, unload the plugin first, then reload it and check its status.
The new instance does not backfill analysis for traces that were still running while the plugin was unloaded.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The plugin fails to load | Check `last_error` in `plugin status`. The configuration must pass validation against the schema in the package |
| No alerts appear | Check both grants, the corresponding rule's `enabled` setting, and whether the activity reached the configured thresholds |
| An alert shows only the executable | The argv projection was incomplete when the rule matched in real time. The final result may include the missing arguments |
| The configuration is unchanged after a restart | Restart the daemon for instances on the startup list. Unload and reload persisted instances |
