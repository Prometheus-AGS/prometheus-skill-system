//! Compare staged files directly to the blob IDs in the immutable Git tree.
//! A gitlink supplies its own commit ID. Its signed object-store location
//! provides read access only and cannot substitute a different tree.
use super::{git_oid, refused, Candidate};
use crate::focused_recovery::read_source_repair_artifact;
use crate::focused_validation::FocusedGrant;
use crate::recovery_attestation::relative;
use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilePin {
    sha256: String,
    exec_bits: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Inventory {
    kind: String,
    regular: BTreeMap<String, FilePin>,
    links: BTreeMap<String, String>,
    runtime_starts: u64,
}

fn pinned(grant: &FocusedGrant, name: &str) -> Result<Vec<u8>> {
    read_source_repair_artifact(Path::new(&grant.prepared_root), name, &grant.input_digests[name])
}

fn json(grant: &FocusedGrant, name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&pinned(grant, name)?)?)
}

fn relocate(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::String(text) => {
            if text == old || text.strip_prefix(old).is_some_and(|suffix| suffix.starts_with('/')) {
                text.replace_range(..old.len(), new);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|v| relocate(v, old, new)),
        Value::Object(values) => values.values_mut().for_each(|v| relocate(v, old, new)),
        _ => {}
    }
}

pub(super) fn verify_setup(candidate: &Candidate, prior: &FocusedGrant, grant: &FocusedGrant) -> Result<()> {
    let source = &candidate.source_inventory_input;
    let cache = &candidate.cache_inventory_input;
    let plan_input = &candidate.plan_input;
    let fixture_input = &candidate.fixture_input;
    let old_source = json(prior, source)?;
    let new_source = json(grant, source)?;
    if old_source["regular"] == new_source["regular"] && old_source["links"] == new_source["links"] {
        return Err(refused("candidate contains the predecessor's same source inventory"));
    }
    let mut plan = json(prior, plan_input)?;
    let mut fixture = json(prior, fixture_input)?;
    let mut caches = json(prior, cache)?;
    let new_fixture = json(grant, fixture_input)?;
    let new_plan = json(grant, plan_input)?;
    let old_source_digest = prior.input_digests[source].as_str();
    if plan["kind"] != "uar.graph06-native-focus-plan/v1" || fixture["kind"] != "uar.b4-fixture-set/v1"
        || caches["kind"] != "uar.graph06-offline-cache-readback/v1"
        || plan["contractDigest"] != grant.contract_digest || plan["attemptId"].as_str().is_none()
        || fixture["contractDigest"] != grant.contract_digest || fixture["attemptId"] != plan["attemptId"]
        || plan["candidateSourceSha256"] != old_source_digest || fixture["candidateSourceSha256"] != old_source_digest
        || plan["sourceFiles"]["path"].as_str() != Some(source.as_str())
        || plan["sourceFiles"]["sha256"] != old_source_digest
        || plan["offlineCaches"]["path"].as_str() != Some(cache.as_str())
        || plan["offlineCaches"]["sha256"] != prior.input_digests[cache]
        || plan["build"]["commands"].as_array().is_none_or(Vec::is_empty)
    {
        return Err(refused("predecessor native plan, fixture or cache is detached from the grant"));
    }
    relocate(&mut plan, &prior.prepared_root, &grant.prepared_root);
    relocate(&mut caches, &prior.prepared_root, &grant.prepared_root);
    let build = plan["build"].as_object_mut().ok_or_else(|| refused("missing native build plan"))?;
    build.remove("retainedPrerequisite");
    build.remove("retainedIdentityPrerequisite");
    build.get_mut("linux").and_then(Value::as_object_mut)
        .ok_or_else(|| refused("missing Linux build plan"))?.remove("retainedServerFull");
    let next_digest = Value::String(grant.input_digests[source].clone());
    plan["sourceFiles"]["sha256"] = next_digest.clone();
    plan["candidateSourceSha256"] = next_digest.clone();
    plan["offlineCaches"]["sha256"] = Value::String(grant.input_digests[cache].clone());
    fixture["candidateSourceSha256"] = next_digest;
    if fixture["packetStartedMonotonicNs"] == new_fixture["packetStartedMonotonicNs"] {
        return Err(refused("candidate fixture still uses its predecessor's packet clock"));
    }
    fixture["packetStartedMonotonicNs"] = new_fixture["packetStartedMonotonicNs"].clone();
    if plan != new_plan || fixture != new_fixture || caches != json(grant, cache)? {
        return Err(refused("candidate changes the native invocation, fixture, cache or oracle"));
    }
    Ok(())
}

