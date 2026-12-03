//! Verify the one signed continuation of a partially completed native build.
use super::{refused, CacheReceiptAnchor, DerivedInput, OwnerReview, RecoveryManifest};
use crate::{focused_validation::is_digest, recovery_attestation, GateReceipt, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(super) const NATIVE_BUILD_KIND: &str = "kbd.focused-native-build-continuation/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NativeBuildContinuation {
    previous_plan_path: String,
    previous_controller_path: String,
    fixture: DerivedInput,
    mac_failure: CacheReceiptAnchor,
    linux_receipt: CacheReceiptAnchor,
    linux_container_events: CacheReceiptAnchor,
}

impl NativeBuildContinuation {
    pub(super) fn approval(&self, review: &OwnerReview) -> Value {
        json!({
            "controllerSha256": review.corrections[&review.controller_path].after_sha256,
            "terminalReceiptSha256": review.terminal_receipt_sha256,
            "macFailureSha256": self.mac_failure.sha256,
            "linuxReceiptSha256": self.linux_receipt.sha256,
            "linuxContainerEventsSha256": self.linux_container_events.sha256,
        })
    }

    pub(super) fn validate(&self, review: &OwnerReview) -> Result<()> {
        use recovery_attestation::relative;
        let mut expected = [
            review.controller_path.as_str(),
            review.controller_input.as_str(),
            self.fixture.input.as_str(),
        ];
        expected.sort_unstable();
        if !review.controller_path.ends_with(".mjs")
            || !review.controller_input.ends_with(".json")
            || !self.fixture.input.ends_with(".json")
            || [
                &self.previous_plan_path,
                &self.previous_controller_path,
                &self.fixture.previous_path,
            ]
            .into_iter()
            .any(|path| !relative(path))
            || [
                &self.mac_failure,
                &self.linux_receipt,
                &self.linux_container_events,
            ]
            .into_iter()
            .any(|anchor| !relative(&anchor.path) || !is_digest(&anchor.sha256))
            || review.corrections.keys().map(String::as_str).ne(expected)
        {
            return Err(refused("native continuation must name exactly the controller, plan and fixture corrections"));
        }
        Ok(())
    }

    #[cfg(not(unix))]
    pub(super) fn verify(
        &self,
        _: &RecoveryManifest,
        _: &OwnerReview,
        _: &GateReceipt,
        _: &Path,
        _: &Path,
    ) -> Result<()> {
        Err(refused("anchored native recovery evidence is unavailable on this host"))
    }

