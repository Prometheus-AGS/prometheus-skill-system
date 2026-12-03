//! Project the current signed KBD state for one focused launcher invocation.
use anyhow::{ensure, Context, Result};
use kbd_runtime::{
    focused_validation::parse_scope, validation_freeze::membership_sha256, GateKind, RuntimeState,
};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn print(
    state: &RuntimeState,
    phase: &str,
    scenario: &str,
    prepared_root: &Path,
    position: u32,
) -> Result<()> {
    let root = prepared_root.to_str().context("prepared root must be UTF-8")?;
    ensure!(prepared_root.is_absolute(), "prepared root must be absolute");
    let mut matches = state.focused_validation_grants.iter().filter(|(_, record)| {
        let grant = &record.manifest;
        grant.phase_id == phase && grant.scenario_id == scenario && grant.prepared_root == root
    });
    let (id, record) = matches.next().context("no focused grant matches the requested scope")?;
    ensure!(matches.next().is_none(), "ambiguous focused grant scope");
    ensure!(
        (position as usize) < record.manifest.steps.len(),
        "position is outside the selected focused grant"
    );
    let binding = state.phase_closure.phases.get(phase)
        .and_then(|row| row.binding.as_ref()).context("phase has no current binding")?;
    let scenario_digest = binding.scenario_digests.get(scenario)
        .context("scenario is absent from the current binding")?;
    let freeze = state.validation_freeze.as_ref().context("no validation freeze")?;
    let mut active = BTreeMap::new();
    for (key, gate) in &state.active_gates {
        if gate.kind != GateKind::Integration || gate.phase_id.as_deref() != Some(phase)
            || gate.worktree != root
        {
            continue;
        }
        let Some((gate_grant, gate_position)) = parse_scope(&gate.scope)? else { continue };
        if gate_position == position {
            ensure!(
                gate_grant == id && record.starts.get(&position) == Some(&gate.id)
                    && gate.id == *key && active.is_empty(),
                "active gate is ambiguous or inconsistent with the focused grant start"
            );
            active.insert(key, gate);
        }
    }
    let mut receipts = BTreeMap::new();
    for (step, gate_id) in &record.starts {
        let scope = format!("focused:{id}:{step}");
        let key = format!("integration:{scope}");
        if let Some(receipt) = state.latest_gate_receipts.get(&key) {
            ensure!(
                receipt.gate_id == *gate_id && receipt.scope == scope
                    && receipt.phase_id.as_deref() == Some(phase) && receipt.kind == GateKind::Integration,
                "receipt differs from its focused grant start"
            );
            receipts.insert(key, receipt);
        }
    }
    // A previously settled grant can be inspected before dispatch. Only activeGates
    // exposes a running position; its absence must never be filled from a prior receipt.
    let result = json!({
        "projectId": state.project_id,
        "runId": state.run_id,
        "revision": state.revision,
        "planRevision": state.plan_revision,
        "activePath": state.active_path,
        "membershipSha256": membership_sha256(state)?,
        "validationFreeze": {"membershipSha256": freeze.membership_sha256},
        "focusedGrants": {(id): {"manifest": record.manifest, "starts": record.starts, "recoveredFrom": record.recovered_from}},
        "activeGates": active,
        "latestGateReceipts": receipts,
        "binding": {
            "planRevision": binding.plan_revision,
            "contractDigest": binding.contract_digest,
            "scenarioDigests": {(scenario): scenario_digest},
        },
    });
    let output = serde_json::to_string(&result)?;
    ensure!(output.len() < MAX_RESPONSE_BYTES, "focused authority response exceeds 8 MiB");
    println!("{output}");
    Ok(())
}
