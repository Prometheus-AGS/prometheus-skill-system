//! Admit an exact, already-delivered handoff without reopening its sealed phase.

use std::path::Path;
#[cfg(unix)]
use std::path::Component;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    scope_authority, Actor, ActorKind, BoundaryKind, Event, EventKind,
    PhaseDisposition, Result, RuntimeError, RuntimeState, ScopeAuthorityInput,
    ScopeAuthorityRecord, WorkStatus,
};

#[cfg(unix)]
use crate::{phase_projection_directory, ProjectionDirectory};

const APPROVAL_KIND: &str = "kbd.task-handoff-approval";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    path: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Approval {
    schema_version: String,
    kind: String,
    approver: String,
    purpose: String,
    project_id: String,
    run_id: String,
    pub(crate) phase_id: String,
    pub(crate) change_id: String,
    pub(crate) task_id: String,
    command_id: String,
    expected_revision: u64,
    task_digest: String,
    closure_key: String,
    contract_digest: String,
    evidence_digest: String,
    decision_id: String,
    decision_digest: String,
    handoff: Evidence,
    reflect_handoff: Evidence,
    reflection: Evidence,
}

#[cfg(unix)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReflectHandoff {
    stage: String,
    completed_at: chrono::DateTime<chrono::FixedOffset>,
    skipped: bool,
    outputs: Vec<String>,
}

fn refused(reason: &str) -> RuntimeError {
    RuntimeError::InvalidState(format!("task handoff reconciliation refused: {reason}"))
}

fn parse(raw: &str) -> Result<Approval> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| refused("invalid approval JSON"))?;
    let approval: Approval = serde_json::from_value(value.clone())
        .map_err(|_| refused("invalid approval fields"))?;
    if serde_jcs::to_vec(&value).map_err(|_| refused("invalid canonical approval"))? != raw.as_bytes()
        || approval.schema_version != "1"
        || approval.kind != APPROVAL_KIND
        || approval.purpose != "reconcile-delivered-post-closure-handoff"
        || approval.approver.trim().is_empty()
    {
        return Err(refused("approval must be canonical and attest the delivered handoff"));
    }
    Ok(approval)
}

