//! Canonical admission for an operator-signed, ordered validation sequence.
//!
//! The CLI checks prepared bytes and launches the exact command. The journal
//! owns grant lineage, single use, and predecessor receipt ordering.

use crate::scope_authority;
use crate::{
    GateKind, GateOutcome, GateRun, LifecycleState, Result, RuntimeError, RuntimeState,
    ScopeAuthorityInput, ScopeAuthorityRecord, WorkStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

const GRANT_KIND: &str = "kbd.focused-grant/v1";
const SCOPE_PREFIX: &str = "focused:";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusedGrant {
    pub kind: String,
    pub project_id: String,
    pub run_id: String,
    pub phase_id: String,
    pub plan_revision: u64,
    pub contract_digest: String,
    pub scenario_id: String,
    pub scenario_digest: String,
    pub owner_change: String,
    pub owner_task: String,
    pub approver: String,
    pub nonce: String,
    pub prepared_root: String,
    pub input_digests: BTreeMap<String, String>,
    pub steps: Vec<FocusedStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusedStep {
    pub command_ref: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub executable_path: String,
    pub executable_sha256: String,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusedGrantRecord {
    pub manifest: FocusedGrant,
    pub authority: ScopeAuthorityRecord,
    /// Digest of the immediate predecessor, which may be the first recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_from: Option<String>,
    /// Recorded only for a build-only prerequisite so its native files can be joined to the real gate window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prerequisite_started_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Every position remains consumed, including when the gate has no finish.
    pub starts: BTreeMap<u32, String>,
}

fn refused(reason: impl Into<String>) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("focused validation: {}", reason.into()))
}

pub(crate) fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn digest_parts(parts: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_ref().as_bytes());
        hasher.update([0]);
    }
    format!("{:x}", hasher.finalize())
}

fn safe_absolute(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|component| !matches!(component, Component::ParentDir | Component::CurDir))
}

fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn resolve_cwd(root: &Path, cwd: &str) -> Option<PathBuf> {
    let candidate = Path::new(cwd);
    if cwd == "." {
        Some(root.to_owned())
    } else if safe_relative(candidate) {
        Some(root.join(candidate))
    } else if safe_absolute(candidate) && candidate.starts_with(root) {
        Some(candidate.to_owned())
    } else {
        None
    }
}

fn executable_token_matches(token: &str, path: &Path) -> bool {
    path == Path::new(token)
        || (safe_relative(Path::new(token))
            && path.file_name().and_then(|name| name.to_str()) == Some(token))
}

