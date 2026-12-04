//! Check that a reviewed in-place unified patch connects the pinned source bytes.
use super::refused;
use crate::{Result, RuntimeError};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) struct ReviewedPatch<'a> {
    files: BTreeMap<&'a str, &'a str>,
}

impl<'a> ReviewedPatch<'a> {
    pub(super) fn parse<'p>(mut patch: &'a str, paths: impl Iterator<Item = &'p str>) -> Result<Self> {
        let mut files = BTreeMap::new();
        while !patch.is_empty() {
            let before = take_line(&mut patch)?
                .strip_prefix("--- a/")
                .ok_or_else(invalid_file_scope)?;
            let after = take_line(&mut patch)?
                .strip_prefix("+++ b/")
                .ok_or_else(invalid_file_scope)?;
            if before != after || !patch.starts_with("@@ ") {
                return Err(invalid_file_scope());
            }
            let body = patch;
            while patch.starts_with("@@ ") {
                take_hunk(&mut patch)?;
            }
            let body = &body[..body.len() - patch.len()];
            if files.insert(before, body).is_some() {
                return Err(invalid_file_scope());
            }
        }
        if files.is_empty() || !files.keys().copied().eq(paths) {
            return Err(invalid_file_scope());
        }
        Ok(Self { files })
    }

    /// Whether any line the reviewed hunks remove satisfies `check`.
    pub(super) fn removes_any(&self, check: impl Fn(&str) -> bool) -> bool {
        self.files.values().flat_map(|body| body.lines()).filter_map(|line| line.strip_prefix('-')).any(check)
    }

    /// Apply only the policy's literal changes at unique whole-line source anchors.
    /// The file and line numbers in a project's review may differ from the template.
    pub(super) fn verify_at_anchors(&self, role: &str, old: &[u8], new: &[u8]) -> Result<()> {
        let old = std::str::from_utf8(old).map_err(|_| source_mismatch())?;
        let mut remaining = *self.files.get(role).ok_or_else(invalid_file_scope)?;
        let mut expected = Vec::new();
        let mut cursor = 0;
        while !remaining.is_empty() {
            let mut rows = take_hunk(&mut remaining)?.rows;
            let mut before = Vec::new();
            let mut after = Vec::new();
            while !rows.is_empty() {
                let row = take_row(&mut rows)?;
                if let Some(bytes) = row.before { before.extend_from_slice(bytes); }
                if let Some(bytes) = row.after { after.extend_from_slice(bytes); }
            }
            if before.is_empty() { return Err(invalid_hunk()); }
            let needle = std::str::from_utf8(&before).map_err(|_| invalid_hunk())?;
            let mut matches = old.match_indices(needle).map(|(at, _)| at)
                .filter(|at| *at == 0 || old.as_bytes()[at - 1] == b'\n');
            let at = matches.next().ok_or_else(source_mismatch)?;
            if at < cursor || matches.next().is_some() { return Err(source_mismatch()); }
            expected.extend_from_slice(&old.as_bytes()[cursor..at]);
            expected.extend_from_slice(&after);
            cursor = at + before.len();
        }
        expected.extend_from_slice(&old.as_bytes()[cursor..]);
        if expected != new {
            return Err(refused("provider fixture correction changed bytes outside its approved setup transformation"));
        }
        Ok(())
    }

    pub(super) fn verify_preimage(
        &self,
        path: &str,
        corrected: &[u8],
        before_sha256: &str,
    ) -> Result<()> {
        let mut patch = *self.files.get(path).ok_or_else(invalid_file_scope)?;
        let mut corrected_lines = corrected.split_inclusive(|byte| *byte == b'\n');
        let (mut old_end, mut new_end) = (0usize, 0usize);
        let mut preimage = Sha256::new();
        let mut old_eof = false;
        let mut hash_old = |line: &[u8]| -> Result<()> {
            if old_eof {
                return Err(source_mismatch());
            }
            preimage.update(line);
            old_eof = !line.ends_with(b"\n");
            Ok(())
        };

        while !patch.is_empty() {
            let hunk = take_hunk(&mut patch)?;
            let gap = hunk.new.offset.checked_sub(new_end).ok_or_else(invalid_hunk)?;
            if old_end.checked_add(gap) != Some(hunk.old.offset) {
                return Err(invalid_hunk());
            }
            for _ in 0..gap {
                hash_old(corrected_lines.next().ok_or_else(source_mismatch)?)?;
            }
            let mut rows = hunk.rows;
            while !rows.is_empty() {
                let row = take_row(&mut rows)?;
                if let Some(expected) = row.after {
                    if corrected_lines.next() != Some(expected) {
                        return Err(source_mismatch());
                    }
                }
                if let Some(line) = row.before {
                    hash_old(line)?;
                }
            }
            old_end = hunk.old.offset.checked_add(hunk.old.lines).ok_or_else(invalid_hunk)?;
            new_end = hunk.new.offset.checked_add(hunk.new.lines).ok_or_else(invalid_hunk)?;
        }
        for line in corrected_lines {
            hash_old(line)?;
        }
        if format!("{:x}", preimage.finalize()) != before_sha256 {
            return Err(source_mismatch());
        }
        Ok(())
    }
}

