use super::super::super::{case_setup::read_pinned, patch_provenance::ReviewedPatch};
use super::*;
use crate::recovery_attestation::{open_artifact, verify_artifact};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek};
use std::os::unix::fs::PermissionsExt;
use std::{fs, process::Command};

fn json_file(root: &Path, a: &Anchor) -> Result<Value> {
    Ok(serde_json::from_slice(&read_pinned(root, &a.path, &a.sha256)?)?)
}
fn grant_json(grant: &FocusedGrant, name: &str) -> Result<Value> {
    let digest = grant
        .input_digests
        .get(name)
        .ok_or_else(|| refused("missing pinned JSON input"))?;
    Ok(serde_json::from_slice(&read_pinned(
        Path::new(&grant.prepared_root),
        name,
        digest,
    )?)?)
}
fn git(project: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("/usr/bin/git")
        .current_dir(project)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(refused("reviewed Git object unavailable"));
    }
    Ok(out.stdout)
}

/// Carry the architecture of the predecessor binary for each venue independently.
fn native_target(file: &mut fs::File) -> Result<(u8, u32)> {
    let mut header = [0u8; 20];
    file.read_exact(&mut header)?;
    file.rewind()?;
    if header[..6] == *b"\x7fELF\x02\x01" {
        return Ok((1, u16::from_le_bytes([header[18], header[19]]) as u32));
    }
    if header[..4] == [0xcf, 0xfa, 0xed, 0xfe] {
        return Ok((2, u32::from_le_bytes([header[4], header[5], header[6], header[7]])));
    }
    Err(refused("unrecognized native runtime architecture"))
}

impl StreamBuild {
    /// `base` is the tree the reviewed patch applies to: the prior commit for a
    /// first repair, or the previous build's tree for a follow-up.
    fn verify_source(&self, retry: &Retry, project: &Path, grant: &FocusedGrant, base: &str) -> Result<()> {
        let root = Path::new(&grant.prepared_root);
        let source = &self.source;
        let bad = || {
            refused("the signed product repair must be the reviewed direct Git derivative and exact native build setup")
        };
        let producer = json_file(project, &self.controller_review)?;
        let input_map = serde_jcs::to_vec(&grant.input_digests).map_err(|_| bad())?;
        let reviewer = producer["reviewer"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(bad)?;
        if producer
            != json!({"kind":"kbd.stream-build-controller-review/v1","outcome":"approved","reviewer":reviewer,
            "originalGrantSha256":retry.original_grant_sha256,"failedGateId":retry.failed_gate_id,"source":source,
            "controller":self.controller,"config":self.config,"recipes":self.recipes,
            "inputMapSha256":format!("{:x}",Sha256::digest(input_map))})
        {
            return Err(bad());
        }
        let review = json_file(project, &self.source_review)?;
        if review
            != json!({"kind":"kbd.stream-product-review/v1","outcome":"approved","source":source,
            "originalGrantSha256":retry.original_grant_sha256,"failedGateId":retry.failed_gate_id,"patchSha256":self.product_patch.sha256})
            || git(project, &["cat-file", "-t", &source.prior_commit])? != b"commit\n"
            || git(project, &["cat-file", "-t", &source.tree])? != b"tree\n"
            || git(project, &["show", "-s", "--format=%T", &source.prior_commit])?
                == format!("{}\n", source.tree).as_bytes()
            || base == source.tree
            || (retry.is_followup()
                && (git(project, &["cat-file", "-t", &source.commit])? != b"commit\n"
                    || git(project, &["show", "-s", "--format=%T", &source.commit])?
                        != format!("{}\n", source.tree).as_bytes()))
        {
            return Err(bad());
        }
        let paths = git(
            project,
            &[
                "diff",
                "--no-ext-diff",
                "--no-renames",
                "--name-only",
                "-z",
                base,
                &source.tree,
                "--",
            ],
        )?;
        let changed = std::str::from_utf8(&paths)
            .map_err(|_| bad())?
            .split_terminator('\0')
            .collect::<Vec<_>>();
        if changed.is_empty()
            || changed.len() > 3
            || changed
                .iter()
                .any(|p| !relative(p) || !p.starts_with("src/") || !p.ends_with(".rs"))
        {
            return Err(bad());
        }
        let bytes = read_pinned(project, &self.product_patch.path, &self.product_patch.sha256)?;
        let actual = git(
            project,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--abbrev=8",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                base,
                &source.tree,
                "--",
            ],
        )?;
        if bytes != actual {
            return Err(bad());
        }
        let mut inventories = grant
            .input_digests
            .iter()
            .filter(|(_, digest)| *digest == &source.before_sha256);
        let (old_inventory, _) = inventories.next().ok_or_else(bad)?;
        if inventories.next().is_some() {
            return Err(bad());
        }
        let inventory = super::super::super::read_source_repair_inventory;
        let mut projected = inventory(root, old_inventory, &source.before_sha256)?;
        if projected["kind"] != "uar.graph06-source-file-inventory/v1"
            || projected["runtimeStarts"] != 0
            || !projected["links"].is_object()
        {
            return Err(bad());
        }
        for name in changed {
            for object in [base, source.tree.as_str()] {
                if !git(project, &["ls-tree", object, "--", name])?.starts_with(b"100644 blob ") {
                    return Err(bad());
                }
            }
            let new = git(project, &["cat-file", "blob", &format!("{}:{name}", source.tree)])?;
            let old = git(
                project,
                &["cat-file", "blob", &format!("{base}:{name}")],
            )?;
            if projected["regular"][name] != json!({"sha256":format!("{:x}",Sha256::digest(old)),"execBits":0}) {
                return Err(bad());
            }
            projected["regular"][name]["sha256"] = json!(format!("{:x}", Sha256::digest(&new)));
            verify_artifact(root, &format!("stage/{name}"), &format!("{:x}", Sha256::digest(&new)))?;
        }
        if inventory(root, &self.source_inventory.path, &source.after_sha256)? != projected {
            return Err(bad());
        }
        let config = json_file(root, &self.config)?;
        if config["source"] != json!(source)
            || config["gitCommit"] != source.commit
            || config["gitTree"] != source.tree
            || config["candidateSourceSha256"] != source.after_sha256
        {
            return Err(bad());
        }
        let commands = config["build"]["commands"].as_array().ok_or_else(bad)?;
        for (venue, id) in [("linux", "build-server-full"), ("macos", "macos-build-server-full")] {
            let mut matching = commands.iter().filter(|row| row["id"] == id);
            if matching.next().is_none_or(|c| c["argv"] != json!(self.recipes[venue])) || matching.next().is_some() {
                return Err(bad());
            }
        }
        Ok(())
    }

