use super::{refused, FocusedGrantRecord, Result, Retry, RuntimeState, KIND};
use crate::focused_recovery::partial_case::verify_failed_case;
use std::path::Path;

impl Retry {
    /// Only a signed diagnostic directly descended from the spent original can
    /// supply this repair. Never reinterpret another kind of continuation.
    pub(super) fn parent_diagnostic(&self, state: &RuntimeState, parent: &FocusedGrantRecord,
        root_id: &str,
    ) -> Result<Retry> {
        let diagnostic = super::parse(&parent.authority.manifest_raw)?
            .filter(|record| record.kind == KIND)
            .ok_or_else(|| refused("text fixture recovery needs a signed pinned diagnostic predecessor"))?;
        let original = state.focused_validation_grants.get(root_id)
            .ok_or_else(|| refused("missing original failed fixture grant"))?;
        let old_root = Path::new(&original.manifest.prepared_root);
        let new_root = Path::new(&self.corrected_grant.prepared_root);
        if parent.authority.manifest_sha256 != self.original_grant_sha256
            || parent.recovered_from.as_deref() != Some(root_id)
            || diagnostic.original_grant_sha256 != root_id || original.recovered_from.is_some()
            || original.starts.len() != 1 || original.starts.get(&0) != Some(&diagnostic.failed_gate_id)
            || parent.starts.len() != 1 || parent.starts.get(&0) != Some(&self.failed_gate_id)
            || diagnostic.corrected_grant != parent.manifest
            || diagnostic.binding_revision != self.binding_revision
            || diagnostic.membership_sha256 != self.membership_sha256 || diagnostic.fixture_env != self.fixture_env
            || diagnostic.diagnostic()?.path != self.diagnostic()?.path
            || diagnostic.diagnostic()?.fixture_id_identifier != self.diagnostic()?.fixture_id_identifier
            || diagnostic.diagnostic()?.after_sha256 != self.diagnostic()?.before_sha256
            || old_root.starts_with(new_root) || new_root.starts_with(old_root)
        {
            return Err(refused("text fixture recovery must preserve the original and diagnostic lineage"));
        }
        if let Some(reader) = &self.reader {
            let matches_parent = diagnostic.reader.as_ref().is_some_and(|old| {
                old.path == reader.path && old.after_sha256 == reader.before_sha256
                    && old.qualified_cli_sha256 == reader.previous_cli_sha256
            });
            if !matches_parent {
                return Err(refused("reader must descend from the verifier pinned by the diagnostic grant"));
            }
        }
        verify_failed_case(state, &original.manifest, root_id,
            &diagnostic.failed_gate_id, &diagnostic.failed_receipt_sha256)?;
        verify_failed_case(state, &parent.manifest, &self.original_grant_sha256,
            &self.failed_gate_id, &self.failed_receipt_sha256)?;
        Ok(diagnostic)
    }

    #[cfg(unix)]
    pub(super) fn verify_original_evidence(&self, project: &Path, state: &RuntimeState) -> Result<super::source::VerifiedAssertion> {
        let parent = state.focused_validation_grants.get(&self.original_grant_sha256)
            .ok_or_else(|| refused("missing physical diagnostic grant"))?;
        let root_id = self.root_grant_sha256.as_deref()
            .ok_or_else(|| refused("missing original failed grant identity"))?;
        let diagnostic = self.parent_diagnostic(state, parent, root_id)?;
        let original = &state.focused_validation_grants[root_id].manifest;
        diagnostic.validate_ledger_path(state, original)?;
        let failure = diagnostic.verify_attempt_and_settlement(project, None)?;
        let assertion = super::source::verify_diagnostic(diagnostic.diagnostic()?, Path::new(&original.prepared_root),
            Path::new(&parent.manifest.prepared_root), &failure)?;
        if self.reader.is_none() {
            if let Some(old) = &diagnostic.reader {
                super::source::verify_running_reader(old)?;
            }
        }
        Ok(assertion)
    }
}
