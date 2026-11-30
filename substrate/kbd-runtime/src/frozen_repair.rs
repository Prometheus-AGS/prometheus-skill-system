//! Canonical admission for a bounded retry of an existing frozen validation.

use crate::phase_closure::ContractBinding;
use crate::{
    scope_authority, GateKind, GateOutcome, GateReceipt, GateRun, Result, RuntimeError,
    RuntimeState, WorkStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrozenRepairProof {
    pub snapshot: String,
    pub working_directory: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrozenRepairCommand {
    pub argv: Vec<String>,
    pub cwd: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FrozenRepairState {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    observations: BTreeMap<String, BTreeMap<String, GateReceipt>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    authorizations: BTreeMap<String, BTreeMap<String, FrozenRepairAuthorization>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FrozenRepairAuthorization {
    contract_digest: String,
    prior_failure: GateReceipt,
    /// When the checker passed, this amendment spends only its failed control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    control_only: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    spent_commands: BTreeSet<String>,
}

impl FrozenRepairState {
    pub fn is_empty(&self) -> bool {
        self.observations.is_empty() && self.authorizations.is_empty()
    }
}

fn refused(message: impl Into<String>) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("frozen repair: {}", message.into()))
}

fn selection(scope: &str) -> Option<(&str, &str)> {
    let (scenario, command) = scope.strip_prefix("scenario:")?.split_once(':')?;
    (!scenario.is_empty() && !command.is_empty() && !command.contains(':'))
        .then_some((scenario, command))
}

fn executed(receipt: &GateReceipt) -> bool {
    receipt.kind == GateKind::Integration
        && receipt.outcome != GateOutcome::Blocked
        && receipt.exit_code.is_some()
        && selection(&receipt.scope).is_some()
}

pub(crate) fn observe(state: &mut RuntimeState, receipt: &GateReceipt) {
    if state.validation_freeze.is_some() && executed(receipt) {
        if let Some(phase) = &receipt.phase_id {
            state
                .frozen_repairs
                .observations
                .entry(phase.clone())
                .or_default()
                .insert(receipt.scope.clone(), receipt.clone());
        }
    }
}

/// Keep prior completed observations at freeze activation. Subsequent starts
/// and finishes use the per-phase inventory, not the global latest view.
pub(crate) fn seed_observations(state: &mut RuntimeState) {
    let receipts: Vec<_> = state.latest_gate_receipts.values().cloned().collect();
    for receipt in &receipts {
        observe(state, receipt);
    }
}

fn authorization<'a>(
    state: &'a RuntimeState,
    phase: &str,
    scenario: &str,
) -> Option<&'a FrozenRepairAuthorization> {
    state
        .frozen_repairs
        .authorizations
        .get(phase)?
        .get(scenario)
}

/// Whether the active frozen phase needs a typed repair gate for this scope.
pub fn requires_repair(state: &RuntimeState, scope: &str) -> bool {
    let Some(phase) = state.active_path.phase_id.as_deref() else {
        return false;
    };
    needs_repair(state, phase, scope)
}

fn needs_repair(state: &RuntimeState, phase: &str, scope: &str) -> bool {
    let Some((scenario, _)) = selection(scope) else {
        return false;
    };
    state.validation_freeze.is_some()
        && (authorization(state, phase, scenario).is_some()
            || state
                .frozen_repairs
                .observations
                .get(phase)
                .is_some_and(|observations| observations.contains_key(scope))
            || state.active_gates.values().any(|gate| {
                gate.kind == GateKind::Integration
                    && gate.phase_id.as_deref() == Some(phase)
                    && gate.scope == scope
            }))
}

pub(crate) fn guard_ordinary_start(state: &RuntimeState, gate: &GateRun) -> Result<()> {
    if state.validation_freeze.is_none()
        || gate.kind != GateKind::Integration
        || !gate.scope.starts_with("scenario:")
    {
        return Ok(());
    }
    let phase = state
        .active_path
        .phase_id
        .as_deref()
        .ok_or_else(|| refused("ordinary scenario gate requires an active frozen phase"))?;
    if gate.phase_id.as_deref() != Some(phase) || selection(&gate.scope).is_none() {
        return Err(refused(
            "ordinary scenario gate requires its exact active phase and command scope",
        ));
    }
    if needs_repair(state, phase, &gate.scope) {
        return Err(refused(
            "repeated ordinary scenario gates require a signed, same-item repair amendment and typed admission",
        ));
    }
    Ok(())
}

