//! Small HTTP boundary for storage views and local plugin administration.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use control_contract::command::{ControlCommand, FsmRebuildCommand};
use control_contract::reply::{ControlReply, FsmRebuildState};
use flate2::Compression;
use flate2::write::GzEncoder;
use model_core::ids::RequestId;
use uds_control_client::{UdsControlClient, UdsSocketTransport};

use crate::args::WebConfig;
use crate::configuration::ConfigEditor;
use crate::{render, view};
use config_core::daemon::OperatorConfig;
use storage_contracts::StorageConfig;
use storage_core::StorageOpenMode;
use storage_factory::open_storage_backend;

#[path = "http/alerts.rs"]
mod alerts;
#[path = "http/checkpoints/mod.rs"]
mod checkpoints;
#[path = "http/cluster_routes.rs"]
mod cluster_routes;
#[path = "http/configuration/endpoint.rs"]
mod configuration;
#[path = "http/idle.rs"]
mod idle;
#[path = "http/plugins.rs"]
mod plugins;
#[path = "http/query.rs"]
mod query;
#[path = "http/resources.rs"]
mod resources;
#[path = "http/timeline.rs"]
mod timeline;
#[path = "http/trace_list.rs"]
mod trace_list;
#[path = "http/trace_routes.rs"]
mod trace_routes;
use cluster_routes::route_cluster_trace_api;
use configuration::{ConfigHttp, ConfigRequestHeaders};
use query::{
    parse_action_tree_page, parse_llm_activity_query, parse_llm_export_query, parse_llm_nav_mode,
    parse_llm_rows_query, parse_time_attribution_range_query, parse_time_attribution_rows_query,
    parse_token_usage_stats_query, parse_u64, percent_decode,
};
use trace_routes::route_trace_api;

const STATUS_OK: &str = "200 OK";
const STATUS_ACCEPTED: &str = "202 Accepted";
const STATUS_BAD_REQUEST: &str = "400 Bad Request";
const STATUS_NOT_FOUND: &str = "404 Not Found";
const STATUS_METHOD_NOT_ALLOWED: &str = "405 Method Not Allowed";
const STATUS_CONFLICT: &str = "409 Conflict";
const STATUS_PAYLOAD_TOO_LARGE: &str = "413 Payload Too Large";
const STATUS_INTERNAL_ERROR: &str = "500 Internal Server Error";
const STATUS_SERVICE_UNAVAILABLE: &str = "503 Service Unavailable";

static FSM_REBUILD_REQUEST_SEQ: AtomicU64 = AtomicU64::new(1);

/// Upper bound for a request body. Every endpoint that reads one parses a small
/// JSON document (config edits, plugin commands, explore queries), so a larger
/// declared length is refused from the header before any buffer is allocated
/// and before the server waits for the body.
const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestBudget {
    Forever,
    Count(usize),
}

pub fn run_server(config: WebConfig) -> Result<(), String> {
    if let Some(cluster_root) = &config.cluster_root {
        view::cluster::validate_cluster_root(cluster_root)?;
    } else {
        validate_storage(&config.storage)?;
    }
    let listener = TcpListener::bind(config.listen_addr)
        .map_err(|error| format!("bind {} failed: {error}", config.listen_addr))?;
    let address = listener.local_addr().map_err(|error| error.to_string())?;
    if let Some(cluster_root) = &config.cluster_root {
        println!(
            "actrailweb listening on http://{address} cluster_root={}",
            cluster_root.display()
        );
    } else {
        println!(
            "actrailweb listening on http://{address} storage_backend={}",
            config.storage.backend().as_str()
        );
    }
    println!("actrailweb is running; press Ctrl-C to stop");
    serve_listener_with_config(listener, config, RequestBudget::Forever)
}

pub fn serve_listener(
    listener: TcpListener,
    storage: StorageConfig,
    request_read_timeout: Option<Duration>,
    budget: RequestBudget,
) -> Result<(), String> {
    let context = WebContext {
        storage,
        cluster_root: None,
        request_read_timeout,
        alerts: Default::default(),
        timeline: timeline::TimelineLimits::load()?,
        idle: idle::IdleLimits::load()?,
        content: query::ContentLimits::load()?,
        trace_list: trace_list::TraceListLimits::load()?,
        operator_config_path: None,
        operator_config: None,
        fsm: None,
        operator_config_text: None,
        config_editor: None,
    };
    serve_listener_context(listener, context, budget)
}

