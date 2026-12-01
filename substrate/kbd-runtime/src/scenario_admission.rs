//! Per-scenario decisions for explicitly opted-in phases. The host observes
//! current inputs at admission/close. Journal replay uses only signed facts.
use crate::phase_closure::{
    ContractBinding, PhaseCloseInput, PhaseClosure, PhaseDisposition, RecordedClosure,
    ScenarioOutcome,
};
use crate::receipt_kernel;
use crate::scenario_observation::{
    CheckerCapture, CheckerPolicy, ObservationContext, ObservationPredicate, ReviewerJudgment,
};
use crate::{
    CommandKind, Event, EventKind, GateOutcome, GateReceipt, GateRun, LifecycleState,
    Result, RuntimeError, RuntimeState, WorkStatus,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdmissionContract {
    pub version: u32,
    pub scenarios: BTreeMap<String, ScenarioPolicy>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScenarioPolicy {
    pub starting_condition: String,
    pub checker: CheckerPolicy,
    pub predicate: ObservationPredicate,
    pub control_command_ref: String,
    pub control_predicate: ObservationPredicate,
    pub dependencies: Vec<String>,
    pub environment_path: String,
    pub repair_path: String,
    pub priority: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_key_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    pub phase_id: String,
    pub scenario_id: String,
    pub command_ref: String,
    pub contract_digest: String,
    pub scenario_digest: String,
    pub policy_digest: String,
    pub command_digest: String,
    pub attempt_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces_control: Option<String>,
    pub signer_key_id: String,
    pub revision: u64,
    pub gate: GateRun,
    pub receipt: Option<GateReceipt>,
    pub capture: Option<CheckerCapture>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    pub version: u32,
    pub phase_id: String,
    pub scenario_id: String,
    pub receipt_id: String,
    pub control_receipt: Option<String>,
    pub judgment: Option<ReviewerJudgment>,
    pub contract_digest: String,
    pub scenario_digest: String,
    pub policy_digest: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    pub starts: BTreeMap<String, Start>,
    /// Latest adjudicated receipt by phase/scenario. Older decisions remain in the journal.
    pub decisions: BTreeMap<String, BTreeMap<String, Decision>>,
    pub revisions: BTreeMap<String, u64>,
}
impl Ledger {
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty() && self.decisions.is_empty() && self.revisions.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemBlocker {
    pub scenario_id: String,
    pub reason_code: String,
    pub required_evidence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checker_receipt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair_command_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair_failure_receipt: Option<String>,
    pub next_action: String,
    pub owner: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub phase_id: String,
    pub contract_digest: String,
    pub revision: u64,
    pub unresolved_ids: Vec<String>,
    pub blockers: Vec<ItemBlocker>,
    pub accepted_receipts: BTreeMap<String, String>,
    pub selected_id: Option<String>,
    pub next_action: String,
    pub gate_reasons: Vec<String>,
    pub terminal: Option<RecordedClosure>,
}

fn fail(reason: impl Into<String>) -> RuntimeError {
    RuntimeError::InvalidState(reason.into())
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn identity<T: Serialize>(value: &T) -> Result<String> {
    Ok(digest(
        &serde_jcs::to_vec(value).map_err(|e| fail(e.to_string()))?,
    ))
}
fn clean_path(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
#[cfg(unix)]
fn dependency(root: &Path, relative: &str) -> Option<String> {
    if !clean_path(relative) {
        return None;
    }
    let path = Path::new(relative);
    let dir = crate::ProjectionDirectory::open(root)
        .ok()?
        .directory(path.parent()?, false)
        .ok()?;
    let mut file = dir.file(path.file_name()?, false).ok()??;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(format!("{:x}", hasher.finalize()))
}
#[cfg(not(unix))]
fn dependency(_root: &Path, _relative: &str) -> Option<String> {
    None
}
fn binding<'a>(state: &'a RuntimeState, phase: &str) -> Result<&'a ContractBinding> {
    state
        .phase_closure
        .phases
        .get(phase)
        .and_then(|p| p.binding.as_ref())
        .ok_or_else(|| fail("phase-unbound"))
}
pub fn policy<'a>(state: &'a RuntimeState, phase: &str, id: &str) -> Option<&'a ScenarioPolicy> {
    binding(state, phase)
        .ok()?
        .scenario_admission
        .as_ref()?
        .scenarios
        .get(id)
}

pub fn opt_in_snapshot(
    root: &Path,
    state: &RuntimeState,
    phase: &str,
    contract_digest: &str,
) -> Result<Option<String>> {
    if contract_digest.len() != 64 || !contract_digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(fail("invalid-contract-digest"));
    }
    let item = state
        .phases
        .get(phase)
        .ok_or_else(|| fail("phase-not-found"))?;
    let dir = crate::phase_projection_directory(Path::new(".kbd-orchestrator"), state, item)?;
    let path = root
        .join(dir)
        .join("adopted")
        .join(format!("{contract_digest}.json"));
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if digest(&bytes) != contract_digest {
        return Err(fail("snapshot-digest-mismatch"));
    }
    let snapshot: serde_json::Value = serde_json::from_slice(&bytes)?;
    if snapshot.get("scenarioAdmission").is_none() {
        return Ok(None);
    }
    let raw = String::from_utf8(bytes).map_err(|e| fail(e.to_string()))?;
    parse_snapshot(&raw, contract_digest)?;
    Ok(Some(raw))
}

pub fn read_contract(
    root: &Path,
    state: &RuntimeState,
    phase: &str,
    digest: &str,
) -> Result<Option<AdmissionContract>> {
    opt_in_snapshot(root, state, phase, digest)?
        .map(|s| parse_snapshot(&s, digest))
        .transpose()
}

fn parse_snapshot(raw: &str, sha: &str) -> Result<AdmissionContract> {
    if digest(raw.as_bytes()) != sha {
        return Err(fail("snapshot-digest-mismatch"));
    }
    let snapshot: serde_json::Value = serde_json::from_str(raw)?;
    serde_json::from_value(
        snapshot
            .get("scenarioAdmission")
            .cloned()
            .ok_or_else(|| fail("scenario-mode-not-adopted"))?,
    )
    .map_err(Into::into)
}