/// A signed repair amendment may cite the original gate even when the child
/// exited successfully and the authenticated predicate observed a failure.
/// Missing observations and unsettled gates grant no repair eligibility.
fn adjudicated_failure<'a>(
    state: &'a RuntimeState,
    phase: &str,
    scenario: &str,
    gate_id: &str,
    binding: &ContractBinding,
) -> Option<&'a GateReceipt> {
    let policy = binding
        .scenario_admission
        .as_ref()?
        .scenarios
        .get(scenario)?;
    let decision = state.scenario_ledger.decisions.get(phase)?.get(scenario)?;
    let checker = state.scenario_ledger.starts.get(&decision.receipt_id)?;
    if decision.contract_digest != binding.contract_digest
        || checker.scenario_id != scenario
        || checker.phase_id != phase
        || checker.command_ref != policy.checker.command_ref
        || state.scenario_ledger.starts.values().any(|other| {
            other.phase_id == phase
                && other.scenario_id == scenario
                && other.command_ref == policy.checker.command_ref
                && other.revision > checker.revision
        })
    {
        return None;
    }
    let (failed_id, semantic) = match decision.reason.as_str() {
        "user-outcome-failed" => (decision.receipt_id.as_str(), true),
        "control-outcome-failed" => (decision.control_receipt.as_deref()?, true),
        "checker-failed" => (decision.receipt_id.as_str(), false),
        "control-failed" => (decision.control_receipt.as_deref()?, false),
        _ => return None,
    };
    let start = state.scenario_ledger.starts.get(failed_id)?;
    let receipt = start.receipt.as_ref()?;
    let current_signer = state
        .devices
        .get(&start.signer_key_id)
        .is_some_and(|device| device.status == crate::DeviceStatus::Active);
    let observed = if semantic {
        receipt.outcome == GateOutcome::Passed && receipt.exit_code == Some(0)
    } else {
        receipt.outcome == GateOutcome::Failed && receipt.exit_code.is_some_and(|code| code != 0)
    };
    (current_signer
        && observed
        && gate_id == failed_id
        && receipt.gate_id == failed_id
        && start.attempt_id == checker.attempt_id
        && start.contract_digest == binding.contract_digest
        && start.phase_id == phase
        && start.scenario_id == scenario)
        .then_some(receipt)
}

/// Record the actual failure under the preceding binding before a newly
/// admitted amendment can start any repair or overwrite its latest receipt.
pub(crate) fn capture_amendment(
    state: &RuntimeState,
    phase: &str,
    next: &ContractBinding,
) -> Result<BTreeMap<String, FrozenRepairAuthorization>> {
    let mut grants = BTreeMap::new();
    if state.validation_freeze.is_none() {
        return Ok(grants);
    }
    let Some(previous) = state.phase_closure.phases.get(phase) else {
        return Ok(grants);
    };
    let (Some(previous_binding), Some(authority)) =
        (previous.binding.as_ref(), next.authority.as_ref())
    else {
        return Ok(grants);
    };
    let manifest = scope_authority::verify_record(authority)?;
    let Some((scenario, gate_id)) = repair_reason(&manifest.reason) else {
        return Ok(grants);
    };
    let Some(changes) = manifest.scenario_changes else {
        return Ok(grants);
    };
    if !changes.added.is_empty()
        || !changes.removed.is_empty()
        || changes.modified.iter().any(|id| id != scenario)
        || !previous_binding.scenario_digests.contains_key(scenario)
        || !next.scenario_digests.contains_key(scenario)
    {
        return Ok(grants);
    }
    let failure = if previous_binding.scenario_admission.is_some() {
        adjudicated_failure(state, phase, scenario, gate_id, previous_binding)
    } else {
        state
            .frozen_repairs
            .observations
            .get(phase)
            .and_then(|receipts| {
                receipts.values().find(|receipt| {
                    receipt.gate_id == gate_id
                        && receipt.source_revision >= previous.bound_at_revision
                        && receipt.outcome == GateOutcome::Failed
                        && receipt.exit_code.is_some_and(|code| code != 0)
                        && selection(&receipt.scope).is_some_and(|(id, _)| id == scenario)
                })
            })
    };
    if let Some(failure) = failure {
        let control_only = state
            .scenario_ledger
            .decisions
            .get(phase)
            .and_then(|items| items.get(scenario))
            .filter(|d| {
                matches!(
                    d.reason.as_str(),
                    "control-failed" | "control-outcome-failed"
                ) && d.control_receipt.as_deref() == Some(gate_id)
            })
            .and_then(|_| {
                previous_binding
                    .scenario_admission
                    .as_ref()?
                    .scenarios
                    .get(scenario)
            })
            .map(|p| p.control_command_ref.clone());
        if control_only.is_some()
            && (previous_binding.scenario_digests.get(scenario)
                != next.scenario_digests.get(scenario)
                || previous_binding
                    .scenario_admission
                    .as_ref()
                    .and_then(|c| c.scenarios.get(scenario))
                    != next
                        .scenario_admission
                        .as_ref()
                        .and_then(|c| c.scenarios.get(scenario)))
        {
            return Err(refused(
                "control-only amendment changes the retained checker or scenario policy",
            ));
        }
        grants.insert(
            scenario.into(),
            FrozenRepairAuthorization {
                contract_digest: next.contract_digest.clone(),
                prior_failure: failure.clone(),
                control_only,
                spent_commands: BTreeSet::new(),
            },
        );
    }
    Ok(grants)
}