    fn result(
        &self,
        build: &FocusedGrant,
        prior: &FocusedGrant,
        s: &StreamRepair,
        window: super::super::super::native_build::GateWindow,
    ) -> Result<BTreeMap<String, String>> {
        let root = Path::new(&build.prepared_root);
        let completed = window.file_time(&open_artifact(root, &s.build_evidence.path)?)?;
        let result = json_file(root, &s.build_evidence)?;
        let bad = || refused("the terminal native build evidence or its exact output is missing or inconsistent");
        if result["kind"] != "kbd.stream-build-result/v1"
            || result["source"] != json!(self.source)
            || result["gateId"] != s.build_gate_id
            || result["grantSha256"] != s.build_grant_sha256
        {
            return Err(bad());
        }
        let builds = result["builds"].as_array().filter(|b| b.len() == 2).ok_or_else(bad)?;
        let mut outputs = BTreeMap::new();
        let mut used = BTreeSet::new();
        for (venue, row) in VENUES.iter().zip(builds) {
            let receipt: Anchor = serde_json::from_value(row["receipt"].clone())?;
            let log: Anchor = serde_json::from_value(row["log"].clone())?;
            if row["venue"].as_str() != Some(*venue)
                || !anchor_ok(&receipt)
                || !anchor_ok(&log)
                || !used.insert(receipt.path.clone())
                || !used.insert(log.path.clone())
            {
                return Err(bad());
            }
            if window.file_time(&open_artifact(root, &receipt.path)?)? > completed
                || window.file_time(&open_artifact(root, &log.path)?)? > completed
            {
                return Err(bad());
            }
            let evidence = json_file(root, &receipt)?;
            let obs = &evidence["observation"];
            let path = obs["artifactPath"].as_str().filter(|p| relative(p)).ok_or_else(bad)?;
            let digest = obs["artifactSha256"]
                .as_str()
                .filter(|d| is_digest(d))
                .ok_or_else(bad)?;
            let log_path = obs["logPath"].as_str().filter(|p| relative(p)).ok_or_else(bad)?;
            let artifact = format!("stage/{path}");
            let command = if *venue == "linux" {
                "build-server-full"
            } else {
                "macos-build-server-full"
            };
            let base = "target/runtime-harness-gap-closure/b4-build";
            let prefix = format!("{base}/receipts/graph-build-{venue}-{command}");
            if obs["physicalStart"] != format!("{venue}/{command}")
                || log_path != format!("{prefix}.log")
                || receipt.path != format!("stage/{prefix}.json")
                || path != format!("{base}/{venue}/server-full/debug/universal-agent-runtime")
            {
                return Err(bad());
            }
            if evidence["kind"] != "uar.b4-native-build-observation/v1"
                || evidence["lineage"]["venue"].as_str() != Some(*venue)
                || evidence["lineage"]["contractDigest"] != build.contract_digest
                || evidence["lineage"]["candidateSourceSha256"] != self.source.after_sha256
                || obs["argv"] != json!(self.recipes[*venue])
                || obs["cwd"] != "."
                || obs["exitCode"] != 0
                || obs.get("signal") != Some(&Value::Null)
                || obs["childSettled"] != true
                || log.path != format!("stage/{log_path}")
                || obs["logSha256"] != log.sha256
                || !used.insert(artifact.clone())
                || build.input_digests.contains_key(&artifact)
                || build.input_digests.contains_key(&log.path)
                || build.input_digests.contains_key(&receipt.path)
            {
                return Err(bad());
            }
            let mut binary = open_artifact(root, &artifact)?;
            let old_binary = format!("artifacts/{venue}/uar");
            let mut previous = open_artifact(Path::new(&prior.prepared_root), &old_binary)?;
            if native_target(&mut previous)? != native_target(&mut binary)? || window.file_time(&binary)? > completed {
                return Err(bad());
            }
            let mut hash = Sha256::new();
            if binary.metadata()?.permissions().mode() & 0o111 == 0
                || std::io::copy(&mut binary, &mut hash)? == 0
                || format!("{:x}", hash.finalize()) != digest
            {
                return Err(bad());
            }
            // A successful compiler is allowed to emit no text.
            let mut log_hash = Sha256::new();
            std::io::copy(&mut open_artifact(root, &log.path)?, &mut log_hash)?;
            if format!("{:x}", log_hash.finalize()) != log.sha256 {
                return Err(bad());
            }
            outputs.insert((*venue).to_owned(), digest.to_owned());
        }
        Ok(outputs)
    }
}

