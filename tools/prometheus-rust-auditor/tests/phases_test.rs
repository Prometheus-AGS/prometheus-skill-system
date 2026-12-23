//! PRS-A01 and PRS-E01. Check the aggregate, explicit workflow action and
//! failure paths at their process and filesystem boundaries.
mod common;

use common::{auditor, fixture};
use serde_json::{json, Value};
use std::fs;
use tempfile::TempDir;

fn report(root: &TempDir, args: &[&str], code: i32) -> Value {
    let output = auditor(root).args(["--format", "json"]).args(args).output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{}", String::from_utf8_lossy(&output.stdout));
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["exit_code"], code);
    doc
}

const WORKFLOW: &str = ".github/workflows/rust-audit.yml";

#[test]
fn aggregate_preserves_workspace_and_retains_findings_when_coverage_is_incomplete() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join("src/main.rs"), "fn main(  ) {   }\n").unwrap();
    let expected = json!(["enforce", "format", "cargo-deny", "cargo-audit", "inventory", "partition"]);
    for existing in [false, true] {
        let mut watched = vec!["Cargo.toml", "Cargo.lock", "src/main.rs"];
        if existing {
            fs::create_dir_all(path.join(".github/workflows")).unwrap();
            fs::write(path.join(WORKFLOW), "name: user-owned\n").unwrap();
            watched.push(WORKFLOW);
        }
        let read = || watched.iter().map(|p| fs::read(path.join(p)).unwrap()).collect::<Vec<_>>();
        let before = read();
        let v = report(&root, &["audit"], 2);
        assert_eq!(v["phase"], "audit");
        let coverage = &v["coverage"];
        assert_eq!(coverage["requested"], expected);
        assert!(coverage["unavailable"]["partition"].is_string());
        let done = coverage["completed"].as_array().unwrap();
        assert!(done.contains(&json!("format")));
        assert!(done.contains(&json!("inventory")));
        for check in expected.as_array().unwrap() {
            assert_ne!(done.contains(check), coverage["unavailable"][check.as_str().unwrap()].is_string());
        }
        assert!(v["findings"].as_array().unwrap().iter().any(|f| f["phase"] == "format"));
        assert_eq!(before, read());
        assert_eq!(path.join(".github").exists(), existing);
    }
}

#[test]
fn preview_is_read_only_and_explicit_workflow_creation_never_overwrites() {
    let root = fixture();
    let dest = root.path().join(WORKFLOW);
    for args in [&["ci"][..], &["ci", "--preview"][..]] {
        let preview = report(&root, args, 0);
        assert_eq!(preview["phase"], "ci");
        let message = preview["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains(WORKFLOW));
        assert!(message.contains("workflow_dispatch"));
        assert!(!root.path().join(".github").exists());
    }
    report(&root, &["ci", "--write"], 0);
    let contents = fs::read_to_string(&dest).unwrap();
    for action in ["cargo clippy", "cargo fmt", "cargo test"] {
        assert!(contents.contains(action));
    }
    fs::write(&dest, "operator bytes").unwrap();
    let conflict = report(&root, &["ci", "--write"], 2);
    assert!(conflict["coverage"]["unavailable"]["ci"].is_string());
    assert_eq!(fs::read_to_string(dest).unwrap(), "operator bytes");
}

#[test]
fn failed_real_children_and_missing_lockfile_are_unavailable() {
    let root = fixture();
    fs::remove_file(root.path().join("Cargo.lock")).unwrap();
    let deps = report(&root, &["deps"], 2);
    assert_eq!(deps["coverage"]["requested"], json!(["cargo-deny","cargo-audit"]));
    assert_eq!(deps["coverage"]["unavailable"].as_object().unwrap().len(), 2);
    fs::write(root.path().join("Cargo.toml"), "[invalid").unwrap();
    for phase in ["inventory", "enforce", "format"] {
        let v = report(&root, &[phase], 2);
        assert!(v["coverage"]["unavailable"][phase].is_string());
    }
    assert!(!root.path().join("Cargo.lock").exists());
}

#[cfg(unix)]
#[test]
fn zero_exit_with_corrupted_or_incomplete_stream_cannot_override_missing_evidence() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture();
    // Supplemental fault injection at the Cargo process boundary, after the
    // independent real-workspace cases. Never modify the host's toolchain.
    let cargo = root.path().join("cargo");
    for data in ["malformed", r#"{"reason":"build-finished","success":true}"#] {
        fs::write(&cargo, format!("#!/bin/sh\nprintf '%s\\n' '{data}'\nexit 0\n")).unwrap();
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o700)).unwrap();
        let out = auditor(&root).env("PATH", root.path()).args(["--format", "json", "enforce"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        let why = v["coverage"]["unavailable"]["enforce"].as_str().unwrap();
        assert!(why.contains("invalid Clippy JSON") || why.contains("incomplete Clippy stream"));
    }
}
