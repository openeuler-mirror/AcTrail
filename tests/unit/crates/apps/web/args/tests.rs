use super::*;
use std::fs;
use std::os::unix::fs::symlink;

#[test]
fn web_config_rejects_non_regular_file() {
    let error = parse_args(vec![
        "--config".to_string(),
        "/dev/null".to_string(),
        "--addr".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        "18080".to_string(),
    ])
    .expect_err("non-regular config path must be rejected");
    assert!(
        error
            .to_string()
            .contains("expected a regular configuration file"),
        "unexpected error: {error}"
    );
}

#[test]
fn web_config_follows_symlink_to_regular_file() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("actraild.conf");
    fs::write(
        &target,
        OperatorConfig::default_hierarchical_template().unwrap(),
    )
    .unwrap();
    let link = directory.path().join("actrail.conf");
    symlink(&target, &link).unwrap();

    let config = parse_args(vec![
        "--config".to_string(),
        link.display().to_string(),
        "--addr".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        "18080".to_string(),
    ])
    .expect("symlink to a regular config should load");

    assert_eq!(config.listen_addr, "127.0.0.1:18080".parse().unwrap());
}