    #[cfg(unix)]
    pub(super) fn verify(
        &self,
        manifest: &RecoveryManifest,
        review: &OwnerReview,
        terminal: &GateReceipt,
        project: &Path,
        prepared: &Path,
    ) -> Result<()> {
        use recovery_attestation::{verify_artifacts, ArtifactAnchors};
        let anchors = review.artifacts();
        let controller = &review.corrections[&review.controller_path];
        if controller.before_sha256 != review.controller_sha256
            || !manifest.corrected_grant.steps.iter().all(|step| {
                let absolute = prepared.join(&self.fixture.input);
                step.env.values().any(|value| {
                    value == &self.fixture.input || Path::new(value) == absolute
                })
            })
        {
            return Err(refused("native continuation is detached from the previous controller or active fixture"));
        }
        verify_artifacts(project, project, &ArtifactAnchors {
            trace: anchors.trace,
            review: anchors.review,
            controller: (&self.previous_controller_path, &controller.before_sha256),
        })?;
        let mac_failure = read_pinned(project, &self.mac_failure.path, &self.mac_failure.sha256)?;
        let build_root = Path::new(&review.controller_input).parent()
            .and_then(Path::to_str).ok_or_else(|| refused("invalid native build directory"))?;
        let mac_log = under_build(build_root, "receipts/graph-build-macos-macos-build-server-full.log");
        let window = GateWindow::from_receipt(terminal)?;
        let staged_mac = recovery_attestation::open_artifact(prepared, &mac_log)?;
        let mac_failed_at = window.file_time(&staged_mac)?;
        verify_same_mac_log(staged_mac, &mac_failure)?;
        let failure = String::from_utf8_lossy(&mac_failure);
        if !failure.contains("sccache rustc -vV") || !failure.contains("shorter than SUN_LEN") {
            return Err(refused("native continuation does not identify the Mac sccache socket failure"));
        }

        let pair = |path: &str, previous: &str| -> Result<(Value, Value)> {
            let digest = &review.corrections[path];
            Ok((
                read_json(project, previous, &digest.before_sha256)?,
                read_json(prepared, path, &digest.after_sha256)?,
            ))
        };
        let (mut old_plan, new_plan) = pair(&review.controller_input, &self.previous_plan_path)?;
        let (mut old_fixture, new_fixture) = pair(&self.fixture.input, &self.fixture.previous_path)?;
        let original_clock = clock(&old_fixture);
        let new_clock = clock(&new_fixture);
        if !original_clock.zip(new_clock).is_some_and(|(old, new)| new > old) {
            return Err(refused("native continuation fixture clock did not advance"));
        }
        old_fixture["packetStartedMonotonicNs"] = new_fixture["packetStartedMonotonicNs"].clone();
        if old_fixture != new_fixture {
            return Err(refused("native continuation changed immutable fixture fields"));
        }

        let retained = &new_plan["build"]["linux"]["retainedServerFull"];
        verify_linux(self, manifest, project, prepared, build_root,
            &old_plan, &old_fixture, retained, window, mac_failed_at)?;
        let mac = old_plan.pointer_mut("/build/macos/buildEnvironment")
            .and_then(Value::as_object_mut).ok_or_else(|| refused("missing original Mac environment"))?;
        if mac.insert("RUSTC_WRAPPER".into(), Value::String(String::new())).is_some() {
            return Err(refused("original Mac build already specifies a wrapper override"));
        }
        let linux = old_plan.pointer_mut("/build/linux")
            .and_then(Value::as_object_mut).ok_or_else(|| refused("missing original Linux plan"))?;
        if linux.insert("retainedServerFull".into(), retained.clone()).is_some() || old_plan != new_plan {
            return Err(refused("native continuation changed fields outside the retained Linux build and empty Mac wrapper"));
        }
        Ok(())
    }
}

#[cfg(unix)]
use sha2::{Digest, Sha256};

#[cfg(unix)]
fn clock(fixture: &Value) -> Option<u64> {
    fixture["packetStartedMonotonicNs"].as_str()?.parse().ok()
}