pub(crate) fn valid_env_key(key: &str) -> bool {
    key.bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

// `env` may replace the verified executable. Support `env -i` with an absolute
// delegate inside the prepared root whose bytes are pinned as a prepared input.
// Relative delegates, external interpreter paths and nested wrappers require
// separate launcher and artifact binding before they can use a focused grant.
fn validate_env_wrapper(manifest: &FocusedGrant, step: &FocusedStep) -> Result<()> {
    let executable = Path::new(&step.executable_path);
    if executable.file_name().and_then(|name| name.to_str()) != Some("env") {
        return Ok(());
    }
    let mut args = step.argv.iter().skip(1);
    if args.next().map(String::as_str) != Some("-i") {
        return Err(refused(
            "a focused env wrapper must clear the inherited environment",
        ));
    }
    let delegate = args
        .find(|arg| {
            !arg.split_once('=')
                .is_some_and(|(key, _)| valid_env_key(key))
        })
        .map(Path::new)
        .ok_or_else(|| refused("focused env wrapper has no delegated executable"))?;
    let root = Path::new(&manifest.prepared_root);
    let pinned = safe_absolute(delegate)
        && delegate.file_name().and_then(|name| name.to_str()) != Some("env")
        && delegate.strip_prefix(root).is_ok_and(|relative| {
            manifest
                .input_digests
                .keys()
                .any(|file| Path::new(file) == relative)
        });
    if !pinned {
        return Err(refused("a focused env wrapper requires an absolute delegated executable pinned under the prepared root"));
    }
    Ok(())
}

pub(crate) fn validate_manifest(manifest: &FocusedGrant) -> Result<()> {
    validate_steps(manifest, 2)
}

// A recovered prerequisite is the only signed operation with a single build position.
pub(crate) fn validate_steps(manifest: &FocusedGrant, minimum: usize) -> Result<()> {
    let root = Path::new(&manifest.prepared_root);
    if manifest.kind != GRANT_KIND
        || !is_id(&manifest.nonce)
        || !is_id(&manifest.scenario_id)
        || manifest.approver.trim().is_empty()
        || manifest.approver.chars().any(char::is_control)
        || !is_digest(&manifest.contract_digest)
        || !is_digest(&manifest.scenario_digest)
        || !safe_absolute(root)
        || root.parent().is_none()
        || manifest.prepared_root.contains('\0')
        || manifest.input_digests.is_empty()
        || manifest.steps.len() < minimum
        || u32::try_from(manifest.steps.len()).is_err()
    {
        return Err(refused(
            "invalid grant identity, prepared root, input set, or steps",
        ));
    }
    for (file, digest) in &manifest.input_digests {
        if !safe_relative(Path::new(file)) || file.contains('\0') || !is_digest(digest) {
            return Err(refused(
                "prepared inputs require safe relative paths and SHA-256 digests",
            ));
        }
    }
    let mut command_refs = BTreeSet::new();
    for step in &manifest.steps {
        let executable_path = Path::new(&step.executable_path);
        let env_valid = step
            .env
            .iter()
            .all(|(key, value)| valid_env_key(key) && !value.contains('\0'));
        if !is_id(&step.command_ref)
            || !command_refs.insert(&step.command_ref)
            || step
                .argv
                .first()
                .is_none_or(|token| !executable_token_matches(token, executable_path))
            || step.argv.iter().any(|arg| arg.contains('\0'))
            || !safe_absolute(executable_path)
            || step.executable_path.contains('\0')
            || !is_digest(&step.executable_sha256)
            || step.cwd.contains('\0')
            || resolve_cwd(root, &step.cwd).is_none()
            || !env_valid
        {
            return Err(refused(format!(
                "invalid focused command {}",
                step.command_ref
            )));
        }
        validate_env_wrapper(manifest, step)?;
    }
    Ok(())
}

fn parse_manifest(raw: &str) -> Result<FocusedGrant> {
    let value = scope_authority::parse_canonical_payload(raw)?;
    let manifest = serde_json::from_value(value)
        .map_err(|error| refused(format!("invalid manifest shape: {error}")))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

fn validate_live_binding(state: &RuntimeState, manifest: &FocusedGrant) -> Result<()> {
    if !matches!(
        state.lifecycle,
        LifecycleState::Ready | LifecycleState::Running
    ) {
        return Err(refused(
            "the run lifecycle does not allow focused execution",
        ));
    }
    let active = &state.active_path;
    if state.project_id != manifest.project_id
        || state.run_id != manifest.run_id
        || state.plan_revision != manifest.plan_revision
        || active.phase_id.as_deref() != Some(manifest.phase_id.as_str())
        || active.change_id.as_deref() != Some(manifest.owner_change.as_str())
        || active.task_id.as_deref() != Some(manifest.owner_task.as_str())
    {
        return Err(refused(
            "the active run, plan, phase or owner no longer matches the grant",
        ));
    }
    let owner = state
        .phases
        .get(&manifest.phase_id)
        .filter(|phase| !phase.legacy_read_only && phase.status == WorkStatus::InProgress)
        .and_then(|phase| phase.changes.get(&manifest.owner_change))
        .and_then(|change| change.tasks.get(&manifest.owner_task));
    if owner
        .is_none_or(|task| task.id != manifest.owner_task || task.status != WorkStatus::InProgress)
    {
        return Err(refused(
            "the named owner task is not an active existing item",
        ));
    }
    let binding = state
        .phase_closure
        .phases
        .get(&manifest.phase_id)
        .filter(|entry| entry.terminal.is_none())
        .and_then(|entry| entry.binding.as_ref())
        .ok_or_else(|| refused("the active phase has no open contract binding"))?;
    if binding.contract_digest != manifest.contract_digest
        || binding.plan_revision != manifest.plan_revision
        || binding.scenario_digests.get(&manifest.scenario_id) != Some(&manifest.scenario_digest)
    {
        return Err(refused(
            "the parent contract or scenario binding no longer matches the grant",
        ));
    }
    Ok(())
}

pub fn validate_current(state: &RuntimeState, record: &FocusedGrantRecord) -> Result<()> {
    validate_live_binding(state, &record.manifest)?;
    if record.recovered_from.is_some() {
        crate::focused_recovery::check_recovery_binding(state, record)?;
    }
    Ok(())
}

fn check_first_grant(state: &RuntimeState, manifest: &FocusedGrant) -> Result<()> {
    if state.focused_validation_grants.values().any(|other| {
        other.manifest.phase_id == manifest.phase_id
            && other.manifest.scenario_id == manifest.scenario_id
            && (!other.starts.is_empty()
                || other.manifest.contract_digest == manifest.contract_digest
                    && other.manifest.plan_revision == manifest.plan_revision)
    }) {
        return Err(refused(
            "the scenario already has a current or consumed grant",
        ));
    }
    check_ordinary_receipts(state, manifest)
}

pub(crate) fn check_ordinary_receipts(state: &RuntimeState, manifest: &FocusedGrant) -> Result<()> {
    let ordinary_scope = format!("scenario:{}:", manifest.scenario_id);
    let phase = Some(manifest.phase_id.as_str());
    if state
        .active_gates
        .values()
        .any(|gate| gate.phase_id.as_deref() == phase && gate.scope.starts_with(&ordinary_scope))
        || state.latest_gate_receipts.values().any(|receipt| {
            receipt.phase_id.as_deref() == phase && receipt.scope.starts_with(&ordinary_scope)
        })
    {
        return Err(refused(
            "ordinary scenario execution already started; a focused grant is first-use only",
        ));
    }
    Ok(())
}

fn lists_scenario(command: &Value, scenario: &str) -> bool {
    command["scenarioIds"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(scenario)))
}

fn report_path<'a>(argument: &'a str, cwd: &Path, root: &Path) -> Option<(&'a str, PathBuf)> {
    let (kind, file) = argument.split_once(':')?;
    if !matches!(kind, "json" | "message") {
        return None;
    }
    let file = Path::new(file);
    if safe_relative(file) {
        Some((kind, cwd.join(file)))
    } else if safe_absolute(file) && file.starts_with(root) && file != root {
        Some((kind, file.to_owned()))
    } else {
        None
    }
}