fn repair_reason(reason: &str) -> Option<(&str, &str)> {
    let (scenario, rest) = reason
        .strip_prefix("Validation repair ")?
        .split_once(" after gate ")?;
    let (gate, suffix) = (rest.get(..64)?, rest.get(64..)?);
    if scenario.is_empty()
        || scenario.chars().any(char::is_whitespace)
        || !gate
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || suffix.starts_with(|character: char| !character.is_whitespace() && character != ':')
    {
        return None;
    }
    Some((scenario, gate))
}

pub(crate) fn set_amendment(
    state: &mut RuntimeState,
    phase: &str,
    grants: BTreeMap<String, FrozenRepairAuthorization>,
) {
    if grants.is_empty() {
        state.frozen_repairs.authorizations.remove(phase);
    } else {
        state
            .frozen_repairs
            .authorizations
            .insert(phase.into(), grants);
    }
}

pub(crate) fn replaced_control<'a>(
    state: &'a RuntimeState,
    phase: &str,
    scenario: &str,
    command: &str,
) -> Option<&'a str> {
    let auth = authorization(state, phase, scenario)?;
    let binding = state.phase_closure.phases.get(phase)?.binding.as_ref()?;
    (auth.contract_digest == binding.contract_digest
        && auth.control_only.as_deref() == Some(command))
    .then_some(auth.prior_failure.gate_id.as_str())
}

/// Use the exact bytes bound by the current signed amendment to select this
/// specific command for its existing scenario.
pub fn frozen_repair_command(
    state: &RuntimeState,
    scope: &str,
    snapshot: &str,
) -> Result<FrozenRepairCommand> {
    let (scenario_id, command_id) =
        selection(scope).ok_or_else(|| refused("expected scenario:<id>:<command> scope"))?;
    let phase_id = state
        .active_path
        .phase_id
        .as_deref()
        .ok_or_else(|| refused("no active frozen phase"))?;
    let phase = state
        .phases
        .get(phase_id)
        .filter(|phase| !phase.status.is_terminal())
        .ok_or_else(|| refused("the active frozen phase is unavailable or terminal"))?;
    let binding = state
        .phase_closure
        .phases
        .get(phase_id)
        .filter(|entry| entry.terminal.is_none())
        .and_then(|entry| entry.binding.as_ref())
        .ok_or_else(|| refused("the active frozen phase has no usable contract binding"))?;
    let grant = authorization(state, phase_id, scenario_id)
        .filter(|grant| grant.contract_digest == binding.contract_digest)
        .ok_or_else(|| refused("a current signed amendment must name this existing scenario and its exact failed gate under the preceding contract"))?;
    if grant
        .control_only
        .as_ref()
        .is_some_and(|allowed| allowed != command_id)
    {
        return Err(refused(
            "the repair amendment authorizes only the failed control",
        ));
    }
    if state.validation_freeze.is_none()
        || state.lifecycle.is_terminal()
        || state.lifecycle.is_suspended()
        || binding.plan_revision != state.plan_revision
        || grant.spent_commands.contains(command_id)
        || state.active_gates.values().any(|gate| {
            gate.phase_id.as_deref() == Some(phase_id)
                && selection(&gate.scope).is_some_and(|(id, _)| id == scenario_id)
        })
    {
        return Err(refused(
            "repair scope is stale, already spent, or the scenario has an unresolved start",
        ));
    }
    if format!("{:x}", Sha256::digest(snapshot.as_bytes())) != binding.contract_digest {
        return Err(refused(
            "snapshot bytes do not match the signed contract digest",
        ));
    }
    let snapshot: Value = serde_json::from_str(snapshot)?;
    let scenario = unique_row(&snapshot["scenarioMatrix"], scenario_id, "scenario")?;
    let owners = scenario["ownerTask"]
        .as_str()
        .filter(|owners| !owners.trim().is_empty())
        .ok_or_else(|| refused("signed scenario has no registered owner task"))?;
    for owner in owners.split('+').map(str::trim) {
        let mut owning = phase.changes.values().flat_map(|change| {
            change.tasks.values().filter_map(move |task| {
                (task.id == owner || format!("{}/{}", change.id, task.id) == owner)
                    .then_some(change)
            })
        });
        if owning
            .next()
            .is_none_or(|change| change.implementation_status != WorkStatus::Complete)
            || owning.next().is_some()
        {
            return Err(refused(
                "signed scenario owner must resolve to an existing completed change",
            ));
        }
    }
    let command = unique_row(
        &snapshot["boundaryPacket"]["commands"],
        command_id,
        "command",
    )?;
    let listed = command["scenarioIds"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(scenario_id)));
    let unscoped = command["scenarioIds"].is_null()
        || command["scenarioIds"].as_array().is_some_and(Vec::is_empty);
    let valid_position = match command["kind"].as_str() {
        Some("build" | "run") => listed || unscoped,
        Some("scenario") => listed,
        Some("negativeControl") => {
            (listed || unscoped)
                && scenario["negativeControl"]["commandRef"].as_str() == Some(command_id)
        }
        _ => false,
    };
    if !valid_position {
        return Err(refused(
            "command position does not belong to this signed scenario",
        ));
    }
    let argv = command["argv"]
        .as_array()
        .and_then(|parts| {
            parts
                .iter()
                .map(|part| {
                    part.as_str()
                        .filter(|value| !value.contains('\0'))
                        .map(str::to_owned)
                })
                .collect::<Option<Vec<String>>>()
        })
        .filter(|argv| argv.first().is_some_and(|program| !program.is_empty()))
        .ok_or_else(|| refused("signed command has no usable argv"))?;
    let cwd = command
        .get("cwd")
        .map(|value| value.as_str().filter(|cwd| !cwd.is_empty()))
        .unwrap_or(Some("."))
        .ok_or_else(|| refused("signed command has no usable working directory"))?;
    Ok(FrozenRepairCommand {
        argv,
        cwd: cwd.into(),
    })
}

