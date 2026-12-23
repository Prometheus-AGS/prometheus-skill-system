use crate::AppContext;
use anyhow::{ensure, Result};
use prometheus_rust_auditor::reporter::{Finding, Severity};
use std::process::Command;

pub fn run(ctx: &AppContext, findings: &mut Vec<Finding>) -> Result<()> {
    let output = Command::new("cargo")
        .args(["fmt", "--all", "--", "--check"])
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TERM_COLOR", "never")
        .current_dir(&ctx.config.workspace.path)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    // rustfmt --check returns 1 both on a diff and on some execution errors.
    // Only a positive diff on a completed check is a formatting finding.
    let diff = std::str::from_utf8(&output.stdout)?;
    let has_diff = diff.lines().any(|line| line.starts_with("Diff in "));
    if has_diff {
        findings.push(Finding::workspace("format", Severity::High, "rustfmt found a difference"));
    }
    ensure!(
        output.status.code() == Some(1) && has_diff && output.stderr.is_empty(),
        "cargo fmt did not complete cleanly ({})", output.status
    );
    Ok(())
}
