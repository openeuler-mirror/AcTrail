//! Batch metadata loaders for semantic action tree children.

use std::collections::{BTreeMap, BTreeSet};

use model_core::ids::TraceId;
use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};
use semantic_action::{SemanticActionLinkRole, SemanticActionStoreError, attr_keys as attrs};

use crate::semantic_actions::codebook::sqlite::{link_role_code, link_role_code_from_str};
use crate::semantic_actions::tree::SemanticActionChildRow;

pub(super) fn load_child_metadata(
    connection: &Connection,
    trace_id: TraceId,
    children: &mut [SemanticActionChildRow],
    child_roles: &[&str],
) -> Result<(), SemanticActionStoreError> {
    let action_ids = children
        .iter()
        .map(|child| child.action.action_id.clone())
        .collect::<Vec<_>>();
    let mut child_counts = display_child_counts(connection, trace_id, &action_ids, child_roles)?;

    for child in children {
        child.child_count = child_counts
            .remove(&child.action.action_id)
            .unwrap_or_default();
    }
    Ok(())
}

pub(super) fn child_count_for_parent(
    connection: &Connection,
    trace_id: TraceId,
    parent_action_id: &str,
    roles: &[&str],
) -> Result<usize, SemanticActionStoreError> {
    let mut counts =
        display_child_counts(connection, trace_id, &[parent_action_id.to_string()], roles)?;
    Ok(counts.remove(parent_action_id).unwrap_or_default())
}

pub(super) fn invalidated_action_attrs(
    attributes: &std::collections::BTreeMap<String, String>,
) -> bool {
    attributes
        .get(attrs::actrail::ACTION_VALID)
        .is_some_and(|value| value == "false")
}

/// Shared eligibility for child pages, counts, and navigation. Apply this
/// before DISTINCT/GROUP BY and pagination, using persisted hot metadata.
pub(super) fn display_child_link_predicate(link: &str, child: &str) -> String {
    let conflicted_roles = [
        SemanticActionLinkRole::AgentPerformedAction,
        SemanticActionLinkRole::CommandContainsCommandInvocation,
        SemanticActionLinkRole::CommandContainsMcpToolCall,
    ]
    .map(link_role_code)
    .map(|code| code.to_string())
    .join(",");
    format!(
        "{link}.valid = 1 AND {child}.action_valid_code = 1
        AND NOT ({child}.process_parent_conflict = 1
                 AND {link}.role_code IN ({conflicted_roles}))"
    )
}

pub(super) fn effective_incoming_link_absence_predicate(child_alias: &str) -> String {
    effective_link_absence_predicate(child_alias, None)
}

pub(super) fn display_parent_link_absence_predicate(roles: &[&str], child_alias: &str) -> String {
    if roles.is_empty() {
        return String::new();
    }
    effective_link_absence_predicate(child_alias, Some(roles))
}

pub(super) fn push_display_parent_link_values(
    values: &mut Vec<Value>,
    roles: &[&str],
) -> Result<(), SemanticActionStoreError> {
    if roles.is_empty() {
        return Ok(());
    }
    push_effective_link_values(values, Some(roles))
}

pub(super) fn push_effective_link_values(
    values: &mut Vec<Value>,
    roles: Option<&[&str]>,
) -> Result<(), SemanticActionStoreError> {
    if let Some(roles) = roles {
        for role in roles {
            values.push(Value::Integer(i64::from(link_role_code_from_str(role)?)));
        }
    }
    values.push(Value::Integer(i64::from(link_role_code(
        SemanticActionLinkRole::AgentPerformedAction,
    ))));
    values.push(Value::Integer(i64::from(link_role_code(
        SemanticActionLinkRole::CommandContainsCommandInvocation,
    ))));
    values.push(Value::Integer(i64::from(link_role_code(
        SemanticActionLinkRole::CommandContainsMcpToolCall,
    ))));
    Ok(())
}

