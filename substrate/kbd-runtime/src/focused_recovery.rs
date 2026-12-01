//! Admit one corrected packet after a settled position-zero setup failure.
//! The replacement has its own focused scope. The original scope, starts and
//! receipts remain the source of truth for the failed attempt.
use crate::focused_validation::{
    self, check_ordinary_receipts, is_digest, validate_current, FocusedGrant, FocusedGrantRecord,
};
use crate::recovery_attestation::{self, RecoveryAttestation};
use crate::{
    scope_authority, GateKind, GateOutcome, Result, RuntimeError, RuntimeState,
    ScopeAuthorityInput, ScopeAuthorityRecord,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryManifest {
    pub kind: String,
    pub original_grant_sha256: String,
    pub failed_gate_id: String,
    pub failed_position: u32,
    pub binding_revision: u32,
    pub corrected_grant: FocusedGrant,
    pub attestation_sha256: String,
    pub attestation: ScopeAuthorityInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryRecord {
    pub authority: ScopeAuthorityRecord,
    pub verifier: ScopeAuthorityRecord,
}

fn refused(reason: &str) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("focused recovery: {reason}"))
}

pub fn parse_manifest(raw: &str) -> Result<RecoveryManifest> {
    let manifest: RecoveryManifest =
        serde_json::from_value(scope_authority::parse_canonical_payload(raw)?)
            .map_err(|_| refused("invalid recovery manifest shape"))?;
    if manifest.kind != "kbd.focused-recovery/v1"
        || manifest.failed_position != 0
        || manifest.binding_revision == 0
        || !is_digest(&manifest.original_grant_sha256)
        || !is_digest(&manifest.failed_gate_id)
        || manifest.attestation_sha256
            != format!(
                "{:x}",
                Sha256::digest(manifest.attestation.manifest_raw.as_bytes())
            )
    {
        return Err(refused(
            "invalid recovery identity, position or attestation digest",
        ));
    }
    focused_validation::validate_manifest(&manifest.corrected_grant)?;
    Ok(manifest)
}

pub(crate) fn check_recovery_binding(
    state: &RuntimeState,
    grant: &FocusedGrantRecord,
) -> Result<()> {
    let manifest = parse_manifest(&grant.authority.manifest_raw)?;
    let phase = &grant.manifest.phase_id;
    if state
        .phase_closure
        .phases
        .get(phase)
        .and_then(|p| p.binding.as_ref())
        .map(|binding| binding.binding_revision)
        != Some(manifest.binding_revision)
    {
        return Err(refused("parent binding revision has changed"));
    }
    Ok(())
}

fn validate_correction(
    original: &FocusedGrant,
    updated: &FocusedGrant,
    witness: &RecoveryAttestation,
) -> Result<()> {
    // All execution coordinates are identical, including cwd, arguments,
    // environment, executable hashes and the complete input path set.
    let mut expected = original.clone();
    expected.nonce.clone_from(&updated.nonce);
    if witness.corrections.is_empty() || original.nonce == updated.nonce {
        return Err(refused("a corrected input and a fresh nonce are required"));
    }
    for (path, correction) in &witness.corrections {
        let target = Path::new(&original.prepared_root).join(path);
        if path == &witness.controller_path
            || original.steps.iter().any(|step| {
                Path::new(&step.executable_path) == target
                    || (Path::new(&step.executable_path)
                        .file_name()
                        .is_some_and(|n| n == "env")
                        && step
                            .argv
                            .iter()
                            .skip(2)
                            .find(|arg| {
                                !arg.split_once('=')
                                    .is_some_and(|(key, _)| focused_validation::valid_env_key(key))
                            })
                            .is_some_and(|arg| Path::new(arg) == target))
            })
        {
            return Err(refused(
                "a correction cannot replace the controller or launcher",
            ));
        }
        let prior = expected
            .input_digests
            .get_mut(path)
            .ok_or_else(|| refused("corrected input was not pinned by the original grant"))?;
        if *prior != correction.before_sha256 || *prior == correction.after_sha256 {
            return Err(refused(
                "correction does not identify a changed original input",
            ));
        }
        prior.clone_from(&correction.after_sha256);
    }
    if original
        .input_digests
        .get(&witness.controller_path)
        .is_some_and(|digest| *digest != witness.controller_sha256)
        || original.input_digests.get(&witness.controller_input)
            != Some(&witness.controller_input_sha256)
        || &expected != updated
    {
        return Err(refused(
            "controller anchor, binding, owner, inputs or ordered commands differ",
        ));
    }
    Ok(())
}

