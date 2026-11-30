//! Check the observation authenticated by a gate worker against the operator's
//! adopted predicate. Replay uses only the enrolled identities and recorded bytes.
use crate::{verify_ed25519_signature, DeviceStatus, GateReceipt, RuntimeState};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const MAX_OBSERVATION_BYTES: usize = 64 * 1024;
pub const REVIEW_SCHEMA: &str = "kbd.reviewer-observation/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckerPolicy {
    pub command_ref: String,
    pub executable_sha256: String,
    pub version: String,
    pub harness_key_id: String,
    pub repair_uid: u32,
    pub runtime_inputs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObservationPredicate {
    pub pointer: String,
    pub equals: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckerCapture {
    pub checker_command_ref: String,
    pub checker_version: String,
    pub executable_sha256: String,
    pub dependency_digests: BTreeMap<String, String>,
    pub stdout: Vec<u8>,
}

pub struct ObservationContext {
    pub phase_id: String,
    pub scenario_id: String,
    pub contract_digest: String,
    pub attempt_id: String,
    pub checker_receipt: String,
    pub control_receipt: String,
    pub checker_settlement_sha256: String,
    pub control_settlement_sha256: String,
    pub control_observation_sha256: String,
    pub signer_key_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewerStatement {
    pub schema: String,
    pub project_id: String,
    pub run_id: String,
    pub phase_id: String,
    pub scenario_id: String,
    pub contract_digest: String,
    pub attempt_id: String,
    pub checker_receipt: String,
    pub control_receipt: String,
    pub checker_settlement_sha256: String,
    pub control_settlement_sha256: String,
    pub control_observation_sha256: String,
    pub observation_sha256: String,
    pub reviewer_key_id: String,
    pub observation: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewerJudgment {
    pub statement: ReviewerStatement,
    pub signature: String,
}

impl ReviewerStatement {
    pub fn from_context(
        state: &RuntimeState,
        context: &ObservationContext,
        capture: &CheckerCapture,
        reviewer_key_id: &str,
        observation: Value,
    ) -> Self {
        Self {
            schema: REVIEW_SCHEMA.into(),
            project_id: state.project_id.clone(),
            run_id: state.run_id.clone(),
            phase_id: context.phase_id.clone(),
            scenario_id: context.scenario_id.clone(),
            contract_digest: context.contract_digest.clone(),
            attempt_id: context.attempt_id.clone(),
            checker_receipt: context.checker_receipt.clone(),
            control_receipt: context.control_receipt.clone(),
            checker_settlement_sha256: context.checker_settlement_sha256.clone(),
            control_settlement_sha256: context.control_settlement_sha256.clone(),
            observation_sha256: observation_sha256(capture),
            control_observation_sha256: context.control_observation_sha256.clone(),
            reviewer_key_id: reviewer_key_id.to_owned(),
            observation,
        }
    }
}

pub fn reviewer_message(statement: &ReviewerStatement) -> Result<Vec<u8>, &'static str> {
    let mut bytes = REVIEW_SCHEMA.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend(serde_jcs::to_vec(statement).map_err(|_| "invalid-reviewer-statement")?);
    if bytes.len() > MAX_OBSERVATION_BYTES {
        return Err("reviewer-statement-too-large");
    }
    Ok(bytes)
}

pub fn observation_sha256(capture: &CheckerCapture) -> String {
    format!("{:x}", Sha256::digest(&capture.stdout))
}

pub fn settlement_sha256(receipt: &GateReceipt) -> Result<String, &'static str> {
    let bytes = serde_jcs::to_vec(receipt).map_err(|_| "invalid-settlement")?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub fn validate_policy(
    checker: &CheckerPolicy,
    predicate: &ObservationPredicate,
) -> Result<(), &'static str> {
    fn digest(s: &str) -> bool {
        s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    if checker.command_ref.trim().is_empty() || checker.version.trim().is_empty()
        || !digest(&checker.executable_sha256)
        || !checker.harness_key_id.strip_prefix("ed25519:").is_some_and(digest)
        || checker.repair_uid == 0
        || checker.runtime_inputs.iter().any(|(path, hash)| {
            path.is_empty() || !std::path::Path::new(path).components()
                .all(|part| matches!(part, std::path::Component::Normal(_))) || !digest(hash)
        })
    {
        return Err("invalid-checker");
    }
    validate_predicate(predicate)
}

pub fn validate_predicate(predicate: &ObservationPredicate) -> Result<(), &'static str> {
    if !predicate.pointer.starts_with('/') || predicate.equals.is_null() {
        return Err("invalid-observation-predicate");
    }
    let mut chars = predicate.pointer.chars();
    while let Some(c) = chars.next() {
        if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return Err("invalid-observation-predicate");
        }
    }
    Ok(())
}