fn git(repo: &Path, module: bool, args: &[&str]) -> Result<Vec<u8>> {
    let mut git = Command::new("git");
    git.env_clear().env("PATH", "/usr/bin:/bin").env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "");
    git.arg(if module { "--git-dir" } else { "-C" }).arg(repo);
    let out = git.args(args).output()?;
    if !out.status.success() {
        return Err(refused("candidate Git commit, tree or module object is unavailable"));
    }
    Ok(out.stdout)
}

struct Verifier<'a> {
    root: &'a Path,
    candidate: &'a Candidate,
    files: Inventory,
    modules: BTreeSet<String>,
}

impl Verifier<'_> {
    fn verify_tree(&mut self, repo: &Path, prefix: &str, commit: &str) -> Result<()> {
        let raw = git(repo, !prefix.is_empty(), &["cat-file", "commit", commit])?;
        let oid = blob_id("commit", &raw);
        let tree = raw.split(|b| *b == b'\n').next().and_then(|line| std::str::from_utf8(line).ok())
            .and_then(|line| line.strip_prefix("tree ")).filter(|id| git_oid(id))
            .ok_or_else(|| refused("invalid commit tree"))?;
        if oid != commit || (prefix.is_empty() && tree != self.candidate.tree) {
            return Err(refused("candidate Git commit/tree mismatch"));
        }
        let listing = git(repo, !prefix.is_empty(), &["ls-tree", "-rz", "--full-tree", tree])?;
        for record in listing.split(|b| *b == 0).filter(|row| !row.is_empty()) {
            let (header, rel) = std::str::from_utf8(record).ok().and_then(|text| text.split_once('\t'))
                .ok_or_else(|| refused("unsupported candidate Git tree entry"))?;
            if !relative(rel) || Path::new(rel).components().any(|c| c.as_os_str() == ".git") {
                return Err(refused("unsafe candidate Git tree path"));
            }
            let name = if prefix.is_empty() { rel.to_owned() } else { format!("{prefix}/{rel}") };
            let (mode, oid) = header.rsplit_once(' ').filter(|(_, oid)| git_oid(oid))
                .ok_or_else(|| refused("invalid candidate Git object ID"))?;
            if mode == "160000 commit" {
                let dir = self.candidate.module_git_dirs.get(&name)
                    .ok_or_else(|| refused("candidate Git module store is missing"))?;
                if !self.modules.insert(name.clone()) || !Path::new(dir).is_absolute() {
                    return Err(refused("invalid candidate Git module store"));
                }
                self.verify_tree(Path::new(dir), &name, oid)?;
                continue;
            }
            let path = self.root.join(&name);
            if mode == "120000 blob" {
                let target = fs::read_link(&path)?;
                let expected = self.files.links.remove(&name).ok_or_else(|| refused("unlisted candidate link"))?;
                if target.as_os_str() != OsStr::new(&expected) || blob_id("blob", target.as_os_str().as_bytes()) != oid {
                    return Err(refused("candidate Git symlink target changed"));
                }
            } else {
                let pin = self.files.regular.remove(&name).ok_or_else(|| refused("unlisted candidate file"))?;
                if !matches!(mode, "100644 blob" | "100755 blob") || (mode == "100755 blob") != (pin.exec_bits & 0o100 != 0) {
                    return Err(refused("candidate Git executable mode changed"));
                }
                let mut file = fs::File::open(&path)?;
                let meta = file.metadata()?;
                if !meta.is_file() || (meta.permissions().mode() & 0o111) != pin.exec_bits {
                    return Err(refused("candidate file type or mode differs from inventory"));
                }
                let mut git_hash = Sha1::new();
                git_hash.update(format!("blob {}\0", meta.len()));
                let mut hash = Sha256::new();
                let mut buf = [0; 65536];
                loop {
                    let size = file.read(&mut buf)?;
                    if size == 0 { break; }
                    git_hash.update(&buf[..size]);
                    hash.update(&buf[..size]);
                }
                if format!("{:x}", hash.finalize()) != pin.sha256 || format!("{:x}", git_hash.finalize()) != oid {
                    return Err(refused(&format!("candidate bytes differ from Git or the signed inventory at {name}")));
                }
            }
        }
        Ok(())
    }
}

fn blob_id(kind: &str, bytes: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("{kind} {}\0", bytes.len()));
    hash.update(bytes);
    format!("{:x}", hash.finalize())
}

fn walk(dir: &Path, visit: &mut impl FnMut(&Path, &fs::FileType) -> Result<bool>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if visit(&path, &ty)? && ty.is_dir() { walk(&path, visit)?; }
    }
    Ok(())
}