fn validate_variant(
    grant: &FocusedGrant,
    step: &FocusedStep,
    command: &Value,
    shared: bool,
    reports: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let root = Path::new(&grant.prepared_root);
    let prior = command["argv"]
        .as_array()
        .ok_or_else(|| refused("parent command has no argv"))?;
    let cwd =
        resolve_cwd(root, &step.cwd).ok_or_else(|| refused("command cwd escaped prepared root"))?;
    let prior_cwd = command["cwd"].as_str().unwrap_or(".");
    if resolve_cwd(root, prior_cwd).as_ref() != Some(&cwd) || prior.len() != step.argv.len() {
        return Err(refused(format!(
            "{} changed parent argv length or cwd",
            step.command_ref
        )));
    }
    let mut narrowed = false;
    for (index, (old, new)) in prior.iter().zip(&step.argv).enumerate() {
        let old = old
            .as_str()
            .ok_or_else(|| refused("parent argv must contain strings"))?;
        if index == 0 {
            if !executable_token_matches(old, Path::new(&step.executable_path)) {
                return Err(refused(format!(
                    "{} changed parent executable",
                    step.command_ref
                )));
            }
            continue;
        }
        let flag = prior[index - 1].as_str();
        if flag == Some("--tags") && shared && new == &format!("({old}) and @{}", grant.scenario_id)
        {
            narrowed = true;
        } else if flag == Some("--format")
            && (old.starts_with("json:") || old.starts_with("message:"))
        {
            let (kind, file) = report_path(new, &cwd, root)
                .ok_or_else(|| refused("report path escaped prepared root"))?;
            if old.split_once(':').map(|(prior_kind, _)| prior_kind) != Some(kind)
                || !reports.insert(file)
            {
                return Err(refused(
                    "report format changed or a report output was reused",
                ));
            }
        } else if old != new {
            return Err(refused(format!(
                "{} changed an unscoped parent argument",
                step.command_ref
            )));
        }
    }
    if shared && !narrowed {
        return Err(refused(format!(
            "{} must narrow its shared selector to the signed scenario",
            step.command_ref
        )));
    }
    Ok(())
}

