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

pub enum ValidationAction {
    Inspect,
    Freeze {
        membership_sha256: String,
        reason: String,
    },
    AuthorizeFocus {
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
    let state = state_or_replay(client, runtime).await?;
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
        ValidationAction::AuthorizeFocus {
            authorization,
            signature,
        } => {
            let (_, snapshot) = bound_snapshot(root, &state)?;
            let authority = phase::read_authority(&authorization, &signature)?;
            let digest = format!("{:x}", Sha256::digest(authority.manifest_raw.as_bytes()));
            let authorized = client
                .submit_fresh(
                    &state,
                    current_actor(ActorKind::Operator),
                    CommandKind::AuthorizeFocusedValidation {
                        authority,
                        snapshot,
                    },
                )
                .await?;
            json!({"revision": authorized.revision, "grantSha256": digest,
                "grant": authorized.focused_validation_grants.get(&digest)})
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

pub(super) struct PreparedGate {
    manifest: FocusedGrant,
    step: FocusedStep,
}

pub(super) fn focused_gate(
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
