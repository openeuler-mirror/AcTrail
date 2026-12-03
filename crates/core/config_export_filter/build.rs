#[allow(dead_code)]
#[path = "src/policy.rs"]
mod policy;

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=whitelist.toml");
    println!("cargo:rerun-if-changed=src/policy.rs");
    policy::SelectionDocument::bundled()?;
    Ok(())
}
