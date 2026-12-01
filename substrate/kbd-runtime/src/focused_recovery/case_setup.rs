//! Bind case launch and settled case recovery to the passed prerequisite.
use super::{refused, CacheReceiptAnchor, DerivedInput, OwnerReview, RecoveryManifest};
use crate::{focused_validation::is_digest, recovery_attestation, GateReceipt, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(super) const CASE_SETUP_KIND: &str = "kbd.focused-case-setup-recovery/v1";
pub(super) const CASE_REPAIR_KIND: &str = "kbd.focused-started-case-repair/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CaseSetupRetry {
    previous_plan_path: String,
    previous_controller_path: String,
    fixture: DerivedInput,
    support_inputs: Vec<String>,
    predecessor_attempt: CacheReceiptAnchor,
    pub(super) passed_prerequisite_receipt_sha256: String,
}

impl CaseSetupRetry {
    pub(super) fn permits_support_change(&self, path: &str) -> bool {
        self.support_inputs.iter().any(|support| support == path)
    }

    pub(super) fn approval(&self, review: &OwnerReview) -> Value {
        json!({
            "corrections": review.corrections,
            "traceSha256": review.trace_sha256,
            "predecessorAttemptSha256": self.predecessor_attempt.sha256,
            "passedPrerequisiteReceiptSha256": self.passed_prerequisite_receipt_sha256,
            "terminalReceiptSha256": review.terminal_receipt_sha256,
        })
    }

    pub(super) fn validate(&self, review: &OwnerReview, started: bool) -> Result<()> {
        use recovery_attestation::relative;

        let mut expected = vec![review.controller_input.as_str(), self.fixture.input.as_str()];
        if review.corrections.contains_key(&review.controller_path) {
            expected.push(review.controller_path.as_str());
        }
        expected.extend(self.support_inputs.iter().map(String::as_str));
        expected.sort_unstable();
        if !review.controller_path.ends_with(".mjs")
            || !review.controller_input.ends_with(".json")
            || !self.fixture.input.ends_with(".json")
            || (started
                && (self.support_inputs.is_empty()
                    || review.corrections.contains_key(&review.controller_path)))
            || self.support_inputs.len() > 4
            || self.support_inputs.iter().any(|path| {
                !relative(path) || !path.ends_with(".mjs") || path == &review.controller_path
            })
            || [
                &self.previous_plan_path,
                &self.previous_controller_path,
                &self.fixture.previous_path,
                &self.predecessor_attempt.path,
            ]
            .into_iter()
            .any(|path| !relative(path))
            || !is_digest(&self.predecessor_attempt.sha256)
            || !is_digest(&self.passed_prerequisite_receipt_sha256)
            || review.corrections.keys().map(String::as_str).ne(expected)
        {
            return Err(refused(
                "case setup recovery must name exactly the allowed controller, plan, fixture and support corrections",
            ));
        }
        Ok(())
    }

    #[cfg(not(unix))]
    pub(super) fn verify(
        &self,
        _: &RecoveryManifest,
        _: &OwnerReview,
        _: &Path,
        _: &Path,
        _: &GateReceipt,
        _: &GateReceipt,
    ) -> Result<()> {
        Err(refused("anchored case setup evidence is unavailable on this host"))
    }

