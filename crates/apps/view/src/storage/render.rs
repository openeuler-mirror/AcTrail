//! Text rendering for storage-backed viewer output.

#[path = "render/json.rs"]
mod json;
#[path = "render/network.rs"]
mod network;
#[path = "render/payload.rs"]
mod payload;

use std::collections::BTreeMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use model_core::diagnostics::DiagnosticRecord;
use model_core::event::{DomainEvent, EventPayload, NetPayload};
use model_core::payload::PayloadSegment;
use model_core::process::ProcessMembership;
use model_core::trace::TraceRecord;
use semantic_action::{SemanticAction, SemanticActionKind, SemanticActionLink, attr_keys as attrs};
use storage_core::SnapshotView;

use crate::command::{PayloadFormat, RowLimit};
use crate::table::Table;

pub(super) fn render_summary(snapshot: &SnapshotView) -> String {
    let net_count = snapshot
        .events
        .iter()
        .filter(|event| is_network_event(event))
        .count();
    format!(
        "Trace {} title={} state={} health={:?} profile={}\nroot_process_id={} processes={} events={} network_events={} diagnostics={}",
        snapshot.trace.trace_id,
        snapshot.trace.display_name,
        snapshot.trace.lifecycle_state.as_display_str(),
        snapshot.trace.health,
        snapshot.trace.profile_name,
        snapshot.trace.root_process_identity.get(),
        snapshot.memberships.len(),
        snapshot.events.len(),
        net_count,
        snapshot.diagnostics.len()
    )
}

pub(super) fn render_traces(traces: Vec<TraceRecord>, row_limit: Option<RowLimit>) -> String {
    let mut table = Table::new(&[
        "TRACE",
        "NAME",
        "ROOT_PROCESS",
        "STATE",
        "HEALTH",
        "CREATED",
    ]);
    for trace in limit_vec(traces, row_limit) {
        table.push(vec![
            trace.trace_id.to_string(),
            trace.display_name.to_string(),
            trace.root_process_identity.get().to_string(),
            trace.lifecycle_state.as_display_str().to_string(),
            format!("{:?}", trace.health),
            format_time(trace.timings.created_at),
        ]);
    }
    render_table(table, "no traces")
}

pub(super) fn render_traces_json(
    traces: Vec<TraceRecord>,
    row_limit: Option<RowLimit>,
) -> Result<String, String> {
    json::render_traces(limit_vec(traces, row_limit))
}

pub(super) fn render_processes(
    memberships: Vec<ProcessMembership>,
    row_limit: Option<RowLimit>,
) -> String {
    let mut table = Table::new(&["PROCESS", "STATE", "EXIT", "PARENT_PROCESS"]);
    for membership in limit_vec(memberships, row_limit) {
        table.push(vec![
            membership.identity.get().to_string(),
            format!("{:?}", membership.state),
            membership
                .exit_status
                .and_then(|status| status.code)
                .map(|code| code.to_string())
                .unwrap_or_default(),
            membership
                .inherited_from
                .map(|parent| parent.get().to_string())
                .unwrap_or_default(),
        ]);
    }
    render_table(table, "no processes")
}

pub(super) fn render_events(events: Vec<DomainEvent>, row_limit: Option<RowLimit>) -> String {
    let mut table = Table::new(&["EVENT", "DOMAIN", "PROCESS", "OPERATION", "DETAIL"]);
    for event in limit_vec(events, row_limit) {
        table.push(vec![
            event.envelope.event_id.to_string(),
            format!("{:?}", event.envelope.kind),
            event.envelope.process.get().to_string(),
            event_operation(&event),
            event_detail(&event),
        ]);
    }
    render_table(table, "no events")
}

pub(super) fn render_events_json(
    events: Vec<DomainEvent>,
    row_limit: Option<RowLimit>,
) -> Result<String, String> {
    json::render_events(limit_vec(events, row_limit))
}

pub(super) fn render_network(events: Vec<DomainEvent>, row_limit: Option<RowLimit>) -> String {
    network::render_network(events, row_limit)
}

pub(super) fn render_payloads(segments: Vec<PayloadSegment>) -> String {
    payload::render_payloads(segments)
}

pub(super) fn render_payloads_json(segments: Vec<PayloadSegment>) -> Result<String, String> {
    json::render_payloads(segments)
}

pub(super) fn render_payload(segment: PayloadSegment, format: PayloadFormat) -> String {
    payload::render_payload(segment, format)
}

pub(super) fn render_tls_flow_diagnostics(
    diagnostics: Vec<storage_core::TlsFlowDiagnostic>,
) -> String {
    let mut table = Table::new(&[
        "STREAM",
        "DIRECTION",
        "REASON",
        "OBSERVED",
        "EMITTED",
        "EMITTED_AT",
    ]);
    for diagnostic in diagnostics {
        table.push(vec![
            diagnostic.stream_key,
            if diagnostic.direction == 0 {
                "outbound".to_string()
            } else {
                "inbound".to_string()
            },
            tls_flow_reason_name(diagnostic.reason_code),
            diagnostic.observed_size.to_string(),
            diagnostic.emitted_size.to_string(),
            format_time(diagnostic.emitted_at),
        ]);
    }
    render_table(table, "no tls flow diagnostics")
}

