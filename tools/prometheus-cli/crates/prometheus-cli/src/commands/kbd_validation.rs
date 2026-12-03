//! Native validation mode and focused gate host checks.
use super::{current_actor, phase, state_or_replay, ControlClient};
use anyhow::{anyhow, ensure, Context, Result};
use kbd_runtime::{
    focused_validation::{parse_scope, validate_current, FocusedGrant, FocusedStep},
    validation_freeze::{
        frozen_repair_command, membership_sha256, requires_repair, FrozenRepairProof,
    },
    ActorKind, CommandKind, FocusedChildDisposition, GateKind, Runtime, RuntimeState,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus},
};

#[path = "kbd_validation_projection.rs"]
mod projection;

pub enum ValidationAction {
    Inspect,
    InspectFocus {
        phase: String,
        scenario: String,
        prepared_root: PathBuf,
        position: u32,
    },
    Freeze {
        membership_sha256: String,
        reason: String,
    },
    AuthorizeFocus {
        authorization: PathBuf,
        signature: PathBuf,
    },
    RecoverFocus {
        authorization: PathBuf,
        signature: PathBuf,
    },
}

pub(super) async fn execute(
    root: &Path,
    runtime: &Runtime,
    client: &ControlClient,
    action: ValidationAction,
) -> Result<()> {
    let state = if matches!(&action, ValidationAction::InspectFocus { .. }) {
        // Verify the canonical signed event history for both local and Companion reads.
        // A folded status response alone cannot establish the selected grant's authority.
        client.read_history().await?.value.state
    } else {
        state_or_replay(client, runtime).await?
    };
    let result = match action {
        ValidationAction::Inspect => json!({
            "projectId": state.project_id,
            "runId": state.run_id,
            "revision": state.revision,
            "planRevision": state.plan_revision,
            "activePath": state.active_path,
            "membershipSha256": membership_sha256(&state)?,
            "validationFreeze": state.validation_freeze,
            "focusedGrants": state.focused_validation_grants,
            "latestGateReceipts": state.latest_gate_receipts,
            "activeGates": state.active_gates,
        }),
        ValidationAction::InspectFocus { phase, scenario, prepared_root, position } => {
            return projection::print(&state, &phase, &scenario, &prepared_root, position);
        }
        ValidationAction::Freeze {
            membership_sha256,
            reason,
        } => {
            let frozen = client
                .submit_fresh(
                    &state,
                    current_actor(ActorKind::Operator),
                    CommandKind::FreezeValidation {
                        membership_sha256,
                        reason,
                    },
                )
                .await?;
            json!({"revision": frozen.revision, "validationFreeze": frozen.validation_freeze})
        }
        ValidationAction::AuthorizeFocus { authorization, signature } => {
            authorize_focus(root, client, &state, authorization, signature, false).await?
        }
        ValidationAction::RecoverFocus { authorization, signature } => {
            authorize_focus(root, client, &state, authorization, signature, true).await?
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

async fn authorize_focus(
    root: &Path,
    client: &ControlClient,
    state: &RuntimeState,
    authorization: PathBuf,
    signature: PathBuf,
    recovery: bool,
) -> Result<serde_json::Value> {
    let (_, snapshot) = bound_snapshot(root, state)?;
    let authority = phase::read_authority(&authorization, &signature)?;
    let digest = format!("{:x}", Sha256::digest(authority.manifest_raw.as_bytes()));
    let command = if recovery {
        CommandKind::RecoverFocusedValidation { authority, snapshot }
    } else {
        CommandKind::AuthorizeFocusedValidation { authority, snapshot }
    };
    let authorized = client.submit_fresh(state, current_actor(ActorKind::Operator), command).await?;
    let grant = authorized.focused_validation_grants.get(&digest)
        .context("committed state omitted the signed focused grant")?;
    Ok(json!({"revision": authorized.revision, "grantSha256": digest, "grant": grant}))
}

pub(super) struct PreparedGate {
    manifest: FocusedGrant,
    step: FocusedStep,
}

pub(super) fn focused_gate(
    project: &Path,
    state: &RuntimeState,
    scope: &str,
    kind: GateKind,
    argv: &[String],
) -> Result<Option<PreparedGate>> {
    let Some((id, position)) = parse_scope(scope)? else {
        return Ok(None);
    };
    ensure!(
        kind == GateKind::Integration,
        "focused grants are integration gates"
    );
    let grant = state
        .focused_validation_grants
        .get(id)
        .context("focused grant is not authorized")?;
    let step = grant
        .manifest
        .steps
        .get(position as usize)
        .context("focused step is not authorized")?;
    ensure!(
        argv == step.argv,
        "argv differs from the signed focused step"
    );
    kbd_runtime::focused_recovery::verify_requalification_start(project, state, grant, position)?;
    let gate = PreparedGate {
        manifest: grant.manifest.clone(),
        step: step.clone(),
    };
    gate.verify_before_start()?;
    Ok(Some(gate))
}

pub(super) fn require_live_grant(state: &RuntimeState, scope: &str) -> Result<()> {
    let (id, _) = parse_scope(scope)?.context("invalid focused scope")?;
    let record = state
        .focused_validation_grants
        .get(id)
        .context("focused grant is not admitted")?;
    validate_current(state, record)?;
    Ok(())
}

fn bound_snapshot(root: &Path, state: &RuntimeState) -> Result<(PathBuf, String)> {
    let phase_id = state
        .active_path
        .phase_id
        .as_ref()
        .context("no active phase")?;
    let binding = state
        .phase_closure
        .phases
        .get(phase_id)
        .and_then(|phase| phase.binding.as_ref())
        .context("active phase has no bound contract")?;
    let root = root.canonicalize()?;
    let contract = root.join(&binding.contract_path);
    let snapshot_path = contract
        .parent()
        .context("bound contract has no parent directory")?
        .join("adopted")
        .join(format!("{}.json", binding.contract_digest))
        .canonicalize()?;
    ensure!(
        snapshot_path.starts_with(&root),
        "bound snapshot escapes the project"
    );
    let snapshot = fs::read_to_string(&snapshot_path)
        .with_context(|| format!("read bound snapshot {}", snapshot_path.display()))?;
    Ok((root, snapshot))
}

/// Reject a changed invocation before reserving a gate or spawning a child.
pub(super) fn prepare_frozen_repair(
    root: &Path,
    state: &RuntimeState,
    scope: &str,
    argv: &[String],
) -> Result<Option<FrozenRepairProof>> {
    if !requires_repair(state, scope) {
        return Ok(None);
    }

    let (root, snapshot) = bound_snapshot(root, state)?;
    let expected = frozen_repair_command(state, scope, &snapshot)?;
    ensure!(
        argv == expected.argv.as_slice(),
        "frozen repair argv differs from the signed command"
    );
    let declared = root.join(&expected.cwd);
    let cwd = declared
        .canonicalize()
        .with_context(|| format!("resolve signed frozen repair cwd {}", declared.display()))?;
    ensure!(
        cwd == declared && cwd.is_dir() && std::env::current_dir()?.canonicalize()? == cwd,
        "frozen repair working directory differs from the signed command"
    );
    let working_directory = cwd
        .to_str()
        .context("frozen repair working directory is not UTF-8")?;
    Ok(Some(FrozenRepairProof {
        snapshot,
        working_directory: working_directory.to_owned(),
    }))
}

impl PreparedGate {
    pub(super) fn executable(&self) -> &Path {
        Path::new(&self.step.executable_path)
    }

    pub(super) fn root(&self) -> &str {
        &self.manifest.prepared_root
    }

    fn cwd(&self) -> PathBuf {
        Path::new(self.root()).join(&self.step.cwd)
    }

    pub(super) fn verify_before_start(&self) -> Result<()> {
        self.verify(true)
    }

    pub(super) fn verify_settlement(&self) -> Result<()> {
        self.verify(false)
    }

    fn verify(&self, before_start: bool) -> Result<()> {
        let root = Path::new(self.root());
        ensure!(
            root.is_absolute() && root.canonicalize()? == root && root.is_dir(),
            "focused prepared root must be a canonical directory"
        );
        require_private_root(root)?;
        let cwd = self.cwd();
        let canonical_cwd = cwd.canonicalize()?;
        ensure!(
            canonical_cwd == cwd && canonical_cwd.starts_with(root) && canonical_cwd.is_dir(),
            "focused working directory escapes the prepared root"
        );
        for (relative, digest) in &self.manifest.input_digests {
            let relative = Path::new(relative);
            ensure!(
                relative
                    .components()
                    .all(|component| matches!(component, Component::Normal(_))),
                "invalid focused input path {}",
                relative.display()
            );
            verify_file(&root.join(relative), digest)?;
        }
        verify_file(self.executable(), &self.step.executable_sha256)?;
        for flag in self
            .step
            .argv
            .windows(2)
            .filter(|flag| flag[0] == "--format")
        {
            let Some((kind, relative)) = flag[1].split_once(':') else {
                continue;
            };
            if !matches!(kind, "json" | "message") {
                continue;
            }
            let report = canonical_cwd.join(relative);
            let parent = report
                .parent()
                .context("focused report needs a parent directory")?;
            ensure!(
                report.starts_with(root) && parent.canonicalize()? == parent && parent.is_dir(),
                "focused report parent must be confined and canonical"
            );
            match fs::symlink_metadata(&report) {
                Ok(metadata) => ensure!(
                    !before_start && metadata.is_file(),
                    "focused report has a preexisting or unsafe destination"
                ),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    pub(super) fn command(&self) -> Command {
        let mut command = Command::new(self.executable());
        command
            .args(&self.step.argv[1..])
            .current_dir(self.cwd())
            .env_clear()
            .envs(&self.step.env);
        command
    }
}

#[cfg(unix)]
fn require_private_root(root: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    ensure!(
        root.metadata()?.permissions().mode() & 0o077 == 0,
        "focused prepared root must be private"
    );
    Ok(())
}

#[cfg(not(unix))]
fn require_private_root(_root: &Path) -> Result<()> {
    Err(anyhow!(
        "focused gate requires a host that can verify a private prepared root"
    ))
}

fn verify_file(path: &Path, expected: &str) -> Result<()> {
    ensure!(
        path.is_absolute() && path.canonicalize()? == path && path.is_file(),
        "focused input is not a canonical regular file: {}",
        path.display()
    );
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        hash.update(&buffer[..length]);
    }
    ensure!(
        format!("{:x}", hash.finalize()) == expected,
        "focused input digest changed: {}",
        path.display()
    );
    Ok(())
}

/// Native command status from the worker that reserved the gate.
pub(super) fn child_observation(
    gate_id: &str,
    status: Option<&ExitStatus>,
) -> FocusedChildDisposition {
    #[cfg(unix)]
    let signal = status.and_then(std::os::unix::process::ExitStatusExt::signal);
    #[cfg(not(unix))]
    let signal = None;
    let exit_code = status.and_then(ExitStatus::code);
    let outcome = if exit_code.is_some() {
        "exited"
    } else if signal.is_some() {
        "signalled"
    } else {
        "not-started"
    };
    FocusedChildDisposition {
        gate_id: gate_id.to_owned(),
        outcome: outcome.into(),
        exit_code,
        signal,
    }
}

/// The enrolled operator supplies their independent terminal child observation.
pub(super) fn observed_disposition(
    path: &Path,
    gate_id: &str,
) -> Result<(FocusedChildDisposition, String)> {
    let bytes = fs::read(path)
        .with_context(|| format!("read observed child disposition {}", path.display()))?;
    let observation: FocusedChildDisposition = serde_json::from_slice(&bytes)?;
    let terminal = match observation.outcome.as_str() {
        "exited" => {
            observation.exit_code.is_some_and(|code| code >= 0) && observation.signal.is_none()
        }
        "signalled" => {
            observation.exit_code.is_none() && observation.signal.is_some_and(|signal| signal > 0)
        }
        "not-started" => observation.exit_code.is_none() && observation.signal.is_none(),
        _ => false,
    };
    if observation.gate_id != gate_id || !terminal {
        return Err(anyhow!(
            "observation must name this gate and a terminal child disposition"
        ));
    }
    Ok((observation, format!("{:x}", Sha256::digest(bytes))))
}

use kbd_runtime::{
    scenario_admission::{policy, ScenarioPolicy},
    scenario_observation::{capture_uid, CheckerCapture, MAX_OBSERVATION_BYTES},
};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::Stdio;

pub(super) struct CapturePlan {
    requirement: ScenarioPolicy,
    command_ref: String,
    executable: PathBuf,
    cwd: PathBuf,
    root: PathBuf,
    expected_executable: String,
    env: BTreeMap<String, String>,
    signer_uid: u32,
    credential: PathBuf,
    prepared_files: BTreeMap<String, String>,
}

impl CapturePlan {
    /// Snapshot the exact execution material before and after the child. The
    /// pipe remains private to the signer, independent of the editable reports.
    fn capture(&self) -> Result<CheckerCapture> {
        protected_path(&self.credential, self.signer_uid, true)?;
        protected_path(&self.executable, self.signer_uid, false)?;
        protected_path(&self.cwd, self.signer_uid, false)?;
        let executable_sha256 = file_digest(&self.executable)?;
        ensure!(executable_sha256 == self.expected_executable, "checker executable changed");
        for (name, expected) in self.requirement.checker.runtime_inputs.iter().chain(&self.prepared_files) {
            let path = self.root.join(name);
            protected_path(&path, self.signer_uid, false)?;
            verify_file(&path, expected)?;
        }
        let mut dependency_digests = BTreeMap::new();
        for name in self.requirement.dependencies.iter().chain([&self.requirement.environment_path]) {
            let path = self.root.join(name);
            protected_path(&path, self.signer_uid, false)?;
            dependency_digests.insert(name.clone(), file_digest(&path)?);
        }
        Ok(CheckerCapture {
            checker_command_ref: self.command_ref.clone(),
            checker_version: self.requirement.checker.version.clone(),
            executable_sha256,
            dependency_digests,
            stdout: Vec::new(),
        })
    }

    pub(super) fn run(&self, argv: &[String]) -> Result<(ExitStatus, Result<CheckerCapture>)> {
        let before = self.capture().context("checker-provenance-unproven")?;
        let mut command = Command::new(&self.executable);
        command.args(&argv[1..]).current_dir(&self.cwd).env_clear().envs(&self.env);
        command.stdout(Stdio::piped());
        let mut child = command.spawn().context("launch adopted observation command")?;
        let output = if let Some(mut pipe) = child.stdout.take() {
            capture_stdout(&mut pipe)
        } else {
            Ok(Vec::new())
        };
        let status = child.wait().context("wait for adopted observation command")?;
        let captured = (|| -> Result<CheckerCapture> {
            let mut after = self.capture().context("checker-provenance-unproven")?;
            ensure!(before == after, "checker-provenance-unproven: candidate changed during execution");
            after.stdout = output?;
            Ok(after)
        })();
        Ok((status, captured))
    }
}

fn capture_stdout(pipe: &mut impl Read) -> Result<Vec<u8>> {
    let mut capture = Vec::new();
    let mut length: usize = 0;
    let mut buffer = [0; 8192];
    let mut stdout = std::io::stdout().lock();
    let mut output_error = None;
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        length = length.saturating_add(count);
        if length <= MAX_OBSERVATION_BYTES {
            capture.extend_from_slice(&buffer[..count]);
        }
        // Drain the child even if a display consumer disconnected.
        if output_error.is_none() {
            output_error = stdout.write_all(&buffer[..count]).err();
        }
    }
    if let Some(error) = output_error { return Err(error.into()); }
    ensure!(length <= MAX_OBSERVATION_BYTES, "checker observation exceeds the size limit");
    Ok(capture)
}

fn file_digest(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    ensure!(file.metadata()?.is_file(), "expected a regular file");
    let mut hasher = Sha256::new();
    let mut chunk = [0; 64 * 1024];
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 { break; }
        hasher.update(&chunk[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Reject writable ancestors as well as writable files. A sticky temporary
/// directory permits creating siblings but cannot replace a trusted child.
#[cfg(unix)]
fn protected_path(path: &Path, uid: u32, credential: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    ensure!(path.is_absolute() && path.canonicalize()? == path,
        "checker-provenance-unproven: expected a canonical path");
    for entry in path.ancestors() {
        let metadata = fs::symlink_metadata(entry)?;
        let mode = metadata.mode();
        ensure!(metadata.uid() == uid || metadata.uid() == 0,
            "checker-provenance-unproven: untrusted path owner at {}", entry.display());
        let sticky_parent = entry != path && metadata.is_dir() && mode & 0o1000 != 0;
        ensure!(mode & 0o022 == 0 || sticky_parent,
            "checker-provenance-unproven: writable path {}", entry.display());
        if entry == path && credential {
            ensure!(metadata.is_file() && metadata.uid() == uid && mode & 0o077 == 0,
                "checker-provenance-unproven: harness credential is shared");
        }
        // macOS extended ACLs may grant write or credential access outside
        // the POSIX mode. Unknown authority cannot substantiate independence.
        #[cfg(target_os = "macos")]
        {
            let acl = Command::new("/bin/ls").args(["-den"]).arg(entry)
                .env_clear().env("LC_ALL", "C").output()?;
            ensure!(acl.status.success()
                && acl.stdout.split(|b| *b == b'\n').skip(1).all(|line| line.is_empty()
                    || (line.windows(6).any(|token| token == b" deny ")
                        && !line.windows(7).any(|token| token == b" allow "))),
                "checker-provenance-unproven: extended access at {}", entry.display());
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn protected_path(_path: &Path, _uid: u32, _credential: bool) -> Result<()> {
    Err(anyhow!("checker-provenance-unproven: unsupported host isolation"))
}

pub(super) fn prepare_observation(
    root: &Path,
    runtime: &Runtime,
    state: &RuntimeState,
    scope: &str,
    argv: &[String],
    focused: Option<&PreparedGate>,
) -> Result<Option<CapturePlan>> {
    let Some(phase) = state.active_path.phase_id.as_deref() else { return Ok(None) };
    let (id, command_ref) = if let Some(gate) = focused {
        (gate.manifest.scenario_id.as_str(), gate.step.command_ref.as_str())
    } else if let Some(parts) = scope.strip_prefix("scenario:").and_then(|scope| scope.split_once(':')) {
        parts
    } else { return Ok(None) };
    let Some(requirement) = policy(state, phase, id) else { return Ok(None) };
    let checker = &requirement.checker;
    let is_checker = command_ref == checker.command_ref;
    if !is_checker && command_ref != requirement.control_command_ref { return Ok(None) }
    let signer_uid = capture_uid(checker.repair_uid).map_err(|e| anyhow!(e))?;
    let credential = std::env::var_os("PROMETHEUS_DEVICE_KEY_FILE").map(PathBuf::from)
        .context("checker-provenance-unproven: supply the isolated harness credential")?;
    protected_path(&credential, signer_uid, true)?;
    ensure!(runtime.local_device_identity()?.key_id == checker.harness_key_id,
        "checker-provenance-unproven: wrong enrolled harness identity");
    let (root, cwd, executable, env, prepared_files, grant_digest) = if let Some(gate) = focused {
        (PathBuf::from(gate.root()), gate.cwd(), gate.executable().to_owned(),
            gate.step.env.clone(), gate.manifest.input_digests.clone(), Some(gate.step.executable_sha256.clone()))
    } else {
        let (root, snapshot) = bound_snapshot(root, state)?;
        let binding = state.phase_closure.phases.get(phase).and_then(|p| p.binding.as_ref())
            .context("missing adopted scenario binding")?;
        ensure!(format!("{:x}", Sha256::digest(snapshot.as_bytes())) == binding.contract_digest,
            "checker-provenance-unproven: adopted contract bytes changed");
        let contract: serde_json::Value = serde_json::from_str(&snapshot)?;
        let mut commands = contract["boundaryPacket"]["commands"].as_array()
            .context("missing adopted commands")?.iter().filter(|row| row["id"].as_str()==Some(command_ref));
        let row = commands.next().context("adopted command is missing")?;
        ensure!(commands.next().is_none() && row["argv"] == serde_json::to_value(argv)?,
            "checker-provenance-unproven: argv differs from the unique adopted command");
        let cwd = root.join(row["cwd"].as_str().unwrap_or(".")).canonicalize()?;
        ensure!(cwd.starts_with(&root) && std::env::current_dir()?.canonicalize()? == cwd,
            "checker-provenance-unproven: wrong working directory");
        let executable = PathBuf::from(&argv[0]);
        ensure!(executable.is_absolute(), "checker-provenance-unproven: ordinary checker/control requires a pinned absolute executable");
        (root, cwd, executable, BTreeMap::new(), BTreeMap::new(), None)
    };
    let expected_executable = if is_checker {
        checker.executable_sha256.clone()
    } else if let Some(digest) = grant_digest {
        digest
    } else {
        // The adopted checker can also run the negative control. A different
        // control executable needs its own immutable digest in the trusted closure.
        if file_digest(&executable)? == checker.executable_sha256 {
            checker.executable_sha256.clone()
        } else {
            executable.strip_prefix(&root).ok().and_then(Path::to_str)
                .and_then(|name| checker.runtime_inputs.get(name)).cloned()
                .context("checker-provenance-unproven: control executable lacks an adopted runtime digest")?
        }
    };
    // Pin the interpreter explicitly. An executable script can select another
    // interpreter through its shebang or env, outside the approved digest.
    let mut magic = [0; 2];
    File::open(&executable)?.read_exact(&mut magic)?;
    ensure!(magic != *b"#!" && executable.file_name() != Some(std::ffi::OsStr::new("env")),
        "checker-provenance-unproven: invoke the pinned checker executable directly");
    for arg in argv.iter().skip(1) {
        let input = cwd.join(arg);
        if !input.is_file() { continue; }
        protected_path(&input, signer_uid, false)?;
        let relative = input.strip_prefix(&root).ok().and_then(Path::to_str);
        ensure!(relative.is_some_and(|name| requirement.checker.runtime_inputs.contains_key(name)),
            "checker-provenance-unproven: file argument lacks adopted checker runtime digest");
    }
    let plan = CapturePlan {requirement: requirement.clone(), command_ref: command_ref.into(),
        executable, cwd, root, expected_executable, env, signer_uid, credential, prepared_files};
    plan.capture().context("checker-provenance-unproven")?;
    Ok(Some(plan))
}
