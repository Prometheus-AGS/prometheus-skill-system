use crate::{AppContext, Commands};
use anyhow::Result;
use prometheus_rust_auditor::reporter::{Coverage, Finding, Report};

mod ci;
mod deps;
mod enforce;
mod format;
mod inventory;

#[derive(Clone, Copy)]
enum Check {
    Enforce,
    Format,
    Deny,
    Audit,
    Inventory,
    Partition,
    Autonomous,
    Ci(bool),
}

impl Check {
    fn name(self) -> &'static str {
        match self {
            Self::Enforce => "enforce",
            Self::Format => "format",
            Self::Deny => "cargo-deny",
            Self::Audit => "cargo-audit",
            Self::Inventory => "inventory",
            Self::Partition => "partition",
            Self::Autonomous => "autonomous",
            Self::Ci(_) => "ci",
        }
    }

    fn run(self, ctx: &AppContext, findings: &mut Vec<Finding>) -> Result<()> {
        match self {
            Self::Enforce => enforce::run(ctx, findings),
            Self::Format => format::run(ctx, findings),
            Self::Deny => deps::deny(ctx, findings),
            Self::Audit => deps::audit(ctx, findings),
            Self::Inventory => inventory::run(ctx),
            Self::Partition => anyhow::bail!("partition analysis not yet implemented"),
            Self::Autonomous => anyhow::bail!("autonomous audit not yet implemented"),
            Self::Ci(write) => ci::run(ctx, findings, write),
        }
    }
}

pub(super) fn run(command: Commands, ctx: &AppContext) -> Result<i32> {
    use Check::*;
    // Freeze the requested set before running any tool. Coverage defaults to
    // unavailable until each check actually completes.
    let (phase, checks) = match command {
        Commands::Audit => ("audit", vec![Enforce, Format, Deny, Audit, Inventory, Partition]),
        Commands::Enforce => ("enforce", vec![Enforce]),
        Commands::Format => ("format", vec![Format]),
        Commands::Deps => ("deps", vec![Deny, Audit]),
        Commands::Inventory => ("inventory", vec![Inventory]),
        Commands::Partition => ("partition", vec![Partition]),
        Commands::Autonomous => ("autonomous", vec![Autonomous]),
        Commands::Ci { write, .. } => ("ci", vec![Ci(write)]),
    };
    let mut report = Report { phase: phase.into(), findings: vec![] };
    let mut coverage = Coverage::new(checks.iter().map(|check| check.name()));
    for check in checks {
        let result = check.run(ctx, &mut report.findings);
        coverage.record(check.name(), result);
    }
    report.emit(&ctx.format, &coverage)
}
