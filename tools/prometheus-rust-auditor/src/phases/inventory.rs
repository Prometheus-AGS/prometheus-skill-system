use crate::AppContext;
use anyhow::Result;
use prometheus_rust_auditor::scanner::{assign_partitions, discover_workspace_crates};
use std::collections::BTreeMap;

pub fn run(ctx: &AppContext) -> Result<()> {
    let crates = discover_workspace_crates(&ctx.config.workspace.path)?;
    let assigned = assign_partitions(&crates, &ctx.config.workspace.partitions);

    if ctx.verbose {
        let mut by_partition: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (partition, krate) in &assigned {
            by_partition.entry(partition.as_str()).or_default().push(&krate.name);
        }
        eprintln!("Inventory: {} crates across {} partitions", crates.len(), by_partition.len());
        for (partition, names) in &by_partition {
            eprintln!("  {partition}: [{}]", names.join(", "));
        }
    }

    Ok(())
}