fn tls_flow_reason_name(code: i32) -> String {
    match code {
        1 => "unknown_stream_threshold".to_string(),
        2 => "binary_unknown_stream".to_string(),
        3 => "http1_header_too_large".to_string(),
        4 => "large_non_text_transfer".to_string(),
        5 => "h2_binary_data".to_string(),
        6 => "h2_data_probe_exceeded".to_string(),
        7 => "flow_drop_discontinuity".to_string(),
        8 => "binary_body".to_string(),
        _ => format!("unknown({code})"),
    }
}

pub(super) fn render_semantic_actions(
    actions: Vec<SemanticAction>,
    row_limit: Option<RowLimit>,
) -> String {
    let mut table = Table::new(&[
        "ACTION",
        "KIND",
        "PROCESS",
        "STATUS",
        "COMPLETENESS",
        "EVIDENCE",
        "TITLE",
    ]);
    for action in limit_vec(actions, row_limit) {
        let title = if action.kind == SemanticActionKind::FileModify
            && action
                .attributes
                .get(attrs::file::OPERATION)
                .is_some_and(|operation| operation == "rename")
        {
            let paths = RenamePaths {
                source: action.attributes.get(attrs::file::PATH).map(String::as_str),
                metadata: &action.attributes,
            };
            format!("rename {paths}")
        } else {
            action.title
        };
        table.push(vec![
            action.action_id,
            action.kind.as_str().to_string(),
            action.process.get().to_string(),
            action.status.as_str().to_string(),
            action.completeness.as_str().to_string(),
            action.evidence.len().to_string(),
            title,
        ]);
    }
    render_table(table, "no semantic actions")
}

pub(super) fn render_semantic_actions_json(
    actions: Vec<SemanticAction>,
    links: Vec<SemanticActionLink>,
    row_limit: Option<RowLimit>,
) -> Result<String, String> {
    json::render_semantic_actions(limit_vec(actions, row_limit), links)
}

pub(super) fn render_diagnostics(
    diagnostics: Vec<DiagnosticRecord>,
    row_limit: Option<RowLimit>,
) -> String {
    let mut table = Table::new(&["DIAG", "SEVERITY", "KIND", "MESSAGE"]);
    for diagnostic in limit_vec(diagnostics, row_limit) {
        table.push(vec![
            diagnostic.diagnostic_id.to_string(),
            format!("{:?}", diagnostic.severity),
            format!("{:?}", diagnostic.kind),
            diagnostic.message,
        ]);
    }
    render_table(table, "no diagnostics")
}

pub(super) fn reject_limit(
    row_limit: Option<RowLimit>,
    command: &'static str,
) -> Result<(), String> {
    if row_limit.is_some() {
        return Err(format!("{command} does not accept --head or --tail"));
    }
    Ok(())
}

fn event_operation(event: &DomainEvent) -> String {
    match &event.payload {
        EventPayload::Process(payload) => payload.operation.clone(),
        EventPayload::Net(payload) => payload
            .metadata
            .get("operation")
            .cloned()
            .unwrap_or_default(),
        EventPayload::File(payload) => payload.operation.clone(),
        EventPayload::Ipc(payload) => payload.channel.clone(),
        EventPayload::Stdio(payload) => payload.stream.clone(),
        EventPayload::Application(payload) => payload.operation.clone(),

        EventPayload::Control(payload) => payload.action.clone(),
        EventPayload::Loss(payload) => payload.reason.clone(),
        EventPayload::Label(payload) => payload.provider.clone(),
        EventPayload::Enforcement(payload) => payload.operation.clone(),
    }
}

fn event_detail(event: &DomainEvent) -> String {
    match &event.payload {
        EventPayload::Process(payload) => process_detail(payload),
        EventPayload::Net(payload) => network_detail(payload),
        EventPayload::File(payload) => file_detail(payload),
        EventPayload::Ipc(payload) => ipc_detail(payload),
        EventPayload::Application(payload) => application_detail(payload),

        EventPayload::Label(payload) => label_detail(payload),
        EventPayload::Enforcement(payload) => enforcement_detail(payload),
        _ => String::new(),
    }
}