    #[cfg(unix)]
    pub(super) fn verify(
        &self,
        manifest: &RecoveryManifest,
        review: &OwnerReview,
        project: &Path,
        prepared: &Path,
        passed_prerequisite: &GateReceipt,
        failed_case: &GateReceipt,
    ) -> Result<()> {
        use recovery_attestation::{verify_artifacts, ArtifactAnchors};

        let grant = &manifest.corrected_grant;
        let absolute_fixture = prepared.join(&self.fixture.input);
        if !grant.steps.iter().all(|step| {
            step.env.values().any(|value| {
                value == &self.fixture.input || Path::new(value) == absolute_fixture
            })
        }) {
            return Err(refused("case setup recovery is detached from the active fixture"));
        }
        if review.corrections.get(&review.controller_path)
            .is_some_and(|correction| correction.before_sha256 != review.controller_sha256)
        {
            return Err(refused("case setup recovery changed the previous controller pin"));
        }
        let anchors = review.artifacts();
        verify_artifacts(project, project, &ArtifactAnchors {
            trace: anchors.trace,
            review: anchors.review,
            controller: (&self.previous_controller_path, &review.controller_sha256),
        })?;

        let pair = |path: &str, previous: &str| -> Result<(Value, Value)> {
            let digest = &review.corrections[path];
            Ok((
                read_json(project, previous, &digest.before_sha256)?,
                read_json(prepared, path, &digest.after_sha256)?,
            ))
        };
        let (mut old_plan, new_plan) = pair(&review.controller_input, &self.previous_plan_path)?;
        let (mut old_fixture, new_fixture) = pair(&self.fixture.input, &self.fixture.previous_path)?;
        let clock = |fixture: &Value| fixture["packetStartedMonotonicNs"].as_str()?.parse::<u64>().ok();
        let settlement_window = clock(&old_fixture).zip(clock(&new_fixture))
            .filter(|(old, new)| new > old)
            .ok_or_else(|| refused("case setup recovery fixture clock did not advance"))?;
        old_fixture["packetStartedMonotonicNs"] = new_fixture["packetStartedMonotonicNs"].clone();
        if old_fixture != new_fixture {
            return Err(refused("case setup recovery changed immutable fixture fields"));
        }

        let source = old_fixture["candidateSourceSha256"].as_str()
            .filter(|digest| is_digest(digest))
            .ok_or_else(|| refused("case setup recovery lacks the original candidate identity"))?;
        let attempt_id = old_fixture["attemptId"].as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| refused("case setup recovery lacks the original build attempt"))?;
        if old_plan["candidateSourceSha256"] != source
            || old_plan["attemptId"] != attempt_id
            || old_plan["contractDigest"] != grant.contract_digest
            || old_fixture["contractDigest"] != grant.contract_digest
            || !old_fixture["attempt"].as_u64().is_some_and(|attempt| attempt > 0)
        {
            return Err(refused("case setup recovery changed the prerequisite lineage"));
        }

