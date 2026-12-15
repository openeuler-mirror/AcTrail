//! Storage boundary for semantic actions.

use model_core::ids::TraceId;

use crate::model::{
    FileObservationPath, FilePathSetPathPage, FilePathSetWrite, LlmRequestContentPage,
    LlmRequestContentWrite, LlmRequestLineage, LlmRequestLineageWrite, McpJsonRpcContentPage,
    McpJsonRpcContentWrite, SemanticAction, SemanticActionLink, SemanticActionPage,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticActionStoreError {
    pub stage: String,
    pub message: String,
    /// A rejected optional update has made no persistent changes.
    pub supplement_rejection: Option<SemanticAttributeSupplementRejection>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticAttributeSupplementRejection {
    Identity,
    Conflict,
}

impl SemanticActionStoreError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
            supplement_rejection: None,
        }
    }

    pub fn supplement_rejected(
        rejection: SemanticAttributeSupplementRejection,
        stage: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
            supplement_rejection: Some(rejection),
        }
    }
}

pub trait SemanticActionWriteStore {
    fn insert_semantic_action(
        &mut self,
        action: SemanticAction,
    ) -> Result<(), SemanticActionStoreError>;

    fn update_semantic_action(
        &mut self,
        update: crate::SemanticActionUpdate,
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_semantic_action_link(
        &mut self,
        link: SemanticActionLink,
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_file_observation_paths(
        &mut self,
        paths: &[FileObservationPath],
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_file_path_sets(
        &mut self,
        path_sets: &[FilePathSetWrite],
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_llm_request_contents(
        &mut self,
        contents: &[LlmRequestContentWrite],
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_llm_request_lineages(
        &mut self,
        lineages: &[LlmRequestLineageWrite],
    ) -> Result<(), SemanticActionStoreError>;

    fn upsert_mcp_jsonrpc_contents(
        &mut self,
        contents: &[McpJsonRpcContentWrite],
    ) -> Result<(), SemanticActionStoreError>;
}

pub trait SemanticActionReadStore {
    fn list_semantic_actions(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<SemanticAction>, SemanticActionStoreError>;

    fn semantic_actions_page(
        &self,
        trace_id: TraceId,
        offset: usize,
        limit: usize,
    ) -> Result<SemanticActionPage, SemanticActionStoreError>;

    fn list_file_observation_paths(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Vec<FileObservationPath>, SemanticActionStoreError>;

    fn list_semantic_action_links(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<SemanticActionLink>, SemanticActionStoreError>;

    fn file_path_set_paths_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<FilePathSetPathPage>, SemanticActionStoreError>;

    /// Read canonical request content starting at the UTF-8 byte offset.
    fn llm_request_content_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        offset: usize,
        max_bytes: usize,
    ) -> Result<Option<LlmRequestContentPage>, SemanticActionStoreError>;

    fn llm_request_lineage(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Option<LlmRequestLineage>, SemanticActionStoreError>;

    fn llm_request_lineages(
        &self,
        trace_id: TraceId,
    ) -> Result<Vec<LlmRequestLineage>, SemanticActionStoreError>;

    fn llm_request_trajectory(
        &self,
        trace_id: TraceId,
        trajectory_id: &str,
    ) -> Result<Vec<LlmRequestLineage>, SemanticActionStoreError>;

    fn llm_request_forks(
        &self,
        trace_id: TraceId,
        action_id: &str,
    ) -> Result<Vec<LlmRequestLineage>, SemanticActionStoreError>;

    fn mcp_jsonrpc_content_page(
        &self,
        trace_id: TraceId,
        action_id: &str,
        max_bytes: usize,
    ) -> Result<Option<McpJsonRpcContentPage>, SemanticActionStoreError>;
}