pub(crate) fn verify_snapshot(grant: &FocusedGrant, snapshot: &str) -> Result<()> {
    if sha256(snapshot.as_bytes()) != grant.contract_digest {
        return Err(refused(
            "snapshot bytes do not match the canonical contract binding",
        ));
    }
    let contract: Value = serde_json::from_str(snapshot)
        .map_err(|error| refused(format!("invalid parent snapshot: {error}")))?;
    let identity = &contract["identity"];
    if contract["contractVersion"].as_str() != Some("2")
        || contract["kind"].as_str() != Some("kbd.adopted-contract")
        || identity["projectId"].as_str() != Some(grant.project_id.as_str())
        || identity["runId"].as_str() != Some(grant.run_id.as_str())
        || identity["phaseId"].as_str() != Some(grant.phase_id.as_str())
    {
        return Err(refused(
            "snapshot is not the version 2 contract for the requested parent",
        ));
    }
    let scenarios = contract["scenarioMatrix"]
        .as_array()
        .ok_or_else(|| refused("parent has no scenario matrix"))?;
    let mut matching = scenarios
        .iter()
        .filter(|scenario| scenario["id"].as_str() == Some(grant.scenario_id.as_str()));
    let scenario = matching
        .next()
        .ok_or_else(|| refused("scenario not found in the parent matrix"))?;
    let exact_owner = format!("{}/{}", grant.owner_change, grant.owner_task);
    if matching.next().is_some()
        || scenario["ownerTask"]
            .as_str()
            .is_none_or(|owner| owner != grant.owner_task && owner != exact_owner)
    {
        return Err(refused(
            "parent scenario owner or identity does not match the grant",
        ));
    }
    let scenario_bytes = serde_jcs::to_string(scenario)
        .map_err(|error| refused(format!("cannot normalize parent scenario: {error}")))?;
    if sha256(format!("{scenario_bytes}\n").as_bytes()) != grant.scenario_digest {
        return Err(refused(
            "parent scenario bytes do not match the canonical scenario binding",
        ));
    }
    let control_ref = scenario["negativeControl"]["commandRef"]
        .as_str()
        .ok_or_else(|| refused("parent scenario has no declared negative control"))?;
    let commands = contract["boundaryPacket"]["commands"]
        .as_array()
        .ok_or_else(|| refused("parent has no declared boundary commands"))?;
    let assigned = commands
        .iter()
        .filter(|command| lists_scenario(command, &grant.scenario_id));
    if assigned
        .clone()
        .filter(|command| command["kind"].as_str() == Some("scenario"))
        .count()
        != 1
    {
        return Err(refused(
            "a focused scenario requires exactly one case command mapped by the parent",
        ));
    }
    for prerequisite in
        assigned.filter(|command| matches!(command["kind"].as_str(), Some("build" | "run")))
    {
        if !grant
            .steps
            .iter()
            .any(|step| Some(step.command_ref.as_str()) == prerequisite["id"].as_str())
        {
            return Err(refused(
                "grant omits a prerequisite explicitly mapped to the scenario",
            ));
        }
    }
    let mut previous = None;
    let mut reports = BTreeSet::new();
    for (index, step) in grant.steps.iter().enumerate() {
        let mut matches = commands
            .iter()
            .enumerate()
            .filter(|(_, command)| command["id"].as_str() == Some(step.command_ref.as_str()));
        let (position, command) = matches
            .next()
            .ok_or_else(|| refused(format!("{} is not a parent command", step.command_ref)))?;
        if matches.next().is_some() || previous.is_some_and(|prior| prior >= position) {
            return Err(refused("focused commands must retain unique parent order"));
        }
        previous = Some(position);
        let kind = command["kind"].as_str();
        let last = index + 1 == grant.steps.len();
        let case = index + 2 == grant.steps.len();
        let scoped = lists_scenario(command, &grant.scenario_id);
        let own_scenarios = command["scenarioIds"].as_array();
        let mut shared = own_scenarios.is_some_and(|ids| ids.len() > 1);
        let correct_kind = if last {
            shared |= scenarios.iter().any(|other| {
                other["id"] != scenario["id"]
                    && other["negativeControl"]["commandRef"].as_str() == Some(control_ref)
            });
            kind == Some("negativeControl")
                && step.command_ref == control_ref
                && (own_scenarios.is_none_or(Vec::is_empty) || scoped)
        } else if case {
            kind == Some("scenario") && scoped
        } else {
            shared = false;
            matches!(kind, Some("build" | "run"))
                && (own_scenarios.is_none_or(Vec::is_empty) || scoped)
        };
        if !correct_kind {
            return Err(refused("grant must contain the scenario's prerequisites, case, and negative control in order"));
        }
        validate_variant(grant, step, command, shared, &mut reports)?;
    }
    Ok(())
}

