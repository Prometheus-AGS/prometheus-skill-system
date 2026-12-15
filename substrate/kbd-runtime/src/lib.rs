use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use fs2::FileExt;
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;
use uuid::Uuid;

use project_document::ProjectDocument;

pub mod advisory;
mod authority;
pub mod change_identity;
pub mod evidence_admission;
pub mod focused_recovery;
pub mod focused_validation;
mod frozen_repair;
pub mod operator_exit;
pub mod phase_closure;
pub mod platform;
pub mod project_document;
pub mod recovery_attestation;
pub mod registry;
pub mod rollout;
pub mod scope_authority;
mod receipt_kernel;
mod solo_recovery;
pub mod scenario_admission;
pub mod scenario_observation;
mod task_handoff;
pub mod validation_freeze;

pub use phase_closure::{
    ContractBinding, ContractBindingInput, PhaseCloseInput, PhaseClosure, PhaseClosureRegistry,
    PhaseDisposition, PhaseDispositionView, ScenarioOutcome,
};
pub use scope_authority::{ScopeAuthorityInput, ScopeAuthorityRecord};

#[cfg(test)]
mod live_certification_proof;
#[cfg(test)]
mod live_migration_proof;

pub const EVENT_SCHEMA_VERSION: &str = "2";
pub const AUDIT_GIT_REF: &str = "refs/heads/audit/kbd";
const COMPATIBILITY_PROJECTION_CONTRACT_VERSION: u64 = 2;
const FOLDED_CHECKPOINT_SCHEMA_VERSION: &str = "3";

fn unresolved_conflict_count(state: &KbdStateV2) -> usize {
    state
        .conflicts
        .values()
        .filter(|conflict| conflict.resolved_by_event_id.is_none())
        .count()
}

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("scenario admission conflict: {reason}")]
    ScenarioConflict { reason: String, readiness: Box<scenario_admission::Readiness> },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid event JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("runtime has not been initialized")]
    NotInitialized,
    #[error("runtime is already initialized")]
    AlreadyInitialized,
    #[error("expected revision {expected}, current revision is {actual}")]
    RevisionConflict { expected: u64, actual: u64 },
    #[error("causal frontier conflict: supplied {supplied:?}, current {current:?}")]
    FrontierConflict {
        supplied: CausalFrontier,
        current: CausalFrontier,
    },
    #[error("event integrity check failed at revision {revision}")]
    Integrity { revision: u64 },
    #[error("event signature check failed at revision {revision}: {reason}")]
    Signature { revision: u64, reason: String },
    #[error("event signer {0} is not enrolled")]
    UnknownSigner(String),
    #[error("event signer {0} has been revoked")]
    RevokedSigner(String),
    #[error("event chain is broken at revision {revision}")]
    CausalChain { revision: u64 },
    #[error("duplicate event id {0}")]
    DuplicateEvent(String),
    #[error("duplicate command id {0}")]
    DuplicateCommand(String),
    #[error("invalid lifecycle transition from {from:?} to {to:?}")]
    InvalidTransition {
        from: LifecycleState,
        to: LifecycleState,
    },
    #[error("plan revision mismatch: supplied {supplied}, current {current}")]
    PlanRevision { supplied: u64, current: u64 },
    #[error("command targets project {supplied}, runtime project is {current}")]
    ProjectMismatch { supplied: String, current: String },
    #[error("command targets run {supplied}, runtime run is {current}")]
    RunMismatch { supplied: String, current: String },
    #[error("a non-empty reason is required")]
    ReasonRequired,
    #[error("invalid compatibility state: {0}")]
    InvalidState(String),
    #[error("{kind} {id} was not found")]
    WorkItemNotFound { kind: &'static str, id: String },
    #[error("{kind} {id} already exists")]
    WorkItemExists { kind: &'static str, id: String },
    #[error("work item {item_id} cannot transition from {from:?} to {to:?}")]
    InvalidWorkTransition {
        item_id: String,
        from: WorkStatus,
        to: WorkStatus,
    },
    #[error("claim scope {scope} is held by {holder_id}; refresh frontier {frontier:?} and rebase before retrying")]
    ClaimBlocked {
        scope: String,
        holder_id: String,
        frontier: CausalFrontier,
    },
    #[error("replica {replica_id} is read-only: {reason}")]
    ReplicaReadOnly { replica_id: String, reason: String },
    #[error("replica must halt writes intersecting {scope}; winner {winner_event_id}, frontier {frontier:?}; rebase manually before retrying")]
    ReplicaRebaseRequired {
        scope: String,
        winner_event_id: String,
        frontier: CausalFrontier,
    },
    #[error("phase {phase_id} is already closed (closureKey {existing_key}); a closed phase is immutable")]
    PhaseAlreadyClosed {
        phase_id: String,
        existing_key: String,
    },
    #[error("phase {phase_id} is contract-bound and refuses: {operation}")]
    ContractBoundPhase { phase_id: String, operation: String },
    #[error("phase {phase_id} close refused: {reason}")]
    PhaseCloseRefused { phase_id: String, reason: String },
    #[error("scope authority refused: {0}")]
    ScopeAuthority(String),
}

pub type Result<T> = std::result::Result<T, RuntimeError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitAuditExport {
    pub ref_name: String,
    pub tree_path: String,
    pub commit_id: String,
    pub event_count: u64,
    pub sha256: String,
    pub unchanged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Ready,
    Running,
    PauseRequested,
    Paused,
    Blocked,
    Completed,
    Cancelled,
    Failed,
}

impl LifecycleState {
    pub fn is_suspended(&self) -> bool {
        matches!(self, Self::PauseRequested | Self::Paused | Self::Blocked)
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Operator,
    Harness,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Active,
    Revoked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
    pub device_id: String,
    pub key_id: String,
    pub public_key: String,
    pub status: DeviceStatus,
    pub enrolled_at_revision: u64,
    pub revoked_at_revision: Option<u64>,
}

const ENROLLMENT_HINT: &str = "run `prometheus kbd device identity` and ask a project operator to enroll this key (`prometheus kbd device enroll`, adding `--operator` for run lifecycle and enrolling others), or restore an existing enrolled key";

/// The public half of a machine's signing key, as shared with an operator for enrollment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdentity {
    pub device_id: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone)]
pub struct DeviceSigner {
    key_id: String,
    public_key: String,
    signing_key: SigningKey,
}

impl DeviceSigner {
    pub fn generate() -> Self {
        let signing_key = SigningKey::generate(&mut OsRng);
        Self::from_signing_key(signing_key)
    }

    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        Self::from_signing_key(SigningKey::from_bytes(bytes))
    }

    fn from_signing_key(signing_key: SigningKey) -> Self {
        let public = signing_key.verifying_key().to_bytes();
        Self {
            key_id: format!("ed25519:{:x}", Sha256::digest(public)),
            public_key: BASE64.encode(public),
            signing_key,
        }
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    /// Sign arbitrary bytes with this device's Ed25519 key, base64-encoded.
    /// Exposed for callers outside the committed-event log (e.g. signing a
    /// P2P gossip envelope) that want the same device identity `Event`
    /// signing already uses, without duplicating key material handling.
    pub fn sign_base64(&self, message: &[u8]) -> String {
        BASE64.encode(self.signing_key.sign(message).to_bytes())
    }
}

/// Verify an Ed25519 signature against a base64-encoded public key, for
/// callers that only have a candidate `signer_key_id`/public key (e.g. from
/// `DeviceRecord`) and message bytes — not a full `Event` to run
/// `Event::verify_signature`'s revocation-aware path over.
pub fn verify_ed25519_signature(
    public_key_base64: &str,
    message: &[u8],
    signature_base64: &str,
) -> bool {
    let Ok(public_bytes) = BASE64.decode(public_key_base64) else {
        return false;
    };
    let Ok(public_array) = <[u8; 32]>::try_from(public_bytes.as_slice()) else {
        return false;
    };
    let Ok(verifying_key) = VerifyingKey::from_bytes(&public_array) else {
        return false;
    };
    let Ok(signature_bytes) = BASE64.decode(signature_base64) else {
        return false;
    };
    let Ok(signature) = Signature::from_slice(&signature_bytes) else {
        return false;
    };
    verifying_key.verify(message, &signature).is_ok()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDeviceKey {
    schema_version: String,
    key_id: String,
    private_key: String,
}

fn stored_device_key(signer: &DeviceSigner) -> StoredDeviceKey {
    StoredDeviceKey {
        schema_version: "1".into(),
        key_id: signer.key_id.clone(),
        private_key: BASE64.encode(signer.signing_key.to_bytes()),
    }
}

fn signer_from_stored(stored: StoredDeviceKey) -> Result<DeviceSigner> {
    if stored.schema_version != "1" {
        return Err(RuntimeError::InvalidState(format!(
            "unsupported stored device key schema {}",
            stored.schema_version
        )));
    }
    let bytes = BASE64
        .decode(stored.private_key)
        .map_err(|error| RuntimeError::InvalidState(error.to_string()))?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|_| {
        RuntimeError::InvalidState("stored Ed25519 key must contain 32 bytes".into())
    })?;
    let signer = DeviceSigner::from_bytes(&bytes);
    if signer.key_id != stored.key_id {
        return Err(RuntimeError::InvalidState(
            "stored device key id does not match the private key".into(),
        ));
    }
    Ok(signer)
}

fn load_device_key(path: &Path) -> Result<DeviceSigner> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(RuntimeError::InvalidState(format!(
            "{} must be a regular, non-symlink device key file",
            path.display()
        )));
    }
    #[cfg(unix)]
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(RuntimeError::InvalidState(format!(
            "{} must not be readable, writable, or executable by group or other users (use mode 0600)",
            path.display()
        )));
    }
    signer_from_stored(serde_json::from_reader(File::open(path)?)?)
}

fn managed_device_key_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs_next::home_dir().map(|home| home.join(".config")))
        .map(|config| config.join("sovereign-sync").join("device-key.json"))
}

pub fn ensure_device_key_file(path: &Path) -> Result<DeviceSigner> {
    if path.exists() {
        return load_device_key(path);
    }
    let parent = path.parent().ok_or_else(|| {
        RuntimeError::InvalidState(format!("{} has no parent directory", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let signer = DeviceSigner::generate();
    let stored = stored_device_key(&signer);
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    match options.open(path) {
        Ok(mut file) => {
            serde_json::to_writer_pretty(&mut file, &stored)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            crate::platform::sync_directory(parent)?;
            Ok(signer)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => load_device_key(path),
        Err(error) => Err(error.into()),
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    pub kind: ActorKind,
    pub id: String,
    pub device: String,
    pub harness: String,
    pub session: String,
}

impl Actor {
    pub fn operator(id: impl Into<String>, harness: impl Into<String>) -> Self {
        Self {
            kind: ActorKind::Operator,
            id: id.into(),
            device: device_identity(),
            harness: harness.into(),
            session: std::env::var("CODEX_THREAD_ID")
                .or_else(|_| std::env::var("CLAUDE_SESSION_ID"))
                .unwrap_or_else(|_| "unknown".into()),
        }
    }
}

fn device_identity() -> String {
    std::env::var("PROMETHEUS_DEVICE_ID")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown-device".into())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub reason: String,
    pub previous_state: LifecycleState,
    pub last_completed: Option<String>,
    pub exact_next_work: Option<String>,
    pub decisions: Vec<String>,
    pub blockers: Vec<String>,
    pub dirty_work_summary: Option<String>,
    pub plan_revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Copy, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CompletionDimension {
    Implementation,
    Evidence,
    Certification,
    Publication,
}

impl CompletionDimension {
    fn all() -> [Self; 4] {
        [
            Self::Implementation,
            Self::Evidence,
            Self::Certification,
            Self::Publication,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    Pending,
    InProgress,
    Blocked,
    Complete,
    Cancelled,
}

impl WorkStatus {
    fn is_complete(&self) -> bool {
        matches!(self, Self::Complete)
    }

    fn is_terminal(&self) -> bool {
        matches!(self, Self::Complete | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub completed: u64,
    pub total: u64,
    pub status: WorkStatus,
    pub summary: Option<String>,
    pub blockers: Vec<String>,
}

impl Completion {
    fn not_tracked() -> Self {
        Self {
            completed: 0,
            total: 0,
            status: WorkStatus::Pending,
            summary: None,
            blockers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub sequence: u64,
    pub status: WorkStatus,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub sequence: u64,
    pub status: WorkStatus,
    pub implementation_status: WorkStatus,
    pub tasks: BTreeMap<String, Task>,
    /// Change ids that must be complete before this change is eligible in an
    /// outcome-first phase. Absent from serialized form when empty so events
    /// written before this field existed keep their bytes and hashes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub sequence: u64,
    pub status: WorkStatus,
}

/// Aggregate implementation history imported from a legacy phase ledger.
///
/// Legacy ledgers sometimes retained only N/N counters while their change rows
/// were absent or incomplete. Keeping the baseline in canonical state lets
/// later change events contribute deltas without erasing that history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyCompletionBaseline {
    pub completed: u64,
    pub total: u64,
    #[serde(default)]
    pub imported_change_statuses: BTreeMap<String, WorkStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Phase {
    pub id: String,
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub parent_phase_id: Option<String>,
    pub status: WorkStatus,
    pub stages: BTreeMap<String, Stage>,
    pub changes: BTreeMap<String, Change>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_completion_baseline: Option<LegacyCompletionBaseline>,
    pub legacy_read_only: bool,
    /// Opt-in: the phase is scoped to one useful outcome and resume prefers
    /// eligible pending work over blocked work. Never set on existing phases.
    #[serde(default, skip_serializing_if = "is_false")]
    pub outcome_first: bool,
    /// One-line statement of the user outcome this phase must prove.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

impl Phase {
    /// True when every change this change depends on is terminal. A
    /// dependency that names no registered change is unresolved, so a typo
    /// cannot make dependent work look eligible.
    pub fn dependencies_resolved(&self, change: &Change) -> bool {
        change.depends_on.iter().all(|dependency| {
            self.changes
                .get(dependency)
                .is_some_and(|required| required.implementation_status.is_terminal())
        })
    }

    /// Non-terminal blocked changes in ledger order.
    pub fn blocked_change_ids(&self) -> Vec<String> {
        let mut blocked = self
            .changes
            .values()
            .filter(|change| change.implementation_status == WorkStatus::Blocked)
            .collect::<Vec<_>>();
        blocked.sort_by(|left, right| {
            left.sequence
                .cmp(&right.sequence)
                .then_with(|| left.id.cmp(&right.id))
        });
        blocked.into_iter().map(|change| change.id.clone()).collect()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivePath {
    #[serde(default)]
    pub phase_path: Vec<String>,
    pub phase_id: Option<String>,
    pub stage_id: Option<String>,
    pub change_id: Option<String>,
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubmodulePin {
    pub path: String,
    pub child_project_id: String,
    pub gitlink_sha: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReplicaCommitStatus {
    Current,
    AheadOfMe,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubmoduleChildStatus {
    Current,
    AheadOfParent,
    Diverged,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaView {
    pub replica_id: String,
    pub local_head: Option<String>,
    pub active_path_status: ReplicaCommitStatus,
    pub submodules: BTreeMap<String, SubmoduleChildStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub id: String,
    pub summary: String,
    pub plan_revision: u64,
    pub supersedes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    pub id: String,
    pub summary: String,
    pub resolved: bool,
    pub resolution: Option<String>,
    /// Stable identity of the underlying problem, shared by repeat attempts.
    /// Blockers without one are never counted by the advisory reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<BlockerClass>,
    /// Reference to the evidence this attempt produced (a path, receipt id or
    /// digest). Two attempts with the same reference learned nothing new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
}

/// What kind of obstacle a blocker is. Waits are never failed attempts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum BlockerClass {
    /// The product behavior under change failed.
    Product,
    /// Environment, toolchain or release setup failed.
    Setup,
    /// The fixture, oracle or runner failed; the product result is unknown.
    Measurement,
    /// The next step needs an authority the agent does not hold.
    Authority,
    /// Waiting for an approval that has been requested.
    ApprovalWait,
    /// Waiting for a resource, such as a build that is still running.
    ResourceWait,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryKind {
    Task,
    Change,
    Phase,
    /// Retired in 1.12 with the zeespec skills. Kept only so signed journals
    /// recorded by 1.11.x still replay; new receipts of this kind are refused.
    Zeespec,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryEdge {
    Before,
    After,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryOutcome {
    Pass,
    Repaired,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryReceipt {
    pub id: String,
    pub boundary: BoundaryKind,
    pub edge: BoundaryEdge,
    pub subject: String,
    pub phase_id: Option<String>,
    pub change_id: Option<String>,
    pub task_id: Option<String>,
    pub source_revision: u64,
    pub position: String,
    pub exact_signal: String,
    pub outcome: BoundaryOutcome,
    #[serde(default)]
    pub findings: Vec<String>,
    #[serde(default)]
    pub repaired_projections: Vec<String>,
    pub observed_at: DateTime<Utc>,
}

impl BoundaryReceipt {
    fn obligation_key(&self) -> String {
        format!("{:?}:{}", self.boundary, self.subject).to_ascii_lowercase()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryObligation {
    pub key: String,
    pub receipt_id: String,
    pub boundary: BoundaryKind,
    pub subject: String,
    pub source_revision: u64,
    pub exact_signal: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum GateKind {
    CompilerCheck,
    Integration,
    Certification,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GateOutcome {
    Passed,
    Failed,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GateRun {
    pub id: String,
    pub kind: GateKind,
    pub scope: String,
    pub phase_id: Option<String>,
    pub source_revision: u64,
    pub executable: String,
    pub command_sha256: String,
    pub worktree: String,
    pub target_dir: Option<String>,
    pub sccache_available: bool,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GateReceipt {
    pub gate_id: String,
    pub kind: GateKind,
    pub scope: String,
    pub phase_id: Option<String>,
    pub source_revision: u64,
    pub outcome: GateOutcome,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub finished_at: DateTime<Utc>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusedChildDisposition {
    pub gate_id: String,
    pub outcome: String,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClaimMode {
    Shared,
    Exclusive,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClaimRecord {
    pub claim_id: String,
    pub scope: String,
    pub replica_id: String,
    pub holder_id: String,
    pub mode: ClaimMode,
    pub expires_at: DateTime<Utc>,
    pub monotonic_token: u64,
    pub acquired_event_id: String,
    pub last_event_id: String,
    pub released: bool,
}

impl ClaimRecord {
    pub fn active_at(&self, now: DateTime<Utc>) -> bool {
        !self.released && self.expires_at > now
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    Phase,
    Lifecycle,
    ActivePath,
    Completion,
    Decision,
    Blocker,
    Claim,
    SubmodulePin,
    Fold,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictCandidate {
    pub event_id: String,
    pub replica_id: String,
    pub lamport: u64,
    pub actor_id: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRecord {
    pub id: String,
    pub slot: String,
    pub kind: ConflictKind,
    pub candidates: Vec<ConflictCandidate>,
    pub winner_event_id: String,
    pub resolved_by_event_id: Option<String>,
    pub resolution_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum EventKind {
    RunInitialized {
        initial_state: LifecycleState,
        exact_next_work: Option<String>,
        plan_revision: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_run_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    LifecycleTransition {
        from: LifecycleState,
        to: LifecycleState,
        reason: String,
    },
    CheckpointCreated {
        checkpoint: Checkpoint,
    },
    PauseCheckpointed {
        checkpoint: Checkpoint,
    },
    PlanRevised {
        from_revision: u64,
        to_revision: u64,
        reason: String,
        superseded_next_work: Option<String>,
        exact_next_work: Option<String>,
    },
    LegacyStateImported {
        phases: BTreeMap<String, Phase>,
        active_path: ActivePath,
        completion: BTreeMap<CompletionDimension, Completion>,
        decisions: BTreeMap<String, Decision>,
        blockers: BTreeMap<String, Blocker>,
    },
    PhaseDefined {
        phase: Phase,
    },
    PhaseTransitioned {
        phase_id: String,
        from: WorkStatus,
        to: WorkStatus,
    },
    StageEntered {
        phase_id: String,
        stage: Stage,
    },
    StageTransitioned {
        phase_id: String,
        stage_id: String,
        from: WorkStatus,
        to: WorkStatus,
    },
    ChangeRegistered {
        phase_id: String,
        change: Change,
    },
    ChangeIdentityRepaired {
        repair: change_identity::RepairRecord,
    },
    ChangeTransitioned {
        phase_id: String,
        change_id: String,
        from: WorkStatus,
        to: WorkStatus,
    },
    TaskRegistered {
        phase_id: String,
        change_id: String,
        task: Task,
    },
    TaskTransitioned {
        phase_id: String,
        change_id: String,
        task_id: String,
        from: WorkStatus,
        to: WorkStatus,
        summary: Option<String>,
    },
    TaskHandoffReconciled {
        proof: Box<ScopeAuthorityRecord>,
    },
    ActivePathChanged {
        active_path: ActivePath,
        exact_next_work: Option<String>,
    },
    CompletionUpdated {
        dimension: CompletionDimension,
        completion: Completion,
    },
    DecisionRecorded {
        decision: Decision,
    },
    BlockerRecorded {
        blocker: Blocker,
    },
    BlockerCleared {
        blocker_id: String,
        resolution: String,
    },
    BoundaryReceiptRecorded {
        receipt: BoundaryReceipt,
    },
    ValidationFrozen {
        freeze: validation_freeze::ValidationFreeze,
    },
    FocusedValidationAuthorized {
        grant: focused_validation::FocusedGrantRecord,
    },
    FocusedValidationRecovered {
        recovery: Box<focused_recovery::RecoveryRecord>,
    },
    GateStarted {
        gate: GateRun,
    },
    FrozenRepairGateStarted {
        gate: GateRun,
        proof: validation_freeze::FrozenRepairProof,
    },
    GateFinished {
        receipt: GateReceipt,
    },
    ObservedValidationFinished {
        receipt: GateReceipt,
        observed_child: FocusedChildDisposition,
        capture: scenario_observation::CheckerCapture,
    },
    ScenarioDecisionRecorded { decision: Box<scenario_admission::Decision> },
    FocusedValidationFinished {
        receipt: GateReceipt,
        observed_child: FocusedChildDisposition,
    },
    ClaimAcquired {
        claim_id: String,
        scope: String,
        holder_id: String,
        mode: ClaimMode,
        expires_at: DateTime<Utc>,
        monotonic_token: u64,
    },
    ClaimRenewed {
        claim_id: String,
        expires_at: DateTime<Utc>,
        monotonic_token: u64,
    },
    ClaimReleased {
        claim_id: String,
        monotonic_token: u64,
    },
    SubmodulePinRecorded {
        pin: SubmodulePin,
    },
    DeviceEnrolled {
        device: DeviceRecord,
    },
    DeviceRevoked {
        key_id: String,
        reason: String,
    },
    DeviceKeyRotated {
        previous_key_id: String,
        replacement: DeviceRecord,
    },
    /// An operator granted co-operator authority to an enrolled device.
    OperatorGranted {
        key_id: String,
    },
    ConflictRecorded {
        conflict: ConflictRecord,
    },
    ConflictResolved {
        conflict_id: String,
        winner_event_id: String,
        reason: String,
    },
    PhaseContractBound {
        phase_id: String,
        binding: Box<ContractBinding>,
    },
    PhaseDispositionRecorded {
        phase_id: String,
        closure: Box<PhaseClosure>,
    },
    PhaseSuccessorStarted {
        predecessor_phase_id: String,
        phase: Box<Phase>,
        active_path: Box<ActivePath>,
        exact_next_work: Option<String>,
        authority: Box<ScopeAuthorityRecord>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[serde(transparent)]
pub struct CausalFrontier(pub BTreeMap<String, u64>);

impl CausalFrontier {
    pub fn empty() -> Self {
        Self(BTreeMap::new())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn lamport(&self, replica_id: &str) -> u64 {
        self.0.get(replica_id).copied().unwrap_or(0)
    }

    pub fn next_lamport(&self, replica_id: &str) -> u64 {
        self.lamport(replica_id).saturating_add(1)
    }

    pub fn advance(&mut self, replica_id: impl Into<String>, lamport: u64) {
        let replica_id = replica_id.into();
        let current = self.0.entry(replica_id).or_default();
        *current = (*current).max(lamport);
    }

    pub fn dominates(&self, other: &Self) -> bool {
        other
            .0
            .iter()
            .all(|(replica_id, lamport)| self.lamport(replica_id) >= *lamport)
    }

    pub fn contains_event(&self, event: &Event) -> bool {
        !event.replica_id.is_empty() && self.lamport(&event.replica_id) >= event.lamport
    }

    pub fn derived_revision(&self) -> u64 {
        self.0.values().copied().sum()
    }
}

impl Default for CausalFrontier {
    fn default() -> Self {
        Self::empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaHead {
    pub event_id: String,
    pub integrity_hash: String,
    pub lamport: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub schema_version: String,
    pub project_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub replica_id: String,
    pub run_id: String,
    pub event_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
    pub revision: u64,
    pub expected_revision: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub lamport: u64,
    #[serde(default, skip_serializing_if = "CausalFrontier::is_empty")]
    pub frontier: CausalFrontier,
    pub causal_parent: Option<String>,
    pub actor: Actor,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub actor_id: String,
    pub timestamp: DateTime<Utc>,
    pub kind: EventKind,
    pub previous_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_provenance: Option<MigrationProvenance>,
    pub integrity_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationProvenance {
    pub source_project_id: String,
    pub source_replica_id: Option<String>,
    pub source_event_id: String,
    pub source_integrity_hash: String,
    pub source_previous_hash: Option<String>,
}

impl Event {
    fn canonical_unsigned_bytes(&self) -> Result<Vec<u8>> {
        let mut unsigned = self.clone();
        unsigned.integrity_hash.clear();
        unsigned.signature = None;
        if self.schema_version == "1" {
            Ok(serde_json::to_vec(&unsigned)?)
        } else {
            serde_jcs::to_vec(&unsigned)
                .map_err(|error| RuntimeError::InvalidState(error.to_string()))
        }
    }

    fn calculate_hash(&self) -> Result<String> {
        let bytes = self.canonical_unsigned_bytes()?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn prepare_host_signature(
        &mut self,
        signer_key_id: impl Into<String>,
        signer_public_key: impl Into<String>,
    ) -> Result<Vec<u8>> {
        self.signer_key_id = Some(signer_key_id.into());
        self.signer_public_key = Some(signer_public_key.into());
        self.signature = None;
        let bytes = self.canonical_unsigned_bytes()?;
        self.integrity_hash = self.calculate_hash()?;
        Ok(bytes)
    }

    pub fn attach_host_signature(&mut self, signature_base64: impl Into<String>) -> Result<()> {
        let signature = signature_base64.into();
        let key_id = self
            .signer_key_id
            .as_deref()
            .ok_or_else(|| RuntimeError::InvalidState("event signerKeyId is missing".into()))?;
        let public_key = self
            .signer_public_key
            .as_deref()
            .ok_or_else(|| RuntimeError::InvalidState("event signerPublicKey is missing".into()))?;
        let bytes = self.canonical_unsigned_bytes()?;
        if self.integrity_hash != self.calculate_hash()?
            || !verify_ed25519_signature(public_key, &bytes, &signature)
        {
            return Err(RuntimeError::Signature {
                revision: self.revision,
                reason: "host-supplied event signature is invalid".into(),
            });
        }
        let public_bytes = BASE64
            .decode(public_key)
            .map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })?;
        let derived_key_id = format!("ed25519:{:x}", Sha256::digest(public_bytes));
        if derived_key_id != key_id {
            return Err(RuntimeError::Signature {
                revision: self.revision,
                reason: "signerKeyId does not match signerPublicKey".into(),
            });
        }
        self.signature = Some(signature);
        Ok(())
    }

    fn seal(&mut self, signer: &DeviceSigner) -> Result<()> {
        let bytes = self.prepare_host_signature(signer.key_id(), signer.public_key())?;
        self.attach_host_signature(signer.sign_base64(&bytes))
    }

    fn verify_signature(
        &self,
        devices: &BTreeMap<String, DeviceRecord>,
        allow_genesis_bootstrap: bool,
    ) -> Result<()> {
        if self.schema_version == "1" {
            return Ok(());
        }
        let key_id = self
            .signer_key_id
            .as_ref()
            .ok_or_else(|| RuntimeError::Signature {
                revision: self.revision,
                reason: "missing signerKeyId".into(),
            })?;
        let public_key = if let Some(device) = devices.get(key_id) {
            if device.status == DeviceStatus::Revoked {
                return Err(RuntimeError::RevokedSigner(key_id.clone()));
            }
            device.public_key.as_str()
        } else if allow_genesis_bootstrap {
            self.signer_public_key
                .as_deref()
                .ok_or_else(|| RuntimeError::UnknownSigner(key_id.clone()))?
        } else {
            return Err(RuntimeError::UnknownSigner(key_id.clone()));
        };
        let public_bytes = BASE64
            .decode(public_key)
            .map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })?;
        let public_array: [u8; 32] =
            public_bytes
                .try_into()
                .map_err(|_| RuntimeError::Signature {
                    revision: self.revision,
                    reason: "Ed25519 public key must contain 32 bytes".into(),
                })?;
        let verifying_key =
            VerifyingKey::from_bytes(&public_array).map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })?;
        let derived_key_id = format!("ed25519:{:x}", Sha256::digest(public_array));
        if &derived_key_id != key_id {
            return Err(RuntimeError::Signature {
                revision: self.revision,
                reason: "signerKeyId does not match the public key".into(),
            });
        }
        let signature_bytes = BASE64
            .decode(self.signature.as_deref().unwrap_or_default())
            .map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })?;
        let signature =
            Signature::from_slice(&signature_bytes).map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })?;
        verifying_key
            .verify(&self.canonical_unsigned_bytes()?, &signature)
            .map_err(|error| RuntimeError::Signature {
                revision: self.revision,
                reason: error.to_string(),
            })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KbdStateV2 {
    pub schema_version: String,
    pub project_id: String,
    pub run_id: String,
    pub revision: u64,
    #[serde(default)]
    pub frontier: CausalFrontier,
    #[serde(default)]
    pub replica_heads: BTreeMap<String, ReplicaHead>,
    pub last_event_id: Option<String>,
    pub last_event_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_event_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phase_definition_order: Vec<String>,
    pub lifecycle: LifecycleState,
    pub plan_revision: u64,
    pub checkpoint: Option<Checkpoint>,
    pub exact_next_work: Option<String>,
    pub active_path: ActivePath,
    pub phases: BTreeMap<String, Phase>,
    pub completion: BTreeMap<CompletionDimension, Completion>,
    pub decisions: BTreeMap<String, Decision>,
    pub blockers: BTreeMap<String, Blocker>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub boundary_obligations: BTreeMap<String, BoundaryObligation>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub latest_boundary_receipts: BTreeMap<String, BoundaryReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub active_gates: BTreeMap<String, GateRun>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub latest_gate_receipts: BTreeMap<String, GateReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_freeze: Option<validation_freeze::ValidationFreeze>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub focused_validation_grants: BTreeMap<String, focused_validation::FocusedGrantRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub focused_gate_workers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "frozen_repair::FrozenRepairState::is_empty")]
    pub frozen_repairs: validation_freeze::FrozenRepairState,
    #[serde(default)]
    pub claims: BTreeMap<String, ClaimRecord>,
    #[serde(default)]
    pub submodule_pins: BTreeMap<String, SubmodulePin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_view: Option<ReplicaView>,
    #[serde(default)]
    pub conflicts: BTreeMap<String, ConflictRecord>,
    pub devices: BTreeMap<String, DeviceRecord>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub operator_key_ids: BTreeSet<String>,
    pub command_revisions: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "PhaseClosureRegistry::is_empty")]
    pub phase_closure: PhaseClosureRegistry,
    #[serde(default,skip_serializing_if="scenario_admission::Ledger::is_empty")]
    pub scenario_ledger: scenario_admission::Ledger,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub change_identity_repairs: BTreeMap<String, change_identity::RepairRecord>,
}

pub type RuntimeState = KbdStateV2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignedFoldedCheckpoint {
    pub schema_version: String,
    pub event_count: u64,
    pub frontier_hash: String,
    pub last_event_hash: Option<String>,
    pub created_at: DateTime<Utc>,
    pub state: KbdStateV2,
    pub signer_key_id: String,
    pub signer_public_key: String,
    pub signature: String,
}

impl SignedFoldedCheckpoint {
    fn canonical_unsigned_bytes(&self) -> Result<Vec<u8>> {
        let mut unsigned = serde_json::to_value(self)?;
        unsigned
            .as_object_mut()
            .expect("checkpoint is an object")
            .remove("signature");
        serde_jcs::to_vec(&unsigned).map_err(|error| RuntimeError::InvalidState(error.to_string()))
    }

    fn verify(&self) -> Result<()> {
        if self.schema_version != FOLDED_CHECKPOINT_SCHEMA_VERSION
            || self.frontier_hash != frontier_hash(&self.state.frontier)?
            || self.event_count != self.state.revision
            || !verify_ed25519_signature(
                &self.signer_public_key,
                &self.canonical_unsigned_bytes()?,
                &self.signature,
            )
        {
            return Err(RuntimeError::InvalidState(
                "folded-state checkpoint signature or frontier is invalid".into(),
            ));
        }
        let key_id = format!(
            "ed25519:{:x}",
            Sha256::digest(
                BASE64
                    .decode(&self.signer_public_key)
                    .map_err(|error| RuntimeError::InvalidState(error.to_string()))?
            )
        );
        if key_id != self.signer_key_id {
            return Err(RuntimeError::InvalidState(
                "folded-state checkpoint signer key id is invalid".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JournalArchiveSummary {
    pub segment: PathBuf,
    pub manifest: PathBuf,
    pub archived_events: u64,
    pub retained_events: u64,
    pub payload_sha256: String,
    pub previous_manifest_sha256: Option<String>,
    pub rollback_metadata: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct JournalArchiveManifest {
    schema_version: String,
    segment: String,
    first_revision: u64,
    last_revision: u64,
    event_count: u64,
    payload_sha256: String,
    previous_manifest_sha256: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointPointer {
    schema_version: String,
    checkpoint: String,
    authority_source_sha256: String,
}

fn frontier_hash(frontier: &CausalFrontier) -> Result<String> {
    Ok(format!(
        "sha256:{:x}",
        Sha256::digest(
            serde_jcs::to_vec(frontier)
                .map_err(|error| RuntimeError::InvalidState(error.to_string()))?
        )
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationSummary {
    pub project_id: String,
    pub progress_files: u64,
    pub migrated_progress_files: u64,
    pub uncertain_rows: u64,
    pub invalid_files: u64,
    pub alias_conflicts: u64,
    pub legacy_read_only_phases: u64,
    #[serde(default)]
    pub phase_reconciliations: Vec<MigrationPhaseReconciliation>,
    pub stale_projections: u64,
    pub unreplayable_history: bool,
    pub backup_directory: Option<PathBuf>,
    pub backup_manifest: Option<PathBuf>,
}

/// Local projection bookkeeping, never a canonical event or acceptance receipt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionMigrationReport {
    pub schema_version: String,
    pub project_id: String,
    pub run_id: String,
    pub canonical_revision: u64,
    pub canonical_frontier: CausalFrontier,
    pub last_event_hash: Option<String>,
    pub dry_run: bool,
    pub projections: Vec<ProjectionMigrationFile>,
    pub receipt_paths: Vec<PathBuf>,
    pub pending_transactions: Vec<ProjectionMigrationFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionMigrationFile {
    pub phase_id: Option<String>,
    pub path: PathBuf,
    pub disposition: String,
    pub original_sha256: Option<String>,
    pub canonical_sha256: Option<String>,
    pub archive_path: Option<PathBuf>,
    pub archive_sha256: Option<String>,
    pub receipt_path: Option<PathBuf>,
}

#[cfg(unix)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectionMigrationReceipt {
    schema_version: String,
    project_id: String,
    run_id: String,
    canonical_revision: u64,
    canonical_frontier: CausalFrontier,
    last_event_hash: Option<String>,
    source_path: PathBuf,
    phase_id: Option<String>,
    disposition: String,
    original_sha256: String,
    canonical_sha256: Option<String>,
    archive_sha256: String,
    archive_path: PathBuf,
    displaced_path: PathBuf,
    #[serde(default)]
    displaced_sha256: Option<String>,
    canonical_temp: Option<String>,
    state: String,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationPhaseReconciliation {
    pub phase_id: String,
    pub source: String,
    pub source_completed: u64,
    pub source_total: u64,
    pub derived_completed: u64,
    pub derived_total: u64,
    pub resulting_completed: u64,
    pub resulting_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JournalMigrationSummary {
    pub project_id: String,
    pub replica_id: String,
    pub source_journal: PathBuf,
    pub archive_journal: PathBuf,
    pub active_journal: PathBuf,
    pub project_document: PathBuf,
    pub rollback_instructions: PathBuf,
    pub original_events: usize,
    pub migrated_events: usize,
    pub archive_sha256: String,
    pub already_migrated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct MigrationBackupEntry {
    source: PathBuf,
    backup: PathBuf,
    bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct MigrationBackupManifest {
    schema_version: String,
    project_id: String,
    created_at: DateTime<Utc>,
    files: Vec<MigrationBackupEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectManifest {
    pub schema_version: String,
    pub project_id: String,
    pub repository_fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MutationContext {
    pub expected_revision: u64,
    pub command_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandEnvelope {
    pub schema_version: String,
    pub project_id: String,
    pub run_id: String,
    pub command_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier: Option<CausalFrontier>,
    #[serde(default)]
    pub expected_revision: u64,
    pub actor: Actor,
    pub command: CommandKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignedCommandEnvelope {
    pub command: CommandEnvelope,
    pub signer_key_id: String,
    pub signature: String,
}

impl SignedCommandEnvelope {
    pub fn sign(command: CommandEnvelope, signer: &DeviceSigner) -> Result<Self> {
        let signer_key_id = signer.key_id().to_string();
        let bytes = remote_command_signable_bytes(&command, &signer_key_id)?;
        Ok(Self {
            command,
            signer_key_id,
            signature: signer.sign_base64(&bytes),
        })
    }

    pub fn verify(&self, state: &KbdStateV2) -> Result<()> {
        let device = state
            .devices
            .get(&self.signer_key_id)
            .filter(|device| device.status == DeviceStatus::Active)
            .ok_or_else(|| RuntimeError::UnknownSigner(self.signer_key_id.clone()))?;
        let bytes = remote_command_signable_bytes(&self.command, &self.signer_key_id)?;
        if !verify_ed25519_signature(&device.public_key, &bytes, &self.signature) {
            return Err(RuntimeError::Signature {
                revision: state.revision,
                reason: "remote command signature is invalid".into(),
            });
        }
        Ok(())
    }
}

fn remote_command_signable_bytes(
    command: &CommandEnvelope,
    signer_key_id: &str,
) -> Result<Vec<u8>> {
    let mut bytes = serde_jcs::to_vec(command)
        .map_err(|error| RuntimeError::InvalidState(error.to_string()))?;
    bytes.push(0);
    bytes.extend_from_slice(signer_key_id.as_bytes());
    Ok(bytes)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum CommandKind {
    RunStart {
        run_id: String,
        reason: String,
        exact_next_work: Option<String>,
    },
    Pause {
        checkpoint: Checkpoint,
    },
    Cancel {
        reason: String,
    },
    LifecycleTransition {
        to: LifecycleState,
        reason: String,
    },
    Resume {
        plan_revision: u64,
    },
    PlanRevise {
        reason: String,
        exact_next_work: Option<String>,
    },
    PhaseDefine {
        phase: Phase,
    },
    PhaseTransition {
        phase_id: String,
        to: WorkStatus,
    },
    StageEnter {
        phase_id: String,
        stage: Stage,
    },
    StageTransition {
        phase_id: String,
        stage_id: String,
        to: WorkStatus,
    },
    ChangeRegister {
        phase_id: String,
        change: Change,
    },
    ChangeRepairIdentity {
        phase_id: String,
        repair: change_identity::RepairInput,
    },
    ChangeTransition {
        phase_id: String,
        change_id: String,
        to: WorkStatus,
    },
    TaskRegister {
        phase_id: String,
        change_id: String,
        task: Task,
    },
    TaskTransition {
        phase_id: String,
        change_id: String,
        task_id: String,
        to: WorkStatus,
        summary: Option<String>,
    },
    TaskReconcileCompleted {
        phase_id: String,
        change_id: String,
        task_id: String,
        approval: ScopeAuthorityInput,
    },
    ActivePathSet {
        active_path: ActivePath,
        exact_next_work: Option<String>,
    },
    CompletionSet {
        dimension: CompletionDimension,
        completion: Completion,
    },
    DecisionRecord {
        decision: Decision,
    },
    BlockerRecord {
        blocker: Blocker,
    },
    BlockerClear {
        blocker_id: String,
        resolution: String,
    },
    BoundaryReceiptRecord {
        receipt: BoundaryReceipt,
    },
    FreezeValidation {
        membership_sha256: String,
        reason: String,
    },
    AuthorizeFocusedValidation {
        authority: ScopeAuthorityInput,
        snapshot: String,
    },
    RecoverFocusedValidation {
        authority: ScopeAuthorityInput,
        snapshot: String,
    },
    GateStart {
        gate: GateRun,
    },
    StartFrozenRepair {
        gate: GateRun,
        proof: validation_freeze::FrozenRepairProof,
    },
    GateFinish {
        receipt: GateReceipt,
    },
    FinishObservedValidation {
        receipt: GateReceipt,
        observed_child: FocusedChildDisposition,
        capture: scenario_observation::CheckerCapture,
    },
    ScenarioAdmit { phase_id: String, scenario_id: String, receipt_id: String, judgment: Option<scenario_observation::ReviewerJudgment> },
    ScenarioClose { phase_id: String, budget_consumption: BTreeMap<String,u64> },
    FinishFocusedValidation {
        receipt: GateReceipt,
        observed_child: FocusedChildDisposition,
    },
    DeviceEnroll {
        device: DeviceRecord,
    },
    DeviceRevoke {
        key_id: String,
        reason: String,
    },
    DeviceRotate {
        previous_key_id: String,
        replacement: DeviceRecord,
    },
    OperatorGrant {
        key_id: String,
    },
    ConflictResolve {
        conflict_id: String,
        winner_event_id: String,
        reason: String,
    },
    ClaimAcquire {
        scope: String,
        mode: ClaimMode,
        ttl_seconds: u64,
        holder_id: String,
    },
    ClaimRenew {
        claim_id: String,
        ttl_seconds: u64,
    },
    ClaimRelease {
        claim_id: String,
    },
    SubmodulePinSet {
        pin: SubmodulePin,
    },
    PhaseScenarioContractBind {
        phase_id: String, binding: ContractBindingInput, authority: Option<ScopeAuthorityInput>, snapshot: String,
    },
    PhaseContractBind {
        phase_id: String,
        binding: ContractBindingInput,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authority: Option<ScopeAuthorityInput>,
    },
    PhaseClose {
        phase_id: String,
        closure: PhaseCloseInput,
    },
    PhaseSupersedeExit {
        phase_id: String,
        authority: ScopeAuthorityInput,
    },
    PhaseSuccessorStart {
        predecessor_phase_id: String,
        successor_phase_id: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slug: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exact_next_work: Option<String>,
        authority: ScopeAuthorityInput,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionScope {
    AllPhases,
    GlobalOnly,
    Phases(BTreeSet<String>),
}

impl ProjectionScope {
    pub fn for_command(state: &RuntimeState, command: &CommandKind) -> Self {
        let phase_id = match command {
            CommandKind::PhaseDefine { phase } => Some(phase.id.as_str()),
            CommandKind::PhaseTransition { phase_id, .. }
            | CommandKind::StageEnter { phase_id, .. }
            | CommandKind::StageTransition { phase_id, .. }
            | CommandKind::ChangeRegister { phase_id, .. }
            | CommandKind::ChangeRepairIdentity { phase_id, .. }
            | CommandKind::ChangeTransition { phase_id, .. }
            | CommandKind::TaskRegister { phase_id, .. }
            | CommandKind::TaskTransition { phase_id, .. }
            | CommandKind::TaskReconcileCompleted { phase_id, .. }
            | CommandKind::ScenarioAdmit { phase_id, .. } | CommandKind::ScenarioClose { phase_id, .. }
            | CommandKind::PhaseScenarioContractBind { phase_id, .. }
            | CommandKind::PhaseContractBind { phase_id, .. }
            | CommandKind::PhaseSupersedeExit { phase_id, .. }
            | CommandKind::PhaseClose { phase_id, .. } => Some(phase_id.as_str()),
            CommandKind::PhaseSuccessorStart { .. } => return Self::AllPhases,
            CommandKind::BoundaryReceiptRecord { receipt } => receipt.phase_id.as_deref(),
            CommandKind::AuthorizeFocusedValidation { .. }
            | CommandKind::RecoverFocusedValidation { .. } => state.active_path.phase_id.as_deref(),
            CommandKind::GateStart { gate } | CommandKind::StartFrozenRepair { gate, .. } => {
                gate.phase_id.as_deref()
            }
            CommandKind::GateFinish { receipt }
            | CommandKind::FinishObservedValidation { receipt, .. }
            | CommandKind::FinishFocusedValidation { receipt, .. } => receipt.phase_id.as_deref(),
            CommandKind::CompletionSet { .. } => return Self::AllPhases,
            _ => None,
        };
        let Some(phase_id) = phase_id else {
            return Self::GlobalOnly;
        };
        let mut phases = BTreeSet::new();
        let mut cursor = Some(phase_id);
        while let Some(id) = cursor {
            if !phases.insert(id.to_string()) {
                break;
            }
            cursor = state
                .phases
                .get(id)
                .and_then(|phase| phase.parent_phase_id.as_deref());
        }
        Self::Phases(phases)
    }

    fn includes_phase(&self, phase_id: &str) -> bool {
        match self {
            Self::AllPhases => true,
            Self::GlobalOnly => false,
            Self::Phases(phases) => phases.contains(phase_id),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub command_id: String,
    pub committed_revision: u64,
    pub duplicate: bool,
    pub state: KbdStateV2,
    /// Set when this specific command failed business-logic validation in
    /// `KbdStateV2::apply` (e.g. an invalid work-item transition). `state`
    /// and `committed_revision` reflect the runtime UNCHANGED by this
    /// command in that case — the failure must never block the log
    /// position from advancing past this entry, or every later command
    /// (and a fresh replay on restart) gets stuck retrying the same
    /// permanently-invalid entry forever. `#[serde(default)]` keeps
    /// already-persisted `CommandResult`s (written before this field
    /// existed) deserializable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply_error: Option<String>,
}

impl Default for KbdStateV2 {
    fn default() -> Self {
        let completion = CompletionDimension::all()
            .into_iter()
            .map(|dimension| (dimension, Completion::not_tracked()))
            .collect();
        Self {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id: String::new(),
            run_id: String::new(),
            revision: 0,
            frontier: CausalFrontier::empty(),
            replica_heads: BTreeMap::new(),
            last_event_id: None,
            last_event_hash: None,
            last_event_at: None,
            phase_definition_order: Vec::new(),
            lifecycle: LifecycleState::Ready,
            plan_revision: 1,
            checkpoint: None,
            exact_next_work: None,
            active_path: ActivePath::default(),
            phases: BTreeMap::new(),
            completion,
            decisions: BTreeMap::new(),
            blockers: BTreeMap::new(),
            boundary_obligations: BTreeMap::new(),
            latest_boundary_receipts: BTreeMap::new(),
            active_gates: BTreeMap::new(),
            latest_gate_receipts: BTreeMap::new(),
            validation_freeze: None,
            focused_validation_grants: BTreeMap::new(),
            focused_gate_workers: BTreeMap::new(),
            frozen_repairs: validation_freeze::FrozenRepairState::default(),
            claims: BTreeMap::new(),
            submodule_pins: BTreeMap::new(),
            replica_view: None,
            conflicts: BTreeMap::new(),
            devices: BTreeMap::new(),
            operator_key_ids: BTreeSet::new(),
            command_revisions: BTreeMap::new(),
            phase_closure: PhaseClosureRegistry::default(),
            scenario_ledger: Default::default(),
            change_identity_repairs: BTreeMap::new(),
        }
    }
}

impl KbdStateV2 {
    pub fn apply(&mut self, event: &Event) -> Result<()> {
        self.apply_internal(event, true)
    }

    pub(crate) fn apply_folded(&mut self, event: &Event) -> Result<()> {
        self.apply_internal(event, false)
    }

    pub(crate) fn verify_and_apply_device_authority(&mut self, event: &Event) -> Result<()> {
        authority::verify_and_apply(self, event)
    }

    fn apply_internal(&mut self, event: &Event, validate_envelope: bool) -> Result<()> {
        let replica_aware = !event.replica_id.is_empty() && event.lamport > 0;
        if validate_envelope {
            if replica_aware {
                if event.actor_id != event.actor.id {
                    return Err(RuntimeError::InvalidState(format!(
                        "event {} actorId does not match actor.id",
                        event.event_id
                    )));
                }
                if event.frontier != self.frontier {
                    return Err(RuntimeError::InvalidState(format!(
                        "event {} was prepared from frontier {:?}, current frontier is {:?}",
                        event.event_id, event.frontier.0, self.frontier.0
                    )));
                }
                if event.lamport != self.frontier.next_lamport(&event.replica_id) {
                    return Err(RuntimeError::InvalidState(format!(
                        "event {} has Lamport {}, expected {} for replica {}",
                        event.event_id,
                        event.lamport,
                        self.frontier.next_lamport(&event.replica_id),
                        event.replica_id
                    )));
                }
                let replica_head = self.replica_heads.get(&event.replica_id);
                if event.causal_parent.as_deref() != replica_head.map(|head| head.event_id.as_str())
                {
                    return Err(RuntimeError::CausalChain {
                        revision: event.revision,
                    });
                }
                if event.previous_hash.as_deref()
                    != replica_head.map(|head| head.integrity_hash.as_str())
                {
                    return Err(RuntimeError::Integrity {
                        revision: event.revision,
                    });
                }
                let expected_revision = self.frontier.derived_revision().saturating_add(1);
                if event.revision != expected_revision {
                    return Err(RuntimeError::RevisionConflict {
                        expected: expected_revision,
                        actual: event.revision,
                    });
                }
            } else {
                if event.revision != self.revision + 1 || event.expected_revision != self.revision {
                    return Err(RuntimeError::RevisionConflict {
                        expected: event.expected_revision,
                        actual: self.revision,
                    });
                }
                if event.causal_parent != self.last_event_id {
                    return Err(RuntimeError::CausalChain {
                        revision: event.revision,
                    });
                }
                if event.previous_hash != self.last_event_hash {
                    return Err(RuntimeError::Integrity {
                        revision: event.revision,
                    });
                }
            }
        }
        if let Some(command_id) = event.command_id.as_ref() {
            if self.command_revisions.contains_key(command_id) {
                return Err(RuntimeError::DuplicateCommand(command_id.clone()));
            }
        }
        self.verify_and_apply_device_authority(event)?;
        validation_freeze::guard_membership(self, &event.kind)?;

        match &event.kind {
            EventKind::RunInitialized {
                initial_state,
                exact_next_work,
                plan_revision,
                previous_run_id,
                reason,
            } => {
                if self.revision == 0 {
                    if previous_run_id.is_some() || reason.is_some() {
                        return Err(RuntimeError::InvalidState(
                            "initial run cannot declare a previous run or rollover reason".into(),
                        ));
                    }
                    self.project_id.clone_from(&event.project_id);
                } else {
                    if event.actor.kind != ActorKind::Operator {
                        return Err(RuntimeError::InvalidState(
                            "only an operator may start a successor run".into(),
                        ));
                    }
                    if !self.lifecycle.is_terminal()
                        || previous_run_id.as_deref() != Some(self.run_id.as_str())
                        || event.run_id.trim().is_empty()
                        || event.run_id == self.run_id
                        || reason
                            .as_deref()
                            .is_none_or(|value| value.trim().is_empty())
                        || *initial_state != LifecycleState::Ready
                        || *plan_revision != 1
                        || event.project_id != self.project_id
                        || self.conflicts.values().any(|conflict| {
                            conflict.kind == ConflictKind::Lifecycle
                                && conflict.resolved_by_event_id.is_none()
                        })
                    {
                        return Err(RuntimeError::InvalidState(
                            "successor run requires a terminal lifecycle, a new runId, the current previousRunId, a reason, ready state, plan revision 1, and no unresolved lifecycle conflict".into(),
                        ));
                    }
                    guard_focused_rollover(self)?;
                    let defaults = Self::default();
                    self.checkpoint = None;
                    self.active_path = defaults.active_path;
                    self.phases = defaults.phases;
                    self.completion = defaults.completion;
                    self.decisions = defaults.decisions;
                    self.blockers = defaults.blockers;
                    self.boundary_obligations = defaults.boundary_obligations;
                    self.latest_boundary_receipts = defaults.latest_boundary_receipts;
                    self.active_gates = defaults.active_gates;
                    self.latest_gate_receipts = defaults.latest_gate_receipts;
                    self.validation_freeze = defaults.validation_freeze;
                    self.focused_validation_grants = defaults.focused_validation_grants;
                    self.focused_gate_workers = defaults.focused_gate_workers;
                    self.frozen_repairs = defaults.frozen_repairs;
                    self.claims = defaults.claims;
                    self.phase_closure = defaults.phase_closure;
                    self.scenario_ledger = defaults.scenario_ledger;
                    self.change_identity_repairs = defaults.change_identity_repairs;
                }
                self.run_id.clone_from(&event.run_id);
                self.lifecycle = initial_state.clone();
                self.exact_next_work.clone_from(exact_next_work);
                self.plan_revision = *plan_revision;
            }
            EventKind::LifecycleTransition { from, to, .. } => {
                if &self.lifecycle != from || !valid_transition(from, to) {
                    return Err(RuntimeError::InvalidTransition {
                        from: self.lifecycle.clone(),
                        to: to.clone(),
                    });
                }
                self.lifecycle = to.clone();
            }
            EventKind::CheckpointCreated { checkpoint } => {
                self.exact_next_work.clone_from(&checkpoint.exact_next_work);
                self.checkpoint = Some(checkpoint.clone());
            }
            EventKind::PauseCheckpointed { checkpoint } => {
                if self.lifecycle != checkpoint.previous_state
                    || !valid_transition(&self.lifecycle, &LifecycleState::Paused)
                {
                    return Err(RuntimeError::InvalidTransition {
                        from: self.lifecycle.clone(),
                        to: LifecycleState::Paused,
                    });
                }
                self.exact_next_work.clone_from(&checkpoint.exact_next_work);
                self.checkpoint = Some(checkpoint.clone());
                self.lifecycle = LifecycleState::Paused;
            }
            EventKind::PlanRevised {
                from_revision,
                to_revision,
                exact_next_work,
                ..
            } => {
                if *from_revision != self.plan_revision || *to_revision != from_revision + 1 {
                    return Err(RuntimeError::PlanRevision {
                        supplied: *from_revision,
                        current: self.plan_revision,
                    });
                }
                self.plan_revision = *to_revision;
                self.exact_next_work.clone_from(exact_next_work);
            }
            EventKind::LegacyStateImported {
                phases,
                active_path,
                completion,
                decisions,
                blockers,
            } => {
                if !self.phases.is_empty() {
                    return Err(RuntimeError::InvalidState(
                        "legacy workflow state has already been imported".into(),
                    ));
                }
                for phase_id in phases.keys() {
                    if !self.phase_definition_order.contains(phase_id) {
                        self.phase_definition_order.push(phase_id.clone());
                    }
                }
                self.phases.clone_from(phases);
                self.active_path.clone_from(active_path);
                self.completion.clone_from(completion);
                self.decisions.clone_from(decisions);
                self.blockers.clone_from(blockers);
                self.recalculate_implementation();
                if let Some(phase_id) = self.active_path.phase_id.clone() {
                    self.synchronize_active_work_cursor(&phase_id);
                }
            }
            EventKind::PhaseDefined { phase } => {
                if phase.slug.is_empty()
                    || phase.slug == "."
                    || phase.slug == ".."
                    || phase.slug.contains('/')
                    || phase.slug.contains('\\')
                {
                    return Err(RuntimeError::InvalidState(format!(
                        "phase {} has invalid projection slug {}",
                        phase.id, phase.slug
                    )));
                }
                if self.phases.contains_key(&phase.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "phase",
                        id: phase.id.clone(),
                    });
                }
                if let Some(parent_id) = phase.parent_phase_id.as_ref() {
                    if parent_id == &phase.id || !self.phases.contains_key(parent_id) {
                        return Err(RuntimeError::InvalidState(format!(
                            "phase {} has unknown or cyclic parent {}",
                            phase.id, parent_id
                        )));
                    }
                }
                self.phase_definition_order.push(phase.id.clone());
                self.phases.insert(phase.id.clone(), phase.clone());
            }
            EventKind::PhaseTransitioned { phase_id, from, to } => {
                phase_closure::guard_phase_transition(self, phase_id, to)?;
                let phase = self.phase_mut(phase_id)?;
                if phase.status != *from || !valid_work_transition(from, to) {
                    return Err(RuntimeError::InvalidWorkTransition {
                        item_id: phase_id.clone(),
                        from: phase.status.clone(),
                        to: to.clone(),
                    });
                }
                phase.status = to.clone();
            }
            EventKind::StageEntered { phase_id, stage } => {
                phase_closure::guard_work(self, phase_id, None)?;
                {
                    let phase = self.phase_mut(phase_id)?;
                    if phase.stages.contains_key(&stage.id) {
                        return Err(RuntimeError::WorkItemExists {
                            kind: "stage",
                            id: stage.id.clone(),
                        });
                    }
                    phase.stages.insert(stage.id.clone(), stage.clone());
                }
                self.active_path.phase_path = self.phase_chain(phase_id)?;
                self.active_path.phase_id = Some(phase_id.clone());
                self.active_path.stage_id = Some(stage.id.clone());
                self.active_path.change_id = None;
                self.active_path.task_id = None;
                self.synchronize_active_work_cursor(phase_id);
            }
            EventKind::StageTransitioned {
                phase_id,
                stage_id,
                from,
                to,
            } => {
                phase_closure::guard_work(self, phase_id, Some(to))?;
                let stage = self
                    .phase_mut(phase_id)?
                    .stages
                    .get_mut(stage_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "stage",
                        id: stage_id.clone(),
                    })?;
                if stage.status != *from || !valid_work_transition(from, to) {
                    return Err(RuntimeError::InvalidWorkTransition {
                        item_id: stage_id.clone(),
                        from: stage.status.clone(),
                        to: to.clone(),
                    });
                }
                stage.status = to.clone();
            }
            EventKind::ChangeRegistered { phase_id, change } => {
                phase_closure::guard_work(self, phase_id, None)?;
                let phase = self.phase_mut(phase_id)?;
                if phase.changes.contains_key(&change.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "change",
                        id: change.id.clone(),
                    });
                }
                phase.changes.insert(change.id.clone(), change.clone());
                self.recalculate_implementation();
                self.synchronize_active_work_cursor(phase_id);
            }
            EventKind::ChangeIdentityRepaired { repair } => {
                if event.actor.kind != ActorKind::Operator {
                    return Err(RuntimeError::InvalidState("change identity repair requires signed operator authority".into()));
                }
                phase_closure::guard_work(self, &repair.phase_id, None)?;
                let admitted = change_identity::prepare_replay(self, &repair.phase_id, &repair.input, &repair.original_changes)?;
                if admitted != *repair {
                    return Err(RuntimeError::InvalidState("change identity repair payload differs from admitted source content".into()));
                }
                let command_id = event.command_id.as_ref().ok_or_else(|| RuntimeError::InvalidState("identity repair requires commandId".into()))?;
                let phase = self.phase_mut(&repair.phase_id)?;
                for key in repair.original_changes.keys() { phase.changes.remove(key); }
                phase.changes.insert(repair.input.resolution.target_key.clone(), repair.resulting_change.clone());
                for key in repair.original_obligations.keys() { self.boundary_obligations.remove(key); }
                self.boundary_obligations.extend(repair.resulting_obligations.clone());
                self.change_identity_repairs.insert(command_id.clone(), repair.clone());
                self.recalculate_implementation();
                self.synchronize_active_work_cursor(&repair.phase_id);
            }
            EventKind::ChangeTransitioned {
                phase_id,
                change_id,
                from,
                to,
            } => {
                phase_closure::guard_work(self, phase_id, Some(to))?;
                let change = self.change_mut(phase_id, change_id)?;
                if change.status != *from || !valid_work_transition(from, to) {
                    return Err(RuntimeError::InvalidWorkTransition {
                        item_id: change_id.clone(),
                        from: change.status.clone(),
                        to: to.clone(),
                    });
                }
                change.status = to.clone();
                change.implementation_status = to.clone();
                self.recalculate_implementation();
                self.synchronize_active_work_cursor(phase_id);
            }
            EventKind::TaskRegistered {
                phase_id,
                change_id,
                task,
            } => {
                phase_closure::guard_work(self, phase_id, None)?;
                let change = self.change_mut(phase_id, change_id)?;
                if change.tasks.contains_key(&task.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "task",
                        id: task.id.clone(),
                    });
                }
                change.tasks.insert(task.id.clone(), task.clone());
                self.recalculate_change(phase_id, change_id)?;
                self.recalculate_implementation();
                self.synchronize_active_work_cursor(phase_id);
            }
            EventKind::TaskTransitioned {
                phase_id,
                change_id,
                task_id,
                from,
                to,
                summary,
            } => {
                phase_closure::guard_work(self, phase_id, Some(to))?;
                let task = self.task_mut(phase_id, change_id, task_id)?;
                if task.status != *from || !valid_work_transition(from, to) {
                    return Err(RuntimeError::InvalidWorkTransition {
                        item_id: task_id.clone(),
                        from: task.status.clone(),
                        to: to.clone(),
                    });
                }
                task.status = to.clone();
                if summary.is_some() {
                    task.summary.clone_from(summary);
                }
                self.recalculate_change(phase_id, change_id)?;
                self.recalculate_implementation();
                self.synchronize_active_work_cursor(phase_id);
            }
            EventKind::TaskHandoffReconciled { proof } => {
                let approval = task_handoff::replay(self, event, proof)?;
                let phase_id = &approval.phase_id;
                let change_id = &approval.change_id;
                self.task_mut(phase_id, change_id, &approval.task_id)?.status = WorkStatus::Complete;
                self.recalculate_change(phase_id, change_id)?;
                self.recalculate_implementation();
            }
            EventKind::ActivePathChanged {
                active_path,
                exact_next_work,
            } => {
                self.validate_active_path(active_path)?;
                phase_closure::admit_active_path(self, active_path)?;
                self.active_path.clone_from(active_path);
                if let Some(phase_id) = self.active_path.phase_id.clone() {
                    self.synchronize_active_work_cursor(&phase_id);
                }
                self.exact_next_work.clone_from(exact_next_work);
            }
            EventKind::CompletionUpdated {
                dimension,
                completion,
            } => {
                self.completion.insert(*dimension, completion.clone());
            }
            EventKind::DecisionRecorded { decision } => {
                if self.decisions.contains_key(&decision.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "decision",
                        id: decision.id.clone(),
                    });
                }
                self.decisions.insert(decision.id.clone(), decision.clone());
            }
            EventKind::BlockerRecorded { blocker } => {
                if self.blockers.contains_key(&blocker.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "blocker",
                        id: blocker.id.clone(),
                    });
                }
                self.blockers.insert(blocker.id.clone(), blocker.clone());
            }
            EventKind::BlockerCleared {
                blocker_id,
                resolution,
            } => {
                let blocker = self.blockers.get_mut(blocker_id).ok_or_else(|| {
                    RuntimeError::WorkItemNotFound {
                        kind: "blocker",
                        id: blocker_id.clone(),
                    }
                })?;
                blocker.resolved = true;
                blocker.resolution = Some(resolution.clone());
            }
            EventKind::BoundaryReceiptRecorded { receipt } => {
                if receipt.id.trim().is_empty()
                    || receipt.subject.trim().is_empty()
                    || receipt.position.trim().is_empty()
                    || receipt.exact_signal.trim().is_empty()
                    || receipt.source_revision >= event.revision
                {
                    return Err(RuntimeError::InvalidState(
                        "boundary receipt requires identity, position, signal, and an earlier source revision".into(),
                    ));
                }
                let key = receipt.obligation_key();
                match receipt.edge {
                    BoundaryEdge::Before => {
                        if receipt.outcome != BoundaryOutcome::Blocked {
                            if self.boundary_obligations.contains_key(&key) {
                                return Err(RuntimeError::WorkItemExists {
                                    kind: "boundary obligation",
                                    id: key,
                                });
                            }
                            self.boundary_obligations.insert(
                                key.clone(),
                                BoundaryObligation {
                                    key: key.clone(),
                                    receipt_id: receipt.id.clone(),
                                    boundary: receipt.boundary,
                                    subject: receipt.subject.clone(),
                                    source_revision: receipt.source_revision,
                                    exact_signal: receipt.exact_signal.clone(),
                                },
                            );
                        }
                    }
                    BoundaryEdge::After => {
                        let obligation = self.boundary_obligations.get(&key);
                        if receipt.outcome != BoundaryOutcome::Blocked && obligation.is_none() {
                            return Err(RuntimeError::InvalidState(format!(
                                "boundary {} completed without a matching start receipt",
                                receipt.subject
                            )));
                        }
                        if receipt.outcome != BoundaryOutcome::Blocked {
                            self.boundary_obligations.remove(&key);
                        }
                    }
                }
                self.latest_boundary_receipts.insert(key, receipt.clone());
            }
            EventKind::ValidationFrozen { freeze } => {
                validation_freeze::apply(self, event, freeze)?;
            }
            EventKind::FocusedValidationAuthorized { grant } => {
                validation_freeze::require_operator(self, event, "focused validation authorization")?;
                focused_validation::apply_grant(self, grant)?;
            }
            EventKind::FocusedValidationRecovered { recovery } => {
                validation_freeze::require_operator(self, event, "focused prerequisite recovery")?;
                focused_recovery::apply(self, recovery)?;
            }
            EventKind::GateStarted { gate } | EventKind::FrozenRepairGateStarted { gate, .. } => {
                if gate.id.trim().is_empty()
                    || gate.scope.trim().is_empty()
                    || gate.executable.trim().is_empty()
                    || gate.command_sha256.len() != 64
                    || gate.source_revision >= event.revision
                {
                    return Err(RuntimeError::InvalidState(
                        "gate start requires identity, scope, executable, command digest, and an earlier source revision".into(),
                    ));
                }
                if self.active_gates.contains_key(&gate.id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "active gate",
                        id: gate.id.clone(),
                    });
                }
                if gate.scope.starts_with("focused:") {
                    if gate.source_revision != event.expected_revision {
                        return Err(RuntimeError::InvalidState(
                            "a focused start must use the exact source revision of its signed event"
                                .into(),
                        ));
                    }
                    if matches!(&event.kind, EventKind::FrozenRepairGateStarted { .. }) {
                        return Err(RuntimeError::InvalidState(
                            "a frozen repair requires an ordinary scenario gate scope".into(),
                        ));
                    }
                    let worker = focused_worker(self, event)?.to_owned();
                    focused_validation::admit_start(self, gate)?;
                    self.focused_gate_workers.insert(gate.id.clone(), worker);
                } else {
                    focused_validation::admit_start(self, gate)?;
                    if let EventKind::FrozenRepairGateStarted { proof, .. } = &event.kind {
                        if gate.source_revision != event.expected_revision {
                            return Err(RuntimeError::InvalidState(
                                "a frozen repair must use the exact source revision of its signed event".into(),
                            ));
                        }
                        focused_worker(self, event)?;
                        frozen_repair::admit_start(self, gate, proof)?;
                    } else {
                        frozen_repair::guard_ordinary_start(self, gate)?;
                    }
                }
                scenario_admission::record_start(self,event,gate)?;
                self.active_gates.insert(gate.id.clone(), gate.clone());
            }
            EventKind::GateFinished { receipt }
            | EventKind::ObservedValidationFinished { receipt, .. }
            | EventKind::FocusedValidationFinished { receipt, .. } => {
                let active = self.active_gates.get(&receipt.gate_id).ok_or_else(|| {
                    RuntimeError::WorkItemNotFound {
                        kind: "active gate",
                        id: receipt.gate_id.clone(),
                    }
                })?;
                if active.kind != receipt.kind
                    || active.scope != receipt.scope
                    || active.phase_id != receipt.phase_id
                    || active.source_revision != receipt.source_revision
                    || receipt.finished_at < active.started_at
                {
                    return Err(RuntimeError::InvalidState(format!(
                        "gate receipt {} does not match its signed start",
                        receipt.gate_id
                    )));
                }
                match (&event.kind, self.focused_gate_workers.get(&active.id)) {
                    (EventKind::ObservedValidationFinished { observed_child, .. }, Some(worker))
                    | (EventKind::FocusedValidationFinished { observed_child, .. }, Some(worker)) => {
                        validate_focused_settlement(self, event, worker, receipt, observed_child)?;
                        self.focused_gate_workers.remove(&receipt.gate_id);
                    }
                    (EventKind::ObservedValidationFinished { observed_child, .. }, None)
                        if !active.scope.starts_with("focused:") => {
                        let start=self.scenario_ledger.starts.get(&receipt.gate_id).ok_or_else(|| RuntimeError::InvalidState("unreserved-checker".into()))?;
                        validate_focused_settlement(self,event,&start.signer_key_id,receipt,observed_child)?;
                    }
                    (EventKind::GateFinished { .. }, None)
                        if !active.scope.starts_with("focused:") => {}
                    _ => {
                        return Err(RuntimeError::InvalidState(
                            "focused gates require typed settlement of a reserved child".into(),
                        ));
                    }
                }
                let capture = match &event.kind { EventKind::ObservedValidationFinished{capture,..} => Some(capture), _=>None };
                scenario_admission::record_finish(self,event,receipt,capture)?;
                self.active_gates.remove(&receipt.gate_id);
                frozen_repair::observe(self, receipt);
                self.latest_gate_receipts.insert(
                    format!("{:?}:{}", receipt.kind, receipt.scope).to_ascii_lowercase(),
                    receipt.clone(),
                );
            }
            EventKind::ClaimAcquired {
                claim_id,
                scope,
                holder_id,
                mode,
                expires_at,
                monotonic_token,
            } => {
                if claim_id.trim().is_empty()
                    || scope.trim().is_empty()
                    || holder_id.trim().is_empty()
                    || *monotonic_token == 0
                {
                    return Err(RuntimeError::InvalidState(
                        "claim acquisition requires non-empty IDs/scope and a positive token"
                            .into(),
                    ));
                }
                if self.claims.contains_key(claim_id) {
                    return Err(RuntimeError::WorkItemExists {
                        kind: "claim",
                        id: claim_id.clone(),
                    });
                }
                self.claims.insert(
                    claim_id.clone(),
                    ClaimRecord {
                        claim_id: claim_id.clone(),
                        scope: scope.clone(),
                        replica_id: if event.replica_id.is_empty() {
                            "legacy".into()
                        } else {
                            event.replica_id.clone()
                        },
                        holder_id: holder_id.clone(),
                        mode: *mode,
                        expires_at: *expires_at,
                        monotonic_token: *monotonic_token,
                        acquired_event_id: event.event_id.clone(),
                        last_event_id: event.event_id.clone(),
                        released: false,
                    },
                );
            }
            EventKind::ClaimRenewed {
                claim_id,
                expires_at,
                monotonic_token,
            } => {
                let claim = self.claims.get_mut(claim_id).ok_or_else(|| {
                    RuntimeError::WorkItemNotFound {
                        kind: "claim",
                        id: claim_id.clone(),
                    }
                })?;
                if claim.released || *monotonic_token <= claim.monotonic_token {
                    return Err(RuntimeError::InvalidState(format!(
                        "claim {claim_id} renewal token must increase monotonically"
                    )));
                }
                claim.expires_at = *expires_at;
                claim.monotonic_token = *monotonic_token;
                claim.last_event_id = event.event_id.clone();
            }
            EventKind::ClaimReleased {
                claim_id,
                monotonic_token,
            } => {
                let claim = self.claims.get_mut(claim_id).ok_or_else(|| {
                    RuntimeError::WorkItemNotFound {
                        kind: "claim",
                        id: claim_id.clone(),
                    }
                })?;
                if *monotonic_token <= claim.monotonic_token {
                    return Err(RuntimeError::InvalidState(format!(
                        "claim {claim_id} release token must increase monotonically"
                    )));
                }
                claim.monotonic_token = *monotonic_token;
                claim.last_event_id = event.event_id.clone();
                claim.released = true;
            }
            EventKind::SubmodulePinRecorded { pin } => {
                if pin.path.trim().is_empty()
                    || pin.path.starts_with('/')
                    || pin
                        .path
                        .split('/')
                        .any(|part| part.is_empty() || part == "..")
                    || Uuid::parse_str(&pin.child_project_id).is_err()
                    || !matches!(pin.gitlink_sha.len(), 40 | 64)
                    || !pin.gitlink_sha.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return Err(RuntimeError::InvalidState(
                        "submodule pin requires a relative normalized path, child UUID, and valid gitlink SHA".into(),
                    ));
                }
                self.submodule_pins.insert(pin.path.clone(), pin.clone());
            }
            EventKind::DeviceEnrolled { .. }
            | EventKind::DeviceRevoked { .. }
            | EventKind::DeviceKeyRotated { .. }
            | EventKind::OperatorGranted { .. } => {}
            EventKind::ConflictRecorded { conflict } => {
                self.conflicts
                    .entry(conflict.id.clone())
                    .or_insert_with(|| conflict.clone());
            }
            EventKind::ConflictResolved {
                conflict_id,
                winner_event_id,
                reason,
            } => {
                if event.actor.kind != ActorKind::Operator {
                    return Err(RuntimeError::InvalidState(
                        "only an operator may resolve a conflict".into(),
                    ));
                }
                let conflict = self.conflicts.get_mut(conflict_id).ok_or_else(|| {
                    RuntimeError::WorkItemNotFound {
                        kind: "conflict",
                        id: conflict_id.clone(),
                    }
                })?;
                if !conflict
                    .candidates
                    .iter()
                    .any(|candidate| candidate.event_id == *winner_event_id)
                {
                    return Err(RuntimeError::InvalidState(format!(
                        "event {winner_event_id} is not a candidate for conflict {conflict_id}"
                    )));
                }
                conflict.winner_event_id.clone_from(winner_event_id);
                conflict.resolved_by_event_id = Some(event.event_id.clone());
                conflict.resolution_reason = Some(reason.clone());
            }
            EventKind::PhaseContractBound { phase_id, binding } => {
                scenario_admission::validate_binding(self,event,phase_id,binding)?;
                let repairs = frozen_repair::capture_amendment(self, phase_id, binding)?;
                phase_closure::apply_bound(self, event.revision, phase_id, binding)?;
                frozen_repair::set_amendment(self, phase_id, repairs);
            }
            EventKind::ScenarioDecisionRecorded {decision}=>scenario_admission::apply_decision(self,event,decision)?,
            EventKind::PhaseDispositionRecorded { phase_id, closure } => {
                scenario_admission::check_close(self,event,phase_id,closure)?;
                phase_closure::apply_disposition(self, event.revision, phase_id, closure)?;
            }
            EventKind::PhaseSuccessorStarted {
                predecessor_phase_id,
                phase,
                active_path,
                exact_next_work,
                authority,
            } => {
                phase_closure::apply_successor(
                    self,
                    event.revision,
                    predecessor_phase_id,
                    phase,
                    active_path,
                    exact_next_work,
                    authority,
                )?;
            }
        }

        let replica_id = if replica_aware {
            event.replica_id.clone()
        } else {
            "legacy".into()
        };
        let lamport = if replica_aware {
            event.lamport
        } else {
            event.revision
        };
        self.frontier.advance(replica_id.clone(), lamport);
        self.replica_heads.insert(
            replica_id,
            ReplicaHead {
                event_id: event.event_id.clone(),
                integrity_hash: event.integrity_hash.clone(),
                lamport,
            },
        );
        self.revision = self.frontier.derived_revision();
        self.last_event_id = Some(event.event_id.clone());
        self.last_event_hash = Some(event.integrity_hash.clone());
        self.last_event_at = Some(event.timestamp);
        if let Some(command_id) = event.command_id.as_ref() {
            self.command_revisions
                .insert(command_id.clone(), event.revision);
        }
        Ok(())
    }

    fn phase_mut(&mut self, phase_id: &str) -> Result<&mut Phase> {
        self.phases
            .get_mut(phase_id)
            .ok_or_else(|| RuntimeError::WorkItemNotFound {
                kind: "phase",
                id: phase_id.to_string(),
            })
    }

    fn change_mut(&mut self, phase_id: &str, change_id: &str) -> Result<&mut Change> {
        self.phase_mut(phase_id)?
            .changes
            .get_mut(change_id)
            .ok_or_else(|| RuntimeError::WorkItemNotFound {
                kind: "change",
                id: change_id.to_string(),
            })
    }

    fn task_mut(&mut self, phase_id: &str, change_id: &str, task_id: &str) -> Result<&mut Task> {
        self.change_mut(phase_id, change_id)?
            .tasks
            .get_mut(task_id)
            .ok_or_else(|| RuntimeError::WorkItemNotFound {
                kind: "task",
                id: task_id.to_string(),
            })
    }

    fn phase_chain(&self, phase_id: &str) -> Result<Vec<String>> {
        let mut chain = Vec::new();
        let mut cursor = Some(phase_id);
        let mut seen = BTreeSet::new();
        while let Some(id) = cursor {
            if !seen.insert(id.to_owned()) {
                return Err(RuntimeError::InvalidState(format!(
                    "phase parent chain is cyclic at {id}"
                )));
            }
            let phase = self
                .phases
                .get(id)
                .ok_or_else(|| RuntimeError::WorkItemNotFound {
                    kind: "phase",
                    id: id.to_owned(),
                })?;
            chain.push(id.to_owned());
            cursor = phase.parent_phase_id.as_deref();
        }
        chain.reverse();
        Ok(chain)
    }

    fn derive_next_work_for_phase(&self, phase_id: &str) -> (Option<String>, Option<String>) {
        let Some(phase) = self.phases.get(phase_id) else {
            return (None, None);
        };
        let mut changes = phase
            .changes
            .values()
            .filter(|change| !change.implementation_status.is_terminal())
            .collect::<Vec<_>>();
        changes.sort_by(|left, right| {
            left.sequence
                .cmp(&right.sequence)
                .then_with(|| left.id.cmp(&right.id))
        });
        let in_progress = changes.iter().copied().find(|change| {
            change.implementation_status == WorkStatus::InProgress
                || change
                    .tasks
                    .values()
                    .any(|task| task.status == WorkStatus::InProgress)
        });
        let blocked = || {
            changes
                .iter()
                .copied()
                .find(|change| change.implementation_status == WorkStatus::Blocked)
        };
        let change = if phase.outcome_first {
            // Outcome-first phases keep ledger order but do not let blocked
            // work outrank pending work that does not depend on it. Blocked
            // work stays visible in the projections and is selected only
            // when nothing else is eligible.
            in_progress
                .or_else(|| {
                    changes.iter().copied().find(|change| {
                        change.implementation_status == WorkStatus::Pending
                            && phase.dependencies_resolved(change)
                    })
                })
                .or_else(blocked)
                .or_else(|| changes.first().copied())
        } else {
            in_progress
                .or_else(blocked)
                .or_else(|| changes.first().copied())
        };
        let Some(change) = change else {
            return (None, None);
        };

        let mut tasks = change
            .tasks
            .values()
            .filter(|task| !task.status.is_terminal())
            .collect::<Vec<_>>();
        tasks.sort_by(|left, right| {
            left.sequence
                .cmp(&right.sequence)
                .then_with(|| left.id.cmp(&right.id))
        });
        let task = tasks
            .iter()
            .copied()
            .find(|task| task.status == WorkStatus::InProgress)
            .or_else(|| {
                tasks
                    .iter()
                    .copied()
                    .find(|task| task.status == WorkStatus::Blocked)
            })
            .or_else(|| tasks.first().copied())
            .map(|task| task.id.clone());

        (Some(change.id.clone()), task)
    }

    fn derive_next_work(&self) -> (Option<String>, Option<String>) {
        let Some(phase_id) = self
            .active_path
            .phase_id
            .as_ref()
            .or_else(|| self.active_path.phase_path.last())
        else {
            return (None, None);
        };
        self.derive_next_work_for_phase(phase_id)
    }

    fn synchronize_active_work_cursor(&mut self, phase_id: &str) {
        if self.active_path.phase_id.as_deref() != Some(phase_id) {
            return;
        }
        let (change_id, task_id) = self.derive_next_work_for_phase(phase_id);
        self.active_path.change_id = change_id;
        self.active_path.task_id = task_id;
    }

    fn validate_active_path(&self, path: &ActivePath) -> Result<()> {
        if path.commit.as_ref().is_some_and(|commit| {
            !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err(RuntimeError::InvalidState(
                "active path commit must be a valid Git object ID".into(),
            ));
        }
        if !path.phase_path.is_empty() {
            let mut previous: Option<&str> = None;
            for phase_id in &path.phase_path {
                let phase =
                    self.phases
                        .get(phase_id)
                        .ok_or_else(|| RuntimeError::WorkItemNotFound {
                            kind: "phase",
                            id: phase_id.clone(),
                        })?;
                if phase.parent_phase_id.as_deref() != previous {
                    return Err(RuntimeError::InvalidState(format!(
                        "phase path is not a parent chain at {}",
                        phase_id
                    )));
                }
                previous = Some(phase_id);
            }
            if path.phase_id.as_ref() != path.phase_path.last() {
                return Err(RuntimeError::InvalidState(
                    "phaseId must equal the final phasePath entry".into(),
                ));
            }
        }
        let Some(phase_id) = path.phase_id.as_ref() else {
            if !path.phase_path.is_empty()
                || path.stage_id.is_some()
                || path.change_id.is_some()
                || path.task_id.is_some()
            {
                return Err(RuntimeError::InvalidState(
                    "active path descendants require a phase".into(),
                ));
            }
            return Ok(());
        };
        let phase = self
            .phases
            .get(phase_id)
            .ok_or_else(|| RuntimeError::WorkItemNotFound {
                kind: "phase",
                id: phase_id.clone(),
            })?;
        if let Some(stage_id) = path.stage_id.as_ref() {
            if !phase.stages.contains_key(stage_id) {
                return Err(RuntimeError::WorkItemNotFound {
                    kind: "stage",
                    id: stage_id.clone(),
                });
            }
        }
        if let Some(change_id) = path.change_id.as_ref() {
            let change =
                phase
                    .changes
                    .get(change_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "change",
                        id: change_id.clone(),
                    })?;
            if let Some(task_id) = path.task_id.as_ref() {
                if !change.tasks.contains_key(task_id) {
                    return Err(RuntimeError::WorkItemNotFound {
                        kind: "task",
                        id: task_id.clone(),
                    });
                }
            }
        } else if path.task_id.is_some() {
            return Err(RuntimeError::InvalidState(
                "active task requires an active change".into(),
            ));
        }
        Ok(())
    }

    fn recalculate_change(&mut self, phase_id: &str, change_id: &str) -> Result<()> {
        let change = self.change_mut(phase_id, change_id)?;
        if change.tasks.is_empty() {
            return Ok(());
        }
        change.implementation_status =
            if change.tasks.values().all(|task| task.status.is_terminal()) {
                WorkStatus::Complete
            } else if change
                .tasks
                .values()
                .any(|task| task.status == WorkStatus::Blocked)
            {
                WorkStatus::Blocked
            } else if change
                .tasks
                .values()
                .any(|task| task.status == WorkStatus::InProgress)
            {
                WorkStatus::InProgress
            } else {
                WorkStatus::Pending
            };
        change.status = change.implementation_status.clone();
        Ok(())
    }

    fn recalculate_implementation(&mut self) {
        let (completed, total) = self.phases.values().map(phase_implementation_counts).fold(
            (0_u64, 0_u64),
            |(completed, total), phase| {
                (
                    completed.saturating_add(phase.0),
                    total.saturating_add(phase.1),
                )
            },
        );
        let status = if total > 0 && completed == total {
            WorkStatus::Complete
        } else if self
            .phases
            .values()
            .flat_map(|phase| phase.changes.values())
            .any(|change| change.implementation_status == WorkStatus::Blocked)
        {
            WorkStatus::Blocked
        } else if completed > 0 {
            WorkStatus::InProgress
        } else {
            WorkStatus::Pending
        };
        self.completion.insert(
            CompletionDimension::Implementation,
            Completion {
                completed,
                total,
                status,
                summary: None,
                blockers: Vec::new(),
            },
        );
    }
}

fn phase_implementation_counts(phase: &Phase) -> (u64, u64) {
    let derived_completed = phase
        .changes
        .values()
        .filter(|change| change.implementation_status.is_complete())
        .count() as u64;
    let derived_total = phase.changes.len() as u64;
    let Some(baseline) = phase.legacy_completion_baseline.as_ref() else {
        return (derived_completed, derived_total);
    };

    let imported_initial_completed = baseline
        .imported_change_statuses
        .values()
        .filter(|status| status.is_complete())
        .count() as i128;
    let imported_current_completed = baseline
        .imported_change_statuses
        .keys()
        .filter_map(|id| phase.changes.get(id))
        .filter(|change| change.implementation_status.is_complete())
        .count() as i128;
    let new_changes = phase
        .changes
        .iter()
        .filter(|(id, _)| !baseline.imported_change_statuses.contains_key(*id));
    let mut new_total = 0_u64;
    let mut new_completed = 0_u64;
    for (_, change) in new_changes {
        new_total = new_total.saturating_add(1);
        new_completed += u64::from(change.implementation_status.is_complete());
    }

    let total = baseline.total.saturating_add(new_total);
    let completed = (baseline.completed as i128 + imported_current_completed
        - imported_initial_completed
        + new_completed as i128)
        .clamp(0, total as i128) as u64;
    (completed, total)
}

impl DeviceRecord {
    /// An active device record for enrollment at `revision`, with the key id derived from (and
    /// validated against) the base64 Ed25519 public key a teammate shared.
    pub fn enrollable(device_id: &str, public_key: &str, revision: u64) -> Result<Self> {
        let decoded = BASE64
            .decode(public_key.trim())
            .map_err(|error| RuntimeError::InvalidState(format!("public key is not base64: {error}")))?;
        let device = Self {
            device_id: device_id.into(),
            key_id: format!("ed25519:{:x}", Sha256::digest(&decoded)),
            public_key: public_key.trim().into(),
            status: DeviceStatus::Active,
            enrolled_at_revision: revision,
            revoked_at_revision: None,
        };
        validate_device_record(&device, revision)?;
        Ok(device)
    }
}

fn validate_device_record(device: &DeviceRecord, revision: u64) -> Result<()> {
    let public_key =
        BASE64
            .decode(&device.public_key)
            .map_err(|error| RuntimeError::Signature {
                revision,
                reason: error.to_string(),
            })?;
    let public_key: [u8; 32] = public_key.try_into().map_err(|_| RuntimeError::Signature {
        revision,
        reason: "Ed25519 public key must contain 32 bytes".into(),
    })?;
    let expected = format!("ed25519:{:x}", Sha256::digest(public_key));
    if expected != device.key_id {
        return Err(RuntimeError::Signature {
            revision,
            reason: "device key id does not match its public key".into(),
        });
    }
    Ok(())
}

pub fn replay_events(events: &[Event]) -> Result<RuntimeState> {
    let mut state = RuntimeState::default();
    let mut ids = HashSet::new();
    for event in events {
        if !ids.insert(event.event_id.clone()) {
            return Err(RuntimeError::DuplicateEvent(event.event_id.clone()));
        }
        state.apply(event)?;
    }
    Ok(state)
}

fn read_event_file(path: &Path) -> Result<Vec<Event>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut events = Vec::new();
    for line in BufReader::new(File::open(path)?).lines() {
        let line = line?;
        if !line.trim().is_empty() {
            events.push(serde_json::from_str(&line)?);
        }
    }
    Ok(events)
}

/// Verify the exact pre-replica v2 wire representation before migration.
///
/// Those journals included two now-obsolete nullable envelope keys. Dropping
/// unknown keys during `Event` deserialization changes the canonical bytes and
/// makes an otherwise valid historical signature appear forged. This verifier
/// is deliberately private to migration: it authenticates the raw JSON object,
/// permits only the one known historical key set, and validates the scalar
/// chain before the events are re-signed into the current replica schema.
fn validate_pre_replica_v2_journal(path: &Path, events: &[Event]) -> Result<()> {
    const LEGACY_KEYS: &[&str] = &[
        "actor",
        "causalParent",
        "commandId",
        "eventId",
        "expectedRevision",
        "fencingToken",
        "integrityHash",
        "kind",
        "leaseId",
        "previousHash",
        "projectId",
        "revision",
        "runId",
        "schemaVersion",
        "signature",
        "signerKeyId",
        "signerPublicKey",
        "timestamp",
    ];
    let allowed = LEGACY_KEYS.iter().copied().collect::<HashSet<_>>();
    let lines = BufReader::new(File::open(path)?)
        .lines()
        .filter_map(|line| match line {
            Ok(line) if line.trim().is_empty() => None,
            other => Some(other),
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if lines.len() != events.len() {
        return Err(RuntimeError::InvalidState(format!(
            "legacy journal line count {} does not match decoded event count {}",
            lines.len(),
            events.len()
        )));
    }

    let mut previous_event_id: Option<&str> = None;
    let mut previous_hash: Option<&str> = None;
    let mut project_id: Option<&str> = None;
    let mut run_id: Option<&str> = None;
    let mut event_ids = HashSet::new();
    let mut command_ids = HashSet::new();
    for (index, (line, event)) in lines.iter().zip(events).enumerate() {
        if event.schema_version != EVENT_SCHEMA_VERSION
            || !event.replica_id.is_empty()
            || event.lamport != 0
            || !event.frontier.is_empty()
        {
            return Err(RuntimeError::InvalidState(format!(
                "event {} is not a pre-replica v2 migration event",
                event.event_id
            )));
        }
        let mut raw: serde_json::Value = serde_json::from_str(line)?;
        let object = raw.as_object_mut().ok_or_else(|| {
            RuntimeError::InvalidState("legacy journal event must be a JSON object".into())
        })?;
        if let Some(unexpected) = object.keys().find(|key| !allowed.contains(key.as_str())) {
            return Err(RuntimeError::InvalidState(format!(
                "legacy journal event contains unsupported key {unexpected}"
            )));
        }
        let stored_hash = object
            .get("integrityHash")
            .and_then(serde_json::Value::as_str)
            .ok_or(RuntimeError::Integrity {
                revision: event.revision,
            })?
            .to_owned();
        let signature = object
            .get("signature")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| RuntimeError::Signature {
                revision: event.revision,
                reason: "legacy signature is missing".into(),
            })?
            .to_owned();
        let signer_key_id = object
            .get("signerKeyId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| RuntimeError::Signature {
                revision: event.revision,
                reason: "legacy signerKeyId is missing".into(),
            })?
            .to_owned();
        let signer_public_key = object
            .get("signerPublicKey")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| RuntimeError::Signature {
                revision: event.revision,
                reason: "legacy signerPublicKey is missing".into(),
            })?
            .to_owned();
        object.insert(
            "integrityHash".into(),
            serde_json::Value::String(String::new()),
        );
        object.remove("signature");
        let unsigned = serde_jcs::to_vec(&raw)
            .map_err(|error| RuntimeError::InvalidState(error.to_string()))?;
        if format!("{:x}", Sha256::digest(&unsigned)) != stored_hash {
            return Err(RuntimeError::Integrity {
                revision: event.revision,
            });
        }
        if !verify_ed25519_signature(&signer_public_key, &unsigned, &signature) {
            return Err(RuntimeError::Signature {
                revision: event.revision,
                reason: "pre-replica v2 signature is invalid".into(),
            });
        }
        let public_key =
            BASE64
                .decode(&signer_public_key)
                .map_err(|error| RuntimeError::Signature {
                    revision: event.revision,
                    reason: error.to_string(),
                })?;
        if format!("ed25519:{:x}", Sha256::digest(public_key)) != signer_key_id {
            return Err(RuntimeError::Signature {
                revision: event.revision,
                reason: "legacy signerKeyId does not match signerPublicKey".into(),
            });
        }

        let expected_revision = index as u64 + 1;
        if event.revision != expected_revision || event.expected_revision + 1 != event.revision {
            return Err(RuntimeError::RevisionConflict {
                expected: expected_revision,
                actual: event.revision,
            });
        }
        if event.causal_parent.as_deref() != previous_event_id {
            return Err(RuntimeError::CausalChain {
                revision: event.revision,
            });
        }
        if event.previous_hash.as_deref() != previous_hash {
            return Err(RuntimeError::Integrity {
                revision: event.revision,
            });
        }
        if project_id.is_some_and(|project_id| project_id != event.project_id)
            || run_id.is_some_and(|run_id| run_id != event.run_id)
        {
            return Err(RuntimeError::InvalidState(
                "legacy journal changes projectId or runId mid-chain".into(),
            ));
        }
        if !event_ids.insert(event.event_id.as_str()) {
            return Err(RuntimeError::DuplicateEvent(event.event_id.clone()));
        }
        if let Some(command_id) = event.command_id.as_deref() {
            if !command_ids.insert(command_id) {
                return Err(RuntimeError::DuplicateCommand(command_id.into()));
            }
        }
        project_id.get_or_insert(&event.project_id);
        run_id.get_or_insert(&event.run_id);
        previous_event_id = Some(&event.event_id);
        previous_hash = Some(&event.integrity_hash);
    }
    Ok(())
}

fn validate_journal_for_migration(path: &Path, events: &[Event]) -> Result<()> {
    if events.iter().all(|event| {
        event.schema_version == EVENT_SCHEMA_VERSION
            && event.replica_id.is_empty()
            && event.lamport == 0
            && event.frontier.is_empty()
    }) {
        validate_pre_replica_v2_journal(path, events)
    } else {
        replay_events(events).map(|_| ())
    }
}

fn resign_journal_events(
    source_events: &[Event],
    project_id: &str,
    replica_id: &str,
    signer: &DeviceSigner,
) -> Result<Vec<Event>> {
    let mut migrated = Vec::with_capacity(source_events.len());
    let mut frontier = CausalFrontier::empty();
    let mut previous_event_id = None;
    let mut previous_hash = None;
    for source in source_events {
        let lamport = frontier.next_lamport(replica_id);
        let mut event = Event {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id: project_id.into(),
            replica_id: replica_id.into(),
            run_id: source.run_id.clone(),
            event_id: Uuid::new_v4().to_string(),
            command_id: source.command_id.clone(),
            revision: frontier.derived_revision().saturating_add(1),
            expected_revision: frontier.derived_revision(),
            lamport,
            frontier: frontier.clone(),
            causal_parent: previous_event_id.clone(),
            actor: source.actor.clone(),
            actor_id: source.actor.id.clone(),
            timestamp: source.timestamp,
            kind: source.kind.clone(),
            previous_hash: previous_hash.clone(),
            migration_provenance: Some(MigrationProvenance {
                source_project_id: source.project_id.clone(),
                source_replica_id: (!source.replica_id.is_empty())
                    .then(|| source.replica_id.clone()),
                source_event_id: source.event_id.clone(),
                source_integrity_hash: source.integrity_hash.clone(),
                source_previous_hash: source.previous_hash.clone(),
            }),
            integrity_hash: String::new(),
            signer_key_id: None,
            signer_public_key: None,
            signature: None,
        };
        event.seal(signer)?;
        previous_event_id = Some(event.event_id.clone());
        previous_hash = Some(event.integrity_hash.clone());
        frontier.advance(replica_id, lamport);
        migrated.push(event);
    }
    replay_events(&migrated)?;
    Ok(migrated)
}

fn validate_migrated_provenance(
    migrated: &[Event],
    original: &[Event],
    replica_id: &str,
) -> Result<()> {
    if migrated.len() != original.len() {
        return Err(RuntimeError::InvalidState(format!(
            "active replica journal has {} events but archived v1 journal has {}",
            migrated.len(),
            original.len()
        )));
    }
    for (migrated, original) in migrated.iter().zip(original) {
        let provenance = migrated.migration_provenance.as_ref().ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "migrated event {} has no source provenance",
                migrated.event_id
            ))
        })?;
        if migrated.replica_id != replica_id
            || provenance.source_event_id != original.event_id
            || provenance.source_integrity_hash != original.integrity_hash
        {
            return Err(RuntimeError::InvalidState(format!(
                "migrated event {} does not match archived source event {}",
                migrated.event_id, original.event_id
            )));
        }
    }
    replay_events(migrated)?;
    Ok(())
}

fn write_event_file_atomic(path: &Path, events: &[Event]) -> Result<()> {
    if path.exists() {
        return Err(RuntimeError::InvalidState(format!(
            "refusing to overwrite existing replica journal {}",
            path.display()
        )));
    }
    let parent = path.parent().ok_or_else(|| {
        RuntimeError::InvalidState(format!("{} has no parent directory", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".events.jsonl.{}.tmp", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(&temporary)?;
    for event in events {
        serde_json::to_writer(&mut file, event)?;
        file.write_all(b"\n")?;
    }
    file.sync_all()?;
    crate::platform::replace_file(&temporary, path)?;
    crate::platform::sync_directory(parent)?;
    Ok(())
}

fn replace_event_file_atomic(path: &Path, events: &[Event]) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        RuntimeError::InvalidState(format!("{} has no parent directory", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".events.jsonl.{}.tmp", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(&temporary)?;
    for event in events {
        serde_json::to_writer(&mut file, event)?;
        file.write_all(b"\n")?;
    }
    file.sync_all()?;
    crate::platform::replace_file(&temporary, path)?;
    crate::platform::sync_directory(parent)?;
    Ok(())
}

/// Apply one already committed event to an in-memory state machine.
///
/// Storage integrations use this entry point after an event is durable. It
/// deliberately does not create, sign, append, or project anything: those are
/// journal-writer and projection-worker concerns.
pub fn apply_committed_event(state: &mut RuntimeState, event: &Event) -> Result<()> {
    state.apply(event)
}

fn valid_work_transition(from: &WorkStatus, to: &WorkStatus) -> bool {
    use WorkStatus::*;
    matches!(
        (from, to),
        (Pending, InProgress)
            | (Pending, Blocked)
            | (Pending, Cancelled)
            | (InProgress, Blocked)
            | (InProgress, Complete)
            | (InProgress, Cancelled)
            | (Blocked, InProgress)
            | (Blocked, Cancelled)
    )
}

fn valid_transition(from: &LifecycleState, to: &LifecycleState) -> bool {
    use LifecycleState::*;
    matches!(
        (from, to),
        (Ready, Running)
            | (Ready, Paused)
            | (Running, PauseRequested)
            | (PauseRequested, Paused)
            | (Running, Paused)
            | (Running, Blocked)
            | (Blocked, Paused)
            | (Paused, Running)
            | (Blocked, Running)
            | (Running, Completed)
            | (Ready, Cancelled)
            | (Running, Cancelled)
            | (PauseRequested, Cancelled)
            | (Paused, Cancelled)
            | (Blocked, Cancelled)
            | (Ready, Failed)
            | (Running, Failed)
            | (PauseRequested, Failed)
            | (Paused, Failed)
            | (Blocked, Failed)
    )
}

#[derive(Debug, Clone)]
pub struct Runtime {
    root: PathBuf,
    project_root: PathBuf,
    replica_id: String,
    key_storage: KeyStorage,
    read_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyStorage {
    /// Compatibility mode for repositories that have not established a
    /// canonical project identity yet.
    LegacyRuntimeFile,
    /// Canonical runtimes use the host credential store, unless an explicit
    /// headless key file is configured.
    PlatformCredentialStore,
}

fn canonical_runtime_root(project_id: &str) -> PathBuf {
    let data_root = std::env::var_os("PROMETHEUS_DATA_DIR")
        .map(PathBuf::from)
        .or_else(dirs_next::data_local_dir)
        .unwrap_or_else(|| std::env::temp_dir().join("prometheus-data"));
    canonical_runtime_root_at(&data_root, project_id)
}

fn canonical_runtime_root_at(data_root: &Path, project_id: &str) -> PathBuf {
    data_root
        .join("prometheus")
        .join("kbd")
        .join("projects")
        .join(project_id)
}

fn repository_fingerprint(project_root: &Path) -> String {
    let repository_identity = fs::read_to_string(project_root.join(".git/config"))
        .ok()
        .and_then(|config| {
            config
                .lines()
                .map(str::trim)
                .find_map(|line| line.strip_prefix("url = ").map(str::to_owned))
        })
        .unwrap_or_else(|| {
            project_root
                .canonicalize()
                .unwrap_or_else(|_| project_root.to_path_buf())
                .to_string_lossy()
                .into_owned()
        });
    format!(
        "sha256:{:x}",
        Sha256::digest(repository_identity.as_bytes())
    )
}

fn read_project_manifest(project_root: &Path) -> Result<Option<ProjectManifest>> {
    let path = project_root.join(".prometheus").join("project.json");
    if !path.exists() {
        return Ok(None);
    }
    let manifest: ProjectManifest = serde_json::from_reader(File::open(&path)?)?;
    if manifest.schema_version != "1"
        || Uuid::parse_str(&manifest.project_id).is_err()
        || !manifest.repository_fingerprint.starts_with("sha256:")
    {
        return Err(RuntimeError::InvalidState(format!(
            "{} is not a valid immutable project identity manifest",
            path.display()
        )));
    }
    Ok(Some(manifest))
}

fn ensure_project_manifest(project_root: &Path) -> Result<ProjectManifest> {
    if let Some(manifest) = read_project_manifest(project_root)? {
        return Ok(manifest);
    }
    let manifest = ProjectManifest {
        schema_version: "1".into(),
        project_id: Uuid::new_v4().to_string(),
        repository_fingerprint: repository_fingerprint(project_root),
    };
    let path = project_root.join(".prometheus").join("project.json");
    atomic_json(&path, &serde_json::to_value(&manifest)?)?;
    Ok(manifest)
}

impl Runtime {
    /// Complete the durable authority startup sequence exactly once.
    ///
    /// Recovery must precede reconciliation: a final interrupted JSONL append
    /// can otherwise make the first document import fail before the tail has
    /// been normalized or archived. Keeping this sequence in the runtime
    /// constructors also prevents higher-level facades from replaying the same
    /// journal into Loro a second time during startup.
    fn finish_authority_open(runtime: Self) -> Result<Self> {
        runtime.recover_journal_tail()?;
        runtime.reconcile_project_document()?;
        Ok(runtime)
    }

    pub fn open(project_root: impl AsRef<Path>) -> Self {
        let project_root = project_root.as_ref().to_path_buf();
        let manifest = read_project_manifest(&project_root).ok().flatten();
        let (root, key_storage) = manifest
            .map(|manifest| {
                (
                    canonical_runtime_root(&manifest.project_id),
                    KeyStorage::PlatformCredentialStore,
                )
            })
            .unwrap_or_else(|| {
                (
                    project_root.join(".kbd-orchestrator").join("runtime"),
                    KeyStorage::LegacyRuntimeFile,
                )
            });
        Self {
            root,
            project_root,
            replica_id: "legacy".into(),
            key_storage,
            read_only: false,
        }
    }

    /// Open the platform-owned canonical runtime, creating the repository's
    /// immutable identity manifest when it does not yet exist.
    pub fn open_canonical(project_root: impl AsRef<Path>) -> Result<Self> {
        let project_root = fs::canonicalize(project_root.as_ref())?;
        let manifest = ensure_project_manifest(&project_root)?;
        let registration = registry::ProjectRegistry::open().register_existing(&project_root)?;
        let runtime = Self {
            root: canonical_runtime_root(&manifest.project_id),
            project_root,
            replica_id: registration.registration.replica_id,
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: registration.registration.read_only,
        };
        Self::finish_authority_open(runtime)
    }

    /// Open an existing canonical runtime for a bounded read-only snapshot.
    ///
    /// This deliberately avoids registry mutation, journal-tail recovery, and
    /// Loro reconciliation. Callers must use it only for non-mutating checks
    /// such as a guard precommit evaluation; every typed mutation continues to
    /// use `open_canonical` and its full recovery contract.
    pub fn open_canonical_snapshot(project_root: impl AsRef<Path>) -> Result<Self> {
        let project_root = fs::canonicalize(project_root.as_ref())?;
        let manifest = read_project_manifest(&project_root)?.ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "project {} has no identity manifest",
                project_root.display()
            ))
        })?;
        let registration = registry::ProjectRegistry::open()
            .lookup_path(&project_root)?
            .ok_or_else(|| {
                RuntimeError::InvalidState(format!(
                    "project {} is not registered",
                    project_root.display()
                ))
            })?;
        if registration.project_id != manifest.project_id {
            return Err(RuntimeError::ProjectMismatch {
                supplied: manifest.project_id,
                current: registration.project_id,
            });
        }
        Ok(Self {
            root: canonical_runtime_root(&manifest.project_id),
            project_root,
            replica_id: registration.replica_id,
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: registration.read_only,
        })
    }

    /// Open only existing identity/registration for projection-only migration.
    ///
    /// Unlike general snapshot startup, this must not call registry.lookup_path:
    /// its load path can create a registry and lock even when the caller only
    /// wants an inventory. Missing or malformed identities fail without writes.
    pub fn open_projection_migration(project_root: impl AsRef<Path>) -> Result<Self> {
        #[cfg(not(unix))]
        {
            let _ = project_root;
            return Err(RuntimeError::InvalidState(
                "projection migration requires anchored no-follow filesystem support on this platform".into(),
            ));
        }
        #[cfg(unix)]
        {
            let project_root = fs::canonicalize(project_root.as_ref())?;
            let project = ProjectionDirectory::open(&project_root)?;
            let manifest = projection_manifest(&project)?;
            let registry = registry::ProjectRegistry::open();
            let directory = ProjectionDirectory::open(registry.root())?;
            let bytes = directory.read("registry.json")?.ok_or_else(|| {
                RuntimeError::InvalidState("existing registry.json is required; no registry is initialized".into())
            })?;
            let document: registry::RegistryDocument = serde_json::from_slice(&bytes)?;
            if document.schema_version != registry::REGISTRY_SCHEMA_VERSION {
                return Err(RuntimeError::InvalidState("unsupported existing registry schema".into()));
            }
            let path = project_root.to_str().ok_or_else(|| {
                RuntimeError::InvalidState("registered project path must be UTF-8".into())
            })?;
            let registration = document.replicas.get(path).ok_or_else(|| {
                RuntimeError::InvalidState("project is not registered; no identity or replica is created".into())
            })?;
            if registration.project_id != manifest.project_id
                || Uuid::parse_str(&registration.replica_id).is_err()
            {
                return Err(RuntimeError::InvalidState("existing project/replica registration does not match its identity".into()));
            }
            let _existing_authority = directory.directory(
                &PathBuf::from("projects").join(&manifest.project_id), false,
            )?;
            Ok(Self {
                root: registry.root().join("projects").join(&manifest.project_id),
                project_root, replica_id: registration.replica_id.clone(),
                key_storage: KeyStorage::PlatformCredentialStore,
                read_only: registration.read_only,
            })
        }
    }

    /// Open a canonical runtime beneath an explicit application-data root.
    /// This is used by hermetic tests and managed/headless deployments.
    pub fn open_canonical_at(
        project_root: impl AsRef<Path>,
        data_root: impl AsRef<Path>,
    ) -> Result<Self> {
        let project_root = fs::canonicalize(project_root.as_ref())?;
        let manifest = ensure_project_manifest(&project_root)?;
        let registration = registry::ProjectRegistry::open_at(data_root.as_ref())
            .register_existing(&project_root)?;
        let runtime = Self {
            root: canonical_runtime_root_at(data_root.as_ref(), &manifest.project_id),
            project_root,
            replica_id: registration.registration.replica_id,
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: registration.registration.read_only,
        };
        Self::finish_authority_open(runtime)
    }

    /// Open an already-registered replica from the platform data root without
    /// changing its registry classification.
    pub fn open_registered(project_root: &Path, expected_project_id: &str) -> Result<Self> {
        let data_root = std::env::var_os("PROMETHEUS_DATA_DIR")
            .map(PathBuf::from)
            .or_else(dirs_next::data_local_dir)
            .unwrap_or_else(|| std::env::temp_dir().join("prometheus-data"));
        Self::open_registered_at(project_root, &data_root, expected_project_id)
    }

    /// Open an already-registered replica without changing its classification.
    /// Intended for daemon routing and offline migration utilities.
    pub fn open_registered_at(
        project_root: &Path,
        data_root: &Path,
        expected_project_id: &str,
    ) -> Result<Self> {
        let project_root = fs::canonicalize(project_root)?;
        let manifest = read_project_manifest(&project_root)?.ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "registered project {} has no identity manifest",
                project_root.display()
            ))
        })?;
        if manifest.project_id != expected_project_id {
            return Err(RuntimeError::ProjectMismatch {
                supplied: manifest.project_id,
                current: expected_project_id.into(),
            });
        }
        let registration = registry::ProjectRegistry::open_at(data_root)
            .lookup_path(&project_root)?
            .ok_or_else(|| {
                RuntimeError::InvalidState(format!(
                    "project {} is not registered",
                    project_root.display()
                ))
            })?;
        let runtime = Self {
            root: canonical_runtime_root_at(data_root, expected_project_id),
            project_root,
            replica_id: registration.replica_id,
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: registration.read_only,
        };
        Self::finish_authority_open(runtime)
    }

    pub fn runtime_root(&self) -> &Path {
        &self.root
    }

    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    pub fn replica_id(&self) -> &str {
        &self.replica_id
    }

    pub fn events_path(&self) -> PathBuf {
        self.journal_root().join("events.jsonl")
    }

    fn lock_path(&self) -> PathBuf {
        self.journal_root().join("runtime.lock")
    }

    pub fn journal_lock_path(&self) -> PathBuf {
        self.lock_path()
    }

    fn journal_root(&self) -> PathBuf {
        match self.key_storage {
            KeyStorage::LegacyRuntimeFile => self.root.clone(),
            KeyStorage::PlatformCredentialStore => {
                self.root.join("replicas").join(&self.replica_id)
            }
        }
    }

    pub fn project_document(&self) -> Option<ProjectDocument> {
        (self.key_storage == KeyStorage::PlatformCredentialStore).then(|| {
            let project_id = self
                .project_manifest(false)
                .ok()
                .flatten()
                .map(|manifest| manifest.project_id)
                .unwrap_or_default();
            ProjectDocument::open(&self.root, project_id)
        })
    }

    fn device_key_path(&self) -> PathBuf {
        self.root.join("device-key.json")
    }

    pub fn device_signer(&self) -> Result<DeviceSigner> {
        let state = self.fold_authority_events(&self.events()?)?;
        self.device_signer_for_requirement(
            &state,
            if state.revision == 0 {
                authority::SignerRequirement::Bootstrap
            } else {
                authority::SignerRequirement::ActiveDevice
            },
        )
    }

    /// This machine's signing identity for the project, discovered in the same order used when
    /// signing (explicit key file, managed sovereign-sync key, then project key storage). The key
    /// is created in local key storage if absent; the journal is never written. A teammate shares
    /// the result with an operator, who enrolls it with `prometheus kbd device enroll`.
    pub fn local_device_identity(&self) -> Result<DeviceIdentity> {
        let signer = if let Some(path) = std::env::var_os("PROMETHEUS_DEVICE_KEY_FILE") {
            load_device_key(Path::new(&path))?
        } else if let Some(path) = self
            .uses_managed_canonical_data_root()
            .then(managed_device_key_path)
            .flatten()
            .filter(|path| path.is_file())
        {
            load_device_key(&path)?
        } else {
            match self.key_storage {
                KeyStorage::LegacyRuntimeFile => self.legacy_file_device_signer()?,
                KeyStorage::PlatformCredentialStore => self.platform_device_signer()?,
            }
        };
        Ok(DeviceIdentity {
            device_id: device_identity(),
            key_id: signer.key_id().into(),
            public_key: signer.public_key().into(),
        })
    }

    fn device_signer_for_actor(&self, state: &KbdStateV2, actor: &Actor) -> Result<DeviceSigner> {
        self.device_signer_for_requirement(
            state,
            authority::SignerRequirement::for_actor(state, actor),
        )
    }

    fn device_signer_for_requirement(
        &self,
        state: &KbdStateV2,
        requirement: authority::SignerRequirement,
    ) -> Result<DeviceSigner> {
        if let Some(path) = std::env::var_os("PROMETHEUS_DEVICE_KEY_FILE") {
            let signer = load_device_key(Path::new(&path))?;
            if requirement.accepts(state, signer.key_id()) {
                return Ok(signer);
            }
            return Err(RuntimeError::InvalidState(format!(
                "explicit PROMETHEUS_DEVICE_KEY_FILE signer {} is not the journal's {}; {ENROLLMENT_HINT}",
                signer.key_id(),
                requirement.label()
            )));
        }
        // The managed sovereign-sync service and interactive KBD clients must
        // sign as the same enrolled device. The installer places that shared
        // same-user key here and injects the explicit environment variable into
        // launchd; shells do not inherit launchd's environment, so discover the
        // existing key for canonical runtimes before creating/using a separate
        // per-project credential-store identity.
        if self.uses_managed_canonical_data_root() {
            if let Some(path) = managed_device_key_path().filter(|path| path.is_file()) {
                let signer = load_device_key(&path).map_err(|error| {
                    RuntimeError::InvalidState(format!(
                        "managed sovereign-sync device key {} is unusable: {error}; repair or remove the user-local key and reinstall/restart sovereign-sync",
                        path.display()
                    ))
                })?;
                if requirement.accepts(state, signer.key_id()) {
                    return Ok(signer);
                }
            }
        }

        let signer = match self.key_storage {
            KeyStorage::LegacyRuntimeFile if state.revision == 0 => {
                Some(self.legacy_file_device_signer()?)
            }
            KeyStorage::LegacyRuntimeFile => {
                let path = self.device_key_path();
                path.is_file().then(|| load_device_key(&path)).transpose()?
            }
            KeyStorage::PlatformCredentialStore if state.revision == 0 => {
                Some(self.platform_device_signer()?)
            }
            KeyStorage::PlatformCredentialStore => self.platform_device_signer_existing()?,
        };
        if let Some(signer) = signer.filter(|signer| requirement.accepts(state, signer.key_id())) {
            return Ok(signer);
        }
        Err(RuntimeError::InvalidState(format!(
            "no discoverable key satisfies the journal's {}; {ENROLLMENT_HINT}",
            requirement.label()
        )))
    }

    fn uses_managed_canonical_data_root(&self) -> bool {
        if self.key_storage != KeyStorage::PlatformCredentialStore {
            return false;
        }
        let configured = std::env::var_os("PROMETHEUS_DATA_DIR").map(PathBuf::from);
        configured
            .into_iter()
            .chain(dirs_next::data_local_dir())
            .any(|root| {
                self.root
                    .starts_with(root.join("prometheus").join("kbd").join("projects"))
            })
    }

    fn legacy_file_device_signer(&self) -> Result<DeviceSigner> {
        let path = self.device_key_path();
        if path.exists() {
            return load_device_key(&path);
        }
        fs::create_dir_all(&self.root)?;
        let signer = DeviceSigner::generate();
        let stored = stored_device_key(&signer);
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        crate::platform::owner_only(&mut options);
        match options.open(&path) {
            Ok(mut file) => {
                serde_json::to_writer_pretty(&mut file, &stored)?;
                file.write_all(b"\n")?;
                file.sync_all()?;
                crate::platform::sync_directory(&self.root)?;
                Ok(signer)
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => self.device_signer(),
            Err(error) => Err(error.into()),
        }
    }

    fn platform_device_signer(&self) -> Result<DeviceSigner> {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            fs::create_dir_all(&self.root)?;
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(self.root.join("key-storage.lock"))?;
            lock.lock_exclusive()?;
            let result = self.platform_device_signer_locked();
            FileExt::unlock(&lock)?;
            result
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            Err(RuntimeError::InvalidState(
                "this platform has no supported OS credential store; configure an existing mode-0600 PROMETHEUS_DEVICE_KEY_FILE".into(),
            ))
        }
    }

    fn platform_device_signer_existing(&self) -> Result<Option<DeviceSigner>> {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            fs::create_dir_all(&self.root)?;
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(self.root.join("key-storage.lock"))?;
            lock.lock_exclusive()?;
            let result = self.platform_device_signer_existing_locked();
            FileExt::unlock(&lock)?;
            result
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            Ok(None)
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn platform_device_signer_locked(&self) -> Result<DeviceSigner> {
        let manifest = read_project_manifest(&self.project_root)?.ok_or_else(|| {
            RuntimeError::InvalidState(
                "canonical key storage requires .prometheus/project.json".into(),
            )
        })?;
        let account = format!("{}:{}", manifest.project_id, device_identity());
        let entry = keyring::Entry::new("prometheus-kbd-device", &account).map_err(|error| {
            RuntimeError::InvalidState(format!("cannot open OS credential store: {error}"))
        })?;
        match entry.get_secret() {
            Ok(secret) => signer_from_stored(serde_json::from_slice(&secret)?),
            Err(keyring::Error::NoEntry) => {
                let signer = DeviceSigner::generate();
                let encoded = serde_json::to_vec(&stored_device_key(&signer))?;
                entry.set_secret(&encoded).map_err(|error| {
                    RuntimeError::InvalidState(format!(
                        "cannot persist device key in OS credential store: {error}; configure an existing mode-0600 PROMETHEUS_DEVICE_KEY_FILE for a headless host"
                    ))
                })?;
                Ok(signer)
            }
            Err(error) => Err(RuntimeError::InvalidState(format!(
                "cannot read device key from OS credential store: {error}; configure an existing mode-0600 PROMETHEUS_DEVICE_KEY_FILE for a headless host"
            ))),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn platform_device_signer_existing_locked(&self) -> Result<Option<DeviceSigner>> {
        let manifest = read_project_manifest(&self.project_root)?.ok_or_else(|| {
            RuntimeError::InvalidState(
                "canonical key storage requires .prometheus/project.json".into(),
            )
        })?;
        let account = format!("{}:{}", manifest.project_id, device_identity());
        let entry = keyring::Entry::new("prometheus-kbd-device", &account).map_err(|error| {
            RuntimeError::InvalidState(format!("cannot open OS credential store: {error}"))
        })?;
        match entry.get_secret() {
            Ok(secret) => Ok(Some(signer_from_stored(serde_json::from_slice(&secret)?)?)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(RuntimeError::InvalidState(format!(
                "cannot read device key from OS credential store: {error}; unlock or repair the credential store before writing"
            ))),
        }
    }

    pub fn project_manifest(&self, create: bool) -> Result<Option<ProjectManifest>> {
        if create {
            Ok(Some(ensure_project_manifest(&self.project_root)?))
        } else {
            read_project_manifest(&self.project_root)
        }
    }

    pub fn events(&self) -> Result<Vec<Event>> {
        if let Some(document) = self.project_document() {
            let events = document.events()?;
            if !events.is_empty() {
                return Ok(events);
            }
        }
        self.journal_events()
    }

    fn journal_events(&self) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        for path in self.journal_event_paths()? {
            let file = File::open(path)?;
            for line in BufReader::new(file).lines() {
                let line = line?;
                if !line.trim().is_empty() {
                    events.push(serde_json::from_str(&line)?);
                }
            }
        }
        Ok(events)
    }

    fn journal_event_paths(&self) -> Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        let archive_dir = self.journal_root().join("archives");
        if archive_dir.exists() {
            for entry in fs::read_dir(archive_dir)? {
                let path = entry?.path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "jsonl")
                {
                    paths.push(path);
                }
            }
            paths.sort();
        }
        if self.events_path().exists() {
            paths.push(self.events_path());
        }
        Ok(paths)
    }

    pub fn replica_events(&self) -> Result<Vec<Event>> {
        self.journal_events()
    }

    /// Import every fsynced local journal entry that is not yet present in the
    /// authoritative project document. This is safe to call on every startup
    /// and closes a crash window between journal fsync and Loro snapshot fsync.
    pub fn reconcile_project_document(&self) -> Result<usize> {
        let Some(document) = self.project_document() else {
            return Ok(0);
        };
        document.ingest_events(&self.journal_events()?)
    }

    pub fn migrate_v1_journal(&self) -> Result<Option<JournalMigrationSummary>> {
        self.ensure_writable_replica()?;
        self.migrate_v1_journal_inner(None)
    }

    pub fn v1_journal_migration_required(&self) -> bool {
        self.key_storage == KeyStorage::PlatformCredentialStore
            && self.root.join("events.jsonl").is_file()
    }

    fn migrate_v1_journal_inner(
        &self,
        signer_override: Option<&DeviceSigner>,
    ) -> Result<Option<JournalMigrationSummary>> {
        if self.key_storage != KeyStorage::PlatformCredentialStore {
            return Ok(None);
        }
        fs::create_dir_all(&self.root)?;
        let migration_lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join("journal-migration.lock"))?;
        migration_lock.lock_exclusive()?;
        let result = (|| {
            let source_journal = self.root.join("events.jsonl");
            let archive_journal = self.root.join("events.v1.jsonl.archive");
            let active_journal = self.events_path();
            if !source_journal.exists() && !archive_journal.exists() {
                return Ok(None);
            }
            let manifest = self.project_manifest(false)?.ok_or_else(|| {
                RuntimeError::InvalidState(
                    "journal migration requires .prometheus/project.json".into(),
                )
            })?;
            let original_events = if source_journal.exists() {
                read_event_file(&source_journal)?
            } else {
                read_event_file(&archive_journal)?
            };
            let original_path = if source_journal.exists() {
                &source_journal
            } else {
                &archive_journal
            };
            validate_journal_for_migration(original_path, &original_events)?;

            let already_migrated = archive_journal.exists();
            let migrated_events = if active_journal.exists() {
                let events = read_event_file(&active_journal)?;
                validate_migrated_provenance(&events, &original_events, &self.replica_id)?;
                events
            } else {
                let owned_signer;
                let signer = if let Some(signer) = signer_override {
                    signer
                } else {
                    owned_signer = self.device_signer()?;
                    &owned_signer
                };
                let events = resign_journal_events(
                    &original_events,
                    &manifest.project_id,
                    &self.replica_id,
                    signer,
                )?;
                write_event_file_atomic(&active_journal, &events)?;
                events
            };

            let document = self.project_document().ok_or_else(|| {
                RuntimeError::InvalidState("canonical project document is unavailable".into())
            })?;
            document.ingest_events(&migrated_events)?;

            if source_journal.exists() {
                if archive_journal.exists() {
                    return Err(RuntimeError::InvalidState(format!(
                        "both {} and {} exist; preserve both and adjudicate before retrying",
                        source_journal.display(),
                        archive_journal.display()
                    )));
                }
                fs::rename(&source_journal, &archive_journal)?;
                crate::platform::sync_directory(&self.root)?;
            }
            let archive_bytes = fs::read(&archive_journal)?;
            let archive_sha256 = format!("{:x}", Sha256::digest(&archive_bytes));
            atomic_text(
                &archive_journal.with_extension("archive.sha256"),
                &format!(
                    "{}  {}\n",
                    archive_sha256,
                    archive_journal
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ),
            )?;
            let rollback_instructions = self.root.join("JOURNAL-MIGRATION-ROLLBACK.md");
            atomic_text(
                &rollback_instructions,
                &format!(
                    "# KBD journal migration rollback\n\n\
                     1. Stop Sovereign Sync.\n\
                     2. Verify `{checksum}` against `{archive}`.\n\
                     3. Move `{active}` and `{document}` to timestamped archive names; do not delete them.\n\
                     4. Rename `{archive}` back to `{source}`.\n\
                     5. Restart the migration and verify journal/document equivalence before service startup.\n",
                    checksum = archive_journal.with_extension("archive.sha256").display(),
                    archive = archive_journal.display(),
                    active = active_journal.display(),
                    document = document.path().display(),
                    source = source_journal.display(),
                ),
            )?;
            Ok(Some(JournalMigrationSummary {
                project_id: manifest.project_id,
                replica_id: self.replica_id.clone(),
                source_journal,
                archive_journal,
                active_journal,
                project_document: document.path(),
                rollback_instructions,
                original_events: original_events.len(),
                migrated_events: migrated_events.len(),
                archive_sha256,
                already_migrated,
            }))
        })();
        FileExt::unlock(&migration_lock)?;
        result
    }

    /// Normalize or recover an interrupted final journal append.
    ///
    /// A complete JSON event without its trailing newline is normalized in
    /// place. An invalid unterminated tail is first archived beside the
    /// journal with a SHA-256 checksum, then the journal is truncated to its
    /// last complete newline. Interior corruption remains a hard replay error.
    pub fn recover_journal_tail(&self) -> Result<Option<PathBuf>> {
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()
    }

    fn recover_journal_tail_locked(&self) -> Result<Option<PathBuf>> {
        let path = self.events_path();
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)?;
        if bytes.is_empty() || bytes.ends_with(b"\n") {
            return Ok(None);
        }

        let valid_len = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        let tail = &bytes[valid_len..];
        if serde_json::from_slice::<Event>(tail).is_ok() {
            let mut file = OpenOptions::new().append(true).open(&path)?;
            file.write_all(b"\n")?;
            file.sync_data()?;
            return Ok(None);
        }

        let journal_root = self.journal_root();
        let archive = journal_root.join(format!(
            "events.jsonl.torn-{}-{}.archive",
            Utc::now().format("%Y%m%dT%H%M%S%.6fZ"),
            Uuid::new_v4()
        ));
        let mut archive_file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&archive)?;
        archive_file.write_all(tail)?;
        archive_file.sync_all()?;

        let checksum = format!("{:x}", Sha256::digest(tail));
        let checksum_path = archive.with_extension("archive.sha256");
        let mut checksum_file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&checksum_path)?;
        writeln!(
            checksum_file,
            "{}  {}",
            checksum,
            archive.file_name().unwrap_or_default().to_string_lossy()
        )?;
        checksum_file.sync_all()?;
        crate::platform::sync_directory(&journal_root)?;

        let journal = OpenOptions::new().write(true).open(&path)?;
        journal.set_len(valid_len as u64)?;
        journal.sync_data()?;
        Ok(Some(archive))
    }

    /// Export the verified audit chain as RFC 8785 canonical JSON Lines.
    pub fn export_signed_audit(&self, mut writer: impl Write) -> Result<u64> {
        self.reconcile_project_document()?;
        let events = self.events()?;
        self.fold_authority_events(&events)?;
        for event in &events {
            let bytes = if event.schema_version == "1" {
                serde_json::to_vec(event)?
            } else {
                serde_jcs::to_vec(event)
                    .map_err(|error| RuntimeError::InvalidState(error.to_string()))?
            };
            writer.write_all(&bytes)?;
            writer.write_all(b"\n")?;
        }
        Ok(events.len() as u64)
    }

    pub fn signed_audit_jsonl(&self) -> Result<(Vec<u8>, u64)> {
        let mut bytes = Vec::new();
        let event_count = self.export_signed_audit(&mut bytes)?;
        Ok((bytes, event_count))
    }

    /// Write the converged audit chain to `refs/heads/audit/kbd` using only
    /// Git plumbing. The current branch, worktree, and ordinary Git index are
    /// never read as an authority and are never modified.
    pub fn export_audit_to_git(&self) -> Result<GitAuditExport> {
        let (bytes, event_count) = self.signed_audit_jsonl()?;
        if event_count == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        let state = self.replay()?;
        let tree_path = format!("audit/kbd/{}.jsonl", state.project_id);
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        let blob = git_plumbing(
            &self.project_root,
            &["hash-object", "-w", "--stdin"],
            Some(&bytes),
            None,
        )?;
        let old_commit = git_plumbing_optional(
            &self.project_root,
            &["rev-parse", "--verify", AUDIT_GIT_REF],
            None,
        )?;
        if let Some(old_commit) = old_commit.as_deref() {
            let existing = git_plumbing_optional(
                &self.project_root,
                &["rev-parse", &format!("{old_commit}:{tree_path}")],
                None,
            )?;
            if existing.as_deref() == Some(blob.as_str()) {
                return Ok(GitAuditExport {
                    ref_name: AUDIT_GIT_REF.into(),
                    tree_path,
                    commit_id: old_commit.into(),
                    event_count,
                    sha256,
                    unchanged: true,
                });
            }
        }

        let index_path =
            std::env::temp_dir().join(format!("prometheus-kbd-audit-index-{}", Uuid::new_v4()));
        let index_guard = TemporaryGitIndex(index_path.clone());
        if let Some(old_commit) = old_commit.as_deref() {
            git_plumbing(
                &self.project_root,
                &["read-tree", old_commit],
                None,
                Some(&index_path),
            )?;
        } else {
            git_plumbing(
                &self.project_root,
                &["read-tree", "--empty"],
                None,
                Some(&index_path),
            )?;
        }
        git_plumbing(
            &self.project_root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "100644",
                &blob,
                &tree_path,
            ],
            None,
            Some(&index_path),
        )?;
        let tree = git_plumbing(&self.project_root, &["write-tree"], None, Some(&index_path))?;
        let mut commit_args = vec!["commit-tree", tree.as_str()];
        if let Some(old_commit) = old_commit.as_deref() {
            commit_args.extend(["-p", old_commit]);
        }
        let message = format!(
            "KBD audit export for {}\n\nEvents: {event_count}\nSHA-256: {sha256}\n",
            state.project_id
        );
        let commit_id = git_plumbing(
            &self.project_root,
            &commit_args,
            Some(message.as_bytes()),
            Some(&index_path),
        )?;
        let zero_oid = "0".repeat(blob.len());
        let expected_old = old_commit.as_deref().unwrap_or(&zero_oid);
        git_plumbing(
            &self.project_root,
            &["update-ref", AUDIT_GIT_REF, &commit_id, expected_old],
            None,
            None,
        )?;
        drop(index_guard);
        Ok(GitAuditExport {
            ref_name: AUDIT_GIT_REF.into(),
            tree_path,
            commit_id,
            event_count,
            sha256,
            unchanged: false,
        })
    }

    /// Replay only authoritative event state. This deliberately omits local
    /// git/submodule decoration so readiness checks cannot block on a checkout.
    pub fn replay_authority(&self) -> Result<RuntimeState> {
        let authoritative = self.fold_authority_events(&self.events()?)?;
        // Checkpoints are local acceleration/audit material, never authority.
        // A valid signature from an arbitrary local key cannot prove that the
        // embedded state was derived from the signed event source, so replay
        // always folds that source and only treats an equivalent checkpoint as
        // a verified cache hit.
        let _cache_matches = matches!(
            self.load_folded_checkpoint(),
            Ok(Some(ref cached)) if cached == &authoritative
        );
        Ok(authoritative)
    }

    pub fn replay(&self) -> Result<RuntimeState> {
        let mut state = self.replay_authority()?;
        self.decorate_replica_view(&mut state);
        Ok(state)
    }

    pub fn export_project_updates(&self) -> Result<Vec<u8>> {
        self.reconcile_project_document()?;
        self.project_document()
            .ok_or_else(|| {
                RuntimeError::InvalidState(
                    "authoritative Loro sync requires a canonical runtime".into(),
                )
            })?
            .export_updates()
    }

    pub fn import_project_updates(&self, updates: &[u8]) -> Result<(usize, RuntimeState)> {
        self.reconcile_project_document()?;
        let (inserted, mut state) = self
            .project_document()
            .ok_or_else(|| {
                RuntimeError::InvalidState(
                    "authoritative Loro sync requires a canonical runtime".into(),
                )
            })?
            .import_updates(updates)?;
        let _ = self.persist_folded_checkpoint_with_signer(&state, None);
        self.decorate_replica_view(&mut state);
        Ok((inserted, state))
    }

    fn checkpoint_dir(&self) -> PathBuf {
        self.root.join("checkpoints")
    }

    fn authority_source_sha256(&self) -> Result<String> {
        let mut digest = Sha256::new();
        if let Some(document) = self.project_document() {
            let path = document.path();
            if path.exists() {
                digest.update(fs::read(path)?);
            }
        } else {
            for path in self.journal_event_paths()? {
                digest.update(fs::read(path)?);
            }
        }
        Ok(format!("sha256:{:x}", digest.finalize()))
    }

    fn persist_folded_checkpoint_with_signer(
        &self,
        state: &RuntimeState,
        signer: Option<&DeviceSigner>,
    ) -> Result<Option<PathBuf>> {
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        // Cache refresh must never create or rediscover authority. Event
        // origination passes its already-selected signer; replicated imports
        // without a local signer simply skip the cache and remain replayable.
        let Some(signer) = signer else {
            return Ok(None);
        };
        let mut authoritative = state.clone();
        authoritative.replica_view = None;
        let mut checkpoint = SignedFoldedCheckpoint {
            schema_version: FOLDED_CHECKPOINT_SCHEMA_VERSION.into(),
            event_count: authoritative.revision,
            frontier_hash: frontier_hash(&authoritative.frontier)?,
            last_event_hash: authoritative.last_event_hash.clone(),
            created_at: Utc::now(),
            state: authoritative,
            signer_key_id: signer.key_id().into(),
            signer_public_key: signer.public_key().into(),
            signature: String::new(),
        };
        checkpoint.signature = signer.sign_base64(&checkpoint.canonical_unsigned_bytes()?);
        let directory = self.checkpoint_dir();
        fs::create_dir_all(&directory)?;
        let filename = format!(
            "checkpoint-{:020}-{}.json",
            checkpoint.event_count,
            checkpoint.frontier_hash.trim_start_matches("sha256:")
        );
        let path = directory.join(&filename);
        if !path.exists() {
            atomic_json(&path, &serde_json::to_value(&checkpoint)?)?;
        }
        let pointer = CheckpointPointer {
            schema_version: "1".into(),
            checkpoint: filename,
            authority_source_sha256: self.authority_source_sha256()?,
        };
        atomic_json(
            &directory.join("current.json"),
            &serde_json::to_value(pointer)?,
        )?;
        Ok(Some(path))
    }

    fn load_folded_checkpoint(&self) -> Result<Option<RuntimeState>> {
        let pointer_path = self.checkpoint_dir().join("current.json");
        if !pointer_path.exists() {
            return Ok(None);
        }
        let pointer: CheckpointPointer = serde_json::from_reader(File::open(pointer_path)?)?;
        if pointer.schema_version != "1"
            || pointer.authority_source_sha256 != self.authority_source_sha256()?
        {
            return Ok(None);
        }
        let checkpoint_path = self.checkpoint_dir().join(pointer.checkpoint);
        let checkpoint: SignedFoldedCheckpoint =
            serde_json::from_reader(File::open(checkpoint_path)?)?;
        if checkpoint.schema_version != FOLDED_CHECKPOINT_SCHEMA_VERSION {
            // Fold semantics are versioned independently from the event and
            // pointer envelopes. A previous checkpoint remains valid audit
            // material, but it must never bypass replay after the fold
            // algorithm changes.
            return Ok(None);
        }
        checkpoint.verify()?;
        if checkpoint.state.revision > 0 && checkpoint.state.operator_key_ids.is_empty() {
            // A pre-1.7 checkpoint has no cryptographically bound operator-key
            // projection. Replay the signed event stream once to derive it,
            // then the next checkpoint will persist the binding.
            return Ok(None);
        }
        if checkpoint.state.revision > 0
            && (checkpoint.state.last_event_at.is_none()
                || checkpoint.state.phase_definition_order.len() < checkpoint.state.phases.len())
        {
            // Boundary evaluation needs event time and PhaseDefined order, but
            // old signed checkpoints predate both folded projections. Replay
            // once; the next typed command persists the upgraded checkpoint.
            return Ok(None);
        }
        Ok(Some(checkpoint.state))
    }

    /// Move an immutable prefix of the local journal into a hash-linked archive
    /// segment. Replay continues across archives plus the active suffix, and
    /// rollback metadata names every artifact required to restore the layout.
    pub fn compact_journal(&self, retain_active: usize) -> Result<Option<JournalArchiveSummary>> {
        self.ensure_writable_replica()?;
        if retain_active == 0 {
            return Err(RuntimeError::InvalidState(
                "journal compaction must retain at least one active event".into(),
            ));
        }
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        let active = read_event_file(&self.events_path())?;
        if active.len() <= retain_active {
            return Ok(None);
        }
        let split = active.len() - retain_active;
        let archived = &active[..split];
        let retained = &active[split..];
        let directory = self.journal_root().join("archives");
        fs::create_dir_all(&directory)?;
        let first = archived.first().expect("non-empty archive").revision;
        let last = archived.last().expect("non-empty archive").revision;
        let segment_name = format!("segment-{first:020}-{last:020}.jsonl");
        let segment = directory.join(&segment_name);
        let mut payload = Vec::new();
        for event in archived {
            serde_json::to_writer(&mut payload, event)?;
            payload.push(b'\n');
        }
        let payload_sha256 = format!("sha256:{:x}", Sha256::digest(&payload));
        let manifest_name = format!("segment-{first:020}-{last:020}.manifest.json");
        let manifest = directory.join(&manifest_name);
        if segment.exists() || manifest.exists() {
            return Err(RuntimeError::InvalidState(format!(
                "immutable journal archive segment already exists: {}",
                segment.display()
            )));
        }
        let previous_manifest_sha256 = fs::read_dir(&directory)?
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
            })
            .max()
            .map(fs::read)
            .transpose()?
            .map(|bytes| format!("sha256:{:x}", Sha256::digest(bytes)));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        crate::platform::owner_only(&mut options);
        let mut archive_file = options.open(&segment)?;
        archive_file.write_all(&payload)?;
        archive_file.sync_all()?;
        let archive_manifest = JournalArchiveManifest {
            schema_version: "1".into(),
            segment: segment_name,
            first_revision: first,
            last_revision: last,
            event_count: archived.len() as u64,
            payload_sha256: payload_sha256.clone(),
            previous_manifest_sha256: previous_manifest_sha256.clone(),
            created_at: Utc::now(),
        };
        atomic_json(&manifest, &serde_json::to_value(&archive_manifest)?)?;
        replace_event_file_atomic(&self.events_path(), retained)?;
        let rollback_metadata = directory.join(format!("rollback-{first:020}-{last:020}.json"));
        atomic_json(
            &rollback_metadata,
            &serde_json::json!({
                "schemaVersion": "1",
                "segment": segment,
                "manifest": manifest,
                "activeJournal": self.events_path(),
                "restoreBeforeRevision": retained.first().map(|event| event.revision),
                "checkpointDirectory": self.checkpoint_dir(),
            }),
        )?;
        let state = self.fold_authority_events(&self.events()?)?;
        let _ = self.persist_folded_checkpoint_with_signer(&state, None);
        crate::platform::sync_directory(&directory)?;
        Ok(Some(JournalArchiveSummary {
            segment,
            manifest,
            archived_events: archived.len() as u64,
            retained_events: retained.len() as u64,
            payload_sha256,
            previous_manifest_sha256,
            rollback_metadata,
        }))
    }

    fn fold_authority_events(&self, events: &[Event]) -> Result<RuntimeState> {
        if self.project_document().is_some() {
            project_document::fold_project_events(events)
        } else {
            replay_events(events)
        }
    }

    /// Import a replicated journal only when it is a valid strict extension of
    /// the local causal chain. Divergent/offline branches are rejected rather
    /// than resolved by timestamp or CRDT map order.
    pub fn import_events(&self, incoming: &[Event]) -> Result<RuntimeState> {
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        self.reconcile_project_document()?;
        let local = self.events()?;
        let mut incoming = incoming.to_vec();
        incoming.sort_by_key(|event| event.revision);
        let mut imported = self.fold_authority_events(&incoming)?;
        self.decorate_replica_view(&mut imported);
        if local.len() > incoming.len() || local != incoming[..local.len()] {
            return Err(RuntimeError::InvalidState(
                "replicated journal is not a strict extension of local history".into(),
            ));
        }
        if incoming.len() == local.len() {
            return Ok(imported);
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.events_path())?;
        for event in &incoming[local.len()..] {
            serde_json::to_writer(&mut file, event)?;
            file.write_all(b"\n")?;
        }
        file.sync_data()?;
        crate::platform::sync_directory(self.journal_root())?;
        if let Some(document) = self.project_document() {
            document.ingest_events(&incoming)?;
        }
        Ok(imported)
    }

    pub fn initialize(
        &self,
        project_id: impl Into<String>,
        run_id: impl Into<String>,
        actor: Actor,
    ) -> Result<RuntimeState> {
        self.ensure_writable_replica()?;
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        self.reconcile_project_document()?;
        if !self.events()?.is_empty() {
            return Err(RuntimeError::AlreadyInitialized);
        }
        self.append_unchecked(
            RuntimeState::default(),
            project_id.into(),
            run_id.into(),
            actor,
            Uuid::new_v4().to_string(),
            EventKind::RunInitialized {
                initial_state: LifecycleState::Ready,
                exact_next_work: None,
                plan_revision: 1,
                previous_run_id: None,
                reason: None,
            },
        )
    }

    pub fn initialize_from_legacy(
        &self,
        project_id: impl Into<String>,
        run_id: impl Into<String>,
        actor: Actor,
        initial_state: LifecycleState,
        exact_next_work: Option<String>,
        plan_revision: u64,
    ) -> Result<RuntimeState> {
        self.ensure_writable_replica()?;
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        self.reconcile_project_document()?;
        if !self.events()?.is_empty() {
            return Err(RuntimeError::AlreadyInitialized);
        }
        self.append_unchecked(
            RuntimeState::default(),
            project_id.into(),
            run_id.into(),
            actor,
            Uuid::new_v4().to_string(),
            EventKind::RunInitialized {
                initial_state,
                exact_next_work,
                plan_revision: plan_revision.max(1),
                previous_run_id: None,
                reason: None,
            },
        )
    }

    pub fn append(
        &self,
        actor: Actor,
        expected_revision: u64,
        kind: EventKind,
    ) -> Result<RuntimeState> {
        self.append_command(actor, expected_revision, Uuid::new_v4().to_string(), kind)
    }

    pub fn append_command(
        &self,
        actor: Actor,
        expected_revision: u64,
        command_id: impl Into<String>,
        kind: EventKind,
    ) -> Result<RuntimeState> {
        self.ensure_writable_replica()?;
        let command_id = command_id.into();
        if command_id.trim().is_empty() {
            return Err(RuntimeError::InvalidState(
                "commandId must not be empty".into(),
            ));
        }
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        self.reconcile_project_document()?;
        let events = self.events()?;
        let state = self.fold_authority_events(&events)?;
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        if matches!(&kind, EventKind::ScenarioDecisionRecorded { .. } | EventKind::ObservedValidationFinished { .. })
            || matches!(&kind,EventKind::PhaseContractBound{binding,..} if binding.scenario_admission.is_some())
            || matches!(&kind,EventKind::PhaseDispositionRecorded{closure,..} if closure.admission_version==Some(3)){
            return Err(RuntimeError::InvalidState("scenario admission requires the typed command".into()));
        }
        if matches!(&kind, EventKind::TaskHandoffReconciled { .. }) {
            return Err(RuntimeError::ScopeAuthority(
                "task handoff reconciliation requires the typed approval command".into(),
            ));
        }
        if matches!(&kind, EventKind::FocusedValidationRecovered { .. }) {
            return Err(RuntimeError::ScopeAuthority(
                "focused prerequisite recovery requires the typed authorization command".into(),
            ));
        }
        if state.command_revisions.contains_key(&command_id) {
            if events.iter().any(|event| {
                event.command_id.as_deref() == Some(command_id.as_str())
                    && matches!(&event.kind, EventKind::TaskHandoffReconciled { .. } | EventKind::FocusedValidationRecovered { .. })
            }) {
                return Err(RuntimeError::DuplicateCommand(command_id));
            }
            if matches!(&kind, EventKind::ChangeRegistered { .. } | EventKind::ChangeIdentityRepaired { .. })
                && !events.iter().any(|event| event.command_id.as_deref() == Some(command_id.as_str()) && event.kind == kind) {
                return Err(RuntimeError::InvalidState(format!("commandId {command_id} already names different change identity content")));
            }
            let mut state = state;
            self.decorate_replica_view(&mut state);
            return Ok(state);
        }
        if state.revision != expected_revision {
            return Err(RuntimeError::RevisionConflict {
                expected: expected_revision,
                actual: state.revision,
            });
        }
        if matches!(&kind, EventKind::PhaseDispositionRecorded { closure, .. }
            if closure.input.disposition.is_operator_exit()) {
            return Err(RuntimeError::ScopeAuthority("operator exit requires the signed phase close command".into()));
        }
        if matches!(&kind, EventKind::FocusedValidationAuthorized { .. }) {
            return Err(RuntimeError::ScopeAuthority(
                "focused validation grants require the signed authorization command".into(),
            ));
        }
        if state.validation_freeze.is_some()
            && matches!(&kind, EventKind::PhaseContractBound { binding, .. } if binding.authority.is_some())
        {
            return Err(RuntimeError::ScopeAuthority(
                "a frozen contract amendment requires the signed contract binding command".into(),
            ));
        }
        if let EventKind::ChangeRegistered { phase_id, change } = &kind {
            change_identity::admit_registration(&state, phase_id, change)?;
        }
        let project_id = state.project_id.clone();
        let run_id = state.run_id.clone();
        self.append_unchecked(state, project_id, run_id, actor, command_id, kind)
    }

    /// Command-time evidence admission for a PASS phase closure: the only
    /// place the evidence sources and the bound contract snapshot are read.
    /// The reducer never reads files.
    fn admit_close_evidence(&self, state: &KbdStateV2, command: &CommandKind) -> Result<()> {
        if let CommandKind::PhaseSupersedeExit { phase_id, authority } = command {
            return operator_exit::validate_exit(state, phase_id, &authority.manifest_raw, &self.project_root);
        }
        let CommandKind::PhaseClose { phase_id, closure } = command else {
            return Ok(());
        };
        evidence_admission::admit_close(state, phase_id, closure, Some(&self.project_root))
    }

    fn prepare_local_command_event(
        &self,
        state: &RuntimeState,
        envelope: &CommandEnvelope,
    ) -> Result<EventKind> {
        if let CommandKind::TaskReconcileCompleted { phase_id, change_id, task_id, approval } =
            &envelope.command
        {
            return task_handoff::prepare(
                state,
                &envelope.actor,
                &envelope.command_id,
                (phase_id, change_id, task_id),
                approval,
                &self.project_root,
            );
        }
        if let CommandKind::StartFrozenRepair { gate, .. } = &envelope.command {
            scenario_admission::check_control_repair_start(state, gate, &self.project_root)?;
        }
        match &envelope.command {
            CommandKind::RecoverFocusedValidation { authority, snapshot } => {
                if envelope.actor.kind != ActorKind::Operator {
                    return Err(RuntimeError::ScopeAuthority(
                        "focused prerequisite recovery requires an enrolled operator".into(),
                    ));
                }
                let recovery = focused_recovery::prepare(state, authority, snapshot, &self.project_root)?;
                return Ok(EventKind::FocusedValidationRecovered { recovery: Box::new(recovery) });
            }
            CommandKind::ScenarioAdmit{phase_id,scenario_id,receipt_id,judgment}=>{
                let decision=scenario_admission::decide(state,phase_id,scenario_id,receipt_id,judgment.as_ref(),Some(&self.project_root))?;
                return Ok(EventKind::ScenarioDecisionRecorded{decision:Box::new(decision)});
            }
            CommandKind::ScenarioClose{phase_id,budget_consumption}=>{
                if envelope.actor.kind!=ActorKind::Operator {return Err(RuntimeError::ScopeAuthority("scenario-close requires an operator".into()));}
                return scenario_admission::prepare_close(state,phase_id,&self.project_root,budget_consumption);
            }
            CommandKind::PhaseContractBind{phase_id,binding,authority}=>{
                let mut kind=phase_closure::prepare_bind(state,phase_id,binding,authority.as_ref())?;
                if let EventKind::PhaseContractBound{binding,..}=&mut kind {
                    if scenario_admission::read_contract(&self.project_root,state,phase_id,&binding.contract_digest)?.is_some() {
                        return Err(RuntimeError::InvalidState("opt-in snapshot requires the operator-bound scenario adoption command".into()));
                    }
                }
                validation_freeze::guard_membership(state,&kind)?;
                return Ok(kind);
            }
            CommandKind::PhaseClose{phase_id,closure} if closure.disposition==PhaseDisposition::Pass
                && state.phase_closure.phases.get(phase_id).and_then(|p|p.binding.as_ref()).is_some_and(|b| b.scenario_admission.is_some())=>{
                return Err(scenario_admission::conflict(state,phase_id,&self.project_root,"canonical-scenario-close-required"));
            }
            _=>{}
        }
        self.admit_close_evidence(state, &envelope.command)?;
        prepare_command_event(state, &envelope.actor, &envelope.command)
    }

    pub fn execute_command(&self, envelope: CommandEnvelope) -> Result<CommandResult> {
        self.ensure_writable_replica()?;
        if !matches!(envelope.schema_version.as_str(), "1" | "2") {
            return Err(RuntimeError::InvalidState(format!(
                "unsupported command schemaVersion {}",
                envelope.schema_version
            )));
        }
        if envelope.command_id.trim().is_empty() {
            return Err(RuntimeError::InvalidState(
                "commandId must not be empty".into(),
            ));
        }

        // The command envelope must be validated against the same state that
        // is used to prepare and append its event.  Holding one exclusive
        // flock across read, replay, validation, preparation, append, and
        // fsync prevents two processes from both preparing revision N + 1
        // from the same frontier.
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        self.recover_journal_tail_locked()?;
        self.reconcile_project_document()?;
        let events = self.events()?;
        let state = self.fold_authority_events(&events)?;
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        if envelope.project_id != state.project_id {
            return Err(RuntimeError::ProjectMismatch {
                supplied: envelope.project_id,
                current: state.project_id,
            });
        }
        if let Some(committed_revision) = state.command_revisions.get(&envelope.command_id).copied()
        {
            if matches!(&envelope.command, CommandKind::RecoverFocusedValidation { .. })
                || events.iter().any(|event| event.command_id.as_deref() == Some(envelope.command_id.as_str())
                    && matches!(&event.kind, EventKind::FocusedValidationRecovered { .. }))
            {
                return Err(RuntimeError::DuplicateCommand(envelope.command_id));
            }
            scenario_admission::check_retry(&state,&events,&envelope,&self.project_root)?;
            if let CommandKind::ChangeRegister { phase_id, change } = &envelope.command {
                if !events.iter().any(|event| event.command_id.as_deref() == Some(envelope.command_id.as_str())
                    && matches!(&event.kind, EventKind::ChangeRegistered { phase_id: original_phase, change: original_change } if original_phase == phase_id && original_change == change)) {
                    return Err(RuntimeError::InvalidState(format!("commandId {} already names different change registration content", envelope.command_id)));
                }
            }
            if let CommandKind::ChangeRepairIdentity { phase_id, repair } = &envelope.command {
                if !state.change_identity_repairs.get(&envelope.command_id)
                    .is_some_and(|record| &record.phase_id == phase_id && &record.input == repair) {
                    return Err(RuntimeError::InvalidState(format!("commandId {} was already used for different identity-repair content", envelope.command_id)));
                }
            }
            if matches!(
                &envelope.command,
                CommandKind::FreezeValidation { .. } | CommandKind::AuthorizeFocusedValidation { .. }
            ) && !events.iter().any(|event| {
                if event.command_id.as_deref() != Some(envelope.command_id.as_str())
                    || event.run_id != envelope.run_id
                    || event.actor != envelope.actor
                {
                    return false;
                }
                match (&envelope.command, &event.kind) {
                    (
                        CommandKind::FreezeValidation {
                            membership_sha256,
                            reason,
                        },
                        EventKind::ValidationFrozen { freeze },
                    ) => freeze.membership_sha256 == *membership_sha256 && freeze.reason == *reason,
                    (
                        CommandKind::AuthorizeFocusedValidation { authority, snapshot },
                        EventKind::FocusedValidationAuthorized { grant },
                    ) => {
                        let snapshot_digest = format!("{:x}", Sha256::digest(snapshot.as_bytes()));
                        grant.authority.manifest_raw == authority.manifest_raw
                            && grant.authority.signature == authority.signature
                            && grant.manifest.contract_digest == snapshot_digest
                    }
                    _ => false,
                }
            }) {
                return Err(RuntimeError::InvalidState(format!(
                    "commandId {} was already used for different validation authority",
                    envelope.command_id
                )));
            }
            let existing_reconciliation = events.iter().find_map(|event| {
                if event.command_id.as_deref() != Some(envelope.command_id.as_str()) {
                    return None;
                }
                match &event.kind {
                    EventKind::TaskHandoffReconciled { proof } => Some(proof.as_ref()),
                    _ => None,
                }
            });
            match (&envelope.command, existing_reconciliation) {
                (CommandKind::TaskReconcileCompleted { phase_id, change_id, task_id, approval }, Some(proof))
                    if envelope.run_id == state.run_id
                        && envelope.actor.kind == ActorKind::Operator
                        && task_handoff::matches_retry(proof, (phase_id, change_id, task_id), approval) =>
                {
                    self.device_signer_for_actor(&state, &envelope.actor)?;
                }
                (CommandKind::TaskReconcileCompleted { .. }, _) | (_, Some(_)) => {
                    return Err(RuntimeError::InvalidState(format!(
                        "commandId {} was already used for different task reconciliation content",
                        envelope.command_id
                    )));
                }
                _ => {}
            }
            if phase_closure::is_closure_command(&envelope.command)
                && phase_closure::idempotent_replay(&state, &envelope.command)?.is_none()
            {
                return Err(RuntimeError::InvalidState(format!(
                    "commandId {} was already used for a different phase-closure payload",
                    envelope.command_id
                )));
            }
            let mut state = state;
            self.decorate_replica_view(&mut state);
            return Ok(CommandResult {
                command_id: envelope.command_id,
                committed_revision,
                duplicate: true,
                state,
                apply_error: None,
            });
        }
        if envelope.run_id != state.run_id {
            return Err(RuntimeError::RunMismatch {
                supplied: envelope.run_id,
                current: state.run_id,
            });
        }
        if let Some(committed_revision) =
            phase_closure::idempotent_replay(&state, &envelope.command)?
        {
            let mut state = state;
            self.decorate_replica_view(&mut state);
            return Ok(CommandResult {
                command_id: envelope.command_id,
                committed_revision,
                duplicate: true,
                state,
                apply_error: None,
            });
        }
        if let Some(revision)=scenario_admission::replay(&state,&envelope.command,&self.project_root)? {
            return Ok(CommandResult{command_id:envelope.command_id,committed_revision:revision,duplicate:true,state,apply_error:None});
        }
        scenario_admission::check_revision(&state,&envelope,&self.project_root)?;
        validate_command_frontier(&state, &envelope)?;
        validate_claim_write(&state, &envelope.actor, &envelope.command)?;
        self.validate_replica_write(&state, &envelope.actor, &envelope.command)?;
        let kind = self.prepare_local_command_event(&state, &envelope)?;
        let project_id = state.project_id.clone();
        let run_id = command_event_run_id(&state, &envelope.command).to_owned();
        let command_id = envelope.command_id;
        let next = self.append_unchecked(
            state,
            project_id,
            run_id,
            envelope.actor,
            command_id.clone(),
            kind,
        )?;
        Ok(CommandResult {
            command_id,
            committed_revision: next.revision,
            duplicate: false,
            state: next,
            apply_error: None,
        })
    }

    /// Validate a versioned command against a caller-supplied committed state
    /// and return the signed event that may be proposed to consensus. This
    /// method never mutates JSONL or projections.
    pub fn prepare_signed_command(
        &self,
        state: &KbdStateV2,
        envelope: CommandEnvelope,
    ) -> Result<Event> {
        self.ensure_writable_replica()?;
        if !matches!(envelope.schema_version.as_str(), "1" | "2") {
            return Err(RuntimeError::InvalidState(format!(
                "unsupported command schemaVersion {}",
                envelope.schema_version
            )));
        }
        if envelope.command_id.trim().is_empty() {
            return Err(RuntimeError::InvalidState(
                "commandId must not be empty".into(),
            ));
        }
        if envelope.project_id != state.project_id {
            return Err(RuntimeError::ProjectMismatch {
                supplied: envelope.project_id,
                current: state.project_id.clone(),
            });
        }
        if state.command_revisions.contains_key(&envelope.command_id) {
            return Err(RuntimeError::DuplicateCommand(envelope.command_id));
        }
        if envelope.run_id != state.run_id {
            return Err(RuntimeError::RunMismatch {
                supplied: envelope.run_id,
                current: state.run_id.clone(),
            });
        }
        if phase_closure::idempotent_replay(state, &envelope.command)?.is_some() {
            return Err(RuntimeError::DuplicateCommand(envelope.command_id));
        }
        scenario_admission::check_revision(state,&envelope,&self.project_root)?;
        validate_command_frontier(state, &envelope)?;
        validate_claim_write(state, &envelope.actor, &envelope.command)?;
        self.validate_replica_write(state, &envelope.actor, &envelope.command)?;
        let kind = self.prepare_local_command_event(state, &envelope)?;
        let run_id = command_event_run_id(state, &envelope.command).to_owned();
        let (event, _, _) = self.prepare_originated_event(
            state,
            state.project_id.clone(),
            run_id,
            envelope.actor,
            envelope.command_id,
            kind,
        )?;
        Ok(event)
    }

    /// Sign a remote command with a key that is both discoverable locally and
    /// eligible for the command actor in the supplied authoritative state.
    pub fn sign_command_envelope(
        &self,
        state: &KbdStateV2,
        envelope: CommandEnvelope,
    ) -> Result<SignedCommandEnvelope> {
        self.ensure_writable_replica()?;
        if envelope.project_id != state.project_id {
            return Err(RuntimeError::ProjectMismatch {
                supplied: envelope.project_id,
                current: state.project_id.clone(),
            });
        }
        let signer = self.device_signer_for_actor(state, &envelope.actor)?;
        SignedCommandEnvelope::sign(envelope, &signer)
    }

    fn ensure_writable_replica(&self) -> Result<()> {
        if self.read_only {
            return Err(RuntimeError::ReplicaReadOnly {
                replica_id: self.replica_id.clone(),
                reason: "registry classification forbids authoritative writes; inspect with prometheus kbd replicas and retry a lock probe with prometheus kbd replicas --reprobe".into(),
            });
        }
        Ok(())
    }

    fn decorate_replica_view(&self, state: &mut RuntimeState) {
        let local_head = git_stdout(&self.project_root, &["rev-parse", "HEAD"]);
        let active_path_status = match state.active_path.commit.as_deref() {
            Some(commit)
                if git_success(
                    &self.project_root,
                    &["cat-file", "-e", &format!("{commit}^{{commit}}")],
                ) =>
            {
                ReplicaCommitStatus::Current
            }
            Some(_) => ReplicaCommitStatus::AheadOfMe,
            None => ReplicaCommitStatus::Unknown,
        };
        let submodules = state
            .submodule_pins
            .iter()
            .map(|(path, pin)| {
                let child_root = self.project_root.join(path);
                let child_head = git_stdout(&child_root, &["rev-parse", "HEAD"]);
                let status = match child_head {
                    Some(ref head) if head == &pin.gitlink_sha => SubmoduleChildStatus::Current,
                    Some(ref head)
                        if git_success(
                            &child_root,
                            &["merge-base", "--is-ancestor", &pin.gitlink_sha, head],
                        ) =>
                    {
                        SubmoduleChildStatus::AheadOfParent
                    }
                    Some(_) => SubmoduleChildStatus::Diverged,
                    None => SubmoduleChildStatus::Unavailable,
                };
                (path.clone(), status)
            })
            .collect();
        state.replica_view = Some(ReplicaView {
            replica_id: self.replica_id.clone(),
            local_head,
            active_path_status,
            submodules,
        });
    }

    fn validate_replica_write(
        &self,
        state: &RuntimeState,
        actor: &Actor,
        command: &CommandKind,
    ) -> Result<()> {
        validate_replica_write_state(state, actor, command)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_legacy_state(
        &self,
        actor: Actor,
        expected_revision: u64,
        command_id: impl Into<String>,
        phases: BTreeMap<String, Phase>,
        active_path: ActivePath,
        completion: BTreeMap<CompletionDimension, Completion>,
        decisions: BTreeMap<String, Decision>,
        blockers: BTreeMap<String, Blocker>,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            expected_revision,
            command_id,
            EventKind::LegacyStateImported {
                phases,
                active_path,
                completion,
                decisions,
                blockers,
            },
        )
    }

    pub fn define_phase(
        &self,
        actor: Actor,
        context: MutationContext,
        phase: Phase,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::PhaseDefined { phase },
        )
    }

    pub fn enter_stage(
        &self,
        actor: Actor,
        context: MutationContext,
        phase_id: impl Into<String>,
        stage: Stage,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::StageEntered {
                phase_id: phase_id.into(),
                stage,
            },
        )
    }

    pub fn register_change(
        &self,
        actor: Actor,
        context: MutationContext,
        phase_id: impl Into<String>,
        change: Change,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::ChangeRegistered {
                phase_id: phase_id.into(),
                change,
            },
        )
    }

    pub fn register_task(
        &self,
        actor: Actor,
        context: MutationContext,
        phase_id: impl Into<String>,
        change_id: impl Into<String>,
        task: Task,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::TaskRegistered {
                phase_id: phase_id.into(),
                change_id: change_id.into(),
                task,
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn transition_task(
        &self,
        actor: Actor,
        context: MutationContext,
        phase_id: impl Into<String>,
        change_id: impl Into<String>,
        task_id: impl Into<String>,
        to: WorkStatus,
        summary: Option<String>,
    ) -> Result<RuntimeState> {
        let phase_id = phase_id.into();
        let change_id = change_id.into();
        let task_id = task_id.into();
        let state = self.replay()?;
        let from = state
            .phases
            .get(&phase_id)
            .and_then(|phase| phase.changes.get(&change_id))
            .and_then(|change| change.tasks.get(&task_id))
            .map(|task| task.status.clone())
            .ok_or_else(|| RuntimeError::WorkItemNotFound {
                kind: "task",
                id: task_id.clone(),
            })?;
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::TaskTransitioned {
                phase_id,
                change_id,
                task_id,
                from,
                to,
                summary,
            },
        )
    }

    pub fn set_active_path(
        &self,
        actor: Actor,
        context: MutationContext,
        active_path: ActivePath,
        exact_next_work: Option<String>,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::ActivePathChanged {
                active_path,
                exact_next_work,
            },
        )
    }

    pub fn update_completion(
        &self,
        actor: Actor,
        context: MutationContext,
        dimension: CompletionDimension,
        completion: Completion,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::CompletionUpdated {
                dimension,
                completion,
            },
        )
    }

    pub fn record_decision(
        &self,
        actor: Actor,
        context: MutationContext,
        decision: Decision,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::DecisionRecorded { decision },
        )
    }

    pub fn record_blocker(
        &self,
        actor: Actor,
        context: MutationContext,
        blocker: Blocker,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::BlockerRecorded { blocker },
        )
    }

    pub fn clear_blocker(
        &self,
        actor: Actor,
        context: MutationContext,
        blocker_id: impl Into<String>,
        resolution: impl Into<String>,
    ) -> Result<RuntimeState> {
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::BlockerCleared {
                blocker_id: blocker_id.into(),
                resolution: resolution.into(),
            },
        )
    }

    pub fn enroll_device(
        &self,
        actor: Actor,
        context: MutationContext,
        device: DeviceRecord,
    ) -> Result<RuntimeState> {
        if actor.kind != ActorKind::Operator {
            return Err(RuntimeError::InvalidState(
                "only an operator may enroll a device".into(),
            ));
        }
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::DeviceEnrolled { device },
        )
    }

    pub fn revoke_device(
        &self,
        actor: Actor,
        context: MutationContext,
        key_id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<RuntimeState> {
        if actor.kind != ActorKind::Operator {
            return Err(RuntimeError::InvalidState(
                "only an operator may revoke a device".into(),
            ));
        }
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(RuntimeError::ReasonRequired);
        }
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::DeviceRevoked {
                key_id: key_id.into(),
                reason,
            },
        )
    }

    pub fn rotate_device_key(
        &self,
        actor: Actor,
        context: MutationContext,
        previous_key_id: impl Into<String>,
        replacement: DeviceRecord,
    ) -> Result<RuntimeState> {
        if actor.kind != ActorKind::Operator {
            return Err(RuntimeError::InvalidState(
                "only an operator may rotate a device key".into(),
            ));
        }
        self.append_command(
            actor,
            context.expected_revision,
            context.command_id,
            EventKind::DeviceKeyRotated {
                previous_key_id: previous_key_id.into(),
                replacement,
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn append_unchecked(
        &self,
        state: RuntimeState,
        project_id: String,
        run_id: String,
        actor: Actor,
        command_id: String,
        kind: EventKind,
    ) -> Result<RuntimeState> {
        let (event, mut state, checkpoint_signer) =
            self.prepare_originated_event(&state, project_id, run_id, actor, command_id, kind)?;
        fs::create_dir_all(self.journal_root())?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.events_path())?;
        serde_json::to_writer(&mut file, &event)?;
        file.write_all(b"\n")?;
        file.sync_data()?;
        crate::platform::sync_directory(self.journal_root())?;
        if let Some(document) = self.project_document() {
            document.ingest_events(std::slice::from_ref(&event))?;
        }
        let _ = self.persist_folded_checkpoint_with_signer(&state, Some(&checkpoint_signer));
        self.decorate_replica_view(&mut state);
        Ok(state)
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_originated_event(
        &self,
        state: &RuntimeState,
        project_id: String,
        run_id: String,
        actor: Actor,
        command_id: String,
        kind: EventKind,
    ) -> Result<(Event, RuntimeState, DeviceSigner)> {
        self.ensure_writable_replica()?;
        let replica_head = state.replica_heads.get(&self.replica_id);
        let mut event = Event {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id,
            replica_id: self.replica_id.clone(),
            run_id,
            event_id: Uuid::new_v4().to_string(),
            command_id: Some(command_id),
            revision: state.frontier.derived_revision().saturating_add(1),
            expected_revision: state.revision,
            lamport: state.frontier.next_lamport(&self.replica_id),
            frontier: state.frontier.clone(),
            causal_parent: replica_head.map(|head| head.event_id.clone()),
            actor_id: actor.id.clone(),
            actor: actor.clone(),
            timestamp: Utc::now(),
            kind,
            previous_hash: replica_head.map(|head| head.integrity_hash.clone()),
            migration_provenance: None,
            integrity_hash: String::new(),
            signer_key_id: None,
            signer_public_key: None,
            signature: None,
        };
        let signer = self.device_signer_for_actor(state, &actor)?;
        event.seal(&signer)?;
        let mut next = state.clone();
        next.apply(&event)?;
        Ok((event, next, signer))
    }

    pub fn transition(
        &self,
        actor: Actor,
        expected_revision: u64,
        to: LifecycleState,
        reason: impl Into<String>,
    ) -> Result<RuntimeState> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(RuntimeError::ReasonRequired);
        }
        let state = self.replay()?;
        self.append(
            actor,
            expected_revision,
            EventKind::LifecycleTransition {
                from: state.lifecycle,
                to,
                reason,
            },
        )
    }

    pub fn pause(
        &self,
        actor: Actor,
        expected_revision: u64,
        mut checkpoint: Checkpoint,
    ) -> Result<RuntimeState> {
        if checkpoint.reason.trim().is_empty() {
            return Err(RuntimeError::ReasonRequired);
        }
        let state = self.replay()?;
        checkpoint.previous_state = state.lifecycle.clone();
        checkpoint.plan_revision = state.plan_revision;
        self.append(
            actor,
            expected_revision,
            EventKind::PauseCheckpointed { checkpoint },
        )
    }

    pub fn resume(
        &self,
        actor: Actor,
        expected_revision: u64,
        plan_revision: u64,
    ) -> Result<RuntimeState> {
        let state = self.replay()?;
        if state.plan_revision != plan_revision {
            return Err(RuntimeError::PlanRevision {
                supplied: plan_revision,
                current: state.plan_revision,
            });
        }
        self.transition(
            actor,
            expected_revision,
            LifecycleState::Running,
            format!("resume plan revision {plan_revision}"),
        )
    }

    pub fn cancel(
        &self,
        actor: Actor,
        expected_revision: u64,
        reason: impl Into<String>,
    ) -> Result<RuntimeState> {
        self.transition(actor, expected_revision, LifecycleState::Cancelled, reason)
    }

    pub fn revise_plan(
        &self,
        actor: Actor,
        expected_revision: u64,
        reason: impl Into<String>,
        exact_next_work: Option<String>,
    ) -> Result<RuntimeState> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(RuntimeError::ReasonRequired);
        }
        let state = self.replay()?;
        self.append(
            actor,
            expected_revision,
            EventKind::PlanRevised {
                from_revision: state.plan_revision,
                to_revision: state.plan_revision + 1,
                reason,
                superseded_next_work: state.exact_next_work,
                exact_next_work,
            },
        )
    }

    pub fn write_compatibility_projections(&self) -> Result<()> {
        self.write_compatibility_projections_inner(false, &ProjectionScope::AllPhases)
    }

    /// Projection during an explicit, backed-up migration.
    ///
    /// Relaxes the ownership guard: `migrate_legacy_ledgers` has already copied
    /// every ledger into `migration-backups/`, and converting them is the whole
    /// point of the operation. The routine path stays strict because it runs
    /// unattended on every transition.
    fn write_compatibility_projections_migrating(&self) -> Result<()> {
        self.write_compatibility_projections_inner(true, &ProjectionScope::AllPhases)
    }

    fn write_compatibility_projections_inner(
        &self,
        migrating: bool,
        scope: &ProjectionScope,
    ) -> Result<()> {
        fs::create_dir_all(self.journal_root())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?;
        lock.lock_exclusive()?;
        let state = self.replay()?;
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        let projection_time = self
            .events()?
            .last()
            .map(|event| event.timestamp)
            .ok_or(RuntimeError::NotInitialized)?;
        self.write_compatibility_projections_from_state_inner(
            &state,
            projection_time,
            migrating,
            scope,
        )
    }

    /// Render revision-stamped compatibility files from already committed
    /// state. Consensus services use this after applying a log entry; the
    /// files are projections only and are never read back as authority.
    pub fn write_compatibility_projections_from_state(
        &self,
        state: &RuntimeState,
        projection_time: DateTime<Utc>,
    ) -> Result<()> {
        self.write_compatibility_projections_from_state_inner(
            state,
            projection_time,
            false,
            &ProjectionScope::AllPhases,
        )
    }

    pub fn write_compatibility_projections_from_state_scoped(
        &self,
        state: &RuntimeState,
        projection_time: DateTime<Utc>,
        scope: &ProjectionScope,
    ) -> Result<()> {
        self.write_compatibility_projections_from_state_inner(state, projection_time, false, scope)
    }

    pub fn write_compatibility_projections_from_state_for_command(
        &self,
        state: &RuntimeState,
        projection_time: DateTime<Utc>,
        command: &CommandKind,
    ) -> Result<()> {
        let scope = ProjectionScope::for_command(state, command);
        self.write_compatibility_projections_from_state_inner(state, projection_time, false, &scope)
    }

    fn write_compatibility_projections_from_state_inner(
        &self,
        state: &KbdStateV2,
        projection_time: DateTime<Utc>,
        migrating: bool,
        scope: &ProjectionScope,
    ) -> Result<()> {
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        let kbd_root = self.project_root.join(".kbd-orchestrator");
        let active_phase_id = state
            .active_path
            .phase_id
            .clone()
            .or_else(|| state.phases.keys().next().cloned());
        let phase_path_ids = if state.active_path.phase_path.is_empty() {
            active_phase_id.iter().cloned().collect::<Vec<_>>()
        } else {
            state.active_path.phase_path.clone()
        };
        let phase_path = phase_path_ids
            .iter()
            .filter_map(|phase_id| state.phases.get(phase_id))
            .map(|phase| phase.slug.clone())
            .collect::<Vec<_>>();
        let waypoint_phase = phase_path
            .first()
            .cloned()
            .unwrap_or_else(|| state.project_id.clone());
        let active_phase = phase_path
            .last()
            .cloned()
            .unwrap_or_else(|| waypoint_phase.clone());
        let child_pointer = if phase_path.len() > 1 {
            phase_path.last().cloned()
        } else {
            None
        };
        let active_phase_record = active_phase_id
            .as_ref()
            .and_then(|phase_id| state.phases.get(phase_id));
        let parent_phase = active_phase_record
            .and_then(|phase| phase.parent_phase_id.as_ref())
            .and_then(|parent_id| state.phases.get(parent_id))
            .map(|phase| phase.slug.clone());
        let stage_status = active_phase_record
            .and_then(|phase| {
                state
                    .active_path
                    .stage_id
                    .as_ref()
                    .and_then(|stage_id| phase.stages.get(stage_id))
            })
            .map(|stage| work_status_name(&stage.status));
        let implementation = state
            .completion
            .get(&CompletionDimension::Implementation)
            .cloned()
            .unwrap_or_else(Completion::not_tracked);
        let (derived_change, derived_task) = state.derive_next_work();
        // `active_path` is only as fresh as the last explicit ActivePathSet, so
        // fall back to the derivation rather than publishing null while work is
        // open. Observed: `change: null` for 200 revisions with a task running.
        let waypoint_change = derived_change.clone();
        let waypoint_task = derived_task.clone();
        let mut waypoint = serde_json::json!({
            "schemaVersion": "5",
            "generatedBy": "kbd-runtime",
            "projectionContractVersion": COMPATIBILITY_PROJECTION_CONTRACT_VERSION,
            "sourceRevision": state.revision,
            "derivedRevision": state.revision,
            "frontier": state.frontier,
            "conflictCount": unresolved_conflict_count(state),
            "projectId": state.project_id,
            "runId": state.run_id,
            "path": phase_path.clone(),
            "phaseIds": phase_path_ids.clone(),
            "activePhaseId": active_phase_id,
            "activePhase": active_phase.clone(),
            "phase": waypoint_phase.clone(),
            "parentPhase": parent_phase,
            "childPointer": child_pointer,
            "change": waypoint_change,
            "currentTask": waypoint_task,
            "status": lifecycle_name(&state.lifecycle),
            "lifecycle": lifecycle_name(&state.lifecycle),
            "stageId": state.active_path.stage_id,
            "stageStatus": stage_status,
            "completionMetric": "implementation",
            "implementationCompleted": implementation.completed,
            "implementationTotal": implementation.total,
            "planRevision": state.plan_revision,
            "revision": state.revision,
            // Operator prose, as last recorded. It states intent and can name a
            // change that later work has superseded, so it is NOT a work
            // selector. `nextChange` below is.
            "exactNextCommand": state.exact_next_work,
            // Derived every projection from task state, like change status.
            // This is the field to select work from.
            "nextChange": derived_change,
            "nextTask": derived_task,
            "updatedAt": projection_time
        });
        // Outcome-first phases carry the outcome, the last meaningful evidence
        // and the next authorized action through every projection. Phases that
        // did not opt in get byte-identical projections to earlier releases.
        let outcome_fields = active_phase_record
            .filter(|phase| phase.outcome_first)
            .map(|phase| outcome_projection(state, phase));
        if let (Some(fields), Some(object)) = (&outcome_fields, waypoint.as_object_mut()) {
            object.extend(fields.clone());
        }
        atomic_json(&kbd_root.join("current-waypoint.json"), &waypoint)?;

        // position-reminder.txt — the projection agents actually read every turn.
        //
        // Until 2026-08-12 nothing wrote this file: it was hand-authored, so it
        // drifted the moment a phase changed. On that date it sat four days
        // stale, naming a phase that was already `complete`, and a second
        // harness read it, concluded it was in that phase, and stalled for
        // three cycles against work that belonged to a different one.
        //
        // Regenerating it here — from the same `state` that produced the
        // waypoint above — makes the two physically incapable of disagreeing.
        //
        // Note the asymmetry with the `progress.json` loop below, which REFUSES
        // to clobber files it did not author. That guard exists because
        // progress.json carries agent-authored content. This file does not: it
        // is purely derived, so unconditional regeneration is correct and a
        // refuse-to-clobber rule here would reintroduce exactly the staleness
        // it is meant to prevent.
        let next_work_line = match (&derived_change, &derived_task) {
            (Some(change), Some(task)) => {
                format!("Next work: change {change}, task {task} (derived from task state)\n")
            }
            (Some(change), None) => {
                format!("Next work: change {change} (derived from task state)\n")
            }
            _ => String::new(),
        };
        let position = if phase_path.is_empty() {
            waypoint_phase.clone()
        } else {
            phase_path.join(" › ")
        };
        let next_work_line = match &outcome_fields {
            Some(fields) => format!("{}{}", outcome_reminder_lines(fields), next_work_line),
            None => next_work_line,
        };
        let reminder = format!(
            "POSITION REMINDER — read this as your FIRST tool call every turn\n\
             Position: {position}\n\
             Stage: {stage}\n\
             Stage status: {stage_status}\n\
             Lifecycle: {lifecycle}\n\
             Project-wide progress: {done} of {total} (implementation, ALL phases)\n\
             {next_work}\
             Operator note (intent, NOT a work selector — may name superseded work): {next}\n\
             \n\
             GENERATED BY kbd-runtime at revision {rev}, {ts}.\n\
             Do NOT hand-edit: this file is rewritten on every canonical phase\n\
             transition and any manual change is discarded. To move position,\n\
             use `prometheus kbd phase activate|transition`.\n\
             \n\
             The counter above is a PROJECT-WIDE roll-up across every phase in\n\
             canonical state. It is NOT this phase's progress. `completion` is\n\
             held on runtime state, not per phase, so a phase-scoped number is\n\
             not available here. For THIS phase read the active phase's\n\
             revision-bound progress.json, where changes[] is authoritative.\n",
            position = position,
            stage = state.active_path.stage_id.as_deref().unwrap_or("(none)"),
            stage_status = stage_status.unwrap_or("(none)"),
            lifecycle = lifecycle_name(&state.lifecycle),
            done = implementation.completed,
            total = implementation.total,
            next_work = next_work_line,
            next = state
                .exact_next_work
                .as_deref()
                .unwrap_or("(none recorded — set via `phase activate --exact-next-work`)"),
            rev = state.revision,
            ts = projection_time.to_rfc3339(),
        );
        atomic_text(&kbd_root.join("position-reminder.txt"), &reminder)?;

        // Paths already warned about, PROCESS-WIDE. A per-call set would reset
        // on every transition and reproduce the flood it exists to stop.
        static WARNED: std::sync::OnceLock<std::sync::Mutex<HashSet<PathBuf>>> =
            std::sync::OnceLock::new();
        let warned_lock = WARNED.get_or_init(|| std::sync::Mutex::new(HashSet::new()));

        for phase in state.phases.values() {
            if !scope.includes_phase(&phase.id) {
                continue;
            }
            let phase_dir = phase_projection_directory(&kbd_root, state, phase)?;
            let progress_path = phase_dir.join("progress.json");
            // Poisoned lock is not a reason to fail a projection: fall back to
            // warning every time rather than aborting the write path.
            let mut warned = match warned_lock.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };

            // REFUSE to clobber a projection this runtime did not author.
            //
            // `atomic_json` replaces wholesale — no merge, no read-before-write.
            // This loop runs over EVERY phase in runtime state on EVERY
            // transition, so a `progress.json` maintained by anything else (a
            // script, an agent, a hand edit) was silently destroyed and replaced
            // with a runtime-derived value.
            //
            // That is committed data loss with no warning: the file still
            // exists and still parses, so the next reader trusts it. Reported
            // 2026-08-01 after a phase lost its ledger mid-run and the operator
            // had to choose between abandoning canonical tracking and running a
            // manual restore-and-verify cycle after all 24 changes.
            //
            // The marker is `generatedBy: "kbd-runtime"`. A file without it was
            // written by someone else and is not ours to overwrite.
            if !projection_is_writable(&progress_path, migrating) {
                // stderr, not silence: a guard that skips without saying so
                // trades visible data loss for invisible staleness, which is
                // the same class of failure with a longer fuse. This crate has
                // no logging dependency, so eprintln! is the honest channel.
                //
                // ONCE PER PATH, though. This loop runs over every phase on
                // every transition, and an unconditional warn produced
                // thousands of identical lines in the daemon's stderr —
                // burying exactly the diagnostics someone would need. That is
                // the same failure the launchd ThrottleInterval fix addressed:
                // a message repeated without limit is indistinguishable from
                // no message at all.
                if warned.insert(progress_path.clone()) {
                    eprintln!(
                        "kbd-runtime: refusing to overwrite {} — it has no \
                     `generatedBy: \"kbd-runtime\"` marker, so it was written \
                     by something else. Leaving it untouched. Delete the file \
                     if the runtime should own it.",
                        progress_path.display()
                    );
                }
                continue;
            }

            atomic_json(
                &progress_path,
                &phase_progress_projection(state, phase, projection_time),
            )?;
            let tasks_path = phase_dir.join("tasks.md");
            if phase
                .changes
                .values()
                .any(|change| !change.tasks.is_empty())
            {
                atomic_text(&tasks_path, &phase_tasks_projection(state, phase))?;
            } else if runtime_owned_empty_tasks_projection(&tasks_path) {
                fs::remove_file(&tasks_path)?;
            }
        }

        let position = serde_json::json!({
            "schemaVersion": "1",
            "generatedBy": "kbd-runtime",
            "projectionContractVersion": COMPATIBILITY_PROJECTION_CONTRACT_VERSION,
            "sourceRevision": state.revision,
            "derivedRevision": state.revision,
            "frontier": state.frontier,
            "conflictCount": unresolved_conflict_count(state),
            "updatedAt": projection_time,
            "cursor": active_cursor(state),
            "root": {
                "type": "phase",
                "id": state.project_id,
                "status": lifecycle_name(&state.lifecycle),
                "progress": {
                    "done": implementation.completed,
                    "total": implementation.total
                },
                "children": state.phases.values()
                    .filter(|phase| phase.parent_phase_id.is_none())
                    .map(|phase| position_phase_node(state, phase))
                    .collect::<Vec<_>>(),
                "annotations": []
            }
        });
        atomic_json(&kbd_root.join("position.json"), &position)?;
        Ok(())
    }

    /// Compare repository compatibility files with a clean render of the
    /// committed journal. This never imports legacy writes and cannot mutate
    /// canonical state or create writer authority.
    pub fn compatibility_projection_mismatches(&self) -> Result<Vec<PathBuf>> {
        let state = self.replay()?;
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        let projection_time = self
            .events()?
            .last()
            .map(|event| event.timestamp)
            .ok_or(RuntimeError::NotInitialized)?;
        self.compatibility_projection_mismatches_from_state(&state, projection_time)
    }

    pub fn compatibility_projection_mismatches_from_state(
        &self,
        state: &KbdStateV2,
        projection_time: DateTime<Utc>,
    ) -> Result<Vec<PathBuf>> {
        if state.revision == 0 {
            return Err(RuntimeError::NotInitialized);
        }
        // The routine detector path should be a handful of bounded reads, not
        // a full shadow-tree render. Typed commands stamp every projection that
        // can affect the active phase path with the canonical revision. Only a
        // missing/stale marker escalates to the exhaustive comparison below.
        if self.active_projection_markers_are_current(state)? {
            return Ok(Vec::new());
        }
        let comparison_root =
            std::env::temp_dir().join(format!("prometheus-kbd-shadow-{}", Uuid::new_v4()));
        let comparison_runtime = Self {
            root: comparison_root.join("runtime"),
            project_root: comparison_root.clone(),
            replica_id: self.replica_id.clone(),
            key_storage: KeyStorage::LegacyRuntimeFile,
            read_only: false,
        };
        comparison_runtime.write_compatibility_projections_from_state(state, projection_time)?;
        let expected_root = comparison_root.join(".kbd-orchestrator");
        let actual_root = self.project_root.join(".kbd-orchestrator");
        let mut expected_paths = Vec::new();
        collect_all_files(&expected_root, &mut expected_paths)?;
        let mut mismatches = Vec::new();
        for expected in expected_paths {
            let relative = expected.strip_prefix(&expected_root).unwrap_or(&expected);
            let actual = actual_root.join(relative);
            // A legacy progress ledger without the runtime ownership marker is
            // historical evidence, not a derived projection. It is deliberately
            // excluded from automatic drift repair; the typed migration path is
            // responsible for reconciling it before ownership can transfer.
            if relative.file_name().and_then(|name| name.to_str()) == Some("progress.json")
                && actual.exists()
                && !projection_is_writable(&actual, false)
            {
                continue;
            }
            if fs::read(&expected).ok() != fs::read(&actual).ok() {
                mismatches.push(relative.to_path_buf());
            }
        }
        let _ = fs::remove_dir_all(&comparison_root);
        mismatches.sort();
        Ok(mismatches)
    }

    fn active_projection_markers_are_current(&self, state: &KbdStateV2) -> Result<bool> {
        let kbd_root = self.project_root.join(".kbd-orchestrator");
        for relative in ["current-waypoint.json", "position.json"] {
            let path = kbd_root.join(relative);
            let Ok(value) = fs::read(&path)
                .map_err(RuntimeError::from)
                .and_then(|bytes| {
                    serde_json::from_slice::<serde_json::Value>(&bytes).map_err(RuntimeError::from)
                })
            else {
                return Ok(false);
            };
            if value.get("generatedBy").and_then(serde_json::Value::as_str) != Some("kbd-runtime")
                || value
                    .get("projectionContractVersion")
                    .and_then(serde_json::Value::as_u64)
                    != Some(COMPATIBILITY_PROJECTION_CONTRACT_VERSION)
                || value
                    .get("sourceRevision")
                    .and_then(serde_json::Value::as_u64)
                    != Some(state.revision)
            {
                return Ok(false);
            }
        }

        let reminder =
            fs::read_to_string(kbd_root.join("position-reminder.txt")).unwrap_or_default();
        if !reminder.contains(&format!(
            "GENERATED BY kbd-runtime at revision {},",
            state.revision
        )) {
            return Ok(false);
        }

        for phase_id in &state.active_path.phase_path {
            let Some(phase) = state.phases.get(phase_id) else {
                return Ok(false);
            };
            let phase_dir = phase_projection_directory(&kbd_root, state, phase)?;
            let progress_path = phase_dir.join("progress.json");
            let Ok(progress) = fs::read(&progress_path)
                .map_err(RuntimeError::from)
                .and_then(|bytes| {
                    serde_json::from_slice::<serde_json::Value>(&bytes).map_err(RuntimeError::from)
                })
            else {
                return Ok(false);
            };
            // Manually authored progress ledgers remain historical evidence and
            // are excluded from automatic repair, exactly as in the exhaustive
            // comparison path below.
            if progress
                .get("generatedBy")
                .and_then(serde_json::Value::as_str)
                == Some("kbd-runtime")
            {
                if progress
                    .get("projectionContractVersion")
                    .and_then(serde_json::Value::as_u64)
                    != Some(COMPATIBILITY_PROJECTION_CONTRACT_VERSION)
                    || progress
                        .get("sourceRevision")
                        .and_then(serde_json::Value::as_u64)
                        != Some(state.revision)
                {
                    return Ok(false);
                }
            }
            if phase
                .changes
                .values()
                .any(|change| !change.tasks.is_empty())
            {
                let tasks = fs::read_to_string(phase_dir.join("tasks.md")).unwrap_or_default();
                if !tasks.starts_with(&format!(
                    "<!-- generated by kbd-runtime; source revision {} -->",
                    state.revision
                )) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Adopt or archive existing phase projections without importing state.
    ///
    /// Dry-run does not open/create locks, initialize an identity, recover a
    /// journal, read/write checkpoints, reconcile Loro, or write any directory.
    /// Apply requires an already initialized canonical replica and its existing
    /// locks. Unregistered phase files are archived with no invented replacement.
    pub fn migrate_phase_projections(&self, dry_run: bool) -> Result<ProjectionMigrationReport> {
        #[cfg(not(unix))]
        {
            let _ = dry_run;
            return Err(RuntimeError::InvalidState(
                "projection migration requires anchored no-follow filesystem support on this platform"
                    .into(),
            ));
        }
        #[cfg(unix)]
        {
            if self.key_storage != KeyStorage::PlatformCredentialStore {
                return Err(RuntimeError::InvalidState(
                    "projection migration requires an existing registered canonical identity".into(),
                ));
            }
            let project = ProjectionDirectory::open(&self.project_root)?;
            let registry_root = self.root.parent().and_then(Path::parent)
                .ok_or_else(|| RuntimeError::InvalidState("invalid canonical runtime root".into()))?;
            let registry = ProjectionDirectory::open(registry_root)?;
            let authority = registry.directory(self.root.strip_prefix(registry_root)
                .map_err(|_| RuntimeError::InvalidState("authority escapes registry root".into()))?, false)?;
            // Do not use open_canonical/events/replay: their normal startup and
            // project-document reader can create locks or reconcile authority.
            let _replica_lock = if dry_run {
                None
            } else {
                self.ensure_writable_replica()?;
                let relative = self.journal_root().strip_prefix(&self.root)
                    .map_err(|_| RuntimeError::InvalidState("replica path escapes runtime root".into()))?
                    .to_path_buf();
                let journal = authority.directory(&relative, false)?;
                let lock = journal.file("runtime.lock", true)?.ok_or_else(|| {
                    RuntimeError::InvalidState("existing replica runtime.lock is required; initialize separately".into())
                })?;
                FileExt::lock_exclusive(&lock)?;
                Some(lock)
            };
            let _document_lock = if !dry_run {
                let lock = authority.file("project.loro.lock", false)?.ok_or_else(|| {
                    RuntimeError::InvalidState("existing project.loro.lock is required; initialize separately, no migration startup recovery is performed".into())
                })?;
                FileExt::lock_shared(&lock)?;
                Some(lock)
            } else {
                None
            };
            let state = self.projection_migration_authority(&authority)?;
            let updated_at = state.last_event_at.ok_or(RuntimeError::NotInitialized)?;
            let mut canonical = BTreeMap::new();
            for phase in state.phases.values() {
                // Slugs are path components, never arbitrary filesystem paths.
                projection_component(std::ffi::OsStr::new(&phase.slug))?;
                let path = phase_projection_directory(
                    &self.project_root.join(".kbd-orchestrator"), &state, phase,
                )?.join("progress.json");
                let relative = path.strip_prefix(&self.project_root)
                    .map_err(|_| RuntimeError::InvalidState("phase projection escapes project root".into()))?
                    .to_path_buf();
                projection_relative_path(&relative)?;
                projection_source_path(&relative)?;
                if canonical.insert(relative, (phase.id.clone(), phase_progress_projection(&state, phase, updated_at))).is_some() {
                    return Err(RuntimeError::InvalidState("canonical phases share a projection path".into()));
                }
            }
            let kbd = project.directory(Path::new(".kbd-orchestrator"), false)?;
            let phases = kbd.directory(Path::new("phases"), false)?;
            let (receipt_paths, pending_transactions) =
                recover_projection_transactions(&project, &kbd, &state, &canonical, dry_run)?;
            let mut existing = BTreeMap::new();
            phases.progress_files(&mut existing)?;
            let mut report = ProjectionMigrationReport {
                schema_version: "1".into(), project_id: state.project_id.clone(),
                run_id: state.run_id.clone(), canonical_revision: state.revision,
                canonical_frontier: state.frontier.clone(), last_event_hash: state.last_event_hash.clone(),
                dry_run, projections: Vec::new(), receipt_paths, pending_transactions,
            };
            let mut plans = Vec::new();
            for (relative, (phase_id, expected)) in &canonical {
                let path = self.project_root.join(relative);
                let original = existing.remove(&path);
                let bytes = projection_json_bytes(expected)?;
                let mut row = ProjectionMigrationFile {
                    phase_id: Some(phase_id.clone()), path,
                    disposition: "missing".into(), original_sha256: original.as_deref().map(projection_sha256),
                    canonical_sha256: Some(projection_sha256(&bytes)), archive_path: None,
                    archive_sha256: None, receipt_path: None,
                };
                if let Some(original) = original {
                    let value = serde_json::from_slice::<serde_json::Value>(&original).ok();
                    if value.as_ref().and_then(|v| v.get("generatedBy")).and_then(|v| v.as_str()) == Some("kbd-runtime") {
                        row.disposition = "already-owned".into();
                    } else {
                        row.disposition = if value.as_ref().is_some_and(|v| projection_content(v) == projection_content(expected)) {
                            "adopt"
                        } else { "archive" }.into();
                        plans.push((report.projections.len(), relative.clone(), original, Some(bytes)));
                    }
                }
                report.projections.push(row);
            }
            for (path, bytes) in existing {
                let relative = path.strip_prefix(&self.project_root)
                    .map_err(|_| RuntimeError::InvalidState("unknown phase escapes project root".into()))?
                    .to_path_buf();
                projection_source_path(&relative)?;
                let runtime_owned = serde_json::from_slice::<serde_json::Value>(&bytes).ok()
                    .as_ref().and_then(|value| value.get("generatedBy"))
                    .and_then(|value| value.as_str()) == Some("kbd-runtime");
                if !runtime_owned {
                    plans.push((report.projections.len(), relative, bytes.clone(), None));
                }
                report.projections.push(ProjectionMigrationFile {
                    phase_id: None, path, disposition: if runtime_owned {
                        "already-owned-unregistered".into()
                    } else { "unknown-phase-archive".into() },
                    original_sha256: Some(projection_sha256(&bytes)), canonical_sha256: None,
                    archive_path: None, archive_sha256: None, receipt_path: None,
                });
            }
            if dry_run { return Ok(report); }
            for (index, relative, original, bytes) in plans {
                install_projection_transaction(&project, &kbd, &state, &relative, &original, bytes.as_deref(), &mut report.projections[index])?;
                if let Some(receipt) = &report.projections[index].receipt_path {
                    report.receipt_paths.push(receipt.clone());
                }
            }
            Ok(report)
        }
    }

    #[cfg(unix)]
    fn projection_migration_authority(&self, authority: &ProjectionDirectory) -> Result<RuntimeState> {
        let manifest = projection_manifest(&ProjectionDirectory::open(&self.project_root)?)?;
        let mut events = Vec::new();
        if let Some(bytes) = authority.read("project.loro")? {
            let doc = loro::LoroDoc::from_snapshot(&bytes).or_else(|_| {
                let doc = loro::LoroDoc::new();
                doc.import(&bytes)?;
                Ok::<_, loro::LoroError>(doc)
            }).map_err(|error| RuntimeError::InvalidState(format!("project.loro: {error}")))?;
            let map = serde_json::to_value(doc.get_map("events").get_deep_value())?;
            let map = map.as_object().ok_or_else(|| RuntimeError::InvalidState("project.loro events must be an object".into()))?;
            for value in map.values() {
                let text = value.as_str().ok_or_else(|| RuntimeError::InvalidState("project.loro event map contains a non-string value".into()))?;
                events.push(serde_json::from_str::<Event>(text)?);
            }
        }
        let journal_events = {
            let relative = self.journal_root().strip_prefix(&self.root)
                .map_err(|_| RuntimeError::InvalidState("replica path escapes runtime root".into()))?.to_path_buf();
            let journal = authority.optional_directory(&relative)?;
            let mut sources = Vec::new();
            if let Some(journal) = journal {
                if let Some(archives) = journal.optional_directory(Path::new("archives"))? {
                    for name in archives.names()? {
                        if Path::new(&name).extension().is_some_and(|ext| ext == "jsonl") {
                            if let Some(bytes) = archives.read(&name)? { sources.push(bytes); }
                        }
                    }
                }
                if let Some(bytes) = journal.read("events.jsonl")? { sources.push(bytes); }
            }
            let mut journal_events = Vec::new();
            for bytes in sources {
                for line in BufReader::new(bytes.as_slice()).lines() {
                    let line = line?;
                    if !line.trim().is_empty() { journal_events.push(serde_json::from_str::<Event>(&line)?); }
                }
            }
            journal_events
        };
        if events.is_empty() {
            events = journal_events;
        } else {
            // Startup reconciliation is deliberately excluded. A local journal
            // tail absent from/different to Loro needs ordinary recovery before
            // this operation, never a silent import or stale-state projection.
            let document_events = events.iter().map(|event| (event.event_id.as_str(), event))
                .collect::<BTreeMap<_, _>>();
            for event in &journal_events {
                let Some(document_event) = document_events.get(event.event_id.as_str()) else {
                    return Err(RuntimeError::InvalidState("replica journal is ahead of project.loro; recover separately before projection migration".into()));
                };
                if serde_json::to_value(event)? != serde_json::to_value(document_event)? {
                    return Err(RuntimeError::InvalidState("replica journal and project.loro disagree; originals preserved".into()));
                }
            }
        }
        // This fold validates causal chains and signer authority; no checkpoint
        // or Loro persistence call is involved, including on the journal fallback.
        let state = project_document::fold_project_events(&events)?;
        if state.revision == 0 { return Err(RuntimeError::NotInitialized); }
        if state.project_id != manifest.project_id {
            return Err(RuntimeError::ProjectMismatch { supplied: state.project_id, current: manifest.project_id });
        }
        Ok(state)
    }

    pub fn migrate_legacy_ledgers(&self, apply: bool) -> Result<MigrationSummary> {
        if apply {
            self.ensure_writable_replica()?;
        }
        let project_root = &self.project_root;
        let manifest = self.project_manifest(apply)?;
        let project_id = manifest
            .as_ref()
            .map(|manifest| manifest.project_id.clone())
            .or_else(|| {
                self.replay()
                    .ok()
                    .filter(|state| state.revision > 0)
                    .map(|state| state.project_id)
            })
            .unwrap_or_else(|| "unassigned-until-apply".into());
        let kbd_root = project_root.join(".kbd-orchestrator");
        let mut paths = Vec::new();
        collect_named_files(&kbd_root.join("phases"), "progress.json", &mut paths)?;
        let backup_directory = if apply {
            let path = self.root.join("migration-backups").join(format!(
                "{}-{}",
                Utc::now().format("%Y%m%dT%H%M%SZ"),
                Uuid::new_v4()
            ));
            fs::create_dir_all(&path)?;
            Some(path)
        } else {
            None
        };
        let mut backup_entries = Vec::new();
        if let Some(backup) = &backup_directory {
            let mut backup_sources = paths.clone();
            for name in [
                "current-waypoint.json",
                "position.json",
                "progress.json",
                "PAUSE",
            ] {
                let path = kbd_root.join(name);
                if path.is_file() {
                    backup_sources.push(path);
                }
            }
            backup_sources.sort();
            backup_sources.dedup();
            for source in backup_sources {
                let relative = source.strip_prefix(&kbd_root).unwrap_or(&source);
                let destination = backup.join("legacy").join(relative);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                let bytes = fs::read(&source)?;
                fs::write(&destination, &bytes)?;
                backup_entries.push(MigrationBackupEntry {
                    source: relative.to_path_buf(),
                    backup: destination
                        .strip_prefix(backup)
                        .unwrap_or(&destination)
                        .to_path_buf(),
                    bytes: bytes.len() as u64,
                    sha256: format!("{:x}", Sha256::digest(&bytes)),
                });
            }
        }
        let backup_manifest = if let Some(backup) = &backup_directory {
            let path = backup.join("manifest.json");
            let backup_manifest = MigrationBackupManifest {
                schema_version: "1".into(),
                project_id: project_id.clone(),
                created_at: Utc::now(),
                files: backup_entries,
            };
            atomic_json(&path, &serde_json::to_value(backup_manifest)?)?;
            Some(path)
        } else {
            None
        };
        let mut migrated = 0;
        let mut uncertain = 0;
        let mut invalid = 0;
        let mut alias_conflicts = 0;
        let mut legacy_read_only_phases = 0;
        let mut phase_reconciliations = Vec::new();
        let mut phases = BTreeMap::new();
        for path in &paths {
            let progress: serde_json::Value = match serde_json::from_reader(File::open(path)?) {
                Ok(progress) => progress,
                Err(_) => {
                    invalid += 1;
                    continue;
                }
            };
            let file_uncertain = progress_uncertain_rows(&progress);
            uncertain += file_uncertain;
            if progress["schemaVersion"] != "2" {
                migrated += 1;
            }
            let identity = legacy_phase_identity(&kbd_root, path, &progress);
            change_identity::validate_legacy(&identity.id, &progress)?;
            let derived_phase = legacy_phase(&identity.id, &progress, file_uncertain > 0, None);
            let (derived_completed, derived_total) = phase_implementation_counts(&derived_phase);
            let counts = legacy_completion_resolution(&progress, derived_completed, derived_total);
            invalid += u64::from(counts.invalid);
            alias_conflicts += u64::from(counts.conflict);
            let mut phase = legacy_phase(
                &identity.id,
                &progress,
                file_uncertain > 0 || counts.invalid || counts.conflict,
                Some((counts.completed, counts.total)),
            );
            phase.slug = identity.slug;
            phase.parent_phase_id = identity.parent_phase_id;
            let (resulting_completed, resulting_total) = phase_implementation_counts(&phase);
            phase_reconciliations.push(MigrationPhaseReconciliation {
                phase_id: identity.id,
                source: counts.source,
                source_completed: counts.completed,
                source_total: counts.total,
                derived_completed,
                derived_total,
                resulting_completed,
                resulting_total,
            });
            legacy_read_only_phases += u64::from(phase.legacy_read_only);
            phases.insert(phase.id.clone(), phase);
        }
        if apply {
            if invalid > 0 || alias_conflicts > 0 {
                return Err(RuntimeError::InvalidState(format!(
                    "refusing to migrate: {invalid} progress file(s) contain invalid, incomplete, or out-of-range counters and {alias_conflicts} contain conflicting counters; backups were written before validation. \
                     Run `prometheus kbd migrate --check` and compare sourceCompleted against derivedCompleted for each phase: they must agree. \
                     Reconcile every phase ledger so its counters match its per-change implementation_status rows, then re-run --apply. \
                     Migrating a disagreement would freeze the recorded counter into an immutable baseline that no later transition can correct."
                )));
            }
            let waypoint = fs::read(kbd_root.join("current-waypoint.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            let mut state = self.replay()?;
            if state.revision == 0 {
                let run_id = waypoint
                    .get("runId")
                    .or_else(|| waypoint.get("run_id"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("run-{}", Uuid::new_v4()));
                state = self.initialize(
                    project_id.clone(),
                    run_id,
                    Actor::operator("kbd-migration", "prometheus-cli"),
                )?;
            }
            if state.phases.is_empty() && !phases.is_empty() {
                let requested_path = waypoint
                    .get("path")
                    .and_then(serde_json::Value::as_array)
                    .map(|path| {
                        path.iter()
                            .filter_map(serde_json::Value::as_str)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let mut phase_path = resolve_legacy_phase_path(&phases, &requested_path);
                if phase_path.is_empty() {
                    let requested_phase = waypoint.get("phase").and_then(serde_json::Value::as_str);
                    let phase_id = requested_phase
                        .filter(|phase_id| phases.contains_key(*phase_id))
                        .map(str::to_owned)
                        .or_else(|| {
                            let matches = phases
                                .values()
                                .filter(|phase| Some(phase.slug.as_str()) == requested_phase)
                                .map(|phase| phase.id.clone())
                                .collect::<Vec<_>>();
                            (matches.len() == 1).then(|| matches[0].clone())
                        })
                        .or_else(|| {
                            phases
                                .values()
                                .find(|phase| phase.parent_phase_id.is_none())
                                .map(|phase| phase.id.clone())
                        });
                    if let Some(phase_id) = phase_id {
                        phase_path = legacy_phase_chain(&phases, &phase_id);
                    }
                }
                let active_phase = phase_path.last().cloned();
                let active_path = ActivePath {
                    phase_path,
                    phase_id: active_phase,
                    stage_id: waypoint
                        .get("stage")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                    change_id: waypoint
                        .get("change")
                        .or_else(|| waypoint.get("active_change"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                    task_id: waypoint
                        .get("currentTask")
                        .or_else(|| waypoint.get("current_task"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                    commit: None,
                };
                let mut completion = CompletionDimension::all()
                    .into_iter()
                    .map(|dimension| (dimension, Completion::not_tracked()))
                    .collect::<BTreeMap<_, _>>();
                let (completed, total) = phases
                    .values()
                    .map(phase_implementation_counts)
                    .fold((0_u64, 0_u64), |(completed, total), phase| {
                        (completed + phase.0, total + phase.1)
                    });
                completion.insert(
                    CompletionDimension::Implementation,
                    Completion {
                        completed,
                        total,
                        status: if total > 0 && completed == total {
                            WorkStatus::Complete
                        } else if completed > 0 {
                            WorkStatus::InProgress
                        } else {
                            WorkStatus::Pending
                        },
                        summary: Some("Imported from compatibility ledgers".into()),
                        blockers: Vec::new(),
                    },
                );
                state = self.import_legacy_state(
                    Actor::operator("kbd-migration", "prometheus-cli"),
                    state.revision,
                    format!("legacy-import-v2-{}", state.run_id),
                    phases,
                    active_path,
                    completion,
                    BTreeMap::new(),
                    BTreeMap::new(),
                )?;
            }
            // Refuse to rewrite projections that are AHEAD of canonical state.
            //
            // `write_compatibility_projections_migrating` regenerates every
            // `generatedBy: "kbd-runtime"` file from replayed state. Any completion that
            // lives only in the projection would be silently reverted. Bail out before
            // touching anything and tell the operator exactly which phases disagree —
            // the backup above is already written, so nothing is lost either way.
            let ahead = projections_ahead_of_canonical(&kbd_root, &paths, &state);
            if !ahead.is_empty() {
                return Err(RuntimeError::InvalidState(format!(
                    "refusing to migrate: {} phase projection(s) record more completed work \
                     than canonical state, and rewriting them would silently discard it:\n  {}\n\
                     This usually means a harness recorded completions while the control plane \
                     was unreachable. Reconcile first — replay that work through `prometheus kbd \
                     change`/`task` so canonical state matches — then re-run migrate. \
                     Backups of the current projections are at: {}",
                    ahead.len(),
                    ahead.join("\n  "),
                    backup_directory
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "(none)".into()),
                )));
            }
            self.write_compatibility_projections_migrating()?;
        }
        Ok(MigrationSummary {
            project_id,
            progress_files: paths.len() as u64,
            migrated_progress_files: migrated,
            uncertain_rows: uncertain,
            invalid_files: invalid,
            alias_conflicts,
            legacy_read_only_phases,
            phase_reconciliations,
            stale_projections: projection_mismatch_count(&kbd_root),
            unreplayable_history: self.events_path().exists() && self.replay().is_err(),
            backup_directory,
            backup_manifest,
        })
    }
}

fn lifecycle_name(state: &LifecycleState) -> &'static str {
    match state {
        LifecycleState::Ready => "ready",
        LifecycleState::Running => "running",
        LifecycleState::PauseRequested => "pause_requested",
        LifecycleState::Paused => "paused",
        LifecycleState::Blocked => "blocked",
        LifecycleState::Completed => "completed",
        LifecycleState::Cancelled => "cancelled",
        LifecycleState::Failed => "failed",
    }
}

fn active_cursor(state: &RuntimeState) -> Vec<String> {
    let phase_ids = if state.active_path.phase_path.is_empty() {
        state.active_path.phase_id.iter().cloned().collect()
    } else {
        state.active_path.phase_path.clone()
    };
    let mut cursor = phase_ids
        .iter()
        .filter_map(|phase_id| state.phases.get(phase_id))
        .map(|phase| phase.slug.clone())
        .collect::<Vec<_>>();
    cursor.extend(
        [
            state.active_path.stage_id.as_ref(),
            state.active_path.change_id.as_ref(),
            state.active_path.task_id.as_ref(),
        ]
        .into_iter()
        .flatten()
        .cloned(),
    );
    cursor
}

fn work_status_name(status: &WorkStatus) -> &'static str {
    match status {
        WorkStatus::Pending => "PENDING",
        WorkStatus::InProgress => "IN_PROGRESS",
        WorkStatus::Blocked => "BLOCKED",
        WorkStatus::Complete => "COMPLETE",
        WorkStatus::Cancelled => "SKIPPED",
    }
}

fn legacy_change_status(status: &WorkStatus) -> &'static str {
    if status.is_complete() {
        "DONE"
    } else {
        work_status_name(status)
    }
}

fn count_completion_projection(completion: &Completion) -> serde_json::Value {
    serde_json::json!({
        "completed": completion.completed,
        "total": completion.total,
        "status": work_status_name(&completion.status)
    })
}

fn status_completion_projection(completion: &Completion) -> serde_json::Value {
    serde_json::json!({
        "status": work_status_name(&completion.status),
        "summary": completion.summary,
        "blockers": completion.blockers
    })
}

fn ordered_changes(phase: &Phase) -> Vec<&Change> {
    let mut changes = phase.changes.values().collect::<Vec<_>>();
    changes.sort_by(|left, right| {
        left.sequence
            .cmp(&right.sequence)
            .then_with(|| left.id.cmp(&right.id))
    });
    changes
}

fn ordered_tasks(change: &Change) -> Vec<&Task> {
    let mut tasks = change.tasks.values().collect::<Vec<_>>();
    tasks.sort_by(|left, right| {
        left.sequence
            .cmp(&right.sequence)
            .then_with(|| left.id.cmp(&right.id))
    });
    tasks
}

/// Is this projection file one the runtime wrote, and therefore ours to replace?
///
/// The projection loop replaces `progress.json` wholesale. Before this check it
/// did so for every phase in runtime state unconditionally, which silently
/// destroyed any `progress.json` maintained outside the runtime — a script, an
/// agent, a hand edit. The failure was invisible: the file still existed and
/// still parsed, so the next reader trusted a value that had just been
/// fabricated from partial state.
///
/// May `path` be replaced by a projection? `migrating` relaxes the guard.
///
/// Migration is the one path that legitimately rewrites a ledger it did not
/// author: `migrate_legacy_ledgers` takes a backup first and is an explicit,
/// operator-invoked conversion. The routine projection loop is not — it runs on
/// every transition, unattended.
///
/// Separating the two is the whole fix. The first attempt used one rule for
/// both and had to choose between breaking migration and leaving the bug in
/// place; the repository's own ledgers made that unavoidable, because they
/// carry legacy counters AND a modern `completion` object at the same time.
fn projection_is_writable(path: &Path, migrating: bool) -> bool {
    if !path.exists() {
        return true;
    }
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };
    // Ours: we stamped it.
    if value
        .get("generatedBy")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|who| who == "kbd-runtime")
    {
        return true;
    }

    // A LEGACY ledger is also ours to replace. `migrate_legacy_ledgers` reads
    // these into runtime state and takes a backup first, and the projection
    // loop is what writes them back in the new shape — so refusing here would
    // break migration, not protect anything.
    //
    // Legacy shape is recognised by its snake_case counters, which the current
    // projection does not emit (it uses a nested `completion` object). A file
    // with neither the marker NOR those keys was written by something else
    // entirely, and is the case this guard exists for.
    let has_legacy_counters = value.get("changes_completed").is_some()
        || value.get("changes_total").is_some()
        || value.get("implementation_completed").is_some();

    // A TRUE legacy ledger has the old counters and NOTHING newer. A file that
    // carries both the old counters and a modern `completion` object was
    // written by a current-generation tool that kept the legacy keys for
    // compatibility — that is someone else's live ledger, not a migration
    // candidate.
    //
    // Measured on the file this bug actually destroyed: it had
    // `changes_completed` AND `completion`, so a counters-only check would
    // still have overwritten it. The distinction has to be "old shape only".
    let has_modern_shape = value.get("completion").is_some();

    if migrating {
        // A backup exists, so converting a LEGACY ledger is the point of the
        // operation. But a file with a modern `completion` object and NO legacy
        // counters is not a migration candidate at all — it is already in a
        // current shape and was written by something else. Rewriting it during
        // migration would reintroduce the exact data loss this guard exists to
        // stop, just behind an operator-invoked command instead of an
        // unattended one.
        //
        // Measured: a pure-`completion` ledger was still being rewritten by
        // `kbd migrate --apply` after the first version of this guard.
        return has_legacy_counters;
    }

    // Routine projection replaces NOTHING it did not provably write.
    //
    // The earlier rule here was `has_legacy_counters && !has_modern_shape`,
    // which still returned true for a PURE-LEGACY ledger — old counters, no
    // `completion` key. That is precisely the shape carried by phases which
    // predate the current schema, so the guard protected the modern files and
    // left the oldest ones exposed. Reported as a GitHub issue against this
    // repo; the reporter was right.
    //
    // Measured on this repository when the issue landed: 51 phase ledgers were
    // already `generatedBy: kbd-runtime`, 21 of them empty — overwritten before
    // any guard existed.
    //
    // Legacy CONVERSION is a real need, but it belongs to `migrate_legacy_
    // ledgers`, which takes a backup into `migration-backups/` first and runs
    // only when an operator asks for it. The routine loop runs unattended on
    // every transition and has no backup, so it gets the strict rule: the
    // `generatedBy` marker checked above is the only license to overwrite.
    //
    // `has_legacy_counters` and `has_modern_shape` remain computed because the
    // migrating branch above needs the former; naming the latter keeps the two
    // shapes visible side by side.
    let _ = has_modern_shape;
    false
}

fn phase_progress_projection(
    state: &RuntimeState,
    phase: &Phase,
    updated_at: DateTime<Utc>,
) -> serde_json::Value {
    let (completed, total) = phase_implementation_counts(phase);
    let implementation_status = if total > 0 && completed == total {
        WorkStatus::Complete
    } else if phase
        .changes
        .values()
        .any(|change| change.implementation_status == WorkStatus::Blocked)
    {
        WorkStatus::Blocked
    } else if completed > 0 {
        WorkStatus::InProgress
    } else {
        WorkStatus::Pending
    };
    let changes = ordered_changes(phase)
        .into_iter()
        .map(|change| {
            let tasks_done = change
                .tasks
                .values()
                .filter(|task| task.status.is_terminal())
                .count() as u64;
            let ordered = ordered_tasks(change);
            let last_task_completed = ordered
                .iter()
                .rev()
                .find(|task| task.status.is_complete())
                .map(|task| task.title.clone());
            let next_task_pending = ordered
                .iter()
                .find(|task| !task.status.is_terminal())
                .map(|task| task.title.clone());
            let mut row = serde_json::json!({
                "id": change.id,
                "title": change.title,
                "status": legacy_change_status(&change.status),
                "implementation_status": work_status_name(&change.implementation_status),
                "tasks_total": change.tasks.len(),
                "tasks_done": tasks_done,
                "last_task_completed": last_task_completed,
                "next_task_pending": next_task_pending,
                "blockers": change.tasks.values()
                    .filter(|task| task.status == WorkStatus::Blocked)
                    .map(|task| task.title.clone())
                    .collect::<Vec<_>>()
            });
            if !change.depends_on.is_empty() {
                if let Some(object) = row.as_object_mut() {
                    object.insert("depends_on".into(), serde_json::json!(change.depends_on));
                }
            }
            row
        })
        .collect::<Vec<_>>();
    let implementation = Completion {
        completed,
        total,
        status: implementation_status,
        summary: None,
        blockers: Vec::new(),
    };
    let dimension = |name: CompletionDimension| {
        state
            .completion
            .get(&name)
            .cloned()
            .unwrap_or_else(Completion::not_tracked)
    };
    let children = state
        .phases
        .values()
        .filter(|candidate| candidate.parent_phase_id.as_deref() == Some(phase.id.as_str()))
        .map(|child| {
            let (completed, total) = phase_implementation_counts(child);
            (
                child.slug.clone(),
                serde_json::json!({
                    "status": legacy_change_status(&child.status),
                    "changes_completed": completed,
                    "changes_total": total,
                    "implementation_completed": completed,
                    "implementation_total": total,
                    "certification_status": "NOT_TRACKED",
                    "handoff": serde_json::Value::Null,
                    "completed_at": serde_json::Value::Null
                }),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut projection = serde_json::json!({
        "schemaVersion": "2",
        "generatedBy": "kbd-runtime",
        "projectionContractVersion": COMPATIBILITY_PROJECTION_CONTRACT_VERSION,
        "sourceRevision": state.revision,
        "derivedRevision": state.revision,
        "frontier": state.frontier,
        "conflictCount": unresolved_conflict_count(state),
        "phase": phase.slug,
        "phaseId": phase.id,
        "parentPhase": phase.parent_phase_id,
        "last_updated": updated_at,
        "last_updated_by": "kbd-runtime",
        "changes_total": total,
        "changes_completed": completed,
        "implementation_total": total,
        "implementation_completed": completed,
        "completion": {
            "primaryCounter": "implementation",
            "implementation": count_completion_projection(&implementation),
            "evidence": {"status": "NOT_TRACKED", "summary": null, "blockers": []},
            "certification": {"status": "NOT_TRACKED", "summary": null, "blockers": []},
            "publication": {"status": "NOT_TRACKED", "summary": null, "blockers": []}
        },
        "completionScopes": {
            "completion": "phase",
            "runCompletion": "run"
        },
        "runCompletion": {
            "scope": "run",
            "runId": state.run_id,
            "primaryCounter": "implementation",
            "implementation": count_completion_projection(&dimension(CompletionDimension::Implementation)),
            "evidence": status_completion_projection(&dimension(CompletionDimension::Evidence)),
            "certification": status_completion_projection(&dimension(CompletionDimension::Certification)),
            "publication": status_completion_projection(&dimension(CompletionDimension::Publication))
        },
        "changes": changes,
        "children": children,
        "migrationStatus": if phase.legacy_read_only {
            serde_json::Value::String("legacy-read-only".into())
        } else {
            serde_json::Value::Null
        }
    });
    if phase.outcome_first {
        if let Some(object) = projection.as_object_mut() {
            object.extend(outcome_projection(state, phase));
        }
    }
    projection
}

/// Resume fields for an outcome-first phase: what the phase must prove, the
/// last meaningful evidence recorded for it, the next authorized action and
/// the blocked changes that were not selected. Everything except `outcome`
/// is derived from canonical state on every projection.
fn outcome_projection(
    state: &RuntimeState,
    phase: &Phase,
) -> serde_json::Map<String, serde_json::Value> {
    let (next_change, next_task) = state.derive_next_work_for_phase(&phase.id);
    let ordered = ordered_changes(phase);

    let last_gate = state
        .latest_gate_receipts
        .values()
        .filter(|receipt| receipt.phase_id.as_deref() == Some(phase.id.as_str()))
        .max_by_key(|receipt| receipt.finished_at);
    let last_evidence = match last_gate {
        Some(receipt) => serde_json::json!({
            "kind": "gate",
            "gate": receipt.kind,
            "gateId": receipt.gate_id,
            "outcome": receipt.outcome,
            "summary": receipt.summary,
            "sourceRevision": receipt.source_revision,
            "at": receipt.finished_at
        }),
        None => ordered
            .iter()
            .rev()
            .find_map(|change| {
                ordered_tasks(change)
                    .into_iter()
                    .rev()
                    .find(|task| task.status.is_complete())
                    .map(|task| {
                        serde_json::json!({
                            "kind": "task",
                            "change": change.id,
                            "task": task.id,
                            "title": task.title,
                            "summary": task.summary
                        })
                    })
            })
            .unwrap_or(serde_json::Value::Null),
    };

    let selected = next_change
        .as_ref()
        .and_then(|change_id| phase.changes.get(change_id));
    let next_authorized_action = match (selected, &next_task) {
        (Some(change), _) if change.implementation_status == WorkStatus::Blocked => format!(
            "resolve the blocker on change {}; no other change is eligible",
            change.id
        ),
        (Some(change), _)
            if change.implementation_status == WorkStatus::Pending
                && !phase.dependencies_resolved(change) =>
        {
            format!(
                "change {} waits on {}; no other change is eligible",
                change.id,
                change.depends_on.join(", ")
            )
        }
        (Some(change), Some(task)) => format!("change {}, task {}", change.id, task),
        (Some(change), None) => format!("change {}", change.id),
        (None, _) if phase.changes.is_empty() => {
            "plan the changes that deliver the outcome".to_string()
        }
        (None, _) => "all planned changes are complete; the single boundary run (B4) is next \
                      once authorized"
            .to_string(),
    };

    let blocked_changes = phase
        .blocked_change_ids()
        .into_iter()
        .filter(|change_id| Some(change_id) != next_change.as_ref())
        .filter_map(|change_id| phase.changes.get(&change_id))
        .map(|change| {
            serde_json::json!({
                "id": change.id,
                "title": change.title,
                "blockers": change.tasks.values()
                    .filter(|task| task.status == WorkStatus::Blocked)
                    .map(|task| task.title.clone())
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();

    let mut fields = serde_json::Map::new();
    fields.insert("outcomeFirst".into(), serde_json::Value::Bool(true));
    fields.insert("outcome".into(), serde_json::json!(phase.outcome));
    fields.insert("lastEvidence".into(), last_evidence);
    fields.insert(
        "nextAuthorizedAction".into(),
        serde_json::Value::String(next_authorized_action),
    );
    fields.insert("blockedChanges".into(), serde_json::json!(blocked_changes));
    fields
}

/// Position-reminder lines for the fields produced by `outcome_projection`.
fn outcome_reminder_lines(fields: &serde_json::Map<String, serde_json::Value>) -> String {
    let outcome = fields
        .get("outcome")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("(not recorded — set with `phase create --outcome`)");
    let evidence = match fields.get("lastEvidence") {
        Some(serde_json::Value::Object(evidence)) => {
            let text = |key: &str| {
                evidence
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            if text("kind") == "gate" {
                format!("{} gate {}: {}", text("gate"), text("outcome"), text("summary"))
            } else {
                format!(
                    "change {}, task {} complete: {}",
                    text("change"),
                    text("task"),
                    text("title")
                )
            }
        }
        _ => "(none yet)".to_string(),
    };
    let next = fields
        .get("nextAuthorizedAction")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("(none)");
    let blocked = fields
        .get("blockedChanges")
        .and_then(serde_json::Value::as_array)
        .map(|changes| {
            changes
                .iter()
                .filter_map(|change| change.get("id").and_then(serde_json::Value::as_str))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let blocked_line = if blocked.is_empty() {
        String::new()
    } else {
        format!("Blocked, not selected: {blocked}\n")
    };
    format!(
        "Outcome: {outcome}\nLast evidence: {evidence}\nNext authorized action: {next}\n{blocked_line}"
    )
}

fn phase_projection_directory(
    kbd_root: &Path,
    state: &RuntimeState,
    phase: &Phase,
) -> Result<PathBuf> {
    let mut chain = vec![phase.slug.clone()];
    let mut parent = phase.parent_phase_id.as_ref();
    let mut visited = HashSet::new();
    visited.insert(phase.id.clone());
    while let Some(parent_id) = parent {
        if !visited.insert(parent_id.clone()) {
            return Err(RuntimeError::InvalidState(
                "cycle in phase parent hierarchy".into(),
            ));
        }
        let parent_phase =
            state
                .phases
                .get(parent_id)
                .ok_or_else(|| RuntimeError::WorkItemNotFound {
                    kind: "phase",
                    id: parent_id.clone(),
                })?;
        chain.push(parent_phase.slug.clone());
        parent = parent_phase.parent_phase_id.as_ref();
    }
    chain.reverse();
    let mut directory = kbd_root.join("phases").join(&chain[0]);
    for child in chain.iter().skip(1) {
        directory = directory.join("children").join(child);
    }
    Ok(directory)
}

fn phase_tasks_projection(state: &RuntimeState, phase: &Phase) -> String {
    let mut output = format!(
        "<!-- generated by kbd-runtime; source revision {} -->\n# {} tasks\n\n",
        state.revision, phase.title
    );
    for change in ordered_changes(phase) {
        output.push_str(&format!("## {} — {}\n\n", change.id, change.title));
        if change.tasks.is_empty() {
            continue;
        }
        for task in ordered_tasks(change) {
            let marker = if task.status.is_terminal() { "x" } else { " " };
            output.push_str(&format!(
                "- [{marker}] {} — {} ({})\n",
                task.id,
                task.title,
                work_status_name(&task.status)
            ));
        }
        output.push('\n');
    }
    if output.ends_with("\n\n") {
        output.pop();
    }
    output
}

fn runtime_owned_empty_tasks_projection(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    content.starts_with("<!-- generated by kbd-runtime; source revision ")
        && !content.lines().any(|line| {
            let line = line.trim_start();
            (line.starts_with("- [x]") || line.starts_with("- [ ]"))
                && line != "- [ ] No tasks registered"
        })
}

fn position_phase_node(state: &RuntimeState, phase: &Phase) -> serde_json::Value {
    let (completed, total) = phase_implementation_counts(phase);
    let mut children = state
        .phases
        .values()
        .filter(|candidate| candidate.parent_phase_id.as_deref() == Some(phase.id.as_str()))
        .map(|candidate| position_phase_node(state, candidate))
        .collect::<Vec<_>>();
    children.extend(ordered_changes(phase).into_iter().map(|change| {
        let done = change
            .tasks
            .values()
            .filter(|task| task.status.is_terminal())
            .count() as u64;
        serde_json::json!({
            "type": "change",
            "id": change.id,
            "status": work_status_name(&change.status),
            "progress": {"done": done, "total": change.tasks.len()}
        })
    }));
    serde_json::json!({
        "type": "phase",
        "id": phase.slug,
        "canonicalId": phase.id,
        "status": work_status_name(&phase.status),
        "progress": {"done": completed, "total": total},
        "children": children,
        "annotations": []
    })
}

struct LegacyPhaseIdentity {
    id: String,
    slug: String,
    parent_phase_id: Option<String>,
}

fn legacy_phase_identity(
    kbd_root: &Path,
    progress_path: &Path,
    progress: &serde_json::Value,
) -> LegacyPhaseIdentity {
    let mut slugs = Vec::new();
    if let Ok(relative) = progress_path.strip_prefix(kbd_root.join("phases")) {
        let components = relative
            .components()
            .filter_map(|component| match component {
                std::path::Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if components.last().map(String::as_str) == Some("progress.json") {
            let mut index = 0;
            while index + 1 < components.len() {
                slugs.push(components[index].clone());
                index += 1;
                if index + 1 < components.len() {
                    if components[index] != "children" {
                        slugs.clear();
                        break;
                    }
                    index += 1;
                }
            }
        }
    }
    if slugs.is_empty() {
        slugs.push(
            progress["phase"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| {
                    progress_path
                        .parent()
                        .and_then(Path::file_name)
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| "legacy-phase".into()),
        );
    }
    let id = slugs.join("::");
    let parent_phase_id = (slugs.len() > 1).then(|| slugs[..slugs.len() - 1].join("::"));
    LegacyPhaseIdentity {
        id,
        slug: slugs
            .last()
            .cloned()
            .unwrap_or_else(|| "legacy-phase".into()),
        parent_phase_id,
    }
}

fn resolve_legacy_phase_path(phases: &BTreeMap<String, Phase>, slugs: &[&str]) -> Vec<String> {
    let mut resolved = Vec::new();
    let mut parent: Option<String> = None;
    for slug in slugs {
        let Some(phase) = phases.values().find(|phase| {
            phase.parent_phase_id.as_deref() == parent.as_deref()
                && (phase.slug == *slug || phase.id == *slug)
        }) else {
            return Vec::new();
        };
        resolved.push(phase.id.clone());
        parent = Some(phase.id.clone());
    }
    resolved
}

fn legacy_phase_chain(phases: &BTreeMap<String, Phase>, phase_id: &str) -> Vec<String> {
    let mut chain = Vec::new();
    let mut current = Some(phase_id);
    while let Some(id) = current {
        let Some(phase) = phases.get(id) else {
            return Vec::new();
        };
        chain.push(phase.id.clone());
        current = phase.parent_phase_id.as_deref();
    }
    chain.reverse();
    chain
}

fn parse_work_status(value: Option<&str>) -> WorkStatus {
    let normalized = value.unwrap_or_default().trim().to_ascii_uppercase();
    let status = normalized
        .split(|character: char| character.is_whitespace() || matches!(character, '(' | '['))
        .next()
        .unwrap_or_default();
    match status {
        "IN_PROGRESS" | "RUNNING" | "EXECUTING" => WorkStatus::InProgress,
        "BLOCKED" | "PAUSED" => WorkStatus::Blocked,
        "COMPLETE" | "COMPLETED" | "DONE" => WorkStatus::Complete,
        "SKIPPED" | "CANCELLED" | "CANCELED" => WorkStatus::Cancelled,
        _ => WorkStatus::Pending,
    }
}

fn legacy_tasks(row: &serde_json::Value) -> BTreeMap<String, Task> {
    let Some(tasks) = row.get("tasks").and_then(serde_json::Value::as_array) else {
        return BTreeMap::new();
    };
    tasks
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let id = value
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .or_else(|| value.as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("legacy-task-{index:03}"));
            let title = value
                .get("title")
                .or_else(|| value.get("summary"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&id)
                .to_string();
            let status = parse_work_status(value.get("status").and_then(serde_json::Value::as_str));
            (
                id.clone(),
                Task {
                    id,
                    title,
                    sequence: index as u64,
                    status,
                    summary: value
                        .get("summary")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                },
            )
        })
        .collect()
}

fn legacy_phase(
    phase_id: &str,
    progress: &serde_json::Value,
    mut legacy_read_only: bool,
    recorded_counts: Option<(u64, u64)>,
) -> Phase {
    let rows = match legacy_changes(progress) {
        Some(serde_json::Value::Array(rows)) => rows
            .iter()
            .enumerate()
            .map(|(index, row)| (index, row.clone()))
            .collect::<Vec<_>>(),
        Some(serde_json::Value::Object(rows)) => rows
            .iter()
            .enumerate()
            .map(|(index, (id, row))| {
                let mut row = row.as_object().cloned().unwrap_or_default();
                row.entry("id").or_insert_with(|| serde_json::json!(id));
                (index, serde_json::Value::Object(row))
            })
            .collect::<Vec<_>>(),
        _ => {
            legacy_read_only = true;
            Vec::new()
        }
    };
    let changes = rows
        .into_iter()
        .map(|(index, row)| {
            let id = row
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .or_else(|| row.as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("legacy-change-{index:03}"));
            let implementation_status = parse_work_status(
                row.get("implementation_status")
                    .or_else(|| row.get("implementationStatus"))
                    .or_else(|| row.get("status"))
                    .and_then(serde_json::Value::as_str),
            );
            let tasks = legacy_tasks(&row);
            (
                id.clone(),
                Change {
                    id: id.clone(),
                    title: row
                        .get("title")
                        .or_else(|| row.get("summary"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(&id)
                        .to_string(),
                    sequence: index as u64,
                    status: implementation_status.clone(),
                    depends_on: Vec::new(),
                    implementation_status,
                    tasks,
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let derived_completed = changes
        .values()
        .filter(|change| change.implementation_status.is_complete())
        .count() as u64;
    let derived_total = changes.len() as u64;
    let (completed, total) = recorded_counts.unwrap_or((derived_completed, derived_total));
    let legacy_completion_baseline = (completed, total)
        .ne(&(derived_completed, derived_total))
        .then(|| LegacyCompletionBaseline {
            completed,
            total,
            imported_change_statuses: changes
                .iter()
                .map(|(id, change)| (id.clone(), change.implementation_status.clone()))
                .collect(),
        });
    let status = if total > 0 && completed == total {
        WorkStatus::Complete
    } else if changes
        .values()
        .any(|change| change.implementation_status == WorkStatus::Blocked)
    {
        WorkStatus::Blocked
    } else if changes
        .values()
        .any(|change| change.implementation_status == WorkStatus::InProgress)
    {
        WorkStatus::InProgress
    } else {
        WorkStatus::Pending
    };
    Phase {
        id: phase_id.to_string(),
        slug: phase_id.to_string(),
        title: progress
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(phase_id)
            .to_string(),
        parent_phase_id: None,
        status,
        stages: BTreeMap::new(),
        changes,
        legacy_completion_baseline,
        outcome_first: false,
        outcome: None,
        legacy_read_only,
    }
}

#[derive(Debug, Clone)]
struct LegacyCountResolution {
    source: String,
    completed: u64,
    total: u64,
    invalid: bool,
    conflict: bool,
}

fn legacy_completion_resolution(
    progress: &serde_json::Value,
    derived_completed: u64,
    derived_total: u64,
) -> LegacyCountResolution {
    let implementation = progress
        .get("completion")
        .and_then(|completion| completion.get("implementation"));
    let candidates = [
        (
            "completion.implementation",
            implementation.and_then(|value| value.get("completed")),
            implementation.and_then(|value| value.get("total")),
        ),
        (
            "implementation_*",
            progress.get("implementation_completed"),
            progress.get("implementation_total"),
        ),
        (
            "changes_*",
            progress.get("changes_completed"),
            progress.get("changes_total"),
        ),
    ];
    let mut present = Vec::new();
    let mut invalid = false;
    for (source, completed, total) in candidates {
        if completed.is_none() && total.is_none() {
            continue;
        }
        let Some(completed) = completed.and_then(serde_json::Value::as_u64) else {
            invalid = true;
            continue;
        };
        let Some(total) = total.and_then(serde_json::Value::as_u64) else {
            invalid = true;
            continue;
        };
        if completed > total {
            invalid = true;
            continue;
        }
        present.push((source, completed, total));
    }
    let counter_conflict = present.first().is_some_and(|first| {
        present
            .iter()
            .skip(1)
            .any(|value| value.1 != first.1 || value.2 != first.2)
    });
    // A recorded counter that contradicts the per-change rows is just as
    // untrustworthy as two recorded counters contradicting each other. Left
    // undetected, the stale counter wins silently and is frozen into an
    // immutable `LegacyCompletionBaseline`, pinning the phase at the wrong
    // count with no recovery path. Treat it as a conflict so the existing
    // refuse-to-apply guard and `legacy_read_only` marking both engage.
    //
    // Only a row set that actually covers the phase can contradict a counter.
    // Legacy ledgers routinely carry a phase-level count alongside an empty or
    // partial `changes` array — there the rows are silent rather than
    // disagreeing, and the recorded counter is the only evidence available. We
    // therefore require the row count to match the recorded total before
    // trusting the rows to contradict the recorded completion.
    let derived_conflict = present.first().is_some_and(|first| {
        derived_total > 0 && first.2 == derived_total && first.1 != derived_completed
    });
    let conflict = counter_conflict || derived_conflict;
    let (source, completed, total) = present
        .first()
        .map(|(source, completed, total)| ((*source).to_string(), *completed, *total))
        .unwrap_or_else(|| ("derivedRows".to_string(), derived_completed, derived_total));
    LegacyCountResolution {
        source,
        completed,
        total,
        invalid,
        conflict,
    }
}

fn progress_uncertain_rows(progress: &serde_json::Value) -> u64 {
    let Some(changes) = legacy_changes(progress) else {
        return 0;
    };
    match changes {
        serde_json::Value::Array(rows) => rows
            .iter()
            .filter(|row| !row.is_object() || row.get("id").is_none())
            .count() as u64,
        serde_json::Value::Object(_) => 0,
        serde_json::Value::Null => 0,
        _ => 1,
    }
}

fn legacy_changes(progress: &serde_json::Value) -> Option<&serde_json::Value> {
    let changes = progress.get("changes");
    let changes_have_rows = match changes {
        Some(serde_json::Value::Array(rows)) => !rows.is_empty(),
        Some(serde_json::Value::Object(rows)) => !rows.is_empty(),
        _ => false,
    };
    if changes_have_rows {
        changes
    } else {
        progress.get("ordered_changes").or(changes)
    }
}

/// Per-phase completion counts read out of a legacy `progress.json` projection.
///
/// Only the two forms actually written by the KBD skills are consulted: the canonical
/// `completion.implementation.completed` and the legacy `implementation_completed` /
/// `changes_completed` aliases.
fn projection_completed(progress: &serde_json::Value) -> u64 {
    progress["completion"]["implementation"]["completed"]
        .as_u64()
        .or_else(|| progress["implementation_completed"].as_u64())
        .or_else(|| progress["changes_completed"].as_u64())
        .unwrap_or(0)
}

/// Count changes a phase records as COMPLETE in canonical state.
fn canonical_completed(phase: &Phase) -> u64 {
    phase_implementation_counts(phase).0
}

/// Phases whose on-disk projection records MORE completed work than canonical state.
///
/// This is the load-bearing safety check for `migrate_legacy_ledgers(apply = true)`.
/// Migration rewrites every `generatedBy: "kbd-runtime"` projection from replayed
/// canonical state. If a harness recorded completions only in the projection — the
/// documented fallback whenever the control plane is unreachable — that work exists
/// nowhere else, and rewriting silently reverts it.
///
/// This is not hypothetical. On 2026-08-07 a harness archived four OpenSpec changes and
/// recorded them in `progress.json`; a `migrate --apply` fifteen minutes later rebuilt
/// the file from canonical state that had never received them, reverting a COMPLETE
/// change to PENDING while the archives sat on disk. Losing work must never be silent.
fn projections_ahead_of_canonical(
    kbd_root: &Path,
    paths: &[PathBuf],
    state: &RuntimeState,
) -> Vec<String> {
    let mut ahead = Vec::new();
    for path in paths {
        let Ok(file) = File::open(path) else { continue };
        let Ok(progress) = serde_json::from_reader::<_, serde_json::Value>(file) else {
            continue;
        };
        let file_completed = projection_completed(&progress);
        if file_completed == 0 {
            continue;
        }
        let identity = legacy_phase_identity(kbd_root, path, &progress);
        // An unknown phase id means canonical state has nothing for it at all, which is
        // the strongest possible "ahead" signal.
        let canonical = state
            .phases
            .get(&identity.id)
            .map(canonical_completed)
            .unwrap_or(0);
        if file_completed > canonical {
            ahead.push(format!(
                "{}: projection records {file_completed} completed, canonical state has {canonical}",
                identity.id
            ));
        }
    }
    ahead
}

fn projection_mismatch_count(kbd_root: &Path) -> u64 {
    let waypoint = fs::read(kbd_root.join("current-waypoint.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let position = fs::read(kbd_root.join("position.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    match (waypoint, position) {
        (Some(waypoint), Some(position))
            if waypoint["revision"].as_u64() == position["sourceRevision"].as_u64() =>
        {
            0
        }
        (Some(_), Some(_)) => 1,
        _ => 0,
    }
}

fn collect_named_files(dir: &Path, name: &str, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_named_files(&path, name, out)?;
        } else if entry.file_name() == name {
            out.push(path);
        }
    }
    out.sort();
    Ok(())
}

fn collect_all_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_all_files(&path, out)?;
        } else if entry.file_type()?.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(())
}

#[allow(dead_code)]
fn normalize_progress(
    progress: &mut serde_json::Value,
    phase: &str,
    completed: u64,
    total: u64,
    updated_at: DateTime<Utc>,
) -> Result<()> {
    let object = progress
        .as_object_mut()
        .ok_or_else(|| RuntimeError::InvalidState("progress must be an object".into()))?;
    let changes = object
        .remove("changes")
        .unwrap_or_else(|| serde_json::json!([]));
    let normalized = match changes {
        serde_json::Value::Array(rows) => rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| match row {
                serde_json::Value::String(id) => serde_json::json!({
                    "id": id,
                    "status": "PENDING",
                    "implementation_status": "PENDING"
                }),
                serde_json::Value::Object(mut row) => {
                    if !row.contains_key("id") {
                        row.insert("id".into(), serde_json::json!(format!("legacy-{index:03}")));
                    }
                    if !row.contains_key("status") {
                        row.insert("status".into(), serde_json::json!("PENDING"));
                    }
                    if !row.contains_key("implementation_status") {
                        let status = row
                            .get("status")
                            .and_then(|value| value.as_str())
                            .unwrap_or("PENDING");
                        row.insert(
                            "implementation_status".into(),
                            serde_json::json!(if status == "DONE" { "COMPLETE" } else { status }),
                        );
                    }
                    serde_json::Value::Object(row)
                }
                _ => serde_json::json!({
                    "id": format!("legacy-{index:03}"),
                    "status": "PENDING",
                    "implementation_status": "PENDING"
                }),
            })
            .collect::<Vec<_>>(),
        serde_json::Value::Object(rows) => rows
            .into_iter()
            .map(|(id, value)| {
                let mut row = value.as_object().cloned().unwrap_or_default();
                row.insert("id".into(), serde_json::json!(id));
                if !row.contains_key("status") {
                    row.insert("status".into(), serde_json::json!("PENDING"));
                }
                if !row.contains_key("implementation_status") {
                    let status = row
                        .get("status")
                        .and_then(|entry| entry.as_str())
                        .unwrap_or("PENDING");
                    row.insert(
                        "implementation_status".into(),
                        serde_json::json!(if status == "DONE" { "COMPLETE" } else { status }),
                    );
                }
                serde_json::Value::Object(row)
            })
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    object.insert("schemaVersion".into(), serde_json::json!("2"));
    object.insert("phase".into(), serde_json::json!(phase));
    object.insert("last_updated".into(), serde_json::json!(updated_at));
    object.insert("last_updated_by".into(), serde_json::json!("kbd-runtime"));
    object.insert("changes".into(), serde_json::Value::Array(normalized));
    object.insert("changes_completed".into(), serde_json::json!(completed));
    object.insert("changes_total".into(), serde_json::json!(total));
    object.insert(
        "implementation_completed".into(),
        serde_json::json!(completed),
    );
    object.insert("implementation_total".into(), serde_json::json!(total));
    object.insert(
        "completion".into(),
        serde_json::json!({
            "primaryCounter": "implementation",
            "implementation": {
                "completed": completed,
                "total": total,
                "status": if completed >= total { "COMPLETE" } else { "IN_PROGRESS" }
            },
            "evidence": {"status":"NOT_TRACKED","summary":null,"blockers":[]},
            "certification": {"status":"NOT_TRACKED","summary":null,"blockers":[]},
            "publication": {"status":"NOT_TRACKED","summary":null,"blockers":[]}
        }),
    );
    Ok(())
}

#[cfg(unix)]
fn projection_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(unix)]
fn projection_manifest(project: &ProjectionDirectory) -> Result<ProjectManifest> {
    let identity = project.directory(Path::new(".prometheus"), false)?;
    let bytes = identity.read("project.json")?.ok_or(RuntimeError::NotInitialized)?;
    let manifest: ProjectManifest = serde_json::from_slice(&bytes)?;
    if manifest.schema_version != "1" || Uuid::parse_str(&manifest.project_id).is_err()
        || !manifest.repository_fingerprint.starts_with("sha256:")
    {
        return Err(RuntimeError::InvalidState("invalid existing project identity".into()));
    }
    Ok(manifest)
}

#[cfg(unix)]
fn projection_json_bytes(value: &serde_json::Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(unix)]
fn projection_content(value: &serde_json::Value) -> serde_json::Value {
    let mut content = value.clone();
    if let Some(object) = content.as_object_mut() {
        // These six fields describe ownership, projection revision and writer
        // timestamps. Ignore ONLY these top-level metadata fields when adopting.
        // Schema, phase identity, frontier, counters, completion and unknown
        // fields are compared exactly; no historical work is merged/imported.
        for key in ["generatedBy", "projectionContractVersion", "sourceRevision",
                    "derivedRevision", "last_updated", "last_updated_by"] {
            object.remove(key);
        }
    }
    content
}

#[cfg(unix)]
fn projection_component(name: &std::ffi::OsStr) -> Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    if name.as_bytes().contains(&b'/') {
        return Err(RuntimeError::InvalidState("projection path component contains a separator".into()));
    }
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(std::path::Component::Normal(_)))
        || components.next().is_some()
    {
        return Err(RuntimeError::InvalidState("projection paths require single normal components".into()));
    }
    std::ffi::CString::new(name.as_bytes())
        .map_err(|_| RuntimeError::InvalidState("projection path contains NUL".into()))
}

#[cfg(unix)]
fn projection_relative_path(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(RuntimeError::InvalidState("projection path must be relative".into()));
    }
    for component in path.components() {
        match component {
            std::path::Component::Normal(name) => { projection_component(name)?; }
            _ => return Err(RuntimeError::InvalidState("projection path escapes its root".into())),
        }
    }
    Ok(())
}

#[cfg(unix)]
fn projection_source_path(path: &Path) -> Result<()> {
    projection_relative_path(path)?;
    let names = path.iter().collect::<Vec<_>>();
    if names.len() < 4 || names[0] != ".kbd-orchestrator" || names[1] != "phases"
        || names.last().copied() != Some(std::ffi::OsStr::new("progress.json"))
        || (names.len() - 4) % 2 != 0
    {
        return Err(RuntimeError::InvalidState("unrecognized phase projection path".into()));
    }
    for pair in names[3..names.len()-1].chunks(2) {
        if pair[0] != "children" {
            return Err(RuntimeError::InvalidState("projection path is outside phase/children inventory".into()));
        }
    }
    Ok(())
}

/// All content operations are relative to directory descriptors opened with
/// O_NOFOLLOW. A symlink swap cannot redirect a read, archive or replacement
/// outside the selected project tree. Paths are retained for diagnostics only.
#[cfg(unix)]
struct ProjectionDirectory {
    file: File,
    path: PathBuf,
}

#[cfg(unix)]
impl ProjectionDirectory {
    fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)?;
        Ok(Self { file, path: path.to_path_buf() })
    }

    fn directory(&self, relative: &Path, create: bool) -> Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let mut current = Self { file: self.file.try_clone()?, path: self.path.clone() };
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return Err(RuntimeError::InvalidState("directory path escapes migration root".into()));
            };
            let name_c = projection_component(name)?;
            // SAFETY: the directory fd remains live and the CString is NUL
            // terminated. openat returns an owned descriptor or -1.
            let mut fd = unsafe { libc::openat(current.file.as_raw_fd(), name_c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
            if fd < 0 && create && std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound {
                // SAFETY: same live directory descriptor and valid component.
                let made = unsafe { libc::mkdirat(current.file.as_raw_fd(), name_c.as_ptr(), 0o700) };
                if made < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(std::io::Error::last_os_error().into());
                }
                current.file.sync_all()?;
                // SAFETY: as above; O_NOFOLLOW rejects a raced symlink.
                fd = unsafe { libc::openat(current.file.as_raw_fd(), name_c.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
            }
            if fd < 0 { return Err(std::io::Error::last_os_error().into()); }
            // SAFETY: this successful openat descriptor is transferred once.
            let file = unsafe { File::from_raw_fd(fd) };
            current = Self { file, path: current.path.join(name) };
        }
        Ok(current)
    }

    fn optional_directory(&self, relative: &Path) -> Result<Option<Self>> {
        match self.directory(relative, false) {
            Ok(directory) => Ok(Some(directory)),
            Err(RuntimeError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create_directory(&self, name: &str) -> Result<Self> {
        use std::os::fd::AsRawFd;
        let name_c = projection_component(std::ffi::OsStr::new(name))?;
        // SAFETY: live parent descriptor and valid single component. A collision
        // fails instead of opening another transaction's directory.
        if unsafe { libc::mkdirat(self.file.as_raw_fd(), name_c.as_ptr(), 0o700) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        self.file.sync_all()?;
        self.directory(Path::new(name), false)
    }

    fn file(&self, name: impl AsRef<std::ffi::OsStr>, writable: bool) -> Result<Option<File>> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let name = projection_component(name.as_ref())?;
        let access = if writable { libc::O_RDWR } else { libc::O_RDONLY };
        // SAFETY: live directory fd and valid single component. NONBLOCK avoids
        // hanging on a raced FIFO; metadata below requires a regular file.
        let fd = unsafe { libc::openat(self.file.as_raw_fd(), name.as_ptr(),
            access | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK) };
        if fd < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound { return Ok(None); }
            return Err(error.into());
        }
        // SAFETY: successful openat transfers ownership once.
        let file = unsafe { File::from_raw_fd(fd) };
        if !file.metadata()?.is_file() {
            return Err(RuntimeError::InvalidState("migration files must be regular and non-symlink".into()));
        }
        Ok(Some(file))
    }

    fn read(&self, name: impl AsRef<std::ffi::OsStr>) -> Result<Option<Vec<u8>>> {
        use std::io::Read;
        let Some(mut file) = self.file(name, false)? else { return Ok(None); };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }

    fn names(&self) -> Result<Vec<std::ffi::OsString>> {
        // Only names come from enumeration. Every subsequent content operation
        // uses the retained directory fd, never a potentially swapped path.
        let mut names = fs::read_dir(&self.path)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    fn progress_files(&self, files: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
        for name in self.names()? {
            if name == "archives" { continue; }
            match self.directory(Path::new(&name), false) {
                Ok(child) => child.phase_progress_files(files, 0)?,
                Err(RuntimeError::Io(error)) if error.raw_os_error() == Some(libc::ENOTDIR) => {
                    // A regular non-progress file is irrelevant; a symlink
                    // must fail explicitly rather than silently hide a tree.
                    if fs::symlink_metadata(self.path.join(&name))?.file_type().is_symlink() {
                        return Err(RuntimeError::InvalidState(format!("symlink in projection tree: {}", self.path.join(name).display())));
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn phase_progress_files(&self, files: &mut BTreeMap<PathBuf, Vec<u8>>, depth: usize) -> Result<()> {
        if depth > 128 || files.len() >= 10_000 {
            return Err(RuntimeError::InvalidState("projection inventory exceeds safe hierarchy bounds".into()));
        }
        if let Some(bytes) = self.read("progress.json")? {
            files.insert(self.path.join("progress.json"), bytes);
        }
        if let Some(children) = self.optional_directory(Path::new("children"))? {
            for name in children.names()? {
                if name == "archives" { continue; }
                children.directory(Path::new(&name), false)?.phase_progress_files(files, depth + 1)?;
            }
        }
        Ok(())
    }

    fn write_new(&self, name: &str, bytes: &[u8]) -> Result<()> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let name = projection_component(std::ffi::OsStr::new(name))?;
        // SAFETY: live fd and valid component. O_EXCL never truncates data.
        let fd = unsafe { libc::openat(self.file.as_raw_fd(), name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600) };
        if fd < 0 { return Err(std::io::Error::last_os_error().into()); }
        // SAFETY: successful descriptor is transferred once.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(bytes)?;
        file.sync_all()?;
        self.file.sync_all()?;
        Ok(())
    }

    fn rename_to(&self, name: &str, destination: &Self, target: &str) -> Result<()> {
        use std::os::fd::AsRawFd;
        let name = projection_component(std::ffi::OsStr::new(name))?;
        let target = projection_component(std::ffi::OsStr::new(target))?;
        // SAFETY: both directory fds and CStrings stay live for renameat.
        if unsafe { libc::renameat(self.file.as_raw_fd(), name.as_ptr(),
            destination.file.as_raw_fd(), target.as_ptr()) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        destination.file.sync_all()?;
        // Persist the archive destination BEFORE persisting removal of the live
        // source name. The original inode remains durably reachable on a crash.
        self.file.sync_all()?;
        Ok(())
    }

    fn link_to(&self, name: &str, destination: &Self, target: &str) -> Result<()> {
        use std::os::fd::AsRawFd;
        let name = projection_component(std::ffi::OsStr::new(name))?;
        let target = projection_component(std::ffi::OsStr::new(target))?;
        // SAFETY: both live directory fds and valid components; linkat with
        // flags=0 never follows a symlink or overwrites an existing destination.
        if unsafe { libc::linkat(self.file.as_raw_fd(), name.as_ptr(),
            destination.file.as_raw_fd(), target.as_ptr(), 0) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        destination.file.sync_all()?;
        Ok(())
    }

    fn remove_owned_temp(&self, name: &str) -> Result<()> {
        use std::os::fd::AsRawFd;
        let name = projection_component(std::ffi::OsStr::new(name))?;
        // SAFETY: only an exclusively created transaction temporary component
        // is passed here; unlinkat does not follow the leaf.
        if unsafe { libc::unlinkat(self.file.as_raw_fd(), name.as_ptr(), 0) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        self.file.sync_all()?;
        Ok(())
    }

    fn receipt(&self, receipt: &ProjectionMigrationReceipt) -> Result<()> {
        // Reject a foreign symlink/special file before replacing our receipt.
        let _ = self.read("receipt.json")?;
        let temporary = format!(".receipt-{}.tmp", Uuid::new_v4());
        self.write_new(&temporary, &projection_json_bytes(&serde_json::to_value(receipt)?)?)?;
        self.rename_to(&temporary, self, "receipt.json")
    }
}

#[cfg(unix)]
fn recover_projection_transactions(
    project: &ProjectionDirectory, kbd: &ProjectionDirectory, state: &RuntimeState,
    canonical: &BTreeMap<PathBuf, (String, serde_json::Value)>,
    dry_run: bool,
) -> Result<(Vec<PathBuf>, Vec<ProjectionMigrationFile>)> {
    let Some(archives) = kbd.optional_directory(Path::new("archives/projection-migration"))? else { return Ok((Vec::new(), Vec::new())); };
    let mut receipts = Vec::new();
    let mut pending = Vec::new();
    for name in archives.names()? {
        let text = name.to_str().ok_or_else(|| RuntimeError::InvalidState("invalid projection transaction name".into()))?;
        Uuid::parse_str(text).map_err(|_| RuntimeError::InvalidState("invalid projection transaction identity".into()))?;
        let transaction = archives.directory(Path::new(&name), false)?;
        let Some(bytes) = transaction.read("receipt.json")? else {
            // An interrupted preparation has not moved a source. Leave every
            // byte for audit; a new transaction can safely prepare again.
            continue;
        };
        let mut receipt: ProjectionMigrationReceipt = serde_json::from_slice(&bytes)?;
        projection_source_path(&receipt.source_path)?;
        let relative = PathBuf::from(".kbd-orchestrator/archives/projection-migration").join(&name);
        if receipt.schema_version != "1" || receipt.project_id != state.project_id
            || receipt.phase_id.is_some() != receipt.canonical_sha256.is_some()
            || receipt.archive_path != relative.join("original.json")
            || receipt.displaced_path != relative.join("displaced.json")
            || !matches!(receipt.disposition.as_str(), "adopt" | "archive" | "unknown-phase-archived")
            || !matches!(receipt.state.as_str(), "prepared" | "captured" | "installed" | "archived"
                | "restored" | "conflict-restored" | "not-installed-current-file-preserved")
        {
            return Err(RuntimeError::InvalidState(format!("unrecognized projection transaction preserved at {}", transaction.path.display())));
        }
        if let Some(temporary) = &receipt.canonical_temp {
            let identity = temporary.strip_prefix(".projection-")
                .and_then(|name| name.strip_suffix(".tmp"));
            if identity.and_then(|identity| Uuid::parse_str(identity).ok()).is_none() {
                return Err(RuntimeError::InvalidState("unrecognized projection transaction temporary; originals preserved".into()));
            }
        }
        receipts.push(transaction.path.join("receipt.json"));
        let original = transaction.read("original.json")?.ok_or_else(|| RuntimeError::InvalidState("projection transaction has no durable original".into()))?;
        if projection_sha256(&original) != receipt.original_sha256
            || receipt.archive_sha256 != receipt.original_sha256
        {
            return Err(RuntimeError::InvalidState("projection transaction archive hash mismatch".into()));
        }
        if !matches!(receipt.state.as_str(), "prepared" | "captured") { continue; }
        if receipt.canonical_revision > state.revision
            || receipt.phase_id.as_ref().is_some_and(|id|
                canonical.get(&receipt.source_path).map_or(true, |(expected, _)| expected != id))
        {
            return Err(RuntimeError::InvalidState("pending projection transaction has ambiguous canonical identity; originals preserved".into()));
        }
        let parent = project.directory(receipt.source_path.parent().ok_or(RuntimeError::NotInitialized)?, false)?;
        let current = parent.read("progress.json")?;
        let displaced = transaction.read("displaced.json")?;
        if let Some(displaced) = displaced.as_deref() {
            let hash = projection_sha256(displaced);
            if receipt.displaced_sha256.as_ref().is_some_and(|expected| expected != &hash) {
                return Err(RuntimeError::InvalidState("displaced projection archive hash mismatch".into()));
            }
            receipt.displaced_sha256 = Some(hash);
        }
        if receipt.canonical_sha256.is_some()
            && current.as_deref().map(projection_sha256).as_ref() == receipt.canonical_sha256.as_ref()
        {
            receipt.state = "installed".into();
        } else if receipt.phase_id.is_none() && displaced.is_some() && current.is_none()
            && receipt.displaced_sha256.as_ref() == Some(&receipt.original_sha256)
        {
            // Unknown phases have no canonical replacement. The durable moved
            // source is the complete authorized archive-only transaction.
            receipt.state = "archived".into();
        } else if current.is_none() {
            // Restore the actual moved bytes first. A later fresh plan uses the
            // current authority, never the old transaction's desired revision.
            if !dry_run {
                transaction.link_to(if displaced.is_some() { "displaced.json" } else { "original.json" }, &parent, "progress.json")?;
            }
            receipt.state = "restored".into();
        } else {
            // A current writer's bytes take precedence; keep the transaction as
            // provenance and let the new plan inspect those bytes explicitly.
            receipt.state = "not-installed-current-file-preserved".into();
        }
        if let Some(temporary) = &receipt.canonical_temp {
            if let Some(bytes) = parent.read(temporary)? {
                if Some(projection_sha256(&bytes)).as_ref() != receipt.canonical_sha256.as_ref() {
                    return Err(RuntimeError::InvalidState("transaction temporary changed; actual bytes preserved".into()));
                }
                if !dry_run { parent.remove_owned_temp(temporary)?; }
            }
        }
        pending.push(ProjectionMigrationFile {
            phase_id: receipt.phase_id.clone(), path: project.path.join(&receipt.source_path),
            disposition: match receipt.state.as_str() {
                "installed" => "recover-finalize-install",
                "archived" => "recover-finalize-archive",
                "restored" => "restore-then-replan",
                _ => "preserve-current-and-replan",
            }.into(),
            original_sha256: Some(receipt.original_sha256.clone()),
            canonical_sha256: receipt.canonical_sha256.clone(),
            archive_path: Some(project.path.join(&receipt.archive_path)),
            archive_sha256: Some(receipt.archive_sha256.clone()),
            receipt_path: Some(transaction.path.join("receipt.json")),
        });
        if !dry_run { transaction.receipt(&receipt)?; }
    }
    Ok((receipts, pending))
}

#[cfg(unix)]
fn install_projection_transaction(
    project: &ProjectionDirectory, kbd: &ProjectionDirectory, state: &RuntimeState,
    relative: &Path, original: &[u8], canonical: Option<&[u8]>, row: &mut ProjectionMigrationFile,
) -> Result<()> {
    let archives = kbd.directory(Path::new("archives/projection-migration"), true)?;
    let identity = Uuid::new_v4().to_string();
    let transaction = archives.create_directory(&identity)?;
    let archive_relative = PathBuf::from(".kbd-orchestrator/archives/projection-migration").join(&identity);
    let temporary = canonical.map(|_| format!(".projection-{}.tmp", Uuid::new_v4()));
    transaction.write_new("original.json", original)?;
    let mut receipt = ProjectionMigrationReceipt {
        schema_version: "1".into(), project_id: state.project_id.clone(), run_id: state.run_id.clone(),
        canonical_revision: state.revision, canonical_frontier: state.frontier.clone(),
        last_event_hash: state.last_event_hash.clone(), source_path: relative.to_path_buf(),
        phase_id: row.phase_id.clone(),
        disposition: if canonical.is_some() { row.disposition.clone() } else { "unknown-phase-archived".into() },
        original_sha256: projection_sha256(original),
        canonical_sha256: canonical.map(projection_sha256), archive_sha256: projection_sha256(original),
        archive_path: archive_relative.join("original.json"),
        displaced_path: archive_relative.join("displaced.json"), displaced_sha256: None,
        canonical_temp: temporary.clone(),
        state: "prepared".into(), created_at: Utc::now(),
    };
    // The original and receipt are durable BEFORE the live file can move.
    transaction.receipt(&receipt)?;
    let parent = project.directory(relative.parent().ok_or(RuntimeError::NotInitialized)?, false)?;
    if let (Some(canonical), Some(temporary)) = (canonical, temporary.as_deref()) {
        parent.write_new(temporary, canonical)?;
    }
    if transaction.read("displaced.json")?.is_some() {
        return Err(RuntimeError::InvalidState("projection transaction destination already exists; originals preserved".into()));
    }
    parent.rename_to("progress.json", &transaction, "displaced.json")?;
    let displaced = transaction.read("displaced.json")?.ok_or_else(|| RuntimeError::InvalidState("moved projection is missing".into()))?;
    receipt.displaced_sha256 = Some(projection_sha256(&displaced));
    receipt.state = "captured".into();
    transaction.receipt(&receipt)?;
    if receipt.displaced_sha256.as_ref() != Some(&receipt.original_sha256) {
        // Moving into a private archive captures a concurrent writer's exact
        // bytes too. Restore without overwriting any newly created source.
        transaction.link_to("displaced.json", &parent, "progress.json")?;
        receipt.state = "conflict-restored".into();
        transaction.receipt(&receipt)?;
        return Err(RuntimeError::InvalidState(format!("projection changed during migration; actual bytes restored, originals retained at {}", transaction.path.display())));
    }
    // Hard-link installation is atomic and refuses to overwrite a file that a
    // non-cooperating writer created in the gap. Retry recovers from the receipt.
    if let Some(temporary) = temporary {
        parent.link_to(&temporary, &parent, "progress.json")?;
        parent.remove_owned_temp(&temporary)?;
        receipt.state = "installed".into();
    } else {
        receipt.state = "archived".into();
        row.disposition = "unknown-phase-archived".into();
    }
    transaction.receipt(&receipt)?;
    // The copied original is the stable archive payload. The moved inode also
    // remains in the receipt: a pre-existing writer may still hold it open.
    row.archive_path = Some(project.path.join(&receipt.archive_path));
    row.archive_sha256 = Some(receipt.archive_sha256);
    row.receipt_path = Some(transaction.path.join("receipt.json"));
    Ok(())
}

fn atomic_json(path: &Path, value: &serde_json::Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    atomic_bytes(path, &bytes)
}

fn atomic_text(path: &Path, value: &str) -> Result<()> {
    atomic_bytes(path, value.as_bytes())
}

fn atomic_bytes(path: &Path, value: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or(RuntimeError::NotInitialized)?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("projection"),
        Uuid::new_v4()
    ));
    {
        let mut file = File::create(&temp)?;
        file.write_all(value)?;
        file.sync_all()?;
    }
    crate::platform::replace_file(&temp, path)?;
    crate::platform::sync_directory(parent)?;
    Ok(())
}

fn validate_command_frontier(state: &RuntimeState, envelope: &CommandEnvelope) -> Result<()> {
    if envelope.schema_version == "1" {
        if state.revision != envelope.expected_revision {
            return Err(RuntimeError::RevisionConflict {
                expected: envelope.expected_revision,
                actual: state.revision,
            });
        }
        return Ok(());
    }
    let supplied = envelope.frontier.clone().ok_or_else(|| {
        RuntimeError::InvalidState("command schemaVersion 2 requires frontier".into())
    })?;
    if supplied != state.frontier {
        return Err(RuntimeError::FrontierConflict {
            supplied,
            current: state.frontier.clone(),
        });
    }
    Ok(())
}

/// Prepare an event for a filesystem-free replica. The returned bytes are the
/// exact Ed25519 payload a secure host must sign; private key material never
/// needs to cross the embedding boundary.
pub fn prepare_host_signed_event(
    state: &KbdStateV2,
    replica_id: &str,
    envelope: CommandEnvelope,
    signer_key_id: &str,
    signer_public_key: &str,
) -> Result<(Event, Vec<u8>)> {
    if replica_id.trim().is_empty() {
        return Err(RuntimeError::InvalidState(
            "replicaId must not be empty".into(),
        ));
    }
    if envelope.schema_version != EVENT_SCHEMA_VERSION {
        return Err(RuntimeError::InvalidState(format!(
            "embedded replicas require command schemaVersion {EVENT_SCHEMA_VERSION}"
        )));
    }
    if envelope.command_id.trim().is_empty() {
        return Err(RuntimeError::InvalidState(
            "commandId must not be empty".into(),
        ));
    }
    if envelope.project_id != state.project_id {
        return Err(RuntimeError::ProjectMismatch {
            supplied: envelope.project_id,
            current: state.project_id.clone(),
        });
    }
    if state.command_revisions.contains_key(&envelope.command_id) {
        return Err(RuntimeError::DuplicateCommand(envelope.command_id));
    }
    if envelope.run_id != state.run_id {
        return Err(RuntimeError::RunMismatch {
            supplied: envelope.run_id,
            current: state.run_id.clone(),
        });
    }
    validate_command_frontier(state, &envelope)?;
    validate_claim_write(state, &envelope.actor, &envelope.command)?;
    validate_replica_write_state(state, &envelope.actor, &envelope.command)?;
    if let CommandKind::PhaseSupersedeExit { phase_id, .. } = &envelope.command {
        return Err(RuntimeError::PhaseCloseRefused { phase_id: phase_id.clone(),
            reason: "supersede-exit requires a host with the bound snapshot and evidence".into() });
    }
    if let CommandKind::StartFrozenRepair { gate, .. } = &envelope.command {
        if let (Some(phase), Some((id, command))) = (
            gate.phase_id.as_deref(),
            gate.scope.strip_prefix("scenario:").and_then(|s| s.split_once(':')),
        ) {
            if frozen_repair::replaced_control(state, phase, id, command).is_some() {
                return Err(RuntimeError::InvalidState(
                    "control repair requires a host with the original checker inputs".into(),
                ));
            }
        }
    }
    // A filesystem-free replica cannot hash the evidence sources, so it
    // cannot admit a PASS closure.
    if let CommandKind::PhaseClose { phase_id, closure } = &envelope.command {
        evidence_admission::admit_close(state, phase_id, closure, None)?;
    }
    let kind = prepare_command_event(state, &envelope.actor, &envelope.command)?;
    let run_id = command_event_run_id(state, &envelope.command).to_owned();
    let replica_head = state.replica_heads.get(replica_id);
    let mut event = Event {
        schema_version: EVENT_SCHEMA_VERSION.into(),
        project_id: state.project_id.clone(),
        replica_id: replica_id.into(),
        run_id,
        event_id: Uuid::new_v4().to_string(),
        command_id: Some(envelope.command_id),
        revision: state.frontier.derived_revision().saturating_add(1),
        expected_revision: state.revision,
        lamport: state.frontier.next_lamport(replica_id),
        frontier: state.frontier.clone(),
        causal_parent: replica_head.map(|head| head.event_id.clone()),
        actor_id: envelope.actor.id.clone(),
        actor: envelope.actor,
        timestamp: Utc::now(),
        kind,
        previous_hash: replica_head.map(|head| head.integrity_hash.clone()),
        migration_provenance: None,
        integrity_hash: String::new(),
        signer_key_id: None,
        signer_public_key: None,
        signature: None,
    };
    let bytes = event.prepare_host_signature(signer_key_id, signer_public_key)?;
    Ok((event, bytes))
}

fn validate_replica_write_state(
    state: &RuntimeState,
    actor: &Actor,
    command: &CommandKind,
) -> Result<()> {
    let Some(scope) = command_scope(command) else {
        return Ok(());
    };
    let now = Utc::now();
    if let Some(claim) = state.claims.values().find(|claim| {
        claim.mode == ClaimMode::Exclusive
            && claim.holder_id != actor.id
            && claim.active_at(now)
            && scopes_intersect(&claim.scope, &scope)
    }) {
        return Err(RuntimeError::ReplicaRebaseRequired {
            scope: claim.scope.clone(),
            winner_event_id: claim.acquired_event_id.clone(),
            frontier: state.frontier.clone(),
        });
    }
    if let Some(conflict) = state.conflicts.values().find(|conflict| {
        conflict.resolved_by_event_id.is_none()
            && matches!(
                conflict.kind,
                ConflictKind::Lifecycle | ConflictKind::ActivePath | ConflictKind::Completion
            )
            && scopes_intersect(&conflict.slot, &scope)
    }) {
        return Err(RuntimeError::ReplicaRebaseRequired {
            scope,
            winner_event_id: conflict.winner_event_id.clone(),
            frontier: state.frontier.clone(),
        });
    }
    Ok(())
}

struct TemporaryGitIndex(PathBuf);

impl Drop for TemporaryGitIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let mut lock = self.0.as_os_str().to_owned();
        lock.push(".lock");
        let _ = fs::remove_file(PathBuf::from(lock));
    }
}

fn git_plumbing(
    root: &Path,
    arguments: &[&str],
    stdin: Option<&[u8]>,
    index_path: Option<&Path>,
) -> Result<String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(root).args(arguments);
    command
        .env("GIT_AUTHOR_NAME", "Prometheus KBD Audit")
        .env("GIT_AUTHOR_EMAIL", "kbd-audit@localhost")
        .env("GIT_COMMITTER_NAME", "Prometheus KBD Audit")
        .env("GIT_COMMITTER_EMAIL", "kbd-audit@localhost");
    if let Some(index_path) = index_path {
        command.env("GIT_INDEX_FILE", index_path);
    }
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        RuntimeError::InvalidState(format!("cannot run git {}: {error}", arguments.join(" ")))
    })?;
    if let Some(bytes) = stdin {
        child
            .stdin
            .take()
            .ok_or_else(|| RuntimeError::InvalidState("git stdin was unavailable".into()))?
            .write_all(bytes)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(RuntimeError::InvalidState(format!(
            "git {} failed: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map(|value| value.trim().to_owned())
        .map_err(|error| {
            RuntimeError::InvalidState(format!("git returned non-UTF-8 output: {error}"))
        })
}

fn git_plumbing_optional(
    root: &Path,
    arguments: &[&str],
    index_path: Option<&Path>,
) -> Result<Option<String>> {
    let mut command = Command::new("git");
    command.arg("-C").arg(root).args(arguments);
    if let Some(index_path) = index_path {
        command.env("GIT_INDEX_FILE", index_path);
    }
    let output = command.output().map_err(|error| {
        RuntimeError::InvalidState(format!("cannot run git {}: {error}", arguments.join(" ")))
    })?;
    if !output.status.success() {
        return Ok(None);
    }
    String::from_utf8(output.stdout)
        .map(|value| Some(value.trim().to_owned()))
        .map_err(|error| {
            RuntimeError::InvalidState(format!("git returned non-UTF-8 output: {error}"))
        })
}

fn git_stdout(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn git_success(root: &Path, arguments: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .is_ok_and(|output| output.status.success())
}

fn validate_claim_write(state: &RuntimeState, actor: &Actor, command: &CommandKind) -> Result<()> {
    let Some(command_scope) = command_scope(command) else {
        return Ok(());
    };
    for conflict in state
        .conflicts
        .values()
        .filter(|conflict| conflict.kind == ConflictKind::Claim)
    {
        let winner = conflict
            .candidates
            .iter()
            .find(|candidate| candidate.event_id == conflict.winner_event_id);
        let winner_holder = winner
            .and_then(|candidate| candidate.value.get("payload"))
            .and_then(|payload| payload.get("holderId"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        for candidate in &conflict.candidates {
            let payload = candidate.value.get("payload");
            let holder = payload
                .and_then(|payload| payload.get("holderId"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&candidate.actor_id);
            let scope = payload
                .and_then(|payload| payload.get("scope"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            if candidate.event_id != conflict.winner_event_id
                && holder == actor.id
                && scopes_intersect(scope, &command_scope)
            {
                return Err(RuntimeError::ClaimBlocked {
                    scope: scope.to_string(),
                    holder_id: winner_holder.to_string(),
                    frontier: state.frontier.clone(),
                });
            }
        }
    }
    Ok(())
}

fn scopes_intersect(left: &str, right: &str) -> bool {
    left == right
        || right
            .strip_prefix(left)
            .is_some_and(|suffix| suffix.starts_with('/'))
        || left
            .strip_prefix(right)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn command_scope(command: &CommandKind) -> Option<String> {
    Some(match command {
        CommandKind::ClaimAcquire { .. }
        | CommandKind::ClaimRenew { .. }
        | CommandKind::ClaimRelease { .. }
        | CommandKind::ConflictResolve { .. }
        | CommandKind::DeviceEnroll { .. }
        | CommandKind::DeviceRevoke { .. }
        | CommandKind::DeviceRotate { .. }
        | CommandKind::OperatorGrant { .. } => return None,
        CommandKind::RunStart { .. }
        | CommandKind::Pause { .. }
        | CommandKind::Cancel { .. }
        | CommandKind::LifecycleTransition { .. }
        | CommandKind::Resume { .. }
        | CommandKind::PlanRevise { .. }
        | CommandKind::FreezeValidation { .. } => "singleton:lifecycle".into(),
        CommandKind::ActivePathSet { .. }
        | CommandKind::AuthorizeFocusedValidation { .. }
        | CommandKind::RecoverFocusedValidation { .. } => {
            "singleton:active_path".into()
        }
        CommandKind::PhaseDefine { phase } => format!("phase:{}", phase.id),
        CommandKind::PhaseTransition { phase_id, .. } => format!("phase:{phase_id}"),
        CommandKind::StageEnter { phase_id, stage } => {
            format!("phase:{phase_id}/stage:{}", stage.id)
        }
        CommandKind::StageTransition {
            phase_id, stage_id, ..
        } => format!("phase:{phase_id}/stage:{stage_id}"),
        CommandKind::ChangeRegister { phase_id, change } => {
            format!("phase:{phase_id}/change:{}", change.id)
        }
        CommandKind::ChangeRepairIdentity { phase_id, .. } => format!("phase:{phase_id}"),
        CommandKind::ChangeTransition {
            phase_id,
            change_id,
            ..
        } => format!("phase:{phase_id}/change:{change_id}"),
        CommandKind::TaskRegister {
            phase_id,
            change_id,
            task,
        } => format!("phase:{phase_id}/change:{change_id}/task:{}", task.id),
        CommandKind::TaskTransition {
            phase_id,
            change_id,
            task_id,
            ..
        }
        | CommandKind::TaskReconcileCompleted {
            phase_id,
            change_id,
            task_id,
            ..
        } => format!("phase:{phase_id}/change:{change_id}/task:{task_id}"),
        CommandKind::CompletionSet { dimension, .. } => format!("completion:{dimension:?}"),
        CommandKind::DecisionRecord { decision } => format!("decision:{}", decision.id),
        CommandKind::BlockerRecord { blocker } => format!("blocker:{}", blocker.id),
        CommandKind::BlockerClear { blocker_id, .. } => format!("blocker:{blocker_id}"),
        CommandKind::BoundaryReceiptRecord { receipt } => format!(
            "boundary:{:?}:{:?}:{}",
            receipt.boundary, receipt.edge, receipt.subject
        ),
        CommandKind::GateStart { gate } | CommandKind::StartFrozenRepair { gate, .. } => {
            format!("gate:{}", gate.scope)
        }
        CommandKind::GateFinish { receipt }
        | CommandKind::FinishObservedValidation { receipt, .. }
            | CommandKind::FinishFocusedValidation { receipt, .. } => format!("gate:{}", receipt.scope),
        CommandKind::SubmodulePinSet { pin } => format!("submodule:{}", pin.path),
        CommandKind::ScenarioAdmit { phase_id, .. } | CommandKind::ScenarioClose { phase_id, .. }
        | CommandKind::PhaseScenarioContractBind { phase_id, .. }
            | CommandKind::PhaseContractBind { phase_id, .. }
        | CommandKind::PhaseSupersedeExit { phase_id, .. }
            | CommandKind::PhaseClose { phase_id, .. } => format!("phase:{phase_id}"),
        CommandKind::PhaseSuccessorStart {
            predecessor_phase_id,
            ..
        } => format!("phase:{predecessor_phase_id}"),
    })
}

fn command_event_run_id<'a>(state: &'a RuntimeState, command: &'a CommandKind) -> &'a str {
    match command {
        CommandKind::RunStart { run_id, .. } => run_id,
        _ => &state.run_id,
    }
}

fn prepare_command_event(
    state: &RuntimeState,
    actor: &Actor,
    command: &CommandKind,
) -> Result<EventKind> {
    let require_reason = |reason: &str| {
        if reason.trim().is_empty() {
            Err(RuntimeError::ReasonRequired)
        } else {
            Ok(())
        }
    };
    let kind = match command {
        CommandKind::RunStart {
            run_id,
            reason,
            exact_next_work,
        } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may start a successor run".into(),
                ));
            }
            require_reason(reason)?;
            if !state.lifecycle.is_terminal() {
                return Err(RuntimeError::InvalidState(
                    "successor run requires a terminal lifecycle".into(),
                ));
            }
            guard_focused_rollover(state)?;
            if run_id.trim().is_empty() || run_id == &state.run_id {
                return Err(RuntimeError::InvalidState(
                    "successor runId must be non-empty and differ from the current runId".into(),
                ));
            }
            if state.conflicts.values().any(|conflict| {
                conflict.kind == ConflictKind::Lifecycle && conflict.resolved_by_event_id.is_none()
            }) {
                return Err(RuntimeError::InvalidState(
                    "resolve lifecycle conflicts before starting a successor run".into(),
                ));
            }
            EventKind::RunInitialized {
                initial_state: LifecycleState::Ready,
                exact_next_work: exact_next_work.clone(),
                plan_revision: 1,
                previous_run_id: Some(state.run_id.clone()),
                reason: Some(reason.clone()),
            }
        }
        CommandKind::Pause { checkpoint } => {
            require_reason(&checkpoint.reason)?;
            let mut checkpoint = checkpoint.clone();
            checkpoint.previous_state = state.lifecycle.clone();
            checkpoint.plan_revision = state.plan_revision;
            EventKind::PauseCheckpointed { checkpoint }
        }
        CommandKind::Cancel { reason } => {
            require_reason(reason)?;
            EventKind::LifecycleTransition {
                from: state.lifecycle.clone(),
                to: LifecycleState::Cancelled,
                reason: reason.clone(),
            }
        }
        CommandKind::LifecycleTransition { to, reason } => {
            require_reason(reason)?;
            EventKind::LifecycleTransition {
                from: state.lifecycle.clone(),
                to: to.clone(),
                reason: reason.clone(),
            }
        }
        CommandKind::Resume { plan_revision } => {
            if *plan_revision != state.plan_revision {
                return Err(RuntimeError::PlanRevision {
                    supplied: *plan_revision,
                    current: state.plan_revision,
                });
            }
            EventKind::LifecycleTransition {
                from: state.lifecycle.clone(),
                to: LifecycleState::Running,
                reason: format!("resume plan revision {plan_revision}"),
            }
        }
        CommandKind::PlanRevise {
            reason,
            exact_next_work,
        } => {
            require_reason(reason)?;
            EventKind::PlanRevised {
                from_revision: state.plan_revision,
                to_revision: state.plan_revision + 1,
                reason: reason.clone(),
                superseded_next_work: state.exact_next_work.clone(),
                exact_next_work: exact_next_work.clone(),
            }
        }
        CommandKind::PhaseDefine { phase } => {
            phase_closure::admit_phase_define(phase)?;
            EventKind::PhaseDefined {
                phase: phase.clone(),
            }
        }
        CommandKind::PhaseTransition { phase_id, to } => {
            let phase =
                state
                    .phases
                    .get(phase_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "phase",
                        id: phase_id.clone(),
                    })?;
            EventKind::PhaseTransitioned {
                phase_id: phase_id.clone(),
                from: phase.status.clone(),
                to: to.clone(),
            }
        }
        CommandKind::StageEnter { phase_id, stage } => EventKind::StageEntered {
            phase_id: phase_id.clone(),
            stage: stage.clone(),
        },
        CommandKind::StageTransition {
            phase_id,
            stage_id,
            to,
        } => {
            let stage = state
                .phases
                .get(phase_id)
                .and_then(|phase| phase.stages.get(stage_id))
                .ok_or_else(|| RuntimeError::WorkItemNotFound {
                    kind: "stage",
                    id: stage_id.clone(),
                })?;
            EventKind::StageTransitioned {
                phase_id: phase_id.clone(),
                stage_id: stage_id.clone(),
                from: stage.status.clone(),
                to: to.clone(),
            }
        }
        CommandKind::ChangeRegister { phase_id, change } => {
            change_identity::admit_registration(state, phase_id, change)?;
            EventKind::ChangeRegistered { phase_id: phase_id.clone(), change: change.clone() }
        },
        CommandKind::ChangeRepairIdentity { phase_id, repair } => {
            validation_freeze::guard_identity_repair(state)?;
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState("change identity repair requires signed operator authority".into()));
            }
            phase_closure::guard_work(state, phase_id, None)?;
            EventKind::ChangeIdentityRepaired { repair: change_identity::prepare(state, phase_id, repair)? }
        }
        CommandKind::ChangeTransition {
            phase_id,
            change_id,
            to,
        } => {
            let change = state
                .phases
                .get(phase_id)
                .and_then(|phase| phase.changes.get(change_id))
                .ok_or_else(|| RuntimeError::WorkItemNotFound {
                    kind: "change",
                    id: change_id.clone(),
                })?;
            EventKind::ChangeTransitioned {
                phase_id: phase_id.clone(),
                change_id: change_id.clone(),
                from: change.status.clone(),
                to: to.clone(),
            }
        }
        CommandKind::TaskRegister {
            phase_id,
            change_id,
            task,
        } => EventKind::TaskRegistered {
            phase_id: phase_id.clone(),
            change_id: change_id.clone(),
            task: task.clone(),
        },
        CommandKind::TaskTransition {
            phase_id,
            change_id,
            task_id,
            to,
            summary,
        } => {
            let from = state
                .phases
                .get(phase_id)
                .and_then(|phase| phase.changes.get(change_id))
                .and_then(|change| change.tasks.get(task_id))
                .map(|task| task.status.clone())
                .ok_or_else(|| RuntimeError::WorkItemNotFound {
                    kind: "task",
                    id: task_id.clone(),
                })?;
            EventKind::TaskTransitioned {
                phase_id: phase_id.clone(),
                change_id: change_id.clone(),
                task_id: task_id.clone(),
                from,
                to: to.clone(),
                summary: summary.clone(),
            }
        }
        CommandKind::TaskReconcileCompleted { .. } => {
            return Err(RuntimeError::ScopeAuthority(
                "task handoff reconciliation requires the authoritative project evidence host".into(),
            ));
        }
        CommandKind::ActivePathSet {
            active_path,
            exact_next_work,
        } => EventKind::ActivePathChanged {
            active_path: active_path.clone(),
            exact_next_work: exact_next_work.clone(),
        },
        CommandKind::CompletionSet {
            dimension,
            completion,
        } => EventKind::CompletionUpdated {
            dimension: *dimension,
            completion: completion.clone(),
        },
        CommandKind::DecisionRecord { decision } => {
            let mut decision = decision.clone();
            decision.plan_revision = state.plan_revision;
            EventKind::DecisionRecorded { decision }
        }
        CommandKind::BlockerRecord { blocker } => EventKind::BlockerRecorded {
            blocker: blocker.clone(),
        },
        CommandKind::BlockerClear {
            blocker_id,
            resolution,
        } => EventKind::BlockerCleared {
            blocker_id: blocker_id.clone(),
            resolution: resolution.clone(),
        },
        CommandKind::BoundaryReceiptRecord { receipt } => {
            if receipt.boundary == BoundaryKind::Zeespec {
                return Err(RuntimeError::InvalidState(
                    "zeespec boundaries were retired in 1.12; legacy receipts replay only".into(),
                ));
            }
            if receipt.source_revision != state.revision {
                return Err(RuntimeError::RevisionConflict {
                    expected: receipt.source_revision,
                    actual: state.revision,
                });
            }
            EventKind::BoundaryReceiptRecorded {
                receipt: receipt.clone(),
            }
        }
        CommandKind::FreezeValidation {
            membership_sha256,
            reason,
        } => EventKind::ValidationFrozen {
            freeze: validation_freeze::prepare(state, actor, membership_sha256, reason)?,
        },
        CommandKind::RecoverFocusedValidation { .. } => {
            return Err(RuntimeError::ScopeAuthority(
                "focused prerequisite recovery must be verified on the authority host".into(),
            ));
        }
        CommandKind::AuthorizeFocusedValidation { authority, snapshot } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::ScopeAuthority(
                    "focused validation authorization requires an active enrolled operator".into(),
                ));
            }
            EventKind::FocusedValidationAuthorized {
                grant: focused_validation::prepare_grant(state, authority, snapshot)?,
            }
        }
        CommandKind::GateStart { gate } | CommandKind::StartFrozenRepair { gate, .. } => {
            if gate.source_revision != state.revision {
                return Err(RuntimeError::RevisionConflict {
                    expected: gate.source_revision,
                    actual: state.revision,
                });
            }
            if let CommandKind::StartFrozenRepair { proof, .. } = command {
                EventKind::FrozenRepairGateStarted {
                    gate: gate.clone(),
                    proof: proof.clone(),
                }
            } else {
                frozen_repair::guard_ordinary_start(state, gate)?;
                EventKind::GateStarted { gate: gate.clone() }
            }
        }
        CommandKind::GateFinish { receipt } => {
            if receipt.scope.starts_with("focused:") {
                return Err(RuntimeError::InvalidState(
                    "focused gates require typed settlement of a reserved child".into(),
                ));
            }
            EventKind::GateFinished {
                receipt: receipt.clone(),
            }
        }
        CommandKind::ScenarioAdmit{..}|CommandKind::ScenarioClose{..}=>return Err(RuntimeError::InvalidState("scenario admission requires the authority host".into())),
        CommandKind::FinishObservedValidation{receipt,observed_child,capture}=>EventKind::ObservedValidationFinished {
            receipt:receipt.clone(),observed_child:observed_child.clone(),capture:capture.clone()
        },
        CommandKind::FinishFocusedValidation {
            receipt,
            observed_child,
        } => EventKind::FocusedValidationFinished {
            receipt: receipt.clone(),
            observed_child: observed_child.clone(),
        },
        CommandKind::DeviceEnroll { device } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may enroll a device".into(),
                ));
            }
            EventKind::DeviceEnrolled {
                device: device.clone(),
            }
        }
        CommandKind::DeviceRevoke { key_id, reason } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may revoke a device".into(),
                ));
            }
            require_reason(reason)?;
            EventKind::DeviceRevoked {
                key_id: key_id.clone(),
                reason: reason.clone(),
            }
        }
        CommandKind::DeviceRotate {
            previous_key_id,
            replacement,
        } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may rotate a device key".into(),
                ));
            }
            EventKind::DeviceKeyRotated {
                previous_key_id: previous_key_id.clone(),
                replacement: replacement.clone(),
            }
        }
        CommandKind::OperatorGrant { key_id } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may grant operator authority".into(),
                ));
            }
            EventKind::OperatorGranted {
                key_id: key_id.clone(),
            }
        }
        CommandKind::ConflictResolve {
            conflict_id,
            winner_event_id,
            reason,
        } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only an operator may resolve a conflict".into(),
                ));
            }
            require_reason(reason)?;
            let conflict =
                state
                    .conflicts
                    .get(conflict_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "conflict",
                        id: conflict_id.clone(),
                    })?;
            if !conflict
                .candidates
                .iter()
                .any(|candidate| candidate.event_id == *winner_event_id)
            {
                return Err(RuntimeError::InvalidState(format!(
                    "event {winner_event_id} is not a candidate for conflict {conflict_id}"
                )));
            }
            EventKind::ConflictResolved {
                conflict_id: conflict_id.clone(),
                winner_event_id: winner_event_id.clone(),
                reason: reason.clone(),
            }
        }
        CommandKind::ClaimAcquire {
            scope,
            mode,
            ttl_seconds,
            holder_id,
        } => {
            validate_claim_ttl(*ttl_seconds)?;
            if scope.trim().is_empty() || holder_id.trim().is_empty() {
                return Err(RuntimeError::InvalidState(
                    "claim scope and holderId must not be empty".into(),
                ));
            }
            if holder_id != &actor.id {
                return Err(RuntimeError::InvalidState(
                    "claim holderId must match actor.id".into(),
                ));
            }
            let now = Utc::now();
            if let Some(existing) = state.claims.values().find(|claim| {
                claim.scope == *scope
                    && claim.holder_id != *holder_id
                    && claim.active_at(now)
                    && (*mode == ClaimMode::Exclusive || claim.mode == ClaimMode::Exclusive)
            }) {
                return Err(RuntimeError::ClaimBlocked {
                    scope: scope.clone(),
                    holder_id: existing.holder_id.clone(),
                    frontier: state.frontier.clone(),
                });
            }
            let monotonic_token = state
                .claims
                .values()
                .filter(|claim| claim.scope == *scope)
                .map(|claim| claim.monotonic_token)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            EventKind::ClaimAcquired {
                claim_id: Uuid::new_v4().to_string(),
                scope: scope.clone(),
                holder_id: holder_id.clone(),
                mode: *mode,
                expires_at: now + chrono::Duration::seconds(*ttl_seconds as i64),
                monotonic_token,
            }
        }
        CommandKind::ClaimRenew {
            claim_id,
            ttl_seconds,
        } => {
            validate_claim_ttl(*ttl_seconds)?;
            let claim =
                state
                    .claims
                    .get(claim_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "claim",
                        id: claim_id.clone(),
                    })?;
            if claim.released {
                return Err(RuntimeError::InvalidState(format!(
                    "claim {claim_id} is already released"
                )));
            }
            if claim.holder_id != actor.id && actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only the claim holder or an operator may renew a claim".into(),
                ));
            }
            EventKind::ClaimRenewed {
                claim_id: claim_id.clone(),
                expires_at: Utc::now() + chrono::Duration::seconds(*ttl_seconds as i64),
                monotonic_token: claim.monotonic_token.saturating_add(1),
            }
        }
        CommandKind::ClaimRelease { claim_id } => {
            let claim =
                state
                    .claims
                    .get(claim_id)
                    .ok_or_else(|| RuntimeError::WorkItemNotFound {
                        kind: "claim",
                        id: claim_id.clone(),
                    })?;
            if claim.holder_id != actor.id && actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "only the claim holder or an operator may release a claim".into(),
                ));
            }
            EventKind::ClaimReleased {
                claim_id: claim_id.clone(),
                monotonic_token: claim.monotonic_token.saturating_add(1),
            }
        }
        CommandKind::SubmodulePinSet { pin } => {
            if actor.kind != ActorKind::Operator {
                return Err(RuntimeError::InvalidState(
                    "submodule pins are parent-owned and require an operator actor".into(),
                ));
            }
            EventKind::SubmodulePinRecorded { pin: pin.clone() }
        }
        CommandKind::PhaseScenarioContractBind{phase_id,binding,authority,snapshot}=>{
            if actor.kind!=ActorKind::Operator{return Err(RuntimeError::ScopeAuthority("scenario adoption requires operator".into()));}
            scenario_admission::prepare_binding(state,phase_id,binding,authority.as_ref(),snapshot)?
        }
        CommandKind::PhaseContractBind {
            phase_id,
            binding,
            authority,
        } => phase_closure::prepare_bind(state, phase_id, binding, authority.as_ref())?,
        CommandKind::PhaseSupersedeExit { phase_id, authority } => {
            operator_exit::prepare(state, phase_id, authority)?
        }
        CommandKind::PhaseClose { phase_id, closure } => {
            phase_closure::prepare_close(state, phase_id, closure)?
        }
        CommandKind::PhaseSuccessorStart {
            predecessor_phase_id,
            successor_phase_id,
            title,
            slug,
            exact_next_work,
            authority,
        } => phase_closure::prepare_successor(
            state,
            predecessor_phase_id,
            successor_phase_id,
            title,
            slug.as_deref(),
            exact_next_work.as_ref(),
            authority,
        )?,
    };
    validation_freeze::guard_membership(state, &kind)?;
    Ok(kind)
}

fn guard_focused_rollover(state: &RuntimeState) -> Result<()> {
    if state.focused_gate_workers.is_empty() {
        Ok(())
    } else {
        Err(RuntimeError::InvalidState(
            "settle outstanding focused gate starts before beginning a successor run".into(),
        ))
    }
}

fn focused_worker<'a>(state: &RuntimeState, event: &'a Event) -> Result<&'a str> {
    if event.actor.kind == ActorKind::Harness
        && event.project_id == state.project_id
        && event.run_id == state.run_id
        && event.schema_version != "1"
    {
        if let Some(key) = event
            .signer_key_id
            .as_deref()
            .filter(|key| authority::SignerRequirement::ActiveDevice.accepts(state, key))
        {
            return Ok(key);
        }
    }
    Err(RuntimeError::InvalidState(
        "focused gate execution requires a signed harness event from a current enrolled device".into(),
    ))
}

fn validate_focused_settlement(
    state: &RuntimeState,
    event: &Event,
    worker: &str,
    receipt: &GateReceipt,
    observed: &FocusedChildDisposition,
) -> Result<()> {
    let terminal = match observed.outcome.as_str() {
        "exited" => observed.exit_code.is_some_and(|code| code >= 0) && observed.signal.is_none(),
        "signalled" => {
            observed.exit_code.is_none() && observed.signal.is_some_and(|signal| signal > 0)
        }
        "not-started" => observed.exit_code.is_none() && observed.signal.is_none(),
        _ => false,
    };
    if observed.gate_id != receipt.gate_id || !terminal {
        return Err(RuntimeError::InvalidState(
            "focused gate settlement requires a matching terminal child observation".into(),
        ));
    }
    if receipt.outcome == GateOutcome::Blocked {
        validation_freeze::require_operator(state, event, "focused gate abandonment")?;
        return validate_focused_abandonment(receipt);
    }
    if focused_worker(state, event)? != worker {
        return Err(RuntimeError::InvalidState(
            "focused gate settlement requires the same enrolled device that reserved this gate".into(),
        ));
    }
    if receipt.exit_code != observed.exit_code
        || (receipt.outcome == GateOutcome::Passed && observed.exit_code != Some(0))
    {
        return Err(RuntimeError::InvalidState(
            "focused gate receipt must agree with the observed exit code, and passing requires zero".into(),
        ));
    }
    Ok(())
}

fn validate_focused_abandonment(receipt: &GateReceipt) -> Result<()> {
    let observed = receipt
        .summary
        .strip_prefix("abandoned: ")
        .and_then(|summary| summary.strip_suffix(']'))
        .and_then(|summary| summary.rsplit_once(" [observed-child-sha256:"));
    if receipt.exit_code.is_some()
        || !observed.is_some_and(|(reason, digest)| {
            !reason.trim().is_empty()
                && digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
    {
        return Err(RuntimeError::InvalidState(
            "focused gate abandonment requires an observed terminal child evidence SHA-256".into(),
        ));
    }
    Ok(())
}

fn validate_claim_ttl(ttl_seconds: u64) -> Result<()> {
    if !(1..=86_400).contains(&ttl_seconds) {
        return Err(RuntimeError::InvalidState(
            "claim TTL must be between 1 and 86400 seconds".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn actor(kind: ActorKind, harness: &str) -> Actor {
        Actor {
            kind,
            id: harness.into(),
            device: format!("device-{harness}"),
            harness: harness.into(),
            session: format!("session-{harness}"),
        }
    }

    fn authority_state(mut state: RuntimeState) -> RuntimeState {
        state.replica_view = None;
        state
    }

    #[test]
    fn replay_is_deterministic_and_integrity_checked() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let state = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let running = runtime
            .transition(
                actor(ActorKind::Harness, "codex"),
                state.revision,
                LifecycleState::Running,
                "begin",
            )
            .unwrap();
        assert_eq!(running, runtime.replay().unwrap());
    }

    #[test]
    fn workflow_events_reconstruct_exact_position_and_commands_are_idempotent() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let context = |state: &RuntimeState, command_id: &str| MutationContext {
            expected_revision: state.revision,
            command_id: command_id.into(),
        };
        let phase = runtime
            .define_phase(
                actor(ActorKind::Harness, "codex"),
                context(&initialized, "define-phase"),
                Phase {
                    id: "phase-1".into(),
                    slug: "phase-1".into(),
                    title: "Production convergence".into(),
                    parent_phase_id: None,
                    status: WorkStatus::InProgress,
                    stages: BTreeMap::new(),
                    changes: BTreeMap::new(),
                    legacy_completion_baseline: None,
                    outcome_first: false,
                    outcome: None,
                    legacy_read_only: false,
                },
            )
            .unwrap();
        let change = runtime
            .register_change(
                actor(ActorKind::Harness, "codex"),
                context(&phase, "register-change"),
                "phase-1",
                Change {
                    id: "change-1".into(),
                    title: "Canonical authority".into(),
                    sequence: 0,
                    status: WorkStatus::Pending,
                    depends_on: Vec::new(),
                    implementation_status: WorkStatus::Pending,
                    tasks: BTreeMap::new(),
                },
            )
            .unwrap();
        let registered = runtime
            .register_task(
                actor(ActorKind::Harness, "codex"),
                context(&change, "register-task"),
                "phase-1",
                "change-1",
                Task {
                    id: "task-1".into(),
                    title: "Persist task state".into(),
                    sequence: 0,
                    status: WorkStatus::Pending,
                    summary: None,
                },
            )
            .unwrap();
        let started = runtime
            .transition_task(
                actor(ActorKind::Harness, "codex"),
                context(&registered, "start-task"),
                "phase-1",
                "change-1",
                "task-1",
                WorkStatus::InProgress,
                None,
            )
            .unwrap();
        let completed = runtime
            .transition_task(
                actor(ActorKind::Harness, "codex"),
                context(&started, "complete-task"),
                "phase-1",
                "change-1",
                "task-1",
                WorkStatus::Complete,
                Some("stored in the canonical journal".into()),
            )
            .unwrap();
        let positioned = runtime
            .set_active_path(
                actor(ActorKind::Harness, "codex"),
                context(&completed, "position"),
                ActivePath {
                    phase_path: vec!["phase-1".into()],
                    phase_id: Some("phase-1".into()),
                    stage_id: None,
                    change_id: Some("change-1".into()),
                    task_id: Some("task-1".into()),
                    commit: None,
                },
                Some("start durable storage".into()),
            )
            .unwrap();
        let before_retry = runtime.events().unwrap().len();
        let original = runtime
            .append_command(
                actor(ActorKind::Harness, "codex"),
                completed.revision,
                "position",
                EventKind::ActivePathChanged {
                    active_path: ActivePath::default(),
                    exact_next_work: None,
                },
            )
            .unwrap();
        assert_eq!(original, positioned);
        assert_eq!(runtime.events().unwrap().len(), before_retry);
        assert_eq!(
            positioned
                .phases
                .get("phase-1")
                .unwrap()
                .changes
                .get("change-1")
                .unwrap()
                .implementation_status,
            WorkStatus::Complete
        );
        assert_eq!(
            positioned
                .completion
                .get(&CompletionDimension::Implementation)
                .unwrap()
                .completed,
            1
        );
    }

    #[test]
    fn schema_v2_events_are_canonical_signed_and_reject_unknown_signers() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let running = runtime
            .transition(
                actor(ActorKind::Harness, "codex"),
                initialized.revision,
                LifecycleState::Running,
                "begin",
            )
            .unwrap();
        let events = runtime.events().unwrap();
        assert_eq!(events[0].schema_version, "2");
        assert_eq!(events[0].replica_id, runtime.replica_id());
        assert_eq!(events[0].lamport, 1);
        assert!(events[0].frontier.is_empty());
        assert_eq!(events[0].actor_id, events[0].actor.id);
        assert_eq!(events[1].lamport, 2);
        assert_eq!(events[1].frontier.lamport(runtime.replica_id()), 1);
        assert_eq!(running.frontier.lamport(runtime.replica_id()), 2);
        assert_eq!(running.revision, running.frontier.derived_revision());
        assert!(events[0].signature.is_some());
        assert_eq!(initialized.devices.len(), 1);

        let mut forged = events[1].clone();
        forged.event_id = Uuid::new_v4().to_string();
        forged.command_id = Some(Uuid::new_v4().to_string());
        let unknown = DeviceSigner::generate();
        forged.seal(&unknown).unwrap();
        assert!(matches!(
            replay_events(&[events[0].clone(), forged]),
            Err(RuntimeError::UnknownSigner(_))
        ));

        let mut tampered = events;
        tampered[1].actor.harness = "claude".into();
        assert!(matches!(
            replay_events(&tampered),
            Err(RuntimeError::Signature { .. }) | Err(RuntimeError::Integrity { .. })
        ));
        assert_eq!(running.devices.len(), 1);

        let mut audit = Vec::new();
        assert_eq!(runtime.export_signed_audit(&mut audit).unwrap(), 2);
        let lines = std::str::from_utf8(&audit)
            .unwrap()
            .lines()
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        let exported = lines
            .iter()
            .map(|line| serde_json::from_str::<Event>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(replay_events(&exported).unwrap(), authority_state(running));

        #[cfg(unix)]
        assert_eq!(
            fs::metadata(runtime.device_key_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }

    #[test]
    fn git_audit_export_preserves_worktree_and_detects_chain_tampering() {
        let project = tempdir().unwrap();
        assert!(Command::new("git")
            .arg("-C")
            .arg(project.path())
            .args(["init", "--quiet"])
            .status()
            .unwrap()
            .success());
        fs::write(
            project.path().join("tracked.txt"),
            b"worktree remains untouched\n",
        )
        .unwrap();
        assert!(Command::new("git")
            .arg("-C")
            .arg(project.path())
            .args(["add", "tracked.txt"])
            .status()
            .unwrap()
            .success());

        let runtime = Runtime::open(project.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        runtime
            .transition(
                actor(ActorKind::Harness, "codex"),
                initialized.revision,
                LifecycleState::Running,
                "begin",
            )
            .unwrap();
        let status_before = git_stdout(project.path(), &["status", "--porcelain=v1"]).unwrap();
        let index_before = git_plumbing(project.path(), &["write-tree"], None, None).unwrap();

        let exported = runtime.export_audit_to_git().unwrap();
        assert_eq!(exported.ref_name, AUDIT_GIT_REF);
        assert!(!exported.unchanged);
        let repeated = runtime.export_audit_to_git().unwrap();
        assert!(repeated.unchanged);
        assert_eq!(repeated.commit_id, exported.commit_id);
        assert_eq!(
            git_stdout(project.path(), &["status", "--porcelain=v1"]).unwrap(),
            status_before
        );
        assert_eq!(
            git_plumbing(project.path(), &["write-tree"], None, None).unwrap(),
            index_before
        );
        let committed = git_plumbing(
            project.path(),
            &["show", &format!("{}:{}", AUDIT_GIT_REF, exported.tree_path)],
            None,
            None,
        )
        .unwrap();
        let (audit, count) = runtime.signed_audit_jsonl().unwrap();
        assert_eq!(count, 2);
        assert_eq!(committed.as_bytes(), audit.strip_suffix(b"\n").unwrap());

        let events = runtime.events().unwrap();
        assert!(replay_events(&events[1..]).is_err());
        let mut mutated = events.clone();
        mutated[1].command_id = Some("mutated-command".into());
        assert!(replay_events(&mutated).is_err());
        let mut reordered = events;
        reordered.reverse();
        assert!(replay_events(&reordered).is_err());
    }

    #[test]
    fn remote_command_signature_covers_the_full_schema_v2_envelope() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let state = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "operator"))
            .unwrap();
        let signer = runtime.device_signer().unwrap();
        let command = CommandEnvelope {
            schema_version: "2".into(),
            project_id: state.project_id.clone(),
            run_id: state.run_id.clone(),
            command_id: "signed-command".into(),
            frontier: Some(state.frontier.clone()),
            expected_revision: 0,
            actor: actor(ActorKind::Harness, "remote"),
            command: CommandKind::PlanRevise {
                reason: "signed remote mutation".into(),
                exact_next_work: Some("continue".into()),
            },
        };
        let signed = SignedCommandEnvelope::sign(command, &signer).unwrap();
        signed.verify(&state).unwrap();

        let mut tampered = signed;
        if let CommandKind::PlanRevise { reason, .. } = &mut tampered.command.command {
            *reason = "tampered".into();
        }
        assert!(matches!(
            tampered.verify(&state),
            Err(RuntimeError::Signature { .. })
        ));
    }

    #[test]
    fn missing_active_path_commit_renders_ahead_of_me_without_a_conflict() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let mut state = RuntimeState::default();
        state.active_path.commit = Some("0".repeat(40));
        runtime.decorate_replica_view(&mut state);
        assert_eq!(
            state.replica_view.unwrap().active_path_status,
            ReplicaCommitStatus::AheadOfMe
        );
        assert!(state.conflicts.is_empty());
    }

    #[test]
    fn explicit_headless_device_key_is_validated_before_use() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("device-key.json");
        let original = DeviceSigner::generate();
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        crate::platform::owner_only(&mut options);
        let mut file = options.open(&path).unwrap();
        serde_json::to_writer(&mut file, &stored_device_key(&original)).unwrap();
        file.sync_all().unwrap();

        let loaded = load_device_key(&path).unwrap();
        assert_eq!(loaded.key_id(), original.key_id());

        let mut altered = stored_device_key(&original);
        altered.key_id = DeviceSigner::generate().key_id().to_string();
        serde_json::to_writer(File::create(&path).unwrap(), &altered).unwrap();
        assert!(matches!(
            load_device_key(&path),
            Err(RuntimeError::InvalidState(_))
        ));
    }

    #[test]
    fn headless_device_key_initialization_is_idempotent_and_private() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("device-key.json");
        let created = ensure_device_key_file(&path).unwrap();
        let reopened = ensure_device_key_file(&path).unwrap();
        assert_eq!(created.key_id(), reopened.key_id());
        #[cfg(unix)]
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn managed_device_key_discovery_is_limited_to_the_default_canonical_data_root() {
        let fixture = tempdir().unwrap();
        let custom = Runtime {
            root: fixture.path().join("projects/project-a"),
            project_root: fixture.path().join("checkout"),
            replica_id: "replica-a".into(),
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: false,
        };
        assert!(!custom.uses_managed_canonical_data_root());

        if let Some(data_root) = dirs_next::data_local_dir() {
            let managed = Runtime {
                root: data_root.join("prometheus/kbd/projects/project-a"),
                ..custom
            };
            assert!(managed.uses_managed_canonical_data_root());
        }
    }

    #[cfg(unix)]
    #[test]
    fn explicit_headless_device_key_rejects_broad_permissions_and_symlinks() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("device-key.json");
        let signer = DeviceSigner::generate();
        let mut options = OpenOptions::new();
        options.create_new(true).write(true).mode(0o644);
        serde_json::to_writer(options.open(&path).unwrap(), &stored_device_key(&signer)).unwrap();
        assert!(matches!(
            load_device_key(&path),
            Err(RuntimeError::InvalidState(_))
        ));

        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("linked-key.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(matches!(
            load_device_key(&link),
            Err(RuntimeError::InvalidState(_))
        ));
    }

    #[test]
    fn command_envelopes_dedupe_by_command_id_without_ownership_fields() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let phase_command = CommandEnvelope {
            schema_version: "2".into(),
            project_id: "project".into(),
            run_id: "run".into(),
            command_id: "phase-1".into(),
            frontier: Some(initialized.frontier.clone()),
            expected_revision: 0,
            actor: actor(ActorKind::Harness, "codex"),
            command: CommandKind::PhaseDefine {
                phase: Phase {
                    id: "phase-1".into(),
                    slug: "phase-1".into(),
                    title: "Phase".into(),
                    parent_phase_id: None,
                    status: WorkStatus::Pending,
                    stages: BTreeMap::new(),
                    changes: BTreeMap::new(),
                    legacy_completion_baseline: None,
                    outcome_first: false,
                    outcome: None,
                    legacy_read_only: false,
                },
            },
        };
        let applied = runtime.execute_command(phase_command.clone()).unwrap();
        assert!(!applied.duplicate);
        assert_eq!(applied.committed_revision, initialized.revision + 1);
        // Resubmitting the exact same command_id is still idempotent.
        let duplicate = runtime.execute_command(phase_command).unwrap();
        assert!(duplicate.duplicate);
        assert_eq!(duplicate.state, applied.state);
    }

    #[test]
    fn concurrent_commands_cannot_both_commit_from_the_same_revision() {
        use std::sync::{Arc, Barrier};

        let dir = tempdir().unwrap();
        let runtime = Arc::new(Runtime::open(dir.path()));
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let barrier = Arc::new(Barrier::new(3));

        let handles = ["phase-a", "phase-b"].map(|phase_id| {
            let runtime = Arc::clone(&runtime);
            let barrier = Arc::clone(&barrier);
            let phase_id = phase_id.to_string();
            let frontier = initialized.frontier.clone();
            std::thread::spawn(move || {
                let command = CommandEnvelope {
                    schema_version: "2".into(),
                    project_id: "project".into(),
                    run_id: "run".into(),
                    command_id: format!("define-{phase_id}"),
                    frontier: Some(frontier),
                    expected_revision: 0,
                    actor: actor(ActorKind::Harness, &phase_id),
                    command: CommandKind::PhaseDefine {
                        phase: Phase {
                            id: phase_id.clone(),
                            slug: phase_id.clone(),
                            title: phase_id,
                            parent_phase_id: None,
                            status: WorkStatus::Pending,
                            stages: BTreeMap::new(),
                            changes: BTreeMap::new(),
                            legacy_completion_baseline: None,
                            outcome_first: false,
                            outcome: None,
                            legacy_read_only: false,
                        },
                    },
                };
                barrier.wait();
                runtime.execute_command(command)
            })
        });

        barrier.wait();
        let results = handles.map(|handle| handle.join().unwrap());
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(RuntimeError::FrontierConflict { .. })))
                .count(),
            1
        );
        assert_eq!(runtime.events().unwrap().len(), 2);
        assert_eq!(runtime.replay().unwrap().revision, initialized.revision + 1);
    }

    #[test]
    fn losing_claim_holder_is_blocked_with_winner_frontier_and_rebase_instruction() {
        let mut state = RuntimeState::default();
        state.frontier.advance("winner-replica", 4);
        state.conflicts.insert(
            "claim-conflict".into(),
            ConflictRecord {
                id: "claim-conflict".into(),
                slot: "claim:phase:recovery".into(),
                kind: ConflictKind::Claim,
                candidates: vec![
                    ConflictCandidate {
                        event_id: "loser-event".into(),
                        replica_id: "loser-replica".into(),
                        lamport: 2,
                        actor_id: "holder-a".into(),
                        value: serde_json::json!({
                            "type":"claim_acquired",
                            "payload":{"scope":"phase:recovery","holderId":"holder-a"}
                        }),
                    },
                    ConflictCandidate {
                        event_id: "winner-event".into(),
                        replica_id: "winner-replica".into(),
                        lamport: 4,
                        actor_id: "holder-b".into(),
                        value: serde_json::json!({
                            "type":"claim_acquired",
                            "payload":{"scope":"phase:recovery","holderId":"holder-b"}
                        }),
                    },
                ],
                winner_event_id: "winner-event".into(),
                resolved_by_event_id: None,
                resolution_reason: None,
            },
        );
        let losing_actor = Actor {
            kind: ActorKind::Harness,
            id: "holder-a".into(),
            device: "device-a".into(),
            harness: "test".into(),
            session: "session-a".into(),
        };
        let error = validate_claim_write(
            &state,
            &losing_actor,
            &CommandKind::PhaseTransition {
                phase_id: "recovery".into(),
                to: WorkStatus::InProgress,
            },
        )
        .unwrap_err();
        assert!(matches!(
            &error,
            RuntimeError::ClaimBlocked {
                holder_id,
                frontier,
                ..
            } if holder_id == "holder-b" && frontier == &state.frontier
        ));
        assert!(error.to_string().contains("rebase"));
    }

    #[test]
    fn torn_journal_tail_is_archived_with_checksum_before_recovery() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let torn = br#"{"schemaVersion":"2","eventId":"interrupted"#;
        let mut journal = OpenOptions::new()
            .append(true)
            .open(runtime.events_path())
            .unwrap();
        journal.write_all(torn).unwrap();
        journal.sync_data().unwrap();
        assert!(runtime.events().is_err());

        let archive = runtime
            .recover_journal_tail()
            .unwrap()
            .expect("invalid tail must be preserved");
        assert_eq!(fs::read(&archive).unwrap(), torn);
        let checksum = fs::read_to_string(archive.with_extension("archive.sha256")).unwrap();
        assert!(checksum.contains(&format!("{:x}", Sha256::digest(torn))));
        assert_eq!(runtime.events().unwrap().len(), 1);

        let result = runtime
            .execute_command(CommandEnvelope {
                schema_version: "2".into(),
                project_id: "project".into(),
                run_id: "run".into(),
                command_id: "after-recovery".into(),
                frontier: Some(initialized.frontier.clone()),
                expected_revision: 0,
                actor: actor(ActorKind::Harness, "codex"),
                command: CommandKind::LifecycleTransition {
                    to: LifecycleState::Running,
                    reason: "continue after recovery".into(),
                },
            })
            .unwrap();
        assert_eq!(result.committed_revision, initialized.revision + 1);
        assert_eq!(runtime.events().unwrap().len(), 2);
    }

    #[test]
    fn operator_can_cancel_without_an_ownership_side_channel() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let cancelled = runtime
            .append(
                actor(ActorKind::Operator, "claude"),
                initialized.revision,
                EventKind::LifecycleTransition {
                    from: LifecycleState::Ready,
                    to: LifecycleState::Cancelled,
                    reason: "architectural issue".into(),
                },
            )
            .unwrap();
        assert_eq!(cancelled.lifecycle, LifecycleState::Cancelled);
    }

    #[test]
    fn terminal_successor_run_resets_run_state_and_preserves_project_audit() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let operator = actor(ActorKind::Operator, "codex");
        let initialized = runtime
            .initialize("project", "run-a", operator.clone())
            .unwrap();
        let device_key_ids = initialized.devices.keys().cloned().collect::<Vec<_>>();
        let phase = Phase {
            id: "phase-a".into(),
            slug: "phase-a".into(),
            title: "Phase A".into(),
            parent_phase_id: None,
            status: WorkStatus::InProgress,
            stages: BTreeMap::new(),
            changes: BTreeMap::new(),
            legacy_completion_baseline: None,
            outcome_first: false,
            outcome: None,
            legacy_read_only: false,
        };
        let with_phase = runtime
            .append(
                operator.clone(),
                initialized.revision,
                EventKind::PhaseDefined { phase },
            )
            .unwrap();
        let with_path = runtime
            .append(
                operator.clone(),
                with_phase.revision,
                EventKind::ActivePathChanged {
                    active_path: ActivePath {
                        phase_path: vec!["phase-a".into()],
                        phase_id: Some("phase-a".into()),
                        ..ActivePath::default()
                    },
                    exact_next_work: Some("finish phase A".into()),
                },
            )
            .unwrap();
        let with_completion = runtime
            .append(
                operator.clone(),
                with_path.revision,
                EventKind::CompletionUpdated {
                    dimension: CompletionDimension::Implementation,
                    completion: Completion {
                        completed: 1,
                        total: 1,
                        status: WorkStatus::Complete,
                        summary: Some("done".into()),
                        blockers: Vec::new(),
                    },
                },
            )
            .unwrap();
        let with_decision = runtime
            .append(
                operator.clone(),
                with_completion.revision,
                EventKind::DecisionRecorded {
                    decision: Decision {
                        id: "decision-a".into(),
                        summary: "preserve audit".into(),
                        plan_revision: 1,
                        supersedes: None,
                    },
                },
            )
            .unwrap();
        let with_blocker = runtime
            .append(
                operator.clone(),
                with_decision.revision,
                EventKind::BlockerRecorded {
                    blocker: Blocker {
                        id: "blocker-a".into(),
                        summary: "old blocker".into(),
                        resolved: false,
                        resolution: None,
                        fingerprint: None,
                        class: None,
                        evidence_ref: None,
                    },
                },
            )
            .unwrap();
        let with_claim = runtime
            .append(
                operator.clone(),
                with_blocker.revision,
                EventKind::ClaimAcquired {
                    claim_id: "claim-a".into(),
                    scope: "phase:phase-a".into(),
                    holder_id: operator.id.clone(),
                    mode: ClaimMode::Exclusive,
                    expires_at: Utc::now() + chrono::Duration::minutes(5),
                    monotonic_token: 1,
                },
            )
            .unwrap();
        let pin = SubmodulePin {
            path: "crates/child".into(),
            child_project_id: Uuid::new_v4().to_string(),
            gitlink_sha: "a".repeat(40),
        };
        let with_pin = runtime
            .append(
                operator.clone(),
                with_claim.revision,
                EventKind::SubmodulePinRecorded { pin: pin.clone() },
            )
            .unwrap();
        let cancelled = runtime
            .append(
                operator.clone(),
                with_pin.revision,
                EventKind::LifecycleTransition {
                    from: LifecycleState::Ready,
                    to: LifecycleState::Cancelled,
                    reason: "old run is terminal".into(),
                },
            )
            .unwrap();
        let rollover = CommandEnvelope {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id: "project".into(),
            run_id: "run-a".into(),
            command_id: "start-run-b".into(),
            frontier: Some(cancelled.frontier.clone()),
            expected_revision: cancelled.revision,
            actor: operator,
            command: CommandKind::RunStart {
                run_id: "run-b".into(),
                reason: "begin successor work".into(),
                exact_next_work: Some("/kbd-new-phase".into()),
            },
        };

        let result = runtime.execute_command(rollover.clone()).unwrap();
        assert!(!result.duplicate);
        let state = result.state;
        assert_eq!(state.project_id, "project");
        assert_eq!(state.run_id, "run-b");
        assert_eq!(state.lifecycle, LifecycleState::Ready);
        assert_eq!(state.plan_revision, 1);
        assert_eq!(state.exact_next_work.as_deref(), Some("/kbd-new-phase"));
        assert!(state.checkpoint.is_none());
        assert_eq!(state.active_path, ActivePath::default());
        assert!(state.phases.is_empty());
        assert!(state
            .completion
            .values()
            .all(|completion| completion == &Completion::not_tracked()));
        assert!(state.decisions.is_empty());
        assert!(state.blockers.is_empty());
        assert!(state.claims.is_empty());
        assert_eq!(state.submodule_pins.get(&pin.path), Some(&pin));
        assert_eq!(
            state.devices.keys().cloned().collect::<Vec<_>>(),
            device_key_ids
        );
        assert!(!state.operator_key_ids.is_empty());
        assert_eq!(state.revision, cancelled.revision + 1);
        assert_eq!(runtime.events().unwrap().len() as u64, state.revision);
        assert_eq!(runtime.replay().unwrap(), state);

        let duplicate = runtime.execute_command(rollover).unwrap();
        assert!(duplicate.duplicate);
        assert_eq!(duplicate.committed_revision, state.revision);
        assert_eq!(runtime.events().unwrap().len() as u64, state.revision);
    }

    #[test]
    fn successor_run_rejects_non_terminal_lifecycle_and_non_operator_actor() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run-a", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let command = |actor: Actor| CommandEnvelope {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id: "project".into(),
            run_id: "run-a".into(),
            command_id: format!("start-run-b-{}", actor.id),
            frontier: Some(initialized.frontier.clone()),
            expected_revision: initialized.revision,
            actor,
            command: CommandKind::RunStart {
                run_id: "run-b".into(),
                reason: "begin successor work".into(),
                exact_next_work: None,
            },
        };

        let error = runtime
            .execute_command(command(actor(ActorKind::Operator, "codex")))
            .unwrap_err();
        assert!(error.to_string().contains("terminal"));

        let cancelled = runtime
            .append(
                actor(ActorKind::Operator, "codex"),
                initialized.revision,
                EventKind::LifecycleTransition {
                    from: LifecycleState::Ready,
                    to: LifecycleState::Cancelled,
                    reason: "old run is terminal".into(),
                },
            )
            .unwrap();
        let error = runtime
            .execute_command(CommandEnvelope {
                frontier: Some(cancelled.frontier),
                expected_revision: cancelled.revision,
                actor: actor(ActorKind::Harness, "harness"),
                command_id: "start-run-b-harness".into(),
                ..command(actor(ActorKind::Harness, "harness"))
            })
            .unwrap_err();
        assert!(error.to_string().contains("operator"));
    }

    #[test]
    fn checkpoint_and_plan_revision_preserve_causality() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let initialized = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let running = runtime
            .transition(
                actor(ActorKind::Harness, "codex"),
                initialized.revision,
                LifecycleState::Running,
                "begin",
            )
            .unwrap();
        let revised = runtime
            .revise_plan(
                actor(ActorKind::Harness, "codex"),
                running.revision,
                "architectural correction",
                Some("implement boundary first".into()),
            )
            .unwrap();
        assert_eq!(revised.plan_revision, 2);
        let paused = runtime
            .pause(
                actor(ActorKind::Operator, "claude"),
                revised.revision,
                Checkpoint {
                    reason: "review boundary".into(),
                    previous_state: LifecycleState::Ready,
                    last_completed: Some("audit".into()),
                    exact_next_work: Some("implement boundary first".into()),
                    decisions: vec!["single writer".into()],
                    blockers: vec![],
                    dirty_work_summary: None,
                    plan_revision: 0,
                },
            )
            .unwrap();
        assert_eq!(paused.lifecycle, LifecycleState::Paused);
        assert_eq!(paused.checkpoint.unwrap().plan_revision, 2);
        assert_eq!(paused.revision, runtime.events().unwrap().len() as u64);
    }

    #[test]
    fn signed_frontier_cache_and_hash_linked_compaction_preserve_replay() {
        let project = tempdir().unwrap();
        let runtime = Runtime::open(project.path());
        let initialized = runtime
            .initialize(
                "project-cache",
                "run-cache",
                Actor::operator("operator-cache", "test"),
            )
            .unwrap();
        let running = runtime
            .transition(
                Actor::operator("operator-cache", "test"),
                initialized.revision,
                LifecycleState::Running,
                "exercise checkpoint cache",
            )
            .unwrap();
        let checkpoints = fs::read_dir(runtime.checkpoint_dir())
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("checkpoint-")
            })
            .count();
        assert!(checkpoints >= 2);
        assert_eq!(
            runtime.replay_authority().unwrap(),
            authority_state(running.clone())
        );

        let compacted = runtime.compact_journal(1).unwrap().unwrap();
        assert_eq!(compacted.archived_events, 1);
        assert_eq!(compacted.retained_events, 1);
        assert!(compacted.segment.is_file());
        assert!(compacted.manifest.is_file());
        assert!(compacted.rollback_metadata.is_file());
        assert_eq!(
            compacted.payload_sha256,
            format!(
                "sha256:{:x}",
                Sha256::digest(fs::read(&compacted.segment).unwrap())
            )
        );
        assert_eq!(
            runtime.replay_authority().unwrap(),
            authority_state(running)
        );
    }

    #[test]
    fn tampered_folded_checkpoint_cannot_override_authoritative_replay() {
        let project = tempdir().unwrap();
        let runtime = Runtime::open(project.path());
        let initialized = runtime
            .initialize(
                "project-tamper",
                "run-tamper",
                Actor::operator("operator-tamper", "test"),
            )
            .unwrap();
        let pointer: CheckpointPointer = serde_json::from_reader(
            File::open(runtime.checkpoint_dir().join("current.json")).unwrap(),
        )
        .unwrap();
        let path = runtime.checkpoint_dir().join(pointer.checkpoint);
        let mut checkpoint: serde_json::Value =
            serde_json::from_reader(File::open(&path).unwrap()).unwrap();
        checkpoint["signature"] = serde_json::Value::String("tampered".into());
        atomic_json(&path, &checkpoint).unwrap();

        assert!(matches!(
            runtime.load_folded_checkpoint(),
            Err(RuntimeError::InvalidState(message)) if message.contains("checkpoint")
        ));
        assert_eq!(
            runtime.replay_authority().unwrap(),
            authority_state(initialized)
        );
    }

    #[test]
    fn pre_operator_binding_checkpoint_falls_back_to_signed_event_replay() {
        let project = tempdir().unwrap();
        let runtime = Runtime::open(project.path());
        let initialized = runtime
            .initialize(
                "project-legacy-checkpoint",
                "run-legacy-checkpoint",
                Actor::operator("operator-legacy", "test"),
            )
            .unwrap();
        let pointer: CheckpointPointer = serde_json::from_reader(
            File::open(runtime.checkpoint_dir().join("current.json")).unwrap(),
        )
        .unwrap();
        let path = runtime.checkpoint_dir().join(pointer.checkpoint);
        let mut checkpoint: SignedFoldedCheckpoint =
            serde_json::from_reader(File::open(&path).unwrap()).unwrap();
        checkpoint.state.operator_key_ids.clear();
        let signer = runtime.device_signer().unwrap();
        checkpoint.signature = signer.sign_base64(&checkpoint.canonical_unsigned_bytes().unwrap());
        atomic_json(&path, &serde_json::to_value(checkpoint).unwrap()).unwrap();

        assert!(runtime.load_folded_checkpoint().unwrap().is_none());
        let replayed = runtime.replay_authority().unwrap();
        assert_eq!(replayed.revision, initialized.revision);
        assert_eq!(replayed.operator_key_ids.len(), 1);
    }

    #[test]
    fn annotated_legacy_statuses_are_parsed_without_prefix_matches() {
        assert_eq!(
            parse_work_status(Some("DONE (merged #108)")),
            WorkStatus::Complete
        );
        assert_eq!(
            parse_work_status(Some("IN_PROGRESS [owner: codex]")),
            WorkStatus::InProgress
        );
        assert_eq!(parse_work_status(Some("DONEISH")), WorkStatus::Pending);
        assert_eq!(
            parse_work_status(Some("BLOCKED_BY_DESIGN")),
            WorkStatus::Pending
        );
    }

    #[test]
    fn migration_preserves_nested_phase_identity_and_scoped_duplicate_slugs() {
        let dir = tempdir().unwrap();
        let kbd = dir.path().join(".kbd-orchestrator");
        for parent in ["phase-a", "phase-b"] {
            let parent_dir = kbd.join("phases").join(parent);
            let child_dir = parent_dir.join("children/spike");
            fs::create_dir_all(&child_dir).unwrap();
            fs::write(
                parent_dir.join("progress.json"),
                format!(
                    r#"{{"phase":"{parent}","changes":{{"parent-change":{{"status":"DONE (merged)"}}}}}}"#
                ),
            )
            .unwrap();
            fs::write(
                child_dir.join("progress.json"),
                r#"{"phase":"spike","changes":{"child-change":{"status":"IN_PROGRESS"}}}"#,
            )
            .unwrap();
        }
        fs::write(
            kbd.join("current-waypoint.json"),
            r#"{"phase":"spike","path":["phase-b","spike"]}"#,
        )
        .unwrap();

        let runtime = Runtime::open(dir.path());
        runtime.migrate_legacy_ledgers(true).unwrap();
        let state = runtime.replay().unwrap();

        assert_eq!(
            state.phases["phase-a::spike"].parent_phase_id.as_deref(),
            Some("phase-a")
        );
        assert_eq!(
            state.phases["phase-b::spike"].parent_phase_id.as_deref(),
            Some("phase-b")
        );
        assert_eq!(state.phases["phase-a::spike"].slug, "spike");
        assert_eq!(state.phases["phase-b::spike"].slug, "spike");
        assert!(!state.phases["phase-a"].legacy_read_only);
        assert_eq!(
            state.active_path.phase_path,
            vec!["phase-b".to_string(), "phase-b::spike".to_string()]
        );
        assert_eq!(
            state.active_path.phase_id.as_deref(),
            Some("phase-b::spike")
        );
        assert_eq!(
            state.phases["phase-a"].changes["parent-change"].implementation_status,
            WorkStatus::Complete
        );
    }

    /// `position-reminder.txt` is regenerated by the runtime, not hand-authored.
    ///
    /// Regression guard for 2026-08-12: the file had no writer at all, so it
    /// drifted four days behind canonical state, named an already-`complete`
    /// phase, and caused a second harness to stall for three cycles. The test
    /// asserts the file is (a) produced by a projection and (b) carries the
    /// phase canonical state actually holds — not whatever was there before.
    #[test]
    fn position_reminder_is_regenerated_from_canonical_state() {
        let dir = tempdir().unwrap();
        let kbd = dir.path().join(".kbd-orchestrator");
        let phase = kbd.join("phases/reminder-phase");
        fs::create_dir_all(&phase).unwrap();
        fs::write(
            phase.join("progress.json"),
            r#"{"phase":"reminder-phase","changes":[],"ordered_changes":[{"id":"C-001","title":"only change"}]}"#,
        )
        .unwrap();

        // A stale reminder naming a phase that is NOT the one canonical state
        // will hold — exactly the shape of the incident.
        fs::write(
            kbd.join("position-reminder.txt"),
            "Phase: some-old-closed-phase\nStep: 1 of 21\n",
        )
        .unwrap();

        let runtime = Runtime::open(dir.path());
        runtime.migrate_legacy_ledgers(true).unwrap();

        let reminder = fs::read_to_string(kbd.join("position-reminder.txt")).unwrap();
        assert!(
            !reminder.contains("some-old-closed-phase"),
            "stale reminder survived a projection: {reminder}"
        );
        assert!(
            reminder.contains("reminder-phase"),
            "reminder does not name the canonical phase: {reminder}"
        );
        assert!(
            reminder.contains("kbd-runtime"),
            "reminder must declare its generator so it is not hand-edited: {reminder}"
        );
        assert!(
            reminder.contains("Do NOT hand-edit"),
            "reminder must warn against hand edits: {reminder}"
        );

        // The counter is a PROJECT-WIDE roll-up — `completion` is held on
        // runtime state, not per phase. The first cut of this projection
        // labelled it "THIS phase's implementation counter", which is exactly
        // the misreading the file is supposed to prevent: it printed 47 of 72
        // for a phase that was 0 of 6. Assert the label matches the source.
        assert!(
            reminder.contains("PROJECT-WIDE") && reminder.contains("ALL phases"),
            "the counter must be labelled project-wide, not phase-scoped: {reminder}"
        );
        assert!(
            !reminder.contains("THIS phase's implementation counter"),
            "reminder must not claim the roll-up is phase-scoped: {reminder}"
        );
    }

    #[test]
    fn migration_imports_ordered_changes_without_marking_phase_read_only() {
        let dir = tempdir().unwrap();
        let phase = dir
            .path()
            .join(".kbd-orchestrator/phases/legacy-planned-phase");
        fs::create_dir_all(&phase).unwrap();
        fs::write(
            phase.join("progress.json"),
            r#"{
                "phase":"legacy-planned-phase",
                "changes":[],
                "ordered_changes":[
                    {"id":"C-001","title":"First planned change"},
                    {"id":"C-002","title":"Second planned change"}
                ]
            }"#,
        )
        .unwrap();

        let runtime = Runtime::open(dir.path());
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.legacy_read_only_phases, 0);
        runtime.migrate_legacy_ledgers(true).unwrap();
        let state = runtime.replay().unwrap();
        let migrated = &state.phases["legacy-planned-phase"];

        assert!(!migrated.legacy_read_only);
        assert_eq!(migrated.changes.len(), 2);
        assert_eq!(migrated.changes["C-001"].title, "First planned change");
    }

    #[test]
    fn migration_refuses_a_counter_that_contradicts_complete_change_rows() {
        // Real-world shape: the phase counter says 1 of 7 while five of the
        // seven rows are recorded complete. Migrating that silently freezes
        // `completed: 1` into a baseline no later transition can undo.
        let dir = tempdir().unwrap();
        let phase_dir = dir.path().join(".kbd-orchestrator/phases/stale-counter");
        fs::create_dir_all(&phase_dir).unwrap();
        fs::write(
            phase_dir.join("progress.json"),
            r#"{
                "changes_completed": 1,
                "changes_total": 7,
                "changes": [
                    {"id":"change-1","status":"PENDING"},
                    {"id":"change-2","status":"DONE"},
                    {"id":"change-3","status":"DONE"},
                    {"id":"change-4","status":"DONE"},
                    {"id":"change-5","status":"PENDING"},
                    {"id":"change-6","status":"DONE"},
                    {"id":"change-7","status":"DONE"}
                ]
            }"#,
        )
        .unwrap();

        let runtime = Runtime::open(dir.path());

        // --check still reports, and now surfaces the disagreement as a conflict.
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.alias_conflicts, 1);
        let row = &check.phase_reconciliations[0];
        assert_eq!((row.source_completed, row.source_total), (1, 7));
        assert_eq!((row.derived_completed, row.derived_total), (5, 7));

        // --apply must refuse rather than bake the stale counter into a baseline.
        let error = runtime
            .migrate_legacy_ledgers(true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("conflicting counters"),
            "expected a refusal naming the conflict, got: {error}"
        );
    }

    #[test]
    fn migration_accepts_a_counter_when_change_rows_do_not_cover_the_phase() {
        // A counter alongside an empty or partial row set is ordinary legacy
        // data: the rows are silent, not contradicting, so migration proceeds.
        let dir = tempdir().unwrap();
        let phase_dir = dir.path().join(".kbd-orchestrator/phases/sparse-rows");
        fs::create_dir_all(&phase_dir).unwrap();
        fs::write(
            phase_dir.join("progress.json"),
            r#"{"changes_completed": 3, "changes_total": 7, "changes": []}"#,
        )
        .unwrap();

        let runtime = Runtime::open(dir.path());
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.alias_conflicts, 0);
        runtime.migrate_legacy_ledgers(true).unwrap();

        let state = runtime.replay().unwrap();
        assert_eq!(
            phase_implementation_counts(&state.phases["sparse-rows"]),
            (3, 7)
        );
    }

    #[test]
    fn migration_reconciles_all_legacy_counter_shapes_by_precedence() {
        let dir = tempdir().unwrap();
        let phases = dir.path().join(".kbd-orchestrator/phases");
        let fixtures = [
            (
                "nested",
                r#"{"completion":{"implementation":{"completed":4,"total":9}},"changes":[]}"#,
                "completion.implementation",
                4,
                9,
            ),
            (
                "implementation",
                r#"{"implementation_completed":3,"implementation_total":5,"changes":[{"id":"known","status":"DONE"}]}"#,
                "implementation_*",
                3,
                5,
            ),
            (
                "changes",
                r#"{"changes_completed":2,"changes_total":7,"changes":[]}"#,
                "changes_*",
                2,
                7,
            ),
        ];
        for (phase, body, _, _, _) in fixtures {
            let phase_dir = phases.join(phase);
            fs::create_dir_all(&phase_dir).unwrap();
            fs::write(phase_dir.join("progress.json"), body).unwrap();
        }

        let runtime = Runtime::open(dir.path());
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.phase_reconciliations.len(), fixtures.len());
        for (phase, _, source, completed, total) in fixtures {
            let row = check
                .phase_reconciliations
                .iter()
                .find(|row| row.phase_id == phase)
                .unwrap();
            assert_eq!(row.source, source);
            assert_eq!((row.source_completed, row.source_total), (completed, total));
            assert_eq!(
                (row.resulting_completed, row.resulting_total),
                (completed, total)
            );
        }

        runtime.migrate_legacy_ledgers(true).unwrap();
        let state = runtime.replay().unwrap();
        assert_eq!(phase_implementation_counts(&state.phases["nested"]), (4, 9));
        assert_eq!(
            phase_implementation_counts(&state.phases["implementation"]),
            (3, 5)
        );
        assert_eq!(
            phase_implementation_counts(&state.phases["changes"]),
            (2, 7)
        );
        assert_eq!(
            state.completion[&CompletionDimension::Implementation].completed,
            9
        );
        assert_eq!(
            state.completion[&CompletionDimension::Implementation].total,
            21
        );
    }

    #[test]
    fn migrated_aggregate_baseline_survives_canonical_change_deltas() {
        let dir = tempdir().unwrap();
        let phase_dir = dir.path().join(".kbd-orchestrator/phases/aggregate");
        fs::create_dir_all(&phase_dir).unwrap();
        fs::write(
            phase_dir.join("progress.json"),
            r#"{"changes_completed":3,"changes_total":5}"#,
        )
        .unwrap();
        let runtime = Runtime::open(dir.path());
        runtime.migrate_legacy_ledgers(true).unwrap();
        let migrated = runtime.replay().unwrap();
        assert_eq!(
            phase_implementation_counts(&migrated.phases["aggregate"]),
            (3, 5)
        );
        assert!(migrated.phases["aggregate"]
            .legacy_completion_baseline
            .is_some());

        let changed = runtime
            .register_change(
                actor(ActorKind::Operator, "migration-test"),
                MutationContext {
                    expected_revision: migrated.revision,
                    command_id: "new-complete-change".into(),
                },
                "aggregate",
                Change {
                    id: "new-change".into(),
                    title: "New canonical change".into(),
                    sequence: 1,
                    status: WorkStatus::Complete,
                    depends_on: Vec::new(),
                    implementation_status: WorkStatus::Complete,
                    tasks: BTreeMap::new(),
                },
            )
            .unwrap();
        assert_eq!(
            phase_implementation_counts(&changed.phases["aggregate"]),
            (4, 6)
        );
        assert_eq!(
            changed.completion[&CompletionDimension::Implementation].completed,
            4
        );
        assert_eq!(
            changed.completion[&CompletionDimension::Implementation].total,
            6
        );
    }

    /// Reproduces the 2026-09-18 live defect: completing every task of a change
    /// advanced `progress.json` but left the waypoint naming the finished
    /// change, because `exact_next_work` is stored and only plan revisions or an
    /// explicit `set_active_path` rewrite it. An agent taking the change id from
    /// the waypoint would re-apply completed work.
    ///
    /// Drives task transitions ONLY — no `set_active_path`, no `revise` — which
    /// is exactly the path the folds ignore.
    #[test]
    fn waypoint_next_work_follows_task_completion_without_an_explicit_path_set() {
        let dir = tempdir().unwrap();
        let kbd = dir.path().join(".kbd-orchestrator");
        let runtime = Runtime::open(dir.path());
        let mut state = runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();

        state = runtime
            .define_phase(
                actor(ActorKind::Operator, "codex"),
                MutationContext {
                    expected_revision: state.revision,
                    command_id: "define-phase".into(),
                },
                Phase {
                    id: "web".into(),
                    slug: "web".into(),
                    title: "Web".into(),
                    parent_phase_id: None,
                    status: WorkStatus::InProgress,
                    stages: BTreeMap::new(),
                    changes: BTreeMap::new(),
                    legacy_completion_baseline: None,
                    outcome_first: false,
                    outcome: None,
                    legacy_read_only: false,
                },
            )
            .unwrap();

        for (sequence, id) in [(1_u64, "web-01"), (2, "web-02")] {
            state = runtime
                .register_change(
                    actor(ActorKind::Operator, "codex"),
                    MutationContext {
                        expected_revision: state.revision,
                        command_id: format!("register-{id}"),
                    },
                    "web",
                    Change {
                        id: id.into(),
                        title: format!("Change {id}"),
                        sequence,
                        status: WorkStatus::Pending,
                        depends_on: Vec::new(),
                        implementation_status: WorkStatus::Pending,
                        tasks: BTreeMap::new(),
                    },
                )
                .unwrap();
            state = runtime
                .register_task(
                    actor(ActorKind::Operator, "codex"),
                    MutationContext {
                        expected_revision: state.revision,
                        command_id: format!("task-{id}"),
                    },
                    "web",
                    id,
                    Task {
                        id: "1".into(),
                        title: "Only task".into(),
                        sequence: 1,
                        status: WorkStatus::Pending,
                        summary: None,
                    },
                )
                .unwrap();
        }

        // The operator's last recorded intent names the FIRST change, and is
        // never rewritten below — as in the live project, where a plan revision
        // set it 169 revisions before the symptom.
        state = runtime
            .set_active_path(
                actor(ActorKind::Operator, "codex"),
                MutationContext {
                    expected_revision: state.revision,
                    command_id: "initial-path".into(),
                },
                ActivePath {
                    phase_path: vec!["web".into()],
                    phase_id: Some("web".into()),
                    ..ActivePath::default()
                },
                Some("/kbd-apply web-01".into()),
            )
            .unwrap();

        for to in [WorkStatus::InProgress, WorkStatus::Complete] {
            state = runtime
                .transition_task(
                    actor(ActorKind::Harness, "codex"),
                    MutationContext {
                        expected_revision: state.revision,
                        command_id: format!("web-01-{to:?}"),
                    },
                    "web",
                    "web-01",
                    "1",
                    to,
                    None,
                )
                .unwrap();
        }

        assert_eq!(
            state.phases["web"].changes["web-01"].implementation_status,
            WorkStatus::Complete,
            "precondition: task completion must derive change status"
        );

        runtime.write_compatibility_projections().unwrap();

        let waypoint: serde_json::Value =
            serde_json::from_reader(File::open(kbd.join("current-waypoint.json")).unwrap())
                .unwrap();
        assert_eq!(
            waypoint["nextChange"], "web-02",
            "next change must follow task state, not the stored operator string"
        );
        assert_eq!(waypoint["nextTask"], "1");
        assert_eq!(
            waypoint["change"], "web-02",
            "a null active change must fall back to the derivation while work is open"
        );
        assert_eq!(
            waypoint["exactNextCommand"], "/kbd-apply web-01",
            "the operator's own words are preserved verbatim"
        );

        let reminder = fs::read_to_string(kbd.join("position-reminder.txt")).unwrap();
        assert!(
            reminder.contains("Next work: change web-02, task 1"),
            "reminder must name derived work: {reminder}"
        );
        assert!(
            reminder.contains("NOT a work selector"),
            "reminder must mark the operator note as non-authoritative: {reminder}"
        );
    }

    #[test]
    fn migration_refuses_invalid_incomplete_conflicting_and_out_of_range_counters() {
        for (name, body) in [
            (
                "incomplete",
                r#"{"implementation_completed":1,"changes":[]}"#,
            ),
            (
                "conflicting",
                r#"{"implementation_completed":1,"implementation_total":2,"changes_completed":0,"changes_total":2,"changes":[]}"#,
            ),
            (
                "out-of-range",
                r#"{"changes_completed":3,"changes_total":2,"changes":[]}"#,
            ),
            (
                "invalid-type",
                r#"{"changes_completed":"1","changes_total":2,"changes":[]}"#,
            ),
        ] {
            let dir = tempdir().unwrap();
            let phase_dir = dir.path().join(".kbd-orchestrator/phases").join(name);
            fs::create_dir_all(&phase_dir).unwrap();
            fs::write(phase_dir.join("progress.json"), body).unwrap();
            let runtime = Runtime::open(dir.path());
            let result = runtime.migrate_legacy_ledgers(true);
            assert!(
                matches!(result, Err(RuntimeError::InvalidState(_))),
                "{name}"
            );
            let backups = runtime.root.join("migration-backups");
            assert!(
                backups.exists() && fs::read_dir(backups).unwrap().next().is_some(),
                "{name}: validation must happen after backup"
            );
            let manifest_count = fs::read_dir(runtime.root.join("migration-backups"))
                .unwrap()
                .filter_map(std::result::Result::ok)
                .filter(|entry| entry.path().join("manifest.json").is_file())
                .count();
            assert_eq!(manifest_count, 1, "{name}: backup manifest missing");
            assert_eq!(
                runtime.replay().unwrap().revision,
                0,
                "{name}: apply mutated state"
            );
        }
    }

    #[test]
    fn empty_task_projection_removes_only_runtime_owned_placeholders() {
        for (name, tasks, should_exist) in [
            (
                "runtime-owned",
                "<!-- generated by kbd-runtime; source revision 1 -->\n# Tasks\n\n- [ ] No tasks registered\n",
                false,
            ),
            ("user-authored", "# My notes\n\nKeep this file.\n", true),
        ] {
            let dir = tempdir().unwrap();
            let phase_dir = dir.path().join(".kbd-orchestrator/phases").join(name);
            fs::create_dir_all(&phase_dir).unwrap();
            fs::write(
                phase_dir.join("progress.json"),
                format!(
                    r#"{{"phase":"{name}","changes_completed":0,"changes_total":0,"changes":[]}}"#
                ),
            )
            .unwrap();
            fs::write(phase_dir.join("tasks.md"), tasks).unwrap();
            Runtime::open(dir.path())
                .migrate_legacy_ledgers(true)
                .unwrap();
            assert_eq!(phase_dir.join("tasks.md").exists(), should_exist, "{name}");
        }
    }

    #[test]
    fn projections_are_atomic_canonical_and_replayable() {
        let dir = tempdir().unwrap();
        let kbd = dir.path().join(".kbd-orchestrator");
        fs::create_dir_all(kbd.join("phases/phase-x")).unwrap();
        fs::write(
            kbd.join("current-waypoint.json"),
            r#"{"phase":"phase-x","status":"execute_ready","changes_completed":1,"changes_total":2,"changesCompleted":0}"#,
        )
        .unwrap();
        fs::write(
            kbd.join("phases/phase-x/progress.json"),
            r#"{"phase":"phase-x","changes_completed":1,"changes_total":2,"changes":{"a":{"status":"DONE"},"b":{"status":"PENDING"}}}"#,
        )
        .unwrap();
        let runtime = Runtime::open(dir.path());
        runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        runtime.migrate_legacy_ledgers(true).unwrap();

        let waypoint: serde_json::Value =
            serde_json::from_reader(File::open(kbd.join("current-waypoint.json")).unwrap())
                .unwrap();
        assert_eq!(waypoint["schemaVersion"], "5");
        assert_eq!(waypoint["generatedBy"], "kbd-runtime");
        assert_eq!(waypoint["sourceRevision"], 2);
        assert_eq!(waypoint["derivedRevision"], 2);
        assert_eq!(waypoint["frontier"][runtime.replica_id()], 2);
        assert_eq!(waypoint["implementationCompleted"], 1);
        assert!(waypoint.get("changes_completed").is_none());
        assert!(waypoint.get("changesCompleted").is_none());

        let progress: serde_json::Value =
            serde_json::from_reader(File::open(kbd.join("phases/phase-x/progress.json")).unwrap())
                .unwrap();
        assert_eq!(progress["schemaVersion"], "2");
        assert_eq!(progress["generatedBy"], "kbd-runtime");
        assert_eq!(progress["sourceRevision"], 2);
        assert_eq!(progress["frontier"][runtime.replica_id()], 2);
        assert!(progress["changes"].is_array());
        assert_eq!(progress["changes"][0]["id"], "a");

        let position: serde_json::Value =
            serde_json::from_reader(File::open(kbd.join("position.json")).unwrap()).unwrap();
        assert_eq!(position["cursor"][0], "phase-x");
        assert_eq!(position["sourceRevision"], 2);
        assert_eq!(position["frontier"][runtime.replica_id()], 2);
        assert_eq!(runtime.replay().unwrap().revision, 2);
        assert!(!kbd.join("phases/phase-x/tasks.md").exists());

        let first_waypoint = fs::read(kbd.join("current-waypoint.json")).unwrap();
        let first_progress = fs::read(kbd.join("phases/phase-x/progress.json")).unwrap();
        let first_position = fs::read(kbd.join("position.json")).unwrap();
        runtime.write_compatibility_projections().unwrap();
        assert_eq!(
            first_waypoint,
            fs::read(kbd.join("current-waypoint.json")).unwrap()
        );
        assert_eq!(
            first_progress,
            fs::read(kbd.join("phases/phase-x/progress.json")).unwrap()
        );
        assert_eq!(first_position, fs::read(kbd.join("position.json")).unwrap());
    }

    #[test]
    fn routine_projection_scopes_target_ancestors_and_global_commands() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        let operator = actor(ActorKind::Operator, "projection-scope");
        let mut state = runtime
            .initialize("project", "run", operator.clone())
            .unwrap();
        for (id, parent) in [
            ("parent", None),
            ("child", Some("parent")),
            ("unrelated", None),
        ] {
            state = runtime
                .define_phase(
                    operator.clone(),
                    MutationContext {
                        expected_revision: state.revision,
                        command_id: format!("define-{id}"),
                    },
                    Phase {
                        id: id.into(),
                        slug: id.into(),
                        title: id.into(),
                        parent_phase_id: parent.map(str::to_owned),
                        status: WorkStatus::Pending,
                        stages: BTreeMap::new(),
                        changes: BTreeMap::new(),
                        legacy_completion_baseline: None,
                        outcome_first: false,
                        outcome: None,
                        legacy_read_only: false,
                    },
                )
                .unwrap();
        }
        runtime
            .write_compatibility_projections_from_state(&state, Utc::now())
            .unwrap();
        let progress_revision = |path: &Path| -> u64 {
            serde_json::from_reader::<_, serde_json::Value>(File::open(path).unwrap()).unwrap()
                ["sourceRevision"]
                .as_u64()
                .unwrap()
        };
        let kbd = dir.path().join(".kbd-orchestrator/phases");
        let parent = kbd.join("parent/progress.json");
        let child = kbd.join("parent/children/child/progress.json");
        let unrelated = kbd.join("unrelated/progress.json");
        assert_eq!(progress_revision(&unrelated), 4);

        let command = CommandKind::ChangeRegister {
            phase_id: "child".into(),
            change: Change {
                id: "change-a".into(),
                title: "Change A".into(),
                sequence: 0,
                status: WorkStatus::Pending,
                depends_on: Vec::new(),
                implementation_status: WorkStatus::Pending,
                tasks: BTreeMap::new(),
            },
        };
        state = runtime
            .execute_command(CommandEnvelope {
                schema_version: "2".into(),
                project_id: state.project_id.clone(),
                run_id: state.run_id.clone(),
                command_id: "register-child-change".into(),
                frontier: Some(state.frontier.clone()),
                expected_revision: state.revision,
                actor: operator.clone(),
                command: command.clone(),
            })
            .unwrap()
            .state;
        runtime
            .write_compatibility_projections_from_state_for_command(&state, Utc::now(), &command)
            .unwrap();
        assert_eq!(progress_revision(&child), 5);
        assert_eq!(progress_revision(&parent), 5);
        assert_eq!(progress_revision(&unrelated), 4);

        let lifecycle = CommandKind::LifecycleTransition {
            to: LifecycleState::Running,
            reason: "start".into(),
        };
        state = runtime
            .execute_command(CommandEnvelope {
                schema_version: "2".into(),
                project_id: state.project_id.clone(),
                run_id: state.run_id.clone(),
                command_id: "start-run".into(),
                frontier: Some(state.frontier.clone()),
                expected_revision: state.revision,
                actor: operator.clone(),
                command: lifecycle.clone(),
            })
            .unwrap()
            .state;
        runtime
            .write_compatibility_projections_from_state_for_command(&state, Utc::now(), &lifecycle)
            .unwrap();
        assert_eq!(progress_revision(&child), 5);
        assert_eq!(progress_revision(&parent), 5);
        assert_eq!(progress_revision(&unrelated), 4);
        let waypoint: serde_json::Value = serde_json::from_reader(
            File::open(dir.path().join(".kbd-orchestrator/current-waypoint.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(waypoint["sourceRevision"], 6);

        let completion = CommandKind::CompletionSet {
            dimension: CompletionDimension::Evidence,
            completion: Completion::not_tracked(),
        };
        state = runtime
            .execute_command(CommandEnvelope {
                schema_version: "2".into(),
                project_id: state.project_id.clone(),
                run_id: state.run_id.clone(),
                command_id: "set-evidence".into(),
                frontier: Some(state.frontier.clone()),
                expected_revision: state.revision,
                actor: operator,
                command: completion.clone(),
            })
            .unwrap()
            .state;
        runtime
            .write_compatibility_projections_from_state_for_command(&state, Utc::now(), &completion)
            .unwrap();
        assert_eq!(progress_revision(&child), 7);
        assert_eq!(progress_revision(&parent), 7);
        assert_eq!(progress_revision(&unrelated), 7);
    }

    #[test]
    fn migration_checks_then_applies_all_ledgers_with_backups() {
        let dir = tempdir().unwrap();
        let phases = dir.path().join(".kbd-orchestrator/phases");
        for phase in ["phase-a", "phase-b"] {
            let path = phases.join(phase);
            fs::create_dir_all(&path).unwrap();
            fs::write(
                path.join("progress.json"),
                format!(
                    r#"{{"phase":"{phase}","changes_total":1,"changes_completed":0,"changes":["change-1"]}}"#
                ),
            )
            .unwrap();
        }
        let runtime = Runtime::open(dir.path());
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.progress_files, 2);
        assert_eq!(check.migrated_progress_files, 2);
        assert!(check.backup_directory.is_none());

        let applied = runtime.migrate_legacy_ledgers(true).unwrap();
        assert_eq!(applied.migrated_progress_files, 2);
        let backup_directory = applied.backup_directory.unwrap();
        assert!(backup_directory.exists());
        let manifest_path = applied.backup_manifest.unwrap();
        let manifest: MigrationBackupManifest =
            serde_json::from_reader(File::open(manifest_path).unwrap()).unwrap();
        assert_eq!(manifest.files.len(), 2);
        for entry in manifest.files {
            let backup = backup_directory.join(entry.backup);
            let bytes = fs::read(backup).unwrap();
            assert_eq!(entry.bytes, bytes.len() as u64);
            assert_eq!(entry.sha256, format!("{:x}", Sha256::digest(bytes)));
        }
        let project: ProjectManifest = serde_json::from_reader(
            File::open(dir.path().join(".prometheus/project.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(runtime.replay().unwrap().project_id, project.project_id);
        let after = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(after.migrated_progress_files, 0);
    }

    #[test]
    fn shadow_comparison_is_read_only_and_detects_projection_drift() {
        let dir = tempdir().unwrap();
        let runtime = Runtime::open(dir.path());
        runtime
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();
        runtime.write_compatibility_projections().unwrap();
        assert!(runtime
            .compatibility_projection_mismatches()
            .unwrap()
            .is_empty());

        let position = dir.path().join(".kbd-orchestrator/position.json");
        fs::write(&position, b"{\"sourceRevision\":0}\n").unwrap();
        assert_eq!(
            runtime.compatibility_projection_mismatches().unwrap(),
            vec![PathBuf::from("position.json")]
        );
        assert_eq!(fs::read(position).unwrap(), b"{\"sourceRevision\":0}\n");
    }

    #[test]
    fn replicated_history_must_strictly_extend_the_local_chain() {
        let source_dir = tempdir().unwrap();
        let source = Runtime::open(source_dir.path());
        let initialized = source
            .initialize("project", "run", actor(ActorKind::Operator, "codex"))
            .unwrap();

        let target_dir = tempdir().unwrap();
        let target = Runtime::open(target_dir.path());
        let imported = target.import_events(&source.events().unwrap()).unwrap();
        assert_eq!(imported, initialized);

        let divergent_dir = tempdir().unwrap();
        let divergent = Runtime::open(divergent_dir.path());
        divergent
            .initialize("project", "other-run", actor(ActorKind::Operator, "claude"))
            .unwrap();
        assert!(matches!(
            divergent.import_events(&source.events().unwrap()),
            Err(RuntimeError::InvalidState(_))
        ));
    }

    #[test]
    fn canonical_runtime_is_outside_repository_and_uses_tracked_identity() {
        let project = tempdir().unwrap();
        let data = tempdir().unwrap();
        let runtime = Runtime::open_canonical_at(project.path(), data.path()).unwrap();
        let manifest: ProjectManifest = serde_json::from_reader(
            File::open(project.path().join(".prometheus/project.json")).unwrap(),
        )
        .unwrap();
        assert!(runtime.runtime_root().starts_with(data.path()));
        assert!(!runtime.runtime_root().starts_with(project.path()));
        assert!(runtime.runtime_root().ends_with(&manifest.project_id));

        let reopened = Runtime::open_canonical_at(project.path(), data.path()).unwrap();
        assert_eq!(runtime.runtime_root(), reopened.runtime_root());
        assert_eq!(
            runtime.project_manifest(false).unwrap().unwrap(),
            reopened.project_manifest(false).unwrap().unwrap()
        );
        let registry = registry::ProjectRegistry::open_at(data.path());
        let registration = registry.lookup_path(project.path()).unwrap().unwrap();
        assert_eq!(registration.project_id, manifest.project_id);
        assert_eq!(
            registry.lookup_project(&manifest.project_id).unwrap().len(),
            1
        );
    }

    #[test]
    fn registered_open_recovers_torn_tail_before_loro_reconciliation() {
        let project = tempdir().unwrap();
        let data = tempdir().unwrap();
        let runtime = Runtime::open_canonical_at(project.path(), data.path()).unwrap();
        let initialized = runtime
            .initialize(
                runtime.project_manifest(false).unwrap().unwrap().project_id,
                "run-a",
                actor(ActorKind::Operator, "codex"),
            )
            .unwrap();
        let mut journal = OpenOptions::new()
            .append(true)
            .open(runtime.events_path())
            .unwrap();
        journal.write_all(b"{interrupted").unwrap();
        journal.sync_all().unwrap();

        let reopened =
            Runtime::open_registered_at(project.path(), data.path(), &initialized.project_id)
                .unwrap();

        assert_eq!(reopened.replay_authority().unwrap().revision, 1);
        assert!(fs::read(reopened.events_path()).unwrap().ends_with(b"\n"));
        assert_eq!(
            fs::read_dir(reopened.journal_root())
                .unwrap()
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("events.jsonl.torn-")
                        && entry.path().extension().is_some_and(|ext| ext == "archive")
                })
                .count(),
            1
        );
    }

    #[test]
    fn startup_reconciles_a_fsynced_replica_journal_missing_from_loro() {
        let fixture = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let source = fixture.path().join("source");
        fs::create_dir_all(&source).unwrap();
        let source_runtime = Runtime::open(&source);
        source_runtime
            .initialize(&project_id, "run-a", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let source_events = source_runtime.events().unwrap();

        let project_root = fixture.path().join("checkout");
        fs::create_dir_all(&project_root).unwrap();
        atomic_json(
            &project_root.join(".prometheus/project.json"),
            &serde_json::json!({
                "schemaVersion": "1",
                "projectId": project_id.clone(),
                "repositoryFingerprint": "sha256:test"
            }),
        )
        .unwrap();
        let runtime = Runtime {
            root: fixture.path().join("data/projects").join(&project_id),
            project_root,
            replica_id: "replica-a".into(),
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: false,
        };
        fs::create_dir_all(runtime.journal_root()).unwrap();
        let mut journal = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(runtime.events_path())
            .unwrap();
        for event in &source_events {
            serde_json::to_writer(&mut journal, event).unwrap();
            journal.write_all(b"\n").unwrap();
        }
        journal.sync_all().unwrap();

        let document = runtime.project_document().unwrap();
        assert!(document.events().unwrap().is_empty());
        assert_eq!(runtime.reconcile_project_document().unwrap(), 1);
        assert_eq!(runtime.reconcile_project_document().unwrap(), 0);
        assert_eq!(document.events().unwrap(), source_events);
        assert_eq!(runtime.replay().unwrap().revision, 1);
    }

    #[test]
    fn same_machine_replicas_converge_through_the_shared_project_document() {
        let fixture = tempdir().unwrap();
        let first_root = fixture.path().join("first");
        let second_root = fixture.path().join("second");
        let data_root = fixture.path().join("data");
        fs::create_dir_all(&first_root).unwrap();
        fs::create_dir_all(second_root.join(".prometheus")).unwrap();

        let first = Runtime::open_canonical_at(&first_root, &data_root).unwrap();
        let project_id = first.project_manifest(false).unwrap().unwrap().project_id;
        let initialized = first
            .initialize(project_id, "run-a", actor(ActorKind::Operator, "operator"))
            .unwrap();
        fs::copy(
            first_root.join(".prometheus/project.json"),
            second_root.join(".prometheus/project.json"),
        )
        .unwrap();
        let second = Runtime::open_canonical_at(&second_root, &data_root).unwrap();
        assert_ne!(first.replica_id(), second.replica_id());
        assert_eq!(
            authority_state(second.replay().unwrap()),
            authority_state(initialized.clone())
        );

        let actor = actor(ActorKind::Harness, "replica-two");
        let claimed = second
            .execute_command(CommandEnvelope {
                schema_version: "2".into(),
                project_id: initialized.project_id.clone(),
                run_id: initialized.run_id.clone(),
                command_id: "claim-on-second".into(),
                frontier: Some(initialized.frontier.clone()),
                expected_revision: 0,
                actor: actor.clone(),
                command: CommandKind::ClaimAcquire {
                    scope: "phase:sync".into(),
                    mode: ClaimMode::Shared,
                    ttl_seconds: 300,
                    holder_id: actor.id,
                },
            })
            .unwrap()
            .state;
        assert_eq!(claimed.claims.len(), 1);
        let converged = first.replay().unwrap();
        assert_eq!(converged.frontier, claimed.frontier);
        assert_eq!(converged.claims, claimed.claims);
    }

    #[test]
    fn v1_journal_migration_archives_resigns_and_is_idempotent() {
        let fixture = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let source_runtime = Runtime::open(fixture.path().join("source"));
        let source_state = source_runtime
            .initialize(&project_id, "run-a", actor(ActorKind::Operator, "codex"))
            .unwrap();
        let source_events = source_runtime.events().unwrap();

        let project_root = fixture.path().join("checkout");
        fs::create_dir_all(&project_root).unwrap();
        atomic_json(
            &project_root.join(".prometheus/project.json"),
            &serde_json::json!({
                "schemaVersion": "1",
                "projectId": project_id.clone(),
                "repositoryFingerprint": "sha256:test"
            }),
        )
        .unwrap();
        let runtime = Runtime {
            root: fixture.path().join("data/projects").join(&project_id),
            project_root,
            replica_id: "initial-replica".into(),
            key_storage: KeyStorage::PlatformCredentialStore,
            read_only: false,
        };
        fs::create_dir_all(runtime.runtime_root()).unwrap();
        let legacy_path = runtime.runtime_root().join("events.jsonl");
        write_event_file_atomic(&legacy_path, &source_events).unwrap();
        let legacy_bytes = fs::read(&legacy_path).unwrap();

        let signer = DeviceSigner::generate();
        let migrated = runtime
            .migrate_v1_journal_inner(Some(&signer))
            .unwrap()
            .unwrap();
        assert!(!migrated.already_migrated);
        assert!(!legacy_path.exists());
        assert_eq!(fs::read(&migrated.archive_journal).unwrap(), legacy_bytes);
        assert!(migrated.rollback_instructions.is_file());
        let active = read_event_file(&migrated.active_journal).unwrap();
        assert_eq!(active.len(), source_events.len());
        for (event, source) in active.iter().zip(&source_events) {
            assert_eq!(event.replica_id, "initial-replica");
            let provenance = event.migration_provenance.as_ref().unwrap();
            assert_eq!(provenance.source_event_id, source.event_id);
            assert_eq!(provenance.source_integrity_hash, source.integrity_hash);
        }
        let folded = runtime.project_document().unwrap().fold().unwrap();
        assert_eq!(folded.project_id, source_state.project_id);
        assert_eq!(folded.run_id, source_state.run_id);
        assert_eq!(folded.lifecycle, source_state.lifecycle);

        let repeated = runtime
            .migrate_v1_journal_inner(Some(&signer))
            .unwrap()
            .unwrap();
        assert!(repeated.already_migrated);
        assert_eq!(repeated.archive_sha256, migrated.archive_sha256);
    }

    #[test]
    fn every_repository_ledger_shape_is_audited_before_recoverable_migration() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source_root = repository.join(".kbd-orchestrator");
        if !source_root.exists() {
            return;
        }
        let mut source_ledgers = Vec::new();
        collect_named_files(
            &source_root.join("phases"),
            "progress.json",
            &mut source_ledgers,
        )
        .unwrap();
        let dir = tempdir().unwrap();
        for source in &source_ledgers {
            let relative = source.strip_prefix(&source_root).unwrap();
            let destination = dir.path().join(".kbd-orchestrator").join(relative);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            fs::copy(source, destination).unwrap();
        }
        let runtime = Runtime::open(dir.path());
        let check = runtime.migrate_legacy_ledgers(false).unwrap();
        assert_eq!(check.progress_files, source_ledgers.len() as u64);
        assert_eq!(check.invalid_files, 0);
        if check.alias_conflicts > 0 {
            assert!(matches!(
                runtime.migrate_legacy_ledgers(true),
                Err(RuntimeError::InvalidState(_))
            ));
            let backups = runtime.root.join("migration-backups");
            assert!(fs::read_dir(&backups).unwrap().any(|entry| {
                entry
                    .ok()
                    .is_some_and(|entry| entry.path().join("manifest.json").is_file())
            }));
            assert_eq!(runtime.replay().unwrap().revision, 0);
            return;
        }
        let applied = runtime.migrate_legacy_ledgers(true).unwrap();
        assert_eq!(
            applied.migrated_progress_files,
            check.migrated_progress_files
        );
        assert!(applied.backup_directory.unwrap().exists());
        let mut migrated_ledgers = Vec::new();
        collect_named_files(
            &dir.path().join(".kbd-orchestrator/phases"),
            "progress.json",
            &mut migrated_ledgers,
        )
        .unwrap();
        let migrated_root = dir.path().join(".kbd-orchestrator");
        let mut protected_legacy_files = 0_u64;
        for ledger in migrated_ledgers {
            let value: serde_json::Value =
                serde_json::from_reader(File::open(&ledger).unwrap()).unwrap();
            if value["generatedBy"] != "kbd-runtime" {
                let relative = ledger.strip_prefix(&migrated_root).unwrap();
                assert_eq!(
                    fs::read(&ledger).unwrap(),
                    fs::read(source_root.join(relative)).unwrap()
                );
                protected_legacy_files += u64::from(value["schemaVersion"] != "2");
                continue;
            }
            assert_eq!(value["schemaVersion"], "2");
            let rows = value["changes"].as_array().unwrap();
            let ids = rows
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<std::collections::HashSet<_>>();
            assert_eq!(ids.len(), rows.len());
        }
        assert_eq!(
            runtime
                .migrate_legacy_ledgers(false)
                .unwrap()
                .migrated_progress_files,
            protected_legacy_files
        );
    }
}

#[cfg(test)]
mod projection_ownership_tests {
    use super::projection_is_writable;
    use std::io::Write;

    fn temp_file(name: &str, body: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kbd-proj-own-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(body.as_bytes()).unwrap();
        path
    }

    /// THE REGRESSION. A hand-maintained ledger must survive a transition.
    ///
    /// Before the guard, the projection loop replaced every phase's
    /// `progress.json` wholesale, destroying externally-maintained content with
    /// no warning — the file still existed and still parsed, so the next reader
    /// trusted a fabricated value.
    #[test]
    fn a_file_without_the_marker_is_not_ours_to_overwrite() {
        let path = temp_file(
            "foreign",
            r#"{"completion":{"implementation":{"completed":16,"total":16}}}"#,
        );
        assert!(
            !projection_is_writable(&path, false),
            "a progress.json with no `generatedBy` marker was written by \
             something else; overwriting it is committed data loss"
        );
    }

    #[test]
    fn a_file_the_runtime_wrote_is_ours() {
        let path = temp_file("ours", r#"{"generatedBy":"kbd-runtime","phase":"x"}"#);
        assert!(projection_is_writable(&path, false));
    }

    /// Another writer's marker must not be mistaken for ours.
    #[test]
    fn a_different_generator_is_not_ours() {
        let path = temp_file("other", r#"{"generatedBy":"some-other-tool"}"#);
        assert!(!projection_is_writable(&path, false));
    }

    /// Bootstrapping still works — the guard blocks overwrites, not first writes.
    #[test]
    fn an_absent_file_is_ours_so_the_first_write_still_happens() {
        let missing = std::env::temp_dir()
            .join(format!("kbd-proj-absent-{}", std::process::id()))
            .join("progress.json");
        let _ = std::fs::remove_file(&missing);
        assert!(
            projection_is_writable(&missing, false),
            "an absent path must be writable or the runtime can never \
             initialise a phase"
        );
    }

    /// A LEGACY ledger is ours — migration depends on it.
    ///
    /// `migrate_legacy_ledgers` reads these into runtime state (taking a backup
    /// first), and the projection loop writes them back in the new shape.
    ///
    /// CORRECTED when the GitHub issue landed. This test previously asserted the
    /// property against `projection_is_writable(_, false)` — the ROUTINE path — and
    /// so encoded the very defect that was reported: that an unattended
    /// projection may overwrite a legacy ledger. Migration is the path that may
    /// convert these files, because it backs them up first; routine projection
    /// is not, because it does not.
    #[test]
    fn a_legacy_ledger_is_ours_to_migrate() {
        let path = temp_file(
            "legacy",
            r#"{"phase":"phase-x","changes_completed":1,"changes_total":2}"#,
        );
        assert!(
            projection_is_writable(&path, true),
            "migrate_legacy_ledgers must be able to convert legacy counters; \
             refusing here would break migration while protecting nothing"
        );
        assert!(
            !projection_is_writable(&path, false),
            "...but the UNATTENDED loop must not touch it — that is the reported \
             issue, and it has no backup to fall back on"
        );
    }

    /// The discriminator must be the SHAPE, not merely the absence of a marker.
    ///
    /// A foreign file with neither the marker nor legacy counters is the case
    /// the guard exists for.
    #[test]
    fn a_modern_foreign_ledger_is_still_not_ours() {
        let path = temp_file(
            "modern-foreign",
            r#"{"completion":{"implementation":{"completed":16,"total":16}}}"#,
        );
        assert!(
            !projection_is_writable(&path, false),
            "a nested `completion` object with no marker is someone else's \
             modern ledger — the exact file that was silently destroyed"
        );
    }

    /// Unparseable bytes are NOT ours. Replacing a file we cannot understand is
    /// exactly the destructive act the guard exists to prevent.
    #[test]
    fn an_unparseable_file_is_not_ours() {
        let path = temp_file("corrupt", "{ this is not json");
        assert!(
            !projection_is_writable(&path, false),
            "a corrupt file is more likely someone's in-progress work than a \
             runtime artifact; skip it rather than destroy it"
        );
    }
}

#[cfg(test)]
mod projection_guard_migration_tests {
    use super::projection_is_writable;
    use std::io::Write;

    fn f(name: &str, body: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kbd-guard-mig-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        std::fs::File::create(&path)
            .unwrap()
            .write_all(body.as_bytes())
            .unwrap();
        path
    }

    /// THE FILE THIS BUG ACTUALLY DESTROYED.
    ///
    /// A ledger carrying legacy counters AND a modern `completion` object — the
    /// real shape in this repository. A counters-only check would still have
    /// overwritten it, which is why the discriminator is "old shape and nothing
    /// newer" rather than "has old keys".
    #[test]
    fn a_live_ledger_with_both_shapes_is_protected_from_routine_projection() {
        let path = f(
            "both-shapes",
            r#"{"changes_completed":16,"changes_total":16,
                "completion":{"implementation":{"completed":16,"total":16}}}"#,
        );
        assert!(
            !projection_is_writable(&path, false),
            "routine projection must NOT overwrite a live ledger that carries a \
             modern `completion` object, even though it also keeps the legacy \
             counters for compatibility"
        );
    }

    /// THE FILED ISSUE. A pure-LEGACY ledger must survive routine projection.
    ///
    /// Old counters, no `completion` key — the shape carried by phases that
    /// predate the current schema. The earlier rule
    /// (`has_legacy_counters && !has_modern_shape`) returned TRUE here, so the
    /// guard protected modern ledgers and left the oldest ones exposed to
    /// unattended overwrite. Reported against this repo; the reporter was right.
    ///
    /// Legacy CONVERSION still works — it belongs to `migrate_legacy_ledgers`,
    /// which backs the file up first. See the pair below.
    #[test]
    fn a_pure_legacy_ledger_survives_routine_projection() {
        let path = f(
            "pure-legacy-routine",
            r#"{"phase":"old","changes_completed":3,"changes_total":7}"#,
        );
        assert!(
            !projection_is_writable(&path, false),
            "routine projection overwrote a pure-legacy ledger. The unattended \
             loop has no backup, so this is committed data loss for exactly the \
             phases whose ledgers are oldest."
        );
    }

    /// ...and migration still converts that same file, because it backs up first.
    #[test]
    fn migration_still_converts_a_pure_legacy_ledger() {
        let path = f(
            "pure-legacy-migrating",
            r#"{"phase":"old","changes_completed":3,"changes_total":7}"#,
        );
        assert!(
            projection_is_writable(&path, true),
            "migrate_legacy_ledgers must still be able to convert legacy files; \
             refusing here would break migration while protecting nothing"
        );
    }

    /// A PURE-modern foreign ledger is protected even from `migrate --apply`.
    ///
    /// Found by end-to-end probe, not by reasoning: after the first version of
    /// this guard, `kbd migrate --apply` still rewrote a ledger holding only a
    /// `completion` object. A backup does not make that acceptable — the file
    /// is already in a current shape, so it is not a migration candidate at
    /// all, and rewriting it reintroduces the same data loss behind an
    /// operator-invoked command instead of an unattended one.
    #[test]
    fn a_pure_modern_foreign_ledger_survives_even_migration() {
        let path = f(
            "pure-modern",
            r#"{"completion":{"implementation":{"completed":16,"total":16}}}"#,
        );
        assert!(
            !projection_is_writable(&path, true),
            "a ledger with a modern `completion` object and NO legacy counters \
             is not a migration candidate; converting it destroys someone \
             else's current-shape data"
        );
    }

    /// ...but migration MUST still convert it, because a backup was taken first.
    ///
    /// This is the pair that forced the routine/migration split. One rule for
    /// both paths had to either break migration or leave the corruption in
    /// place — the repository's own ledgers made that unavoidable.
    #[test]
    fn migration_may_convert_the_same_file() {
        let path = f(
            "both-shapes-mig",
            r#"{"changes_completed":16,"changes_total":16,
                "completion":{"implementation":{"completed":16,"total":16}}}"#,
        );
        assert!(
            projection_is_writable(&path, true),
            "migrate_legacy_ledgers backs every ledger up before converting; \
             refusing here would break migration while protecting nothing"
        );
    }
}