fn validate_lineage(
    state: &RuntimeState,
    manifest: &RecoveryManifest,
    witness: &RecoveryAttestation,
) -> Result<()> {
    let original = state
        .focused_validation_grants
        .get(&manifest.original_grant_sha256)
        .ok_or_else(|| refused("unknown original grant"))?;
    if original.recovered_from.is_some()
        || state
            .focused_validation_grants
            .values()
            .any(|grant| grant.recovered_from.as_ref() == Some(&manifest.original_grant_sha256))
    {
        return Err(refused("a focused prerequisite can be recovered only once"));
    }
    if state
        .focused_validation_grants
        .iter()
        .any(|(digest, other)| {
            digest != &manifest.original_grant_sha256
                && other.manifest.run_id == original.manifest.run_id
                && other.manifest.phase_id == original.manifest.phase_id
                && other.manifest.scenario_id == original.manifest.scenario_id
                && !other.starts.is_empty()
        })
    {
        return Err(refused("another focused attempt started for this scenario"));
    }
    validate_current(state, original)?;
    check_ordinary_receipts(state, &original.manifest)?;
    // Parent snapshot admission establishes that the final pair is case +
    // control. An earlier position exists only when a prerequisite was bound.
    if original.manifest.steps.len() < 3
        || original.starts.len() != 1
        || original.starts.get(&0) != Some(&manifest.failed_gate_id)
    {
        return Err(refused(
            "only a consumed first prerequisite without downstream starts is eligible",
        ));
    }
    let scope = format!("focused:{}:0", manifest.original_grant_sha256);
    let receipt = state
        .latest_gate_receipts
        .get(&format!("integration:{scope}"))
        .ok_or_else(|| refused("missing terminal prerequisite receipt"))?;
    if state.active_gates.contains_key(&manifest.failed_gate_id)
        || state
            .focused_gate_workers
            .contains_key(&manifest.failed_gate_id)
        || receipt.gate_id != manifest.failed_gate_id
        || receipt.kind != GateKind::Integration
        || receipt.scope != scope
        || receipt.phase_id.as_ref() != Some(&original.manifest.phase_id)
        || receipt.outcome != GateOutcome::Failed
        || !receipt.exit_code.is_some_and(|code| code > 0)
    {
        return Err(refused("prerequisite lacks a failed, settled child exit"));
    }
    let phase = &state.phase_closure.phases[&original.manifest.phase_id];
    if phase.binding.as_ref().map(|b| b.binding_revision) != Some(manifest.binding_revision)
        || phase.bound_at_revision > receipt.source_revision
    {
        return Err(refused(
            "prerequisite receipt belongs to another parent binding",
        ));
    }
    let receipt_bytes = serde_jcs::to_vec(receipt)
        .map_err(|_| refused("cannot canonicalize terminal prerequisite receipt"))?;
    if witness.original_grant_sha256 != manifest.original_grant_sha256
        || witness.failed_gate_id != manifest.failed_gate_id
        || witness.terminal_receipt_sha256 != format!("{:x}", Sha256::digest(receipt_bytes))
    {
        return Err(refused(
            "independent attestation does not identify this settled attempt",
        ));
    }
    validate_correction(&original.manifest, &manifest.corrected_grant, witness)
}