fn check_files(root: &Path, inventory: &Inventory, grant: &FocusedGrant) -> Result<()> {
    walk(root, &mut |path, ty| {
        let rel = path.strip_prefix(root).ok().and_then(Path::to_str).ok_or_else(|| refused("invalid staged path"))?;
        if matches!(rel, ".native" | "target" | "node_modules") {
            if !ty.is_dir() { return Err(refused("candidate auxiliary directory is redirected")); }
            return Ok(false);
        }
        if !ty.is_dir() && !(ty.is_file() && (inventory.regular.contains_key(rel) || grant.input_digests.contains_key(rel))
            || ty.is_symlink() && inventory.links.contains_key(rel)) {
            return Err(refused(&format!("untracked or redirected candidate build input at {rel}")));
        }
        Ok(true)
    })
}

pub(super) fn verify(project: &Path, candidate: &Candidate, grant: &FocusedGrant, position: u32) -> Result<()> {
    let root = Path::new(&grant.prepared_root);
    if root.canonicalize()? != root || root.metadata()?.permissions().mode() & 0o077 != 0 {
        return Err(refused("candidate root must be private and canonical"));
    }
    let files: Inventory = serde_json::from_slice(&pinned(grant, &candidate.source_inventory_input)?)?;
    if files.kind != "uar.graph06-source-file-inventory/v1" || files.runtime_starts != 0 || files.regular.is_empty() {
        return Err(refused("candidate source inventory must be a fresh Git projection"));
    }
    check_files(root, &files, grant)?;
    let mut verifier = Verifier { root, candidate, files, modules: BTreeSet::new() };
    verifier.verify_tree(project, "", &candidate.commit)?;
    if !verifier.files.regular.is_empty() || !verifier.files.links.is_empty()
        || verifier.modules.len() != candidate.module_git_dirs.len() {
        return Err(refused("candidate inventory or module store contains entries outside the Git tree"));
    }
    let plan = json(grant, &candidate.plan_input)?;
    let caches = json(grant, &candidate.cache_inventory_input)?;
    check_cargo_homes(root, &plan, &caches)?;
    if position == 0 {
        check_packet_window(grant, &plan, &json(grant, &candidate.fixture_input)?)?;
        check_outputs(root, candidate, &plan, &caches)?;
    }
    Ok(())
}

