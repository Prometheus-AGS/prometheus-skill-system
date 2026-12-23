use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

use prometheus_rust_auditor::{
    config::{load, AuditorConfig},
    reporter::OutputFormat,
};

mod phases;

#[cfg(not(target_env = "msvc"))]
#[global_allocator]
static ALLOC: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[derive(Debug, Parser)]
#[command(
    name = "prometheus-rust-auditor",
    about = "Inspect Rust workspaces and report missing audit coverage",
    version
)]
struct Cli {
    /// Path to prometheus-auditor.toml (defaults to ./prometheus-auditor.toml)
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Output format
    #[arg(short = 'f', long, default_value = "text")]
    format: String,

    /// Verbose output
    #[arg(short, long)]
    verbose: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect phases 1–5 without generating CI or running a model
    Audit,
    /// Phase 1: enforce Clippy lints
    Enforce,
    /// Phase 2: check formatting with cargo fmt
    Format,
    /// Phase 3: dependency policy (cargo-deny + cargo-audit)
    Deps,
    /// Phase 4: workspace crate inventory
    Inventory,
    /// Phase 5: per-partition architectural invariants
    Partition,
    /// Phase 10: preview a workflow or explicitly create a new one
    Ci {
        /// Print the proposed workflow without changing files (default)
        #[arg(long, conflicts_with = "write")]
        preview: bool,
        /// Create the workflow only if it does not already exist
        #[arg(long)]
        write: bool,
    },
    /// Phases 6–9: autonomous review (currently unavailable)
    Autonomous,
}

pub struct AppContext {
    pub config: AuditorConfig,
    pub format: OutputFormat,
    pub verbose: bool,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(2);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    if let Some(path) = cli.config.as_deref() {
        anyhow::ensure!(path.is_file(), "explicit auditor configuration is missing");
    }
    let config = load(cli.config.as_deref())?;
    let format: OutputFormat = cli.format.parse()?;

    let ctx = AppContext { config, format, verbose: cli.verbose };

    let exit_code = phases::run(cli.command, &ctx)?;
    std::process::exit(exit_code);
}
