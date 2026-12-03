//! Validate each byte edit against a narrow language of read-only diagnostic
//! messages or an updated digest argument to an existing executable hash check.
use super::{refused, Diagnostic, Reader};
use crate::Result;
use sha2::{Digest, Sha256};
use std::path::Path;

fn source(root: &Path, path: &str, digest: &str) -> Result<String> {
    let bytes = super::super::case_setup::read_pinned(root, path, digest)?;
    String::from_utf8(bytes).map_err(|_| refused("support module is not UTF-8 source"))
}

fn identifier(name: &str) -> bool {
    crate::focused_validation::valid_env_key(name)
}

fn property_path(value: &str) -> bool {
    value.split('.').all(identifier)
}

fn diagnostic_message(predicate: &str, message: &str, fixture: &str) -> Option<String> {
    // Mirror the conjunction's evaluation order. A failed earlier comparison
    // can leave later property paths undefined.
    let mut fields = Vec::new();
    for term in predicate.split("&&") {
        let (left, right) = term.split_once("===")?;
        let (left, right) = (left.trim(), right.trim());
        if !property_path(left) || !(property_path(right) || right.parse::<u64>().is_ok()
            && right.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let label = left.rsplit('.').next()?;
        fields.push(format!("{left} !== {right} ? '{label}'"));
    }
    if fields.is_empty() || !message.bytes().all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b))
        || message.trim().is_empty()
    {
        return None;
    }
    Some(format!("`{message}; ${{{fixture}}}: ${{{} : ''}}`", fields.join(" : ")))
}

pub(super) fn verify_diagnostic(edit: &Diagnostic, old: &Path, new: &Path, stderr: &str) -> Result<()> {
    let original = source(old, &edit.path, &edit.before_sha256)?;
    let corrected = source(new, &edit.path, &edit.after_sha256)?;
    let mut matches = 0;
    for (offset, assertion) in original.match_indices("assert.ok(") {
        let prior_tokens = original[..offset].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'));
        if !prior_tokens.into_iter().any(|token| token == edit.fixture_id_identifier) {
            continue;
        }
        if !original[..offset].rsplit('\n').next().unwrap_or_default().trim().is_empty() {
            continue;
        }
        let args = &original[offset + assertion.len()..];
        let Some((statement, _)) = args.split_once(");") else { continue };
        let Some((predicate, literal)) = statement.rsplit_once(", ") else { continue };
        let Some(message) = literal.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) else { continue };
        if !stderr.contains(message) { continue; }
        let Some(replacement) = diagnostic_message(predicate, message, &edit.fixture_id_identifier) else { continue };
        let start = offset + assertion.len() + predicate.len() + 2;
        let end = start + literal.len();
        if corrected.strip_prefix(&original[..start]).and_then(|s| s.strip_prefix(&replacement))
            == Some(&original[end..])
        {
            matches += 1;
        }
    }
    if matches != 1 {
        return Err(refused("diagnostic must change only the error message of the original failed equality assertion"));
    }
    Ok(())
}

pub(super) fn verify_reader(edit: &Reader, old: &Path, new: &Path) -> Result<()> {
    let original = source(old, &edit.path, &edit.before_sha256)?;
    let corrected = source(new, &edit.path, &edit.after_sha256)?;
    let before = format!("equal(hash(readFileSync(executable)), '{}',", edit.previous_cli_sha256);
    let after = format!("equal(hash(readFileSync(executable)), '{}',", edit.qualified_cli_sha256);
    if original.matches(&before).count() != 1 || original.replacen(&before, &after, 1) != corrected {
        return Err(refused("reader must change only the checked verifier digest literal"));
    }
    verify_running_reader(edit)
}

pub(super) fn verify_running_reader(edit: &Reader) -> Result<()> {
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(std::env::current_exe()?)?, &mut hash)?;
    if format!("{:x}", hash.finalize()) != edit.qualified_cli_sha256 {
        return Err(refused("reader pin differs from the running qualified verifier"));
    }
    Ok(())
}