pub fn prepare_grant(
    state: &RuntimeState,
    authority: &ScopeAuthorityInput,
    snapshot: &str,
) -> Result<FocusedGrantRecord> {
    let manifest = parse_manifest(&authority.manifest_raw)?;
    validate_live_binding(state, &manifest)?;
    check_first_grant(state, &manifest)?;
    verify_snapshot(&manifest, snapshot)?;
    let authority = scope_authority::verify_payload(authority, &manifest.approver)?;
    Ok(FocusedGrantRecord {
        manifest,
        authority,
        recovered_from: None,
        prerequisite_started_at: None,
        starts: BTreeMap::new(),
    })
}

pub fn apply_grant(state: &mut RuntimeState, record: &FocusedGrantRecord) -> Result<()> {
    scope_authority::verify_payload_record(&record.authority)?;
    let manifest = parse_manifest(&record.authority.manifest_raw)?;
    if manifest != record.manifest
        || manifest.approver != record.authority.approver
        || record.recovered_from.is_some()
        || record.prerequisite_started_at.is_some()
        || !record.starts.is_empty()
    {
        return Err(refused(
            "the recorded grant does not match the admitted signed manifest",
        ));
    }
    validate_live_binding(state, &manifest)?;
    check_first_grant(state, &manifest)?;
    state
        .focused_validation_grants
        .insert(record.authority.manifest_sha256.clone(), record.clone());
    Ok(())
}

/// The focused scope contains the immutable grant digest and zero-based ordered position.
pub fn parse_scope(scope: &str) -> Result<Option<(&str, u32)>> {
    let Some(remainder) = scope.strip_prefix(SCOPE_PREFIX) else {
        return Ok(None);
    };
    let (digest, slot) = remainder
        .split_once(':')
        .ok_or_else(|| refused("expected focused:<grant-sha256>:<position>"))?;
    let position = slot
        .parse::<u32>()
        .map_err(|_| refused("invalid focused position"))?;
    if !is_digest(digest) || position.to_string() != slot {
        return Err(refused("invalid focused grant digest or position"));
    }
    Ok(Some((digest, position)))
}

