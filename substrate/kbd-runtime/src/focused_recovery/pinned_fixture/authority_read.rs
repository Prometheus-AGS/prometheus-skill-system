//! Resume only a settled launcher that failed to read its own canonical authority.
//! A consumed gate start is retained even when its behavior worker never started.
use super::{refused, CacheReceiptAnchor, CaseLineage, FocusedGrantRecord, Reader, Retry, RuntimeState, PROVIDER_KIND};
use crate::{focused_validation::is_digest, recovery_attestation::relative, Result};
use std::collections::BTreeSet;
use std::path::Path;

pub(super) const AUTHORITY_READ_KIND: &str = "kbd.focused-authority-read-recovery/v1";

impl Retry {
    fn read_fields(&self) -> Result<(&Reader, &CacheReceiptAnchor, &CacheReceiptAnchor)> {
        self.reader.as_ref().zip(self.authority_readback.as_ref()).zip(self.observation.as_ref())
            .map(|((reader, diagnostic), observation)| (reader, diagnostic, observation))
            .ok_or_else(|| refused("authority-read retry requires the reader, reproduction and recorded blocked observation"))
    }

    pub(super) fn validate_read_fields(&self) -> Result<()> {
        let (_, diagnostic, observation) = self.read_fields()?;
        let directory = Path::new(&self.predecessor_attempt.path).parent();
        if !self.root_grant_sha256.as_deref().is_some_and(is_digest)
            || [diagnostic, observation].iter().any(|a| !relative(&a.path) || !is_digest(&a.sha256)
                || Path::new(&a.path).parent() != directory)
            || Path::new(&self.predecessor_attempt.path).with_file_name("observation.json") != Path::new(&observation.path)
            || [&self.predecessor_attempt, &self.settlement, diagnostic, observation]
                .iter().map(|a| &a.path).collect::<BTreeSet<_>>().len() != 4
        {
            return Err(refused("authority-read evidence must bind distinct artifacts in the spent attempt"));
        }
        Ok(())
    }

