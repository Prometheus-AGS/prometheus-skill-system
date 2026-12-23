use crate::AppContext;
use anyhow::{ensure, Context as _, Result};
use prometheus_rust_auditor::reporter::{Finding, Severity};
use serde_json::Value;
use std::process::{Command, Output};

fn cargo(ctx: &AppContext, args: &[&str]) -> Result<Output> {
    let root = &ctx.config.workspace.path;
    ensure!(root.join("Cargo.lock").is_file(), "Cargo.lock is required");
    Command::new("cargo")
        .args(args)
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(root)
        .output()
        .context("dependency scanner unavailable")
}

pub fn deny(ctx: &AppContext, findings: &mut Vec<Finding>) -> Result<()> {
    let output = cargo(ctx, &["deny", "--frozen", "--format", "json", "check"])?;
    // cargo-deny sends its JSON summary to stderr and encodes failed checks
    // as a bitset. A tool error alone is insufficient evidence of a finding.
    let mut summary = None;
    for line in std::str::from_utf8(&output.stderr)?.lines() {
        let record: Value = serde_json::from_str(line).context("invalid cargo-deny output")?;
        if record["type"].as_str().context("missing cargo-deny record type")? == "summary" {
            ensure!(summary.is_none(), "duplicate cargo-deny summary");
            summary = Some(record);
        }
    }
    let report = summary.context("missing cargo-deny summary")?;
    let mut code = 0;
    for (index, check) in ["advisories", "bans", "licenses", "sources"].iter().enumerate() {
        let count = report["fields"][*check]["errors"].as_u64().context("missing cargo-deny check")?;
        if count > 0 {
            code |= 1 << index;
            findings.push(Finding::workspace(
                "deps",
                Severity::High,
                format!("cargo-deny {check} reported {count} errors"),
            ));
        }
    }
    ensure!(output.status.code() == Some(code), "cargo-deny status mismatch");
    Ok(())
}

pub fn audit(ctx: &AppContext, findings: &mut Vec<Finding>) -> Result<()> {
    let output = cargo(ctx, &["audit", "--no-fetch", "--json", "--file", "Cargo.lock"])?;
    let report: Value = serde_json::from_slice(&output.stdout).context("invalid cargo-audit output")?;
    let vulnerabilities = &report["vulnerabilities"];
    let list = vulnerabilities["list"].as_array().context("missing vulnerability list")?;
    ensure!(
        vulnerabilities["count"].as_u64() == Some(list.len() as u64)
            && vulnerabilities["found"].as_bool() == Some(!list.is_empty()),
        "inconsistent cargo-audit counts"
    );
    for item in list {
        let id = item["advisory"]["id"].as_str().context("missing advisory id")?;
        findings.push(Finding::workspace("deps", Severity::High, format!("cargo-audit {id}")));
    }
    ensure!(
        output.status.code() == Some(i32::from(!list.is_empty())),
        "cargo-audit status mismatch"
    );
    Ok(())
}
