//! Admit bounded continuations after the case of a two-position focus settles.
use super::{receipt_digest, refused, verify_candidate, RecoveryRecord};
use crate::focused_validation::{self, is_digest, FocusedGrant, FocusedGrantRecord};
use crate::recovery_attestation::{relative, CorrectedDigest};
use crate::{scope_authority, GateKind, GateOutcome, Result, RuntimeState, ScopeAuthorityInput};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const KIND: &str = "kbd.focused-partial-case-continuation/v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Continuation {
    kind: String,
    original_grant_sha256: String,
    #[serde(default)]
    root_grant_sha256: Option<String>,
    failed_gate_id: String,
    failed_receipt_sha256: String,
    membership_sha256: String,
    pub(super) binding_revision: u32,
    fixture_input: String,
    #[serde(default)]
    support_inputs: Vec<String>,
    setup_changes: BTreeMap<String, CorrectedDigest>,
    carried_inputs: BTreeMap<String, CarriedInput>,
    pub(super) corrected_grant: FocusedGrant,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CarriedInput {
    source_path: String,
    sha256: String,
}

pub(super) fn parse(raw: &str) -> Result<Option<Continuation>> {
    let value = scope_authority::parse_canonical_payload(raw)?;
    if value["kind"].as_str() != Some(KIND) {
        return Ok(None);
    }
    let manifest: Continuation = serde_json::from_value(value)
        .map_err(|_| refused("invalid partial case continuation manifest"))?;
    let grant = &manifest.corrected_grant;
    focused_validation::validate_manifest(grant)?;
    if manifest.kind != KIND
        || manifest.binding_revision == 0
        || ![
            &manifest.original_grant_sha256,
            &manifest.failed_gate_id,
            &manifest.failed_receipt_sha256,
            &manifest.membership_sha256,
        ]
        .into_iter()
        .all(|digest| is_digest(digest))
        || manifest.root_grant_sha256.as_deref().is_some_and(|digest| !is_digest(digest))
        || grant.steps.len() != 2
        || !relative(&manifest.fixture_input)
        || !manifest.fixture_input.ends_with(".json")
        || manifest.support_inputs.len() > 2
        || manifest.setup_changes.len() != 2 + manifest.support_inputs.len()
        || manifest.carried_inputs.is_empty()
    {
        return Err(refused("invalid two-position continuation or setup inputs"));
    }
    Ok(Some(manifest))
}

pub(super) struct CaseLineage<'a> {
    pub(super) original_grant_sha256: &'a str,
    pub(super) root_grant_sha256: Option<&'a str>,
    pub(super) membership_sha256: &'a str,
    pub(super) failed_gate_id: &'a str,
    pub(super) failed_receipt_sha256: &'a str,
    pub(super) binding_revision: u32,
    pub(super) corrected_grant: &'a FocusedGrant,
}

pub(super) fn validate_membership(state: &RuntimeState, membership_sha256: &str) -> Result<()> {
    if state.validation_freeze.as_ref().is_none_or(|frozen| {
        frozen.run_id != state.run_id || frozen.membership_sha256 != membership_sha256
    }) || crate::validation_freeze::membership_sha256(state)? != membership_sha256
    {
        return Err(refused("partial case continuation needs the same signed validation freeze"));
    }
    Ok(())
}

impl CaseLineage<'_> {
    pub(super) fn predecessor<'a>(&self, state: &'a RuntimeState) -> Result<&'a FocusedGrantRecord> {
        self.predecessor_with(state, |parent, root_id| {
            let first = parse(&parent.authority.manifest_raw)?
                .ok_or_else(|| refused("partial case retry requires the original two-position continuation"))?;
            if first.root_grant_sha256.is_some() || first.original_grant_sha256 != root_id
                || first.corrected_grant != parent.manifest {
                return Err(refused("partial case retry needs the exact first continuation and its original root"));
            }
            Ok(first.failed_gate_id)
        })
    }

    pub(super) fn predecessor_with<'a>(&self, state: &'a RuntimeState,
        first_gate: impl FnOnce(&FocusedGrantRecord, &str) -> Result<String>,
    ) -> Result<&'a FocusedGrantRecord> {
        let root_id = self.root_grant_sha256;
        let original = self.settled_leaf(state, root_id.as_slice())?;
        if original.recovered_from.as_deref() != root_id {
            return Err(refused("partial case predecessor does not descend from its signed parent"));
        }
        if let Some(root_id) = root_id {
            let root = state.focused_validation_grants.get(root_id)
                .ok_or_else(|| refused("partial case continuation root is missing"))?;
            let gate_id = first_gate(original, root_id)?;
            if root.recovered_from.is_some()
                || root.starts.len() != 1
                || root.starts.get(&0) != Some(&gate_id)
            {
                return Err(refused("partial case retry needs the exact first continuation and its original root"));
            }
        }
        Ok(original)
    }

    /// The caller must authenticate each permitted ancestor and its link to this leaf.
    pub(super) fn settled_leaf<'a>(&self, state: &'a RuntimeState, ancestors: &[&str]) -> Result<&'a FocusedGrantRecord> {
        validate_membership(state, self.membership_sha256)?;
        let original = state
            .focused_validation_grants
            .get(self.original_grant_sha256)
            .ok_or_else(|| refused("partial case continuation has no original grant"))?;
        focused_validation::validate_current(state, original)?;
        focused_validation::check_ordinary_receipts(state, &original.manifest)?;
        let prior = &original.manifest;
        let corrected = self.corrected_grant;
        let phase = &state.phase_closure.phases[&prior.phase_id];
        if prior.steps.len() != 2
            || original.starts.len() != 1
            || original.starts.get(&0).map(String::as_str) != Some(self.failed_gate_id)
            || phase.binding.as_ref().map(|b| b.binding_revision) != Some(self.binding_revision)
            || state.focused_validation_grants.iter().any(|(id, record)| {
                let other = &record.manifest;
                other.prepared_root == corrected.prepared_root
                    || other.nonce == corrected.nonce
                    || (id != self.original_grant_sha256
                        && !ancestors.contains(&id.as_str())
                        && other.run_id == prior.run_id
                        && other.phase_id == prior.phase_id
                        && other.scenario_id == prior.scenario_id)
            })
        {
            return Err(refused("partial case predecessor, binding or continuation identity is spent or incompatible"));
        }
        verify_failed_case(state, prior, self.original_grant_sha256, self.failed_gate_id, self.failed_receipt_sha256)?;
        Ok(original)
    }
}