fn digest(value: &impl serde::Serialize) -> Result<String> {
    let bytes = serde_jcs::to_vec(value).map_err(|_| refused("cannot hash signed state"))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn require_operator(actor: &Actor) -> Result<()> {
    if actor.kind != ActorKind::Operator {
        return Err(refused("an enrolled operator must submit the command"));
    }
    Ok(())
}

impl Approval {
    fn validate_state(&self, state: &RuntimeState) -> Result<()> {
        if self.project_id != state.project_id || self.run_id != state.run_id {
            return Err(refused("approval does not match the current project and run"));
        }
        let phase = state.phases.get(&self.phase_id)
            .ok_or_else(|| refused("approved phase does not exist"))?;
        let closure = state.phase_closure.phases.get(&self.phase_id)
            .and_then(|record| record.terminal.as_ref())
            .filter(|record| record.closure.input.disposition == PhaseDisposition::Pass)
            .ok_or_else(|| refused("the approved phase has no passing closure"))?;
        if phase.status != WorkStatus::Complete
            || closure.closure.input.run_id != self.run_id
            || closure.closure.closure_key != self.closure_key
            || closure.closure.input.contract_digest != self.contract_digest
            || closure.closure.input.evidence_digest != self.evidence_digest
        {
            return Err(refused("approval does not match the passing closure"));
        }
        let task = phase.changes.get(&self.change_id)
            .and_then(|change| change.tasks.get(&self.task_id))
            .ok_or_else(|| refused("approved task does not exist"))?;
        if task.id != self.task_id || task.status != WorkStatus::Pending || digest(task)? != self.task_digest {
            return Err(refused("approved task no longer matches the pending task record"));
        }
        let decision = state.decisions.get(&self.decision_id)
            .ok_or_else(|| refused("reviewed evidence decision does not exist"))?;
        if digest(decision)? != self.decision_digest {
            return Err(refused("reviewed evidence decision digest differs"));
        }
        let qualified_subject = format!("{}/{}", self.change_id, self.task_id);
        if state.boundary_obligations.values().any(|obligation| {
            if obligation.boundary != BoundaryKind::Task {
                return false;
            }
            let receipt = state.latest_boundary_receipts.get(&obligation.key);
            if let Some(receipt) = receipt {
                if receipt.phase_id.as_ref().is_some_and(|id| id != &self.phase_id) {
                    return false;
                }
                if let (Some(change), Some(task)) = (&receipt.change_id, &receipt.task_id) {
                    return change == &self.change_id && task == &self.task_id;
                }
            }
            obligation.subject == self.task_id || obligation.subject == qualified_subject
        }) {
            return Err(refused("the approved task has an unresolved boundary obligation"));
        }
        Ok(())
    }

    #[cfg(unix)]
    fn verify_files(&self, state: &RuntimeState, project_root: &Path) -> Result<()> {
        let phase = &state.phases[&self.phase_id]; // Validated before reading files.
        if self.reflect_handoff.path != "handoffs/reflect.handoff.json"
            || self.reflection.path != "reflection.md"
            || self.handoff.path == self.reflect_handoff.path
            || !self.handoff.path.starts_with("handoffs/")
        {
            return Err(refused("handoff paths must identify the phase's finalized artifacts"));
        }
        let phase_path = phase_projection_directory(Path::new(".kbd-orchestrator"), state, phase)?;
        let directory = ProjectionDirectory::open(project_root)?
            .directory(&phase_path, false)
            .map_err(|_| refused("cannot open the sealed phase beneath the project directory"))?;
        let handoff = self.handoff.verify(&directory)?;
        let reflection = self.reflection.verify(&directory)?;
        let reflect: ReflectHandoff = serde_json::from_slice(&self.reflect_handoff.verify(&directory)?)
            .map_err(|_| refused("invalid finalized Reflect handoff"))?;
        if handoff.is_empty()
            || reflection.is_empty()
            || reflect.stage != "reflect"
            || reflect.skipped
            || reflect.completed_at.timestamp() <= 0
            || !reflect.outputs.contains(&self.handoff.path)
            || !reflect.outputs.contains(&self.reflection.path)
        {
            return Err(refused("Reflect did not finalize the approved handoff and reflection"));
        }
        Ok(())
    }

    #[cfg(not(unix))]
    fn verify_files(&self, _state: &RuntimeState, _project_root: &Path) -> Result<()> {
        Err(refused("descriptor-confined evidence reads require a Unix authority host"))
    }
}

#[cfg(unix)]
impl Evidence {
    fn verify(&self, directory: &ProjectionDirectory) -> Result<Vec<u8>> {
        let relative = Path::new(&self.path);
        if !relative.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(refused("evidence path must be relative to the sealed phase"));
        }
        let name = relative.file_name().ok_or_else(|| refused("evidence file name is missing"))?;
        let parent = relative.parent().ok_or_else(|| refused("evidence directory is missing"))?;
        let outside = |_| refused("evidence must be a non-symlink regular file beneath the sealed phase");
        let bytes = directory
            .directory(parent, false)
            .map_err(outside)?
            .read(name)
            .map_err(outside)?
            .ok_or_else(|| refused("reviewed evidence is unavailable"))?;
        if format!("{:x}", Sha256::digest(&bytes)) != self.sha256 {
            return Err(refused("reviewed evidence bytes changed"));
        }
        Ok(bytes)
    }
}

pub(crate) fn prepare(
    state: &RuntimeState,
    actor: &Actor,
    command_id: &str,
    target: (&str, &str, &str),
    input: &ScopeAuthorityInput,
    root: &Path,
) -> Result<EventKind> {
    require_operator(actor)?;
    let approval = parse(&input.manifest_raw)?;
    if target != (approval.phase_id.as_str(), approval.change_id.as_str(), approval.task_id.as_str())
        || command_id != approval.command_id
    {
        return Err(refused("approval targets a different task or command"));
    }
    let record = scope_authority::verify_detached(input, &approval.approver)?;
    if approval.expected_revision != state.revision {
        return Err(RuntimeError::RevisionConflict {
            expected: approval.expected_revision,
            actual: state.revision,
        });
    }
    approval.validate_state(state)?;
    approval.verify_files(state, root)?;
    Ok(EventKind::TaskHandoffReconciled { proof: Box::new(record) })
}

pub(crate) fn replay(
    state: &RuntimeState,
    event: &Event,
    proof: &ScopeAuthorityRecord,
) -> Result<Approval> {
    require_operator(&event.actor)?;
    let approval = parse(&proof.manifest_raw)?;
    scope_authority::validate_detached_record(proof, &approval.approver)?;
    if event.schema_version == "1"
        || event.command_id.as_deref() != Some(approval.command_id.as_str())
        || event.expected_revision != approval.expected_revision
        || event.project_id != approval.project_id
        || event.run_id != approval.run_id
    {
        return Err(refused("signed event does not match the admitted approval"));
    }
    approval.validate_state(state)?;
    Ok(approval)
}

pub(crate) fn matches_retry(
    proof: &ScopeAuthorityRecord,
    target: (&str, &str, &str),
    approval: &ScopeAuthorityInput,
) -> bool {
    proof.manifest_raw == approval.manifest_raw
        && proof.signature == approval.signature
        && parse(&proof.manifest_raw).is_ok_and(|parsed| {
            target == (parsed.phase_id.as_str(), parsed.change_id.as_str(), parsed.task_id.as_str())
        })
}
