//! SQLite persistence for `fsm_monitor` models.
//!
//! Models live in a dedicated database (default
//! `/var/lib/actrail/analysis/fsm.sqlite`), not in the observation store. Each
//! training run writes a new `model_id` in one transaction and then atomically
//! switches the active pointer, so readers always see a complete model.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fsm_monitor::{DroppedTransition, FsmModel, ModelOptions, MonitorRule, Transition};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;

const SCHEMA_VERSION: &str = "2";

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS fsm_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS fsm_models (
    model_id INTEGER PRIMARY KEY,
    created_at_ns INTEGER NOT NULL,
    options_json TEXT NOT NULL,
    alphabet_json TEXT NOT NULL,
    symbol_counts_json TEXT NOT NULL,
    monitor_json TEXT NOT NULL,
    transition_count INTEGER NOT NULL,
    dropped_count INTEGER NOT NULL,
    trace_count INTEGER NOT NULL,
    corpus_steps INTEGER NOT NULL,
    stats_json TEXT,
    source_signature_json TEXT
);
CREATE TABLE IF NOT EXISTS fsm_transitions (
    model_id INTEGER NOT NULL,
    source_symbol INTEGER NOT NULL,
    symbol INTEGER NOT NULL,
    count INTEGER NOT NULL,
    dropped INTEGER NOT NULL,
    PRIMARY KEY (model_id, source_symbol, symbol)
);
CREATE TABLE IF NOT EXISTS fsm_model_traces (
    model_id INTEGER NOT NULL,
    trace_id INTEGER NOT NULL,
    action_count INTEGER NOT NULL,
    PRIMARY KEY (model_id, trace_id)
);
CREATE TABLE IF NOT EXISTS fsm_build_status (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    state TEXT NOT NULL CHECK (state IN ('building','ready','error')),
    reused INTEGER NOT NULL DEFAULT 0,
    checked_at_ns INTEGER,
    started_at_ns INTEGER,
    finished_at_ns INTEGER,
    traces_done INTEGER NOT NULL DEFAULT 0,
    traces_total INTEGER NOT NULL DEFAULT 0,
    model_id INTEGER,
    error TEXT,
    updated_at_ns INTEGER NOT NULL
);
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FsmBuildState {
    Building,
    Ready,
    Error,
}

impl FsmBuildState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Building => "building",
            Self::Ready => "ready",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "building" => Some(Self::Building),
            "ready" => Some(Self::Ready),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FsmBuildStatus {
    pub state: FsmBuildState,
    pub reused: bool,
    pub checked_at_ns: Option<u64>,
    pub started_at_ns: Option<u64>,
    pub finished_at_ns: Option<u64>,
    pub traces_done: u64,
    pub traces_total: u64,
    pub model_id: Option<u64>,
    pub error: Option<String>,
    pub updated_at_ns: u64,
}

impl Default for FsmBuildStatus {
    fn default() -> Self {
        Self {
            state: FsmBuildState::Building,
            reused: false,
            checked_at_ns: None,
            started_at_ns: None,
            finished_at_ns: None,
            traces_done: 0,
            traces_total: 0,
            model_id: None,
            error: None,
            updated_at_ns: 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FsmStoreError {
    pub stage: String,
    pub message: String,
}

impl FsmStoreError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for FsmStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.stage, self.message)
    }
}

impl std::error::Error for FsmStoreError {}

impl From<rusqlite::Error> for FsmStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new("fsm_sqlite", error.to_string())
    }
}

impl From<serde_json::Error> for FsmStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("fsm_sqlite_json", error.to_string())
    }
}

impl From<std::io::Error> for FsmStoreError {
    fn from(error: std::io::Error) -> Self {
        Self::new("fsm_sqlite_io", error.to_string())
    }
}

fn ensure_column(
    connection: &Connection,
    table: &str,
    column: &str,
    column_type: &str,
) -> Result<(), FsmStoreError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !columns.iter().any(|existing| existing == column) {
        connection.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {column_type}"
        ))?;
    }
    Ok(())
}