        let (stdout_sha256, result) = self.read_predecessor(
            manifest, review, project, passed_prerequisite, failed_case, &old_fixture, settlement_window,
        )?;
        if result["kind"] != "uar.graph06-build-prerequisite/v1"
            || result["attemptId"] != attempt_id
            || result["contractDigest"] != grant.contract_digest
            || result["candidateSourceSha256"] != source
        {
            return Err(refused("retained prerequisite identifies another candidate, contract or attempt"));
        }
        let build = old_plan["build"].as_object_mut()
            .ok_or_else(|| refused("case setup recovery lacks the original build plan"))?;
        build.insert("retainedPrerequisite".into(), json!({
            "gateId": passed_prerequisite.gate_id,
            "stdoutSha256": stdout_sha256,
            "result": result,
        }));
        if old_plan != new_plan {
            return Err(refused("case setup recovery changed fields outside the retained prerequisite"));
        }
        Ok(())
    }

    #[cfg(unix)]
    fn read_predecessor(
        &self,
        manifest: &RecoveryManifest,
        review: &OwnerReview,
        project: &Path,
        passed_prerequisite: &GateReceipt,
        failed_case: &GateReceipt,
        fixture: &Value,
        settlement_window: (u64, u64),
    ) -> Result<(String, Value)> {
        let grant = &manifest.corrected_grant;
        let attempt = read_json(project, &self.predecessor_attempt.path, &self.predecessor_attempt.sha256)?;
        if attempt["schema"] != "kbd.item-attempt/v1"
            || attempt["state"] != "dispatched"
            || attempt["boundary"] != "B4"
            || attempt["attemptId"] != manifest.original_grant_sha256
            || attempt["focusedGrantSha256"] != manifest.original_grant_sha256
            || attempt["authorization"]["sha256"] != manifest.original_grant_sha256
            || attempt["projectId"] != grant.project_id
            || attempt["runId"] != grant.run_id
            || attempt["phase"] != grant.phase_id
            || attempt["scenarioId"] != grant.scenario_id
            || attempt["scenarioDigest"] != grant.scenario_digest
            || attempt["contractDigest"] != grant.contract_digest
        {
            return Err(refused("case setup predecessor attempt identifies another grant or binding"));
        }

        let [prerequisite, case] = attempt["commands"].as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("case setup predecessor must contain only the prerequisite and failed case"));
        };
        let dir = Path::new(&self.predecessor_attempt.path).parent()
            .ok_or_else(|| refused("case setup predecessor has no evidence directory"))?;
        let argv = |position: usize| json!(grant.steps[position].argv);
        let receipt = |record: &Value, expected: &GateReceipt, position: usize, kind: &str, outcome: &str| {
            record["gateId"] == expected.gate_id
                && record["scope"] == expected.scope
                && record["exitCode"] == json!(expected.exit_code)
                && record["kind"] == kind
                && record["outcome"] == outcome
                && record["commandId"] == grant.steps[position].command_ref
                && record["cwd"] == grant.steps[position].cwd
                && record["argv"] == argv(position)
        };
        if grant.steps.len() != 3
            || !receipt(prerequisite, passed_prerequisite, 0, "run", "passed")
            || !receipt(case, failed_case, 1, "scenario", "failed")
            || prerequisite["runnerExit"] != 0
            || !case["runnerExit"].as_i64().is_some_and(|code| code > 0)
        {
            return Err(refused("case setup attempt does not match the settled prerequisite and case gates"));
        }

        let (stdout_sha256, stdout_path) = capture(prerequisite, "stdout", dir)?;
        let (stderr_sha256, stderr_path) = capture(case, "stderr", dir)?;
        if stderr_path != review.trace_path || stderr_sha256 != review.trace_sha256 {
            return Err(refused("failed case trace does not match the captured predecessor output"));
        }
        for (record, stream) in [(prerequisite, "stderr"), (case, "stdout")] {
            let (sha256, path) = capture(record, stream, dir)?;
            read_pinned(project, &path, sha256)?;
        }
        let trace = read_pinned(project, &stderr_path, stderr_sha256)?;
        let started = manifest.kind == CASE_REPAIR_KIND;
        let guard: Value = if started {
            read_started_guard(&trace)?
        } else {
            serde_json::from_slice(trace.split(|byte| *byte == b'\n').next().unwrap_or_default())
                .map_err(|_| refused("invalid zero-start case guard"))?
        };
        if guard["kind"] != "uar.b4-guarded-command/v1"
            || guard["contractDigest"] != grant.contract_digest
            || guard["candidateSourceSha256"] != fixture["candidateSourceSha256"]
            || guard["attempt"] != fixture["attempt"]
            || !guard["reason"].as_str().is_some_and(|reason| !reason.is_empty())
            || grant.steps[1].env.get("UAR_B4_SELECTION_ID")
                .is_some_and(|id| guard["commandId"] != id.as_str())
        {
            return Err(refused("case recovery guard does not match the pinned case"));
        }
        if started {
            let command = grant.steps[1].env.get("UAR_B4_SELECTION_ID")
                .unwrap_or(&grant.steps[1].command_ref);
            verify_started_settlement(&guard, command, settlement_window)?;
        } else if guard["disposition"] != "BLOCKED" || guard["cucumberStarts"] != 0 {
            return Err(refused("case setup recovery requires the exact blocked zero-start guard"));
        }

        Ok((stdout_sha256.to_owned(), read_json(project, &stdout_path, stdout_sha256)?))
    }
}

