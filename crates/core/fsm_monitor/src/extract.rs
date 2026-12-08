//! Activity extraction `phi`.
//!
//! The prototype (`experimental/agent_fsm/trailfsm/extract.py`) maps each
//! semantic action to a symbol using the tool name, the first command token or
//! the semantic-action kind. This module keeps the same rules but reads only
//! the fields already available in an action summary (kind, title, status,
//! start time), so training never decodes cold attributes.

use std::collections::HashMap;
use std::sync::OnceLock;

use semantic_action::{SemanticActionKind, SemanticActionStatus};

use crate::options::{Granularity, ModelOptions};

pub const MAX_RECENT: usize = 16;

/// The subset of a semantic action needed by the FSM.
#[derive(Clone, Copy, Debug)]
pub struct ActionView<'a> {
    pub action_id: &'a str,
    pub kind: SemanticActionKind,
    pub title: &'a str,
    pub status: SemanticActionStatus,
    pub start_time: std::time::SystemTime,
}

const INTENT_KINDS: [SemanticActionKind; 3] = [
    SemanticActionKind::LlmToolCall,
    SemanticActionKind::McpToolCall,
    SemanticActionKind::CommandInvocation,
];

pub const fn category_of_kind(kind: SemanticActionKind) -> &'static str {
    match kind {
        SemanticActionKind::ProcessExec
        | SemanticActionKind::ProcessExit
        | SemanticActionKind::ProcessForkAttempt => "process",
        SemanticActionKind::AgentIdentity
        | SemanticActionKind::AgentExit
        | SemanticActionKind::AgentInvocation
        | SemanticActionKind::AgentContextCompact => "agent",
        SemanticActionKind::FileModify
        | SemanticActionKind::FileRead
        | SemanticActionKind::FileWrite
        | SemanticActionKind::FileTtyIo
        | SemanticActionKind::FileBulkRead
        | SemanticActionKind::FsEnumerate => "file",
        SemanticActionKind::HttpMessage
        | SemanticActionKind::WebSocketMessage
        | SemanticActionKind::SseStream
        | SemanticActionKind::SseEvent => "network",
        SemanticActionKind::LlmCall
        | SemanticActionKind::LlmRequest
        | SemanticActionKind::LlmResponse => "llm",
        SemanticActionKind::LlmToolCall
        | SemanticActionKind::LlmToolResult
        | SemanticActionKind::McpToolCall
        | SemanticActionKind::McpRequest
        | SemanticActionKind::McpResponse
        | SemanticActionKind::McpStdin
        | SemanticActionKind::McpStdout => "tool",
        SemanticActionKind::EnforcementDecision => "enforcement",
        SemanticActionKind::CommandInvocation => "command",
    }
}

