//! Terminal-trace cleanup and tombstone persistence.

use model_core::trace::TraceLifecycleState;
use rusqlite::params;
use store_retention_contract::RetentionError;
use store_retention_contract::cleanup::{RetentionCandidate, RetentionStore};
use store_retention_contract::tombstone::TraceTombstone;

use crate::SqliteStorage;
use crate::records::{
    decode_trace_health, decode_trace_lifecycle, encode_time, encode_trace_health,
    encode_trace_lifecycle,
};

impl RetentionStore for SqliteStorage {
    fn list_terminal_candidates(&self) -> Result<Vec<RetentionCandidate>, RetentionError> {
        let connection = self.connection().borrow();
        let mut statement = connection
            .prepare(
                "SELECT trace_id, lifecycle_state, health FROM traces
                 WHERE lifecycle_state IN (?1, ?2, ?3)
                 AND trace_id NOT IN (SELECT trace_id FROM tombstones)",
            )
            .map_err(|error| RetentionError::new("prepare_candidates", error.to_string()))?;
        let rows = statement
            .query_map(
                params![
                    TraceLifecycleState::Completed.as_storage_str(),
                    TraceLifecycleState::Exited.as_storage_str(),
                    TraceLifecycleState::Failed.as_storage_str(),
                ],
                |row| {
                    Ok(RetentionCandidate {
                        trace_id: model_core::ids::TraceId::new(row.get(0)?),
                        lifecycle_state: decode_trace_lifecycle(&row.get::<_, String>(1)?)?,
                        health: decode_trace_health(&row.get::<_, String>(2)?)?,
                    })
                },
            )
            .map_err(|error| RetentionError::new("query_candidates", error.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| RetentionError::new("map_candidates", error.to_string()))
    }

    fn purge_trace(
        &mut self,
        trace_id: model_core::ids::TraceId,
        tombstone: TraceTombstone,
    ) -> Result<(), RetentionError> {
        if self.trace_leases().borrow().protects(trace_id) {
            return Err(RetentionError::new(
                "purge_trace",
                "active trace lease blocks purge",
            ));
        }
        self.payload_retention
            .borrow_mut()
            .forget_trace(trace_id.get());
        let mut connection = self.connection().borrow_mut();
        let transaction = connection
            .transaction()
            .map_err(|error| RetentionError::new("begin_purge", error.to_string()))?;
        transaction
            .execute(
                "INSERT OR REPLACE INTO tombstones (
                    trace_id, lifecycle_state, health, cleaned_at, cleanup_reason
                ) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    tombstone.trace_id.get(),
                    encode_trace_lifecycle(tombstone.lifecycle_state),
                    encode_trace_health(tombstone.health),
                    encode_time(tombstone.cleaned_at),
                    tombstone.cleanup_reason,
                ],
            )
            .map_err(|error| RetentionError::new("insert_tombstone", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM event_policy_details WHERE event_id IN (
                    SELECT event_id FROM events WHERE trace_id = ?1
                )",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_policy_details", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM event_payload_blocks WHERE event_id IN (
                    SELECT event_id FROM events WHERE trace_id = ?1
                )",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_payload_blocks", error.to_string())
            })?;
        transaction
            .execute(
                "INSERT INTO event_id_claim_words (word_id, claimed_bits)
                 SELECT event_id / 63, SUM(1 << (event_id % 63))
                 FROM events
                 WHERE trace_id = ?1
                 GROUP BY event_id / 63
                 ON CONFLICT(word_id) DO UPDATE SET
                    claimed_bits = event_id_claim_words.claimed_bits | excluded.claimed_bits",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("preserve_event_id_claims", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM events WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_events", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM event_record_blocks WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_record_blocks", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM event_record_pending WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_record_pending", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM event_record_pending_state WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_record_pending_state", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM event_payload_dictionary WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_event_payload_dictionary", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM llm_pipeline_diagnostics WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_llm_pipeline_diagnostics", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM payload_segments WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_payload_segments", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM semantic_action_link_cold_fields WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_semantic_action_link_cold_fields", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM semantic_action_links WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_semantic_action_links", error.to_string())
            })?;
        for table in ["semantic_action_state", "semantic_action_evidence"] {
            transaction
                .execute(
                    &format!(
                        "DELETE FROM {table} WHERE action_key IN (
                SELECT action_key FROM semantic_actions WHERE trace_id=?1)"
                    ),
                    params![trace_id.get()],
                )
                .map_err(|error| {
                    RetentionError::new("delete_semantic_action_facts", error.to_string())
                })?;
        }
        transaction
            .execute(
                "DELETE FROM semantic_action_state_revisions WHERE trace_id=?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_semantic_action_state_revision", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM semantic_action_cold_fields WHERE owner_key IN (
                    SELECT action_key FROM semantic_actions WHERE trace_id = ?1
                )",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_semantic_action_cold_fields", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM file_observation_paths WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_file_observation_paths", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM file_path_set_chunk_refs WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_file_path_set_chunk_refs", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM file_path_set_action_refs WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_file_path_set_action_refs", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM file_path_set_chunks WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_file_path_set_chunks", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM file_path_sets WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_file_path_sets", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM file_paths WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_file_paths", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM llm_request_block_refs
                 WHERE manifest_id IN (
                     SELECT manifest_id FROM llm_request_manifests WHERE trace_id = ?1
                 )",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_llm_request_block_refs", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM llm_request_manifests WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_llm_request_manifests", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM llm_request_blocks WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_llm_request_blocks", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM mcp_jsonrpc_action_refs WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_mcp_jsonrpc_action_refs", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM mcp_jsonrpc_messages WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_mcp_jsonrpc_messages", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM llm_request_lineage WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_llm_request_lineage", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM semantic_actions WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_semantic_actions", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM semantic_action_ids WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_semantic_action_ids", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM diagnostics WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_diagnostics", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM memberships WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_memberships", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM alerts WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_alerts", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM alert_deduplication_keys WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_alert_deduplication_keys", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM trace_alert_authorizations WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_trace_alert_authorization", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM agent_identities WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_agent_identities", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM trace_external_cgroup_v1_bindings WHERE trace_id=?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_cgroup_v1_binding", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM trace_external_cgroup_v2_bindings WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_trace_external_cgroup_binding", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM trace_resource_scopes WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| {
                RetentionError::new("delete_trace_resource_scope", error.to_string())
            })?;
        transaction
            .execute(
                "DELETE FROM traces WHERE trace_id = ?1",
                params![trace_id.get()],
            )
            .map_err(|error| RetentionError::new("delete_trace", error.to_string()))?;
        let result = transaction
            .commit()
            .map_err(|error| RetentionError::new("commit_purge", error.to_string()));
        drop(connection);
        if result.is_ok() {
            self.event_payload_dictionary()
                .borrow_mut()
                .remove_trace(trace_id.get());
            self.event_path_dictionary()
                .borrow_mut()
                .remove_trace(trace_id.get());
        }
        result
    }
}

#[cfg(test)]
#[path = "../../../../../tests/unit/crates/storage/adapters/sqlite/retention/tests.rs"]
mod tests;
