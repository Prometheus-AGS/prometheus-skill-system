//! Run-scoped protection of the operator's validation work inventory.

use crate::{
    authority::SignerRequirement, Actor, ActorKind, CompletionDimension, Event, EventKind, Result,
    RuntimeError, RuntimeState,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use crate::frozen_repair::{
    frozen_repair_command, requires_repair, FrozenRepairCommand, FrozenRepairProof,
    FrozenRepairState,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ValidationFreeze {
    pub run_id: String,
    pub source_revision: u64,
    pub membership_sha256: String,
    pub reason: String,
}

/// Hash the phase, change and task identities in their sorted map order.
/// Include map keys as well as embedded IDs so identity repairs cannot silently
/// change inventory, even in older ledgers whose keys and IDs may differ.
pub fn membership_sha256(state: &RuntimeState) -> Result<String> {
    let membership: Vec<_> = state
        .phases
        .iter()
        .map(|(phase_key, phase)| {
            let changes: Vec<_> = phase
                .changes
                .iter()
                .map(|(change_key, change)| {
                    let tasks: Vec<_> = change
                        .tasks
                        .iter()
                        .map(|(task_key, task)| (task_key, &task.id))
                        .collect();
                    (change_key, &change.id, tasks)
                })
                .collect();
            (phase_key, &phase.id, &phase.parent_phase_id, changes)
        })
        .collect();
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&membership)?)
    ))
}

pub(crate) fn prepare(
    state: &RuntimeState,
    actor: &Actor,
    membership_digest: &str,
    reason: &str,
) -> Result<ValidationFreeze> {
    if actor.kind != ActorKind::Operator {
        return Err(RuntimeError::InvalidState(
            "validation freeze requires an active enrolled operator".into(),
        ));
    }
    let freeze = ValidationFreeze {
        run_id: state.run_id.clone(),
        source_revision: state.revision,
        membership_sha256: membership_digest.into(),
        reason: reason.into(),
    };
    validate(state, &freeze)?;
    Ok(freeze)
}

pub(crate) fn apply(
    state: &mut RuntimeState,
    event: &Event,
    freeze: &ValidationFreeze,
) -> Result<()> {
    require_operator(state, event, "validation freeze")?;
    if event.project_id != state.project_id
        || event.run_id != freeze.run_id
        || event.expected_revision != freeze.source_revision
    {
        return Err(RuntimeError::InvalidState(
            "validation freeze event does not match its project, run and source revision".into(),
        ));
    }
    validate(state, freeze)?;
    state.validation_freeze = Some(freeze.clone());
    crate::frozen_repair::seed_observations(state);
    Ok(())
}

fn validate(state: &RuntimeState, freeze: &ValidationFreeze) -> Result<()> {
    if let Some(active) = &state.validation_freeze {
        return Err(RuntimeError::InvalidState(format!(
            "validation membership is already frozen for run {}",
            active.run_id
        )));
    }
    if state.run_id.is_empty() || freeze.run_id != state.run_id || state.lifecycle.is_terminal() {
        return Err(RuntimeError::InvalidState(
            "validation freeze requires the current nonterminal run".into(),
        ));
    }
    if freeze.reason.trim().is_empty() {
        return Err(RuntimeError::ReasonRequired);
    }
    if freeze.membership_sha256 != membership_sha256(state)? {
        return Err(RuntimeError::InvalidState(
            "validation freeze membership digest does not match the current inventory".into(),
        ));
    }
    Ok(())
}

pub(crate) fn guard_membership(state: &RuntimeState, kind: &EventKind) -> Result<()> {
    let Some(freeze) = &state.validation_freeze else {
        return Ok(());
    };
    let operation = match kind {
        EventKind::LegacyStateImported { .. } => "importing legacy work",
        EventKind::PhaseDefined { .. } => "defining a phase",
        EventKind::PhaseSuccessorStarted { .. } => "starting a successor phase",
        EventKind::ChangeRegistered { .. } => "registering a change",
        EventKind::ChangeIdentityRepaired { .. } => "repairing a change identity",
        EventKind::TaskRegistered { .. } => "registering a task",
        EventKind::CompletionUpdated {
            dimension: CompletionDimension::Implementation,
            completion,
        } if state
            .completion
            .get(&CompletionDimension::Implementation)
            .is_none_or(|current| {
                completion.completed != current.completed || completion.total != current.total
            }) =>
        {
            "overriding implementation counts"
        }
        _ => return Ok(()),
    };
    Err(membership_error(freeze, operation))
}

pub(crate) fn guard_identity_repair(state: &RuntimeState) -> Result<()> {
    match &state.validation_freeze {
        Some(freeze) => Err(membership_error(freeze, "repairing a change identity")),
        None => Ok(()),
    }
}

fn membership_error(freeze: &ValidationFreeze, operation: &str) -> RuntimeError {
    RuntimeError::InvalidState(format!(
        "validation membership is frozen for run {} (sha256:{}); {operation} is not allowed",
        freeze.run_id, freeze.membership_sha256
    ))
}

pub(crate) fn require_operator(state: &RuntimeState, event: &Event, operation: &str) -> Result<()> {
    if event.actor.kind == ActorKind::Operator
        && event.schema_version != "1"
        && event.project_id == state.project_id
        && event.run_id == state.run_id
        && event
            .signer_key_id
            .as_deref()
            .is_some_and(|key| SignerRequirement::Operator.accepts(state, key))
    {
        Ok(())
    } else {
        Err(RuntimeError::InvalidState(format!(
            "{operation} requires an active enrolled operator"
        )))
    }
}
