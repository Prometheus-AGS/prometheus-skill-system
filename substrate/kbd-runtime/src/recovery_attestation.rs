//! A verifier independent of the operator authenticates the retained terminal
//! trace and reviews the pinned controller's ordering of every physical route.
//! The native reducer checks gate history independently. The attestation refers
//! to evidence bytes by digest, so journal replay needs neither those files nor
//! the historic SSH trust store.
use crate::scope_authority::{self, ScopeAuthorityInput, ScopeAuthorityRecord};
use crate::{Result, RuntimeError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

const NAMESPACE: &str = "prometheus-kbd-focused-recovery-attestation";
const KIND: &str = "kbd.focused-recovery-attestation/v1";
const MAX_MANIFEST: usize = 256 * 1024;
const MAX_SIGNATURE: usize = 32 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectedDigest {
    pub before_sha256: String,
    pub after_sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryAttestation {
    pub kind: String,
    pub verifier: String,
    pub original_grant_sha256: String,
    pub failed_gate_id: String,
    pub terminal_receipt_sha256: String,
    pub trace_path: String,
    pub trace_sha256: String,
    pub trace_provenance: String,
    pub controller_path: String,
    pub controller_sha256: String,
    pub controller_input: String,
    pub controller_input_sha256: String,
    pub failure_point: String,
    pub review_path: String,
    pub review_sha256: String,
    pub launch_routes: Vec<String>,
    pub all_routes_after_failure: bool,
    pub physical_starts: u64,
    pub runner_settled: bool,
    pub corrections: BTreeMap<String, CorrectedDigest>,
}

fn refused(reason: &str) -> RuntimeError {
    RuntimeError::ScopeAuthority(format!("focused recovery attestation: {reason}"))
}

pub(crate) fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn relative(s: &str) -> bool {
    let p = Path::new(s);
    !s.is_empty()
        && !s.contains('\\')
        && !s.chars().any(char::is_control)
        && s.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && p.components().all(|c| matches!(c, Component::Normal(_)))
}

pub(crate) fn description(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

fn parse(raw: &str) -> Result<RecoveryAttestation> {
    if raw.len() > MAX_MANIFEST {
        return Err(refused("oversized manifest"));
    }
    let a: RecoveryAttestation =
        serde_json::from_value(scope_authority::parse_canonical_payload(raw)?)
            .map_err(|e| refused(&format!("invalid evidence fields: {e}")))?;
    if a.kind != KIND
        || !description(&a.verifier)
        || ![
            &a.original_grant_sha256,
            &a.failed_gate_id,
            &a.terminal_receipt_sha256,
            &a.trace_sha256,
            &a.controller_sha256,
            &a.controller_input_sha256,
            &a.review_sha256,
        ]
        .into_iter()
        .all(|s| is_digest(s))
    {
        return Err(refused("invalid verifier, kind or evidence identity"));
    }
    if ![
        &a.trace_path,
        &a.review_path,
        &a.controller_path,
        &a.controller_input,
    ]
    .into_iter()
    .all(|p| relative(p))
        || a.trace_path == a.review_path
        || a.trace_sha256 == a.review_sha256
    {
        return Err(refused(
            "trace, review and controller require distinct, confined evidence references",
        ));
    }
    if !description(&a.trace_provenance)
        || !description(&a.failure_point)
        || a.launch_routes.is_empty()
        || a.launch_routes.iter().any(|r| !description(r))
        || a.launch_routes.iter().collect::<BTreeSet<_>>().len() != a.launch_routes.len()
        || !a.all_routes_after_failure
        || !a.runner_settled
        || a.physical_starts != 0
    {
        return Err(refused(
            "missing, ambiguous or adverse physical-start or settlement evidence",
        ));
    }
    if a.corrections.is_empty()
        || a.corrections.iter().any(|(p, d)| {
            !relative(p)
                || !is_digest(&d.before_sha256)
                || !is_digest(&d.after_sha256)
                || d.before_sha256 == d.after_sha256
        })
    {
        return Err(refused("invalid checksum correction list"));
    }
    Ok(a)
}

fn string_field<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let size = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    *bytes = &bytes[4..];
    let field = bytes.get(..size)?;
    *bytes = &bytes[size..];
    Some(field)
}

/// Ordinary OpenSSH public-key blobs are independent of SSH principals. Alias
/// principals sharing a signing key must not be able to fill both roles.
fn signing_key(signature: &str) -> Result<Vec<u8>> {
    if signature.len() > MAX_SIGNATURE {
        return Err(refused("oversized SSH signature"));
    }
    let body = signature
        .trim()
        .strip_prefix("-----BEGIN SSH SIGNATURE-----")
        .and_then(|s| s.strip_suffix("-----END SSH SIGNATURE-----"))
        .ok_or_else(|| refused("invalid SSH signature armor"))?;
    let body: String = body.split_ascii_whitespace().collect();
    let packet = STANDARD
        .decode(body)
        .map_err(|_| refused("invalid SSH signature encoding"))?;
    let mut fields = packet
        .strip_prefix(b"SSHSIG\0\0\0\x01")
        .ok_or_else(|| refused("unsupported SSH signature version"))?;
    let key = string_field(&mut fields).ok_or_else(|| refused("missing SSH public key"))?;
    let mut key_fields = key;
    let algorithm =
        string_field(&mut key_fields).ok_or_else(|| refused("missing SSH key algorithm"))?;
    // Certificate blobs can wrap a key under variable serial numbers and CA
    // metadata. Hardware-backed SSH blobs can alias a plain public key. Require
    // plain keys for this independent-role comparison.
    let canonical = match algorithm {
        b"ssh-ed25519" => string_field(&mut key_fields).is_some_and(|k| k.len() == 32),
        b"ssh-rsa" => (0..2).all(|_| {
            string_field(&mut key_fields).is_some_and(|n| {
                // Canonical positive SSH mpint.
                !n.is_empty()
                    && n[0] & 0x80 == 0
                    && (n[0] != 0 || n.get(1).is_some_and(|b| b & 0x80 != 0))
            })
        }),
        b"ecdsa-sha2-nistp256" | b"ecdsa-sha2-nistp384" | b"ecdsa-sha2-nistp521" => {
            let n = match algorithm {
                b"ecdsa-sha2-nistp256" => 65,
                b"ecdsa-sha2-nistp384" => 97,
                _ => 133,
            };
            string_field(&mut key_fields) == algorithm.strip_prefix(b"ecdsa-sha2-")
                && string_field(&mut key_fields).is_some_and(|p| p.len() == n && p[0] == 4)
        }
        _ => false,
    };
    if !canonical || !key_fields.is_empty() {
        return Err(refused("independence requires canonical plain SSH keys"));
    }
    Ok(key.to_vec())
}

fn independent(principal: &str, signature: &str, operator: &ScopeAuthorityRecord) -> Result<()> {
    if principal == operator.approver
        || signing_key(signature)? == signing_key(&operator.signature)?
    {
        return Err(refused(
            "verifier and operator must be independent principals and signing keys",
        ));
    }
    Ok(())
}

pub(crate) fn verify(
    input: &ScopeAuthorityInput,
    operator: &ScopeAuthorityRecord,
    project_root: &Path,
    prepared_root: &Path,
) -> Result<ScopeAuthorityRecord> {
    let a = parse(&input.manifest_raw)?;
    independent(&a.verifier, &input.signature, operator)?;
    let signers =
        scope_authority::allowed_signers_path()?.with_file_name("kbd-recovery-allowed-verifiers");
    if !signers.is_absolute() {
        return Err(refused(
            "verifier policy must use an absolute operator configuration path",
        ));
    }
    let canonical = signers.canonicalize()?;
    if canonical.starts_with(project_root.canonicalize()?)
        || canonical.starts_with(prepared_root.canonicalize()?)
    {
        return Err(refused(
            "verifier trust policy must be outside the project and prepared inputs",
        ));
    }
    let policy = read_policy(&canonical)?;
    scope_authority::verify_with_policy(input, &a.verifier, NAMESPACE, &policy)
}

#[cfg(unix)]
fn read_policy(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;
    let parent = path
        .parent()
        .and_then(|p| p.strip_prefix("/").ok())
        .ok_or_else(|| refused("invalid verifier trust path"))?;
    let dir = crate::ProjectionDirectory::open(Path::new("/"))?.directory(parent, false)?;
    let file = dir
        .file(
            path.file_name()
                .ok_or_else(|| refused("missing signer filename"))?,
            false,
        )?
        .ok_or_else(|| refused("missing verifier trust policy"))?;
    let metadata = file.metadata()?;
    // A hard-link into the claimant's checkout is not an independent trust root.
    if metadata.nlink() != 1 || metadata.mode() & 0o022 != 0 {
        return Err(refused(
            "verifier trust policy must have one link and no group/other write permission",
        ));
    }
    let mut bytes = Vec::new();
    file.take((MAX_MANIFEST + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST {
        return Err(refused("empty or oversized verifier trust policy"));
    }
    Ok(bytes)
}

#[cfg(not(unix))]
fn read_policy(_: &Path) -> Result<Vec<u8>> {
    Err(refused("anchored verifier trust unavailable on this host"))
}

pub(crate) fn read_record(
    record: &ScopeAuthorityRecord,
    operator: &ScopeAuthorityRecord,
) -> Result<RecoveryAttestation> {
    let a = parse(&record.manifest_raw)?;
    if record.namespace != NAMESPACE
        || record.approver != a.verifier
        || !is_digest(&record.allowed_signers_sha256)
        || format!("{:x}", Sha256::digest(record.manifest_raw.as_bytes())) != record.manifest_sha256
    {
        return Err(refused(
            "recorded verifier identity or evidence digest differs",
        ));
    }
    independent(&a.verifier, &record.signature, operator)?;
    Ok(a)
}

pub(crate) struct ArtifactAnchors<'a> {
    pub(crate) trace: (&'a str, &'a str),
    pub(crate) review: (&'a str, &'a str),
    pub(crate) controller: (&'a str, &'a str),
}

impl RecoveryAttestation {
    pub(crate) fn artifacts(&self) -> ArtifactAnchors<'_> {
        ArtifactAnchors {
            trace: (&self.trace_path, &self.trace_sha256),
            review: (&self.review_path, &self.review_sha256),
            controller: (&self.controller_path, &self.controller_sha256),
        }
    }
}

#[cfg(unix)]
pub(crate) fn open_artifact(root: &Path, name: &str) -> Result<std::fs::File> {
    // Walk from the filesystem root. An ancestor may not redirect evidence
    // reads through a symlink.
    let relative_root = root
        .strip_prefix("/")
        .map_err(|_| refused("evidence root must be absolute"))?;
    let dir = crate::ProjectionDirectory::open(Path::new("/"))?.directory(relative_root, false)?;
    let path = Path::new(name);
    let parent = dir.directory(
        path.parent().ok_or_else(|| refused("missing evidence parent"))?,
        false,
    )?;
    parent
        .file(path.file_name().ok_or_else(|| refused("missing evidence filename"))?, false)?
        .ok_or_else(|| refused("required evidence file missing"))
}

#[cfg(unix)]
pub(crate) fn verify_artifact(root: &Path, name: &str, digest: &str) -> Result<()> {
    use std::io::Read;
    const LIMIT: u64 = 16 * 1024 * 1024;
    let file = open_artifact(root, name)?;
    let mut hash = Sha256::new();
    let size = std::io::copy(&mut file.take(LIMIT + 1), &mut hash)?;
    if size == 0 || size > LIMIT || format!("{:x}", hash.finalize()) != digest {
        return Err(refused("empty, oversized or changed evidence artifact"));
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn verify_artifacts(
    project_root: &Path,
    prepared_root: &Path,
    anchors: &ArtifactAnchors<'_>,
) -> Result<()> {
    for (root, (name, digest)) in [
        (project_root, anchors.trace),
        (project_root, anchors.review),
        (prepared_root, anchors.controller),
    ] {
        verify_artifact(root, name, digest)?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn verify_artifacts(_: &Path, _: &Path, _: &ArtifactAnchors<'_>) -> Result<()> {
    Err(refused("anchored evidence reads unavailable on this host"))
}
