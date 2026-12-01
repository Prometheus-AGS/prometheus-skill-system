//! Admit one corrected packet after a settled position-zero setup failure.
//! The replacement has its own focused scope. The original scope, starts and
//! receipts remain the source of truth for the failed attempt.
use crate::focused_validation::{
    self, check_ordinary_receipts, is_digest, validate_current, FocusedGrant, FocusedGrantRecord,
    FocusedStep,
};
use crate::recovery_attestation::{self, ArtifactAnchors, CorrectedDigest, RecoveryAttestation};
use crate::solo_recovery::{self, OwnerReview};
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

mod native_build;
use native_build::{NativeBuildContinuation, NATIVE_BUILD_KIND};

const SETUP_RETRY_KIND: &str = "kbd.focused-setup-retry/v1";
const OFFLINE_SETUP_RETRY_KIND: &str = "kbd.focused-setup-retry/v2";
const COMPILE_REPAIR_KIND: &str = "kbd.focused-compile-repair/v1";
#[cfg(unix)]
const MAX_SOURCE_INVENTORY_BYTES: u64 = 16 * 1024 * 1024;
#[cfg(unix)]
const MAX_SETUP_BYTES: u64 = 1024 * 1024;
#[cfg(unix)]
const MAX_CACHE_INVENTORY_BYTES: u64 = 2 * MAX_SETUP_BYTES;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CacheReceiptAnchor {
    path: String,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfflineCacheReceipts {
    macos: CacheReceiptAnchor,
    linux: CacheReceiptAnchor,
}

impl OfflineCacheReceipts {
    fn anchors(&self) -> [(&str, &CacheReceiptAnchor); 2] {
        [("macos", &self.macos), ("linux", &self.linux)]
    }

    fn validate(&self) -> Result<()> {
        if self.macos.path == self.linux.path
            || self.macos.sha256 == self.linux.sha256
            || self.anchors().iter().any(|(_, anchor)| {
                !recovery_attestation::relative(&anchor.path) || !is_digest(&anchor.sha256)
            })
        {
            return Err(refused("distinct pinned Mac and Linux cache receipts are required"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetupRetry {
    root_grant_sha256: String,
    cache_inventory_input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offline_cache_receipts: Option<OfflineCacheReceipts>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DerivedInput {
    input: String,
    previous_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompileDerivedInputs {
    plan: DerivedInput,
    fixture: DerivedInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompileRepair {
    source_inventory_input: String,
    previous_inventory_path: String,
    compiler_log: CacheReceiptAnchor,
    reviewed_patch: CacheReceiptAnchor,
    source_changes: BTreeMap<String, CorrectedDigest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    derived_inputs: Option<CompileDerivedInputs>,
}

impl CompileRepair {
    fn validate(&self, review: &OwnerReview) -> Result<()> {
        use recovery_attestation::relative;
        if !self.source_inventory_input.ends_with(".json")
            || !review.corrections.contains_key(&self.source_inventory_input)
            || !relative(&self.previous_inventory_path)
            || [&self.compiler_log, &self.reviewed_patch].into_iter()
                .any(|anchor| !relative(&anchor.path) || !is_digest(&anchor.sha256))
            || self.compiler_log.path == self.reviewed_patch.path
            || self.source_changes.is_empty()
            || self.source_changes.len() > 2
            || self.source_changes.iter().any(|(path, change)| {
                !relative(path)
                    || !path.starts_with("src/")
                    || !path.ends_with(".rs")
                    || !is_digest(&change.before_sha256)
                    || !is_digest(&change.after_sha256)
                    || change.before_sha256 == change.after_sha256
            })
        {
            return Err(refused("compile repair needs anchored evidence and one or two named Rust source changes"));
        }
        let mut allowed = vec![self.source_inventory_input.as_str()];
        if let Some(inputs) = &self.derived_inputs {
            if inputs.plan.input != review.controller_input
                || [&inputs.plan, &inputs.fixture].into_iter().any(|input| {
                    !relative(&input.input) || !input.input.ends_with(".json")
                        || !relative(&input.previous_path)
                })
            {
                return Err(refused("compile repair derived inputs must identify the prior plan and fixture"));
            }
            allowed.extend([inputs.plan.input.as_str(), inputs.fixture.input.as_str()]);
        }
        allowed.sort_unstable();
        if review.corrections.keys().map(String::as_str).ne(allowed) {
            return Err(refused("compile repair changes an input outside its inventory, plan and fixture"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryManifest {
    pub kind: String,
    pub original_grant_sha256: String,
    pub failed_gate_id: String,
    pub failed_position: u32,
    pub binding_revision: u32,
    pub corrected_grant: FocusedGrant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attestation_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attestation: Option<ScopeAuthorityInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_review: Option<OwnerReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    setup_retry: Option<SetupRetry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compile_repair: Option<CompileRepair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native_build_continuation: Option<NativeBuildContinuation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryRecord {
    pub authority: ScopeAuthorityRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verifier: Option<ScopeAuthorityRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_policy: Option<String>,
}

fn refused(reason: &str) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("focused recovery: {reason}"))
}

enum AuthorityBasis<'a> {
    Independent(&'a ScopeAuthorityInput, &'a str),
    Owner(&'a OwnerReview),
}

impl RecoveryManifest {
    pub(crate) fn native_build_approval(&self, review: &OwnerReview) -> Option<serde_json::Value> {
        self.native_build_continuation.as_ref().map(|resume| resume.approval(review))
    }

    fn basis(&self) -> Result<AuthorityBasis<'_>> {
        if let Some(resume) = &self.native_build_continuation {
            return match (
                self.kind.as_str(),
                &self.attestation,
                &self.attestation_sha256,
                &self.owner_review,
                &self.setup_retry,
                &self.compile_repair,
            ) {
                (NATIVE_BUILD_KIND, None, None, Some(review), None, None) => {
                    review.validate(Some(&review.controller_path))?;
                    resume.validate(review)?;
                    Ok(AuthorityBasis::Owner(review))
                }
                _ => Err(refused("invalid or mixed native build continuation authority")),
            };
        }
        match (
            self.kind.as_str(),
            &self.attestation,
            self.attestation_sha256.as_deref(),
            &self.owner_review,
            &self.setup_retry,
            &self.compile_repair,
        ) {
            ("kbd.focused-recovery/v1", Some(attestation), Some(digest), None, None, None)
                if digest == format!("{:x}", Sha256::digest(attestation.manifest_raw.as_bytes())) =>
            {
                Ok(AuthorityBasis::Independent(attestation, digest))
            }
            (solo_recovery::KIND, None, None, Some(review), None, None) => {
                review.validate(None)?;
                Ok(AuthorityBasis::Owner(review))
            }
            (SETUP_RETRY_KIND | OFFLINE_SETUP_RETRY_KIND, None, None, Some(review), Some(retry), None) => {
                review.validate(None)?;
                if !is_digest(&retry.root_grant_sha256)
                    || retry.root_grant_sha256 == self.original_grant_sha256
                    || !retry.cache_inventory_input.ends_with(".json")
                    || !review.corrections.contains_key(&retry.cache_inventory_input)
                {
                    return Err(refused("setup retry requires the root and an exact corrected cache inventory"));
                }
                match (self.kind.as_str(), &retry.offline_cache_receipts) {
                    (SETUP_RETRY_KIND, None) => {}
                    (OFFLINE_SETUP_RETRY_KIND, Some(receipts)) => receipts.validate()?,
                    _ => return Err(refused("offline cache receipt authority does not match the retry version")),
                }
                Ok(AuthorityBasis::Owner(review))
            }
            (COMPILE_REPAIR_KIND, None, None, Some(review), None, Some(repair)) => {
                review.validate(None)?;
                repair.validate(review)?;
                Ok(AuthorityBasis::Owner(review))
            }
            _ => Err(refused("invalid or mixed recovery authority")),
        }
    }
}

pub fn parse_manifest(raw: &str) -> Result<RecoveryManifest> {
    let value = scope_authority::parse_canonical_payload(raw)?;
    let has_attestation = value.get("attestation").is_some() || value.get("attestationSha256").is_some();
    let has_owner_review = value.get("ownerReview").is_some();
    let has_setup_retry = value.get("setupRetry").is_some();
    let has_compile_repair = value.get("compileRepair").is_some();
    let has_native_build = value.get("nativeBuildContinuation").is_some();
    let has_offline_receipts = value
        .get("setupRetry")
        .is_some_and(|retry| retry.get("offlineCacheReceipts").is_some());
    let manifest: RecoveryManifest =
        serde_json::from_value(value).map_err(|_| refused("invalid recovery manifest shape"))?;
    if manifest.failed_position != 0
        || manifest.binding_revision == 0
        || !is_digest(&manifest.original_grant_sha256)
        || !is_digest(&manifest.failed_gate_id)
        || (has_attestation && has_owner_review)
        || (has_setup_retry
            != matches!(manifest.kind.as_str(), SETUP_RETRY_KIND | OFFLINE_SETUP_RETRY_KIND))
        || (has_offline_receipts != (manifest.kind == OFFLINE_SETUP_RETRY_KIND))
        || (has_compile_repair != (manifest.kind == COMPILE_REPAIR_KIND))
        || (has_native_build != (manifest.kind == NATIVE_BUILD_KIND))
    {
        return Err(refused("invalid recovery identity, position or mixed authority"));
    }
    manifest.basis()?;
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

struct ReviewedEvidence<'a> {
    terminal_receipt_sha256: &'a str,
    artifacts: ArtifactAnchors<'a>,
    controller_input: &'a str,
    controller_input_sha256: &'a str,
    corrections: &'a BTreeMap<String, CorrectedDigest>,
    attested_lineage: Option<(&'a str, &'a str)>,
}

impl<'a> From<&'a RecoveryAttestation> for ReviewedEvidence<'a> {
    fn from(witness: &'a RecoveryAttestation) -> Self {
        Self {
            terminal_receipt_sha256: &witness.terminal_receipt_sha256,
            artifacts: witness.artifacts(),
            controller_input: &witness.controller_input,
            controller_input_sha256: &witness.controller_input_sha256,
            corrections: &witness.corrections,
            attested_lineage: Some((&witness.original_grant_sha256, &witness.failed_gate_id)),
        }
    }
}

impl<'a> From<&'a OwnerReview> for ReviewedEvidence<'a> {
    fn from(witness: &'a OwnerReview) -> Self {
        Self {
            terminal_receipt_sha256: &witness.terminal_receipt_sha256,
            artifacts: witness.artifacts(),
            controller_input: &witness.controller_input,
            controller_input_sha256: &witness.controller_input_sha256,
            corrections: &witness.corrections,
            attested_lineage: None,
        }
    }
}

// Solo approval must identify the code actually entered by the failed command.
// Limit it to unambiguous launch shapes whose code is pinned in the prepared tree.
fn solo_entry<'a>(grant: &'a FocusedGrant, step: &FocusedStep) -> Result<&'a str> {
    use std::path::Component;
    let root = Path::new(&grant.prepared_root);
    let executable = Path::new(&step.executable_path);
    if executable.file_name().is_none_or(|name| name != "node")
        || step.env.contains_key("NODE_OPTIONS")
    {
        return Err(refused("owner recovery requires a direct Node script command"));
    }
    let script = step
        .argv
        .get(1)
        .filter(|arg| !arg.starts_with('-'))
        .map(Path::new)
        .filter(|file| {
            matches!(file.extension().and_then(|ext| ext.to_str()), Some("js" | "mjs" | "cjs"))
        })
        .ok_or_else(|| refused("unsupported owner recovery Node entry"))?;
    let entry = root.join(&step.cwd).join(script);
    let relative = entry.strip_prefix(root)
        .ok()
        .filter(|path| path.components().all(|part| matches!(part, Component::Normal(_))))
        .and_then(Path::to_str)
        .ok_or_else(|| refused("owner recovery command must name a pinned prepared entry"))?;
    grant.input_digests.get_key_value(relative)
        .map(|(path, _)| path.as_str())
        .ok_or_else(|| refused("owner recovery command must name a pinned prepared entry"))
}

fn validate_correction(
    original: &FocusedGrant,
    updated: &FocusedGrant,
    witness: &ReviewedEvidence<'_>,
    native_continuation: bool,
) -> Result<()> {
    let corrected_controller = native_continuation.then_some(witness.artifacts.controller.0);
    // All execution coordinates are identical, including cwd, arguments,
    // environment, executable hashes and the complete input path set.
    let mut expected = original.clone();
    expected.nonce.clone_from(&updated.nonce);
    if witness.corrections.is_empty() || original.nonce == updated.nonce {
        return Err(refused("a corrected input and a fresh nonce are required"));
    }
    for (path, correction) in witness.corrections {
        let target = Path::new(&original.prepared_root).join(path);
        if (path == witness.artifacts.controller.0 && Some(path.as_str()) != corrected_controller)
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
    let (controller_path, expected_controller) = witness.artifacts.controller;
    let solo = witness.attested_lineage.is_none();
    if solo {
        for (position, step) in original.steps.iter().enumerate() {
            let entry = solo_entry(original, step)?;
            if position == 0 && entry != controller_path {
                return Err(refused("owner review controller is not the original prerequisite entry"));
            }
            if witness.corrections.contains_key(entry) && !(position == 0 && Some(entry) == corrected_controller) {
                return Err(refused("an owner correction cannot replace ordered command code"));
            }
        }
    }
    if original.input_digests.get(controller_path).map_or(solo, |digest| digest != expected_controller)
        || original.input_digests.get(witness.controller_input).map(String::as_str)
            != Some(witness.controller_input_sha256)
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
    witness: &ReviewedEvidence<'_>,
) -> Result<()> {
    let original = state
        .focused_validation_grants
        .get(&manifest.original_grant_sha256)
        .ok_or_else(|| refused("unknown original grant"))?;
    let mut ancestors = Vec::new();
    let bad_lineage = if manifest.kind == COMPILE_REPAIR_KIND {
        "compile repair requires the exact v2 offline recovery lineage"
    } else {
        "native continuation requires the exact settled compile-repair lineage"
    };
    match (manifest.kind.as_str(), &manifest.setup_retry, original.recovered_from.as_deref()) {
        (COMPILE_REPAIR_KIND | NATIVE_BUILD_KIND, None, Some(_)) => {
            let mut child = original;
            let lineage = [COMPILE_REPAIR_KIND, OFFLINE_SETUP_RETRY_KIND, SETUP_RETRY_KIND, solo_recovery::KIND];
            let first = if manifest.kind == COMPILE_REPAIR_KIND { 1 } else { 0 };
            for kind in &lineage[first..] {
                let proof = parse_manifest(&child.authority.manifest_raw)?;
                let parent_id = child.recovered_from.as_deref()
                    .ok_or_else(|| refused("compile repair is missing its recovered predecessor"))?;
                if proof.kind != *kind || proof.original_grant_sha256 != parent_id {
                    return Err(refused(bad_lineage));
                }
                let parent = state.focused_validation_grants.get(parent_id)
                    .ok_or_else(|| refused("compile repair predecessor is missing"))?;
                if parent.starts.len() != 1 || parent.starts.get(&0) != Some(&proof.failed_gate_id) {
                    return Err(refused("compile repair ancestry contains a downstream start"));
                }
                ancestors.push(parent_id);
                child = parent;
            }
            if child.recovered_from.is_some() {
                return Err(refused("compile repair lineage does not end at the first-use grant"));
            }
        }
        (COMPILE_REPAIR_KIND | NATIVE_BUILD_KIND, _, _) => {
            return Err(refused(bad_lineage));
        }
        (_, None, None) => {}
        (_, Some(retry), Some(prior)) => {
            let root = retry.root_grant_sha256.as_str();
            let predecessor = parse_manifest(&original.authority.manifest_raw)?;
            let direct = if manifest.kind == OFFLINE_SETUP_RETRY_KIND {
                if predecessor.kind != SETUP_RETRY_KIND
                    || predecessor.original_grant_sha256 != prior
                    || !predecessor.setup_retry.as_ref().is_some_and(|previous| {
                        previous.root_grant_sha256 == root
                            && previous.cache_inventory_input == retry.cache_inventory_input
                    })
                {
                    return Err(refused("offline setup recovery requires the exact v1 setup retry predecessor"));
                }
                let direct = state.focused_validation_grants.get(prior)
                    .ok_or_else(|| refused("direct owner recovery is missing"))?;
                if direct.recovered_from.as_deref() != Some(root)
                    || direct.starts.len() != 1
                    || direct.starts.get(&0) != Some(&predecessor.failed_gate_id)
                {
                    return Err(refused("offline setup recovery requires the exact settled direct owner recovery"));
                }
                ancestors.push(prior);
                parse_manifest(&direct.authority.manifest_raw)?
            } else {
                if prior != root {
                    return Err(refused("setup retry requires the exact direct owner-reviewed predecessor and root"));
                }
                predecessor
            };
            let ancestor = state.focused_validation_grants.get(root)
                .ok_or_else(|| refused("setup retry root is missing"))?;
            if direct.kind != solo_recovery::KIND
                || direct.original_grant_sha256 != root
                || ancestor.recovered_from.is_some()
                || ancestor.starts.len() != 1
                || ancestor.starts.get(&0) != Some(&direct.failed_gate_id)
            {
                return Err(refused("setup retry requires a direct owner-reviewed recovery of its root"));
            }
            ancestors.push(root);
        }
        (_, Some(_), None) => return Err(refused("setup retry requires the exact direct owner-reviewed predecessor and root")),
        (_, None, Some(_)) => return Err(refused("a focused prerequisite can be recovered only once")),
    }
    if state.focused_validation_grants.values().any(|grant| {
        grant.recovered_from.as_deref() == Some(manifest.original_grant_sha256.as_str())
    }) {
        return Err(refused("the focused recovery edge is already spent; it can be recovered only once"));
    }
    if state
        .focused_validation_grants
        .iter()
        .any(|(digest, other)| {
            digest != &manifest.original_grant_sha256
                && !ancestors.contains(&digest.as_str())
                && other.manifest.run_id == original.manifest.run_id
                && other.manifest.phase_id == original.manifest.phase_id
                && other.manifest.scenario_id == original.manifest.scenario_id
                && (!other.starts.is_empty()
                    || other.recovered_from.as_deref().is_some_and(|id| ancestors.contains(&id)))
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
    if witness.attested_lineage.is_some_and(|(grant, gate)| {
        grant != manifest.original_grant_sha256 || gate != manifest.failed_gate_id
    }) {
        return Err(refused("independent attestation identifies a different settled attempt"));
    }
    let receipt_bytes = serde_jcs::to_vec(receipt)
        .map_err(|_| refused("cannot canonicalize terminal prerequisite receipt"))?;
    if witness.terminal_receipt_sha256 != format!("{:x}", Sha256::digest(receipt_bytes)) {
        return Err(refused("reviewed evidence does not identify this settled attempt"));
    }
    validate_correction(&original.manifest, &manifest.corrected_grant, witness, manifest.kind == NATIVE_BUILD_KIND)
}

// Stream the exact signed inputs through anchored no-follow descriptors before
// consuming the single recovery. Each focused start still rechecks its bytes.
#[cfg(unix)]
fn verify_candidate(manifest: &RecoveryManifest) -> Result<()> {
    let grant = &manifest.corrected_grant;
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let origin = crate::ProjectionDirectory::open(Path::new("/"))?;
    let relative = Path::new(&grant.prepared_root)
        .strip_prefix("/")
        .map_err(|_| refused("invalid prepared root"))?;
    let prepared = origin.directory(relative, false)?;
    if prepared.file.metadata()?.permissions().mode() & 0o077 != 0 {
        return Err(refused("prepared root is not private"));
    }
    let verify = |dir: &crate::ProjectionDirectory,
                  name: &Path,
                  expected: &str,
                  setup_limit: Option<u64>|
     -> Result<()> {
        let parent = name.parent().ok_or_else(|| refused("invalid input path"))?;
        let name = name
            .file_name()
            .ok_or_else(|| refused("missing input filename"))?;
        let mut file = dir
            .directory(parent, false)?
            .file(name, false)?
            .ok_or_else(|| refused("pinned input is missing"))?;
        if let Some(limit) = setup_limit {
            let metadata = file.metadata()?;
            if metadata.permissions().mode() & 0o111 != 0 || metadata.len() > limit {
                return Err(refused("owner correction must be bounded non-executable setup data"));
            }
            let mut bytes = Vec::new();
            file.take(limit + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit
                || format!("{:x}", Sha256::digest(&bytes)) != expected
            {
                return Err(refused("candidate bytes do not match the bounded owner correction"));
            }
            let valid = match Path::new(name).extension().and_then(|ext| ext.to_str()) {
                Some("json") => serde_json::from_slice::<serde_json::Value>(&bytes)
                    .is_ok_and(|value| value.is_object()),
                Some("sha256") => std::str::from_utf8(&bytes)
                    .is_ok_and(|raw| is_digest(raw.strip_suffix('\n').unwrap_or(raw))),
                _ => false,
            };
            if !valid {
                return Err(refused("owner correction is not a JSON object or checksum value"));
            }
        } else {
            let mut hash = Sha256::new();
            std::io::copy(&mut file, &mut hash)?;
            if format!("{:x}", hash.finalize()) != expected {
                return Err(refused("candidate bytes do not match the corrected grant"));
            }
        }
        Ok(())
    };
    for (name, expected) in &grant.input_digests {
        let setup_limit = manifest
            .owner_review
            .as_ref()
            .filter(|review| {
                review.corrections.contains_key(name)
                    && !(manifest.kind == NATIVE_BUILD_KIND && name == &review.controller_path)
            })
            .map(|_| {
                if manifest.compile_repair.as_ref().is_some_and(|repair| repair.source_inventory_input == *name) {
                    MAX_SOURCE_INVENTORY_BYTES
                } else if manifest.setup_retry.as_ref().is_some_and(|retry| retry.cache_inventory_input == *name) {
                    MAX_CACHE_INVENTORY_BYTES
                } else {
                    MAX_SETUP_BYTES
                }
            });
        verify(&prepared, Path::new(name), expected, setup_limit)?;
    }
    let mut checked = BTreeSet::new();
    for step in &grant.steps {
        if checked.insert((&step.executable_path, &step.executable_sha256)) {
            let path = Path::new(&step.executable_path)
                .strip_prefix("/")
                .map_err(|_| refused("invalid executable path"))?;
            verify(&origin, path, &step.executable_sha256, None)?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn verify_candidate(_: &RecoveryManifest) -> Result<()> {
    Err(refused("unsupported focused candidate isolation"))
}

#[cfg(unix)]
fn verify_offline_cache_receipts(
    manifest: &RecoveryManifest,
    root: &Path,
    prepared_root: &Path,
) -> Result<()> {
    use std::io::Read;
    const MAX_RECEIPT_BYTES: u64 = 16 * 1024;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CacheReceipt {
        kind: String,
        venue: String,
        original_grant_sha256: String,
        cache_inventory_sha256: String,
        status: String,
        input_digests: BTreeMap<String, String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Inventory {
        native_source_artifacts: NativeSourceArtifacts,
    }

    #[derive(Deserialize)]
    struct NativeSourceArtifacts {
        files: Vec<CacheInput>,
        venues: BTreeMap<String, CacheVenue>,
    }

    #[derive(Deserialize)]
    struct CacheInput {
        path: String,
        sha256: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CacheVenue {
        cache_base: String,
    }

    let Some((retry, receipts)) = manifest.setup_retry.as_ref().and_then(|retry| {
        retry.offline_cache_receipts.as_ref().map(|receipts| (retry, receipts))
    }) else {
        return Ok(());
    };
    let cache_digest = manifest.corrected_grant.input_digests.get(&retry.cache_inventory_input)
        .ok_or_else(|| refused("corrected cache inventory is missing"))?;
    let inventory_file = recovery_attestation::open_artifact(prepared_root, &retry.cache_inventory_input)?;
    let mut inventory_bytes = Vec::new();
    inventory_file.take(MAX_CACHE_INVENTORY_BYTES + 1).read_to_end(&mut inventory_bytes)?;
    if inventory_bytes.len() as u64 > MAX_CACHE_INVENTORY_BYTES
        || format!("{:x}", Sha256::digest(&inventory_bytes)) != cache_digest.as_str()
    {
        return Err(refused("corrected offline cache inventory bytes changed"));
    }
    let inventory: Inventory = serde_json::from_slice(&inventory_bytes)
        .map_err(|_| refused("invalid corrected offline cache inventory"))?;
    let native = inventory.native_source_artifacts;
    let macos = native.venues.get("macos").ok_or_else(|| refused("Mac cache base is missing"))?;
    let linux = native.venues.get("linux").ok_or_else(|| refused("Linux cache base is missing"))?;
    let macos_path = Path::new(&macos.cache_base);
    let linux_path = Path::new(&linux.cache_base);
    if native.files.is_empty()
        || native.files.len() > 32
        || native.venues.len() != 2
        || ![&macos.cache_base, &linux.cache_base].into_iter().all(|path| recovery_attestation::relative(path))
        || macos_path.starts_with(linux_path)
        || linux_path.starts_with(macos_path)
    {
        return Err(refused("corrected inventory needs bounded files and disjoint venue cache roots"));
    }
    let mut files = BTreeMap::new();
    for input in native.files {
        if !recovery_attestation::relative(&input.path)
            || !is_digest(&input.sha256)
            || files.insert(input.path, input.sha256).is_some()
        {
            return Err(refused("invalid pinned offline cache inventory file"));
        }
    }

    for (venue, anchor) in receipts.anchors() {
        let file = recovery_attestation::open_artifact(root, &anchor.path)?;
        let mut bytes = Vec::new();
        file.take(MAX_RECEIPT_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RECEIPT_BYTES || format!("{:x}", Sha256::digest(&bytes)) != anchor.sha256 {
            return Err(refused("offline cache receipt bytes changed or exceeded the limit"));
        }
        let receipt: CacheReceipt = serde_json::from_slice(&bytes)
            .map_err(|_| refused("invalid offline cache receipt"))?;
        let cache_base = &native.venues[venue].cache_base;
        let expected: BTreeMap<_, _> = files.iter().map(|(file, digest)| {
            (format!("{cache_base}/{file}"), digest.clone())
        }).collect();
        if receipt.kind != "kbd.offline-cache-receipt/v1"
            || receipt.venue != venue
            || receipt.status != "PASS"
            || receipt.original_grant_sha256 != manifest.original_grant_sha256
            || &receipt.cache_inventory_sha256 != cache_digest
            || receipt.input_digests != expected
        {
            return Err(refused("offline cache receipt does not match the venue, predecessor or corrected inventory"));
        }
        for (path, digest) in receipt.input_digests {
            recovery_attestation::verify_artifact(prepared_root, &path, &digest)?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn verify_offline_cache_receipts(manifest: &RecoveryManifest, _: &Path, _: &Path) -> Result<()> {
    if manifest.kind == OFFLINE_SETUP_RETRY_KIND {
        return Err(refused("anchored offline cache receipt reads unavailable on this host"));
    }
    Ok(())
}

#[cfg(unix)]
fn verify_compile_repair(
    manifest: &RecoveryManifest,
    root: &Path,
    prepared_root: &Path,
) -> Result<()> {
    use std::io::Read;
    let (Some(repair), Some(review)) = (&manifest.compile_repair, &manifest.owner_review) else {
        return Ok(());
    };
    let read_pinned = |base: &Path, name: &str, digest: &str| -> Result<Vec<u8>> {
        let file = recovery_attestation::open_artifact(base, name)?;
        let mut bytes = Vec::new();
        file.take(MAX_SOURCE_INVENTORY_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SOURCE_INVENTORY_BYTES
            || format!("{:x}", Sha256::digest(&bytes)) != digest
        {
            return Err(refused("compile repair evidence bytes changed or exceeded the limit"));
        }
        Ok(bytes)
    };
    let compiler_log = read_pinned(root, &repair.compiler_log.path, &repair.compiler_log.sha256)?;
    if !String::from_utf8_lossy(&compiler_log).lines().any(|line| line.starts_with("error: could not compile ")) {
        return Err(refused("compile repair log lacks a terminal Rust compiler failure"));
    }
    let patch = read_pinned(root, &repair.reviewed_patch.path, &repair.reviewed_patch.sha256)?;
    let patch = std::str::from_utf8(&patch).map_err(|_| refused("compile repair patch is not UTF-8"))?;
    if patch.lines().any(|line| {
        !line.starts_with([' ', '+', '-'])
            && !line.starts_with("@@ ")
            && line != r"\ No newline at end of file"
    }) {
        return Err(refused("compile repair patch contains unsupported metadata"));
    }
    for prefix in ["--- a/", "+++ b/"] {
        let mut paths = patch.lines().filter_map(|line| line.strip_prefix(prefix)).collect::<Vec<_>>();
        paths.sort_unstable();
        if !repair.source_changes.keys().map(String::as_str).eq(paths) {
            return Err(refused("compile repair patch scope differs from the named source files"));
        }
    }
    let change = &review.corrections[&repair.source_inventory_input];
    let read_inventory = |base: &Path, name: &str, digest: &str| -> Result<serde_json::Value> {
        let bytes = read_pinned(base, name, digest)?;
        serde_json::from_slice(&bytes).map_err(|_| refused("invalid compile repair source inventory"))
    };
    let mut expected = read_inventory(root, &repair.previous_inventory_path, &change.before_sha256)?;
    let updated = read_inventory(prepared_root, &repair.source_inventory_input, &change.after_sha256)?;
    let files = expected.get_mut("regular").and_then(serde_json::Value::as_object_mut)
        .ok_or_else(|| refused("prior compile repair inventory lacks regular files"))?;
    for (path, change) in &repair.source_changes {
        let entry = files.get_mut(path)
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| refused("compile repair source was not a pinned regular file"))?;
        if entry.get("sha256").and_then(serde_json::Value::as_str) != Some(change.before_sha256.as_str())
            || entry.get("execBits").and_then(serde_json::Value::as_u64) != Some(0)
        {
            return Err(refused("compile repair source preimage is not the recorded non-executable file"));
        }
        entry.insert("sha256".into(), serde_json::Value::String(change.after_sha256.clone()));
        use std::os::unix::fs::PermissionsExt;
        let file = recovery_attestation::open_artifact(prepared_root, path)?;
        if file.metadata()?.permissions().mode() & 0o111 != 0 {
            return Err(refused("compile repair source became executable"));
        }
        let mut hash = Sha256::new();
        let count = std::io::copy(&mut file.take(MAX_SOURCE_INVENTORY_BYTES + 1), &mut hash)?;
        if count == 0 || count > MAX_SOURCE_INVENTORY_BYTES
            || format!("{:x}", hash.finalize()) != change.after_sha256
        {
            return Err(refused("compile repair corrected source bytes changed or exceeded the limit"));
        }
    }
    if expected != updated {
        return Err(refused("compile repair inventory changes more than the reviewed source hashes"));
    }
    if let Some(inputs) = &repair.derived_inputs {
        let fixture_path = Path::new(&manifest.corrected_grant.prepared_root).join(&inputs.fixture.input);
        if !manifest.corrected_grant.steps.iter().all(|step| {
            step.env.values().any(|value| value == &inputs.fixture.input || Path::new(value) == fixture_path)
        }) {
            return Err(refused("compile repair fixture does not match the existing command envelope"));
        }
        let pair = |item: &DerivedInput| -> Result<(serde_json::Value, serde_json::Value)> {
            let digests = &review.corrections[&item.input];
            Ok((
                read_inventory(root, &item.previous_path, &digests.before_sha256)?,
                read_inventory(prepared_root, &item.input, &digests.after_sha256)?,
            ))
        };
        let (mut old_plan, new_plan) = pair(&inputs.plan)?;
        let (mut old_fixture, new_fixture) = pair(&inputs.fixture)?;
        if old_plan["sourceFiles"]["path"].as_str() != Some(repair.source_inventory_input.as_str())
            || old_plan["sourceFiles"]["sha256"].as_str() != Some(change.before_sha256.as_str())
            || old_plan["candidateSourceSha256"].as_str() != Some(change.before_sha256.as_str())
            || old_fixture["candidateSourceSha256"].as_str() != Some(change.before_sha256.as_str())
        {
            return Err(refused("compile repair prior setup does not identify the recorded source"));
        }
        let old_clock = old_fixture["packetStartedMonotonicNs"].as_str().and_then(|v| v.parse::<u64>().ok());
        let new_clock = new_fixture["packetStartedMonotonicNs"].as_str().and_then(|v| v.parse::<u64>().ok());
        if !old_clock.zip(new_clock).is_some_and(|(old, new)| new > old) {
            return Err(refused("compile repair fixture clock did not advance"));
        }
        let digest = serde_json::Value::String(change.after_sha256.clone());
        old_plan["sourceFiles"]["sha256"] = digest.clone();
        old_plan["candidateSourceSha256"] = digest.clone();
        old_fixture["candidateSourceSha256"] = digest;
        old_fixture["packetStartedMonotonicNs"] = new_fixture["packetStartedMonotonicNs"].clone();
        if old_plan != new_plan || old_fixture != new_fixture {
            return Err(refused("compile repair changed immutable plan or fixture fields"));
        }
    }
    Ok(())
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
    let (verifier, owner_policy) = match manifest.basis()? {
        AuthorityBasis::Independent(attestation, _) => {
            let verifier = recovery_attestation::verify(attestation, &authority, root, prepared_root)?;
            let witness = recovery_attestation::read_record(&verifier, &authority)?;
            let evidence = (&witness).into();
            validate_lineage(state, &manifest, &evidence)?;
            recovery_attestation::verify_artifacts(root, prepared_root, &evidence.artifacts)?;
            (Some(verifier), None)
        }
        AuthorityBasis::Owner(review) => {
            let policy = solo_recovery::read_policy(root, prepared_root)?;
            solo_recovery::validate_policy(&policy, &manifest, review)?;
            let evidence = review.into();
            validate_lineage(state, &manifest, &evidence)?;
            if let Some(resume) = &manifest.native_build_continuation {
                let scope = format!("integration:focused:{}:0", manifest.original_grant_sha256);
                let receipt = state.latest_gate_receipts.get(&scope)
                    .ok_or_else(|| refused("missing native build predecessor receipt"))?;
                resume.verify(&manifest, review, receipt, root, prepared_root)?;
            } else {
                recovery_attestation::verify_artifacts(root, prepared_root, &evidence.artifacts)?;
            }
            (None, Some(policy))
        }
    };
    focused_validation::verify_snapshot(&manifest.corrected_grant, snapshot)?;
    verify_candidate(&manifest)?;
    verify_offline_cache_receipts(&manifest, root, prepared_root)?;
    #[cfg(unix)]
    verify_compile_repair(&manifest, root, prepared_root)?;
    Ok(RecoveryRecord {
        authority,
        verifier,
        owner_policy,
    })
}

pub(crate) fn apply(state: &mut RuntimeState, record: &RecoveryRecord) -> Result<()> {
    let manifest = parse_manifest(&record.authority.manifest_raw)?;
    scope_authority::validate_detached_record(
        &record.authority,
        &manifest.corrected_grant.approver,
    )?;
    match (manifest.basis()?, &record.verifier, &record.owner_policy) {
        (AuthorityBasis::Independent(attestation, digest), Some(verifier), None) => {
            if attestation.manifest_raw != verifier.manifest_raw
                || attestation.signature != verifier.signature
                || digest != verifier.manifest_sha256
            {
                return Err(refused("recorded verifier differs from signed recovery authority"));
            }
            let witness = recovery_attestation::read_record(verifier, &record.authority)?;
            let evidence = (&witness).into();
            validate_lineage(state, &manifest, &evidence)?;
        }
        (AuthorityBasis::Owner(review), None, Some(policy)) => {
            solo_recovery::validate_policy(policy, &manifest, review)?;
            validate_lineage(state, &manifest, &review.into())?;
        }
        _ => return Err(refused("journaled authority does not match the signed recovery mode")),
    }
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
