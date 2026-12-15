// Tests for the corresponding production module.
use super::*;

#[test]
fn behavior_analysis_section_is_default_off_and_accepts_fsm_alias() {
    let baseline = OperatorDocument::default_toml().unwrap();
    assert!(baseline.contains("[behavior_analysis]"));
    let with_alias = baseline.replace("[behavior_analysis]", "[fsm]");
    let document = OperatorDocument::parse(&with_alias).unwrap();
    let config = document.to_config().unwrap();
    assert!(!config.fsm.enabled);
}
