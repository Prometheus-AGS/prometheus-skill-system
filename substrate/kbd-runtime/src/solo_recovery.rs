//! Explicit owner-reviewed authority for one settled, repeatable local prerequisite.
use crate::focused_recovery::RecoveryManifest;
use crate::recovery_attestation::{self, ArtifactAnchors, CorrectedDigest};
use crate::{scope_authority, Result, RuntimeError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) const KIND: &str = "kbd.focused-owner-recovery/v1";
const POLICY_KIND: &str = "kbd.solo-recovery-policy/v1";
const POLICY_FILE: &str = "kbd-solo-recovery-policy.json";
const MAX_POLICY_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OwnerReview {
    pub(crate) policy_sha256: String,
    pub(crate) terminal_receipt_sha256: String,
    pub(crate) trace_path: String,
    pub(crate) trace_sha256: String,
    pub(crate) trace_provenance: String,
    pub(crate) controller_path: String,
    pub(crate) controller_sha256: String,
    pub(crate) controller_input: String,
    pub(crate) controller_input_sha256: String,
    pub(crate) review_path: String,
    pub(crate) review_sha256: String,
    pub(crate) failure_point: String,
    pub(crate) local_effects: String,
    pub(crate) effect_class: String,
    pub(crate) historical_effects_unverified: bool,
    pub(crate) corrections: BTreeMap<String, CorrectedDigest>,
}

impl OwnerReview {
    pub(crate) fn artifacts(&self) -> ArtifactAnchors<'_> {
        ArtifactAnchors {
            trace: (&self.trace_path, &self.trace_sha256),
            review: (&self.review_path, &self.review_sha256),
            controller: (&self.controller_path, &self.controller_sha256),
        }
    }

    pub(crate) fn validate(&self, allowed_code_inputs: &[&str]) -> Result<()> {
        use recovery_attestation::{description, is_digest, relative};

        if ![
            &self.policy_sha256,
            &self.terminal_receipt_sha256,
            &self.trace_sha256,
            &self.controller_sha256,
            &self.controller_input_sha256,
            &self.review_sha256,
        ]
        .into_iter()
        .all(|digest| is_digest(digest))
            || ![
                &self.trace_path,
                &self.controller_path,
                &self.controller_input,
                &self.review_path,
            ]
            .into_iter()
            .all(|path| relative(path))
            || self.trace_path == self.review_path
            || self.trace_sha256 == self.review_sha256
        {
            return Err(refused("invalid reviewed evidence anchors"));
        }
        if self.effect_class != "repeatable-private-local"
            || !self.historical_effects_unverified
            || ![
                &self.trace_provenance,
                &self.failure_point,
                &self.local_effects,
            ]
            .into_iter()
            .all(|description_text| description(description_text))
        {
            return Err(refused(
                "the operator must accept the reviewed local repeat and historical uncertainty",
            ));
        }
        if self.corrections.is_empty()
            || self.corrections.iter().any(|(path, change)| {
                !relative(path)
                    || (!allowed_code_inputs.contains(&path.as_str())
                        && !matches!(
                            Path::new(path).extension().and_then(|ext| ext.to_str()),
                            Some("json" | "sha256")
                        ))
                    || !is_digest(&change.before_sha256)
                    || !is_digest(&change.after_sha256)
                    || change.before_sha256 == change.after_sha256
            })
        {
            return Err(refused("corrections must identify changed JSON or checksum setup data"));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerPolicy {
    kind: String,
    project_id: String,
    operator: String,
    original_grant_sha256: String,
    failed_gate_id: String,
    allowed_input_paths: Vec<String>,
    #[serde(default)]
    native_build_approval: Option<serde_json::Value>,
    #[serde(default)]
    case_setup_approval: Option<serde_json::Value>,
}

fn refused(message: &str) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("solo focused recovery: {message}"))
}

pub(crate) fn validate_policy(
    raw: &str,
    manifest: &RecoveryManifest,
    review: &OwnerReview,
) -> Result<()> {
    if raw.len() > MAX_POLICY_BYTES
        || format!("{:x}", Sha256::digest(raw.as_bytes())) != review.policy_sha256
    {
        return Err(refused("owner policy bytes differ from the signed review"));
    }
    let policy: OwnerPolicy = serde_json::from_value(scope_authority::parse_canonical_payload(
        raw.strip_suffix('\n').unwrap_or(raw),
    )?)
    .map_err(|_| refused("invalid owner policy shape"))?;
    let allowed: BTreeSet<&str> = policy.allowed_input_paths.iter().map(String::as_str).collect();
    let corrected: BTreeSet<&str> = review.corrections.keys().map(String::as_str).collect();
    if policy.kind != POLICY_KIND
        || policy.project_id != manifest.corrected_grant.project_id
        || policy.operator != manifest.corrected_grant.approver
        || policy.original_grant_sha256 != manifest.original_grant_sha256
        || policy.failed_gate_id != manifest.failed_gate_id
        || allowed.len() != policy.allowed_input_paths.len()
        || allowed != corrected
        || policy.native_build_approval != manifest.native_build_approval(review)
        || policy.case_setup_approval != manifest.case_setup_approval(review)
    {
        return Err(refused("owner policy does not match this grant, gate or exact correction set"));
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn read_policy(project_root: &Path, prepared_root: &Path) -> Result<String> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;

    let path = scope_authority::allowed_signers_path()?.with_file_name(POLICY_FILE);
    let parent = path
        .parent()
        .and_then(|value| value.strip_prefix("/").ok())
        .ok_or_else(|| refused("owner policy requires an absolute operator configuration path"))?;
    let canonical = path
        .canonicalize()
        .map_err(|_| refused("owner recovery opt-in policy is unavailable"))?;
    if canonical != path
        || canonical.starts_with(project_root.canonicalize()?)
        || canonical.starts_with(prepared_root.canonicalize()?)
    {
        return Err(refused("owner policy must be a direct path outside both execution roots"));
    }
    let dir = crate::ProjectionDirectory::open(Path::new("/"))?.directory(parent, false)?;
    let file = dir
        .file(
            path.file_name()
                .ok_or_else(|| refused("missing owner policy name"))?,
            false,
        )?
        .ok_or_else(|| refused("owner recovery opt-in policy is missing"))?;
    let metadata = file.metadata()?;
    if metadata.nlink() != 1
        || metadata.mode() & 0o022 != 0
        || metadata.uid() != std::fs::metadata(scope_authority::allowed_signers_path()?)?.uid()
    {
        return Err(refused(
            "owner policy must be privately writable, singly linked and owned by the operator trust owner",
        ));
    }
    let mut raw = String::new();
    file.take((MAX_POLICY_BYTES + 1) as u64)
        .read_to_string(&mut raw)?;
    if raw.is_empty() || raw.len() > MAX_POLICY_BYTES {
        return Err(refused("empty or oversized owner policy"));
    }
    Ok(raw)
}

#[cfg(not(unix))]
pub(crate) fn read_policy(_: &Path, _: &Path) -> Result<String> {
    Err(refused("anchored owner policy is unavailable on this host"))
}
