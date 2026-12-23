use crate::AppContext;
use anyhow::{ensure, Context as _, Result};
use prometheus_rust_auditor::reporter::{Finding, Severity};
use serde_json::Value;
use std::process::Command;

pub fn run(ctx: &AppContext, findings: &mut Vec<Finding>) -> Result<()> {
    let output = Command::new("cargo")
        .args(["clippy", "--workspace", "--frozen", "--message-format=json"])
        .current_dir(&ctx.config.workspace.path)
        .output()?;

    let mut finished = false;
    let mut artifacts = 0;
    for line in std::str::from_utf8(&output.stdout)?.lines() {
        let v: Value = serde_json::from_str(line).context("invalid Clippy JSON")?;
        ensure!(!finished, "unexpected record after build-finished");
        match v["reason"].as_str() {
            Some("compiler-artifact") => {
                ensure!(v["target"]["name"].is_string(), "missing artifact target");
                artifacts += 1;
            }
            Some("build-script-executed") => {}
            Some("compiler-message") => diagnostic(&v, findings)?,
            Some("build-finished") => {
                ensure!(v["success"] == true, "Clippy build failed");
                finished = true;
            }
            _ => anyhow::bail!("unrecognized Clippy record"),
        }
    }
    ensure!(output.status.success(), "Clippy failed ({})", output.status);
    ensure!(finished && artifacts > 0, "incomplete Clippy stream");
    Ok(())
}

fn diagnostic(v: &Value, findings: &mut Vec<Finding>) -> Result<()> {
    let msg = &v["message"];
    let severity = match msg["level"].as_str() {
        Some("error" | "failure-note") => Severity::High,
        Some("warning") => Severity::Medium,
        Some("note" | "help") => return Ok(()),
        _ => anyhow::bail!("invalid Clippy diagnostic level"),
    };
    let span = &msg["spans"][0];
    findings.push(Finding {
        severity,
        phase: "enforce".into(),
        crate_name: v["target"]["name"].as_str().context("missing target")?.into(),
        message: msg["message"].as_str().context("missing diagnostic message")?.into(),
        file: span["file_name"].as_str().map(str::to_owned),
        line: span["line_start"].as_u64().and_then(|n| u32::try_from(n).ok()),
    });
    Ok(())
}
