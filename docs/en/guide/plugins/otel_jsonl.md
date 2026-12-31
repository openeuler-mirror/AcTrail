# Enable otel-jsonl

> This guide shows plugin administrators how to write selected semantic actions to a local OTLP JSONL file or deliver them to a JSON-RPC receiver over HTTP(S).

`otel-jsonl` is a built-in observation plugin that encodes selected semantic actions (AcTrail's normalized activity records) as OTLP JSON and delivers them asynchronously.
It supports two exporters, a local JSONL file and JSON-RPC 2.0 over HTTP(S). Neither requires host grants.
For the distinctions between installation, discovery, and loading, see [Manage plugins](manage.md).

## Choose an exporter

Use the following settings for file output.

```toml
exporter = "file"
queue_capacity = 1024

[file]
path = "/var/lib/actrail/export/live-spans.otlp.jsonl"
overwrite_enabled = true
flush_every_spans = 1

[action_kinds]
default = false
"process.exec" = true
"process.exit" = true
"llm.request" = true
"llm.response" = true
```

`path` must be an absolute path. At load time, the plugin creates the parent directories and opens the file. If either operation fails, the plugin fails to load
without trying another path. With `overwrite_enabled = true`, the plugin truncates the target file. Otherwise, it can only create a new file.

Use the following settings for JSON-RPC output over HTTP(S).

```toml
exporter = "json_rpc_http"
queue_capacity = 1024

[json_rpc_http]
endpoint = "https://collector.example/v1/otel"
method = "otel.export"
connect_timeout_ms = 2000
request_timeout_ms = 5000
response_body_max_bytes = 65536
max_attempts = 1
retry_backoff_ms = 200

[action_kinds]
default = false
"llm.request" = true
"llm.response" = true
```

HTTPS currently uses public Web PKI root certificates. This exporter has no settings for private CAs, client certificates, or authentication headers.
The plugin configuration supplies all timeouts, response size limits, attempt counts, and retry backoff intervals.

Keys in `[action_kinds]` must be quoted canonical action kinds. Unknown or misspelled kinds and non-Boolean values
cause loading to fail. The shipped configuration uses `default = false` so that adding new action kinds does not automatically expand the scope of export.
AcTrail always filters out `file.tty_io` upstream. Plugin settings cannot enable it.

## Load the plugin and check its status

```bash
sudo actraild --config /etc/actrail/actraild.conf plugin load \
  --manifest /usr/share/actrail/plugins/otel-jsonl/otel-jsonl.plugin.toml \
  --plugin-config /usr/share/actrail/plugins/otel-jsonl/otel-jsonl.config.toml \
  --instance live-otel

sudo actraild --config /etc/actrail/actraild.conf plugin status --instance live-otel
```

The plugin initializes only the selected exporter. Updating the runtime configuration in the Web UI rebuilds the built-in consumer
without writing changes back to the plugin package. When the daemon restarts, it reads the configuration from disk again.

## Runtime failures

Each instance tracks the IDs of terminal actions it has queued. It skips repeated IDs with the same status and rejects conflicting statuses, counting them in `dropped_records`. The instance clears the IDs for a trace when it receives the final notification for that trace and clears all IDs on unload.

| Shared setting | Default | Description |
| --- | ---: | --- |
| `terminal_action_max_entries_per_trace` | `65536` | Maximum number of terminal action IDs per trace |
| `terminal_action_max_entries` | `262144` | Maximum number of terminal action IDs across all traces in the instance |
| `terminal_action_max_key_bytes` | `33554432` | Maximum total size of stored action IDs in UTF-8 bytes |

All three limits must be positive integers. The per-trace entry limit cannot exceed the global entry limit. The byte limit counts only the UTF-8 contents of the IDs. The entry limits bound the overhead of the data structures that store them. When a limit is reached, the plugin keeps existing IDs and rejects new ones, reporting `RuntimeDropped` with the corresponding reason code, `terminal_action_per_trace_capacity`, `terminal_action_global_capacity`, or `terminal_action_key_byte_capacity`. The file and JSON-RPC exporters use the same settings.

Action selection and queueing run on the hot path. A dedicated worker handles file I/O, networking, TLS, HTTP, and retries.
When the queue fills up, only this plugin's records are dropped. Recording continues without blocking. A final delivery failure stops the affected exporter's
worker. The daemon, trace recording, and other plugins continue running. After correcting the configuration, update or reload the instance.

The JSON-RPC exporter acknowledges records only if the HTTP request succeeds, the response is within the size limit, and the response is a JSON-RPC 2.0 object with a matching ID
and a `result` field but no `error` field. The exporter can retry HTTP 408, 429, and 5xx responses, connection failures, and timeouts up to the configured attempt limit.
Retries reuse the same request ID. With `max_attempts > 1`, delivery is at least once, so the receiver should deduplicate requests by ID.
