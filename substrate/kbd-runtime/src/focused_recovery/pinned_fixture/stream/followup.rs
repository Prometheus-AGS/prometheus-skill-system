//! A follow-up continues a failed stream recovery. The failed case and its build
//! become ancestors of the new chain instead of rival grants for the same item.
use super::{disjoint, refused, FocusedGrantRecord, Retry, RuntimeState, Source, FOLLOWUP_KIND, STREAM_KIND};
use crate::{focused_validation::FocusedStep, Result};
use std::path::Path;

/// Longest reviewed fixture edit list one follow-up case may carry.
pub(super) const MAX_EDITS: usize = 8;
/// Every admitted failure line reports the native worker's own terminal failure.
pub(super) const FAILURE_PREFIX: &str = "B4 native graph worker failed: ";
const MAX_FAILURE_LINE: usize = 512;

fn bad() -> crate::RuntimeError {
    refused("follow-up recovery must continue an exact failed stream recovery chain")
}

pub(super) fn valid_failure_line(line: &str) -> bool {
    line.len() <= MAX_FAILURE_LINE
        && line.strip_prefix(FAILURE_PREFIX).is_some_and(|rest| !rest.trim().is_empty())
        && !line.chars().any(char::is_control)
}

/// Walk a failed stream case back through each build and earlier failed case to
/// the authority-read leaf that opened the chain. Returns that leaf and every
/// grant between it and the failed case, the leaf included. Every visited
/// grant's prepared root must be disjoint from the follow-up's `root`.
pub(super) fn chain<'a>(
    state: &'a RuntimeState,
    mut record: &'a FocusedGrantRecord,
    root: &str,
) -> Result<(&'a FocusedGrantRecord, Vec<&'a str>)> {
    let mut extras: Vec<&'a str> = Vec::new();
    loop {
        let retry = super::super::parse(&record.authority.manifest_raw)?.ok_or_else(bad)?;
        let repair = retry.stream_repair.as_ref().ok_or_else(bad)?;
        let grants = &state.focused_validation_grants;
        let (build_id, build) = grants.get_key_value(&repair.build_grant_sha256).ok_or_else(bad)?;
        let (prev_id, prev) = grants.get_key_value(&retry.original_grant_sha256).ok_or_else(bad)?;
        if retry.corrected_grant != record.manifest
            || record.recovered_from.as_ref() != Some(build_id)
            || build.recovered_from.as_ref() != Some(prev_id)
            || extras.contains(&build_id.as_str())
            || extras.contains(&prev_id.as_str())
            || !disjoint(&build.manifest.prepared_root, root)
            || !disjoint(&prev.manifest.prepared_root, root)
        {
            return Err(bad());
        }
        extras.extend([build_id.as_str(), prev_id.as_str()]);
        if retry.kind == STREAM_KIND {
            return Ok((prev, extras));
        }
        if retry.kind != FOLLOWUP_KIND || prev.starts.len() != 1 {
            return Err(bad());
        }
        super::super::super::partial_case::verify_failed_case(
            state,
            &prev.manifest,
            prev_id,
            &retry.failed_gate_id,
            &retry.failed_receipt_sha256,
        )?;
        record = prev;
    }
}

/// The repaired source of the failed case, which the follow-up build diffs against.
pub(super) fn previous_source(parent: &Retry) -> Result<&Source> {
    parent.stream_repair.as_ref().map(|repair| &repair.source).ok_or_else(bad)
}

/// A follow-up source continues the exact inventory and base commit of the
/// previous build and names a new commit whose tree is the reviewed candidate.
pub(super) fn continues(previous: &Source, next: &Source) -> bool {
    next.before_sha256 == previous.after_sha256
        && next.prior_commit == previous.commit
        && next.tree != previous.tree
}

/// Directories that hold each step's launcher: the scenario oracle's tree.
pub(super) fn oracle_dirs(steps: &[FocusedStep]) -> Vec<&Path> {
    steps.iter().filter_map(|step| step.argv.get(1)).filter_map(|launcher| Path::new(launcher).parent()).collect()
}

/// A follow-up edit may not name a step argument or sit inside the oracle's tree.
pub(super) fn in_oracle(path: &str, oracle: &[&Path], steps: &[FocusedStep]) -> bool {
    steps.iter().any(|step| step.argv.iter().any(|arg| arg == path))
        || oracle.iter().any(|dir| Path::new(path).starts_with(dir))
}

/// A follow-up patch may not remove or rewrite a line containing `assert` or
/// `throw `. Support modules beside the reader hold scenario assertions, which
/// the directory rule does not cover. This is a line rule, not a semantic proof.
#[cfg(unix)]
pub(super) fn removes_check(line: &str) -> bool {
    line.contains("assert") || line.contains("throw ")
}