// The pinned Node launcher uses libuv's precise clock. On Darwin this is
// mach_continuous_time, exposed by libc as CLOCK_MONOTONIC_RAW.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn packet_now_ns() -> Result<u128> {
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_MONOTONIC_RAW;
    #[cfg(target_os = "linux")]
    let clock = libc::CLOCK_MONOTONIC;
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: now is a writable timespec and the clock ID is native to this host.
    if unsafe { libc::clock_gettime(clock, &mut now) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(now.tv_sec as u128 * 1_000_000_000 + now.tv_nsec as u128)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn packet_now_ns() -> Result<u128> {
    Err(refused("unsupported native packet clock"))
}

fn check_packet_window(grant: &FocusedGrant, plan: &Value, fixture: &Value) -> Result<()> {
    let origin = fixture["packetStartedMonotonicNs"].as_str()
        .filter(|text| !text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|text| text.parse::<u128>().ok())
        .ok_or_else(|| refused("invalid native packet clock origin"))?;
    let schedule = &plan["schedule"];
    let window = schedule["budget"]["serialCeilingSeconds"].as_u64()
        .zip(schedule["packetFinalization"]["totalSeconds"].as_u64())
        .and_then(|(total, reserve)| total.checked_sub(reserve))
        .ok_or_else(|| refused("invalid native packet terminal window"))?;
    let starts = schedule["starts"].as_array().ok_or_else(|| refused("missing native start schedule"))?;
    let mut work_window = window;
    for step in &grant.steps[1..] {
        let selection = step.env.get("UAR_B4_SELECTION_ID")
            .ok_or_else(|| refused("native case or control lacks its signed selection"))?;
        let id = format!("macos/controller/{selection}");
        let mut rows = starts.iter().filter(|row| row["definition"].as_str() == Some(selection.as_str())
            && row["id"].as_str() == Some(id.as_str()));
        let work = rows.next().and_then(|row| row["terminalSeconds"].as_u64())
            .filter(|reserve| *reserve > 0)
            .and_then(|reserve| window.checked_sub(reserve))
            .ok_or_else(|| refused("invalid native case or control terminal reserve"))?;
        if rows.next().is_some() {
            return Err(refused("duplicate native case or control start"));
        }
        work_window = work_window.min(work);
    }
    let now = packet_now_ns()?;
    if now < origin || now >= origin + u128::from(work_window) * 1_000_000_000 {
        return Err(refused("native packet clock origin is future or its signed window has expired"));
    }
    Ok(())
}

fn check_cargo_homes(root: &Path, plan: &Value, caches: &Value) -> Result<()> {
    let build = &plan["build"];
    for (venue, declared) in [("macos", &build["macos"]["buildEnvironment"]["CARGO_HOME"]),
        ("linux", &build["linux"]["cargoHome"])] {
        let home = root.join(".native").join(venue).join("cargo");
        let inventory = &caches["venues"][venue];
        if declared.as_str().map(Path::new) != Some(home.as_path())
            || inventory["path"].as_str().map(Path::new) != Some(home.as_path())
            || home.canonicalize()? != home || !home.is_dir()
        {
            return Err(refused("native Cargo home differs from the pinned candidate cache"));
        }
        let pins = inventory["inputFileHashes"].as_object()
            .ok_or_else(|| refused("missing retained Cargo cache file pins"))?;
        for name in ["config", "config.toml"] {
            let path = home.join(name);
            match (fs::symlink_metadata(&path), pins.get(name)) {
                (Err(err), None) if err.kind() == std::io::ErrorKind::NotFound => {}
                (Ok(meta), Some(pin)) if meta.is_file() && path.canonicalize()? == path => {
                    let mut hash = Sha256::new();
                    std::io::copy(&mut fs::File::open(&path)?, &mut hash)?;
                    if pin.as_str() != Some(format!("{:x}", hash.finalize()).as_str()) {
                        return Err(refused("native Cargo configuration differs from its retained cache hash"));
                    }
                }
                _ => return Err(refused("unlisted, missing or redirected native Cargo configuration")),
            }
        }
    }
    Ok(())
}

fn check_outputs(root: &Path, candidate: &Candidate, plan: &Value, caches: &Value) -> Result<()> {
    let base = Path::new(&candidate.plan_input).parent().ok_or_else(|| refused("missing build root"))?;
    let linux = Path::new(".native/linux/targets");
    let mut allowed = BTreeMap::new();
    let artifacts = &caches["nativeSourceArtifacts"];
    if !artifacts.is_null() {
        let rows = artifacts["files"].as_array().ok_or_else(|| refused("missing native source archives"))?;
        for (venue, target) in [("macos", base), ("linux", linux)] {
            let cache = target.join("server-full/xberg-tesseract-cache");
            if artifacts["venues"][venue]["cacheBase"].as_str().map(Path::new) != Some(cache.as_path()) {
                return Err(refused("native archive path escapes the fresh target"));
            }
            for row in rows {
                let name = row["path"].as_str().filter(|name| relative(name) && name.starts_with("source-artifacts/"))
                    .ok_or_else(|| refused("invalid native source archive path"))?;
                let digest = row["sha256"].as_str().filter(|v| crate::focused_validation::is_digest(v))
                    .ok_or_else(|| refused("invalid native archive digest"))?;
                allowed.insert(root.join(&cache).join(name), digest);
            }
        }
    }
    let mut dirs: Vec<PathBuf> = ["server-full", "identity", "macos", "linux", "receipts"]
        .into_iter().map(|part| root.join(base).join(part)).collect();
    for target in ["server-full", "identity"] {
        let dir = root.join(linux).join(target);
        if plan["build"]["linux"]["targets"][target].as_str().map(Path::new) != Some(dir.as_path()) {
            return Err(refused("Linux build target is outside the candidate"));
        }
        dirs.push(dir);
    }
    dirs.push(root.join("target/dedicated-runtime"));
    for entry in fs::read_dir(root.join(base))? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| name.starts_with("graph-")) { dirs.push(entry.path()); }
    }
    for dir in dirs {
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
            Ok(meta) if meta.is_dir() && dir.canonicalize()? == dir => {}
            Ok(_) => return Err(refused("candidate build output is redirected or prefilled")),
        }
        walk(&dir, &mut |path, ty| {
            if !ty.is_dir() {
                let digest = allowed.remove(path).filter(|_| ty.is_file())
                    .ok_or_else(|| refused("candidate contains a preexisting build output"))?;
                let mut hash = Sha256::new();
                std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
                if format!("{:x}", hash.finalize()) != digest {
                    return Err(refused("candidate native source archive changed"));
                }
            }
            Ok(true)
        })?;
    }
    if !allowed.is_empty() { return Err(refused("candidate is missing a pinned native source archive")); }
    Ok(())
}