// Stream the exact signed inputs through anchored no-follow descriptors before
// consuming the single recovery. Each focused start still rechecks its bytes.
#[cfg(unix)]
fn verify_candidate(grant: &FocusedGrant) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let origin = crate::ProjectionDirectory::open(Path::new("/"))?;
    let relative = Path::new(&grant.prepared_root)
        .strip_prefix("/")
        .map_err(|_| refused("invalid prepared root"))?;
    let prepared = origin.directory(relative, false)?;
    if prepared.file.metadata()?.permissions().mode() & 0o077 != 0 {
        return Err(refused("prepared root is not private"));
    }
    let verify = |dir: &crate::ProjectionDirectory, name: &Path, expected: &str| -> Result<()> {
        let parent = name.parent().ok_or_else(|| refused("invalid input path"))?;
        let name = name
            .file_name()
            .ok_or_else(|| refused("missing input filename"))?;
        let mut file = dir
            .directory(parent, false)?
            .file(name, false)?
            .ok_or_else(|| refused("pinned input is missing"))?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        if format!("{:x}", hash.finalize()) != expected {
            return Err(refused("candidate bytes do not match the corrected grant"));
        }
        Ok(())
    };
    for (name, expected) in &grant.input_digests {
        verify(&prepared, Path::new(name), expected)?;
    }
    let mut checked = BTreeSet::new();
    for step in &grant.steps {
        if checked.insert((&step.executable_path, &step.executable_sha256)) {
            let path = Path::new(&step.executable_path)
                .strip_prefix("/")
                .map_err(|_| refused("invalid executable path"))?;
            verify(&origin, path, &step.executable_sha256)?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn verify_candidate(_: &FocusedGrant) -> Result<()> {
    Err(refused("unsupported focused candidate isolation"))
}

pub(crate) fn prepare(
    state: &RuntimeState,
    authority: &ScopeAuthorityInput,
    snapshot: &str,
    root: &Path,
) -> Result<RecoveryRecord> {
    let manifest = parse_manifest(&authority.manifest_raw)?;
    let authority = scope_authority::verify_payload(authority, &manifest.corrected_grant.approver)?;
    let prepared_root = Path::new(&manifest.corrected_grant.prepared_root);
    let verifier =
        recovery_attestation::verify(&manifest.attestation, &authority, root, prepared_root)?;
    let witness = recovery_attestation::read_record(&verifier, &authority)?;
    validate_lineage(state, &manifest, &witness)?;
    focused_validation::verify_snapshot(&manifest.corrected_grant, snapshot)?;
    recovery_attestation::verify_artifacts(root, prepared_root, &witness)?;
    verify_candidate(&manifest.corrected_grant)?;
    Ok(RecoveryRecord {
        authority,
        verifier,
    })
}

pub(crate) fn apply(state: &mut RuntimeState, record: &RecoveryRecord) -> Result<()> {
    let manifest = parse_manifest(&record.authority.manifest_raw)?;
    scope_authority::validate_detached_record(
        &record.authority,
        &manifest.corrected_grant.approver,
    )?;
    if manifest.attestation.manifest_raw != record.verifier.manifest_raw
        || manifest.attestation.signature != record.verifier.signature
        || manifest.attestation_sha256 != record.verifier.manifest_sha256
    {
        return Err(refused(
            "recorded verifier differs from signed recovery authority",
        ));
    }
    let witness = recovery_attestation::read_record(&record.verifier, &record.authority)?;
    validate_lineage(state, &manifest, &witness)?;
    state.focused_validation_grants.insert(
        record.authority.manifest_sha256.clone(),
        FocusedGrantRecord {
            manifest: manifest.corrected_grant,
            authority: record.authority.clone(),
            recovered_from: Some(manifest.original_grant_sha256),
            starts: BTreeMap::new(),
        },
    );
    Ok(())
}