pub(crate) fn prepare_binding(
    state: &RuntimeState,
    phase: &str,
    input: &crate::ContractBindingInput,
    authority: Option<&crate::ScopeAuthorityInput>,
    raw: &str,
) -> Result<EventKind> {
    let mut event = crate::phase_closure::prepare_bind(state, phase, input, authority)?;
    if let EventKind::PhaseContractBound { binding, .. } = &mut event {
        binding.scenario_admission = Some(parse_snapshot(raw, &binding.contract_digest)?);
        binding.scenario_snapshot = Some(raw.to_owned());
    }
    Ok(event)
}

/// Each result binds its own executable plan. A signed change to a control
/// selector cannot retrospectively alter the retained positive invocation.
fn command_digest(binding: &ContractBinding, command: &str) -> Result<String> {
    let snapshot: serde_json::Value = serde_json::from_str(
        binding
            .scenario_snapshot
            .as_deref()
            .ok_or_else(|| fail("missing-adopted-snapshot"))?,
    )?;
    let mut rows = snapshot["boundaryPacket"]["commands"]
        .as_array()
        .ok_or_else(|| fail("missing-boundary-commands"))?
        .iter()
        .filter(|row| row["id"].as_str() == Some(command));
    let row = rows.next().ok_or_else(|| fail("missing-adopted-command"))?;
    if rows.next().is_some() {
        return Err(fail("ambiguous-adopted-command"));
    }
    identity(row)
}
pub(crate) fn validate_binding(
    state: &RuntimeState,
    event: &Event,
    phase: &str,
    next: &ContractBinding,
) -> Result<()> {
    let previous = binding(state, phase).ok();
    if previous.is_some_and(|p| p.scenario_admission.is_some() != next.scenario_admission.is_some())
    {
        return Err(fail("admission-mode-fixed-at-first-adoption"));
    }
    let Some(contract) = &next.scenario_admission else {
        return if next.scenario_snapshot.is_some() {
            Err(fail("conflicting-adoption-mode"))
        } else {
            Ok(())
        };
    };
    if &parse_snapshot(
        next.scenario_snapshot
            .as_deref()
            .ok_or_else(|| fail("missing-adopted-snapshot"))?,
        &next.contract_digest,
    )? != contract
    {
        return Err(fail("snapshot-policy-mismatch"));
    }
    crate::validation_freeze::require_operator(state, event, "scenario adoption")?;
    if contract.version != 1
        || contract.scenarios.is_empty()
        || !contract.scenarios.keys().eq(next.scenario_digests.keys())
    {
        return Err(fail("scenario-inventory-mismatch"));
    }
    for (id, p) in &contract.scenarios {
        crate::scenario_observation::validate_policy(&p.checker, &p.predicate).map_err(fail)?;
        crate::scenario_observation::validate_predicate(&p.control_predicate).map_err(fail)?;
        if id.is_empty()
            || p.starting_condition.trim().is_empty()
            || p.repair_path.trim().is_empty()
            || p.control_command_ref.is_empty()
            || p.control_command_ref == p.checker.command_ref
            || !clean_path(&p.environment_path)
            || p.dependencies.is_empty()
            || p.dependencies.iter().any(|s| !clean_path(s))
            || p.dependencies.iter().collect::<BTreeSet<_>>().len() != p.dependencies.len()
            || !enrolled(state, &p.checker.harness_key_id)
            || p.reviewer_key_id
                .as_ref()
                .is_some_and(|k| !enrolled(state, k))
        {
            return Err(fail(format!("invalid-scenario-policy:{id}")));
        }
    }
    Ok(())
}

fn enrolled(state: &RuntimeState, key: &str) -> bool {
    crate::authority::SignerRequirement::ActiveDevice.accepts(state, key)
}

fn selection<'a>(
    state: &'a RuntimeState,
    scope: &'a str,
) -> Result<Option<(&'a str, &'a str, Option<&'a str>)>> {
    if let Some((grant_id, pos)) = crate::focused_validation::parse_scope(scope)? {
        let grant = &state
            .focused_validation_grants
            .get(grant_id)
            .ok_or_else(|| fail("unknown-grant"))?
            .manifest;
        let step = grant
            .steps
            .get(pos as usize)
            .ok_or_else(|| fail("unknown-step"))?;
        return Ok(Some((
            &grant.scenario_id,
            &step.command_ref,
            Some(grant_id),
        )));
    }
    Ok(scope
        .strip_prefix("scenario:")
        .and_then(|rest| rest.split_once(':'))
        .map(|(id, cmd)| (id, cmd, None)))
}

