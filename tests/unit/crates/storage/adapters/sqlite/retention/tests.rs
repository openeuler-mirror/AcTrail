use super::*;
use model_core::ids::TraceId;
use model_core::trace::{TraceHealth, TraceLifecycleState};
use std::time::SystemTime;
use store_retention_contract::tombstone::TraceTombstone;

fn seeded_storage() -> SqliteStorage {
    let storage = SqliteStorage::open_in_memory().expect("open in-memory storage");
    storage
        .connection()
        .borrow()
        .execute_batch(
            "INSERT INTO traces (
                 trace_id, otel_trace_id, alert_token, root_process_id, display_name,
                 profile_name, tags, lifecycle_state, health, created_at
             ) VALUES (1, zeroblob(16), zeroblob(32), 1, 'purge-test', 'complete', '[]',
                       'completed', 'clean', 1);
             INSERT INTO alert_definitions (
                 alert_definition_id, producer_plugin_id, definition_key, kind, title,
                 severity_code, payload_schema_id
             ) VALUES (1, 'purge-test', 'purge-test', 'purge-test', 'purge-test', 3, 'purge-test');
             INSERT INTO alerts (trace_id, alert_definition_id, created_at, payload_json)
             VALUES (1, 1, 1, '{}');
             INSERT INTO alert_deduplication_keys (trace_id, alert_definition_id, deduplication_key)
             VALUES (1, 1, 'purge-test');
             INSERT INTO agent_identities (trace_id, process_id, identity_action_key)
             VALUES (1, 1, 1);",
        )
        .expect("seed trace-scoped rows");
    storage
}

#[test]
fn purge_removes_trace_scoped_alert_and_identity_rows() {
    let mut storage = seeded_storage();
    storage
        .purge_trace(
            TraceId::new(1),
            TraceTombstone {
                trace_id: TraceId::new(1),
                lifecycle_state: TraceLifecycleState::Completed,
                health: TraceHealth::Clean,
                cleaned_at: SystemTime::now(),
                cleanup_reason: "purge-test".to_string(),
            },
        )
        .expect("purge trace");

    let connection = storage.connection().borrow();
    for table in [
        "alerts",
        "alert_deduplication_keys",
        "trace_alert_authorizations",
        "agent_identities",
    ] {
        let count: i64 = connection
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE trace_id = 1"),
                [],
                |row| row.get(0),
            )
            .expect("count trace-scoped rows");
        assert_eq!(count, 0, "{table} retained rows after purge");
    }
    let traces: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM traces WHERE trace_id = 1",
            [],
            |row| row.get(0),
        )
        .expect("count traces");
    assert_eq!(traces, 0);
    let tombstones: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM tombstones WHERE trace_id = 1",
            [],
            |row| row.get(0),
        )
        .expect("count tombstones");
    assert_eq!(tombstones, 1);
}
