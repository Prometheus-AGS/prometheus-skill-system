//! Two separately signed effects. A build receipt can authorize new binaries but never a scenario pass.
use super::{
    refused, CacheReceiptAnchor as Anchor, CaseLineage, FocusedGrant, FocusedGrantRecord, Retry, RuntimeState,
    AUTHORITY_READ_KIND,
};
use crate::{focused_validation::is_digest, recovery_attestation::relative, GateKind, GateOutcome, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[cfg(unix)]
mod files;
mod followup;
pub(super) const BUILD_KIND: &str = "kbd.focused-stream-refusal-build/v1";
pub(super) const STREAM_KIND: &str = "kbd.focused-stream-refusal-recovery/v1";
pub(super) const FOLLOWUP_BUILD_KIND: &str = "kbd.focused-stream-followup-build/v1";
pub(super) const FOLLOWUP_KIND: &str = "kbd.focused-stream-followup-recovery/v1";
const VENUES: [&str; 2] = ["linux", "macos"];

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    before_sha256: String,
    after_sha256: String,
    prior_commit: String,
    commit: String,
    tree: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StreamBuild {
    source: Source,
    source_review: Anchor,
    controller_review: Anchor,
    product_patch: Anchor,
    source_inventory: Anchor,
    controller: Anchor,
    config: Anchor,
    result_path: String,
    recipes: BTreeMap<String, Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    path: String,
    before_sha256: String,
    after_sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StreamRepair {
    source: Source,
    pub(super) build_grant_sha256: String,
    build_gate_id: String,
    build_receipt_sha256: String,
    build_evidence: Anchor,
    #[serde(default)]
    cases: Option<Edit>,
    #[serde(default)]
    store: Option<Edit>,
    /// A follow-up case lists its reviewed fixture edits instead of the fixed pair.
    #[serde(default)]
    edits: Option<Vec<Edit>>,
    plan_path: String,
    review: Anchor,
    patch: Anchor,
}

fn anchor_ok(a: &Anchor) -> bool {
    relative(&a.path) && is_digest(&a.sha256)
}
fn scoped_path(a: &Anchor, attempt: &Anchor) -> bool {
    anchor_ok(a) && Path::new(&a.path).parent() == Path::new(&attempt.path).parent()
}
fn disjoint(a: &str, b: &str) -> bool {
    !Path::new(a).starts_with(b) && !Path::new(b).starts_with(a)
}
fn oid(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl StreamBuild {
    pub(super) fn verify_recipes(&self, snapshot: &str) -> Result<()> {
        let snapshot: serde_json::Value = serde_json::from_str(snapshot)?;
        let commands = snapshot["boundaryPacket"]["commands"]
            .as_array()
            .ok_or_else(|| refused("missing native build definitions"))?;
        for (venue, id) in [("linux", "build-server-full"), ("macos", "macos-build-server-full")] {
            let mut matching = commands.iter().filter(|c| c["id"] == id && c["kind"] == "build");
            let row = matching.next().ok_or_else(|| refused("missing parent native build"))?;
            if matching.next().is_some()
                || row["argv"] != serde_json::json!(self.recipes[venue])
                || row.get("cwd").is_some_and(|cwd| cwd != ".")
            {
                return Err(refused("a native build recipe differs from its existing contract"));
            }
        }
        Ok(())
    }
}

impl Retry {
    pub(super) fn is_stream(&self) -> bool {
        matches!(self.kind.as_str(), BUILD_KIND | STREAM_KIND | FOLLOWUP_BUILD_KIND | FOLLOWUP_KIND)
    }

    pub(super) fn is_followup(&self) -> bool {
        matches!(self.kind.as_str(), FOLLOWUP_BUILD_KIND | FOLLOWUP_KIND)
    }

    /// The tree a build's reviewed product patch is diffed against.
    #[cfg(unix)]
    pub(super) fn source_base(&self, state: &RuntimeState, source: &Source) -> Result<String> {
        if !self.is_followup() {
            return Ok(source.prior_commit.clone());
        }
        let bad = || refused("follow-up build has no failed stream case to continue");
        let failed = state.focused_validation_grants.get(&self.original_grant_sha256).ok_or_else(bad)?;
        let parent = super::parse(&failed.authority.manifest_raw)?.ok_or_else(bad)?;
        Ok(followup::previous_source(&parent)?.tree.clone())
    }

    pub(super) fn validate_stream_shape(&self) -> Result<()> {
        let grant = &self.corrected_grant;
        let bad = || refused("invalid signed stream prerequisite or evidence identity");
        if !self.root_grant_sha256.as_deref().is_some_and(is_digest)
            || !self.observation.as_ref().is_some_and(|a| {
                scoped_path(a, &self.predecessor_attempt)
                    && Path::new(&a.path).file_name().is_some_and(|n| n == "observation.json")
            })
        {
            return Err(bad());
        }
        let source = if let Some(b) = &self.stream_build {
            if ![&b.config, &b.controller, &b.source_inventory]
                .into_iter()
                .all(|a| anchor_ok(a) && grant.input_digests.get(&a.path) == Some(&a.sha256))
                || b.source_inventory.sha256 != b.source.after_sha256
                || ![&b.source_review, &b.product_patch, &b.controller_review]
                    .into_iter()
                    .all(|a| scoped_path(a, &self.predecessor_attempt))
                || !relative(&b.result_path)
                || grant.input_digests.contains_key(&b.result_path)
                || b.recipes.len() != 2
                || VENUES.iter().any(|v| b.recipes.get(*v).is_none_or(Vec::is_empty))
                || grant.steps.len() != 1
            {
                return Err(bad());
            }
            &b.source
        } else {
            let s = self.stream_repair.as_ref().ok_or_else(bad)?;
            if ![&s.build_grant_sha256, &s.build_gate_id, &s.build_receipt_sha256]
                .into_iter()
                .all(|d| is_digest(d))
                || !anchor_ok(&s.build_evidence)
                || !relative(&s.plan_path)
                || self.reader.is_none()
                || match (&s.cases, &s.store, &s.edits) {
                    (Some(_), Some(_), None) => self.is_followup(),
                    (None, None, Some(edits)) => {
                        !self.is_followup() || edits.is_empty() || edits.len() > followup::MAX_EDITS
                    }
                    _ => true,
                }
                || ![&s.review, &s.patch]
                    .into_iter()
                    .all(|a| scoped_path(a, &self.predecessor_attempt))
            {
                return Err(bad());
            }
            &s.source
        };
        if source.before_sha256 == source.after_sha256
            || !is_digest(&source.before_sha256)
            || !is_digest(&source.after_sha256)
            || !oid(&source.prior_commit)
            || !oid(&source.commit)
            || !oid(&source.tree)
            || (source.prior_commit == source.commit) == self.is_followup()
            || self.failure_line.as_deref().is_some_and(|line| !followup::valid_failure_line(line))
        {
            return Err(bad());
        }
        Ok(())
    }

    fn build_grant<'a>(
        &self,
        state: &'a RuntimeState,
        s: &StreamRepair,
    ) -> Result<(&'a FocusedGrantRecord, StreamBuild)> {
        let bad = || refused("new runtime binaries require the exact preceding successful signed build");
        let record = state
            .focused_validation_grants
            .get(&s.build_grant_sha256)
            .ok_or_else(bad)?;
        let retry = super::parse(&record.authority.manifest_raw)?.ok_or_else(bad)?;
        let build_kind = if self.is_followup() { FOLLOWUP_BUILD_KIND } else { BUILD_KIND };
        if retry.kind != build_kind
            || retry.failure_line != self.failure_line
            || record.authority.manifest_sha256 != s.build_grant_sha256
            || record.recovered_from.as_ref() != Some(&self.original_grant_sha256)
            || retry.original_grant_sha256 != self.original_grant_sha256
            || retry.corrected_grant != record.manifest
            || retry.observation != self.observation
            || retry.predecessor_attempt != self.predecessor_attempt
            || retry.settlement != self.settlement
            || retry.root_grant_sha256 != self.root_grant_sha256
            || retry.failed_gate_id != self.failed_gate_id
            || retry.failed_receipt_sha256 != self.failed_receipt_sha256
            || retry.fixture_env != self.fixture_env
            || retry.binding_revision != self.binding_revision
            || retry.membership_sha256 != self.membership_sha256
            || record.starts.len() != 1
            || record.starts.get(&0) != Some(&s.build_gate_id)
            || !disjoint(&record.manifest.prepared_root, &self.corrected_grant.prepared_root)
        {
            return Err(bad());
        }
        let scope = format!("focused:{}:0", s.build_grant_sha256);
        let receipt = state
            .latest_gate_receipts
            .get(&format!("integration:{scope}"))
            .ok_or_else(bad)?;
        if receipt.gate_id != s.build_gate_id
            || receipt.phase_id.as_ref() != Some(&self.corrected_grant.phase_id)
            || receipt.kind != GateKind::Integration
            || receipt.scope != scope
            || receipt.outcome != GateOutcome::Passed
            || receipt.exit_code != Some(0)
            || state.active_gates.contains_key(&s.build_gate_id)
            || state.focused_gate_workers.contains_key(&s.build_gate_id)
            || super::super::receipt_digest(receipt)? != s.build_receipt_sha256
        {
            return Err(bad());
        }
        let build = retry.stream_build.ok_or_else(bad)?;
        if build.source != s.source || build.result_path != s.build_evidence.path {
            return Err(bad());
        }
        Ok((record, build))
    }

    pub(super) fn stream_predecessor<'a>(
        &self,
        state: &'a RuntimeState,
        lineage: &CaseLineage<'_>,
    ) -> Result<&'a FocusedGrantRecord> {
        let bad =
            || refused("stream recovery must follow the exact failed authority-read leaf and preserve its frozen case");
        let old = state
            .focused_validation_grants
            .get(&self.original_grant_sha256)
            .ok_or_else(bad)?;
        let parent = super::parse(&old.authority.manifest_raw)?.ok_or_else(bad)?;
        let parent_kind = if self.is_followup() {
            matches!(parent.kind.as_str(), STREAM_KIND | FOLLOWUP_KIND)
        } else {
            parent.kind == AUTHORITY_READ_KIND
        };
        if !parent_kind
            || parent.corrected_grant != old.manifest
            || parent.fixture_env != self.fixture_env
            || parent.root_grant_sha256 != self.root_grant_sha256
            || old.authority.manifest_sha256 != self.original_grant_sha256
        {
            return Err(bad());
        }
        self.validate_ledger_path(state, &old.manifest)?;
        let mut expected = old.manifest.clone();
        let grant = &self.corrected_grant;
        expected.prepared_root.clone_from(&grant.prepared_root);
        expected.nonce.clone_from(&grant.nonce);
        if !disjoint(&old.manifest.prepared_root, &grant.prepared_root) {
            return Err(bad());
        }
        let (origin, mut extras) = if self.is_followup() {
            followup::chain(state, old, &grant.prepared_root)?
        } else {
            (old, Vec::new())
        };
        if let Some(b) = &self.stream_build {
            if self.is_followup() && !followup::continues(followup::previous_source(&parent)?, &b.source) {
                return Err(bad());
            }
            let original = &old.manifest.steps[0];
            let step = &grant.steps[0];
            if step.command_ref != "build-server-full"
                || step.cwd != "."
                || step.executable_path != original.executable_path
                || step.executable_sha256 != original.executable_sha256
                || step.argv != [original.argv[0].clone(), b.controller.path.clone()]
                || !b.controller.path.ends_with(".mjs")
                || !b.config.path.ends_with(".json")
                || step.env.iter().any(|(k, v)| match k.as_str() {
                    "PATH" | "UAR_B4_FOCUSED_KNOWLEDGE_PROJECT" => original.env.get(k) != Some(v),
                    "UAR_STREAM_BUILD_CONFIG" => v != &b.config.path,
                    _ => true,
                })
            {
                return Err(bad());
            }
            expected.steps.clone_from(&grant.steps);
            expected.input_digests.clone_from(&grant.input_digests);
        } else {
            let s = self.stream_repair.as_ref().ok_or_else(bad)?;
            let (b, _) = self.build_grant(state, s)?;
            if self.is_followup() && !followup::continues(followup::previous_source(&parent)?, &s.source) {
                return Err(bad());
            }
            extras.push(b.authority.manifest_sha256.as_str());
            let reader = self.reader.as_ref().ok_or_else(bad)?;
            if !parent.reader.as_ref().is_some_and(|p| {
                p.path == reader.path
                    && p.after_sha256 == reader.before_sha256
                    && p.qualified_cli_sha256 == reader.previous_cli_sha256
            }) {
                return Err(bad());
            }
            let fixture = expected.steps[0].env.get(&self.fixture_env).ok_or_else(bad)?;
            let dirs = Path::new(&reader.path).parent();
            let oracle = followup::oracle_dirs(&expected.steps);
            let mut names = BTreeSet::new();
            let listed = s.edits.iter().flatten().chain(s.cases.iter()).chain(s.store.iter());
            let edits = listed.map(|e| (&e.path, &e.before_sha256, &e.after_sha256));
            for (path, before, after) in edits.chain([(&reader.path, &reader.before_sha256, &reader.after_sha256)]) {
                // The original pair must sit beside the reader. Follow-up edits
                // may also sit outside the scenario oracle's tree, never in it.
                let beside = Path::new(path).parent() == dirs;
                if !names.insert(path)
                    || !relative(path)
                    || !path.ends_with(".mjs")
                    || (s.edits.is_none() && !beside)
                    || (s.edits.is_some() && !beside && followup::in_oracle(path, &oracle, &expected.steps))
                    || expected.input_digests.get(path) != Some(before)
                    || !is_digest(after)
                    || before == after
                {
                    return Err(bad());
                }
                expected.input_digests.insert(path.clone(), after.clone());
            }
            for path in [
                fixture.as_str(),
                &s.plan_path,
                "artifacts/linux/uar",
                "artifacts/macos/uar",
            ] {
                let before = expected.input_digests.get_mut(path).ok_or_else(bad)?;
                let after = grant
                    .input_digests
                    .get(path)
                    .filter(|after| is_digest(after) && *after != before)
                    .ok_or_else(bad)?;
                before.clone_from(after);
            }
        }
        if &expected != grant {
            return Err(bad());
        }
        self.walk_ancestry(state, origin, lineage, &extras)
    }
}