pub(crate) fn record_start(state: &mut RuntimeState, event: &Event, gate: &GateRun) -> Result<()> {
    let Some(phase) = gate.phase_id.as_deref() else {
        return Ok(());
    };
    if binding(state, phase)
        .ok()
        .and_then(|b| b.scenario_admission.as_ref())
        .is_none()
    {
        return Ok(());
    }
    let Some((id, command, grant)) = selection(state, &gate.scope)? else {
        return Ok(());
    };
    let Some(p) = policy(state, phase, id) else {
        return Err(fail("scenario-outside-inventory"));
    };
    if command != p.checker.command_ref && command != p.control_command_ref {
        return Ok(());
    }
    if gate.kind != crate::GateKind::Integration
        || state.active_path.phase_id.as_deref() != Some(phase)
        || gate.source_revision != event.expected_revision
    {
        return Err(fail("wrong-gate-authority"));
    }
    if command == p.checker.command_ref {
        if current_reason(state, phase, id, None)?.1.is_some() {
            return Err(fail("scenario-already-accepted"));
        }

        if let Some(old) = latest_checker(state, phase, id) {
            if old.receipt.is_none()
                || !matches!(event.kind, EventKind::FrozenRepairGateStarted { .. })
            {
                return Err(fail("new-attempt-needs-scoped-repair"));
            }
        } else if grant.is_none() && !parent_ready(state, phase) {
            return Err(fail("first-run-authority-required"));
        }
    }
    if grant.is_none()
        && command == p.control_command_ref
        && state
            .active_gates
            .values()
            .any(|g| g.scope == gate.scope && g.phase_id == gate.phase_id)
    {
        return Err(fail("control-already-started"));
    }
    let worker = crate::focused_worker(state, event)?;
    if worker != p.checker.harness_key_id
        || state.scenario_ledger.starts.contains_key(&gate.id)
        || state.validation_freeze.is_none()
    {
        return Err(fail("checker-start-provenance"));
    }
    let b = binding(state, phase)?;
    let replacement = if matches!(event.kind, EventKind::FrozenRepairGateStarted { .. }) {
        crate::frozen_repair::replaced_control(state, phase, id, command)
    } else {
        None
    };
    let attempt = if let Some(old_id) = replacement {
        let decision = state
            .scenario_ledger
            .decisions
            .get(phase)
            .and_then(|ds| ds.get(id))
            .ok_or_else(|| fail("missing-control-failure-decision"))?;
        let (checker, old) = pair(state, &decision.receipt_id)?;
        if decision.control_receipt.as_deref() != Some(old_id)
            || old.is_none_or(|s| s.gate.id != old_id || s.receipt.is_none())
            || !matches!(
                decision.reason.as_str(),
                "control-outcome-failed" | "control-failed"
            )
            || proof_reason(state, checker, old, decision.judgment.as_ref())? != decision.reason
        {
            return Err(fail("control-replacement-lineage-unproven"));
        }
        checker.attempt_id.clone()
    } else if let Some(grant) = grant {
        grant.to_owned()
    } else if command == p.checker.command_ref {
        gate.id.clone()
    } else {
        let previous = latest_checker(state, phase, id)
            .filter(|s| {
                s.contract_digest == b.contract_digest
                    && s.receipt
                        .as_ref()
                        .is_some_and(|r| r.outcome == GateOutcome::Passed)
                    && s.capture.is_some()
            })
            .ok_or_else(|| fail("missing-checker-predecessor"))?;
        if state
            .scenario_ledger
            .starts
            .values()
            .any(|s| s.attempt_id == previous.attempt_id && s.command_ref == command)
        {
            return Err(fail("control-already-started"));
        }
        previous.attempt_id.clone()
    };
    let start = Start {
        phase_id: phase.into(),
        scenario_id: id.into(),
        command_ref: command.into(),
        contract_digest: b.contract_digest.clone(),
        scenario_digest: b.scenario_digests[id].clone(),
        policy_digest: identity(p)?,
        command_digest: command_digest(b, command)?,
        attempt_id: attempt,
        signer_key_id: worker.into(),
        replaces_control: replacement.map(str::to_owned),
        revision: event.revision,
        gate: gate.clone(),
        receipt: None,
        capture: None,
    };
    state.scenario_ledger.starts.insert(gate.id.clone(), start);
    Ok(())
}

fn latest_checker<'a>(state: &'a RuntimeState, phase: &str, id: &str) -> Option<&'a Start> {
    let p = policy(state, phase, id)?;
    state
        .scenario_ledger
        .starts
        .values()
        .filter(|s| {
            s.phase_id == phase && s.scenario_id == id && s.command_ref == p.checker.command_ref
        })
        .max_by_key(|s| s.revision)
}

pub(crate) fn record_finish(
    state: &mut RuntimeState,
    event: &Event,
    receipt: &GateReceipt,
    capture: Option<&CheckerCapture>,
) -> Result<()> {
    let Some(start) = state.scenario_ledger.starts.get(&receipt.gate_id) else {
        return if capture.is_some() {
            Err(fail("observation-without-adopted-start"))
        } else {
            Ok(())
        };
    };
    if capture.is_some() && crate::focused_worker(state, event)? != start.signer_key_id {
        return Err(fail("checker-signer-mismatch"));
    }
    if let Some(c) = capture {
        if c.stdout.len() > crate::scenario_observation::MAX_OBSERVATION_BYTES
            || c.checker_command_ref != start.command_ref
        {
            return Err(fail("invalid-captured-observation"));
        }
    }
    let s = state
        .scenario_ledger
        .starts
        .get_mut(&receipt.gate_id)
        .expect("known start");
    s.receipt = Some(receipt.clone());
    s.capture = capture.cloned();
    Ok(())
}

fn pair<'a>(state: &'a RuntimeState, receipt: &str) -> Result<(&'a Start, Option<&'a Start>)> {
    let checker = state
        .scenario_ledger
        .starts
        .get(receipt)
        .ok_or_else(|| fail("unknown-receipt"))?;
    let p = policy(state, &checker.phase_id, &checker.scenario_id)
        .ok_or_else(|| fail("scenario-outside-inventory"))?;
    if checker.command_ref != p.checker.command_ref {
        return Err(fail("not-checker-receipt"));
    }
    // Follow explicit supersession edges. A newer receipt in the same scope
    // has no bearing on this attempt unless its grant names the prior control.
    let mut controls = state
        .scenario_ledger
        .starts
        .values()
        .filter(|s| {
            s.phase_id == checker.phase_id
                && s.scenario_id == checker.scenario_id
                && s.attempt_id == checker.attempt_id
                && s.command_ref == p.control_command_ref
                && s.revision > checker.revision
        })
        .collect::<Vec<_>>();
    controls.sort_by_key(|s| s.revision);
    let mut last: Option<&Start> = None;
    for next in controls {
        if next.replaces_control.as_deref() != last.map(|s| s.gate.id.as_str())
            || (last.is_none() && next.contract_digest != checker.contract_digest)
        {
            return Err(fail("ambiguous-control-receipt"));
        }
        last = Some(next);
    }
    Ok((checker, last))
}