struct Hunk<'a> {
    old: LineRange,
    new: LineRange,
    rows: &'a str,
}

struct LineRange {
    offset: usize,
    lines: usize,
}

impl LineRange {
    fn parse(value: &str, prefix: char) -> Result<Self> {
        let value = value.strip_prefix(prefix).ok_or_else(invalid_hunk)?;
        let (first, lines) = value.split_once(',').unwrap_or((value, "1"));
        let first = decimal(first)?;
        let lines = decimal(lines)?;
        // With zero lines, unified diff names the line before the insertion point.
        let offset = if lines == 0 {
            first
        } else {
            first.checked_sub(1).ok_or_else(invalid_hunk)?
        };
        Ok(Self { offset, lines })
    }
}

fn decimal(value: &str) -> Result<usize> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid_hunk());
    }
    value.parse().map_err(|_| invalid_hunk())
}

fn take_hunk<'a>(patch: &mut &'a str) -> Result<Hunk<'a>> {
    let header = take_line(patch)?.strip_prefix("@@ ").ok_or_else(invalid_hunk)?;
    let (ranges, context) = header.split_once(" @@").ok_or_else(invalid_hunk)?;
    if !context.is_empty() && !context.starts_with(' ') {
        return Err(invalid_hunk());
    }
    let (before, after) = ranges.split_once(' ').ok_or_else(invalid_hunk)?;
    let old = LineRange::parse(before, '-')?;
    let new = LineRange::parse(after, '+')?;
    let body = *patch;
    let (mut before_left, mut after_left) = (old.lines, new.lines);
    let mut changed = false;
    while before_left != 0 || after_left != 0 {
        let row = take_row(patch)?;
        if row.before.is_some() {
            before_left = before_left.checked_sub(1).ok_or_else(invalid_hunk)?;
        }
        if row.after.is_some() {
            after_left = after_left.checked_sub(1).ok_or_else(invalid_hunk)?;
        }
        changed |= row.before.is_none() || row.after.is_none();
    }
    if !changed {
        return Err(invalid_hunk());
    }
    let rows = &body[..body.len() - patch.len()];
    Ok(Hunk { old, new, rows })
}

struct HunkRow<'a> {
    before: Option<&'a [u8]>,
    after: Option<&'a [u8]>,
}

fn take_row<'a>(patch: &mut &'a str) -> Result<HunkRow<'a>> {
    const NO_NEWLINE: &str = "\\ No newline at end of file\n";
    let line = take_record(patch)?;
    let (tag, bytes) = line.as_bytes().split_first().ok_or_else(invalid_hunk)?;
    let pending = *patch;
    let bytes = if let Some(rest) = pending.strip_prefix(NO_NEWLINE) {
        *patch = rest;
        bytes.strip_suffix(b"\n")
            .filter(|line| !line.is_empty())
            .ok_or_else(invalid_hunk)?
    } else {
        bytes
    };
    match *tag {
        b' ' => Ok(HunkRow { before: Some(bytes), after: Some(bytes) }),
        b'-' => Ok(HunkRow { before: Some(bytes), after: None }),
        b'+' => Ok(HunkRow { before: None, after: Some(bytes) }),
        _ => Err(invalid_hunk()),
    }
}

fn take_line<'a>(patch: &mut &'a str) -> Result<&'a str> {
    take_record(patch)?.strip_suffix('\n').ok_or_else(invalid_hunk)
}

fn take_record<'a>(patch: &mut &'a str) -> Result<&'a str> {
    let pending = *patch;
    let newline = pending.find('\n').ok_or_else(invalid_hunk)?;
    let (line, rest) = pending.split_at(newline + 1);
    *patch = rest;
    Ok(line)
}

fn invalid_file_scope() -> RuntimeError {
    refused("compile repair patch scope differs from the named source files")
}

fn invalid_hunk() -> RuntimeError {
    refused("compile repair patch contains a malformed or unsupported hunk")
}

fn source_mismatch() -> RuntimeError {
    refused("compile repair patch does not match the pinned source bytes")
}