pub(super) fn verify_failed_case(state: &RuntimeState, grant: &FocusedGrant,
    grant_id: &str, gate_id: &str, receipt_sha256: &str,
) -> Result<()> {
    let phase = state.phase_closure.phases.get(&grant.phase_id)
        .ok_or_else(|| refused("missing signed case phase"))?;
    let scope = format!("focused:{grant_id}:0");
    let failed = state.latest_gate_receipts.get(&format!("integration:{scope}"))
        .ok_or_else(|| refused("partial case has no terminal receipt"))?;
    if failed.gate_id != gate_id || failed.kind != GateKind::Integration
        || failed.scope != scope || failed.phase_id.as_deref() != Some(grant.phase_id.as_str())
        || failed.outcome != GateOutcome::Failed || !failed.exit_code.is_some_and(|code| code > 0)
        || failed.source_revision < phase.bound_at_revision || state.active_gates.contains_key(gate_id)
        || state.focused_gate_workers.contains_key(gate_id) || receipt_digest(failed)? != receipt_sha256
    {
        return Err(refused("partial case does not match the signed settled failure"));
    }
    Ok(())
}

impl Continuation {
    fn validate_support_inputs(&self, launcher: &str) -> Result<()> {
        let launcher = Path::new(launcher);
        let directory = launcher.parent().ok_or_else(|| refused("partial case launcher has no parent"))?
            .join("support");
        let stem = launcher.file_stem().and_then(|part| part.to_str())
            .ok_or_else(|| refused("partial case launcher has no filename stem"))?;
        let prefix = format!("{stem}-");
        let mut seen = BTreeSet::new();
        for input in &self.support_inputs {
            let path = Path::new(input);
            let named_support = path.file_stem().and_then(|part| part.to_str())
                .and_then(|part| part.strip_prefix(prefix.as_str()))
                .is_some_and(|suffix| !suffix.is_empty());
            if !relative(input) || path.parent() != Some(directory.as_path())
                || path.extension().and_then(|part| part.to_str()) != Some("mjs")
                || !named_support || !seen.insert(input) || !self.setup_changes.contains_key(input)
            {
                return Err(refused("partial case support corrections must name distinct launcher support modules"));
            }
        }
        Ok(())
    }

    pub(super) fn validate_membership(&self, state: &RuntimeState) -> Result<()> {
        validate_membership(state, &self.membership_sha256)
    }