#[cfg(unix)]
fn read_pinned(root: &Path, path: &str, digest: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let limit = super::MAX_SETUP_BYTES;
    let mut bytes = Vec::new();
    recovery_attestation::open_artifact(root, path)?
        .take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > limit || format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(refused("native build evidence bytes changed or exceed the limit"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn read_json(root: &Path, path: &str, digest: &str) -> Result<Value> {
    serde_json::from_slice(&read_pinned(root, path, digest)?)
        .map_err(|_| refused("invalid native build evidence JSON"))
}

#[cfg(unix)]
fn verify_linux(
    continuation: &NativeBuildContinuation,
    manifest: &RecoveryManifest,
    project: &Path,
    prepared: &Path,
    build_root: &str,
    plan: &Value,
    fixture: &Value,
    retained: &Value,
    window: GateWindow,
    mac_failed_at: i128,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const ROW: &str = "linux/build-server-full";
    let linux = &plan["build"]["linux"];
    let containment = &retained["containment"];
    let container_id = containment["containerId"].as_str()
        .filter(|id| is_digest(id)).ok_or_else(|| refused("missing retained Linux container identity"))?;
    let daemon_id = linux["daemonId"].as_str().filter(|id| !id.is_empty())
        .ok_or_else(|| refused("missing original Linux daemon identity"))?;
    let image_id = linux["imageId"].as_str()
        .filter(|id| id.strip_prefix("sha256:").is_some_and(is_digest))
        .ok_or_else(|| refused("missing original Linux image identity"))?;
    let receipt = &continuation.linux_receipt;
    if *retained != json!({"receiptSha256": receipt.sha256, "containment": {
        "containerId": container_id, "containerAbsent": true, "daemonId": daemon_id, "imageId": image_id
    }}) || plan["schedule"]["starts"][0]["id"] != ROW {
        return Err(refused("retained Linux build differs from the original venue or first row"));
    }
    let inventory = plan["sourceFiles"]["path"].as_str()
        .and_then(|path| manifest.corrected_grant.input_digests.get(path))
        .ok_or_else(|| refused("missing original candidate inventory pin"))?;
    if plan["sourceFiles"]["sha256"].as_str() != Some(inventory.as_str())
        || plan["candidateSourceSha256"].as_str() != Some(inventory.as_str())
        || fixture["candidateSourceSha256"].as_str() != Some(inventory.as_str())
        || fixture["attemptId"] != plan["attemptId"]
        || fixture["contractDigest"].as_str() != Some(manifest.corrected_grant.contract_digest.as_str())
        || fixture["contractDigest"] != plan["contractDigest"]
    {
        return Err(refused("retained Linux build candidate or contract lineage changed"));
    }
    let mut builds = plan["build"]["commands"].as_array().into_iter().flatten()
        .filter(|row| row["id"] == "build-server-full");
    let command = builds.next().ok_or_else(|| refused("missing original Linux build command"))?;
    let log_path = under_build(build_root, "receipts/graph-build-linux-build-server-full.log");
    let artifact_path = under_build(build_root, "linux/server-full/debug/universal-agent-runtime");
    if builds.next().is_some()
        || receipt.path != under_build(build_root, "receipts/graph-build-linux-build-server-full.json")
    {
        return Err(refused("retained Linux receipt path or command was not uniquely selected"));
    }
    let result = read_json(prepared, &receipt.path, &receipt.sha256)?;
    let obs = &result["observation"];
    if result["kind"] != "uar.b4-native-build-observation/v1"
        || result["lineage"] != json!({"venue":"linux", "attemptId": fixture["attemptId"],
            "contractDigest": fixture["contractDigest"], "candidateSourceSha256": inventory})
        || obs["physicalStart"] != ROW || obs["argv"] != command["argv"] || obs["cwd"] != "."
        || command["cwd"] != "." || command["kind"] != "build" || obs["exitCode"] != 0
        || obs.get("signal") != Some(&Value::Null) || obs["childSettled"] != true
        || obs["logPath"] != log_path || obs["artifactPath"] != artifact_path
    {
        return Err(refused("retained Linux build did not settle cleanly for the original command and candidate"));
    }
    let digest = |key: &str| obs[key].as_str().filter(|value| is_digest(value))
        .ok_or_else(|| refused("missing retained Linux digest"));
    let log = read_pinned(prepared, &log_path, digest("logSha256")?)?;
    let log = String::from_utf8_lossy(&log);
    if !log.lines().any(|line| line.trim_start().starts_with("Finished "))
        || log.lines().any(|line| ["warning:", "warning[", "error:", "error["]
            .iter().any(|prefix| line.trim_start().starts_with(prefix)))
    {
        return Err(refused("retained Linux transcript does not show clean completion"));
    }
    let mut binary = recovery_attestation::open_artifact(prepared, &artifact_path)?;
    let binary_time = window.file_time(&binary)?;
    let receipt_time = window.file_time(&recovery_attestation::open_artifact(prepared, &receipt.path)?)?;
    let log_time = window.file_time(&recovery_attestation::open_artifact(prepared, &log_path)?)?;
    if binary.metadata()?.permissions().mode() & 0o111 == 0 {
        return Err(refused("retained Linux build artifact is not executable"));
    }
    let mut hash = Sha256::new();
    let size = std::io::copy(&mut binary, &mut hash)?;
    if size == 0 || format!("{:x}", hash.finalize()) != digest("artifactSha256")? {
        return Err(refused("retained Linux binary bytes changed"));
    }
    let (started, retired) = verify_linux_events(
        project, &continuation.linux_container_events, container_id, image_id, window,
    )?;
    if !(started <= log_time && log_time <= binary_time && binary_time <= receipt_time
        && receipt_time <= retired && retired <= mac_failed_at)
    {
        return Err(refused("Linux settlement and Mac failure do not match the recorded build order"));
    }
    Ok(())
}

#[cfg(unix)]
fn verify_linux_events(
    project: &Path,
    anchor: &CacheReceiptAnchor,
    id: &str,
    image: &str,
    window: GateWindow,
) -> Result<(i128, i128)> {
    let bytes = read_pinned(project, &anchor.path, &anchor.sha256)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| refused("invalid Linux container transcript encoding"))?;
    let expected = ["start", "die", "destroy"];
    let mut position = 0;
    let mut start_time = 0;
    let mut last_time = 0;
    for line in text.lines() {
        let event: Value = serde_json::from_str(line).map_err(|_| refused("invalid Linux container event"))?;
        let action = event["Action"].as_str().ok_or_else(|| refused("missing Linux container action"))?;
        if expected.contains(&action) {
            let time = event["timeNano"].as_u64().map(i128::from)
                .filter(|time| *time > last_time && window.contains(*time))
                .ok_or_else(|| refused("Linux container events are not chronological"))?;
            let attributes = &event["Actor"]["Attributes"];
            if expected.get(position).copied() != Some(action) || event["Type"] != "container"
                || event["Actor"]["ID"] != id || attributes["image"] != image
                || (action == "die" && attributes["exitCode"] != "0")
            {
                return Err(refused("retained Linux container did not exit cleanly and retire"));
            }
            if position == 0 { start_time = time; }
            last_time = time;
            position += 1;
        }
    }
    if position != expected.len() {
        return Err(refused("missing retained Linux container settlement"));
    }
    Ok((start_time, last_time))
}

#[cfg(unix)]
fn under_build(base: &str, file: &str) -> String {
    if base.is_empty() { file.to_owned() } else { format!("{base}/{file}") }
}

#[cfg(unix)]
fn verify_same_mac_log(file: std::fs::File, previous: &[u8]) -> Result<()> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(previous.len() as u64 + 1).read_to_end(&mut bytes)?;
    if bytes != previous {
        return Err(refused("staged Mac failure does not match the reviewed transcript"));
    }
    Ok(())
}

#[cfg(unix)]
#[derive(Clone, Copy)]
pub(super) struct GateWindow { start: i128, end: i128 }

#[cfg(unix)]
impl GateWindow {
    pub(super) fn started_at(terminal: &GateReceipt, started: chrono::DateTime<chrono::Utc>) -> Result<Self> {
        let mut window = Self::from_receipt(terminal)?;
        window.start = started.timestamp_nanos_opt().map(i128::from).filter(|start| *start <= window.end)
            .ok_or_else(|| refused("invalid native prerequisite gate start"))?;
        Ok(window)
    }

    fn from_receipt(terminal: &GateReceipt) -> Result<Self> {
        let end = terminal.finished_at.timestamp_nanos_opt().map(i128::from)
            .ok_or_else(|| refused("invalid native prerequisite receipt timestamp"))?;
        Ok(Self { start: end - i128::from(terminal.duration_ms) * 1_000_000, end })
    }

    fn contains(self, time: i128) -> bool {
        (self.start..=self.end).contains(&time)
    }

    pub(super) fn file_time(self, file: &std::fs::File) -> Result<i128> {
        use std::time::UNIX_EPOCH;
        let timestamp = file.metadata()?.modified()?.duration_since(UNIX_EPOCH)
            .ok().and_then(|value| i128::try_from(value.as_nanos()).ok())
            .filter(|time| self.contains(*time))
            .ok_or_else(|| refused("native build evidence timestamp lies outside its recorded gate"))?;
        Ok(timestamp)
    }
}
