//! One operator-signed successor for a different Git candidate after a positive
//! prerequisite, case and control. The original scopes and receipts stay spent.
use super::{receipt_digest, refused, verify_candidate, RecoveryRecord};
use crate::focused_validation::{self, is_digest, FocusedGrant, FocusedGrantRecord};
use crate::{scope_authority, GateKind, GateOutcome, Result, RuntimeState, ScopeAuthorityInput};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[cfg(unix)]
mod projection;

const KIND: &str = "kbd.focused-candidate-requalification/v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Requalification {
    original_grant_sha256: String,
    pub(super) binding_revision: u32,
    membership_sha256: String,
    passed_receipt_sha256: [String; 3],
    candidate: Candidate,
    pub(super) corrected_grant: FocusedGrant,
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Candidate {
    commit: String,
    tree: String,
    source_inventory_input: String,
    plan_input: String,
    fixture_input: String,
    cache_inventory_input: String,
    module_git_dirs: BTreeMap<String, String>,
}

impl Candidate {
    fn inputs(&self) -> [&str; 4] {
        [&self.source_inventory_input, &self.plan_input, &self.fixture_input, &self.cache_inventory_input]
    }
}

fn git_oid(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn parse(raw: &str) -> Result<Option<Requalification>> {
    let value = scope_authority::parse_canonical_payload(raw)?;
    if value["kind"].as_str() != Some(KIND) {
        return Ok(None);
    }
    let manifest: Requalification = serde_json::from_value(value)
        .map_err(|_| refused("invalid candidate requalification manifest"))?;
    let candidate = &manifest.candidate;
    let grant = &manifest.corrected_grant;
    let inputs = candidate.inputs();
    if manifest.kind != KIND || manifest.binding_revision == 0 || !is_digest(&manifest.membership_sha256)
        || !is_digest(&manifest.original_grant_sha256)
        || manifest.passed_receipt_sha256.iter().any(|digest| !is_digest(digest))
        || !git_oid(&candidate.commit) || !git_oid(&candidate.tree)
        || inputs.into_iter().collect::<BTreeSet<_>>().len() != inputs.len()
        || inputs.iter().any(|name| !name.ends_with(".json") || !grant.input_digests.contains_key(*name))
        || grant.steps.len() != 3
    {
        return Err(refused("invalid positive predecessor, candidate or preparation inputs"));
    }
    focused_validation::validate_manifest(grant)?;
    Ok(Some(manifest))
}

impl Requalification {
    pub(super) fn validate_membership(&self, state: &RuntimeState) -> Result<()> {
        let digest = &self.membership_sha256;
        if state.validation_freeze.as_ref().is_none_or(|freeze| freeze.run_id != state.run_id
            || &freeze.membership_sha256 != digest)
            || &crate::validation_freeze::membership_sha256(state)? != digest
        {
            return Err(refused("the signed validation freeze does not match current membership"));
        }
        Ok(())
    }

    fn predecessor<'a>(&self, state: &'a RuntimeState) -> Result<&'a FocusedGrantRecord> {
        self.validate_membership(state)?;
        let corrected = &self.corrected_grant;
        let predecessor = &self.original_grant_sha256;
        let original = state.focused_validation_grants.get(predecessor)
            .ok_or_else(|| refused("positive predecessor is missing"))?;
        focused_validation::validate_current(state, original)?;
        focused_validation::check_ordinary_receipts(state, &original.manifest)?;
        if original.starts.len() != 3 || original.manifest.steps.len() != 3
            || parse(&original.authority.manifest_raw)?.is_some()
        {
            return Err(refused("only an original completed three-position packet can be requalified"));
        }
        let mut ancestors = BTreeSet::new();
        let mut link = Some(predecessor.as_str());
        while let Some(id) = link {
            if !ancestors.insert(id) {
                return Err(refused("cyclic positive predecessor lineage"));
            }
            link = state.focused_validation_grants.get(id)
                .ok_or_else(|| refused("missing positive predecessor ancestor"))?.recovered_from.as_deref();
        }
        for (digest, record) in &state.focused_validation_grants {
            let grant = &record.manifest;
            if grant.nonce == corrected.nonce || grant.prepared_root == corrected.prepared_root
                || (grant.run_id == original.manifest.run_id && grant.phase_id == original.manifest.phase_id
                    && grant.scenario_id == original.manifest.scenario_id && !ancestors.contains(digest.as_str()))
            {
                return Err(refused("candidate root, nonce or positive successor is already spent"));
            }
        }
        let phase = &state.phase_closure.phases[&original.manifest.phase_id];
        if phase.binding.as_ref().map(|binding| binding.binding_revision) != Some(self.binding_revision) {
            return Err(refused("positive predecessor parent binding changed"));
        }
        let mut previous = None;
        for (position, expected) in self.passed_receipt_sha256.iter().enumerate() {
            let scope = format!("focused:{predecessor}:{position}");
            let receipt = state.latest_gate_receipts.get(&format!("integration:{scope}"))
                .ok_or_else(|| refused("positive predecessor receipt is missing"))?;
            if original.starts.get(&(position as u32)) != Some(&receipt.gate_id)
                || receipt.kind != GateKind::Integration || receipt.scope != scope
                || receipt.phase_id.as_ref() != Some(&original.manifest.phase_id)
                || receipt.outcome != GateOutcome::Passed || receipt.exit_code != Some(0)
                || phase.bound_at_revision > receipt.source_revision
                || previous.is_some_and(|revision| revision >= receipt.source_revision)
                || state.active_gates.contains_key(&receipt.gate_id)
                || state.focused_gate_workers.contains_key(&receipt.gate_id)
                || &receipt_digest(receipt)? != expected
            {
                return Err(refused("positive predecessor lacks three ordered, exact settled pass receipts"));
            }
            previous = Some(receipt.source_revision);
        }
        let mut expected = original.manifest.clone();
        expected.prepared_root.clone_from(&corrected.prepared_root);
        expected.nonce.clone_from(&corrected.nonce);
        for path in self.candidate.inputs() {
            let before = expected.input_digests.get_mut(path)
                .ok_or_else(|| refused("candidate setup was not pinned by the original grant"))?;
            let after = &corrected.input_digests[path];
            if path == self.candidate.source_inventory_input && before == after {
                return Err(refused("candidate source inventory is unchanged"));
            }
            before.clone_from(after);
        }
        if &expected != corrected {
            return Err(refused("the signed owner, parent, ordered commands or immutable inputs changed"));
        }
        Ok(original)
    }

    pub(super) fn prepare(&self, state: &RuntimeState, input: &ScopeAuthorityInput,
        snapshot: &str, project: &Path) -> Result<RecoveryRecord> {
        let grant = &self.corrected_grant;
        let authority = scope_authority::verify_payload(input, &grant.approver)?;
        let prior = self.predecessor(state)?;
        focused_validation::verify_snapshot(grant, snapshot)?;
        verify_candidate(grant, None)?;
        #[cfg(unix)]
        projection::verify_setup(&self.candidate, &prior.manifest, grant)?;
        #[cfg(not(unix))]
        let _ = prior;
        self.verify_start(project, 0)?;
        Ok(RecoveryRecord { authority, verifier: None, owner_policy: None })
    }

    pub(super) fn verify_start(&self, project: &Path, position: u32) -> Result<()> {
        #[cfg(unix)]
        { projection::verify(project, &self.candidate, &self.corrected_grant, position) }
        #[cfg(not(unix))]
        { let _ = (project, position); Err(refused("candidate projection requires Unix file identity")) }
    }

    pub(super) fn apply(self, state: &mut RuntimeState, record: &RecoveryRecord) -> Result<()> {
        scope_authority::validate_detached_record(&record.authority, &self.corrected_grant.approver)?;
        if record.verifier.is_some() || record.owner_policy.is_some() {
            return Err(refused("mixed positive and failed recovery bases"));
        }
        self.predecessor(state)?;
        state.focused_validation_grants.insert(record.authority.manifest_sha256.clone(), FocusedGrantRecord {
            manifest: self.corrected_grant, authority: record.authority.clone(),
            recovered_from: Some(self.original_grant_sha256), prerequisite_started_at: None, starts: BTreeMap::new(),
        });
        Ok(())
    }
}
