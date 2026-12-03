//! Join independent observations and the operator's disposition by resource
//! identity. An unreconciled original guard can never supply this evidence.
use super::{refused, CacheReceiptAnchor, Retry};
use crate::focused_validation::is_digest;
use crate::recovery_attestation::relative;
use crate::Result;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

const ZERO_START_ARCHIVE: &str = "zero-start-original";
const ZERO_START_CLAIM: &str = ".zero-start-resume-claim";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settlement {
    kind: String,
    original_grant_sha256: String,
    failed_gate_id: String,
    predecessor_attempt_sha256: String,
    independent_review: CacheReceiptAnchor,
    disposition: CacheReceiptAnchor,
    resources: Vec<Observation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndependentInventory {
    kind: String,
    original_grant_sha256: String,
    failed_gate_id: String,
    predecessor_attempt_sha256: String,
    resources: Vec<Observation>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    resource_id: String,
    observed: String,
    evidence: CacheReceiptAnchor,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Disposition {
    kind: String,
    original_grant_sha256: String,
    failed_gate_id: String,
    predecessor_attempt_sha256: String,
    resources: Vec<ResourceDecision>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResourceDecision {
    resource_id: String,
    decision: String,
}

struct AttemptDirectory<'a> {
    project: &'a Path,
    directory: &'a Path,
}

impl AttemptDirectory<'_> {
    fn read(&self, anchor: &CacheReceiptAnchor) -> Result<Vec<u8>> {
        if !relative(&anchor.path) || !is_digest(&anchor.sha256)
            || Path::new(&anchor.path).parent() != Some(self.directory) {
            return Err(refused("evidence must be anchored within the original attempt directory"));
        }
        super::super::case_setup::read_pinned(self.project, &anchor.path, &anchor.sha256)
    }

    fn json<T: DeserializeOwned>(&self, anchor: &CacheReceiptAnchor) -> Result<T> {
        serde_json::from_slice(&self.read(anchor)?)
            .map_err(|_| refused("invalid pinned fixture evidence JSON"))
    }

    fn capture(&self, row: &Value, stream: &str) -> Result<(CacheReceiptAnchor, Vec<u8>)> {
        let capture = &row[stream];
        let name = capture["path"].as_str()
            .filter(|s| relative(s) && !s.contains('/'))
            .ok_or_else(|| refused("original case lacks a local capture path"))?;
        let sha256 = capture["sha256"].as_str().filter(|s| is_digest(s))
            .ok_or_else(|| refused("original case lacks a capture hash"))?;
        let name = self.directory.join(name);
        let path = name.to_str().ok_or_else(|| refused("invalid case capture path"))?.to_owned();
        let anchor = CacheReceiptAnchor { path, sha256: sha256.to_owned() };
        let bytes = self.read(&anchor)?;
        Ok((anchor, bytes))
    }
}

impl Retry {
    fn matches_attempt(&self, grant: &str, gate: &str, attempt: &str) -> bool {
        grant == self.original_grant_sha256 && gate == self.failed_gate_id && attempt == self.predecessor_attempt.sha256
    }

    pub(super) fn verify_attempt_and_settlement(&self, project: &Path, expected_exit: Option<i32>) -> Result<String> {
        self.verify_failed_attempt(project, expected_exit, &self.corrected_grant)
    }

    pub(super) fn verify_failed_attempt(&self, project: &Path, expected_exit: Option<i32>, grant: &crate::focused_validation::FocusedGrant) -> Result<String> {
        let directory = Path::new(&self.predecessor_attempt.path).parent()
            .ok_or_else(|| refused("predecessor attempt has no evidence directory"))?;
        let evidence = AttemptDirectory { project, directory };
        let attempt: Value = evidence.json(&self.predecessor_attempt)?;
        if attempt["schema"] != "kbd.item-attempt/v1" || attempt["state"] != "dispatched"
            || attempt["boundary"] != "B4" || attempt["attemptId"] != self.original_grant_sha256
            || attempt["focusedGrantSha256"] != self.original_grant_sha256
            || attempt["authorization"]["sha256"] != self.original_grant_sha256
            || attempt["projectId"] != grant.project_id || attempt["runId"] != grant.run_id
            || attempt["phase"] != grant.phase_id || attempt["contractDigest"] != grant.contract_digest
            || attempt["scenarioId"] != grant.scenario_id || attempt["scenarioDigest"] != grant.scenario_digest
        {
            return Err(refused("settlement evidence identifies another original attempt"));
        }
        if self.kind == super::TEXT_FIXTURE_KIND {
            self.verify_zero_start_archive(&evidence, attempt.get("zeroStartResume"))?;
        }
        let [case] = attempt["commands"].as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("original attempt must contain one failed case only"));
        };
        let step = &grant.steps[0];
        if case["gateId"] != self.failed_gate_id || case["scope"] != format!("focused:{}:0", self.original_grant_sha256)
            || case["commandId"] != step.command_ref || case["argv"] != json!(step.argv) || case["cwd"] != step.cwd
            || case["kind"] != "scenario" || case["outcome"] != "failed"
            || !case["exitCode"].as_i64().is_some_and(|code| code > 0
                && expected_exit.is_none_or(|expected| i64::from(expected) == code))
            || !case["runnerExit"].as_i64().is_some_and(|code| code > 0)
        {
            return Err(refused("settlement must reference the exact original failed signed gate"));
        }
        let (stdout, _) = evidence.capture(case, "stdout")?;
        let (stderr, failure) = evidence.capture(case, "stderr")?;
        if stdout.path == stderr.path {
            return Err(refused("original case captures must be distinct"));
        }
        self.verify_resource_decisions(&evidence, &stdout, &stderr)?;
        String::from_utf8(failure).map_err(|_| refused("original case stderr is not UTF-8"))
    }

    pub(super) fn verify_observation(&self, project: &Path, observation_digest: &str) -> Result<Value> {
        let observation = Path::new(&self.predecessor_attempt.path).with_file_name("observation.json");
        let observation = super::super::case_setup::read_json(project,
            observation.to_str().ok_or_else(|| refused("invalid predecessor observation path"))?, observation_digest)?;
        let attempt = super::super::case_setup::read_json(project, &self.predecessor_attempt.path, &self.predecessor_attempt.sha256)?;
        let case = &attempt["commands"][0];
        let captures = [&case["stdout"], &case["stderr"]];
        let outputs = observation["evidenceFiles"].as_array().map(Vec::as_slice).unwrap_or_default();
        if observation["schema"] != "kbd.item-observation/v1" || observation["attemptId"] != self.original_grant_sha256
            || observation["entry"]["id"] != self.corrected_grant.scenario_id || observation["entry"]["status"] != "BLOCKED"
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
        Ok(observation)
    }

    fn verify_zero_start_archive(&self, evidence: &AttemptDirectory<'_>, resume: Option<&Value>) -> Result<()> {
        let project = evidence.project.strip_prefix(Path::new("/"))
            .map_err(|_| refused("absolute project directory required for archive lookup"))?;
        let directory = crate::ProjectionDirectory::open(Path::new("/"))?.directory(project, false)?
            .directory(evidence.directory, false)?;
        let has_claim = directory.file(ZERO_START_CLAIM, false)?.is_some();
        let archive = directory.optional_directory(Path::new(ZERO_START_ARCHIVE))?;
        if directory.optional_directory(Path::new(".zero-start-original-preparing"))?.is_some()
            || has_claim != resume.is_some() || archive.is_some() != resume.is_some()
        {
            return Err(refused("failed attempt's zero-start declaration and retained archive disagree"));
        }
        let (Some(resume), Some(archive)) = (resume, archive) else { return Ok(()) };
        let digest = resume["inventorySha256"].as_str().filter(|s| is_digest(s))
            .ok_or_else(|| refused("missing zero-start archive inventory digest"))?;
        if resume["directory"] != ZERO_START_ARCHIVE || resume["inventory"] != ZERO_START_CLAIM {
            return Err(refused("zero-start evidence must use its original archive"));
        }
        let claim = evidence.directory.join(ZERO_START_CLAIM);
        let claim: Value = evidence.json(&CacheReceiptAnchor {
            path: claim.to_str().ok_or_else(|| refused("invalid archive inventory path"))?.to_owned(),
            sha256: digest.to_owned(),
        })?;
        let files = claim["files"].as_object().ok_or_else(|| refused("missing archived files"))?;
        if claim["directory"] != ZERO_START_ARCHIVE || claim["grantSha256"] != self.original_grant_sha256
            || claim["membershipSha256"] != self.membership_sha256 || claim["journalRevision"].as_u64().is_none()
            || !["attempt.json", "observation.json"].iter().all(|name| files.contains_key(*name))
            || archive.names()?.len() != files.len()
        {
            return Err(refused("zero-start archive must identify its original attempt and observation"));
        }
        for (name, hash) in files {
            if !relative(name) || name.contains('/') {
                return Err(refused("invalid archived filename"));
            }
            let hash = hash.as_str().filter(|s| is_digest(s)).ok_or_else(|| refused("invalid archived file hash"))?;
            let path = evidence.directory.join(ZERO_START_ARCHIVE).join(name);
            super::super::case_setup::read_pinned(evidence.project,
                path.to_str().ok_or_else(|| refused("invalid archived file path"))?, hash)?;
        }
        Ok(())
    }

    fn verify_resource_decisions(&self, files: &AttemptDirectory<'_>, stdout: &CacheReceiptAnchor,
        stderr: &CacheReceiptAnchor) -> Result<()> {
        let settlement: Settlement = files.json(&self.settlement)?;
        let independent = &settlement.independent_review;
        let decision = &settlement.disposition;
        let original = [&self.predecessor_attempt, stdout, stderr];
        let distinct = |a: &CacheReceiptAnchor, b: &CacheReceiptAnchor| a.path != b.path && a.sha256 != b.sha256;
        let fresh = |a: &CacheReceiptAnchor| original.iter().all(|b| distinct(a, b));
        if settlement.kind != "kbd.independent-resource-settlement/v1" || settlement.resources.is_empty()
            || !self.matches_attempt(&settlement.original_grant_sha256, &settlement.failed_gate_id,
                &settlement.predecessor_attempt_sha256)
            || ![&self.settlement, independent, decision].into_iter().all(fresh)
            || !distinct(independent, decision) || !distinct(independent, &self.settlement)
            || !distinct(decision, &self.settlement)
        {
            return Err(refused("missing independent review or resource inventory for the failed attempt"));
        }
        let inventory: IndependentInventory = files.json(independent)?;
        if inventory.kind != "kbd.independent-resource-inventory/v1"
            || !self.matches_attempt(&inventory.original_grant_sha256, &inventory.failed_gate_id,
                &inventory.predecessor_attempt_sha256)
            || inventory.resources.len() != settlement.resources.len()
        {
            return Err(refused("settlement differs from the complete independent inventory"));
        }
        let mut listed: BTreeMap<_, _> = inventory.resources.iter()
            .map(|row| (row.resource_id.as_str(), row)).collect();
        for item in &settlement.resources {
            if listed.remove(item.resource_id.as_str()) != Some(item) {
                return Err(refused("settlement resource, state or evidence differs from the independent inventory"));
            }
        }
        let disposition: Disposition = files.json(decision)?;
        if disposition.kind != "kbd.resource-disposition/v1" || disposition.resources.len() != settlement.resources.len()
            || !self.matches_attempt(&disposition.original_grant_sha256, &disposition.failed_gate_id,
                &disposition.predecessor_attempt_sha256)
        {
            return Err(refused("signed disposition differs from independently inventoried resources"));
        }
        let mut observed = BTreeMap::new();
        for item in &settlement.resources {
            let required = match item.observed.as_str() {
                "retired" => "retired",
                "detached" => "retain-without-reuse",
                _ => return Err(refused("resource remains unsettled")),
            };
            if item.resource_id.trim().is_empty() || item.resource_id.chars().any(char::is_control)
                || observed.insert(item.resource_id.as_str(), required).is_some()
                || !fresh(&item.evidence) || !distinct(&item.evidence, independent) || !distinct(&item.evidence, decision)
                || !distinct(&item.evidence, &self.settlement)
            {
                return Err(refused("each prior resource needs a distinct identity and independently retained evidence"));
            }
            let proof = files.read(&item.evidence)?;
            if !proof.windows(item.resource_id.len()).any(|bytes| bytes == item.resource_id.as_bytes()) {
                return Err(refused("independent evidence does not identify the named resource"));
            }
        }
        for item in &disposition.resources {
            if observed.remove(item.resource_id.as_str()) != Some(item.decision.as_str()) {
                return Err(refused("disposition leaves a resource unresolved or allows reuse"));
            }
        }
        Ok(())
    }
}