fn unique_row<'a>(rows: &'a Value, id: &str, what: &str) -> Result<&'a Value> {
    let mut candidates = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["id"].as_str() == Some(id));
    let found = candidates
        .next()
        .ok_or_else(|| refused(format!("signed snapshot has no {what} {id}")))?;
    if candidates.next().is_some() {
        return Err(refused(format!("signed snapshot repeats {what} {id}")));
    }
    Ok(found)
}

fn absolute_path(path: &Path) -> Option<PathBuf> {
    (path.is_absolute()
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir)))
    .then(|| path.components().collect())
}

fn digest_parts(parts: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part.as_ref().as_bytes());
        digest.update(b"\0");
    }
    format!("{:x}", digest.finalize())
}

pub(crate) fn admit_start(
    state: &mut RuntimeState,
    gate: &GateRun,
    proof: &FrozenRepairProof,
) -> Result<()> {
    let (scenario_id, command_id) =
        selection(&gate.scope).ok_or_else(|| refused("expected scenario:<id>:<command> scope"))?;
    let phase = state
        .active_path
        .phase_id
        .as_deref()
        .filter(|id| Some(*id) == gate.phase_id.as_deref())
        .ok_or_else(|| refused("the gate does not match the active phase"))?;
    let command = frozen_repair_command(state, &gate.scope, &proof.snapshot)?;
    let root = absolute_path(Path::new(&gate.worktree))
        .ok_or_else(|| refused("the gate requires an absolute canonical worktree"))?;
    let cwd = root.join(&command.cwd);
    let expected = absolute_path(&cwd)
        .ok_or_else(|| refused("signed working directory is not a canonical absolute path"))?;
    let executable = Path::new(&command.argv[0])
        .file_name()
        .and_then(|name| name.to_str());
    let argv_digest = digest_parts(&command.argv);
    let revision = gate.source_revision.to_string();
    let id = digest_parts([
        state.project_id.as_str(),
        state.run_id.as_str(),
        "Integration",
        gate.scope.as_str(),
        revision.as_str(),
        argv_digest.as_str(),
    ]);
    if gate.kind != GateKind::Integration
        || executable != Some(gate.executable.as_str())
        || gate.id != id
        || gate.command_sha256 != argv_digest
        || expected.as_os_str() != Path::new(&proof.working_directory).as_os_str()
    {
        return Err(refused(
            "gate does not match the exact signed command, working directory and revision",
        ));
    }
    let grant = state
        .frozen_repairs
        .authorizations
        .get_mut(phase)
        .and_then(|items| items.get_mut(scenario_id))
        .ok_or_else(|| refused("repair authorization is no longer current"))?;
    grant.spent_commands.insert(command_id.into());
    Ok(())
}
