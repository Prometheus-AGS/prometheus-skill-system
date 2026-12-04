//! One fresh diagnostic attempt on a failed two-command grant. No output from
//! the first attempt becomes a prepared input or a passing gate.
use super::{partial_case::CaseLineage, refused, verify_candidate, CacheReceiptAnchor, RecoveryRecord};
use crate::focused_validation::{self, is_digest, FocusedGrant, FocusedGrantRecord};
use crate::recovery_attestation::relative;
use crate::{scope_authority, Result, RuntimeState, ScopeAuthorityInput};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[cfg(unix)]
mod evidence;
#[cfg(unix)]
mod source;

const KIND: &str = "kbd.focused-pinned-fixture-continuation/v1";
const TEXT_FIXTURE_KIND: &str = "kbd.focused-text-fixture-recovery/v1";
mod text_fixture;
mod provider;
mod authority_read;
mod stream;
use stream::{StreamBuild, StreamRepair, BUILD_KIND, FOLLOWUP_BUILD_KIND, FOLLOWUP_KIND, STREAM_KIND};
use authority_read::AUTHORITY_READ_KIND;
use provider::{ProviderSetup, PROVIDER_KIND};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Retry {
    kind: String,
    original_grant_sha256: String,
    root_grant_sha256: Option<String>,
    diagnosed_fixture_id: Option<String>,
    failed_gate_id: String,
    failed_receipt_sha256: String,
    pub(super) membership_sha256: String,
    pub(super) binding_revision: u32,
    fixture_env: String,
    diagnostic: Option<Diagnostic>,
    provider_setup: Option<ProviderSetup>,
    authority_readback: Option<CacheReceiptAnchor>,
    observation: Option<CacheReceiptAnchor>,
    reader: Option<Reader>,
    stream_build: Option<StreamBuild>,
    stream_repair: Option<StreamRepair>,
    /// The exact terminal worker line a follow-up recovers from.
    failure_line: Option<String>,
    predecessor_attempt: CacheReceiptAnchor,
    settlement: CacheReceiptAnchor,
    pub(super) corrected_grant: FocusedGrant,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Diagnostic {
    path: String,
    before_sha256: String,
    after_sha256: String,
    fixture_id_identifier: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reader {
    path: String,
    before_sha256: String,
    after_sha256: String,
    previous_cli_sha256: String,
    qualified_cli_sha256: String,
}

pub(super) fn parse(raw: &str) -> Result<Option<Retry>> {
    let value = scope_authority::parse_canonical_payload(raw)?;
    let text_repair = value["kind"].as_str() == Some(TEXT_FIXTURE_KIND);
    let provider_repair = value["kind"].as_str() == Some(PROVIDER_KIND);
    let authority_read = value["kind"].as_str() == Some(AUTHORITY_READ_KIND);
    let kind = value["kind"].as_str().unwrap_or_default();
    let followup = matches!(kind, FOLLOWUP_BUILD_KIND | FOLLOWUP_KIND);
    let build = matches!(kind, BUILD_KIND | FOLLOWUP_BUILD_KIND);
    let stream = matches!(kind, STREAM_KIND | FOLLOWUP_KIND);
    if !build && !stream && !text_repair && !provider_repair && !authority_read && value["kind"].as_str() != Some(KIND) {
        return Ok(None);
    }
    if value.get("rootGrantSha256").is_some() != (text_repair || provider_repair || authority_read || build || stream)
        || value.get("diagnosedFixtureId").is_some() != text_repair
        || value.get("diagnostic").is_some() == (provider_repair || authority_read || build || stream)
        || value.get("providerSetup").is_some() != provider_repair
        || value.get("authorityReadback").is_some() != authority_read
        || value.get("observation").is_some() != (authority_read || build || stream)
        || value.get("streamBuild").is_some() != build || value.get("streamRepair").is_some() != stream
        || value.get("failureLine").is_some() != followup
        || (build && value.get("reader").is_some()) {
        return Err(refused("fixture recovery must use exactly the fields of its selected kind"));
    }
    let retry: Retry = serde_json::from_value(value)
        .map_err(|_| refused("invalid pinned fixture recovery manifest"))?;
    if build { focused_validation::validate_steps(&retry.corrected_grant, 1)?; }
    else { focused_validation::validate_manifest(&retry.corrected_grant)?; }
    let attempt = Path::new(&retry.predecessor_attempt.path);
    if text_repair && (!retry.root_grant_sha256.as_deref().is_some_and(is_digest)
        || !retry.diagnosed_fixture_id.as_deref().is_some_and(|id| !id.is_empty() && id.len() <= 128
            && id.split('/').all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))))) {
        return Err(refused("invalid diagnostic parent or fixture identifier"));
    }
    if build || stream {
        retry.validate_stream_shape()?;
    } else if authority_read {
        retry.validate_read_fields()?;
    } else if provider_repair {
        if !retry.root_grant_sha256.as_deref().is_some_and(is_digest) {
            return Err(refused("provider recovery needs its original root"));
        }
        retry.provider_setup()?.validate(&retry)?;
    } else {
        let diagnostic = retry.diagnostic()?;
        if !focused_validation::valid_env_key(&diagnostic.fixture_id_identifier)
            || !diagnostic.fixture_id_identifier.ends_with("Id")
            || retry.reader.as_ref().is_some_and(|reader| reader.path == diagnostic.path) {
            return Err(refused("invalid diagnostic or reader identity"));
        }
    }
    if retry.binding_revision == 0 || retry.corrected_grant.steps.len() != if build { 1 } else { 2 }
        || [&retry.original_grant_sha256, &retry.failed_gate_id, &retry.failed_receipt_sha256,
            &retry.membership_sha256].iter().any(|digest| !is_digest(digest))
        || !focused_validation::valid_env_key(&retry.fixture_env)
        || [&retry.predecessor_attempt, &retry.settlement].iter()
            .any(|pin| !relative(&pin.path) || !is_digest(&pin.sha256))
        || attempt.file_name().and_then(|v| v.to_str()) != Some("attempt.json")
        || Path::new(&retry.settlement.path).parent() != attempt.parent()
        || retry.predecessor_attempt.path == retry.settlement.path
        || retry.reader.as_ref().is_some_and(|reader| !is_digest(&reader.previous_cli_sha256)
            || !is_digest(&reader.qualified_cli_sha256) || reader.previous_cli_sha256 == reader.qualified_cli_sha256)
    {
        return Err(refused("invalid pinned fixture recovery identity, edits or evidence"));
    }
    Ok(Some(retry))
}