pub(super) fn display_parent_link_value_count(roles: &[&str]) -> usize {
    if roles.is_empty() {
        0
    } else {
        effective_link_value_count(Some(roles))
    }
}

pub(super) fn effective_link_value_count(roles: Option<&[&str]>) -> usize {
    roles.map_or(3, |roles| roles.len() + 3)
}

pub(super) fn display_child_counts(
    connection: &Connection,
    trace_id: TraceId,
    parent_action_ids: &[String],
    roles: &[&str],
) -> Result<BTreeMap<String, usize>, SemanticActionStoreError> {
    if parent_action_ids.is_empty() || roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let parent_action_ids = parent_action_ids.iter().cloned().collect::<BTreeSet<_>>();
    let query = format!(
        "SELECT parent_ids.action_id AS parent_action_id,
                COUNT(DISTINCT child.action_key) AS child_count
         FROM semantic_action_links link
         JOIN semantic_actions child ON child.action_key = link.child_action_key
         JOIN semantic_action_ids parent_ids ON parent_ids.action_key = link.parent_action_key
         WHERE link.trace_id = ?
           AND parent_ids.action_id IN ({})
           AND link.role_code IN ({})
           AND {}
         GROUP BY parent_ids.action_id",
        sql_placeholders(parent_action_ids.len()),
        sql_placeholders(roles.len()),
        display_child_link_predicate("link", "child"),
    );
    let values = child_count_query_values(trace_id, &parent_action_ids, roles)?;
    let mut statement = connection.prepare(&query).map_err(|error| {
        SemanticActionStoreError::new("prepare_semantic_action_child_count", error.to_string())
    })?;
    let rows = statement
        .query_map(params_from_iter(values), |row| {
            Ok((
                row.get::<_, String>("parent_action_id")?,
                row.get::<_, usize>("child_count")?,
            ))
        })
        .map_err(|error| {
            SemanticActionStoreError::new("query_semantic_action_child_count", error.to_string())
        })?;
    rows.collect::<Result<BTreeMap<_, _>, _>>()
        .map_err(|error| {
            SemanticActionStoreError::new("map_semantic_action_child_count", error.to_string())
        })
}

fn effective_link_absence_predicate(child_alias: &str, roles: Option<&[&str]>) -> String {
    let role_filter = roles
        .map(|roles| format!("AND link.role_code IN ({})", sql_placeholders(roles.len())))
        .unwrap_or_default();
    format!(
        "AND NOT EXISTS (
           SELECT 1
           FROM semantic_action_links link
           JOIN semantic_actions parent
             ON parent.action_key = link.parent_action_key
           WHERE link.trace_id = {child_alias}.trace_id
             AND link.child_action_key = {child_alias}.action_key
             {role_filter}
             AND link.valid = 1
             AND parent.action_valid_code = 1
             AND NOT (
               (link.role_code = ? OR link.role_code = ? OR link.role_code = ?)
               AND {child_alias}.process_parent_conflict = 1
             )
         )"
    )
}

fn child_count_query_values(
    trace_id: TraceId,
    parent_action_ids: &BTreeSet<String>,
    roles: &[&str],
) -> Result<Vec<Value>, SemanticActionStoreError> {
    let trace_id = i64::try_from(trace_id.get()).map_err(|error| {
        SemanticActionStoreError::new("semantic_action_trace_id_param", error.to_string())
    })?;
    let mut values = Vec::with_capacity(1 + parent_action_ids.len() + roles.len());
    values.push(Value::Integer(trace_id));
    values.extend(parent_action_ids.iter().cloned().map(Value::Text));
    for role in roles {
        values.push(Value::Integer(i64::from(link_role_code_from_str(role)?)));
    }
    Ok(values)
}

fn sql_placeholders(count: usize) -> String {
    std::iter::repeat("?")
        .take(count)
        .collect::<Vec<_>>()
        .join(",")
}
