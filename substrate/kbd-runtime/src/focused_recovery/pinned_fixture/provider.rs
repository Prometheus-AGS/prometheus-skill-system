//! A reviewed private-provider setup correction after a settled text-fixture case.
//! The signed review describes the patch; original source, attempts and gate
//! receipts establish its preimage and the still-unspent control.
use super::{refused, CacheReceiptAnchor, CaseLineage, FocusedGrantRecord, Result, Retry, RuntimeState, TEXT_FIXTURE_KIND};
use crate::focused_validation::is_digest;
use crate::recovery_attestation::relative;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) const PROVIDER_KIND: &str = "kbd.focused-provider-fixture-recovery/v1";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Edit {
    pub(super) path: String,
    pub(super) before_sha256: String,
    pub(super) after_sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ProviderSetup {
    provider_id: String,
    model_id: String,
    verification: Edit,
    peer: Edit,
    error_capture: Edit,
    review: CacheReceiptAnchor,
    patch: CacheReceiptAnchor,
}

impl ProviderSetup {
    pub(super) fn edits(&self) -> impl Iterator<Item = &Edit> {
        [&self.verification, &self.peer, &self.error_capture].into_iter()
    }

    pub(super) fn validate(&self, retry: &Retry) -> Result<()> {
        let directory = Path::new(&retry.predecessor_attempt.path).parent();
        let anchors = [&self.review, &self.patch, &retry.settlement, &retry.predecessor_attempt];
        let provider = self.provider_id.as_str();
        if provider.is_empty() || provider.len() > 128 || matches!(provider, "." | "..")
            || !provider.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || self.model_id.is_empty() || self.model_id.len() > 256
            || !self.model_id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
            || self.edits().map(|s| &s.path).collect::<BTreeSet<_>>().len() != 3
            || self.edits().any(|s| retry.reader.as_ref().is_some_and(|reader| reader.path == s.path))
            || anchors.iter().any(|a| !relative(&a.path) || !is_digest(&a.sha256)
                || Path::new(&a.path).parent() != directory)
            || anchors.iter().map(|a| &a.path).collect::<BTreeSet<_>>().len() != anchors.len()
        {
            return Err(refused("provider setup needs distinct reviewed inputs and retained evidence for this attempt"));
        }
        Ok(())
    }

    fn text_parent(&self, retry: &Retry, state: &RuntimeState) -> Result<Retry> {
        let leaf = state.focused_validation_grants.get(&retry.original_grant_sha256)
            .ok_or_else(|| refused("missing spent provider fixture grant"))?;
        let text = super::parse(&leaf.authority.manifest_raw)?
            .filter(|p| p.kind == TEXT_FIXTURE_KIND)
            .ok_or_else(|| refused("provider setup requires the physically failed text-fixture continuation"))?;
        let root_id = retry.root_grant_sha256.as_deref()
            .ok_or_else(|| refused("missing original fixture grant"))?;
        let diagnostic = state.focused_validation_grants.get(&text.original_grant_sha256)
            .ok_or_else(|| refused("missing diagnostic fixture grant"))?;
        if leaf.authority.manifest_sha256 != retry.original_grant_sha256
            || leaf.recovered_from.as_ref() != Some(&text.original_grant_sha256)
            || text.corrected_grant != leaf.manifest || text.root_grant_sha256.as_deref() != Some(root_id)
            || text.binding_revision != retry.binding_revision || text.membership_sha256 != retry.membership_sha256
            || text.fixture_env != retry.fixture_env || self.error_capture.path != text.diagnostic()?.path
            || self.error_capture.before_sha256 != text.diagnostic()?.after_sha256
        {
            return Err(refused("provider setup does not descend from the signed text fixture"));
        }
        text.parent_diagnostic(state, diagnostic, root_id)?;
        let new = Path::new(&retry.corrected_grant.prepared_root);
        for ancestor in [root_id, text.original_grant_sha256.as_str(), retry.original_grant_sha256.as_str()] {
            let old = Path::new(&state.focused_validation_grants[ancestor].manifest.prepared_root);
            if new.starts_with(old) || old.starts_with(new) {
                return Err(refused("provider setup requires a fresh root disjoint from all retained attempts"));
            }
        }
        if let Some(reader) = &retry.reader {
            if !text.reader.as_ref().is_some_and(|prior| prior.path == reader.path
                && prior.after_sha256 == reader.before_sha256 && prior.qualified_cli_sha256 == reader.previous_cli_sha256) {
                return Err(refused("provider setup must rotate only the current signed reader"));
            }
        }
        Ok(text)
    }

    pub(super) fn predecessor<'a>(&self, retry: &Retry, state: &'a RuntimeState, lineage: &CaseLineage<'_>) -> Result<&'a FocusedGrantRecord> {
        let text = self.text_parent(retry, state)?;
        lineage.settled_leaf(state, &[&text.original_grant_sha256, retry.root_grant_sha256.as_deref().unwrap_or_default()])
    }

    #[cfg(unix)]
    pub(super) fn verify(&self, retry: &Retry, project: &Path, state: &RuntimeState, old: &Path, new: &Path, failure: &str) -> Result<()> {
        use super::super::{case_setup::read_pinned, patch_provenance::ReviewedPatch};
        use crate::recovery_attestation::CorrectedDigest;
        use serde_json::json;
        use std::collections::BTreeMap;

        if !failure.lines().any(|line| {
            let message = line.strip_prefix("B4 native graph worker failed: ").or_else(|| line.strip_prefix("Error: ")).unwrap_or(line);
            message == "Knowledge fixture POST /v1/chat/completions returned 422"
        }) {
            return Err(refused("the failed case did not capture the provider admission HTTP 422"));
        }
        let text = self.text_parent(retry, state)?;
        let diagnostic = &state.focused_validation_grants[&text.original_grant_sha256];
        text.validate_ledger_path(state, &diagnostic.manifest)?;
        let text_failure = text.verify_attempt_and_settlement(project, None)?;
        let assertion = text.verify_original_evidence(project, state)?;
        super::source::verify_text_setup(text.diagnostic()?, Path::new(&diagnostic.manifest.prepared_root),
            old, text.diagnosed_fixture_id.as_deref().ok_or_else(|| refused("missing diagnosed fixture"))?,
            &text_failure, &assertion)?;
        if retry.reader.is_none() {
            if let Some(prior) = &text.reader {
                super::source::verify_running_reader(prior)?;
            }
        }

        let review = super::super::case_setup::read_json(project, &self.review.path, &self.review.sha256)?;
        let observation_digest = review["observationSha256"].as_str().filter(|s| is_digest(s))
            .ok_or_else(|| refused("provider review must carry the predecessor observation"))?;
        let changes: BTreeMap<_, _> = self.edits().map(|e| (e.path.as_str(), CorrectedDigest {
            before_sha256: e.before_sha256.clone(), after_sha256: e.after_sha256.clone(),
        })).collect();
        if review != json!({"kind":"kbd.provider-fixture-review/v1", "originalGrantSha256":retry.original_grant_sha256,
            "failedGateId":retry.failed_gate_id, "providerId":self.provider_id, "modelId":self.model_id, "outcome":"approved",
            "patchSha256":self.patch.sha256, "observationSha256":observation_digest, "changes":changes})
        {
            return Err(refused("provider review does not approve the exact failed grant, patch and three helper edits"));
        }
        let observation = Path::new(&retry.predecessor_attempt.path).with_file_name("observation.json");
        let observation = super::super::case_setup::read_json(project,
            observation.to_str().ok_or_else(|| refused("invalid predecessor observation path"))?, observation_digest)?;
        let attempt = super::super::case_setup::read_json(project, &retry.predecessor_attempt.path, &retry.predecessor_attempt.sha256)?;
        let case = &attempt["commands"][0];
        let captures = [&case["stdout"], &case["stderr"]];
        let outputs = observation["evidenceFiles"].as_array().map(Vec::as_slice).unwrap_or_default();
        if observation["schema"] != "kbd.item-observation/v1" || observation["attemptId"] != retry.original_grant_sha256
            || observation["entry"]["id"] != retry.corrected_grant.scenario_id || observation["entry"]["status"] != "BLOCKED"
            || outputs.len() != captures.len()
            || !captures.iter().all(|c| outputs.iter().any(|f| c["path"] == f["path"] && c["sha256"] == f["sha256"]))
        {
            return Err(refused("carried observation must identify this blocked attempt and its exact output"));
        }
        let sources = observation["sourceDigests"].as_object().filter(|m| !m.is_empty())
            .ok_or_else(|| refused("carried observation needs its original source evidence"))?;
        for (path, digest) in sources {
            let digest = digest.as_str().filter(|s| is_digest(s)).ok_or_else(|| refused("invalid carried source digest"))?;
            if !relative(path) { return Err(refused("invalid carried source path")); }
            crate::recovery_attestation::verify_artifact(project, path, digest)?;
        }
        let bytes = read_pinned(project, &self.patch.path, &self.patch.sha256)?;
        let patch = std::str::from_utf8(&bytes).map_err(|_| refused("provider patch must be UTF-8"))?;
        let patch = ReviewedPatch::parse(patch, changes.keys().copied())?;
        let template = include_str!("provider_setup.patch").replace("@PROVIDER@", &self.provider_id).replace("@MODEL@", &self.model_id);
        let approved = ReviewedPatch::parse(&template, ["error-capture", "peer", "verification"].into_iter())?;
        for (role, edit) in [("verification", &self.verification), ("peer", &self.peer), ("error-capture", &self.error_capture)] {
            let before = read_pinned(old, &edit.path, &edit.before_sha256)?;
            let after = read_pinned(new, &edit.path, &edit.after_sha256)?;
            if role == "verification" {
                let source = std::str::from_utf8(&before).map_err(|_| refused("invalid provider venue source"))?;
                let mut configs = source.lines().map(str::trim)
                    .filter_map(|line| line.strip_prefix("const config = ownedProviderConfig(peer.baseUrl, { "));
                let route = format!("provider: '{}', model: '{}', contextWindow: ", self.provider_id, self.model_id);
                if !configs.next().and_then(|args| args.strip_prefix(&route))
                    .and_then(|args| args.strip_suffix(" });"))
                    .is_some_and(|capacity| capacity.parse::<u32>().is_ok_and(|n| n > 0))
                    || configs.next().is_some() {
                    return Err(refused("verification must use the exact private provider and model configured by the predecessor"));
                }
            }
            patch.verify_preimage(&edit.path, &after, &edit.before_sha256)?;
            approved.verify_at_anchors(role, &before, &after)?;
        }
        Ok(())
    }
}
