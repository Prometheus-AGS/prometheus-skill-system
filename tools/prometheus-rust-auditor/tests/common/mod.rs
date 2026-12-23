use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

/// A real standalone Cargo package, isolated from the auditor's target and
/// source tree. The lockfile covers the only package in this offline fixture.
pub fn fixture() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    fs::create_dir(path.join("src")).unwrap();
    fs::write(
        path.join("Cargo.toml"),
        "[package]\nname = \"pilot\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ).unwrap();
    fs::write(
        path.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"pilot\"\nversion = \"0.1.0\"\n",
    ).unwrap();
    fs::write(path.join("src/main.rs"), "fn main() {}\n").unwrap();
    root
}

pub fn auditor(root: &TempDir) -> Command {
    let mut cmd = assert_cmd::cargo::cargo_bin_cmd!("prometheus-rust-auditor");
    cmd.current_dir(root.path())
        .env_remove("CARGO_TARGET_DIR")
        .env("CARGO_NET_OFFLINE", "true");
    cmd
}
