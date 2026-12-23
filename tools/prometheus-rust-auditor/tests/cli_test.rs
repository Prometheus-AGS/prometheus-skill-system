//! SK-08. Exercise the production CLI through fresh workspaces and real child
//! processes. Keep the command status, phase coverage and observations aligned.
mod common;

use common::{auditor, fixture};
use predicates::prelude::*;
use serde_json::{json, Value};
use std::fs;

#[test]
fn help_version_and_invalid_format() {
    let root = fixture();
    auditor(&root).arg("--version").assert().success();
    let help = auditor(&root).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    for command in ["audit", "enforce", "format", "deps", "inventory", "partition", "ci", "autonomous"] {
        assert!(help.contains(command), "missing {command}");
    }
    auditor(&root).args(["--format", "bogus", "inventory"]).assert().code(2);
}

#[test]
fn explicit_missing_config_cannot_fall_back_to_an_unintended_workspace() {
    let root = fixture();
    auditor(&root).args(["--config", "absent.toml", "ci", "--write"]).assert().code(2);
    assert!(!root.path().join(".github").exists());
}

#[test]
fn inventory_reports_real_workspace_and_global_flags_precede_subcommand() {
    let root = fixture();
    auditor(&root).args(["--verbose", "inventory"]).assert()
        .success().stdout(predicate::str::starts_with("✓"))
        .stderr(predicate::str::contains("pilot"));
    let out = auditor(&root).args(["--format", "json", "inventory"]).output().unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["phase"], "inventory");
    assert_eq!(v["findings"], json!([]));
    assert_eq!(v["coverage"]["requested"], json!(["inventory"]));
    assert_eq!(v["coverage"]["completed"], json!(["inventory"]));
    assert_eq!(v["coverage"]["unavailable"], json!({}));
    assert_eq!(v["exit_code"], 0);
}

#[test]
fn completed_clean_and_format_finding_have_distinct_exits() {
    let root = fixture();
    for phase in ["enforce", "format"] {
        let out = auditor(&root).args(["--format", "json", phase]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["phase"], phase);
        assert_eq!(v["coverage"]["completed"], json!([phase]));
        assert_eq!(v["findings"], json!([]));
    }
    let ugly = "fn main(   ) {    }\n";
    let path = root.path().join("src/main.rs");
    fs::write(&path, ugly).unwrap();
    let out = auditor(&root).args(["--format", "json", "format"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["exit_code"], 1);
    assert_eq!(v["findings"][0]["severity"], "high");
    assert_eq!(v["coverage"]["completed"], json!(["format"]));
    assert_eq!(fs::read_to_string(path).unwrap(), ugly);
}

#[test]
fn pending_analysis_is_never_clean_even_without_configured_partitions() {
    let root = fixture();
    fs::write(root.path().join("prometheus-auditor.toml"), "[workspace]\npartitions = []\n").unwrap();
    for name in ["partition", "autonomous"] {
        let out = auditor(&root).args(["--format", "json", name]).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["phase"], name);
        assert_eq!(v["exit_code"], 2);
        assert_eq!(v["coverage"]["requested"], json!([name]));
        assert_eq!(v["coverage"]["completed"], json!([]));
        assert!(v["coverage"]["unavailable"][name].as_str().unwrap().contains("not yet implemented"));
    }
}

#[test]
fn sarif_distinguishes_execution_failure_from_a_clean_run() {
    let root = fixture();
    for (phase, code) in [("partition", 2), ("inventory", 0)] {
        let out = auditor(&root).args(["--format", "sarif", phase]).output().unwrap();
        assert_eq!(out.status.code(), Some(code));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["version"], "2.1.0");
        let run = &v["runs"][0];
        assert_eq!(run["invocations"][0]["executionSuccessful"], code == 0);
        assert_eq!(run["invocations"][0]["exitCode"], code);
        assert_eq!(run["properties"]["coverage"]["requested"], json!([phase]));
    }
}