fn proof_reason(
    state: &RuntimeState,
    checker: &Start,
    control: Option<&Start>,
    judgment: Option<&ReviewerJudgment>,
) -> Result<&'static str> {
    let p = policy(state, &checker.phase_id, &checker.scenario_id)
        .ok_or_else(|| fail("missing-policy"))?;
    let b = binding(state, &checker.phase_id)?;
    if checker.policy_digest != identity(p)?
        || checker.command_digest != command_digest(b, &p.checker.command_ref)?
        || b.scenario_digests.get(&checker.scenario_id) != Some(&checker.scenario_digest)
    {
        return Ok("adopted-requirement-changed");
    }
    let Some(receipt) = &checker.receipt else {
        return Ok("checker-unsettled");
    };
    if receipt.outcome != GateOutcome::Passed || receipt.exit_code != Some(0) {
        return Ok("checker-failed");
    }
    let Some(bytes) = &checker.capture else {
        return Ok("missing-checker-observation");
    };
    let Some(control) = control else {
        return Ok("missing-control");
    };
    let replaced = crate::frozen_repair::replaced_control(
        state,
        &checker.phase_id,
        &checker.scenario_id,
        &p.control_command_ref,
    );
    if control.command_digest != command_digest(b, &p.control_command_ref)?
        && replaced != Some(control.gate.id.as_str())
    {
        return Ok("adopted-control-changed");
    }
    let Some(cr) = &control.receipt else {
        return Ok("control-unsettled");
    };
    let Some(control_capture) = &control.capture else {
        return Ok("missing-control-observation");
    };
    if checker.signer_key_id != control.signer_key_id
        || control_capture.dependency_digests != bytes.dependency_digests
    {
        return Ok("candidate-mismatch");
    }
    let deps: BTreeSet<_> = p.dependencies.iter().chain([&p.environment_path]).collect();
    if bytes
        .dependency_digests
        .values()
        .any(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok("dependency-lineage-unproven");
    }
    if bytes.dependency_digests.keys().collect::<BTreeSet<_>>() != deps {
        return Ok("dependency-lineage-unproven");
    }
    if !enrolled(state, &checker.signer_key_id)
        || checker.signer_key_id != p.checker.harness_key_id
        || bytes.executable_sha256 != p.checker.executable_sha256
        || bytes.checker_version != p.checker.version
        || control_capture.checker_version != p.checker.version
    {
        return Ok("checker-provenance-unproven");
    }
    let context = ObservationContext {
        phase_id: checker.phase_id.clone(),
        scenario_id: checker.scenario_id.clone(),
        contract_digest: checker.contract_digest.clone(),
        attempt_id: checker.attempt_id.clone(),
        checker_receipt: receipt.gate_id.clone(),
        control_receipt: cr.gate_id.clone(),
        signer_key_id: checker.signer_key_id.clone(),
        control_observation_sha256: crate::scenario_observation::observation_sha256(
            control_capture,
        ),
        checker_settlement_sha256: crate::scenario_observation::settlement_sha256(receipt)
            .map_err(fail)?,
        control_settlement_sha256: crate::scenario_observation::settlement_sha256(cr)
            .map_err(fail)?,
    };
    Ok(
        match crate::scenario_observation::evaluate_observation(
            state,
            &context,
            bytes,
            &p.checker,
            &p.predicate,
            p.reviewer_key_id.as_deref(),
            judgment,
        ) {
            Ok(()) if cr.outcome == GateOutcome::Failed && cr.exit_code.is_some_and(|c| c != 0) => {
                "control-failed"
            }
            Ok(()) if cr.outcome != GateOutcome::Passed || cr.exit_code != Some(0) => {
                "control-unsettled"
            }
            Ok(()) => {
                crate::scenario_observation::evaluate_control(control_capture, &p.control_predicate)
                    .err()
                    .unwrap_or("accepted")
            }
            Err(reason) => reason,
        },
    )
}

fn continuity(root: &Path, checker: &Start, p: &ScenarioPolicy) -> &'static str {
    let Some(c) = &checker.capture else {
        return "missing-checker-observation";
    };
    for (path, sha) in c.dependency_digests.iter().chain(&p.checker.runtime_inputs) {
        match dependency(root, path) {
            Some(current) if &current == sha => {}
            Some(_) => return "dependency-changed",
            None => return "dependency-impact-unknown",
        }
    }
    "accepted"
}

pub(crate) fn decide(
    state: &RuntimeState,
    phase: &str,
    id: &str,
    receipt: &str,
    judgment: Option<&ReviewerJudgment>,
    root: Option<&Path>,
) -> Result<Decision> {
    let b = binding(state, phase)?;
    let (checker, control) = pair(state, receipt)?;
    if !receipt_kernel::receipt_names_current_item(
        checker.phase_id == phase,
        checker.scenario_id == id,
        latest_checker(state, phase, id).is_some_and(|s| s.gate.id == receipt),
    ) {
        return Err(fail("stale-or-wrong-attempt"));
    }
    if state.validation_freeze.is_none() || state.phase_closure.phases[phase].terminal.is_some() {
        return Err(fail("phase-not-open-and-frozen"));
    }
    let mut reason = proof_reason(state, checker, control, judgment)?;
    if matches!(
        reason,
        "accepted" | "user-outcome-failed" | "control-outcome-failed" | "control-failed"
    ) {
        if let Some(root) = root {
            let freshness = continuity(
                root,
                checker,
                policy(state, phase, id).ok_or_else(|| fail("scenario-outside-inventory"))?,
            );
            if freshness != "accepted" {
                reason = freshness;
            }
        }
    }
    Ok(Decision {
        version: 1,
        phase_id: phase.into(),
        scenario_id: id.into(),
        receipt_id: receipt.into(),
        control_receipt: control
            .and_then(|s| s.receipt.as_ref())
            .map(|r| r.gate_id.clone()),
        judgment: judgment.cloned(),
        contract_digest: b.contract_digest.clone(),
        scenario_digest: checker.scenario_digest.clone(),
        policy_digest: checker.policy_digest.clone(),
        reason: reason.into(),
    })
}

