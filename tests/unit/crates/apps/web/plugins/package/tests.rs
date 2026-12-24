// Tests for the corresponding production module.
use super::*;
use std::os::unix::fs::symlink;

const MANIFEST: &str = r#"[general]
id = "test-plugin"
api_version = "actrail.plugin.v2"
role = "observation-consumer"
runtime = "builtin"

[host]
capabilities = []

[plugin_config]
format = "toml"
schema_ref = "schema.json"
required = false
"#;

#[test]
fn plugin_config_symlink_cannot_escape_package() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let package_path = root.join("demo");
    fs::create_dir_all(&package_path).unwrap();
    fs::write(package_path.join("demo.plugin.toml"), MANIFEST).unwrap();
    fs::write(package_path.join("schema.json"), "{}").unwrap();
    let outside = root.join("outside.toml");
    fs::write(&outside, "value = 1\n").unwrap();
    symlink(&outside, package_path.join("demo.config.toml")).unwrap();

    let package = InstalledPackage::inspect(&root, package_path, 4096);
    let issue = package
        .issue
        .expect("plugin config escape must fail package inspection");
    assert!(issue.contains("escapes package"), "{issue}");
    assert!(package.plugin_config_path.is_none());
}