const COMMAND_CATEGORIES: &[(&str, &str)] = &[
    ("git", "vcs"),
    ("hg", "vcs"),
    ("svn", "vcs"),
    ("jj", "vcs"),
    ("gh", "vcs"),
    ("glab", "vcs"),
    ("npm", "package"),
    ("npx", "package"),
    ("yarn", "package"),
    ("pnpm", "package"),
    ("pip", "package"),
    ("pip3", "package"),
    ("cargo", "package"),
    ("apt", "package"),
    ("apt-get", "package"),
    ("dnf", "package"),
    ("yum", "package"),
    ("apk", "package"),
    ("brew", "package"),
    ("poetry", "package"),
    ("uv", "package"),
    ("conda", "package"),
    ("gem", "package"),
    ("make", "build"),
    ("cmake", "build"),
    ("ninja", "build"),
    ("gcc", "build"),
    ("clang", "build"),
    ("tsc", "build"),
    ("vite", "build"),
    ("webpack", "build"),
    ("gradle", "build"),
    ("mvn", "build"),
    ("rustc", "build"),
    ("esbuild", "build"),
    ("rollup", "build"),
    ("pytest", "test"),
    ("jest", "test"),
    ("mocha", "test"),
    ("ctest", "test"),
    ("tox", "test"),
    ("vitest", "test"),
    ("unittest", "test"),
    ("grep", "search"),
    ("rg", "search"),
    ("ag", "search"),
    ("ack", "search"),
    ("find", "search"),
    ("fd", "search"),
    ("locate", "search"),
    ("fzf", "search"),
    ("ls", "file"),
    ("cat", "file"),
    ("head", "file"),
    ("tail", "file"),
    ("sed", "file"),
    ("awk", "file"),
    ("cp", "file"),
    ("mv", "file"),
    ("rm", "file"),
    ("mkdir", "file"),
    ("rmdir", "file"),
    ("touch", "file"),
    ("chmod", "file"),
    ("chown", "file"),
    ("stat", "file"),
    ("tree", "file"),
    ("df", "file"),
    ("du", "file"),
    ("ln", "file"),
    ("tee", "file"),
    ("less", "file"),
    ("more", "file"),
    ("wc", "file"),
    ("sort", "file"),
    ("uniq", "file"),
    ("cut", "file"),
    ("tr", "file"),
    ("strings", "file"),
    ("file", "file"),
    ("readlink", "file"),
    ("realpath", "file"),
    ("tar", "file"),
    ("zip", "file"),
    ("unzip", "file"),
    ("gzip", "file"),
    ("ps", "process"),
    ("top", "process"),
    ("htop", "process"),
    ("kill", "process"),
    ("pkill", "process"),
    ("mpstat", "process"),
    ("free", "process"),
    ("uptime", "process"),
    ("lscpu", "process"),
    ("lspci", "process"),
    ("lsblk", "process"),
    ("nproc", "process"),
    ("hostname", "process"),
    ("uname", "process"),
    ("whoami", "process"),
    ("id", "process"),
    ("env", "process"),
    ("printenv", "process"),
    ("date", "process"),
    ("sleep", "process"),
    ("systemctl", "process"),
    ("service", "process"),
    ("journalctl", "process"),
    ("dmesg", "process"),
    ("nice", "process"),
    ("taskset", "process"),
    ("nohup", "process"),
    ("timeout", "process"),
    ("watch", "process"),
    ("xargs", "process"),
    ("true", "process"),
    ("false", "process"),
    ("curl", "network"),
    ("wget", "network"),
    ("nc", "network"),
    ("netcat", "network"),
    ("ping", "network"),
    ("ssh", "network"),
    ("scp", "network"),
    ("rsync", "network"),
    ("dig", "network"),
    ("nslookup", "network"),
    ("traceroute", "network"),
    ("ss", "network"),
    ("netstat", "network"),
    ("openssl", "network"),
    ("bash", "shell"),
    ("sh", "shell"),
    ("zsh", "shell"),
    ("fish", "shell"),
    ("dash", "shell"),
    ("python", "runtime"),
    ("python3", "runtime"),
    ("node", "runtime"),
    ("nodejs", "runtime"),
    ("deno", "runtime"),
    ("bun", "runtime"),
    ("ruby", "runtime"),
    ("perl", "runtime"),
    ("php", "runtime"),
    ("java", "runtime"),
    ("dotnet", "runtime"),
    ("go", "runtime"),
    ("docker", "container"),
    ("podman", "container"),
    ("kubectl", "container"),
    ("helm", "container"),
    ("nerdctl", "container"),
    ("opencode", "agent"),
    ("claude", "agent"),
    ("codex", "agent"),
    ("aider", "agent"),
    ("cursor", "agent"),
];

fn command_categories() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| COMMAND_CATEGORIES.iter().copied().collect())
}

pub fn command_category(token: &str) -> &'static str {
    let name = basename(token).to_ascii_lowercase();
    command_categories()
        .get(name.as_str())
        .copied()
        .unwrap_or("command")
}

pub fn first_command_token(command_line: &str) -> Option<String> {
    let tokens: Vec<&str> = command_line.split_whitespace().collect();
    let mut index = 0usize;
    loop {
        let token = *tokens.get(index)?;
        match basename(token).as_str() {
            "sudo" => {
                index += 1;
                while let Some(candidate) = tokens.get(index) {
                    if *candidate == "-u" || *candidate == "--user" {
                        index += 2;
                    } else if candidate.starts_with('-') {
                        index += 1;
                    } else {
                        break;
                    }
                }
            }
            "env" => {
                index += 1;
                while let Some(candidate) = tokens.get(index) {
                    if candidate.starts_with('-') || is_assignment(candidate) {
                        index += 1;
                    } else {
                        break;
                    }
                }
            }
            "time" | "nohup" | "command" | "builtin" | "exec" => {
                index = skip_flags(&tokens, index + 1);
            }
            "nice" => {
                index = skip_flags_with_values(&tokens, index + 1, &["-n", "--adjustment"]);
            }
            "timeout" => {
                index = skip_flags_with_values(
                    &tokens,
                    index + 1,
                    &["-k", "--kill-after", "-s", "--signal"],
                );
                // The first non-flag token is the duration, not the command.
                if tokens.get(index).is_some() && !tokens[index].starts_with('-') {
                    index += 1;
                }
            }
            "stdbuf" | "ionice" => {
                index = skip_flags_with_values(&tokens, index + 1, &[]);
            }
            _ => return Some(normalize_token(token)),
        }
    }
}

