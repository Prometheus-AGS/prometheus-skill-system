use chrono::{DateTime, Utc};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

use crate::{
    read_project_manifest, DeviceSigner, Event, MigrationProvenance, ProjectManifest, Result,
    Runtime, RuntimeError, SubmodulePin, EVENT_SCHEMA_VERSION,
};

pub const REGISTRY_SCHEMA_VERSION: &str = "1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ReplicaKind {
    Standalone,
    Worktree,
    Submodule,
    Bare,
    Ci,
    Mobile,
    Recovered,
}

impl ReplicaKind {
    fn authority_rank(&self) -> u8 {
        match self {
            Self::Standalone => 0,
            Self::Worktree => 1,
            Self::Submodule => 2,
            Self::Ci => 3,
            Self::Bare => 4,
            Self::Mobile => 5,
            Self::Recovered => 6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParentLinkage {
    pub path: String,
    pub project_id: Option<String>,
    pub replica_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaRegistration {
    pub project_id: String,
    pub replica_id: String,
    pub machine_id: String,
    pub kind: ReplicaKind,
    pub parent: Option<ParentLinkage>,
    pub head: Option<String>,
    pub origin: Option<String>,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_reason: Option<String>,
    pub registered_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionRedirect {
    pub former_project_id: String,
    pub into_project_id: String,
    pub replica_id: String,
    pub path: String,
    pub backup_path: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistryDocument {
    pub schema_version: String,
    pub machine_id: String,
    pub replicas: BTreeMap<String, ReplicaRegistration>,
    #[serde(default)]
    pub redirects: BTreeMap<String, AdoptionRedirect>,
}

impl RegistryDocument {
    fn new() -> Self {
        Self {
            schema_version: REGISTRY_SCHEMA_VERSION.into(),
            machine_id: Uuid::new_v4().to_string(),
            replicas: BTreeMap::new(),
            redirects: BTreeMap::new(),
        }
    }

    pub fn project_replicas(&self, project_id: &str) -> Vec<(&str, &ReplicaRegistration)> {
        self.replicas
            .iter()
            .filter(|(_, replica)| replica.project_id == project_id)
            .map(|(path, replica)| (path.as_str(), replica))
            .collect()
    }

    pub fn authoritative_replica(&self, project_id: &str) -> Option<(&str, &ReplicaRegistration)> {
        self.project_replicas(project_id)
            .into_iter()
            .min_by_key(|(path, replica)| (replica.kind.authority_rank(), *path))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateCandidate {
    pub path: String,
    pub project_id: String,
    pub replica_id: String,
    pub origin_match: bool,
    pub head_match: bool,
    pub authoritative: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistrationOutcome {
    pub path: String,
    pub registration: ReplicaRegistration,
    pub created: bool,
    pub duplicate_candidates: Vec<DuplicateCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MissingRegistration {
    pub path: String,
    pub project_id: String,
    pub replica_id: String,
    pub kind: ReplicaKind,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistryPruneReport {
    pub apply_requested: bool,
    pub applied: bool,
    pub evaluated_at: DateTime<Utc>,
    pub registry_path: String,
    pub retained_registrations: usize,
    pub candidates: Vec<MissingRegistration>,
    pub removed: Vec<MissingRegistration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistryPruneReceipt {
    pub schema_version: String,
    pub operation_id: String,
    pub prepared_at: DateTime<Utc>,
    pub registry_path: String,
    pub runtime_root: String,
    pub backup_path: String,
    pub backup_sha256: String,
    pub checksum_path: String,
    pub planned_registry_sha256: String,
    pub removed: Vec<MissingRegistration>,
    pub retained_registrations: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleScanResult {
    pub parent_path: String,
    pub pins: Vec<SubmodulePin>,
    pub skipped: Vec<String>,
}

pub fn scan_submodule_pins(project_root: impl AsRef<Path>) -> Result<SubmoduleScanResult> {
    let parent = canonical_existing_path(project_root.as_ref())?;
    let output = Command::new("git")
        .arg("-C")
        .arg(&parent)
        .args(["ls-files", "--stage", "-z"])
        .output()?;
    if !output.status.success() {
        return Err(RuntimeError::InvalidState(format!(
            "{} is not a readable Git work tree",
            parent.display()
        )));
    }
    let mut pins = Vec::new();
    let mut skipped = Vec::new();
    for entry in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let metadata = std::str::from_utf8(&entry[..tab]).map_err(|_| {
            RuntimeError::InvalidState("gitlink metadata must be valid UTF-8".into())
        })?;
        let mut fields = metadata.split_whitespace();
        if fields.next() != Some("160000") {
            continue;
        }
        let Some(gitlink_sha) = fields.next() else {
            continue;
        };
        let path = std::str::from_utf8(&entry[tab + 1..])
            .map_err(|_| RuntimeError::InvalidState("gitlink path must be valid UTF-8".into()))?;
        let child_root = parent.join(path);
        let Some(manifest) = read_project_manifest(&child_root)? else {
            skipped.push(format!("{path}: child project manifest is unavailable"));
            continue;
        };
        pins.push(SubmodulePin {
            path: path.to_owned(),
            child_project_id: manifest.project_id,
            gitlink_sha: gitlink_sha.to_owned(),
        });
    }
    pins.sort_by(|left, right| left.path.cmp(&right.path));
    skipped.sort();
    Ok(SubmoduleScanResult {
        parent_path: path_key(&parent)?,
        pins,
        skipped,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionPlan {
    pub source_path: String,
    pub former_project_id: String,
    pub into_project_id: String,
    pub source_replica_id: Option<String>,
    pub target_authority_path: String,
    pub source_event_count: usize,
    pub source_event_hashes: Vec<String>,
    pub backup_root: String,
    pub source_kind: ReplicaKind,
    pub target_kind: ReplicaKind,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionBackupEntry {
    pub source: String,
    pub backup: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionBackupManifest {
    pub schema_version: String,
    pub former_project_id: String,
    pub into_project_id: String,
    pub created_at: DateTime<Utc>,
    pub files: Vec<AdoptionBackupEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionResult {
    pub plan: AdoptionPlan,
    pub registration: ReplicaRegistration,
    pub redirect: AdoptionRedirect,
    pub migrated_journal: String,
    pub backup_manifest: String,
}

#[derive(Debug, Clone)]
pub struct ProjectRegistry {
    data_root: PathBuf,
    root: PathBuf,
}

impl ProjectRegistry {
    pub fn open() -> Self {
        let data_root = std::env::var_os("PROMETHEUS_DATA_DIR")
            .map(PathBuf::from)
            .or_else(dirs_next::data_local_dir)
            .unwrap_or_else(|| std::env::temp_dir().join("prometheus-data"));
        Self::open_at(data_root)
    }

    pub fn open_at(data_root: impl AsRef<Path>) -> Self {
        let data_root = data_root.as_ref().to_path_buf();
        Self {
            root: data_root.join("prometheus").join("kbd"),
            data_root,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn registry_path(&self) -> PathBuf {
        self.root.join("registry.json")
    }

    pub fn lock_path(&self) -> PathBuf {
        self.root.join("registry.lock")
    }

    pub fn load(&self) -> Result<RegistryDocument> {
        // Writers replace registry.json atomically. Reading one published inode
        // requires neither a probe nor a writable lock file.
        self.read_existing()
    }

    /// Inventory replica registrations whose recorded paths do not exist.
    ///
    /// This is the dry-run maintenance boundary: it takes a shared registry
    /// lock and never creates or rewrites `registry.json`. Metadata errors are
    /// returned instead of being treated as proof that a registration is
    /// missing, so cleanup always fails closed.
    pub fn inventory_missing(&self) -> Result<RegistryPruneReport> {
        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_shared()?;
        let result = (|| {
            let registry_path = self.registry_path();
            let (mut candidates, retained_registrations) = if registry_path.exists() {
                let document = self.read_existing()?;
                let retained_registrations = document.replicas.len();
                (missing_registrations(&document)?, retained_registrations)
            } else {
                (Vec::new(), 0)
            };
            candidates.sort_by(|left, right| left.path.cmp(&right.path));
            Ok(RegistryPruneReport {
                apply_requested: false,
                applied: false,
                evaluated_at: Utc::now(),
                registry_path: path_key(&registry_path)?,
                retained_registrations,
                candidates,
                removed: Vec::new(),
                backup_path: None,
                backup_sha256: None,
                checksum_path: None,
                receipt_path: None,
            })
        })();
        FileExt::unlock(&lock)?;
        result
    }

    /// Inventory or explicitly apply removal of registrations whose paths are
    /// absent when evaluated under the registry lock.
    pub fn prune_missing(&self, apply: bool) -> Result<RegistryPruneReport> {
        if !apply {
            return self.inventory_missing();
        }

        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_exclusive()?;
        let result = (|| {
            let evaluated_at = Utc::now();
            let registry_path = self.registry_path();
            let registry_path_string = path_key(&registry_path)?;
            if !registry_path.exists() {
                return Ok(RegistryPruneReport {
                    apply_requested: true,
                    applied: false,
                    evaluated_at,
                    registry_path: registry_path_string,
                    retained_registrations: 0,
                    candidates: Vec::new(),
                    removed: Vec::new(),
                    backup_path: None,
                    backup_sha256: None,
                    checksum_path: None,
                    receipt_path: None,
                });
            }

            let mut document = self.read_existing()?;
            let mut candidates = missing_registrations(&document)?;
            candidates.sort_by(|left, right| left.path.cmp(&right.path));
            if candidates.is_empty() {
                return Ok(RegistryPruneReport {
                    apply_requested: true,
                    applied: false,
                    evaluated_at,
                    registry_path: registry_path_string,
                    retained_registrations: document.replicas.len(),
                    candidates,
                    removed: Vec::new(),
                    backup_path: None,
                    backup_sha256: None,
                    checksum_path: None,
                    receipt_path: None,
                });
            }

            for candidate in &candidates {
                document.replicas.remove(&candidate.path);
            }

            let original_bytes = fs::read(&registry_path)?;
            let backup_sha256 = format!("{:x}", Sha256::digest(&original_bytes));
            let planned_registry_sha256 =
                format!("{:x}", Sha256::digest(registry_document_bytes(&document)?));
            let operation_id = format!(
                "{}-{}",
                evaluated_at.format("%Y%m%dT%H%M%S%.fZ"),
                Uuid::new_v4()
            );
            let backup_root = self
                .root
                .join("registry-maintenance-backups")
                .join(&operation_id);
            fs::create_dir_all(&backup_root)?;
            let backup_path = backup_root.join("registry.json");
            let checksum_path = backup_root.join("registry.sha256");
            let receipt_path = backup_root.join("receipt.json");
            let rollback_path = backup_root.join("ROLLBACK.md");

            write_new_bytes(&backup_path, &original_bytes)?;
            write_new_bytes(
                &checksum_path,
                format!("{backup_sha256}  registry.json\n").as_bytes(),
            )?;
            let receipt = RegistryPruneReceipt {
                schema_version: "1".into(),
                operation_id,
                prepared_at: evaluated_at,
                registry_path: registry_path_string.clone(),
                runtime_root: path_key(&self.root.join("projects"))?,
                backup_path: path_key(&backup_path)?,
                backup_sha256: backup_sha256.clone(),
                checksum_path: path_key(&checksum_path)?,
                planned_registry_sha256,
                removed: candidates.clone(),
                retained_registrations: document.replicas.len(),
            };
            write_json_file(&receipt_path, &receipt)?;
            write_registry_prune_rollback(&rollback_path, &receipt)?;
            crate::platform::sync_directory(&backup_root)?;
            if let Some(parent) = backup_root.parent() {
                crate::platform::sync_directory(parent)?;
            }

            self.write_locked(&document)?;

            Ok(RegistryPruneReport {
                apply_requested: true,
                applied: true,
                evaluated_at,
                registry_path: registry_path_string,
                retained_registrations: document.replicas.len(),
                candidates: candidates.clone(),
                removed: candidates,
                backup_path: Some(path_key(&backup_path)?),
                backup_sha256: Some(backup_sha256),
                checksum_path: Some(path_key(&checksum_path)?),
                receipt_path: Some(path_key(&receipt_path)?),
            })
        })();
        FileExt::unlock(&lock)?;
        result
    }

    pub fn register_existing(&self, project_root: impl AsRef<Path>) -> Result<RegistrationOutcome> {
        self.register_existing_inner(project_root.as_ref(), None)
    }

    /// Register an existing declared replica with an operator-provided kind.
    /// This is reserved for migration evidence that cannot be inferred from
    /// the current process environment, such as an offline CI checkout.
    pub fn register_existing_as(
        &self,
        project_root: impl AsRef<Path>,
        kind: ReplicaKind,
    ) -> Result<RegistrationOutcome> {
        self.register_existing_inner(project_root.as_ref(), Some(kind))
    }

    /// Materialize a path-stable, read-only replica for a retained runtime
    /// whose original checkout no longer exists. No identity relationship is
    /// inferred: the runtime directory UUID remains the project UUID.
    pub fn register_recovered(&self, project_id: &str) -> Result<RegistrationOutcome> {
        Uuid::parse_str(project_id).map_err(|_| {
            RuntimeError::InvalidState(format!("recovered project id {project_id} is not a UUID"))
        })?;
        let runtime_root = self.root.join("projects").join(project_id);
        if !runtime_root.is_dir() {
            return Err(RuntimeError::InvalidState(format!(
                "recovered runtime {} does not exist",
                runtime_root.display()
            )));
        }
        let recovered_root = self.root.join("recovered-projects").join(project_id);
        fs::create_dir_all(recovered_root.join(".prometheus"))?;
        let manifest_path = recovered_root.join(".prometheus/project.json");
        if !manifest_path.exists() {
            let manifest = ProjectManifest {
                schema_version: "1".into(),
                project_id: project_id.into(),
                repository_fingerprint: format!(
                    "sha256:{:x}",
                    Sha256::digest(format!("recovered:{project_id}").as_bytes())
                ),
            };
            crate::atomic_json(&manifest_path, &serde_json::to_value(manifest)?)?;
        }
        crate::atomic_text(
            &recovered_root.join("RECOVERY.md"),
            &format!(
                "# Recovered KBD replica\n\n\
                 Project ID: `{project_id}`\n\n\
                 The original checkout was absent during control-plane recovery. This managed path preserves the declared UUID and exposes retained history read-only. It must not be adopted into another project without explicit operator adjudication.\n"
            ),
        )?;
        self.register_existing_inner(&recovered_root, Some(ReplicaKind::Recovered))
    }

    fn register_existing_inner(
        &self,
        project_root: &Path,
        forced_kind: Option<ReplicaKind>,
    ) -> Result<RegistrationOutcome> {
        let canonical = canonical_existing_path(project_root)?;
        let manifest = read_project_manifest(&canonical)?.ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "{} has no .prometheus/project.json; registration never infers or creates project identity",
                canonical.display()
            ))
        })?;
        let evidence = inspect_replica(&canonical, forced_kind, &self.root)?;

        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_exclusive()?;
        let result = (|| {
            let mut document = self.load_or_create_locked()?;
            let path = path_key(&canonical)?;
            let now = Utc::now();
            let existing = document.replicas.get(&path).cloned();
            if let Some(existing) = &existing {
                if existing.project_id != manifest.project_id {
                    return Err(RuntimeError::InvalidState(format!(
                        "registered path {} changed project identity from {} to {}; use adoption or repair the manifest",
                        canonical.display(), existing.project_id, manifest.project_id
                    )));
                }
            }
            let replica_id = existing
                .as_ref()
                .map(|registration| registration.replica_id.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let registered_at = existing
                .as_ref()
                .map(|registration| registration.registered_at)
                .unwrap_or(now);
            let protected = existing.as_ref().filter(|registration| {
                (registration.read_only
                    && !registration.read_only_reason.as_deref().is_some_and(is_probe_denial))
                    || matches!(
                        registration.kind,
                        ReplicaKind::Bare
                            | ReplicaKind::Ci
                            | ReplicaKind::Mobile
                            | ReplicaKind::Recovered
                    )
            });
            let parent = protected
                .and_then(|registration| registration.parent.clone())
                .or_else(|| resolve_parent_replica(&evidence.parent, &document));
            let registration = ReplicaRegistration {
                project_id: manifest.project_id.clone(),
                replica_id,
                machine_id: document.machine_id.clone(),
                kind: protected
                    .map(|registration| registration.kind.clone())
                    .unwrap_or(evidence.kind),
                parent,
                head: evidence.head,
                origin: evidence.origin,
                read_only: protected.is_some() || evidence.read_only,
                read_only_reason: protected
                    .and_then(|registration| registration.read_only_reason.clone())
                    .or(evidence.read_only_reason),
                registered_at,
                updated_at: now,
            };
            document.replicas.insert(path.clone(), registration.clone());
            let duplicate_candidates = duplicate_candidates(&document, &path, &registration);
            self.write_locked(&document)?;
            Ok(RegistrationOutcome {
                path,
                registration,
                created: existing.is_none(),
                duplicate_candidates,
            })
        })();
        FileExt::unlock(&lock)?;
        result
    }

    pub fn lookup_project(&self, project_id: &str) -> Result<Vec<(PathBuf, ReplicaRegistration)>> {
        let document = self.load()?;
        Ok(document
            .replicas
            .into_iter()
            .filter(|(_, replica)| replica.project_id == project_id)
            .map(|(path, replica)| (PathBuf::from(path), replica))
            .collect())
    }

    pub fn lookup_path(
        &self,
        project_root: impl AsRef<Path>,
    ) -> Result<Option<ReplicaRegistration>> {
        let canonical = canonical_existing_path(project_root.as_ref())?;
        Ok(self.load()?.replicas.get(&path_key(&canonical)?).cloned())
    }

    pub fn plan_adoption(
        &self,
        source_path: impl AsRef<Path>,
        into_project_id: &str,
    ) -> Result<AdoptionPlan> {
        let source_path = canonical_existing_path(source_path.as_ref())?;
        let source_manifest = read_project_manifest(&source_path)?.ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "{} has no .prometheus/project.json",
                source_path.display()
            ))
        })?;
        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_shared()?;
        let result = (|| {
            let document = self.read_existing()?;
            self.adoption_plan_locked(&document, &source_path, &source_manifest, into_project_id)
        })();
        FileExt::unlock(&lock)?;
        result
    }

    pub fn apply_adoption(
        &self,
        source_path: impl AsRef<Path>,
        into_project_id: &str,
    ) -> Result<AdoptionResult> {
        self.apply_adoption_inner(source_path.as_ref(), into_project_id, None)
    }

    fn apply_adoption_inner(
        &self,
        source_path: &Path,
        into_project_id: &str,
        signer_override: Option<&DeviceSigner>,
    ) -> Result<AdoptionResult> {
        let source_path = canonical_existing_path(source_path)?;
        let source_manifest = read_project_manifest(&source_path)?.ok_or_else(|| {
            RuntimeError::InvalidState(format!(
                "{} has no .prometheus/project.json",
                source_path.display()
            ))
        })?;
        let evidence = inspect_replica(&source_path, None, &self.root)?;
        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_exclusive()?;
        let result = (|| {
            let mut document = self.load_or_create_locked()?;
            let plan = self.adoption_plan_locked(
                &document,
                &source_path,
                &source_manifest,
                into_project_id,
            )?;
            if plan.source_kind == ReplicaKind::Standalone
                && plan.target_kind == ReplicaKind::Standalone
            {
                return Err(RuntimeError::InvalidState(
                    "standalone-to-standalone identity is ambiguous; adoption remains a dry-run suggestion until an explicit adjudication surface is available".into(),
                ));
            }

            let owned_signer;
            let signer = if let Some(signer) = signer_override {
                signer
            } else {
                let target_runtime = Runtime::open_registered_at(
                    Path::new(&plan.target_authority_path),
                    &self.data_root,
                    into_project_id,
                )?;
                owned_signer = target_runtime.device_signer()?;
                &owned_signer
            };
            let source_events = read_events(&self.project_events_path(&plan.former_project_id))?;
            let replica_id = Uuid::new_v4().to_string();
            let migrated_events = resign_adopted_events(
                &source_events,
                into_project_id,
                plan.source_replica_id.as_deref(),
                &replica_id,
                signer,
            )?;

            let backup_root = PathBuf::from(&plan.backup_root);
            fs::create_dir_all(&backup_root)?;
            let mut backup_entries = Vec::new();
            backup_entries.push(copy_with_checksum(
                &source_path.join(".prometheus/project.json"),
                &backup_root.join("project.json"),
            )?);
            backup_entries.push(copy_with_checksum(
                &self.registry_path(),
                &backup_root.join("registry.json"),
            )?);
            let source_journal = self.project_events_path(&plan.former_project_id);
            if source_journal.exists() {
                backup_entries.push(copy_with_checksum(
                    &source_journal,
                    &backup_root.join("events.jsonl"),
                )?);
            }
            let backup_manifest = AdoptionBackupManifest {
                schema_version: "1".into(),
                former_project_id: plan.former_project_id.clone(),
                into_project_id: into_project_id.into(),
                created_at: Utc::now(),
                files: backup_entries,
            };
            let backup_manifest_path = backup_root.join("backup-manifest.json");
            write_json_file(&backup_manifest_path, &backup_manifest)?;
            write_rollback_instructions(
                &backup_root,
                &source_path,
                &self.registry_path(),
                &replica_id,
                into_project_id,
            )?;

            let migrated_journal = self
                .root
                .join("projects")
                .join(into_project_id)
                .join("replicas")
                .join(&replica_id)
                .join("events.jsonl");
            write_event_journal(&migrated_journal, &migrated_events)?;

            let adopted_manifest = ProjectManifest {
                schema_version: source_manifest.schema_version.clone(),
                project_id: into_project_id.into(),
                repository_fingerprint: source_manifest.repository_fingerprint.clone(),
            };
            crate::atomic_json(
                &source_path.join(".prometheus/project.json"),
                &serde_json::to_value(&adopted_manifest)?,
            )?;

            let source_key = path_key(&source_path)?;
            let now = Utc::now();
            let parent = resolve_parent_replica(&evidence.parent, &document);
            let registration = ReplicaRegistration {
                project_id: into_project_id.into(),
                replica_id: replica_id.clone(),
                machine_id: document.machine_id.clone(),
                kind: evidence.kind,
                parent,
                head: evidence.head,
                origin: evidence.origin,
                read_only: evidence.read_only,
                read_only_reason: evidence.read_only_reason,
                registered_at: now,
                updated_at: now,
            };
            document
                .replicas
                .insert(source_key.clone(), registration.clone());
            let redirect = AdoptionRedirect {
                former_project_id: plan.former_project_id.clone(),
                into_project_id: into_project_id.into(),
                replica_id: replica_id.clone(),
                path: source_key,
                backup_path: path_key(&backup_root)?,
                created_at: now,
            };
            document
                .redirects
                .insert(plan.former_project_id.clone(), redirect.clone());
            self.write_locked(&document)?;

            Ok(AdoptionResult {
                plan,
                registration,
                redirect,
                migrated_journal: path_key(&migrated_journal)?,
                backup_manifest: path_key(&backup_manifest_path)?,
            })
        })();
        FileExt::unlock(&lock)?;
        result
    }

    pub fn record_redirect(&self, redirect: AdoptionRedirect) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let lock = self.open_lock()?;
        lock.lock_exclusive()?;
        let result = (|| {
            let mut document = self.load_or_create_locked()?;
            document
                .redirects
                .insert(redirect.former_project_id.clone(), redirect);
            self.write_locked(&document)
        })();
        FileExt::unlock(&lock)?;
        result
    }

    fn open_lock(&self) -> Result<File> {
        Ok(OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.lock_path())?)
    }

    fn read_existing(&self) -> Result<RegistryDocument> {
        let path = self.registry_path();
        if !path.exists() {
            return Err(RuntimeError::InvalidState(
                "KBD registry is empty; register the target project before adoption".into(),
            ));
        }
        let document: RegistryDocument = serde_json::from_reader(File::open(&path)?)?;
        if document.schema_version != REGISTRY_SCHEMA_VERSION
            || Uuid::parse_str(&document.machine_id).is_err()
        {
            return Err(RuntimeError::InvalidState(format!(
                "{} is not a valid KBD registry",
                path.display()
            )));
        }
        Ok(document)
    }

    fn adoption_plan_locked(
        &self,
        document: &RegistryDocument,
        source_path: &Path,
        source_manifest: &ProjectManifest,
        into_project_id: &str,
    ) -> Result<AdoptionPlan> {
        if source_manifest.project_id == into_project_id {
            return Err(RuntimeError::InvalidState(format!(
                "{} is already a replica of project {}",
                source_path.display(),
                into_project_id
            )));
        }
        let (target_path, target) =
            document
                .authoritative_replica(into_project_id)
                .ok_or_else(|| {
                    RuntimeError::InvalidState(format!(
                        "target project {into_project_id} is not registered"
                    ))
                })?;
        let source_key = path_key(source_path)?;
        let source_registration = document.replicas.get(&source_key);
        let (source_kind, _) = replica_kind(source_path, None);
        let source_events = read_events(&self.project_events_path(&source_manifest.project_id))?;
        let mut warnings = Vec::new();
        if source_kind == ReplicaKind::Standalone && target.kind == ReplicaKind::Standalone {
            warnings.push(
                "both source and target are standalone checkouts; no authority winner is inferred"
                    .into(),
            );
        } else if target.kind != ReplicaKind::Standalone {
            warnings.push(format!(
                "target authority is {:?}; a canonical standalone checkout is preferred",
                target.kind
            ));
        }
        let stamp = Utc::now().format("%Y%m%dT%H%M%S%.fZ");
        let backup_root = self.root.join("adoption-backups").join(format!(
            "{stamp}-{}-into-{}",
            source_manifest.project_id, into_project_id
        ));
        Ok(AdoptionPlan {
            source_path: source_key,
            former_project_id: source_manifest.project_id.clone(),
            into_project_id: into_project_id.into(),
            source_replica_id: source_registration.map(|replica| replica.replica_id.clone()),
            target_authority_path: target_path.into(),
            source_event_count: source_events.len(),
            source_event_hashes: source_events
                .iter()
                .map(|event| event.integrity_hash.clone())
                .collect(),
            backup_root: path_key(&backup_root)?,
            source_kind,
            target_kind: target.kind.clone(),
            warnings,
        })
    }

    fn project_events_path(&self, project_id: &str) -> PathBuf {
        self.root
            .join("projects")
            .join(project_id)
            .join("events.jsonl")
    }

    fn load_or_create_locked(&self) -> Result<RegistryDocument> {
        let path = self.registry_path();
        if !path.exists() {
            let document = RegistryDocument::new();
            self.write_locked(&document)?;
            return Ok(document);
        }
        let document: RegistryDocument = serde_json::from_reader(File::open(&path)?)?;
        if document.schema_version != REGISTRY_SCHEMA_VERSION
            || Uuid::parse_str(&document.machine_id).is_err()
        {
            return Err(RuntimeError::InvalidState(format!(
                "{} is not a valid KBD registry",
                path.display()
            )));
        }
        Ok(document)
    }

    fn write_locked(&self, document: &RegistryDocument) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.registry_path();
        let temporary = self
            .root
            .join(format!(".registry.json.{}.tmp", Uuid::new_v4()));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        crate::platform::owner_only(&mut options);
        let mut file = options.open(&temporary)?;
        file.write_all(&registry_document_bytes(document)?)?;
        file.sync_all()?;
        crate::platform::replace_file(&temporary, &path)?;
        crate::platform::sync_directory(&self.root)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum FlockProbe {
    Proven {
        child_pid: u32,
    },
    Unavailable {
        child_pid: Option<u32>,
        reason: String,
    },
}

/// Verify lock exclusion with a separately opened descriptor in a real child
/// process. A volume is writable only when the child observes `WouldBlock`.
#[cfg(unix)]
pub fn probe_flock_exclusion(probe_root: &Path) -> Result<FlockProbe> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::AsRawFd;

    if let Err(error) = fs::create_dir_all(probe_root) {
        return Ok(FlockProbe::Unavailable {
            child_pid: None,
            reason: format!("cannot create lock probe directory: {error}"),
        });
    }
    let path = probe_root.join(format!(".flock-probe-{}", Uuid::new_v4()));
    let parent = match OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) => {
            return Ok(FlockProbe::Unavailable {
                child_pid: None,
                reason: format!("cannot create lock probe file {}: {error}", path.display()),
            })
        }
    };
    if let Err(error) = parent.lock_exclusive() {
        drop(parent);
        let _ = fs::remove_file(&path);
        return Ok(FlockProbe::Unavailable {
            child_pid: None,
            reason: format!("cannot acquire parent lock: {error}"),
        });
    }
    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        RuntimeError::InvalidState("flock probe path contains an interior NUL".into())
    })?;
    let parent_fd = parent.as_raw_fd();
    // SAFETY: the child performs only async-signal-safe libc calls and exits
    // with `_exit`; all Rust-owned cleanup remains in the parent.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        FileExt::unlock(&parent)?;
        fs::remove_file(&path)?;
        return Ok(FlockProbe::Unavailable {
            child_pid: None,
            reason: std::io::Error::last_os_error().to_string(),
        });
    }
    if pid == 0 {
        unsafe {
            libc::close(parent_fd);
            let child_fd = libc::open(c_path.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
            if child_fd < 0 {
                libc::_exit(2);
            }
            let result = libc::flock(child_fd, libc::LOCK_EX | libc::LOCK_NB);
            if result == 0 {
                libc::_exit(1);
            }
            #[cfg(target_vendor = "apple")]
            let errno = *libc::__error();
            #[cfg(target_os = "android")]
            let errno = *libc::__errno();
            #[cfg(all(not(target_vendor = "apple"), not(target_os = "android")))]
            let errno = *libc::__errno_location();
            if errno == libc::EWOULDBLOCK || errno == libc::EAGAIN {
                libc::_exit(0);
            }
            libc::_exit(2);
        }
    }

    let mut status = 0;
    let waited = loop {
        let result = unsafe { libc::waitpid(pid, &mut status, 0) };
        if result >= 0 {
            break result;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            break result;
        }
    };
    FileExt::unlock(&parent)?;
    drop(parent);
    fs::remove_file(&path)?;
    crate::platform::sync_directory(probe_root)?;
    let child_pid = pid as u32;
    if waited != pid || !libc::WIFEXITED(status) {
        return Ok(FlockProbe::Unavailable {
            child_pid: Some(child_pid),
            reason: "flock probe child did not exit normally".into(),
        });
    }
    match libc::WEXITSTATUS(status) {
        0 => Ok(FlockProbe::Proven { child_pid }),
        1 => Ok(FlockProbe::Unavailable {
            child_pid: Some(child_pid),
            reason: "a second process acquired the exclusive lock".into(),
        }),
        _ => Ok(FlockProbe::Unavailable {
            child_pid: Some(child_pid),
            reason: "the child could not verify an expected WouldBlock result".into(),
        }),
    }
}

/// Windows `LockFileEx` locks belong to a file handle, and the kernel enforces them
/// against every other handle, in this process or any other. A second handle that is
/// refused the lock with `ERROR_LOCK_VIOLATION` therefore proves the cross-process
/// exclusion that the Unix probe needs `fork` to show (POSIX locks are per process).
/// `child_pid` reports the probing process because no child is needed.
#[cfg(windows)]
pub fn probe_flock_exclusion(probe_root: &Path) -> Result<FlockProbe> {
    let unavailable = |reason: String| {
        Ok(FlockProbe::Unavailable {
            child_pid: None,
            reason,
        })
    };
    if let Err(error) = fs::create_dir_all(probe_root) {
        return unavailable(format!("cannot create lock probe directory: {error}"));
    }
    let path = probe_root.join(format!(".flock-probe-{}", Uuid::new_v4()));
    let holder = match OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) => return unavailable(format!("cannot create lock probe file: {error}")),
    };
    if let Err(error) = holder.lock_exclusive() {
        drop(holder);
        let _ = fs::remove_file(&path);
        return unavailable(format!("cannot acquire holder lock: {error}"));
    }
    let contender = match OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(error) => {
            FileExt::unlock(&holder)?;
            drop(holder);
            let _ = fs::remove_file(&path);
            return unavailable(format!("cannot open a second probe handle: {error}"));
        }
    };
    let failure = match contender.try_lock_exclusive() {
        Ok(()) => {
            let _ = FileExt::unlock(&contender);
            Some("a second handle acquired the exclusive lock".to_string())
        }
        Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => None,
        Err(error) => Some(format!(
            "the second handle could not verify an expected lock conflict: {error}"
        )),
    };
    drop(contender);
    FileExt::unlock(&holder)?;
    drop(holder);
    fs::remove_file(&path)?;
    match failure {
        None => Ok(FlockProbe::Proven {
            child_pid: std::process::id(),
        }),
        Some(reason) => unavailable(reason),
    }
}

#[cfg(not(any(unix, windows)))]
pub fn probe_flock_exclusion(_probe_root: &Path) -> Result<FlockProbe> {
    Ok(FlockProbe::Unavailable {
        child_pid: None,
        reason: "cross-process flock probing is unsupported on this platform".into(),
    })
}

#[derive(Debug)]
struct ReplicaEvidence {
    kind: ReplicaKind,
    parent: Option<ParentLinkage>,
    head: Option<String>,
    origin: Option<String>,
    read_only: bool,
    read_only_reason: Option<String>,
}

fn is_probe_denial(reason: &str) -> bool {
    reason.starts_with("cross-process flock exclusion could not be proven:")
}

fn replica_kind(path: &Path, forced_kind: Option<ReplicaKind>) -> (ReplicaKind, Option<String>) {
    let bare = git_output(path, &["rev-parse", "--is-bare-repository"]).as_deref() == Some("true");
    let superproject = git_output(path, &["rev-parse", "--show-superproject-working-tree"])
        .filter(|value| !value.is_empty());
    let git_dir = git_output(path, &["rev-parse", "--git-dir"]);
    let common_dir = git_output(path, &["rev-parse", "--git-common-dir"]);
    let ci = ["CI", "GITHUB_ACTIONS", "BUILDKITE", "GITLAB_CI"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    let kind = forced_kind.unwrap_or_else(|| {
        if ci {
            ReplicaKind::Ci
        } else if bare {
            ReplicaKind::Bare
        } else if superproject.is_some() {
            ReplicaKind::Submodule
        } else if git_dir.is_some() && common_dir.is_some() && git_dir != common_dir {
            ReplicaKind::Worktree
        } else {
            ReplicaKind::Standalone
        }
    });
    (kind, superproject)
}

fn inspect_replica(
    path: &Path,
    forced_kind: Option<ReplicaKind>,
    probe_root: &Path,
) -> Result<ReplicaEvidence> {
    let (kind, superproject) = replica_kind(path, forced_kind);
    let parent = superproject.and_then(|parent| {
        let parent = canonical_existing_path(Path::new(&parent)).ok()?;
        let project_id = read_project_manifest(&parent)
            .ok()
            .flatten()
            .map(|manifest| manifest.project_id);
        Some(ParentLinkage {
            path: path_key(&parent).ok()?,
            project_id,
            replica_id: None,
        })
    });
    let (read_only, read_only_reason) = match kind {
        ReplicaKind::Mobile => (true, Some("mobile replicas are observation-only".into())),
        ReplicaKind::Bare => (
            true,
            Some("bare replicas do not have a writable worktree".into()),
        ),
        ReplicaKind::Ci => (
            true,
            Some("CI replicas are observation-only and cannot commit KBD state".into()),
        ),
        ReplicaKind::Recovered => (
            true,
            Some(
                "recovered replicas are observation-only until a writable checkout is explicitly restored or adopted"
                    .into(),
            ),
        ),
        _ => {
            let probes = [
                ("KBD data volume", probe_root.to_path_buf()),
                ("project volume", path.join(".prometheus")),
            ];
            let unavailable =
                probes
                    .into_iter()
                    .find_map(|(label, root)| match probe_flock_exclusion(&root) {
                        Ok(FlockProbe::Proven { .. }) => None,
                        Ok(FlockProbe::Unavailable { reason, .. }) => {
                            Some(format!("{label} ({}): {reason}", root.display()))
                        }
                        Err(error) => Some(format!("{label} ({}): {error}", root.display())),
                    });
            match unavailable {
                None => (false, None),
                Some(reason) => (
                    true,
                    Some(format!(
                        "cross-process flock exclusion could not be proven: {reason}"
                    )),
                ),
            }
        }
    };
    if let Some(reason) = read_only_reason.as_deref().filter(|reason| is_probe_denial(reason)) {
        return Err(RuntimeError::InvalidState(format!(
            "write refused at {}: {reason}. Retry from a writable process with prometheus kbd replicas --reprobe",
            path.display()
        )));
    }
    Ok(ReplicaEvidence {
        kind,
        parent,
        head: git_output(path, &["rev-parse", "HEAD"]),
        origin: git_output(path, &["config", "--get", "remote.origin.url"]),
        read_only,
        read_only_reason,
    })
}

fn resolve_parent_replica(
    parent: &Option<ParentLinkage>,
    document: &RegistryDocument,
) -> Option<ParentLinkage> {
    parent.as_ref().map(|parent| {
        let mut parent = parent.clone();
        if let Some(registration) = document.replicas.get(&parent.path) {
            parent.project_id = Some(registration.project_id.clone());
            parent.replica_id = Some(registration.replica_id.clone());
        }
        parent
    })
}

fn duplicate_candidates(
    document: &RegistryDocument,
    registered_path: &str,
    registered: &ReplicaRegistration,
) -> Vec<DuplicateCandidate> {
    let mut candidates = Vec::new();
    for (path, candidate) in &document.replicas {
        if path == registered_path || candidate.project_id == registered.project_id {
            continue;
        }
        let origin_match = registered.origin.is_some() && registered.origin == candidate.origin;
        let head_match = registered.head.is_some() && registered.head == candidate.head;
        if !origin_match && !head_match {
            continue;
        }
        let authoritative = document
            .authoritative_replica(&candidate.project_id)
            .is_some_and(|(authority_path, _)| authority_path == path);
        candidates.push(DuplicateCandidate {
            path: path.clone(),
            project_id: candidate.project_id.clone(),
            replica_id: candidate.replica_id.clone(),
            origin_match,
            head_match,
            authoritative,
        });
    }
    candidates.sort_by(|left, right| left.path.cmp(&right.path));
    candidates
}

fn missing_registrations(document: &RegistryDocument) -> Result<Vec<MissingRegistration>> {
    let mut missing = Vec::new();
    for (path, registration) in &document.replicas {
        if !Path::new(path).try_exists()? {
            missing.push(MissingRegistration {
                path: path.clone(),
                project_id: registration.project_id.clone(),
                replica_id: registration.replica_id.clone(),
                kind: registration.kind.clone(),
                read_only: registration.read_only,
            });
        }
    }
    Ok(missing)
}

fn registry_document_bytes(document: &RegistryDocument) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(document)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn write_new_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn write_registry_prune_rollback(path: &Path, receipt: &RegistryPruneReceipt) -> Result<()> {
    let instructions = format!(
        "# Registry prune rollback\n\n\
         Operation: `{operation_id}`\n\n\
         This directory contains write-ahead evidence prepared before the registry mutation. \
         Compare the current registry SHA-256 with `{planned_registry_sha256}` to determine \
         whether the atomic replacement completed.\n\n\
         1. Stop `sovereign-sync` so no process can reopen or rewrite the registry.\n\
         2. Verify `{backup_path}` against `{checksum_path}`. The expected SHA-256 is \
         `{backup_sha256}`.\n\
         3. Acquire the exclusive lock at `{lock_path}`.\n\
         4. Restore the exact backup bytes from `{backup_path}` to `{registry_path}` using \
         an atomic same-directory replacement, then fsync the registry directory.\n\
         5. Release the lock, restart `sovereign-sync`, and verify registry and service health.\n\n\
         Do not remove `{runtime_root}`. Registry pruning never deletes runtime directories, \
         journals, or checkpoints.\n",
        operation_id = receipt.operation_id,
        planned_registry_sha256 = receipt.planned_registry_sha256,
        backup_path = receipt.backup_path,
        checksum_path = receipt.checksum_path,
        backup_sha256 = receipt.backup_sha256,
        lock_path = Path::new(&receipt.registry_path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("registry.lock")
            .display(),
        registry_path = receipt.registry_path,
        runtime_root = receipt.runtime_root,
    );
    write_new_bytes(path, instructions.as_bytes())
}

fn canonical_existing_path(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|error| {
        RuntimeError::InvalidState(format!(
            "cannot canonicalize registry path {}: {error}",
            path.display()
        ))
    })
}

fn path_key(path: &Path) -> Result<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        RuntimeError::InvalidState(format!(
            "registry paths must be valid UTF-8: {}",
            path.display()
        ))
    })
}

fn git_output(path: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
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

fn read_events(path: &Path) -> Result<Vec<Event>> {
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
    crate::replay_events(&events)?;
    Ok(events)
}

fn resign_adopted_events(
    source_events: &[Event],
    into_project_id: &str,
    source_replica_id: Option<&str>,
    new_replica_id: &str,
    signer: &DeviceSigner,
) -> Result<Vec<Event>> {
    let mut migrated = Vec::with_capacity(source_events.len());
    let mut previous_event_id = None;
    let mut previous_hash = None;
    let mut frontier = crate::CausalFrontier::empty();
    for (index, source) in source_events.iter().enumerate() {
        let lamport = index as u64 + 1;
        let mut event = Event {
            schema_version: EVENT_SCHEMA_VERSION.into(),
            project_id: into_project_id.into(),
            replica_id: new_replica_id.into(),
            run_id: source.run_id.clone(),
            event_id: Uuid::new_v4().to_string(),
            command_id: source
                .command_id
                .as_ref()
                .map(|command_id| format!("adopt:{new_replica_id}:{command_id}")),
            revision: lamport,
            expected_revision: index as u64,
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
                source_replica_id: source_replica_id.map(str::to_owned),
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
        frontier.advance(new_replica_id, lamport);
        migrated.push(event);
    }
    crate::replay_events(&migrated)?;
    Ok(migrated)
}

fn copy_with_checksum(source: &Path, backup: &Path) -> Result<AdoptionBackupEntry> {
    let bytes = fs::read(source)?;
    if let Some(parent) = backup.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(backup)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(AdoptionBackupEntry {
        source: path_key(source)?,
        backup: path_key(backup)?,
        bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(&bytes)),
    })
}

fn write_json_file(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(path)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn write_event_journal(path: &Path, events: &[Event]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(path)?;
    for event in events {
        serde_json::to_writer(&mut file, event)?;
        file.write_all(b"\n")?;
    }
    file.sync_all()?;
    if let Some(parent) = path.parent() {
        crate::platform::sync_directory(parent)?;
    }
    Ok(())
}

fn write_rollback_instructions(
    backup_root: &Path,
    source_path: &Path,
    registry_path: &Path,
    replica_id: &str,
    into_project_id: &str,
) -> Result<()> {
    let migrated_replica = registry_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("projects")
        .join(into_project_id)
        .join("replicas")
        .join(replica_id);
    let instructions = format!(
        "# KBD adoption rollback\n\n\
         1. Stop Sovereign Sync.\n\
         2. Verify `backup-manifest.json` SHA-256 values.\n\
         3. Restore `{backup}/project.json` to `{source}/.prometheus/project.json`.\n\
         4. Restore `{backup}/registry.json` to `{registry}` while holding the registry lock.\n\
         5. Move `{replica}` to an archive name; do not delete it.\n\
         6. Restart the service and verify registry plus journal readiness.\n",
        backup = backup_root.display(),
        source = source_path.display(),
        registry = registry_path.display(),
        replica = migrated_replica.display(),
    );
    let path = backup_root.join("ROLLBACK.md");
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    crate::platform::owner_only(&mut options);
    let mut file = options.open(path)?;
    file.write_all(instructions.as_bytes())?;
    file.sync_all()?;
    crate::platform::sync_directory(backup_root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::tempdir;

    #[cfg(windows)]
    #[test]
    fn windows_lock_probe_proves_handle_exclusion_and_cleans_up() {
        let root = tempdir().unwrap();
        let probe = probe_flock_exclusion(root.path()).unwrap();
        assert!(
            matches!(probe, FlockProbe::Proven { .. }),
            "expected a proven probe, got {probe:?}"
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    fn write_manifest(path: &Path, project_id: &str) {
        fs::create_dir_all(path.join(".prometheus")).unwrap();
        fs::write(
            path.join(".prometheus/project.json"),
            serde_json::to_vec_pretty(&ProjectManifest {
                schema_version: "1".into(),
                project_id: project_id.into(),
                repository_fingerprint: "sha256:test".into(),
            })
            .unwrap(),
        )
        .unwrap();
    }

    fn init_git(path: &Path, origin: &str) {
        assert!(Command::new("git")
            .args(["init", "-q"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args(["config", "user.email", "kbd@example.invalid"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args(["config", "user.name", "KBD Test"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args(["remote", "add", "origin", origin])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        fs::write(path.join("tracked.txt"), "same\n").unwrap();
        assert!(Command::new("git")
            .args(["add", "tracked.txt"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args(["commit", "-qm", "initial"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
    }

    fn commit_all(path: &Path, message: &str) {
        assert!(Command::new("git")
            .args(["add", "-A"])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args(["commit", "-qm", message])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
    }

    #[test]
    fn registration_requires_an_existing_identity_manifest() {
        let fixture = tempdir().unwrap();
        let project = fixture.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let registry = ProjectRegistry::open_at(fixture.path().join("data"));
        let error = registry.register_existing(&project).unwrap_err();
        assert!(error.to_string().contains("never infers or creates"));
        assert!(!project.join(".prometheus/project.json").exists());
    }

    #[test]
    fn probe_denied_read_only_is_re_evaluated_but_policy_read_only_is_sticky() {
        let fixture = tempdir().unwrap();
        let project = fixture.path().join("project");
        fs::create_dir_all(&project).unwrap();
        write_manifest(&project, &Uuid::new_v4().to_string());
        let registry = ProjectRegistry::open_at(fixture.path().join("data"));
        let first = registry.register_existing(&project).unwrap();
        assert!(!first.registration.read_only, "{:?}", first.registration);

        let mark = |reason: &str| {
            let mut document = registry.load().unwrap();
            let replica = document.replicas.get_mut(&first.path).unwrap();
            replica.read_only = true;
            replica.read_only_reason = Some(reason.into());
            registry.write_locked(&document).unwrap();
        };

        // Stamped by a build whose lock probe could not prove exclusion.
        mark("cross-process flock exclusion could not be proven: KBD data volume: cross-process flock probing is unsupported on this platform");
        let healed = registry.register_existing(&project).unwrap();
        assert!(!healed.registration.read_only, "{:?}", healed.registration);
        assert_eq!(healed.registration.read_only_reason, None);
        assert_eq!(
            healed.registration.replica_id,
            first.registration.replica_id
        );

        // Any other read-only reason is policy and survives re-registration.
        mark("held read-only by the operator");
        let held = registry.register_existing(&project).unwrap();
        assert!(held.registration.read_only);
        assert_eq!(
            held.registration.read_only_reason.as_deref(),
            Some("held read-only by the operator")
        );
    }

    #[test]
    fn two_paths_with_one_uuid_are_distinct_replicas() {
        let fixture = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let first = fixture.path().join("first");
        let second = fixture.path().join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        write_manifest(&first, &project_id);
        write_manifest(&second, &project_id);
        let registry = ProjectRegistry::open_at(fixture.path().join("data"));
        let one = registry.register_existing(&first).unwrap();
        let two = registry.register_existing(&second).unwrap();
        assert_eq!(one.registration.project_id, two.registration.project_id);
        assert_ne!(one.registration.replica_id, two.registration.replica_id);
        assert_eq!(registry.lookup_project(&project_id).unwrap().len(), 2);
    }

    #[test]
    fn missing_checkout_is_materialized_as_a_read_only_recovered_replica() {
        let fixture = tempdir().unwrap();
        let project_id = Uuid::new_v4().to_string();
        let data_root = fixture.path().join("data");
        let registry = ProjectRegistry::open_at(&data_root);
        fs::create_dir_all(registry.root().join("projects").join(&project_id)).unwrap();

        let outcome = registry.register_recovered(&project_id).unwrap();
        assert_eq!(outcome.registration.kind, ReplicaKind::Recovered);
        assert!(outcome.registration.read_only);
        assert!(outcome
            .registration
            .read_only_reason
            .as_deref()
            .unwrap()
            .contains("observation-only"));
        let recovered = PathBuf::from(outcome.path);
        assert_eq!(
            read_project_manifest(&recovered)
                .unwrap()
                .unwrap()
                .project_id,
            project_id
        );
        assert!(recovered.join("RECOVERY.md").is_file());

        let repeated = registry.register_existing(&recovered).unwrap();
        assert_eq!(repeated.registration.kind, ReplicaKind::Recovered);
        assert!(repeated.registration.read_only);
        assert_eq!(
            repeated.registration.read_only_reason, outcome.registration.read_only_reason,
            "ordinary registration must not make a protected replica writable"
        );
    }

    #[test]
    #[cfg(unix)]
    fn flock_probe_uses_a_real_child_and_leaves_no_probe_file() {
        let fixture = tempdir().unwrap();
        let probe_root = fixture.path().join("probe");
        let result = probe_flock_exclusion(&probe_root).unwrap();
        match result {
            FlockProbe::Proven { child_pid } => {
                assert_ne!(child_pid, std::process::id());
            }
            FlockProbe::Unavailable { reason, .. } => {
                panic!("temporary local filesystem must support flock exclusion: {reason}")
            }
        }
        assert_eq!(fs::read_dir(probe_root).unwrap().count(), 0);
    }

    #[test]
    fn bare_replica_is_registered_read_only_with_an_actionable_reason() {
        let fixture = tempdir().unwrap();
        let project = fixture.path().join("bare.git");
        assert!(Command::new("git")
            .args(["init", "--bare", "--quiet"])
            .arg(&project)
            .status()
            .unwrap()
            .success());
        let project_id = Uuid::new_v4().to_string();
        write_manifest(&project, &project_id);
        let data_root = fixture.path().join("data");
        let registry = ProjectRegistry::open_at(&data_root);
        let outcome = registry.register_existing(&project).unwrap();
        assert_eq!(outcome.registration.kind, ReplicaKind::Bare);
        assert!(outcome.registration.read_only);
        assert!(outcome
            .registration
            .read_only_reason
            .as_deref()
            .unwrap()
            .contains("writable worktree"));

        let runtime = Runtime::open_registered_at(&project, &data_root, &project_id).unwrap();
        assert!(matches!(
            runtime.initialize(
                &project_id,
                "run",
                crate::Actor::operator("operator", "bare-test")
            ),
            Err(RuntimeError::ReplicaReadOnly { .. })
        ));
    }

    #[test]
    fn matching_origin_and_head_only_suggest_a_duplicate() {
        let fixture = tempdir().unwrap();
        let first = fixture.path().join("first");
        let second = fixture.path().join("second");
        fs::create_dir_all(&first).unwrap();
        init_git(&first, "https://example.invalid/repo.git");
        assert!(Command::new("git")
            .args(["clone", "-q"])
            .arg(&first)
            .arg(&second)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .args([
                "remote",
                "set-url",
                "origin",
                "https://example.invalid/repo.git",
            ])
            .current_dir(&second)
            .status()
            .unwrap()
            .success());
        write_manifest(&first, &Uuid::new_v4().to_string());
        write_manifest(&second, &Uuid::new_v4().to_string());
        let registry = ProjectRegistry::open_at(fixture.path().join("data"));
        registry.register_existing(&first).unwrap();
        let outcome = registry.register_existing(&second).unwrap();
        assert_eq!(outcome.duplicate_candidates.len(), 1);
        assert!(outcome.duplicate_candidates[0].origin_match);
        assert!(outcome.duplicate_candidates[0].head_match);
        assert_ne!(
            outcome.registration.project_id,
            outcome.duplicate_candidates[0].project_id
        );
    }

    #[test]
    fn gitlink_scan_records_child_uuid_sha_and_path_without_mutating_child_state() {
        let fixture = tempdir().unwrap();
        let parent = fixture.path().join("parent");
        let child = parent.join("vendor/child");
        fs::create_dir_all(&child).unwrap();
        init_git(&parent, "https://example.invalid/parent.git");
        init_git(&child, "https://example.invalid/child.git");
        let child_project_id = Uuid::new_v4().to_string();
        write_manifest(&child, &child_project_id);
        commit_all(&child, "child identity");
        let child_head = git_output(&child, &["rev-parse", "HEAD"]).unwrap();
        assert!(Command::new("git")
            .args(["update-index", "--add", "--cacheinfo", "160000"])
            .arg(&child_head)
            .arg("vendor/child")
            .current_dir(&parent)
            .status()
            .unwrap()
            .success());

        let scanned = scan_submodule_pins(&parent).unwrap();
        assert!(scanned.skipped.is_empty());
        assert_eq!(
            scanned.pins,
            vec![SubmodulePin {
                path: "vendor/child".into(),
                child_project_id,
                gitlink_sha: child_head,
            }]
        );
        assert!(child.join(".prometheus/project.json").exists());
    }

    #[test]
    fn standalone_replica_wins_the_authority_order() {
        let now = Utc::now();
        let project_id = Uuid::new_v4().to_string();
        let machine_id = Uuid::new_v4().to_string();
        let registration = |kind| ReplicaRegistration {
            project_id: project_id.clone(),
            replica_id: Uuid::new_v4().to_string(),
            machine_id: machine_id.clone(),
            kind,
            parent: None,
            head: None,
            origin: None,
            read_only: false,
            read_only_reason: None,
            registered_at: now,
            updated_at: now,
        };
        let mut document = RegistryDocument::new();
        document
            .replicas
            .insert("/embedded".into(), registration(ReplicaKind::Submodule));
        document
            .replicas
            .insert("/canonical".into(), registration(ReplicaKind::Standalone));
        assert_eq!(
            document.authoritative_replica(&project_id).unwrap().0,
            "/canonical"
        );
    }

    #[test]
    fn adoption_of_submodule_is_backed_up_provenanced_and_reversible() {
        let fixture = tempdir().unwrap();
        let data_root = fixture.path().join("data");
        let registry = ProjectRegistry::open_at(&data_root);
        let target_id = Uuid::new_v4().to_string();
        let source_id = Uuid::new_v4().to_string();

        let target = fixture.path().join("target");
        fs::create_dir_all(&target).unwrap();
        init_git(&target, "https://example.invalid/target.git");
        write_manifest(&target, &target_id);
        registry.register_existing(&target).unwrap();

        let source_repository = fixture.path().join("source-repository");
        fs::create_dir_all(&source_repository).unwrap();
        init_git(&source_repository, "https://example.invalid/source.git");
        write_manifest(&source_repository, &source_id);
        commit_all(&source_repository, "declare source identity");

        let parent = fixture.path().join("parent");
        fs::create_dir_all(&parent).unwrap();
        init_git(&parent, "https://example.invalid/parent.git");
        assert!(Command::new("git")
            .args(["-c", "protocol.file.allow=always", "submodule", "add", "-q"])
            .arg(&source_repository)
            .arg("embedded")
            .current_dir(&parent)
            .status()
            .unwrap()
            .success());
        commit_all(&parent, "embed source");
        let embedded = parent.join("embedded").canonicalize().unwrap();
        let source_registration = registry.register_existing(&embedded).unwrap();
        assert_eq!(
            source_registration.registration.kind,
            ReplicaKind::Submodule
        );

        let seed = fixture.path().join("seed");
        fs::create_dir_all(&seed).unwrap();
        let source_runtime = Runtime::open(&seed);
        source_runtime
            .initialize(
                &source_id,
                "source-run",
                crate::Actor {
                    kind: crate::ActorKind::Operator,
                    id: "adoption-test".into(),
                    device: "test-device".into(),
                    harness: "test-harness".into(),
                    session: "test-session".into(),
                },
            )
            .unwrap();
        let source_events = source_runtime.events().unwrap();
        let source_journal = registry.project_events_path(&source_id);
        write_event_journal(&source_journal, &source_events).unwrap();
        let original_journal = fs::read(&source_journal).unwrap();

        let plan = registry.plan_adoption(&embedded, &target_id).unwrap();
        assert_eq!(plan.source_kind, ReplicaKind::Submodule);
        assert_eq!(plan.target_kind, ReplicaKind::Standalone);
        assert_eq!(plan.source_event_count, source_events.len());
        assert_eq!(
            plan.source_event_hashes,
            source_events
                .iter()
                .map(|event| event.integrity_hash.clone())
                .collect::<Vec<_>>()
        );

        let signer = DeviceSigner::generate();
        let result = registry
            .apply_adoption_inner(&embedded, &target_id, Some(&signer))
            .unwrap();

        assert_eq!(fs::read(&source_journal).unwrap(), original_journal);
        assert_eq!(
            read_project_manifest(&embedded)
                .unwrap()
                .unwrap()
                .project_id,
            target_id
        );
        assert_eq!(
            read_project_manifest(&source_repository)
                .unwrap()
                .unwrap()
                .project_id,
            source_id
        );

        let migrated = read_events(Path::new(&result.migrated_journal)).unwrap();
        assert_eq!(migrated.len(), source_events.len());
        for (migrated, source) in migrated.iter().zip(&source_events) {
            assert_eq!(migrated.project_id, target_id);
            assert_eq!(migrated.signer_key_id.as_deref(), Some(signer.key_id()));
            let provenance = migrated.migration_provenance.as_ref().unwrap();
            assert_eq!(provenance.source_project_id, source_id);
            assert_eq!(
                provenance.source_replica_id.as_deref(),
                Some(source_registration.registration.replica_id.as_str())
            );
            assert_eq!(provenance.source_event_id, source.event_id);
            assert_eq!(provenance.source_integrity_hash, source.integrity_hash);
            assert_eq!(provenance.source_previous_hash, source.previous_hash);
        }

        let backup_manifest: AdoptionBackupManifest =
            serde_json::from_reader(File::open(&result.backup_manifest).unwrap()).unwrap();
        assert_eq!(backup_manifest.files.len(), 3);
        for entry in &backup_manifest.files {
            let backup_bytes = fs::read(&entry.backup).unwrap();
            assert_eq!(backup_bytes.len() as u64, entry.bytes);
            assert_eq!(format!("{:x}", Sha256::digest(&backup_bytes)), entry.sha256);
        }
        let backup_root = Path::new(&result.backup_manifest).parent().unwrap();
        assert!(backup_root.join("ROLLBACK.md").is_file());

        let document = registry.load().unwrap();
        let registered = document.replicas.get(embedded.to_str().unwrap()).unwrap();
        assert_eq!(registered.project_id, target_id);
        assert_eq!(registered.replica_id, result.registration.replica_id);
        assert_eq!(document.redirects.get(&source_id), Some(&result.redirect));
    }
}