fn table_exists(connection: &Connection, table: &str) -> Result<bool, FsmStoreError> {
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn write_status(connection: &Connection, status: &FsmBuildStatus) -> Result<(), FsmStoreError> {
    connection.execute(
        "INSERT INTO fsm_build_status (
            id, state, reused, checked_at_ns, started_at_ns, finished_at_ns,
            traces_done, traces_total, model_id, error, updated_at_ns
         ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(id) DO UPDATE SET
            state = excluded.state,
            reused = excluded.reused,
            checked_at_ns = excluded.checked_at_ns,
            started_at_ns = excluded.started_at_ns,
            finished_at_ns = excluded.finished_at_ns,
            traces_done = excluded.traces_done,
            traces_total = excluded.traces_total,
            model_id = excluded.model_id,
            error = excluded.error,
            updated_at_ns = excluded.updated_at_ns",
        params![
            status.state.as_str(),
            if status.reused { 1i64 } else { 0i64 },
            status.checked_at_ns.map(|value| value as i64),
            status.started_at_ns.map(|value| value as i64),
            status.finished_at_ns.map(|value| value as i64),
            status.traces_done as i64,
            status.traces_total as i64,
            status.model_id.map(|value| value as i64),
            status.error,
            status.updated_at_ns as i64,
        ],
    )?;
    Ok(())
}

pub struct FsmSqliteStore {
    connection: Connection,
    path: PathBuf,
}

impl FsmSqliteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, FsmStoreError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&path)?;
        Self::initialize(connection, path)
    }

    pub fn open_in_memory() -> Result<Self, FsmStoreError> {
        let connection = Connection::open_in_memory()?;
        Self::initialize(connection, PathBuf::from(":memory:"))
    }

    fn initialize(connection: Connection, path: PathBuf) -> Result<Self, FsmStoreError> {
        connection.busy_timeout(Duration::from_millis(5_000))?;
        let _mode: String =
            connection.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        connection.execute_batch(SCHEMA)?;
        ensure_column(&connection, "fsm_models", "stats_json", "TEXT")?;
        ensure_column(&connection, "fsm_models", "source_signature_json", "TEXT")?;
        connection.execute(
            "INSERT INTO fsm_meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SCHEMA_VERSION],
        )?;
        Ok(Self { connection, path })
    }

    /// Open an existing model database without creating or migrating it.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Option<Self>, FsmStoreError> {
        let path = path.as_ref().to_path_buf();
        if !path.is_file() {
            return Ok(None);
        }
        let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(Duration::from_millis(5_000))?;
        Ok(Some(Self { connection, path }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write_status(&self, status: &FsmBuildStatus) -> Result<(), FsmStoreError> {
        write_status(&self.connection, status)
    }

    pub fn read_status(&self) -> Result<Option<FsmBuildStatus>, FsmStoreError> {
        if !table_exists(&self.connection, "fsm_build_status")? {
            return Ok(None);
        }
        self.connection
            .query_row(
                "SELECT state, reused, checked_at_ns, started_at_ns, finished_at_ns,
                        traces_done, traces_total, model_id, error, updated_at_ns
                 FROM fsm_build_status WHERE id = 1",
                [],
                |row| {
                    let state: String = row.get(0)?;
                    Ok(FsmBuildStatus {
                        state: FsmBuildState::parse(&state)
                            .ok_or_else(|| rusqlite::Error::InvalidQuery)?,
                        reused: row.get::<_, i64>(1)? != 0,
                        checked_at_ns: row.get::<_, Option<i64>>(2)?.map(|value| value as u64),
                        started_at_ns: row.get::<_, Option<i64>>(3)?.map(|value| value as u64),
                        finished_at_ns: row.get::<_, Option<i64>>(4)?.map(|value| value as u64),
                        traces_done: row.get::<_, i64>(5)? as u64,
                        traces_total: row.get::<_, i64>(6)? as u64,
                        model_id: row.get::<_, Option<i64>>(7)?.map(|value| value as u64),
                        error: row.get(8)?,
                        updated_at_ns: row.get::<_, i64>(9)? as u64,
                    })
                },
            )
            .optional()
            .map_err(FsmStoreError::from)
    }

    pub fn load_active_signature_json(&self) -> Result<Option<String>, FsmStoreError> {
        let Some(model_id) = self.active_model_id()? else {
            return Ok(None);
        };
        self.connection
            .query_row(
                "SELECT source_signature_json FROM fsm_models WHERE model_id = ?1",
                params![model_id as i64],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map(|value| value.flatten())
            .map_err(FsmStoreError::from)
    }

    pub fn load_active_stats_json(&self) -> Result<Option<String>, FsmStoreError> {
        let Some(model_id) = self.active_model_id()? else {
            return Ok(None);
        };
        self.connection
            .query_row(
                "SELECT stats_json FROM fsm_models WHERE model_id = ?1",
                params![model_id as i64],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map(|value| value.flatten())
            .map_err(FsmStoreError::from)
    }

    pub fn active_model_id(&self) -> Result<Option<u64>, FsmStoreError> {
        let raw: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM fsm_meta WHERE key = 'active_model_id'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|value| value.parse::<u64>().ok()))
    }

    pub fn load_active_model(&self) -> Result<Option<FsmModel>, FsmStoreError> {
        let Some(model_id) = self.active_model_id()? else {
            return Ok(None);
        };
        self.load_model(model_id).map(Some)
    }

    pub fn load_model(&self, model_id: u64) -> Result<FsmModel, FsmStoreError> {
        let row = self
            .connection
            .query_row(
                "SELECT created_at_ns, options_json, alphabet_json, symbol_counts_json,
                        monitor_json, trace_count
                 FROM fsm_models WHERE model_id = ?1",
                params![model_id as i64],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| {
                FsmStoreError::new(
                    "fsm_model_missing",
                    format!("active model {model_id} does not exist"),
                )
            })?;
        let (
            created_at_ns,
            options_json,
            alphabet_json,
            symbol_counts_json,
            monitor_json,
            trace_count,
        ) = row;
        let options: ModelOptions = serde_json::from_str(&options_json)?;
        let alphabet: Vec<String> = serde_json::from_str(&alphabet_json)?;
        let symbol_counts: Vec<u64> = serde_json::from_str(&symbol_counts_json)?;
        let monitor: MonitorRule = serde_json::from_str(&monitor_json)?;
        if alphabet.len() != symbol_counts.len() {
            return Err(FsmStoreError::new(
                "fsm_model_shape",
                "stored alphabet and symbol counts disagree",
            ));
        }

        let state_count = alphabet.len() + 1;
        let mut transitions = vec![Vec::new(); state_count];
        let mut statement = self.connection.prepare(
            "SELECT source_symbol, symbol, count, dropped
             FROM fsm_transitions
             WHERE model_id = ?1
             ORDER BY source_symbol, symbol",
        )?;
        let rows = statement.query_map(params![model_id as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        let mut rare_dropped = Vec::new();
        for row in rows {
            let (source, symbol, count, dropped) = row?;
            let source = source as u32;
            let symbol = symbol as u32;
            let count = count as u64;
            if dropped != 0 {
                rare_dropped.push(DroppedTransition {
                    source,
                    symbol,
                    count,
                });
            } else if let Some(bucket) = transitions.get_mut(source as usize) {
                bucket.push(Transition { symbol, count });
            }
        }

        Ok(FsmModel::from_parts(
            options,
            trace_count as u64,
            alphabet,
            symbol_counts,
            transitions,
            rare_dropped,
            monitor,
            created_at_ns as u64,
        ))
    }

    /// Persist a complete model and make it active in one transaction.
    pub fn save_model(
        &mut self,
        model: &FsmModel,
        traces: &[(u64, usize)],
    ) -> Result<u64, FsmStoreError> {
        self.save_build_result(model, traces, None, None, None)
    }

    /// Persist a model, its metrics/signature and, optionally, the build
    /// status in one transaction.
    pub fn save_build_result(
        &mut self,
        model: &FsmModel,
        traces: &[(u64, usize)],
        stats_json: Option<&str>,
        source_signature_json: Option<&str>,
        status: Option<&FsmBuildStatus>,
    ) -> Result<u64, FsmStoreError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let model_id: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(model_id), 0) + 1 FROM fsm_models",
            [],
            |row| row.get(0),
        )?;
        let options_json = serde_json::to_string(&model.options)?;
        let alphabet_json = serde_json::to_string(&model.alphabet)?;
        let symbol_counts_json = serde_json::to_string(&model.symbol_counts)?;
        let monitor_json = serde_json::to_string(&model.monitor)?;
        let transition_count: usize = model.transitions.iter().map(Vec::len).sum();
        let corpus_steps: u64 = model.symbol_counts.iter().sum();
        transaction.execute(
            "INSERT INTO fsm_models (
                model_id, created_at_ns, options_json, alphabet_json,
                symbol_counts_json, monitor_json, transition_count,
                dropped_count, trace_count, corpus_steps, stats_json,
                source_signature_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                model_id,
                model.created_at_unix_nanos as i64,
                options_json,
                alphabet_json,
                symbol_counts_json,
                monitor_json,
                transition_count as i64,
                model.rare_dropped.len() as i64,
                model.trace_count as i64,
                corpus_steps as i64,
                stats_json,
                source_signature_json,
            ],
        )?;

        {
            let mut insert = transaction.prepare(
                "INSERT INTO fsm_transitions (
                    model_id, source_symbol, symbol, count, dropped
                 ) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (source, outgoing) in model.transitions.iter().enumerate() {
                for transition in outgoing {
                    insert.execute(params![
                        model_id,
                        source as i64,
                        transition.symbol as i64,
                        transition.count as i64,
                        0i64,
                    ])?;
                }
            }
            for transition in &model.rare_dropped {
                insert.execute(params![
                    model_id,
                    transition.source as i64,
                    transition.symbol as i64,
                    transition.count as i64,
                    1i64,
                ])?;
            }
        }

        if !traces.is_empty() {
            let mut insert = transaction.prepare(
                "INSERT INTO fsm_model_traces (model_id, trace_id, action_count)
                 VALUES (?1, ?2, ?3)",
            )?;
            for (trace_id, action_count) in traces {
                insert.execute(params![model_id, *trace_id as i64, *action_count as i64])?;
            }
        }

        transaction.execute(
            "INSERT INTO fsm_meta (key, value) VALUES ('active_model_id', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![model_id.to_string()],
        )?;
        if let Some(status) = status {
            let mut resolved = status.clone();
            resolved.model_id = Some(model_id as u64);
            write_status(&transaction, &resolved)?;
        }
        transaction.commit()?;
        Ok(model_id as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fsm_monitor::{ActionView, FsmTrainer, ModelOptions};
    use semantic_action::{SemanticActionKind, SemanticActionStatus};
    use std::time::SystemTime;

    fn action<'a>(title: &'a str) -> ActionView<'a> {
        ActionView {
            action_id: "a",
            kind: SemanticActionKind::LlmToolCall,
            title,
            status: SemanticActionStatus::Success,
            start_time: SystemTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn round_trip() {
        let mut trainer = FsmTrainer::new(ModelOptions::default());
        trainer.observe_trace(&[action("LLM tool call read"), action("LLM tool call bash")]);
        trainer.observe_trace(&[action("LLM tool call read"), action("LLM tool call read")]);
        let model = trainer.finish();
        let mut store = FsmSqliteStore::open_in_memory().unwrap();
        let id = store.save_model(&model, &[(1, 2), (2, 2)]).unwrap();
        assert_eq!(store.active_model_id().unwrap(), Some(id));
        let loaded = store.load_active_model().unwrap().unwrap();
        assert_eq!(loaded.alphabet, model.alphabet);
        assert_eq!(loaded.symbol_counts, model.symbol_counts);
        assert_eq!(loaded.transitions, model.transitions);
        assert_eq!(loaded.trace_count, model.trace_count);
        assert_eq!(
            loaded.created_at_unix_nanos > 0,
            model.created_at_unix_nanos > 0
        );
    }

    #[test]
    fn status_and_signature_round_trip() {
        let mut trainer = FsmTrainer::new(ModelOptions::default());
        trainer.observe_trace(&[action("LLM tool call read")]);
        let model = trainer.finish();
        let mut store = FsmSqliteStore::open_in_memory().unwrap();
        let status = FsmBuildStatus {
            state: FsmBuildState::Ready,
            reused: false,
            checked_at_ns: Some(10),
            started_at_ns: Some(1),
            finished_at_ns: Some(2),
            traces_done: 1,
            traces_total: 1,
            model_id: Some(1),
            error: None,
            updated_at_ns: 2,
        };
        let model_id = store
            .save_build_result(
                &model,
                &[(1, 1)],
                Some("{\"corpus_fitness\":1.0}"),
                Some("{\"storage_id\":\"db\"}"),
                Some(&status),
            )
            .unwrap();
        assert_eq!(
            store.load_active_signature_json().unwrap().as_deref(),
            Some("{\"storage_id\":\"db\"}")
        );
        let read = store.read_status().unwrap().unwrap();
        assert_eq!(read.state, FsmBuildState::Ready);
        assert_eq!(read.model_id, Some(model_id));
        assert_eq!(read.started_at_ns, Some(1));
    }

    #[test]
    fn read_only_open_does_not_create_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fsm.sqlite");
        {
            let mut store = FsmSqliteStore::open(&path).unwrap();
            let mut trainer = FsmTrainer::new(ModelOptions::default());
            trainer.observe_trace(&[action("LLM tool call read")]);
            let model = trainer.finish();
            store.save_model(&model, &[(1, 1)]).unwrap();
        }
        let store = FsmSqliteStore::open_read_only(&path).unwrap().unwrap();
        assert!(store.load_active_model().unwrap().is_some());
        let missing = directory.path().join("missing.sqlite");
        assert!(FsmSqliteStore::open_read_only(&missing).unwrap().is_none());
        assert!(!missing.exists());
    }
}