fn skip_flags(tokens: &[&str], mut index: usize) -> usize {
    while tokens
        .get(index)
        .is_some_and(|token| token.starts_with('-'))
    {
        index += 1;
    }
    index
}

fn skip_flags_with_values(tokens: &[&str], mut index: usize, value_flags: &[&str]) -> usize {
    while let Some(token) = tokens.get(index) {
        if !token.starts_with('-') {
            break;
        }
        index += if value_flags.contains(token) { 2 } else { 1 };
    }
    index
}

fn is_assignment(token: &str) -> bool {
    match token.split_once('=') {
        Some((name, _)) if !name.is_empty() => name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_'),
        _ => false,
    }
}

fn normalize_token(token: &str) -> String {
    basename(token).to_string()
}

fn basename(token: &str) -> String {
    let token = token.trim_matches(|character| character == '\'' || character == '"');
    token
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(token)
        .to_string()
}

/// Case-sensitive glob matching with `*` and `?` (the patterns used by the
/// prototype filters). Character classes are not supported.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut previous = vec![false; text.len() + 1];
    previous[0] = true;
    for character in pattern {
        let mut current = vec![false; text.len() + 1];
        if character == '*' {
            current[0] = previous[0];
            for index in 1..=text.len() {
                current[index] = previous[index] || current[index - 1];
            }
        } else {
            for index in 1..=text.len() {
                current[index] =
                    previous[index - 1] && (character == '?' || character == text[index - 1]);
            }
        }
        previous = current;
    }
    previous[text.len()]
}

pub struct ActivityExtractor {
    options: ModelOptions,
    command_categories: &'static HashMap<&'static str, &'static str>,
}

impl ActivityExtractor {
    pub fn new(options: ModelOptions) -> Self {
        Self {
            options,
            command_categories: command_categories(),
        }
    }

    pub fn options(&self) -> &ModelOptions {
        &self.options
    }

    pub fn symbol(&self, action: &ActionView<'_>) -> String {
        let symbol = match self.options.granularity {
            Granularity::Category => category_of_kind(action.kind).to_string(),
            Granularity::Kind => action.kind.as_str().to_string(),
            Granularity::Tool => self.tool_symbol(action, false),
            Granularity::Command => self.tool_symbol(action, true),
        };
        truncate(symbol, self.options.max_symbol_chars.max(1))
    }

    pub fn is_excluded(&self, action: &ActionView<'_>) -> bool {
        if self.options.drop_exec_failures
            && matches!(
                action.kind,
                SemanticActionKind::CommandInvocation | SemanticActionKind::ProcessExec
            )
            && action.status == SemanticActionStatus::Error
        {
            return true;
        }
        let symbol = self.symbol(action);
        let category = category_of_kind(action.kind);
        if !self.options.include_kinds.is_empty()
            && !matches_any(&self.options.include_kinds, action, &symbol, category)
        {
            return true;
        }
        if matches_any(&self.options.exclude_kinds, action, &symbol, category) {
            return true;
        }
        matches_any(&self.options.exclude_categories, action, &symbol, category)
    }