fn captured_object(capture: &CheckerCapture) -> Result<Value, &'static str> {
    if capture.stdout.is_empty() || capture.stdout.len() > MAX_OBSERVATION_BYTES {
        return Err("missing-checker-observation");
    }
    let observed: Value = serde_json::from_slice(&capture.stdout).map_err(|_| "invalid-checker-observation")?;
    if !observed.as_object().is_some_and(|obj| !obj.is_empty()) {
        return Err("invalid-checker-observation");
    }
    Ok(observed)
}

pub fn evaluate_control(
    capture: &CheckerCapture,
    predicate: &ObservationPredicate,
) -> Result<(), &'static str> {
    let observation = captured_object(capture).map_err(|_| "missing-control-observation")?;
    match observation.pointer(&predicate.pointer) {
        None | Some(Value::Null) => Err("control-outcome-unproven"),
        Some(value) if value != &predicate.equals => Err("control-outcome-failed"),
        Some(_) => Ok(()),
    }
}

pub fn evaluate_observation(
    state: &RuntimeState,
    context: &ObservationContext,
    capture: &CheckerCapture,
    policy: &CheckerPolicy,
    predicate: &ObservationPredicate,
    reviewer_key_id: Option<&str>,
    judgment: Option<&ReviewerJudgment>,
) -> Result<(), &'static str> {
    validate_policy(policy, predicate)?;
    if context.signer_key_id != policy.harness_key_id
        || !state.devices.get(&context.signer_key_id).is_some_and(|d| d.status == DeviceStatus::Active)
        || capture.checker_command_ref != policy.command_ref
        || capture.checker_version != policy.version
        || capture.executable_sha256 != policy.executable_sha256
    {
        return Err("checker-provenance-unproven");
    }
    let observed = captured_object(capture)?;
    let actual = match reviewer_key_id {
        None if judgment.is_none() => &observed,
        None => return Err("unexpected-reviewer-judgment"),
        Some(key_id) => {
            let judgment = judgment.ok_or("reviewer-judgment-required")?;
            let device = state.devices.get(key_id)
                .filter(|d| d.status == DeviceStatus::Active)
                .ok_or("reviewer-not-enrolled")?;
            let expected = ReviewerStatement::from_context(
                state, context, capture, key_id, judgment.statement.observation.clone()
            );
            if judgment.statement != expected || !verify_ed25519_signature(
                &device.public_key, &reviewer_message(&expected)?, &judgment.signature
            ) {
                return Err("reviewer-judgment-unverified");
            }
            &judgment.statement.observation
        }
    };
    match actual.pointer(&predicate.pointer) {
        None | Some(Value::Null) => Err("user-outcome-unproven"),
        Some(value) if value != &predicate.equals => Err("user-outcome-failed"),
        Some(_) => Ok(()),
    }
}

/// The repair principal is pinned in the operator-adopted policy. A trusted
/// launcher must use a separate OS identity and credential namespace.
#[cfg(unix)]
pub fn capture_uid(repair_uid: u32) -> Result<u32, &'static str> {
    // SAFETY: geteuid has no arguments or failure case.
    let uid = unsafe { libc::geteuid() };
    if repair_uid == 0 || uid == repair_uid {
        return Err("checker-provenance-unproven: shared repair authority");
    }
    Ok(uid)
}

#[cfg(not(unix))]
pub fn capture_uid(_repair_uid: u32) -> Result<u32, &'static str> {
    Err("checker-provenance-unproven: unsupported host isolation")
}
