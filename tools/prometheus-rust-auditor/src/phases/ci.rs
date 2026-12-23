use crate::AppContext;
use anyhow::{ensure, Context as _, Result};
use prometheus_rust_auditor::reporter::{Finding, Severity};
use std::fs;
use std::io::Write as _;

const WORKFLOW_YAML: &str = r#"name: Rust Audit

on:
  workflow_dispatch:

jobs:
  audit:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install Rust toolchain
        uses: dtolnay/rust-toolchain@stable
        with:
          components: clippy, rustfmt

      - name: Clippy
        run: cargo clippy --workspace -- -D warnings

      - name: Format check
        run: cargo fmt --all -- --check

      - name: Tests
        run: cargo test --workspace
"#;

pub fn run(ctx: &AppContext, findings: &mut Vec<Finding>, write: bool) -> Result<()> {
    const DEST: &str = ".github/workflows/rust-audit.yml";
    let message = if write {
        let mut dir = ctx.config.workspace.path.canonicalize()?;
        ensure!(dir.is_dir(), "workspace is not a directory");
        for name in [".github", "workflows"] {
            dir.push(name);
            match fs::create_dir(&dir) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    ensure!(
                        fs::symlink_metadata(&dir)?.file_type().is_dir(),
                        "workflow parent must be a real directory"
                    );
                }
                Err(err) => return Err(err.into()),
            }
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join("rust-audit.yml"))
            .context("cannot create workflow, existing files are preserved")?;
        file.write_all(WORKFLOW_YAML.as_bytes())?;
        file.sync_all()?;
        format!("created {DEST}")
    } else {
        format!("preview {DEST}\n{WORKFLOW_YAML}")
    };
    findings.push(Finding::workspace("ci", Severity::Info, message));
    Ok(())
}