#[cfg(unix)]
fn read_started_guard(trace: &[u8]) -> Result<Value> {
    // The native workers share this stream and can report their failures first.
    let mut guards = trace.split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|entry| entry["kind"] == "uar.b4-guarded-command/v1");
    let gate = guards.next().ok_or_else(|| refused("missing started-case guard"))?;
    if guards.next().is_some() {
        return Err(refused("ambiguous started-case guard"));
    }
    Ok(gate)
}

#[cfg(unix)]
fn verify_started_settlement(guard: &Value, command: &str, (before, after): (u64, u64)) -> Result<()> {
    let child = &guard["child"];
    if guard["disposition"] != "UNRECONCILED_CHILD"
        || guard["cucumberStarts"] != 1
        || guard["commandId"] != command
        || guard["physicalStart"] != format!("macos/controller/{command}")
        || child["childSettled"] != true
        || !child["exitCode"].as_u64().is_some_and(|code| (1..=255).contains(&code))
        || !child.get("signal").is_some_and(Value::is_null)
        || !child.get("stopped").is_some_and(Value::is_null)
    {
        return Err(refused("started-case repair requires one exact settled failed child"));
    }

    let settled = child["settledMonotonicNs"].as_str().and_then(|raw| raw.parse::<u64>().ok());
    if !settled.is_some_and(|settled| before < settled && settled < after) {
        return Err(refused("started-case guard is outside the predecessor fixture interval"));
    }

    let workers = guard["graphWorkerSettlement"].as_array().map(Vec::as_slice)
        .unwrap_or_default();
    let worker_settled = |worker: &Value| {
        worker["runtimeDirectoryAbsent"] == true
            && worker["result"]["code"].as_u64().is_some_and(|code| code <= 255)
            && worker["result"].get("signal").is_some_and(Value::is_null)
    };
    let mac_settled = workers.iter().any(|worker| {
        worker["venue"] == "macos" && worker["forced"] == false && worker_settled(worker)
    });
    let linux_settled = workers.iter().any(|worker| {
        worker["venue"] == "linux"
            && (worker["forced"] == true || (worker["forced"] == false && worker["result"]["code"] == 0))
            && worker["containerAbsent"] == true
            && worker["containerId"].as_str().is_some_and(is_digest)
            && worker_settled(worker)
    });
    if workers.len() != 2 || !mac_settled || !linux_settled {
        return Err(refused("started-case repair requires both private native workers to settle and retire"));
    }
    Ok(())
}

#[cfg(unix)]
fn capture<'a>(record: &'a Value, stream: &str, dir: &Path) -> Result<(&'a str, String)> {
    use std::ffi::OsStr;

    let file = &record[stream];
    let path = file["path"].as_str()
        .filter(|name| recovery_attestation::relative(name) && Path::new(name).file_name() == Some(OsStr::new(name)))
        .ok_or_else(|| refused("case setup capture must be in the predecessor evidence directory"))?;
    let sha256 = file["sha256"].as_str()
        .filter(|digest| is_digest(digest))
        .ok_or_else(|| refused("missing case setup capture digest"))?;
    let path = dir.join(path).into_os_string().into_string()
        .map_err(|_| refused("invalid case setup capture path"))?;
    Ok((sha256, path))
}

#[cfg(unix)]
fn read_pinned(root: &Path, path: &str, digest: &str) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let limit = super::MAX_SETUP_BYTES;
    let mut bytes = Vec::new();
    recovery_attestation::open_artifact(root, path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit || format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(refused("case setup evidence bytes changed or exceed the limit"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn read_json(root: &Path, path: &str, digest: &str) -> Result<Value> {
    serde_json::from_slice(&read_pinned(root, path, digest)?)
        .map_err(|_| refused("invalid case setup evidence JSON"))
}
