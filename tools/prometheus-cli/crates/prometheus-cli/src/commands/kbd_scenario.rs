//! Journal-backed scenario queries and mutations. The runtime owns every
//! admission decision, including semantic replay under the writer lock.
use super::super::submit_at_revision;
use super::{
    checked_id, close_consumer, phase_closure, sha256_hex, ControlClient, PhaseClosureAction,
    EXIT_REFUSED,
};
use anyhow::{bail, ensure, Context, Result};
use kbd_runtime::{
    scenario_admission, ActorKind, CommandKind, CommandResult, PhaseDisposition, Runtime,
    RuntimeError, RuntimeState,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

/// Limit encoded JSON (including whitespace and signature) before deserialization.
fn read_observation_file(file: &Path) -> Result<Vec<u8>> {
    let maximum = 2 * kbd_runtime::scenario_observation::MAX_OBSERVATION_BYTES;
    let mut bytes = Vec::new();
    File::open(file)
        .with_context(|| format!("open {}", file.display()))?
        .take((maximum + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= maximum,
        "observation file exceeds {maximum} bytes"
    );
    Ok(bytes)
}

fn opted_in(state: &RuntimeState, phase: &str) -> bool {
    state
        .phase_closure
        .phases
        .get(phase)
        .and_then(|record| record.binding.as_ref())
        .and_then(|binding| binding.scenario_admission.as_ref())
        .is_some()
}

pub(super) fn handles(state: &RuntimeState, action: &PhaseClosureAction) -> bool {
    match action {
        PhaseClosureAction::Admit { .. }
        | PhaseClosureAction::Readiness { .. }
        | PhaseClosureAction::Attest { .. } => true,
        PhaseClosureAction::Close {
            phase_id,
            disposition,
            expected_revision,
            budgets,
            ..
        } => {
            expected_revision.is_some()
                || !budgets.is_empty()
                || (*disposition == PhaseDisposition::Pass && opted_in(state, phase_id))
        }
        _ => false,
    }
}

fn readiness_value(root: &Path, state: &RuntimeState, phase: &str) -> Result<Value> {
    ensure!(state.phases.contains_key(phase), "unknown phase {phase}");
    if !opted_in(state, phase) {
        return Ok(json!({"mode":"legacy","phaseId":phase,"revision":state.revision}));
    }
    let mut view = serde_json::to_value(scenario_admission::readiness(state, phase, root)?)?;
    view["mode"] = json!("scenario-admission");
    Ok(view)
}

fn budget_values(entries: &[String]) -> Result<BTreeMap<String, u64>> {
    let mut values = BTreeMap::new();
    for entry in entries {
        let (key, value) = entry
            .split_once('=')
            .context("--budget requires KEY=VALUE")?;
        ensure!(!key.is_empty(), "empty budget dimension");
        let value = value
            .parse::<u64>()
            .context("--budget requires an unsigned integer")?;
        ensure!(
            values.insert(key.to_owned(), value).is_none(),
            "duplicate budget {key}"
        );
    }
    Ok(values)
}

pub(super) async fn execute(
    runtime: &Runtime,
    client: &ControlClient,
    state: &RuntimeState,
    action: PhaseClosureAction,
) -> Result<()> {
    let root = runtime.project_root();
    let (phase, revision, actor, explicit_id, command) = match action {
        PhaseClosureAction::Readiness {
            phase_id,
            json: pretty,
        } => {
            let view = readiness_value(root, state, &phase_id)?;
            if pretty {
                println!("{}", serde_json::to_string_pretty(&view)?);
            } else {
                println!("{}", serde_json::to_string(&view)?);
            }
            return Ok(());
        }
        PhaseClosureAction::Attest {
            phase_id,
            scenario,
            receipt,
            observation_file,
        } => {
            use kbd_runtime::scenario_observation::{reviewer_message, ReviewerJudgment};
            let observed = read_observation_file(&observation_file)?;
            let observation =
                serde_json::from_slice(&observed).context("parse reviewer observation")?;
            let statement = scenario_admission::reviewer_statement(
                state,
                &phase_id,
                &scenario,
                &receipt,
                observation,
            )?;
            let signer = runtime.device_signer()?;
            ensure!(
                signer.key_id() == statement.reviewer_key_id,
                "current device is not the designated reviewer {}",
                statement.reviewer_key_id
            );
            let message = reviewer_message(&statement).map_err(anyhow::Error::msg)?;
            let judgment = ReviewerJudgment {
                statement,
                signature: signer.sign_base64(&message),
            };
            println!("{}", serde_json::to_string_pretty(&judgment)?);
            return Ok(());
        }
        PhaseClosureAction::Admit {
            phase_id,
            scenario,
            receipt,
            expected_revision,
            reviewer_judgment,
        } => {
            let judgment = reviewer_judgment
                .map(|file| -> Result<_> {
                    let data = read_observation_file(&file)?;
                    Ok(serde_json::from_slice(&data).context("parse signed reviewer judgment")?)
                })
                .transpose()?;
            let command = CommandKind::ScenarioAdmit {
                phase_id: phase_id.clone(),
                scenario_id: scenario,
                receipt_id: receipt,
                judgment,
            };
            (
                phase_id,
                expected_revision,
                ActorKind::Harness,
                None,
                command,
            )
        }
        PhaseClosureAction::Close {
            command_id,
            phase_id,
            disposition,
            expected_revision,
            evidence_file,
            manifest,
            signature,
            reason_code,
            budgets,
        } => {
            ensure!(
                disposition == PhaseDisposition::Pass
                    && evidence_file.is_none()
                    && manifest.is_none()
                    && signature.is_none()
                    && reason_code.is_none(),
                "journal-backed PASS close takes its scenario evidence from native admission"
            );
            let revision =
                expected_revision.context("journal-backed close requires --expected-revision")?;
            let command = CommandKind::ScenarioClose {
                phase_id: phase_id.clone(),
                budget_consumption: budget_values(&budgets)?,
            };
            (phase_id, revision, ActorKind::Operator, command_id, command)
        }
        _ => bail!("unexpected scenario action"),
    };
    ensure!(
        opted_in(state, &phase),
        "phase {phase} has no adopted scenario admission contract"
    );
    // Include the signed payload and observed revision in the transport identity.
    // Failed or ambiguous writes can be looked up by this exact command ID.
    let identity = serde_json::to_vec(&(&state.project_id, &state.run_id, revision, &command))?;
    let command_id = checked_id(explicit_id, format!("scenario:{}", sha256_hex(&identity)))?;
    let closing = matches!(command, CommandKind::ScenarioClose { .. });
    let submission = submit_at_revision(client, state, command_id, command, actor, revision).await;
    let result: CommandResult = match submission {
        Ok(value) => serde_json::from_value(value).context("decode scenario command result")?,
        Err(error) => report_refusal(root, client, &phase, &error).await,
    };
    let mut view = readiness_value(root, &result.state, &phase)?;
    view["commandId"] = json!(result.command_id);
    view["committedRevision"] = json!(result.committed_revision);
    view["duplicate"] = json!(result.duplicate);
    if closing {
        let disposition = phase_closure::disposition_view(&result.state, &phase)?;
        if let Some(record) = disposition.closure {
            view["disposition"] = json!(disposition.disposition);
            view["closureKey"] = json!(record.closure.closure_key);
            close_consumer::notify(root, &state.project_id, &phase, &record.closure.closure_key)
                .await;
        }
    }
    println!("{}", serde_json::to_string_pretty(&view)?);
    Ok(())
}

async fn report_refusal(
    root: &Path,
    client: &ControlClient,
    phase: &str,
    error: &anyhow::Error,
) -> ! {
    let conflict = error
        .chain()
        .find_map(|cause| match cause.downcast_ref::<RuntimeError>() {
            Some(RuntimeError::ScenarioConflict { readiness, reason }) => {
                Some((reason.as_str(), json!(readiness)))
            }
            _ => None,
        });
    let (reason, readiness) = match conflict {
        Some((reason, mut view)) => {
            view["mode"] = json!("scenario-admission");
            (reason, view)
        }
        None => {
            // A receiver may have committed. Surface status lookup failure explicitly
            // and leave the mutation unconfirmed. Never retry an ambiguous operation.
            let latest = client
                .status()
                .await
                .map_err(|err| err.into_error())
                .and_then(|latest| readiness_value(root, &latest.value, phase));
            let view = latest.unwrap_or_else(|err| {
                eprintln!("could not reconcile admission with current readiness: {err:#}");
                Value::Null
            });
            let reason = error
                .chain()
                .find_map(|cause| match cause.downcast_ref::<RuntimeError>()? {
                    RuntimeError::InvalidState(detail)
                        if !detail.is_empty()
                            && detail.bytes().all(|byte| {
                                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                            }) =>
                    {
                        Some(detail.as_str())
                    }
                    RuntimeError::ScopeAuthority(_) => Some("scope-authority-refused"),
                    RuntimeError::RevisionConflict { .. }
                    | RuntimeError::FrontierConflict { .. } => Some("stale-revision"),
                    _ => None,
                })
                .unwrap_or("submission_refused_or_unconfirmed");
            (reason, view)
        }
    };
    println!(
        "{}",
        json!({
            "refused": true, "phaseId": phase, "exitCode": EXIT_REFUSED,
            "error": format!("{error:#}"), "reasonCode": reason, "readiness": readiness,
        })
    );
    std::process::exit(EXIT_REFUSED)
}