fn check_ordinary_start(state: &RuntimeState, gate: &GateRun) -> Result<()> {
    let Some((scenario, _)) = gate
        .scope
        .strip_prefix("scenario:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return Ok(());
    };
    let Some(phase) = gate.phase_id.as_deref() else {
        return Ok(());
    };
    let binding = state
        .phase_closure
        .phases
        .get(phase)
        .and_then(|entry| entry.binding.as_ref());
    if state.focused_validation_grants.values().any(|record| {
        let grant = &record.manifest;
        if grant.run_id != state.run_id || grant.phase_id != phase || grant.scenario_id != scenario
        {
            return false;
        }
        record
            .starts
            .values()
            .any(|id| state.active_gates.contains_key(id))
            || binding.is_some_and(|binding| {
                grant.plan_revision == state.plan_revision
                    && grant.contract_digest == binding.contract_digest
                    && binding.scenario_digests.get(scenario) == Some(&grant.scenario_digest)
            })
    }) {
        return Err(refused(
            "the current signed focus owns this scenario's gate positions",
        ));
    }
    Ok(())
}

/// Reserve one exact command atomically in the same reduction as its gate start.
pub fn admit_start(state: &mut RuntimeState, gate: &GateRun) -> Result<()> {
    let Some((digest, position)) = parse_scope(&gate.scope)? else {
        return check_ordinary_start(state, gate);
    };
    let record = state
        .focused_validation_grants
        .get(digest)
        .ok_or_else(|| refused("focused grant has not been admitted"))?;
    validate_current(state, record)?;
    check_ordinary_receipts(state, &record.manifest)?;
    let step = record
        .manifest
        .steps
        .get(position as usize)
        .ok_or_else(|| refused("focused position is outside the grant"))?;
    if record.starts.len() != position as usize || record.starts.contains_key(&position) {
        return Err(refused(
            "focused position is already spent or its predecessor has not started",
        ));
    }
    let argv_digest = digest_parts(&step.argv);
    let source = gate.source_revision.to_string();
    let gate_id = digest_parts([
        state.project_id.as_str(),
        state.run_id.as_str(),
        "Integration",
        gate.scope.as_str(),
        source.as_str(),
        argv_digest.as_str(),
    ]);
    let executable = Path::new(&step.executable_path)
        .file_name()
        .and_then(|name| name.to_str());
    if gate.kind != GateKind::Integration
        || gate.phase_id.as_deref() != Some(record.manifest.phase_id.as_str())
        || executable != Some(gate.executable.as_str())
        || gate.worktree != record.manifest.prepared_root
        || gate.command_sha256 != argv_digest
        || gate.id != gate_id
    {
        return Err(refused(
            "gate start does not match the signed executable, argv, phase or prepared root",
        ));
    }
    if let Some(prior) = position.checked_sub(1) {
        let prior_scope = format!("{SCOPE_PREFIX}{digest}:{prior}");
        let prior_id = record
            .starts
            .get(&prior)
            .ok_or_else(|| refused("focused predecessor has no recorded start"))?;
        let completed = state
            .latest_gate_receipts
            .get(&format!("integration:{prior_scope}"));
        if completed.is_none_or(|receipt| {
            receipt.gate_id != *prior_id
                || receipt.scope != prior_scope
                || receipt.kind != GateKind::Integration
                || receipt.phase_id.as_deref() != Some(record.manifest.phase_id.as_str())
                || receipt.outcome != GateOutcome::Passed
                || receipt.exit_code != Some(0)
        }) || state.active_gates.contains_key(prior_id)
        {
            return Err(refused(
                "focused predecessor has no successful settled receipt",
            ));
        }
    }
    let record = state
        .focused_validation_grants
        .get_mut(digest)
        .ok_or_else(|| refused("focused grant has not been admitted"))?;
    if record.manifest.steps.len() == 1 {
        record.prerequisite_started_at = Some(gate.started_at);
    }
    record.starts.insert(position, gate.id.clone());
    Ok(())
}