impl Retry {
    fn diagnostic(&self) -> Result<&Diagnostic> {
        self.diagnostic.as_ref().ok_or_else(|| refused("missing signed diagnostic operation"))
    }

    fn provider_setup(&self) -> Result<&ProviderSetup> {
        self.provider_setup.as_ref().ok_or_else(|| refused("missing signed provider setup repair"))
    }

    pub(super) fn validate_ledger_path(&self, state: &RuntimeState, grant: &FocusedGrant) -> Result<()> {
        let phase = state.phases.get(&grant.phase_id)
            .ok_or_else(|| refused("missing canonical phase for original item ledger"))?;
        let phase_dir = crate::phase_projection_directory(Path::new(".kbd-orchestrator"), state, phase)?;
        let attempt = phase_dir.join("evidence/items").join(&grant.scenario_id)
            .join(format!("focused-{}", self.original_grant_sha256)).join("attempt.json");
        if Path::new(&self.predecessor_attempt.path) != attempt.as_path() {
            return Err(refused("original failed attempt must name the canonical item ledger path"));
        }
        Ok(())
    }

    fn predecessor<'a>(&self, state: &'a RuntimeState) -> Result<&'a FocusedGrantRecord> {
        let lineage = CaseLineage {
            original_grant_sha256: &self.original_grant_sha256,
            root_grant_sha256: self.root_grant_sha256.as_deref(),
            membership_sha256: &self.membership_sha256,
            failed_gate_id: &self.failed_gate_id,
            failed_receipt_sha256: &self.failed_receipt_sha256,
            binding_revision: self.binding_revision,
            corrected_grant: &self.corrected_grant,
        };
        if self.is_stream() { return self.stream_predecessor(state, &lineage); }
        let original = if self.kind == AUTHORITY_READ_KIND {
            self.read_predecessor(state, &lineage)?
        } else if self.kind == PROVIDER_KIND {
            self.provider_setup()?.predecessor(self, state, &lineage)?
        } else if self.kind == TEXT_FIXTURE_KIND {
            lineage.predecessor_with(state, |parent, root_id| {
                let diagnostic = self.parent_diagnostic(state, parent, root_id)?;
                Ok(diagnostic.failed_gate_id)
            })?
        } else {
            lineage.predecessor(state)?
        };
        let prior = &original.manifest;
        self.validate_ledger_path(state, prior)?;
        let steps = &prior.steps;
        let fixture = steps[0].env.get(&self.fixture_env)
            .filter(|p| relative(p) && p.ends_with(".json") && prior.input_digests.contains_key(*p))
            .ok_or_else(|| refused("missing original pinned environment-bound JSON fixture"))?;
        let launcher = steps[0].argv.get(1)
            .filter(|p| relative(p) && prior.input_digests.contains_key(*p))
            .ok_or_else(|| refused("missing original pinned JavaScript launcher"))?;
        let old_root = Path::new(&prior.prepared_root);
        let new_root = Path::new(&self.corrected_grant.prepared_root);
        let shared_fixtures = steps[0].env.iter().filter(|(key, value)| {
            relative(value) && value.ends_with(".json") && prior.input_digests.contains_key(*value)
                && steps[1].env.get(*key) == Some(*value)
        }).count();
        if shared_fixtures != 1 || steps[1].env.get(&self.fixture_env) != Some(fixture)
            || steps[1].argv.get(1) != Some(launcher) || steps.iter().any(|s| s.cwd != ".")
            || old_root.starts_with(new_root) || new_root.starts_with(old_root)
        {
            return Err(refused("both original steps must share their fixture and launcher in independent roots"));
        }
        let launcher = Path::new(launcher);
        let prefix = launcher.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".launch.mjs"))
            .filter(|name| !name.is_empty()).ok_or_else(|| refused("missing original launcher prefix"))?;
        let directory = launcher.parent().ok_or_else(|| refused("missing launcher parent"))?.join("support");
        let mut expected = prior.clone();
        expected.prepared_root.clone_from(&self.corrected_grant.prepared_root);
        expected.nonce.clone_from(&self.corrected_grant.nonce);
        let mut edits = Vec::new();
        if let Some(setup) = &self.provider_setup {
            edits.extend(setup.edits().map(|edit| (&edit.path, &edit.before_sha256, &edit.after_sha256)));
        } else if self.kind != AUTHORITY_READ_KIND {
            let edit = self.diagnostic()?;
            edits.push((&edit.path, &edit.before_sha256, &edit.after_sha256));
        }
        edits.extend(self.reader.iter().map(|r| (&r.path, &r.before_sha256, &r.after_sha256)));
        for (name, before, after) in edits {
            let path = Path::new(name);
            let helper = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_prefix(prefix))
                .and_then(|s| s.strip_prefix('-')).is_some_and(|s| !s.is_empty());
            if !relative(name) || !helper || path.parent() != Some(directory.as_path())
                || path.extension().and_then(|s| s.to_str()) != Some("mjs")
                || expected.input_digests.get(name) != Some(before) || !is_digest(after) || before == after
            {
                return Err(refused("edit must bind a distinct already-pinned launcher support module"));
            }
            expected.input_digests.insert(name.clone(), after.clone());
        }
        if expected != self.corrected_grant {
            return Err(refused("pinned fixture retry changed an immutable original command or input"));
        }
        Ok(original)
    }

    pub(super) fn prepare(&self, state: &RuntimeState, input: &ScopeAuthorityInput,
        snapshot: &str, project: &Path) -> Result<RecoveryRecord> {
        let authority = scope_authority::verify_payload(input, &self.corrected_grant.approver)?;
        let original = self.predecessor(state)?;
        if let Some(build) = &self.stream_build {
            focused_validation::verify_snapshot(&original.manifest, snapshot)?;
            build.verify_recipes(snapshot)?;
        } else {
            focused_validation::verify_snapshot(&self.corrected_grant, snapshot)?;
        }
        let scope = format!("integration:focused:{}:0", self.original_grant_sha256);
        let exit = state.latest_gate_receipts[&scope].exit_code;
        self.verify_evidence_and_edits(project, state, &original.manifest, exit)?;
        verify_candidate(&original.manifest, None)?;
        verify_candidate(&self.corrected_grant, None)?;
        Ok(RecoveryRecord { authority, verifier: None, owner_policy: None })
    }

    #[cfg(unix)]
    fn verify_evidence_and_edits(&self, project: &Path, state: &RuntimeState, prior: &FocusedGrant, exit: Option<i32>) -> Result<()> {
        if self.is_stream() { return self.verify_stream_artifacts(project, state, prior, exit); }
        let failure = self.verify_attempt_and_settlement(project, exit)?;
        let old = Path::new(&prior.prepared_root);
        let new = Path::new(&self.corrected_grant.prepared_root);
        let fixture = &prior.steps[0].env[&self.fixture_env];
        super::case_setup::read_json(old, fixture, &prior.input_digests[fixture])?;
        if self.kind == AUTHORITY_READ_KIND {
            return self.verify_authority_read(project, state, old, new, &failure);
        }
        if let Some(setup) = &self.provider_setup {
            setup.verify(self, project, state, old, new, &failure)?;
        } else if let Some(fixture_id) = &self.diagnosed_fixture_id {
            let assertion = self.verify_original_evidence(project, state)?;
            source::verify_text_setup(self.diagnostic()?, old, new, fixture_id, &failure, &assertion)?;
        } else {
            source::verify_diagnostic(self.diagnostic()?, old, new, &failure)?;
        }
        if let Some(reader) = &self.reader {
            source::verify_reader_bytes(reader, old, new)?;
            source::verify_running_reader(reader)?;
        }
        Ok(())
    }

    #[cfg(unix)]
    pub(super) fn verify_start(&self, project: &Path, state: &RuntimeState) -> Result<()> {
        if self.is_stream() || matches!(self.kind.as_str(), TEXT_FIXTURE_KIND | PROVIDER_KIND | AUTHORITY_READ_KIND) {
            let parent = state.focused_validation_grants.get(&self.original_grant_sha256)
                .ok_or_else(|| refused("missing signed diagnostic predecessor"))?;
            return self.verify_evidence_and_edits(project, state, &parent.manifest, None);
        }
        self.verify_attempt_and_settlement(project, None)?;
        if let Some(reader) = &self.reader {
            source::verify_running_reader(reader)?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    fn verify_evidence_and_edits(&self, _: &Path, _: &RuntimeState, _: &FocusedGrant, _: Option<i32>) -> Result<()> {
        Err(refused("pinned fixture recovery requires anchored evidence reads"))
    }

    #[cfg(not(unix))]
    pub(super) fn verify_start(&self, _: &Path, _: &RuntimeState) -> Result<()> {
        Err(refused("pinned fixture recovery requires anchored evidence reads"))
    }

    pub(super) fn apply(self, state: &mut RuntimeState, record: &RecoveryRecord) -> Result<()> {
        scope_authority::validate_detached_record(&record.authority, &self.corrected_grant.approver)?;
        if record.verifier.is_some() || record.owner_policy.is_some() {
            return Err(refused("mixed pinned fixture recovery authority"));
        }
        self.predecessor(state)?;
        state.focused_validation_grants.insert(record.authority.manifest_sha256.clone(), FocusedGrantRecord {
            manifest: self.corrected_grant,
            authority: record.authority.clone(),
            recovered_from: Some(self.stream_repair.map_or(self.original_grant_sha256, |repair| repair.build_grant_sha256)),
            prerequisite_started_at: None, starts: BTreeMap::new(),
        });
        Ok(())
    }
}