fn process_detail(payload: &model_core::event::ProcessPayload) -> String {
    match payload.operation.as_str() {
        "fork" => payload
            .parent
            .as_ref()
            .map(|parent| format!("parent={}", parent.get()))
            .unwrap_or_default(),
        "exec" => payload
            .executable
            .clone()
            .or_else(|| payload.metadata.get("executable").cloned())
            .unwrap_or_else(|| "unavailable".to_string()),
        "exit" => payload
            .metadata
            .get("exit_code")
            .map(|code| format!("code={code}"))
            .unwrap_or_default(),
        "signal" => format!(
            "signal={} target_pid={} result={}",
            payload.metadata.get("signal").cloned().unwrap_or_default(),
            payload
                .metadata
                .get("target_pid")
                .cloned()
                .unwrap_or_default(),
            payload.metadata.get("result").cloned().unwrap_or_default()
        ),
        _ => String::new(),
    }
}

fn is_network_event(event: &DomainEvent) -> bool {
    matches!(event.payload, EventPayload::Net(_))
}

fn network_detail(payload: &NetPayload) -> String {
    network::network_detail(payload)
}

fn file_detail(payload: &model_core::event::FilePayload) -> String {
    if let Some(summary) = &payload.io_summary {
        let mut detail = format!(
            "path={} token={} errno={}",
            payload.path.as_deref().unwrap_or("unavailable"),
            summary.file_token,
            summary.errno
        );
        if let Some(count) = summary.operations {
            detail.push_str(&format!(" operations={count}"));
        }
        if let Some(bytes) = summary.bytes {
            detail.push_str(&format!(" bytes={bytes}"));
        }
        return detail;
    }
    let result = payload
        .result
        .map(|value| value.to_string())
        .unwrap_or_default();
    if payload.operation == "rename" {
        let paths = RenamePaths {
            source: payload.path.as_deref(),
            metadata: &payload.metadata,
        };
        return format!("path={paths} result={result}");
    }
    format!(
        "path={} result={}",
        payload.path.clone().unwrap_or_default(),
        result
    )
}

struct RenamePaths<'a> {
    source: Option<&'a str>,
    metadata: &'a BTreeMap<String, String>,
}

impl fmt::Display for RenamePaths<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const UNKNOWN_PATH: &str = "<unknown>";

        let source = self.source.filter(|path| !path.is_empty());
        write!(formatter, "{} → ", source.unwrap_or(UNKNOWN_PATH))?;
        let Some(target) = self
            .metadata
            .get("target_path")
            .filter(|path| !path.is_empty())
        else {
            return formatter.write_str(UNKNOWN_PATH);
        };

        formatter.write_str(target)?;
        if self
            .metadata
            .get("target_path_resolution")
            .is_some_and(|resolution| {
                matches!(
                    resolution.as_str(),
                    "unresolved_relative" | "unresolved_proc_fd"
                )
            })
        {
            formatter.write_str(" (unresolved)")?;
        }
        if self
            .metadata
            .get("target_path_truncated")
            .is_some_and(|truncated| truncated == "true")
        {
            formatter.write_str(" (truncated)")?;
        }
        Ok(())
    }
}

fn ipc_detail(payload: &model_core::event::IpcPayload) -> String {
    let operation = payload
        .metadata
        .get("operation")
        .cloned()
        .unwrap_or_default();
    let size = payload
        .size
        .map(|value| value.to_string())
        .unwrap_or_default();
    format!(
        "channel={} operation={} peer={} size={}",
        payload.channel,
        operation,
        payload.peer.clone().unwrap_or_default(),
        size
    )
}

fn application_detail(payload: &model_core::event::ApplicationPayload) -> String {
    format!("{} {}", payload.protocol, payload.summary)
}

fn label_detail(payload: &model_core::event::LabelPayload) -> String {
    let confidence = payload
        .confidence_millis
        .map(|value| value.to_string())
        .unwrap_or_default();
    let evidence = payload
        .evidence
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("confidence_millis={confidence} evidence={evidence}")
}

fn enforcement_detail(payload: &model_core::event::EnforcementPayload) -> String {
    let metadata = payload
        .metadata
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(",");
    let base = format!(
        "decision={} path={} rule_id={} result={} backend={}",
        payload.decision,
        payload.path.clone().unwrap_or_default(),
        payload.rule_id.clone().unwrap_or_default(),
        payload.result,
        payload.backend
    );
    if metadata.is_empty() {
        base
    } else {
        format!("{base} metadata={metadata}")
    }
}

fn limit_vec<T>(mut items: Vec<T>, row_limit: Option<RowLimit>) -> Vec<T> {
    match row_limit {
        Some(RowLimit::Head(count)) => {
            items.truncate(count);
            items
        }
        Some(RowLimit::Tail(count)) if items.len() > count => items.split_off(items.len() - count),
        Some(RowLimit::Tail(_)) | None => items,
    }
}

fn render_table(table: Table, empty_message: &str) -> String {
    if table.is_empty() {
        empty_message.to_string()
    } else {
        table.render()
    }
}

fn format_time(time: SystemTime) -> String {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs().to_string(),
        Err(_) => "before-unix-epoch".to_string(),
    }
}
