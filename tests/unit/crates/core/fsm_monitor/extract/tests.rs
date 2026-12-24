// Tests for the corresponding production module.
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
fn command_token_skips_wrapper_value_options() {
    assert_eq!(
        first_command_token("env -u FOO python3 script.py").as_deref(),
        Some("python3")
    );
    assert_eq!(
        first_command_token("env --unset FOO git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("env -C /tmp git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("env --unset=FOO git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("env FOO=bar git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("stdbuf -o L python3 -m pytest").as_deref(),
        Some("python3")
    );
    assert_eq!(
        first_command_token("ionice -c 2 -n 7 git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("exec -a agent git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo -g wheel git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo -D /tmp git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo -R /srv git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo -U nobody git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo --user root git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("ionice -u 1000 -P 123 git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("time -f %e git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("env -- git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("sudo -- git status").as_deref(),
        Some("git")
    );
    assert_eq!(
        first_command_token("stdbuf -- python3 -m pytest").as_deref(),
        Some("python3")
    );
    assert_eq!(
        first_command_token("exec -- git status").as_deref(),
        Some("git")
    );
    assert_eq!(first_command_token(""), None);
    assert_eq!(first_command_token("env"), None);
    assert_eq!(first_command_token("env -u"), None);
    assert_eq!(first_command_token("env -u FOO"), None);
    assert_eq!(first_command_token("stdbuf -o L"), None);
    assert_eq!(
        first_command_token("env -u FOO python3 脚本.py").as_deref(),
        Some("python3")
    );
    assert_eq!(
        first_command_token("env -u 变量 git status").as_deref(),
        Some("git")
    );

    let extractor = ActivityExtractor::new(ModelOptions::default());
    assert_eq!(
        extractor.symbol(&action(
            SemanticActionKind::CommandInvocation,
            "env -u FOO git status"
        )),
        "cmd:vcs"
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
