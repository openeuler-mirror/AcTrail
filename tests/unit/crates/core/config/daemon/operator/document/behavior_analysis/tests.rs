// Tests for the corresponding production module.
use super::*;

#[test]
fn default_round_trips() {
    let document = BehaviorAnalysisDocument::default();
    let config = document.to_config().unwrap();
    assert_eq!(config, FsmConfig::default());
    assert_eq!(BehaviorAnalysisDocument::from_config(&config), document);
}

#[test]
fn parses_overrides() {
    let document: BehaviorAnalysisDocument = toml::from_str(
        r#"
enabled = true
db_path = "/tmp/fsm.sqlite"
granularity = "kind"
unit = "tool-call"
filter_rare = false
rebuild_policy = "always"
trace_names = ["SWE-opencode"]
"#,
    )
    .unwrap();
    let config = document.to_config().unwrap();
    assert!(config.enabled);
    assert_eq!(config.granularity, Granularity::Kind);
    assert!(!config.filter_rare);
    assert_eq!(config.rebuild_policy, FsmRebuildPolicy::Always);
    assert_eq!(config.trace_names, vec!["SWE-opencode".to_string()]);
}

#[test]
fn legacy_unit_is_accepted_only_as_tool_call() {
    let accepted: BehaviorAnalysisDocument = toml::from_str(r#"unit = "tool-call""#).unwrap();
    assert!(accepted.to_config().is_ok());

    let rejected: BehaviorAnalysisDocument = toml::from_str(r#"unit = "action""#).unwrap();
    assert!(rejected.to_config().is_err());
}

#[test]
fn generated_config_omits_the_removed_unit() {
    let raw = toml::to_string(&BehaviorAnalysisDocument::default()).unwrap();
    assert!(!raw.contains("unit"));
}