fn request_identity(d: &Decision) -> Result<String> {
    identity(&(
        d.phase_id.as_str(),
        d.scenario_id.as_str(),
        d.receipt_id.as_str(),
        &d.judgment,
        &d.control_receipt,
        &d.reason,
        &d.contract_digest,
    ))
}

pub(crate) fn apply_decision(state: &mut RuntimeState, event: &Event, d: &Decision) -> Result<()> {
    if event.expected_revision != state.revision
        || event.schema_version == "1"
        || !enrolled(state, event.signer_key_id.as_deref().unwrap_or(""))
    {
        return Err(fail("decision-signer-unenrolled"));
    }
    let mut verified = decide(
        state,
        &d.phase_id,
        &d.scenario_id,
        &d.receipt_id,
        d.judgment.as_ref(),
        None,
    )?;
    // A host may conservatively invalidate an otherwise passing proof based on
    // its live observation. A filesystem-free replay can never promote a miss.
    if matches!(
        verified.reason.as_str(),
        "accepted" | "user-outcome-failed" | "control-outcome-failed" | "control-failed"
    ) && matches!(
        d.reason.as_str(),
        "dependency-changed" | "dependency-impact-unknown"
    ) {
        verified.reason.clone_from(&d.reason);
    }
    if verified != *d {
        return Err(fail("scenario-decision-content-mismatch"));
    }
    let key = request_identity(d)?;
    if let Some(old) = state
        .scenario_ledger
        .decisions
        .get(&d.phase_id)
        .and_then(|items| items.get(&d.scenario_id))
    {
        // Current decisions are idempotent. A host-observed continuity change can
        // recur for the same signed proof, even if these bytes were seen before.
        if old == d {
            return Err(fail("duplicate-scenario-decision"));
        }
        if state.scenario_ledger.revisions.contains_key(&key) {
            let continuity_reason = |reason: &str| {
                matches!(reason, "dependency-changed" | "dependency-impact-unknown")
            };
            if old.receipt_id != d.receipt_id
                || old.control_receipt != d.control_receipt
                || old.judgment != d.judgment
                || !(continuity_reason(&old.reason) || continuity_reason(&d.reason))
            {
                return Err(fail("conflicting-decision-replay"));
            }
        }
        if old.receipt_id == d.receipt_id
            && matches!(
                old.reason.as_str(),
                "accepted" | "user-outcome-failed" | "control-outcome-failed" | "control-failed"
                    | "dependency-changed" | "dependency-impact-unknown"
            )
            && old.control_receipt == d.control_receipt
            && old.judgment.is_some()
            && old.judgment != d.judgment
        {
            return Err(fail("conflicting-reviewer-replay"));
        }
        if old.receipt_id == d.receipt_id
            && old.reason == "accepted"
            && !matches!(
                d.reason.as_str(),
                "dependency-changed" | "dependency-impact-unknown"
            )
        {
            return Err(fail("conflicting-decision-replay"));
        }
    }
    state.scenario_ledger.revisions.insert(key, event.revision);
    state
        .scenario_ledger
        .decisions
        .entry(d.phase_id.clone())
        .or_default()
        .insert(d.scenario_id.clone(), d.clone());
    Ok(())
}

fn current_reason(
    state: &RuntimeState,
    phase: &str,
    id: &str,
    root: Option<&Path>,
) -> Result<(&'static str, Option<String>)> {
    let last = latest_checker(state, phase, id);
    let Some(d) = state
        .scenario_ledger
        .decisions
        .get(phase)
        .and_then(|items| items.get(id))
    else {
        return Ok((
            match last {
                None => "unattempted",
                Some(start)
                    if start
                        .receipt
                        .as_ref()
                        .is_some_and(|r| r.outcome == GateOutcome::Failed) =>
                {
                    "checker-failed"
                }
                Some(_) => "awaiting-admission",
            },
            None,
        ));
    };
    // Resolve the decision's exact gate ID. A later run or receipt has no
    // authority to displace an accepted decision.
    if d.reason != "accepted" && last.is_some_and(|s| s.gate.id != d.receipt_id) {
        return Ok(("awaiting-admission", None));
    }
    let p = policy(state, phase, id).ok_or_else(|| fail("scenario-outside-inventory"))?;
    // The adopted checker ref can change while the signed decision still names
    // its original checker. Classify that historical receipt before pairing
    // against the current contract's command roles.
    if d.policy_digest != identity(p)? {
        return Ok(("adopted-requirement-changed", None));
    }
    let (checker, control) = pair(state, &d.receipt_id)?;
    let reason = proof_reason(state, checker, control, d.judgment.as_ref())?;
    if reason != "accepted" {
        if matches!(
            reason,
            "user-outcome-failed" | "control-outcome-failed" | "control-failed"
        ) {
            if let Some(root) = root {
                let freshness = continuity(root, checker, p);
                if freshness != "accepted" {
                    return Ok((freshness, None));
                }
            }
        }
        return Ok((reason, None));
    }
    if d.reason != "accepted" {
        return Ok((
            if d.reason == "dependency-changed" {
                "dependency-changed"
            } else if d.reason == "dependency-impact-unknown" {
                "dependency-impact-unknown"
            } else {
                "awaiting-admission"
            },
            None,
        ));
    }
    let reason = root.map_or("accepted", |root| continuity(root, checker, p));
    Ok((reason, (reason == "accepted").then(|| d.receipt_id.clone())))
}