    fn provider_parent<'a>(&self, state: &'a RuntimeState) -> Result<(&'a FocusedGrantRecord, Retry)> {
        let leaf = state.focused_validation_grants.get(&self.original_grant_sha256)
            .ok_or_else(|| refused("missing failed authority-read grant"))?;
        let provider = super::parse(&leaf.authority.manifest_raw)?
            .filter(|p| p.kind == PROVIDER_KIND)
            .ok_or_else(|| refused("authority-read recovery needs the signed provider fixture predecessor"))?;
        let reader = self.read_fields()?.0;
        if leaf.authority.manifest_sha256 != self.original_grant_sha256 || provider.corrected_grant != leaf.manifest
            || provider.root_grant_sha256 != self.root_grant_sha256 || provider.fixture_env != self.fixture_env
            || !provider.reader.as_ref().is_some_and(|old| old.path == reader.path
                && old.after_sha256 == reader.before_sha256 && old.qualified_cli_sha256 == reader.previous_cli_sha256)
        {
            return Err(refused("authority-read retry must replace the exact qualified reader of its signed predecessor"));
        }
        Ok((leaf, provider))
    }

    pub(super) fn read_predecessor<'a>(&self, state: &'a RuntimeState, lineage: &CaseLineage<'_>) -> Result<&'a FocusedGrantRecord> {
        let (record, _) = self.provider_parent(state)?;
        self.walk_ancestry(state, record, lineage, &[])
    }

    pub(super) fn walk_ancestry<'a>(&self, state: &'a RuntimeState, mut record: &'a FocusedGrantRecord, lineage: &CaseLineage<'_>,
        extras: &[&'a str]) -> Result<&'a FocusedGrantRecord> {
        let mut ancestors = BTreeSet::new();
        let new = Path::new(&self.corrected_grant.prepared_root);
        while let Some(id) = record.recovered_from.as_deref() {
            let repair = super::parse(&record.authority.manifest_raw)?
                .ok_or_else(|| refused("unrecognised prior fixture recovery"))?;
            let parent = state.focused_validation_grants.get(id).ok_or_else(|| refused("missing prior fixture grant"))?;
            if !ancestors.insert(id) || repair.original_grant_sha256 != id || repair.corrected_grant != record.manifest
                || repair.binding_revision != self.binding_revision || repair.membership_sha256 != self.membership_sha256
                || parent.authority.manifest_sha256 != id || parent.starts.len() != 1
                || parent.starts.get(&0) != Some(&repair.failed_gate_id)
                || new.starts_with(&parent.manifest.prepared_root) || Path::new(&parent.manifest.prepared_root).starts_with(new)
            {
                return Err(refused("authority-read ancestry is spent, incomplete or shares the new prepared root"));
            }
            super::super::partial_case::verify_failed_case(state, &parent.manifest, id,
                &repair.failed_gate_id, &repair.failed_receipt_sha256)?;
            record = parent;
        }
        if self.root_grant_sha256.as_ref() != Some(&record.authority.manifest_sha256) {
            return Err(refused("authority-read lineage does not end at the original signed grant"));
        }
        ancestors.extend(extras.iter().copied());
        lineage.settled_leaf(state, &ancestors.into_iter().collect::<Vec<_>>())
    }

    #[cfg(unix)]
    pub(super) fn verify_authority_read(&self, project: &Path, state: &RuntimeState,
        old: &Path, new: &Path, failure: &str,
    ) -> Result<()> {
        use serde_json::Value;
        use super::super::case_setup::read_json;
        let (reader, diagnosis, observation) = self.read_fields()?;
        let step = &self.corrected_grant.steps[0];
        let selection = step.env.get("UAR_B4_SELECTION_ID").unwrap_or(&step.command_ref);
        let guard = failure.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|value| value["kind"] == "uar.b4-guarded-command/v1").collect::<Vec<_>>();
        let [guard] = guard.as_slice() else { return Err(refused("need one canonical guarded launcher refusal")); };
        if guard["disposition"] != "BLOCKED" || guard["cucumberStarts"].as_u64() != Some(0)
            || guard["reason"] != "Cannot verify canonical knowledge execution authority"
            || selection.is_empty() || guard["commandId"].as_str() != Some(selection.as_str())
        {
            return Err(refused("authority-read retry requires its exact failed launcher and zero behavior starts"));
        }
        let carried = self.verify_observation(project, &observation.sha256)?;
        if carried["sourceDigests"].get(&diagnosis.path).and_then(Value::as_str) != Some(diagnosis.sha256.as_str()) {
            return Err(refused("blocked observation did not retain the exact authority-read diagnosis"));
        }
        self.verify_terminal_witness(project, &carried, guard)?;
        let proof = read_json(project, &diagnosis.path, &diagnosis.sha256)?;
        let limited = &proof["reader"];
        let complete = &proof["completeRead"];
        let timeout = limited["code"] == "ETIMEDOUT" && limited["signal"] == "SIGTERM"
            && limited["bytes"].as_u64() == Some(0) && limited["elapsedMs"].as_u64().is_some_and(|n| n >= 60_000);
        let capacity = limited["code"] == "ENOBUFS" && limited["bytes"].as_u64().is_some_and(|n| n >= 32 * 1024 * 1024);
        if limited.get("status") != Some(&Value::Null) || limited["stderr"] != "" || !(timeout || capacity)
            || complete["exit"].as_i64() != Some(0) || complete.get("signal") != Some(&Value::Null)
            || complete["stderr"] != "" || !complete["bytes"].as_u64().is_some_and(|n| n > 32 * 1024 * 1024)
            || !complete["sha256"].as_str().is_some_and(is_digest)
        {
            return Err(refused("retained diagnosis must prove a failed bounded read and a successful oversized complete read"));
        }

        let (_, provider) = self.provider_parent(state)?;
        let text = &state.focused_validation_grants[&provider.original_grant_sha256].manifest;
        provider.validate_ledger_path(state, text)?;
        let provider_failure = provider.verify_attempt_and_settlement(project, None)?;
        let text_root = Path::new(&text.prepared_root);
        provider.provider_setup()?.verify(&provider, project, state, text_root, old, &provider_failure)?;
        if let Some(prior) = &provider.reader {
            super::source::verify_reader_bytes(prior, text_root, old)?;
        }
        self.verify_read_adapter(reader, old, new)?;
        super::source::verify_running_reader(reader)
    }

    #[cfg(unix)]
    fn verify_terminal_witness(&self, project: &Path, observation: &serde_json::Value, guard: &serde_json::Value) -> Result<()> {
        use super::super::case_setup::read_json;
        let directory = Path::new(&self.predecessor_attempt.path).parent();
        let sources = observation["sourceDigests"].as_object().ok_or_else(|| refused("missing terminal witness"))?;
        let witness = |suffix: &str| -> Result<(serde_json::Value, String)> {
            let mut witnesses = sources.iter().filter(|(path, _)| path.ends_with(suffix)
                && Path::new(path).parent() == directory);
            let (path, digest) = witnesses.next().ok_or_else(|| refused("missing independent zero-start witness"))?;
            if witnesses.next().is_some() { return Err(refused("ambiguous zero-start witness")); }
            let digest = digest.as_str().ok_or_else(|| refused("invalid terminal witness digest"))?;
            Ok((read_json(project, path, digest)?, digest.to_owned()))
        };
        let (proof, _) = witness("resource-terminal.json")?;
        let attempt = read_json(project, &self.predecessor_attempt.path, &self.predecessor_attempt.sha256)?;
        let command = &attempt["commands"][0];
        if !matches!(proof["kind"].as_str(), Some("uar.passive-provider-resource-terminal/v1" | "kbd.authority-read-resource-terminal/v1"))
            || proof["grant"] != self.original_grant_sha256 || proof["gateId"] != self.failed_gate_id
            || proof["gateExitCode"] != command["exitCode"] || proof["stderrSha256"] != command["stderr"]["sha256"]
            || proof["guard"] != *guard || proof["focusedFixtureContainerCreateCountDuringCaseWindow"].as_u64() != Some(0)
        {
            return Err(refused("independent terminal observation contradicts the failed launcher or shows a fixture start"));
        }
        let selected = self.corrected_grant.steps[0].env.contains_key("UAR_B4_SELECTION_ID");
        if selected && proof["kind"] != "uar.passive-provider-resource-terminal/v1" {
            return Err(refused("native venue requires its own independent resource and venue observations"));
        }
        if proof["kind"] == "uar.passive-provider-resource-terminal/v1" {
            use serde_json::{json, Value};
            let (resources, digest) = witness("resource-observations.json")?;
            let (venue, _) = witness("venue-observation.json")?;
            let started = attempt["createdAt"].as_str().filter(|s| !s.is_empty());
            let finished = attempt["finishedAt"].as_str().filter(|s| !s.is_empty());
            let window = started.zip(finished).ok_or_else(|| refused("missing physical attempt timestamps"))?;
            if proof["window"] != json!([window.0, window.1]) || proof["sourceObservationSha256"] != digest || resources["kind"] != "uar.passive-provider-resource-observation/v1"
                || resources["grant"] != self.original_grant_sha256 || resources["observerFiles"] != json!([])
                || resources["dockerEvents"] != json!([]) || resources["terminalAttempt"]["sha256"] != self.predecessor_attempt.sha256
                || venue["kind"] != "passive-knowledge-venue-observation" || venue["grant"] != self.original_grant_sha256
                || venue["gateId"] != self.failed_gate_id || venue["gateExitCode"] != command["exitCode"] || venue["guard"] != *guard
                || venue["window"] != proof["window"] || venue["stderr"]["sha256"] != command["stderr"]["sha256"]
                || venue["linux"]["focusedContainerCreateCountDuringCaseWindow"].as_u64() != Some(0)
                || venue["control"]["outcome"] != "unexercised" || venue["control"]["dispatchRecorded"] != false
                || ["macos", "linux"].iter().any(|id| {
                    let side = &venue[*id];
                    side["outcome"] != "unexercised" || side["workerReceiptsObserved"] != json!([])
                        || side["dedicatedRuntimeObserved"] != false
                        || side.get("providerReadOrTestStatusObserved") != Some(&Value::Null)
                        || side.get("chatStatusObserved") != Some(&Value::Null)
                }) {
                return Err(refused("native venue observations do not corroborate zero behavior starts for this attempt"));
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    fn verify_read_adapter(&self, reader: &Reader, old: &Path, new: &Path) -> Result<()> {
        use super::super::{case_setup::read_pinned, patch_provenance::ReviewedPatch};
        let owner = &self.corrected_grant.owner_change;
        let scenario = &self.corrected_grant.scenario_id;
        if [owner, scenario].iter().any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))) {
            return Err(refused("focused authority reader requires literal owner and scenario identifiers"));
        }
        let template = include_str!("authority_reader.patch").replace("@OWNER@", owner).replace("@SCENARIO@", scenario)
            .replace("@OLD_CLI@", &reader.previous_cli_sha256).replace("@NEW_CLI@", &reader.qualified_cli_sha256);
        let patch = ReviewedPatch::parse(&template, std::iter::once("reader"))?;
        let before = read_pinned(old, &reader.path, &reader.before_sha256)?;
        let after = read_pinned(new, &reader.path, &reader.after_sha256)?;
        patch.verify_at_anchors("reader", &before, &after)
    }
}