impl Retry {
    pub(in super::super) fn verify_stream_artifacts(
        &self,
        project: &Path,
        state: &RuntimeState,
        prior: &FocusedGrant,
        exit: Option<i32>,
    ) -> Result<()> {
        let bad = || refused("expected one spent physical stream failure and an unexercised control");
        let failure = self.verify_failed_attempt(project, exit, prior)?;
        let observation = self.verify_observation(project, &self.observation.as_ref().ok_or_else(bad)?.sha256)?;
        let guard = failure
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|g| g["kind"] == "uar.b4-guarded-command/v1")
            .collect::<Vec<_>>();
        let [guard] = guard.as_slice() else {
            return Err(bad());
        };
        let step = &prior.steps[0];
        let selection = step.env.get("UAR_B4_SELECTION_ID").unwrap_or(&step.command_ref);
        let failed = match &self.failure_line {
            Some(line) => failure.lines().filter(|l| l == line).count() == 1,
            None => {
                failure
                    .lines()
                    .any(|l| l == "B4 native graph worker failed: The candidate did not admit the independent event stream")
                    && failure.lines().any(|l| l == "403 !== 200")
            }
        };
        if !failed
            || guard["cucumberStarts"] != 1
            || guard["commandId"] != *selection
            || guard["focusGrantId"] != self.original_grant_sha256
            || guard["contractDigest"] != prior.contract_digest
            || guard["disposition"] != "UNRECONCILED_CHILD"
        {
            return Err(bad());
        }
        let carried = observation["sourceDigests"].as_object().ok_or_else(bad)?;
        let (dir, _) = self.predecessor_attempt.path.rsplit_once('/').ok_or_else(bad)?;
        let guard_path = format!("{dir}/case-guard.json");
        let g_hash = carried.get(&guard_path).and_then(Value::as_str).ok_or_else(bad)?;
        let stored: Value = serde_json::from_slice(&read_pinned(project, &guard_path, g_hash)?)?;
        if stored != *guard {
            return Err(bad());
        }
        let fixture_name = step.env.get(&self.fixture_env).ok_or_else(bad)?;
        let old_fixture = grant_json(prior, fixture_name)?;
        let target = Path::new(&self.corrected_grant.prepared_root);
        if let Some(b) = &self.stream_build {
            if old_fixture["candidateSourceSha256"] != b.source.before_sha256
                || guard["candidateSourceSha256"] != b.source.before_sha256
            {
                return Err(bad());
            }
            b.verify_source(self, project, &self.corrected_grant, &self.source_base(state, &b.source)?)?;
            if fs::symlink_metadata(target.join(&b.result_path)).is_ok() {
                return Err(refused("fresh prerequisite already has its result"));
            }
            return Ok(());
        }
        let s = self.stream_repair.as_ref().ok_or_else(bad)?;
        let (record, build) = self.build_grant(state, s)?;
        build.verify_source(self, project, &record.manifest, &self.source_base(state, &build.source)?)?;
        let scope = format!("integration:focused:{}:0", s.build_grant_sha256);
        let receipt = state.latest_gate_receipts.get(&scope).ok_or_else(bad)?;
        let window = super::super::super::native_build::GateWindow::started_at(
            receipt,
            record.prerequisite_started_at.ok_or_else(bad)?,
        )?;
        let outputs = build.result(&record.manifest, prior, s, window)?;
        self.verify_final_setup(project, prior, s, fixture_name, old_fixture, &outputs, selection)?;
        let reader = self.reader.as_ref().ok_or_else(bad)?;
        super::super::source::verify_reader_bytes(reader, Path::new(&prior.prepared_root), target)?;
        super::super::source::verify_running_reader(reader)
    }

    fn verify_final_setup(
        &self,
        project: &Path,
        prior: &FocusedGrant,
        s: &StreamRepair,
        fixture: &str,
        mut old_fixture: Value,
        outputs: &BTreeMap<String, String>,
        selection: &str,
    ) -> Result<()> {
        let bad = || refused("the prepared packet must retain the exact original assertions, proxies and fixtures");
        let old = Path::new(&prior.prepared_root);
        let new = Path::new(&self.corrected_grant.prepared_root);
        let digest = self.observation.as_ref().ok_or_else(bad)?;
        let review = json_file(project, &s.review)?;
        if review
            != json!({"kind":"kbd.stream-fixture-review/v1","originalGrantSha256":self.original_grant_sha256,
            "failedGateId":self.failed_gate_id,"observationSha256":digest.sha256,"patchSha256":s.patch.sha256,"outcome":"approved"})
        {
            return Err(bad());
        }
        // A first repair may only make the fixed diagnostic change to its pair.
        // A follow-up applies its separately reviewed patch to each listed edit.
        let edits: Vec<(&str, &Edit)> = match (&s.cases, &s.store, &s.edits) {
            (Some(cases), Some(store), None) => vec![("cases", cases), ("store", store)],
            (None, None, Some(listed)) => listed.iter().map(|e| ("", e)).collect(),
            _ => return Err(bad()),
        };
        let mut names = edits.iter().map(|(_, e)| e.path.as_str()).collect::<Vec<_>>();
        names.sort_unstable();
        let raw = read_pinned(project, &s.patch.path, &s.patch.sha256)?;
        let reviewed = ReviewedPatch::parse(std::str::from_utf8(&raw).map_err(|_| bad())?, names.into_iter())?;
        if s.edits.is_some() && reviewed.removes_any(super::followup::removes_check) {
            return Err(bad());
        }
        let rule = if s.edits.is_none() {
            Some(ReviewedPatch::parse(include_str!("diagnostics.patch"), ["cases", "store"].into_iter())?)
        } else {
            None
        };
        for (role, edit) in edits {
            let before = read_pinned(old, &edit.path, &edit.before_sha256)?;
            let after = read_pinned(new, &edit.path, &edit.after_sha256)?;
            reviewed.verify_preimage(&edit.path, &after, &edit.before_sha256)?;
            if let Some(rule) = &rule {
                rule.verify_at_anchors(role, &before, &after)?;
            }
        }
        let grant = &self.corrected_grant;
        let mut plan = grant_json(prior, &s.plan_path)?;
        if plan["candidateSourceSha256"] != s.source.before_sha256
            || old_fixture["candidateSourceSha256"] != s.source.before_sha256
            || old_fixture["contractDigest"] != prior.contract_digest
            || plan["contractDigest"] != prior.contract_digest
        {
            return Err(bad());
        }
        plan["candidateSourceSha256"] = json!(s.source.after_sha256);
        old_fixture["candidateSourceSha256"] = json!(s.source.after_sha256);
        for venue in VENUES {
            let path = format!("artifacts/{venue}/uar");
            let before = prior.input_digests.get(&path).ok_or_else(bad)?;
            let after = outputs.get(venue).ok_or_else(bad)?;
            let pin = json!({"path":path,"sha256":before});
            if &old_fixture["commands"][selection]["variants"][0]["inputs"][venue] != &pin
                || &old_fixture["knowledge"]["venues"][venue]["runtime"] != &pin
                || grant.input_digests.get(&path) != Some(after)
            {
                return Err(bad());
            }
            old_fixture["commands"][selection]["variants"][0]["inputs"][venue]["sha256"] = json!(after);
            old_fixture["knowledge"]["venues"][venue]["runtime"]["sha256"] = json!(after);
        }
        if grant_json(grant, &s.plan_path)? != plan || grant_json(grant, fixture)? != old_fixture {
            return Err(bad());
        }
        Ok(())
    }
}
