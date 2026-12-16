//! Unified storage backend trait.

use std::collections::BTreeMap;
use std::time::SystemTime;

use alert_contract::{
    AlertDefinition, AlertDefinitionId, AlertDraft, AlertId, AlertListLimit, AlertStoreError,
    AlertView,
};
use model_core::diagnostics::{DiagnosticRecord, LlmPipelineDiagnostic};
use model_core::event::DomainEvent;
use model_core::ids::TraceId;
use model_core::payload::PayloadSegment;
use model_core::process::{ProcessIdentity, ProcessMembership, ProcessRecord};
use model_core::trace::{TraceHealth, TraceLifecycleState, TraceRecord};
use resource_profiling::model::resource_scope::ResourceScopeLifecycleState;
use resource_profiling::model::resource_scope::TraceResourceScope;
use semantic_action::{
    FileObservationPath, FilePathSetPathPage, FilePathSetWrite, LlmRequestContentPage,
    LlmRequestContentWrite, LlmRequestLineage, LlmRequestLineageWrite, McpJsonRpcContentPage,
    McpJsonRpcContentWrite, SemanticAction, SemanticActionKind, SemanticActionLink,
    SemanticActionPage, SemanticActionStatus,
};

use crate::{
    PayloadSegmentQuery, RetentionCandidate, SnapshotView, StorageError, StorageTransaction,
    TraceFilter, TraceLease, TraceLeasePurpose, TraceTombstone,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TlsFlowDiagnostic {
    pub trace_id: TraceId,
    pub stream_key: String,
    pub direction: i32,
    pub reason_code: i32,
    pub observed_size: u64,
    pub emitted_size: u64,
    pub emitted_at: SystemTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageOpenMode {
    ReadWrite,
    ReadOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionChildRow {
    pub link: SemanticActionLink,
    pub action: SemanticAction,
    pub child_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionDisplayRootChildRow {
    pub root_link: Option<SemanticActionLink>,
    pub action: SemanticAction,
    pub child_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SemanticActionSummary {
    pub actions: usize,
    pub links: usize,
    pub roots: usize,
}

/// Fields needed for behavioural analysis; unlike [`SemanticAction`] this does
/// not hydrate attribute cold fields or links.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionSummary {
    pub action_id: String,
    pub kind: SemanticActionKind,
    pub title: String,
    pub status: SemanticActionStatus,
    pub start_time: SystemTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SemanticActionTraceRevision {
    pub action_count: u64,
    pub action_max_key: i64,
    pub link_count: u64,
    pub link_max_rowid: i64,
    pub state_revision: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionChildPage {
    pub rows: Vec<SemanticActionChildRow>,
    pub total_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionDisplayRootChildPage {
    pub rows: Vec<SemanticActionDisplayRootChildRow>,
    pub total_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionDisplayPathEntry {
    pub parent_action_id: Option<String>,
    pub action_id: String,
    pub offset: usize,
    pub kind: SemanticActionKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SemanticActionChildPageQuery {
    pub offset: usize,
    pub limit: usize,
}

pub trait StorageBackend: crate::CgroupV1BindingStore + crate::CgroupV2BindingStore {
    /// Whether observation records are retained and need protection from purge during history reads.
    fn retains_observations(&self) -> bool;

    fn next_trace_id_seed(&self) -> Result<u64, StorageError>;
    fn next_event_id_seed(&self) -> Result<u64, StorageError>;
    fn next_diagnostic_id_seed(&self) -> Result<u64, StorageError>;
    fn next_payload_segment_id_seed(&self) -> Result<u64, StorageError>;
    /// Creates an owned allocation port sharing this backend's authoritative sequence.
    /// The caller keeps the port for its lifetime. No additional connection is opened.
    fn process_id_allocator(
        &self,
        block_size: u64,
    ) -> Box<dyn process_identity_contracts::ProcessIdAllocator<Error = StorageError>>;
    fn upsert_process_record(&mut self, record: ProcessRecord) -> Result<(), StorageError>;
    fn get_process_record(
        &self,
        identity: ProcessIdentity,
    ) -> Result<Option<ProcessRecord>, StorageError>;
    fn list_process_records(&self) -> Result<Vec<ProcessRecord>, StorageError>;

    fn begin(&mut self) -> Result<Box<dyn StorageTransaction>, StorageError>;

    fn create_trace(&mut self, trace: TraceRecord) -> Result<(), StorageError>;
    fn update_trace_lifecycle(
        &mut self,
        trace_id: TraceId,
        lifecycle_state: TraceLifecycleState,
    ) -> Result<(), StorageError>;
    fn update_trace_health(
        &mut self,
        trace_id: TraceId,
        health: TraceHealth,
    ) -> Result<(), StorageError>;
    fn get_trace(&self, trace_id: TraceId) -> Result<Option<TraceRecord>, StorageError>;
    fn list_traces(&self, filter: &TraceFilter) -> Result<Vec<TraceRecord>, StorageError>;
    fn trace_counts(&self, trace_id: TraceId) -> Result<crate::TraceCounts, StorageError>;
    fn trace_page(&self, query: &crate::TracePageQuery) -> Result<crate::TracePage, StorageError>;
    fn idle_page(&self, query: &crate::IdleQuery) -> Result<crate::IdlePage, StorageError>;

    fn upsert_membership(&mut self, membership: ProcessMembership) -> Result<(), StorageError>;
    fn trace_memberships(&self, trace_id: TraceId) -> Result<Vec<ProcessMembership>, StorageError>;

    fn create_resource_scope(&mut self, scope: TraceResourceScope) -> Result<(), StorageError>;
    fn get_resource_scope(
        &self,
        trace_id: TraceId,
    ) -> Result<Option<TraceResourceScope>, StorageError>;
    fn list_resource_scopes(&self) -> Result<Vec<TraceResourceScope>, StorageError>;
    fn update_resource_scope_state(
        &mut self,
        trace_id: TraceId,
        lifecycle_state: ResourceScopeLifecycleState,

        updated_at: SystemTime,
    ) -> Result<(), StorageError>;

    fn append_event(&mut self, event: DomainEvent) -> Result<(), StorageError>;
    fn list_events(&self, trace_id: TraceId) -> Result<Vec<DomainEvent>, StorageError>;
    fn count_events_by_variant(
        &self,
        trace_id: TraceId,
    ) -> Result<BTreeMap<String, usize>, StorageError>;

    fn append_payload_segment(&mut self, segment: PayloadSegment) -> Result<(), StorageError>;
    fn list_payload_segments(
        &self,
        trace_id: TraceId,
        query: PayloadSegmentQuery,
    ) -> Result<Vec<PayloadSegment>, StorageError>;
    fn count_payload_segments(&self, trace_id: TraceId) -> Result<usize, StorageError>;
    fn retained_payload_bytes(&self, trace_id: TraceId) -> Result<u64, StorageError>;

    fn append_diagnostic(&mut self, diagnostic: DiagnosticRecord) -> Result<(), StorageError>;
    fn list_diagnostics(&self, trace_id: TraceId) -> Result<Vec<DiagnosticRecord>, StorageError>;
    fn append_llm_pipeline_diagnostics(
        &mut self,
        rows: &[LlmPipelineDiagnostic],
    ) -> Result<(), StorageError>;
    fn list_llm_pipeline_diagnostics(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<LlmPipelineDiagnostic>, StorageError>;
    fn append_tls_flow_diagnostics(
        &mut self,
        rows: Vec<TlsFlowDiagnostic>,
    ) -> Result<(), StorageError>;
    fn list_tls_flow_diagnostics(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<TlsFlowDiagnostic>, StorageError>;

    fn register_alert_definition(
        &mut self,
        definition: &AlertDefinition,
    ) -> Result<AlertDefinitionId, AlertStoreError>;
    fn submit_alert(
        &mut self,
        trace_id: TraceId,
        alert_token: &model_core::trace::TraceAlertToken,
        producer_plugin_id: &str,
        draft: &AlertDraft,
        created_at: std::time::SystemTime,
    ) -> Result<alert_contract::AlertSubmitOutcome, AlertStoreError>;
    fn latest_alerts(&self, limit: AlertListLimit) -> Result<Vec<AlertView>, AlertStoreError>;
    fn get_alert(&self, alert_id: AlertId) -> Result<Option<AlertView>, AlertStoreError>;
    fn trace_alerts(
        &self,
        trace_id: TraceId,
        limit: AlertListLimit,
    ) -> Result<Vec<AlertView>, AlertStoreError>;

    fn insert_semantic_action(&mut self, action: SemanticAction) -> Result<(), StorageError>;
    fn update_semantic_action(
        &mut self,
        update: semantic_action::SemanticActionUpdate,
    ) -> Result<(), StorageError>;
    fn upsert_semantic_action_link(&mut self, link: SemanticActionLink)
    -> Result<(), StorageError>;
    fn upsert_file_observation_paths(
        &mut self,
        paths: &[FileObservationPath],
    ) -> Result<(), StorageError>;
    fn upsert_file_path_sets(&mut self, path_sets: &[FilePathSetWrite])
    -> Result<(), StorageError>;
    fn upsert_llm_request_contents(
        &mut self,
        contents: &[LlmRequestContentWrite],
    ) -> Result<(), StorageError>;
    fn upsert_llm_request_lineages(
        &mut self,
        lineages: &[LlmRequestLineageWrite],
    ) -> Result<(), StorageError>;
    fn upsert_mcp_jsonrpc_contents(
        &mut self,
        contents: &[McpJsonRpcContentWrite],
    ) -> Result<(), StorageError>;
    fn list_semantic_actions(&self, trace_id: TraceId)
    -> Result<Vec<SemanticAction>, StorageError>;

    /// Lean action projection for behavioural analysis.
    ///
    /// The default implementation reuses [`Self::list_semantic_actions`]; the
    /// SQLite backend overrides it with a query that skips attribute decoding
    /// and action links.
    fn list_action_summaries(&self, trace_id: TraceId) -> Result<Vec<ActionSummary>, StorageError> {
        Ok(self
            .list_semantic_actions(trace_id)?
            .into_iter()
            .map(|action| ActionSummary {
                action_id: action.action_id,
                kind: action.kind,
                title: action.title,
                status: action.status,
                start_time: action.start_time,
            })
            .collect())
    }
    fn semantic_actions_page(
        &self,
        trace_id: TraceId,
        offset: usize,
        limit: usize,
    ) -> Result<SemanticActionPage, StorageError>;
    /// Select IDs only, newest first, with bounded index scans per requested kind.
    fn recent_action_ids(
        &self,
        query: &crate::RecentActionsQuery,
    ) -> Result<Vec<String>, StorageError>;
    fn timeline_page(
        &self,
        query: &crate::TimelineQuery,
    ) -> Result<crate::TimelinePage, StorageError>;
    fn timeline_bounds(&self, trace_id: TraceId) -> Result<crate::TimelineBounds, StorageError>;
    fn llm_request_lineage(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Option<LlmRequestLineage>, StorageError>;
    fn llm_request_lineages(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<LlmRequestLineage>, StorageError>;
    fn llm_request_trajectory(
        &self,
        trace_id: TraceId,
        trajectory_id: &str,
    ) -> Result<Vec<LlmRequestLineage>, StorageError>;
    fn llm_request_forks(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Vec<LlmRequestLineage>, StorageError>;
    fn list_file_observation_paths(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Vec<FileObservationPath>, StorageError>;
    fn list_semantic_action_links(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<SemanticActionLink>, StorageError>;
    fn semantic_action_links_matching_roles(
        &self,
        trace_id: TraceId,
        roles: &[&str],
    ) -> Result<Vec<SemanticActionLink>, StorageError>;
    fn semantic_actions_matching_kinds(
        &self,
        trace_id: TraceId,
        kinds: &[&str],
    ) -> Result<Vec<SemanticAction>, StorageError>;
    fn semantic_actions_matching_kinds_lite(
        &self,
        trace_id: TraceId,
        kinds: &[&str],
    ) -> Result<Vec<SemanticAction>, StorageError>;
    /// Read requested actions with their attributes and derived relationships,
    /// omitting evidence as with matching_kinds_lite.
    fn semantic_actions_by_ids_lite(
        &self,
        trace_id: TraceId,
        action_ids: &[&str],
    ) -> Result<Vec<SemanticAction>, StorageError>;
    fn semantic_action_summary(
        &self,
        trace_id: TraceId,
    ) -> Result<SemanticActionSummary, StorageError>;
    /// Cheap per-trace change marker used to keep display projections fresh
    /// without invalidating on unrelated database writes.
    fn semantic_action_trace_revision(
        &self,
        trace_id: TraceId,
    ) -> Result<SemanticActionTraceRevision, StorageError>;
    fn observed_agent_semantic_action(
        &self,
        trace_id: TraceId,
    ) -> Result<Option<SemanticAction>, StorageError>;
    fn semantic_action_children(
        &self,
        trace_id: TraceId,
        parent_action_id: &str,
        roles: &[&str],
        child_roles: &[&str],
    ) -> Result<Vec<SemanticActionChildRow>, StorageError>;
    fn semantic_action_children_page(
        &self,
        trace_id: TraceId,
        parent_action_id: &str,
        roles: &[&str],
        child_roles: &[&str],
        page: SemanticActionChildPageQuery,
    ) -> Result<SemanticActionChildPage, StorageError>;
    /// Reads the web display-root page without building the full action projection.
    ///
    /// This is a storage-level display query; web-only legacy LLM normalization and
    /// global cycle removal remain owned by the full projection path.
    /// Actions without a persisted display parent remain roots even when their
    /// timestamps overlap a command. Child counts follow persisted display roles.
    fn semantic_action_display_root_children_page(
        &self,
        trace_id: TraceId,
        display_parent_roles: &[&str],
        root_link_roles: &[&str],
        page: SemanticActionChildPageQuery,
    ) -> Result<SemanticActionDisplayRootChildPage, StorageError>;
    fn semantic_action_display_root_child_count(
        &self,
        trace_id: TraceId,
        display_parent_roles: &[&str],
    ) -> Result<usize, StorageError>;
    /// Returns the position of an eligible root using the root page's ordering.
    fn semantic_action_display_root_offset(
        &self,
        trace_id: TraceId,
        display_parent_roles: &[&str],
        action_id: &str,
    ) -> Result<Option<usize>, StorageError>;
    /// Locates one action and its display ancestors without materializing the
    /// complete semantic-action graph. `after_action_id` selects the next
    /// matching action in chronological display order.
    /// `selected_parent_roles` controls ancestor selection; full display roles
    /// still determine sibling offsets. Root offsets use the root-page predicate.
    fn semantic_action_display_path_to_kind(
        &self,
        trace_id: TraceId,
        display_parent_roles: &[&str],
        selected_parent_roles: &[&str],
        target_kind: &str,
        after_action_id: Option<&str>,
    ) -> Result<Option<Vec<SemanticActionDisplayPathEntry>>, StorageError>;
    /// Locates one action and its display ancestors, in the shape of
    /// `semantic_action_display_path_to_kind`.
    fn semantic_action_display_path_to_action(
        &self,
        trace_id: TraceId,
        display_parent_roles: &[&str],
        selected_parent_roles: &[&str],
        action_id: &str,
    ) -> Result<Option<Vec<SemanticActionDisplayPathEntry>>, StorageError>;
    fn semantic_action_children_matching_kinds(
        &self,
        trace_id: TraceId,
        parent_action_id: &str,
        roles: &[&str],
        child_roles: &[&str],
        child_kinds: &[&str],
    ) -> Result<Vec<SemanticActionChildRow>, StorageError>;
    fn semantic_action_by_id(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Option<SemanticAction>, StorageError>;
    fn file_path_set_paths_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<FilePathSetPathPage>, StorageError>;
    fn llm_request_content_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        offset: usize,
        max_bytes: usize,
    ) -> Result<Option<LlmRequestContentPage>, StorageError>;
    fn action_content_source(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Option<crate::ActionContentSource>, StorageError>;
    fn http_content_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        query: &crate::HttpContentQuery,
    ) -> Result<Option<crate::HttpContentPage>, StorageError>;
    fn llm_request_content_node(
        &self,
        trace_id: TraceId,
        action_id: &str,
        query: &crate::ContentNodeQuery,
    ) -> Result<Option<crate::ContentNodePage>, StorageError>;
    fn mcp_jsonrpc_content_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        max_bytes: usize,
    ) -> Result<Option<McpJsonRpcContentPage>, StorageError>;
    fn semantic_action_command_fallback_children(
        &self,
        trace_id: TraceId,
        command: &SemanticAction,
        display_parent_roles: &[&str],
    ) -> Result<Vec<SemanticAction>, StorageError>;
    fn semantic_action_for_process_kind(
        &self,
        trace_id: TraceId,
        process: &ProcessIdentity,
        kind: &str,
    ) -> Result<Option<SemanticAction>, StorageError>;
    fn semantic_action_child_count(
        &self,
        trace_id: TraceId,
        parent_action_id: &str,
        roles: &[&str],
    ) -> Result<usize, StorageError>;

    fn acquire_trace_lease(
        &mut self,
        trace_id: TraceId,
        purpose: TraceLeasePurpose,
    ) -> Result<TraceLease, StorageError>;
    fn release_trace_lease(&mut self, lease: TraceLease) -> Result<(), StorageError>;
    fn read_snapshot(&self, lease: &TraceLease) -> Result<SnapshotView, StorageError>;

    fn list_terminal_candidates(&self) -> Result<Vec<RetentionCandidate>, StorageError>;
    fn purge_trace(
        &mut self,
        trace_id: TraceId,
        tombstone: TraceTombstone,
    ) -> Result<(), StorageError>;
    fn checkpoint(&mut self) -> Result<(), StorageError>;
}
