//! Operator authority for material phase-scope changes (issue #192).
//!
//! A scope amendment or a successor-phase start is admitted only with a
//! canonical JSON manifest signed under the `prometheus-kbd-scope-amendment`
//! SSH signature namespace by a principal listed in the operator's
//! allowed-signers file. Model-written "approved" fields, reviewer output,
//! memory and imported text have no path into this check.
//!
//! The signature is verified once, at command admission, by `ssh-keygen -Y
//! verify`. The journal keeps the raw manifest, its digest and the signature;
//! replay re-checks the manifest bindings deterministically without spawning
//! processes, and integrity after admission comes from the signed event chain.

use crate::{Result, RuntimeError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const SCOPE_AUTHORITY_NAMESPACE: &str = "prometheus-kbd-scope-amendment";
pub const SCOPE_AUTHORITY_KIND: &str = "kbd.scope-authority";
const ALLOWED_SIGNERS_FILE: &str = "prometheus/kbd-scope-allowed-signers";
const MIN_REASON_CHARS: usize = 10;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ScopeAction {
    AmendContract,
    StartSuccessor,
    SupersedeExit,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScenarioChanges {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
}

impl ScenarioChanges {
    pub fn normalized(&self) -> Self {
        let sorted = |items: &[String]| -> Vec<String> {
            items
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        Self {
            added: sorted(&self.added),
            modified: sorted(&self.modified),
            removed: sorted(&self.removed),
        }
    }
}

/// The signed statement. Every field is a string (or string list) so the
/// canonical byte form is identical under RFC 8785 JCS, `jq -S -c` and the
/// JavaScript `canonical()` used by the protected-test approval script.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeAuthorityManifest {
    pub schema_version: String,
    pub kind: String,
    pub namespace: String,
    pub action: ScopeAction,
    pub project_id: String,
    pub run_id: String,
    pub phase_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_contract_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_contract_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_changes: Option<ScenarioChanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor_closure_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor_phase_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_contract_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_decision: Option<crate::operator_exit::OperatorDecision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exercised: Option<Vec<crate::operator_exit::Exercised>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<Vec<crate::operator_exit::Withdrawal>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_accounting: Option<crate::operator_exit::BudgetAccounting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Vec<String>>,
    pub reason: String,
    pub approver: String,
    pub timestamp: String,
    pub nonce: String,
}

/// What a caller submits: the exact manifest bytes and the armored
/// `ssh-keygen -Y sign` output over `manifest_raw + "\n"`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeAuthorityInput {
    pub manifest_raw: String,
    pub signature: String,
}

/// What the journal keeps after admission verified the signature.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeAuthorityRecord {
    pub manifest_raw: String,
    pub manifest_sha256: String,
    pub signature: String,
    pub approver: String,
    pub namespace: String,
    pub allowed_signers_sha256: String,
}

fn authority_error(message: impl Into<String>) -> RuntimeError {
    RuntimeError::ScopeAuthority(message.into())
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Parse a manifest and require it to be its own canonical form, so the
/// bytes that were signed are the bytes every pack reproduces.
pub fn parse_manifest(raw: &str) -> Result<ScopeAuthorityManifest> {
    let manifest = serde_json::from_value(parse_canonical_payload(raw)?)
        .map_err(|error| authority_error(format!("manifest has an invalid shape: {error}")))?;
    validate_common_fields(&manifest)?;
    Ok(manifest)
}

pub(crate) fn parse_canonical_payload(raw: &str) -> Result<serde_json::Value> {
    if raw.chars().any(char::is_control) {
        return Err(authority_error(
            "manifest must be printable canonical JSON with no line breaks",
        ));
    }
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|error| authority_error(format!("manifest is not JSON: {error}")))?;
    let canonical = serde_jcs::to_string(&value)
        .map_err(|error| authority_error(format!("manifest cannot be canonicalized: {error}")))?;
    if canonical != raw {
        return Err(authority_error(
            "manifest is not canonical JSON (sorted keys, compact, no trailing newline)",
        ));
    }
    Ok(value)
}

