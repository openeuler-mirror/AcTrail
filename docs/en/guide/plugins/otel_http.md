# Enable otel-http

> This guide shows plugin administrators how to send observation spans approved for export to a specified OTLP/HTTP Collector in real time.

`otel-http` is a built-in observation plugin compiled into `actraild`. It sends spans asynchronously over OTLP/HTTP.
The plugin package provides only the manifest, default configuration, and schema. You must explicitly load the plugin after installation.
It requires no host grants.

## Deduplication limits for terminal actions

Each plugin instance tracks the IDs of terminal actions it has queued. It skips repeated IDs with the same status and rejects and counts conflicting terminal statuses. The instance clears the IDs for a trace when it receives the final notification for that trace and clears all IDs on unload.

| Setting | Default | Description |
| --- | ---: | --- |
| `terminal_action_max_entries_per_trace` | `65536` | Maximum number of terminal action IDs per trace |
| `terminal_action_max_entries` | `262144` | Maximum number of terminal action IDs across all traces in the instance |
| `terminal_action_max_key_bytes` | `33554432` | Maximum total size of stored action IDs in UTF-8 bytes |

All three limits must be positive integers. The per-trace entry limit cannot exceed the global entry limit. The byte limit counts only the UTF-8 contents of the IDs. The entry limits bound the overhead of the data structures that store them. When a limit is reached, the plugin keeps existing IDs and rejects new ones, reporting `RuntimeDropped` with the corresponding reason code, `terminal_action_per_trace_capacity`, `terminal_action_global_capacity`, or `terminal_action_key_byte_capacity`. Update or reload the instance after changing these limits.

`otel_http.dropped_spans` combines synchronous rejections and asynchronous delivery losses, including terminal status conflicts. `otel_http.inline_dropped_spans` counts synchronous rejections. `otel_http.worker_dropped_spans` counts asynchronous delivery losses, including records still unacknowledged at the shutdown deadline. `otel_http.finish_reported_drops` counts records reported to the host for accounting at shutdown. The host's `dropped_records` status field shows the combined total.

## Prepare the configuration

Copy `otel-http.config.toml` from the package to your deployment's configuration directory and edit it. At a minimum, replace the placeholder endpoint.

```toml
endpoint = "https://collector.example:4318/v1/traces"
allow_insecure = false
attribute_mode = "metadata-only"

[action_kinds]
default = false
"process.exec" = true
"process.exit" = true
"llm.request" = true
"llm.response" = true
```

- For plaintext `http://`, explicitly set `allow_insecure = true`. Use HTTPS in production.
- For mTLS, set both `tls_client_cert_path` and `tls_client_key_path`. These settings apply only to HTTPS.
- `[action_kinds]` is the export allowlist. Set `default` to `false` and enable each action kind that may leave the daemon individually.
- `attribute_mode = "metadata-only"` sends only structured metadata. The `full` mode sends only attributes the daemon has already generated.
  It does not automatically authorize the generation of optional body content.
- Credentials in `[[headers]]` are stored in plaintext in the configuration file. Restrict file permissions and send these credentials only over HTTPS.

### Authorize LLM request body export

All three layers must allow LLM request body export.

```toml
# operator config
[semantic_retention.l0_llm_call]
request_content = "canonical_blocks"
request_body_export = "canonical_json"
request_body_export_max_bytes = 131072

# otel-http plugin config
attribute_mode = "full"
```

In addition, `[action_kinds]` must allow `llm.request`. The three layers independently control local retention, action attribute generation,
and export. Each requires its own authorization. For tool result content, set the following options and a size limit in the operator configuration.
Set `tool_results_enabled = true` and `tool_result_content_export = "canonical_json"`. In the plugin configuration, set `attribute_mode = "full"`
and allow `llm.tool_result`. Before enabling export, verify that local storage, the Collector, and the transport path can all handle sensitive content.

## Load the plugin

```bash
sudo actraild --config /etc/actrail/actraild.conf plugin load \
  --manifest /usr/share/actrail/plugins/otel-http/otel-http.plugin.toml \
  --plugin-config /etc/actrail/plugins/otel-http.config.toml \
  --instance my.otel-http

sudo actraild --config /etc/actrail/actraild.conf plugin status \
  --instance my.otel-http
```

A successful load confirms only that configuration and instance creation succeeded. An unreachable endpoint is a downstream runtime failure. The instance can remain
`active` while `last_error` and the retry and dropped batch metrics indicate delivery failures. Unloading calls the consumer's
`finish` method, which tries to send the final batch within `shutdown_flush_deadline_ms`. The daemon keeps running without a restart.

## Identify agent products and correlate traces

When a process first generates an `llm.request` action, AcTrail emits an `agent.identity` span.
This span shares the OTLP `traceId` with other spans in the trace. Consumers can use `traceId` and `actrail.process.id`
to associate the agent identity with a specific process. The `action_kinds` allowlist must also include `agent.identity`
for the span to be exported.

The span includes both the observed executable and the product name inferred from it.

| Attribute | Description |
| --- | --- |
| `process.executable` | The binary observed for the same `(trace_id, process)` pair, recorded as an observed fact |
| `actrail.agent.type` | The agent product name derived from the binary, an **inferred value** |
| `actrail.agent.type.source` | The basis for the inference, as described below |

Use `actrail.agent.type.source` to assess the reliability of the product name.

| Value | Meaning |
| --- | --- |
| `known_product` | The binary name or its package path matches a known agent product. You can group records directly by product name |
| `executable` | No known product matched, so AcTrail uses the executable name. For agents launched through an interpreter, such as `python3 /srv/app/main.py`, the value may simply be `python3` |

A process can perform several successive exec operations. For a script with a shebang, AcTrail first sees the script itself and then the binary that the interpreter ultimately runs.
For example, `#!/usr/bin/env node` goes through `env` to execute `node`. AcTrail keeps the more informative identity.
An unrecognized binary cannot overwrite a known product match, but the program launched by a wrapper such as `sh -c "codex ..."`
replaces the wrapper's identity.

If AcTrail did not observe an exec for the process, for example because it attached to an already running process, all three attributes are absent.

The `metadata-only` mode preserves these identity fields and still removes body content attributes.

## Troubleshooting

| Symptom | Cause or resolution |
| --- | --- |
| `plaintext endpoint requires allow_insecure = true` | Explicitly allow plaintext HTTP or switch to HTTPS |
| `action_kinds.default must be false` | Allow each action kind individually. Enabling all kinds by default is unsupported |
| TLS options require HTTPS | Remove the TLS paths or switch to an HTTPS endpoint |
| The instance is `active` but the Collector receives no data | Check `last_error`, the retry and drop metrics, and `observed_records` |
| `observed_records` is 0 | The action kinds in the current trace are missing from the allowlist |