fn serve_listener_with_config(
    listener: TcpListener,
    config: WebConfig,
    budget: RequestBudget,
) -> Result<(), String> {
    let context = WebContext {
        storage: config.storage,
        cluster_root: config.cluster_root,
        request_read_timeout: config.request_read_timeout,
        alerts: config.alerts,
        timeline: timeline::TimelineLimits::load()?,
        idle: idle::IdleLimits::load()?,
        content: query::ContentLimits::load()?,
        trace_list: trace_list::TraceListLimits::load()?,
        operator_config_path: config.operator_config_path.clone(),
        operator_config: config.operator_config,
        fsm: config.fsm,
        operator_config_text: config.operator_config_text,
        config_editor: config
            .operator_config_path
            .map(ConfigEditor::file)
            .transpose()?
            .map(Arc::new),
    };
    serve_listener_context(listener, context, budget)
}

fn serve_listener_context(
    listener: TcpListener,
    context: WebContext,
    budget: RequestBudget,
) -> Result<(), String> {
    match budget {
        RequestBudget::Forever => loop {
            let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
            detach_connection(stream, context.clone());
        },
        RequestBudget::Count(count) => {
            let mut handles = Vec::new();
            for _ in 0..count {
                let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
                handles.push(spawn_connection(stream, context.clone()));
            }
            join_connections(handles)
        }
    }
}

#[derive(Clone)]
struct WebContext {
    storage: StorageConfig,
    cluster_root: Option<std::path::PathBuf>,
    request_read_timeout: Option<Duration>,
    alerts: config_core::daemon::WebAlertsConfig,
    timeline: timeline::TimelineLimits,
    idle: idle::IdleLimits,
    content: query::ContentLimits,
    trace_list: trace_list::TraceListLimits,
    operator_config_path: Option<std::path::PathBuf>,
    operator_config: Option<OperatorConfig>,
    fsm: Option<crate::FsmWebConfig>,
    operator_config_text: Option<Arc<str>>,
    config_editor: Option<Arc<ConfigEditor>>,
}

fn detach_connection(stream: TcpStream, context: WebContext) {
    drop(thread::spawn(move || {
        if let Err(error) = serve_stream(stream, &context) {
            eprintln!("actrailweb request failed: {error}");
        }
    }));
}

fn validate_storage(storage: &StorageConfig) -> Result<(), String> {
    if let Some(path) = storage.path()
        && !path.exists()
    {
        return Err(format!("storage path does not exist: {}", path.display()));
    }
    open_storage_backend(storage, StorageOpenMode::ReadOnly)
        .map(|_| ())
        .map_err(|error| {
            format!(
                "open storage read-only failed: {}: {}",
                error.stage, error.message
            )
        })
}

fn spawn_connection(stream: TcpStream, context: WebContext) -> JoinHandle<Result<(), String>> {
    thread::spawn(move || serve_stream(stream, &context))
}

fn join_connections(handles: Vec<JoinHandle<Result<(), String>>>) -> Result<(), String> {
    for handle in handles {
        let result = handle
            .join()
            .map_err(|_| "actrailweb request worker panicked".to_string())?;
        result?;
    }
    Ok(())
}

fn serve_stream(mut stream: TcpStream, context: &WebContext) -> Result<(), String> {
    stream
        .set_read_timeout(context.request_read_timeout)
        .map_err(|error| format!("set request read timeout failed: {error}"))?;
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        // A client that connects and then stalls or hangs up is an ordinary
        // end to the connection, not a server fault worth logging.
        Err(RequestReadError::ClientGone) => return Ok(()),
        Err(RequestReadError::Invalid(message)) => return Err(message),
        Err(error @ RequestReadError::BodyTooLarge { .. }) => {
            // The peer is still there waiting for an answer; say why the
            // request was dropped instead of closing the socket silently.
            if let Some(response) = error.response() {
                let _ = write_response(&mut stream, &response);
            }
            return Ok(());
        }
    };
    let response = match route(&request, context) {
        Ok(response) => response,
        Err(error) => Response::text(STATUS_INTERNAL_ERROR, error),
    };
    let response = response.with_optional_gzip(request.accepts_gzip);
    match write_response(&mut stream, &response) {
        Ok(()) => Ok(()),
        Err(error) if client_disconnected(&error) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn client_disconnected(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
    )
}

/// Outcome of reading a request head from a freshly accepted socket.
enum RequestReadError {
    /// The peer went away or stayed silent past the read timeout.
    ClientGone,
    /// The request arrived but is unusable.
    Invalid(String),
    /// The request declared a body larger than [`MAX_REQUEST_BODY_BYTES`].
    BodyTooLarge { declared: u64, limit: usize },
}