    pub fn sequence(&self, actions: &[ActionView<'_>]) -> Vec<String> {
        actions
            .iter()
            .filter(|action| !self.is_excluded(action) && is_intent(action.kind))
            .map(|action| self.symbol(action))
            .collect()
    }

    fn tool_symbol(&self, action: &ActionView<'_>, command_detail: bool) -> String {
        if let Some((namespace, name)) = tool_name(action.kind, action.title) {
            return format!("{namespace}:{name}");
        }
        if matches!(
            action.kind,
            SemanticActionKind::CommandInvocation | SemanticActionKind::ProcessExec
        ) && let Some(token) = first_command_token(action.title)
        {
            let namespace = if action.kind == SemanticActionKind::CommandInvocation {
                "cmd"
            } else {
                "exec"
            };
            let detail = if command_detail {
                token
            } else {
                self.command_categories
                    .get(basename(&token).to_ascii_lowercase().as_str())
                    .copied()
                    .unwrap_or("command")
                    .to_string()
            };
            return format!("{namespace}:{detail}");
        }
        action.kind.as_str().to_string()
    }
}

fn tool_name(kind: SemanticActionKind, title: &str) -> Option<(&'static str, &str)> {
    let (namespace, prefix) = match kind {
        SemanticActionKind::LlmToolCall => ("tool", "LLM tool call "),
        SemanticActionKind::McpToolCall => ("mcp", "MCP tool "),
        _ => return None,
    };
    let name = title.strip_prefix(prefix)?.trim();
    (!name.is_empty()).then_some((namespace, name))
}

fn matches_any(patterns: &[String], action: &ActionView<'_>, symbol: &str, category: &str) -> bool {
    patterns.iter().any(|pattern| {
        glob_match(pattern, action.kind.as_str())
            || glob_match(pattern, symbol)
            || glob_match(pattern, category)
    })
}

fn is_intent(kind: SemanticActionKind) -> bool {
    INTENT_KINDS.contains(&kind)
}

fn truncate(text: String, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text;
    }
    let mut truncated: String = text.chars().take(limit.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action<'a>(kind: SemanticActionKind, title: &'a str) -> ActionView<'a> {
        ActionView {
            action_id: "a",
            kind,
            title,
            status: SemanticActionStatus::Success,
            start_time: std::time::SystemTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn tool_symbol_uses_title_prefix() {
        let extractor = ActivityExtractor::new(ModelOptions::default());
        assert_eq!(
            extractor.symbol(&action(
                SemanticActionKind::LlmToolCall,
                "LLM tool call bash"
            )),
            "tool:bash"
        );
        assert_eq!(
            extractor.symbol(&action(
                SemanticActionKind::McpToolCall,
                "MCP tool read_file"
            )),
            "mcp:read_file"
        );
    }

    #[test]
    fn command_symbol_uses_category() {
        let extractor = ActivityExtractor::new(ModelOptions::default());
        assert_eq!(
            extractor.symbol(&action(
                SemanticActionKind::CommandInvocation,
                "git rev-parse --git-common-dir"
            )),
            "cmd:vcs"
        );
        assert_eq!(
            extractor.symbol(&action(SemanticActionKind::ProcessExec, "/usr/bin/git")),
            "exec:vcs"
        );
    }

    #[test]
    fn timeout_wrapper_is_unwrapped() {
        let extractor = ActivityExtractor::new(ModelOptions::default());
        assert_eq!(
            extractor.symbol(&action(
                SemanticActionKind::CommandInvocation,
                "timeout 90 python3 -m pytest"
            )),
            "cmd:runtime"
        );
    }

    #[test]
    fn failed_exec_is_dropped() {
        let extractor = ActivityExtractor::new(ModelOptions::default());
        let mut failed = action(
            SemanticActionKind::CommandInvocation,
            "/usr/bin/bash -c true",
        );
        failed.status = SemanticActionStatus::Error;
        assert!(extractor.is_excluded(&failed));
    }

    #[test]
    fn sequence_keeps_intent_only() {
        let extractor = ActivityExtractor::new(ModelOptions::default());
        let actions = [
            action(SemanticActionKind::FileRead, ""),
            action(SemanticActionKind::LlmToolCall, "LLM tool call read"),
            action(SemanticActionKind::CommandInvocation, "ls -la"),
        ];
        assert_eq!(
            extractor.sequence(&actions),
            vec!["tool:read".to_string(), "cmd:file".to_string()]
        );
    }

    #[test]
    fn glob_matching() {
        assert!(glob_match("llm.*", "llm.tool_call"));
        assert!(glob_match("tool:*", "tool:bash"));
        assert!(glob_match("*:xiaoo", "cmd:xiaoo"));
        assert!(!glob_match("cmd:*", "tool:bash"));
    }
}