fn validate_common_fields(manifest: &ScopeAuthorityManifest) -> Result<()> {
    if manifest.schema_version != "1"
        || manifest.kind != SCOPE_AUTHORITY_KIND
        || manifest.namespace != SCOPE_AUTHORITY_NAMESPACE
    {
        return Err(authority_error(format!(
            "manifest must declare schemaVersion 1, kind {SCOPE_AUTHORITY_KIND} and namespace {SCOPE_AUTHORITY_NAMESPACE}"
        )));
    }
    let required = [
        ("projectId", &manifest.project_id),
        ("runId", &manifest.run_id),
        ("phaseId", &manifest.phase_id),
        ("approver", &manifest.approver),
        ("timestamp", &manifest.timestamp),
        ("nonce", &manifest.nonce),
    ];
    if let Some((name, _)) = required.iter().find(|(_, value)| value.trim().is_empty()) {
        return Err(authority_error(format!("manifest field {name} is empty")));
    }
    if manifest.reason.trim().chars().count() < MIN_REASON_CHARS {
        return Err(authority_error(format!(
            "manifest reason must be at least {MIN_REASON_CHARS} characters"
        )));
    }
    if chrono::DateTime::parse_from_rfc3339(&manifest.timestamp).is_err() {
        return Err(authority_error("manifest timestamp must be RFC 3339"));
    }
    if manifest.action != ScopeAction::SupersedeExit
        && (manifest.bound_contract_digest.is_some()
            || manifest.operator_decision.is_some()
            || manifest.exercised.is_some()
            || manifest.withdrawn.is_some()
            || manifest.budget_accounting.is_some()
            || manifest.limits.is_some())
    {
        return Err(authority_error("exit fields require action supersede-exit"));
    }
    match manifest.action {
        ScopeAction::SupersedeExit => {
            if manifest.contract_path.is_some()
                || manifest.previous_contract_digest.is_some()
                || manifest.new_contract_digest.is_some()
                || manifest.scenario_changes.is_some()
                || manifest.predecessor_closure_key.is_some()
                || manifest.successor_phase_id.is_some()
                || manifest.successor_title.is_some()
            {
                return Err(authority_error(
                    "supersede-exit cannot amend a contract or start a successor",
                ));
            }
            crate::operator_exit::validate_shape(manifest)?;
        }
        ScopeAction::AmendContract => {
            let digests = [
                manifest.previous_contract_digest.as_deref(),
                manifest.new_contract_digest.as_deref(),
            ];
            if manifest.contract_path.as_deref().is_none_or(str::is_empty)
                || digests.iter().any(|d| d.is_none_or(|d| !is_digest(d)))
                || manifest.scenario_changes.is_none()
                || manifest.predecessor_closure_key.is_some()
                || manifest.successor_phase_id.is_some()
                || manifest.successor_title.is_some()
            {
                return Err(authority_error(
                    "amend-contract manifest requires contractPath, previous/new 64-hex digests and scenarioChanges, and no successor fields",
                ));
            }
        }
        ScopeAction::StartSuccessor => {
            if manifest
                .predecessor_closure_key
                .as_deref()
                .is_none_or(|k| !is_digest(k))
                || manifest
                    .successor_phase_id
                    .as_deref()
                    .is_none_or(str::is_empty)
                || manifest
                    .successor_title
                    .as_deref()
                    .is_none_or(str::is_empty)
                || manifest.contract_path.is_some()
                || manifest.previous_contract_digest.is_some()
                || manifest.new_contract_digest.is_some()
                || manifest.scenario_changes.is_some()
            {
                return Err(authority_error(
                    "start-successor manifest requires predecessorClosureKey, successorPhaseId and successorTitle, and no contract fields",
                ));
            }
        }
    }
    Ok(())
}

/// The operator-owned trust root. There is deliberately no flag or
/// environment override beyond the standard XDG/HOME locations.
/// Windows normally leaves `HOME` unset, so there the profile directory reported
/// by the operating system (not an environment variable) is the last resort.
pub fn allowed_signers_path() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| cfg!(windows).then(dirs_next::home_dir).flatten())
            .map(|home| home.join(".config"))
            .ok_or_else(|| authority_error("HOME is unset; cannot locate allowed signers"))?,
    };
    Ok(base.join(ALLOWED_SIGNERS_FILE))
}

/// Admission-time verification. Fails closed when the signers file or
/// `ssh-keygen` is unavailable.
pub fn verify(
    input: &ScopeAuthorityInput,
) -> Result<(ScopeAuthorityManifest, ScopeAuthorityRecord)> {
    let manifest = parse_manifest(&input.manifest_raw)?;
    let record = verify_payload(input, &manifest.approver)?;
    Ok((manifest, record))
}