pub fn readiness(state: &RuntimeState, phase: &str, root: &Path) -> Result<Readiness> {
    project(state, phase, Some(root))
}
fn project(state: &RuntimeState, phase: &str, root: Option<&Path>) -> Result<Readiness> {
    let b = binding(state, phase)?;
    let policies = &b
        .scenario_admission
        .as_ref()
        .ok_or_else(|| fail("scenario-admission-not-adopted"))?
        .scenarios;
    let mut blockers = Vec::new();
    let mut accepted = BTreeMap::new();
    let mut gate_reasons = Vec::new();
    let terminal = state.phase_closure.phases[phase].terminal.clone();
    if terminal.is_none() {
        if state.validation_freeze.is_none() {
            gate_reasons.push("inventory-unfrozen".into());
        }
        if !matches!(
            state.lifecycle,
            LifecycleState::Ready | LifecycleState::Running
        ) {
            gate_reasons.push("lifecycle-not-runnable".into());
        }
        if state.active_path.phase_id.as_deref() != Some(phase) {
            gate_reasons.push("phase-not-active".into());
        }
        if !state
            .phases
            .get(phase)
            .is_some_and(|p| matches!(p.status, WorkStatus::InProgress | WorkStatus::Blocked))
        {
            gate_reasons.push("phase-not-closable".into());
        }
        if crate::unresolved_conflict_count(state) > 0 {
            gate_reasons.push("journal-conflict".into());
        }
        if state.blockers.values().any(|b| !b.resolved) {
            gate_reasons.push("open-run-blocker".into());
        }
        if state
            .active_gates
            .values()
            .any(|g| g.phase_id.as_deref() == Some(phase))
        {
            gate_reasons.push("unsettled-gate".into());
        }
    }
    for (id, p) in policies {
        let (reason, receipt) = current_reason(
            state,
            phase,
            id,
            if terminal.is_some() { None } else { root },
        )?;
        if let Some(receipt) = receipt {
            accepted.insert(id.clone(), receipt);
            continue;
        }
        let control_only = matches!(reason, "control-failed" | "control-outcome-failed");
        let repair_command = if control_only {
            &p.control_command_ref
        } else {
            &p.checker.command_ref
        };
        let scope = format!("scenario:{id}:{repair_command}");
        let repair_eligible = b.scenario_snapshot.as_deref().is_some_and(|snapshot| {
            crate::frozen_repair::frozen_repair_command(state, &scope, snapshot).is_ok()
        });
        let (action, evidence, owner) = match reason {
            "unattempted" if !eligible_first(state, phase, id) => (
                "resolve_scope",
                "signed scoped first-run grant or completed parent",
                "operator",
            ),
            "checker-failed"
            | "control-failed"
            | "user-outcome-failed"
            | "control-outcome-failed"
                if !repair_eligible =>
            {
                (
                    "resolve_scope",
                    "signed same-item repair amendment",
                    "operator",
                )
            }
            "unattempted" => (
                "dispatch",
                "adopted checker and control receipts",
                p.checker.harness_key_id.as_str(),
            ),
            "checker-failed"
            | "control-failed"
            | "user-outcome-failed"
            | "control-outcome-failed" => (
                "repair",
                "authorized repair followed by a fresh attempt",
                p.repair_path.as_str(),
            ),
            "dependency-changed"
            | "dependency-impact-unknown"
            | "adopted-requirement-changed"
            | "adopted-control-changed" => (
                "resolve_scope",
                "current scoped candidate provenance",
                "operator",
            ),
            "reviewer-judgment-required" => (
                "supply_evidence",
                "signed post-attempt observation",
                p.reviewer_key_id.as_deref().unwrap_or("operator"),
            ),
            _ => (
                "supply_evidence",
                "exact checker and dependent control receipts",
                p.checker.harness_key_id.as_str(),
            ),
        };
        let saved = state
            .scenario_ledger
            .decisions
            .get(phase)
            .and_then(|ds| ds.get(id));
        blockers.push(ItemBlocker {
            scenario_id: id.clone(),
            checker_receipt: saved.map(|d| d.receipt_id.clone()),
            repair_failure_receipt: saved.filter(|_| action == "repair").and_then(|d| {
                if control_only {
                    d.control_receipt.clone()
                } else {
                    Some(d.receipt_id.clone())
                }
            }),
            repair_command_ref: (control_only && action == "repair")
                .then(|| p.control_command_ref.clone()),
            reason_code: reason.into(),
            next_action: action.into(),
            required_evidence: if control_only {
                format!("{evidence}; require {} to observe {} = {}", p.control_command_ref,
                    p.control_predicate.pointer, p.control_predicate.equals)
            } else {
                evidence.into()
            },
            owner: owner.into(),
        });
    }
    blockers.sort_by(|a, b| {
        policies[&b.scenario_id]
            .priority
            .cmp(&policies[&a.scenario_id].priority)
            .then(a.scenario_id.cmp(&b.scenario_id))
    });
    let selected = blockers
        .iter()
        .find(|b| matches!(b.next_action.as_str(), "dispatch" | "repair"))
        .or_else(|| blockers.first());
    let next = if receipt_kernel::evidence_allows_close(
        terminal.is_none(),
        blockers.is_empty(),
        gate_reasons.is_empty(),
    ) {
        "close"
    } else if terminal.is_some() {
        "terminal"
    } else if !gate_reasons.is_empty() {
        "resolve_gate"
    } else {
        selected.map_or("resolve_gate", |s| s.next_action.as_str())
    }
    .to_string();
    Ok(Readiness {
        phase_id: phase.into(),
        contract_digest: b.contract_digest.clone(),
        revision: state.revision,
        unresolved_ids: blockers.iter().map(|s| s.scenario_id.clone()).collect(),
        accepted_receipts: accepted,
        selected_id: selected.map(|b| b.scenario_id.clone()),
        blockers,
        next_action: next,
        gate_reasons,
        terminal,
    })
}