    fn predecessor<'a>(&self, state: &'a RuntimeState) -> Result<&'a FocusedGrantRecord> {
        let original = CaseLineage {
            original_grant_sha256: &self.original_grant_sha256,
            root_grant_sha256: self.root_grant_sha256.as_deref(),
            membership_sha256: &self.membership_sha256,
            failed_gate_id: &self.failed_gate_id,
            failed_receipt_sha256: &self.failed_receipt_sha256,
            binding_revision: self.binding_revision,
            corrected_grant: &self.corrected_grant,
        }.predecessor(state)?;
        let prior = &original.manifest;
        let corrected = &self.corrected_grant;
        let launcher = prior.steps[0].argv.get(1)
            .filter(|p| relative(p) && p.ends_with(".mjs"))
            .ok_or_else(|| refused("partial case requires a pinned JavaScript launcher argument"))?;
        let fixture = format!("{}-fixture.json", prior.scenario_id.to_ascii_lowercase());
        if self.fixture_input != fixture {
            return Err(refused("partial case fixture path must name the original scenario"));
        }
        if prior.steps.iter().any(|step| step.cwd != ".")
            || prior.steps[1].argv.get(1) != Some(launcher)
            || !self.setup_changes.contains_key(launcher)
            || !self.setup_changes.contains_key(&self.fixture_input)
        {
            return Err(refused("partial case must bind its original shared launcher and fixture"));
        }
        if !self.support_inputs.is_empty() {
            self.validate_support_inputs(launcher)?;
        }
        let mut expected = prior.clone();
        expected.nonce.clone_from(&corrected.nonce);
        expected.prepared_root.clone_from(&corrected.prepared_root);
        for (path, change) in &self.setup_changes {
            let slot = expected.input_digests.get_mut(path)
                .ok_or_else(|| refused("partial case setup input was not pinned by the original grant"))?;
            if *slot != change.before_sha256 || *slot == change.after_sha256 {
                return Err(refused("partial case correction does not match its original input"));
            }
            slot.clone_from(&change.after_sha256);
        }
        let mut sources = BTreeSet::new();
        for (path, carry) in &self.carried_inputs {
            if !relative(&carry.source_path)
                || !carry.source_path.starts_with("target/")
                || prior.input_digests.contains_key(&carry.source_path)
                || !sources.insert(&carry.source_path)
                || !is_digest(&carry.sha256)
                || expected.input_digests.insert(path.clone(), carry.sha256.clone()).is_some()
            {
                return Err(refused("partial case must carry distinct, exact prior output files"));
            }
        }
        if &expected != corrected {
            return Err(refused("partial case changed the owner, ordered commands or immutable inputs"));
        }
        Ok(original)
    }

    #[cfg(unix)]
    fn verify_fixture(&self, predecessor: &FocusedGrantRecord) -> Result<()> {
        use serde_json::json;
        let prior = &predecessor.manifest;
        let input = &self.fixture_input;
        let correction = &self.setup_changes[input];
        let mut expected = super::case_setup::read_json(
            Path::new(&prior.prepared_root), input, &correction.before_sha256,
        )?;
        let actual = super::case_setup::read_json(
            Path::new(&self.corrected_grant.prepared_root), input, &correction.after_sha256,
        )?;
        let cli = actual["kbd"]["sha256"].as_str().filter(|sha| is_digest(sha))
            .ok_or_else(|| refused("partial case fixture requires a valid CLI digest"))?;
        let inherited = if let Some(root_id) = &self.root_grant_sha256 {
            let first = parse(&predecessor.authority.manifest_raw)?
                .ok_or_else(|| refused("partial case retry requires an authenticated inherited fixture"))?;
            Some(json!({"priorGrantId": root_id, "priorCaseGateId": first.failed_gate_id}))
        } else {
            None
        };
        if !expected.is_object()
            || expected.get("continuation") != inherited.as_ref()
            || !expected["kbd"]["sha256"].as_str().is_some_and(is_digest)
            || !expected["kbd"]["executable"].as_str().is_some_and(|path| Path::new(path).is_absolute())
        {
            return Err(refused("partial case fixture requires the original CLI identity"));
        }
        expected["kbd"]["sha256"] = json!(cli);
        expected["continuation"] = json!({
            "priorGrantId": self.original_grant_sha256,
            "priorCaseGateId": self.failed_gate_id,
        });
        if expected != actual {
            return Err(refused("partial case fixture changed fields other than the CLI digest and continuation lineage"));
        }
        Ok(())
    }

    pub(super) fn prepare(
        &self, state: &RuntimeState, input: &ScopeAuthorityInput, snapshot: &str,
    ) -> Result<RecoveryRecord> {
        let grant = &self.corrected_grant;
        let authority = scope_authority::verify_payload(input, &grant.approver)?;
        let predecessor = self.predecessor(state)?;
        focused_validation::verify_snapshot(grant, snapshot)?;
        #[cfg(unix)]
        self.verify_fixture(predecessor)?;
        // Reuse anchored file verification for both roots. The older root must
        // still hold precisely the original signed inputs and carried outputs.
        let mut retained = predecessor.manifest.clone();
        retained.input_digests.extend(self.carried_inputs.values().map(|carry| {
            (carry.source_path.clone(), carry.sha256.clone())
        }));
        verify_candidate(&retained, None)?;
        verify_candidate(grant, None)?;
        Ok(RecoveryRecord { authority, verifier: None, owner_policy: None })
    }

    pub(super) fn apply(self, state: &mut RuntimeState, record: &RecoveryRecord) -> Result<()> {
        scope_authority::validate_detached_record(&record.authority, &self.corrected_grant.approver)?;
        if record.verifier.is_some() || record.owner_policy.is_some() {
            return Err(refused("mixed partial case continuation authority"));
        }
        self.predecessor(state)?;
        state.focused_validation_grants.insert(record.authority.manifest_sha256.clone(), FocusedGrantRecord {
            manifest: self.corrected_grant,
            authority: record.authority.clone(),
            recovered_from: Some(self.original_grant_sha256),
            prerequisite_started_at: None, starts: BTreeMap::new(),
        });
        Ok(())
    }
}