/// Verify bytes already parsed and checked by a scope-specific admission path.
pub(crate) fn verify_payload(input: &ScopeAuthorityInput, approver: &str) -> Result<ScopeAuthorityRecord> {
    let path = allowed_signers_path()?;
    let signers = std::fs::read(&path).map_err(|error| {
        authority_error(format!("allowed signers {} unavailable ({error})", path.display()))
    })?;
    verify_with_policy(input, approver, SCOPE_AUTHORITY_NAMESPACE, &signers)
}

/// Verify the policy bytes whose hash is retained in the signed event. Copying
/// them into a private, exclusive file also avoids a trust-file swap between
/// hashing the policy and passing it to OpenSSH.
pub(crate) fn verify_with_policy(
    input: &ScopeAuthorityInput,
    principal: &str,
    namespace: &str,
    signers: &[u8],
) -> Result<ScopeAuthorityRecord> {
    if !input.signature.contains("BEGIN SSH SIGNATURE") {
        return Err(authority_error("signature is not an armored SSH signature"));
    }
    let policy_file = VerificationFile::new(signers)?;
    let signature_file = VerificationFile::new(input.signature.as_bytes())?;
    run_ssh_keygen_verify(&policy_file.0, principal, namespace, &signature_file.0, &input.manifest_raw)?;
    Ok(ScopeAuthorityRecord {
        manifest_sha256: sha256_hex(input.manifest_raw.as_bytes()),
        manifest_raw: input.manifest_raw.clone(),
        signature: input.signature.clone(),
        approver: principal.to_owned(),
        namespace: namespace.to_owned(),
        allowed_signers_sha256: sha256_hex(signers),
    })
}

struct VerificationFile(PathBuf);

impl VerificationFile {
    fn new(contents: &[u8]) -> Result<Self> {
        let path = std::env::temp_dir().join(format!("kbd-scope-{}", uuid::Uuid::new_v4()));
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        crate::platform::owner_only(&mut options);
        let mut file = options.open(&path)?;
        let guard = Self(path);
        file.write_all(contents)?;
        Ok(guard)
    }
}

impl Drop for VerificationFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run_ssh_keygen_verify(
    signers: &std::path::Path,
    principal: &str,
    namespace: &str,
    signature: &std::path::Path,
    manifest_raw: &str,
) -> Result<()> {
    let mut child = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-f"])
        .arg(signers)
        .args(["-I", principal, "-n", namespace, "-s"])
        .arg(signature)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            authority_error(format!(
                "ssh-keygen is unavailable ({error}); scope authority fails closed"
            ))
        })?;
    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| authority_error("ssh-keygen stdin unavailable"))?;
        stdin.write_all(manifest_raw.as_bytes())?;
        stdin.write_all(b"\n")?;
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(authority_error(format!(
        "SSH signature verification failed for principal {principal}: {}",
        if detail.is_empty() {
            "no detail".into()
        } else {
            detail
        }
    )))
}

pub(crate) use self::verify_payload as verify_detached;

/// Replay-time check: the stored record still names the manifest it hashes,
/// and the manifest still parses canonically. No process is spawned.
pub fn verify_record(record: &ScopeAuthorityRecord) -> Result<ScopeAuthorityManifest> {
    let manifest = parse_manifest(&record.manifest_raw)?;
    validate_detached_record(record, &manifest.approver)?;
    Ok(manifest)
}

pub(crate) fn validate_detached_record(record: &ScopeAuthorityRecord, approver: &str) -> Result<()> {
    verify_payload_record(record)?;
    if approver != record.approver {
        return Err(authority_error("stored scope authority approver mismatch"));
    }
    Ok(())
}

/// Verify the recorded bytes and namespace before replaying their typed payload.
pub(crate) fn verify_payload_record(record: &ScopeAuthorityRecord) -> Result<()> {
    if record.manifest_sha256 != sha256_hex(record.manifest_raw.as_bytes())
        || record.namespace != SCOPE_AUTHORITY_NAMESPACE
    {
        return Err(authority_error(
            "stored scope authority record does not match its manifest",
        ));
    }
    Ok(())
}