pub(crate) fn conflict(
    state: &RuntimeState,
    phase: &str,
    root: &Path,
    reason: &str,
) -> RuntimeError {
    match readiness(state, phase, root) {
        Ok(readiness) => RuntimeError::ScenarioConflict {
            reason: reason.into(),
            readiness: Box::new(readiness),
        },
        Err(e) => e,
    }
}
fn close_input(
    state: &RuntimeState,
    phase: &str,
    view: &Readiness,
    budget: &BTreeMap<String, u64>,
) -> Result<PhaseCloseInput> {
    let b = binding(state, phase)?;
    let scenarios = view
        .accepted_receipts
        .iter()
        .map(|(id, receipt)| ScenarioOutcome {
            id: id.clone(),
            status: "PASS".into(),
            scenario_digest: b.scenario_digests.get(id).cloned(),
            carried_from_contract: None,
            attempted: Some(receipt.clone().into()),
            observed: Some("journal-admitted".into()),
            evidence: Some(receipt.clone().into()),
        })
        .collect();
    Ok(PhaseCloseInput {
        run_id: state.run_id.clone(),
        contract_digest: b.contract_digest.clone(),
        disposition: PhaseDisposition::Pass,
        evidence_digest: identity(&(
            state.run_id.as_str(),
            &b.contract_digest,
            &state.scenario_ledger.decisions.get(phase),
            budget,
        ))?,
        reason_code: None,
        scenarios,
        budget_consumption: budget.clone(),
        evidence_facts: Some(crate::evidence_admission::EvidenceFacts {
            phase: phase.into(),
            project_id: Some(state.project_id.clone()),
            source_digests: BTreeMap::new(),
            budget_source: Some("operator-submitted cumulative consumption".into()),
        }),
    })
}

pub(crate) fn prepare_close(
    state: &RuntimeState,
    phase: &str,
    root: &Path,
    budget: &BTreeMap<String, u64>,
) -> Result<EventKind> {
    let view = readiness(state, phase, root)?;
    if view.next_action != "close" {
        return Err(RuntimeError::ScenarioConflict {
            reason: "phase-not-ready".into(),
            readiness: Box::new(view),
        });
    }
    let input = close_input(state, phase, &view, budget)?;
    let snapshot =
        crate::evidence_admission::bound_snapshot(root, state, phase, &view.contract_digest)?;
    crate::evidence_admission::check_budget(phase, &input, &snapshot)
        .map_err(|e| conflict(state, phase, root, &e.to_string()))?;
    Ok(EventKind::PhaseDispositionRecorded {
        phase_id: phase.into(),
        closure: Box::new(PhaseClosure {
            closure_key: crate::phase_closure::closure_key(&state.project_id, phase, &input)?,
            input,
            admission_version: Some(3),
            operator_exit: None,
            exit_authority: None,
        }),
    })
}

pub(crate) fn check_close(
    state: &RuntimeState,
    event: &Event,
    phase: &str,
    c: &PhaseClosure,
) -> Result<()> {
    let opted = binding(state, phase)
        .ok()
        .is_some_and(|b| b.scenario_admission.is_some());
    if c.input.disposition != PhaseDisposition::Pass {
        return Ok(());
    }
    if !opted {
        return if c.admission_version == Some(3) {
            Err(fail("scenario-mode-not-adopted"))
        } else {
            Ok(())
        };
    }
    if event.expected_revision != state.revision {
        return Err(fail("stale-scenario-close"));
    }
    crate::validation_freeze::require_operator(state, event, "scenario-close")?;
    let view = project(state, phase, None)?;
    let snapshot: serde_json::Value = serde_json::from_str(
        binding(state, phase)?
            .scenario_snapshot
            .as_deref()
            .ok_or_else(|| fail("missing-adopted-snapshot"))?,
    )?;
    crate::evidence_admission::check_budget(phase, &c.input, &snapshot)?;
    if c.admission_version != Some(3)
        || view.next_action != "close"
        || c.input != close_input(state, phase, &view, &c.input.budget_consumption)?
    {
        return Err(fail("canonical-scenario-close-required"));
    }
    Ok(())
}

pub fn reviewer_statement(
    state: &RuntimeState,
    phase: &str,
    id: &str,
    receipt_id: &str,
    observation: serde_json::Value,
) -> Result<crate::scenario_observation::ReviewerStatement> {
    let (ck, control) = pair(state, receipt_id)?;
    if ck.phase_id != phase || ck.scenario_id != id || latest_checker(state, phase, id) != Some(ck)
    {
        return Err(fail("stale-or-wrong-attempt"));
    }
    let control = control.ok_or_else(|| fail("missing-control"))?;
    let checker_capture = ck
        .capture
        .as_ref()
        .ok_or_else(|| fail("missing-checker-observation"))?;
    let control_capture = control
        .capture
        .as_ref()
        .ok_or_else(|| fail("missing-control-observation"))?;
    let c = ck
        .receipt
        .as_ref()
        .ok_or_else(|| fail("checker-unsettled"))?;
    let r = control
        .receipt
        .as_ref()
        .ok_or_else(|| fail("control-unsettled"))?;
    let reviewer = policy(state, phase, id)
        .and_then(|p| p.reviewer_key_id.as_deref())
        .ok_or_else(|| fail("no-designated-reviewer"))?;
    let context = ObservationContext {
        phase_id: phase.into(),
        scenario_id: id.into(),
        contract_digest: ck.contract_digest.clone(),
        attempt_id: ck.attempt_id.clone(),
        checker_receipt: c.gate_id.clone(),
        control_receipt: r.gate_id.clone(),
        checker_settlement_sha256: crate::scenario_observation::settlement_sha256(c)
            .map_err(fail)?,
        control_settlement_sha256: crate::scenario_observation::settlement_sha256(r)
            .map_err(fail)?,
        control_observation_sha256: crate::scenario_observation::observation_sha256(
            control_capture,
        ),
        signer_key_id: ck.signer_key_id.clone(),
    };
    Ok(
        crate::scenario_observation::ReviewerStatement::from_context(
            state,
            &context,
            checker_capture,
            reviewer,
            observation,
        ),
    )
}