impl RequestReadError {
    /// A response the server must send before closing, when the error is
    /// something the client asked for rather than a broken connection.
    fn response(&self) -> Option<Response> {
        match self {
            RequestReadError::BodyTooLarge { declared, limit } => Some(Response::text(
                STATUS_PAYLOAD_TOO_LARGE,
                format!("request body of {declared} bytes exceeds the {limit} byte limit"),
            )),
            RequestReadError::ClientGone | RequestReadError::Invalid(_) => None,
        }
    }

    fn from_io(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted => RequestReadError::ClientGone,
            _ => RequestReadError::Invalid(error.to_string()),
        }
    }
}

fn write_response(stream: &mut TcpStream, response: &Response) -> std::io::Result<()> {
    let mut headers = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        response.content_type,
        response.body.len(),
    );
    if let Some(encoding) = response.content_encoding {
        headers.push_str(&format!("Content-Encoding: {encoding}\r\n"));
    }
    if let Some(cache_control) = response.cache_control {
        headers.push_str(&format!("Cache-Control: {cache_control}\r\n"));
    }
    headers.push_str("\r\n");
    stream.write_all(headers.as_bytes())?;
    stream.write_all(&response.body)
}

fn read_request(stream: &mut TcpStream) -> Result<Request, RequestReadError> {
    let local_addr = stream.local_addr().map_err(RequestReadError::from_io)?;
    let peer_addr = stream.peer_addr().map_err(RequestReadError::from_io)?;
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let read = reader
        .read_line(&mut request_line)
        .map_err(RequestReadError::from_io)?;
    if read == 0 {
        // The peer opened a socket and closed it without sending anything.
        return Err(RequestReadError::ClientGone);
    }
    if request_line.trim().is_empty() {
        return Err(RequestReadError::Invalid("empty HTTP request".to_string()));
    }
    let parts = request_line.split_whitespace().collect::<Vec<_>>();
    if parts.len() != 3 {
        return Err(RequestReadError::Invalid(format!(
            "invalid HTTP request line {request_line:?}"
        )));
    }
    let mut accepts_gzip = false;
    let mut content_length = 0usize;
    let mut config_headers = ConfigRequestHeaders::default();
    loop {
        let mut header = String::new();
        let read = reader
            .read_line(&mut header)
            .map_err(RequestReadError::from_io)?;
        if read == 0 {
            return Err(RequestReadError::ClientGone);
        }
        if header == "\r\n" || header == "\n" || header.is_empty() {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some((name, value)) = header.split_once(':') {
            config_headers.capture(name, value.trim());
        }
        if lower.starts_with("accept-encoding:") && lower.contains("gzip") {
            accepts_gzip = true;
        }
        if lower.starts_with("content-length:") {
            let (_, raw) = header.split_once(':').ok_or_else(|| {
                RequestReadError::Invalid(format!("invalid Content-Length header {header:?}"))
            })?;
            let declared = raw.trim().parse::<u64>().map_err(|error| {
                RequestReadError::Invalid(format!("invalid Content-Length header: {error}"))
            })?;
            if declared > MAX_REQUEST_BODY_BYTES as u64 {
                return Err(RequestReadError::BodyTooLarge {
                    declared,
                    limit: MAX_REQUEST_BODY_BYTES,
                });
            }
            content_length = usize::try_from(declared).map_err(|error| {
                RequestReadError::Invalid(format!("invalid Content-Length header: {error}"))
            })?;
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(RequestReadError::from_io)?;
    }
    Ok(Request {
        method: parts[0].to_string(),
        path: parts[1].to_string(),
        accepts_gzip,
        body,
        config_headers,
        local_addr,
        peer_addr,
    })
}

fn fsm_rebuild(context: &WebContext) -> Result<Response, String> {
    let Some(fsm) = context.fsm.as_ref() else {
        return Ok(Response::json_status(
            STATUS_CONFLICT,
            serde_json::json!({ "error": "fsm_disabled" }).to_string(),
        ));
    };
    if !fsm.enabled {
        return Ok(Response::json_status(
            STATUS_CONFLICT,
            serde_json::json!({ "error": "fsm_disabled" }).to_string(),
        ));
    }
    let Some(socket) = fsm.control_socket.as_ref() else {
        return Ok(Response::json_status(
            STATUS_SERVICE_UNAVAILABLE,
            serde_json::json!({ "error": "daemon_control_unavailable" }).to_string(),
        ));
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let request_id = RequestId::new(seed ^ FSM_REBUILD_REQUEST_SEQ.fetch_add(1, Ordering::Relaxed));
    let mut client = UdsControlClient::new(UdsSocketTransport::new(socket.clone()));
    match client.send(ControlCommand::FsmRebuild(FsmRebuildCommand { request_id })) {
        Ok(ControlReply::FsmRebuild(reply)) => {
            let (status, already_running) = match reply.state {
                FsmRebuildState::Accepted => (STATUS_ACCEPTED, false),
                FsmRebuildState::AlreadyBuilding => (STATUS_CONFLICT, true),
            };
            Ok(Response::json_status(
                status,
                serde_json::json!({
                    "state": "building",
                    "already_running": already_running,
                })
                .to_string(),
            ))
        }
        Ok(_) => Ok(Response::json_status(
            STATUS_INTERNAL_ERROR,
            serde_json::json!({ "error": "unexpected_control_reply" }).to_string(),
        )),
        Err(error) => {
            let status = if error.code == "transport" {
                STATUS_SERVICE_UNAVAILABLE
            } else if error.code == "fsm_disabled" {
                STATUS_CONFLICT
            } else {
                STATUS_INTERNAL_ERROR
            };
            Ok(Response::json_status(
                status,
                serde_json::json!({
                    "error": error.code,
                    "message": error.message,
                })
                .to_string(),
            ))
        }
    }
}

fn route(request: &Request, context: &WebContext) -> Result<Response, String> {
    let (path, query) = split_request_target(&request.path);
    if path == "/api/config/editable" {
        return ConfigHttp::new(context.config_editor.as_deref()).route(request);
    }
    if path == "/api/cache/clear" {
        if request.method != "POST" {
            return Ok(Response::text(
                STATUS_METHOD_NOT_ALLOWED,
                "POST required for /api/cache/clear",
            ));
        }
        return Ok(Response::json(view::clear_cache_json()?));
    }
    if path == "/api/stats/fsm/rebuild" {
        if request.method != "POST" {
            return Ok(Response::text(
                STATUS_METHOD_NOT_ALLOWED,
                "POST required for /api/stats/fsm/rebuild",
            ));
        }
        return fsm_rebuild(context);
    }
    if path == "/api/stats/llm-requests/explore" {
        if request.method != "POST" {
            return Ok(Response::text(
                STATUS_METHOD_NOT_ALLOWED,
                "POST required for /api/stats/llm-requests/explore",
            ));
        }
        return String::from_utf8(request.body.clone())
            .map_err(|error| format!("invalid UTF-8 explore request body: {error}"))
            .and_then(|body| view::parse_llm_explore_query(&body))
            .and_then(|query| view::llm_explore_json(&context.storage, query))
            .map(Response::json)
            .or_else(|error| Ok(Response::text(STATUS_BAD_REQUEST, error)));
    }
    if let Some(response) = plugins::PluginHttp::new(
        context.operator_config_path.as_deref(),
        context.operator_config.as_ref(),
    )
    .route(&request.method, path, query, &request.body)
    {
        return response;
    }
    if let Some(response) =
        checkpoints::CheckpointHttp::new(context).route(&request.method, path, query)
    {
        return response;
    }
    if request.method != "GET" {
        return Ok(Response::text(
            STATUS_METHOD_NOT_ALLOWED,
            "only GET is supported",
        ));
    }
    if path == "/" || path.starts_with("/assets/") {
        return Ok(render::asset(path)
            .map(Response::static_asset)
            .unwrap_or_else(|| Response::text(STATUS_NOT_FOUND, "not found")));
    }
    if let Some(response) = resources::ResourceHttp::new(context).route(path, query) {
        return response;
    }
    if let Some(response) = cluster_routes::route_cluster_trace_alerts(path, query, context) {
        return response;
    }
    if let Some(response) =
        alerts::AlertHttp::new(&context.storage, context.alerts).route(path, query)
    {
        return response;
    }
    match path {
        "/api/traces" => match &context.cluster_root {
            Some(cluster_root) => match context.trace_list.parse_cluster(query) {
                Ok(query) => view::cluster::traces_json(cluster_root, &query).map(Response::json),
                Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
            },
            None => match context.trace_list.parse(query) {
                Ok(query) => view::trace_page_json(&context.storage, &query).map(Response::json),
                Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
            },
        },
        "/api/config/current" => view::current_config_json(
            context.operator_config_path.as_deref(),
            context.operator_config.as_ref(),
            context.operator_config_text.as_deref(),
        )
        .map(Response::json),
        "/api/plugins/enabled" => view::plugin_enablement_json(
            context.operator_config_path.as_deref(),
            context.operator_config.as_ref(),
        )
        .map(Response::json),
        "/api/plugins/runtime" => view::runtime_plugin_status_json(
            context.operator_config_path.as_deref(),
            context.operator_config.as_ref(),
        )
        .map(Response::json),
        "/api/daemon/status" => {
            view::daemon_status_json(context.operator_config.as_ref()).map(Response::json)
        }
        "/api/stats/fsm/overview" => match context.fsm.as_ref() {
            Some(fsm) => {
                view::fsm_overview_json(fsm).map(|value| Response::json(value.to_string()))
            }
            None => Ok(Response::json(
                serde_json::json!({ "enabled": false }).to_string(),
            )),
        },
        "/api/stats/token-usage" => match parse_token_usage_stats_query(query) {
            Ok(query) => view::token_usage_stats_json(&context.storage, query).map(Response::json),
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/api/stats/llm-requests/activity" => match parse_llm_activity_query(query) {
            Ok(query) => view::llm_activity_json(&context.storage, query).map(Response::json),
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/api/stats/llm-requests/rows" => match parse_llm_rows_query(query) {
            Ok(query) => view::llm_request_rows_json(&context.storage, query).map(Response::json),
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/api/stats/llm-requests/export.csv" => match parse_llm_export_query(query) {
            Ok(query) => view::llm_export_csv(&context.storage, query).map(Response::csv),
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/api/stats/time-attribution/activity" => match parse_time_attribution_range_query(query) {
            Ok(query) => {
                view::aggregate_time_attribution_json(&context.storage, query).map(Response::json)
            }
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/api/stats/time-attribution/rows" => match parse_time_attribution_rows_query(query) {
            Ok(query) => {
                view::time_attribution_rows_json(&context.storage, query).map(Response::json)
            }
            Err(error) => Ok(Response::text(STATUS_BAD_REQUEST, error)),
        },
        "/health" => Ok(Response::text(STATUS_OK, "ok")),
        _ => match &context.cluster_root {
            Some(cluster_root) => route_cluster_trace_api(
                path,
                query,
                cluster_root,
                &context.timeline,
                &context.idle,
                &context.content,
            ),
            None => route_trace_api(
                path,
                query,
                &context.storage,
                &context.timeline,
                &context.idle,
                &context.content,
            ),
        },
    }
}

fn split_request_target(target: &str) -> (&str, &str) {
    target
        .split_once('?')
        .map(|(path, query)| (path, query))
        .unwrap_or((target, ""))
}

struct Request {
    method: String,
    path: String,
    accepts_gzip: bool,
    body: Vec<u8>,
    config_headers: ConfigRequestHeaders,
    local_addr: std::net::SocketAddr,
    peer_addr: std::net::SocketAddr,
}

struct Response {
    status: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
    content_encoding: Option<&'static str>,
    cache_control: Option<&'static str>,
}

impl Response {
    fn static_asset(asset: render::StaticAsset) -> Self {
        let mut response = Self::text_bytes(STATUS_OK, asset.content_type, asset.body.to_vec());
        response.cache_control = Some("no-cache");
        response
    }

    fn json(body: String) -> Self {
        Self::text_bytes(
            STATUS_OK,
            "application/json; charset=utf-8",
            body.into_bytes(),
        )
    }

    fn json_status(status: &'static str, body: String) -> Self {
        Self::text_bytes(status, "application/json; charset=utf-8", body.into_bytes())
    }

    fn csv(body: String) -> Self {
        Self::text_bytes(STATUS_OK, "text/csv; charset=utf-8", body.into_bytes())
    }

    fn text(status: &'static str, body: impl Into<String>) -> Self {
        Self::text_bytes(
            status,
            "text/plain; charset=utf-8",
            body.into().into_bytes(),
        )
    }

    fn text_bytes(status: &'static str, content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            body,
            content_encoding: None,
            cache_control: None,
        }
    }

    fn with_optional_gzip(mut self, enabled: bool) -> Self {
        if !enabled {
            return self;
        }
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        if encoder.write_all(&self.body).is_err() {
            return self;
        }
        let compressed = match encoder.finish() {
            Ok(body) => body,
            Err(_) => return self,
        };
        if compressed.len() >= self.body.len() {
            return self;
        }
        self.body = compressed;
        self.content_encoding = Some("gzip");
        self
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/crates/apps/web/http/tests.rs"]
mod tests;