pub(crate) fn check_revision(
    state: &RuntimeState,
    envelope: &crate::CommandEnvelope,
    root: &Path,
) -> Result<()> {
    if let CommandKind::ScenarioAdmit { phase_id, .. }
    | CommandKind::ScenarioClose { phase_id, .. } = &envelope.command
    {
        if state.revision != envelope.expected_revision {
            return Err(conflict(state, phase_id, root, "stale-readiness"));
        }
    }
    Ok(())
}
pub(crate) fn replay(
    state: &RuntimeState,
    command: &CommandKind,
    root: &Path,
) -> Result<Option<u64>> {
    match command {
        CommandKind::ScenarioAdmit {
            phase_id,
            scenario_id,
            receipt_id,
            judgment,
        } => {
            if let Some(d) = state
                .scenario_ledger
                .decisions
                .get(phase_id)
                .and_then(|ds| ds.get(scenario_id))
                .filter(|d| &d.receipt_id == receipt_id && &d.judgment == judgment)
            {
                if state.phase_closure.phases[phase_id].terminal.is_some()
                    || decide(
                        state,
                        phase_id,
                        scenario_id,
                        receipt_id,
                        judgment.as_ref(),
                        Some(root),
                    )? == *d
                {
                    return Ok(state
                        .scenario_ledger
                        .revisions
                        .get(&request_identity(d)?)
                        .copied());
                }
            }
        }
        CommandKind::ScenarioClose {
            phase_id,
            budget_consumption,
        } => {
            if let Some(c) = state
                .phase_closure
                .phases
                .get(phase_id)
                .and_then(|p| p.terminal.as_ref())
            {
                return if c.closure.admission_version == Some(3)
                    && &c.closure.input.budget_consumption == budget_consumption
                {
                    Ok(Some(c.recorded_at_revision))
                } else {
                    Err(conflict(state, phase_id, root, "conflicting-close-replay"))
                };
            }
        }
        _ => {}
    }
    Ok(None)
}

pub(crate) fn check_retry(
    state: &RuntimeState,
    events: &[Event],
    request: &crate::CommandEnvelope,
    root: &Path,
) -> Result<()> {
    let Some(event) = events
        .iter()
        .find(|e| e.command_id.as_deref() == Some(request.command_id.as_str()))
    else {
        return Err(fail("unknown-command-record"));
    };
    let equal = match (&request.command, &event.kind) {
        (
            CommandKind::ScenarioAdmit {
                phase_id,
                scenario_id,
                receipt_id,
                judgment,
            },
            EventKind::ScenarioDecisionRecorded { decision: d },
        ) => {
            request.expected_revision == event.expected_revision
                && phase_id == &d.phase_id
                && scenario_id == &d.scenario_id
                && receipt_id == &d.receipt_id
                && judgment == &d.judgment
        }
        (
            CommandKind::ScenarioClose {
                phase_id,
                budget_consumption,
            },
            EventKind::PhaseDispositionRecorded {
                phase_id: p,
                closure,
            },
        ) => {
            phase_id == p
                && closure.admission_version == Some(3)
                && budget_consumption == &closure.input.budget_consumption
        }
        (
            CommandKind::FinishObservedValidation {
                receipt,
                observed_child,
                capture,
            },
            EventKind::ObservedValidationFinished {
                receipt: r,
                observed_child: o,
                capture: c,
            },
        ) => receipt == r && observed_child == o && capture == c,
        (
            CommandKind::ScenarioAdmit { .. }
            | CommandKind::ScenarioClose { .. }
            | CommandKind::FinishObservedValidation { .. },
            _,
        )
        | (
            _,
            EventKind::ObservedValidationFinished { .. }
            | EventKind::ScenarioDecisionRecorded { .. },
        ) => false,
        (_, EventKind::PhaseDispositionRecorded { closure, .. })
            if closure.admission_version == Some(3) =>
        {
            false
        }
        _ => return Ok(()),
    };
    if !equal || request.run_id != event.run_id || request.actor != event.actor {
        return Err(match &request.command {
            CommandKind::ScenarioClose { phase_id, .. }
            | CommandKind::ScenarioAdmit { phase_id, .. } => {
                conflict(state, phase_id, root, "conflicting-command-replay")
            }
            _ => fail("conflicting-command-replay"),
        });
    }
    Ok(())
}

fn parent_ready(state: &RuntimeState, phase: &str) -> bool {
    state.phases.get(phase).is_some_and(|p| {
        !p.changes.is_empty()
            && p.changes
                .values()
                .all(|c| c.implementation_status == WorkStatus::Complete)
    })
}
fn eligible_first(state: &RuntimeState, phase: &str, id: &str) -> bool {
    let mut grants = state.focused_validation_grants.values().filter(|g| {
        g.manifest.phase_id == phase
            && g.manifest.scenario_id == id
            && crate::focused_validation::validate_current(state, g).is_ok()
    });
    match grants.next() {
        Some(g) => g.starts.is_empty(),
        None => parent_ready(state, phase),
    }
}

/// Native host preflight. The reducer separately verifies the signed chain
/// between the original checker and the control named in the amendment.
pub fn check_control_repair_start(state: &RuntimeState, gate: &GateRun, root: &Path) -> Result<()> {
    let Some(phase) = gate.phase_id.as_deref() else {
        return Ok(());
    };
    let Some((scenario, command, _)) = selection(state, &gate.scope)? else {
        return Ok(());
    };
    let Some(replaced) = crate::frozen_repair::replaced_control(state, phase, scenario, command)
    else {
        return Ok(());
    };
    let decision = state
        .scenario_ledger
        .decisions
        .get(phase)
        .and_then(|ds| ds.get(scenario))
        .ok_or_else(|| fail("missing-control-failure-decision"))?;
    let (checker, control) = pair(state, &decision.receipt_id)?;
    let p = policy(state, phase, scenario).ok_or_else(|| fail("scenario-outside-inventory"))?;
    if control.is_none_or(|c| c.gate.id != replaced)
        || !matches!(
            decision.reason.as_str(),
            "control-failed" | "control-outcome-failed"
        )
        || proof_reason(state, checker, control, decision.judgment.as_ref())? != decision.reason
        || continuity(root, checker, p) != "accepted"
    {
        return Err(conflict(
            state,
            phase,
            root,
            "control-replacement-lineage-unproven",
        ));
    }
    Ok(())
}
