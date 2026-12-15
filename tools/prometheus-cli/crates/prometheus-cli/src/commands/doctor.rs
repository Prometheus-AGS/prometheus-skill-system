use anyhow::{bail, Result};
use colored::Colorize;
use kbd_runtime::{rollout::RolloutTracker, Runtime};
use prometheus_agents::detect_installed_agents;
use prometheus_learn::memory::SurrealMemoryClient;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::cargo_paths;
use super::control_transport::ControlTransport;

mod discovery_budget;
mod release_binaries;
mod learning_queue;
mod plugin_source;
mod project_root;

use project_root::{resolve_project_root, ProjectRoot};

#[derive(Debug, Clone, Default)]
pub struct DoctorOptions {
    pub json: bool,
    pub check: Option<String>,
    pub exclude: Vec<String>,
    pub fix: bool,
    pub refresh: bool,
    pub dry_run: bool,
    pub yes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Green,
    Yellow,
    Red,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
    Skip,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairAction {
    pub id: String,
    pub description: String,
    pub safe: bool,
    pub reversible: bool,
    pub dry_run_only: bool,
    pub command_hint: Option<String>,
    pub reason_blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub id: String,
    pub group: String,
    pub label: String,
    pub severity: Severity,
    pub status: CheckStatus,
    pub summary: String,
    pub details: Vec<String>,
    pub optional: bool,
    pub actions: Vec<RepairAction>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorSummary {
    pub failed: usize,
    pub warned: usize,
    pub passed: usize,
    pub skipped: usize,
    pub exit_code: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub schema_version: u32,
    #[serde(rename = "contractVersion")]
    pub contract_version: &'static str,
    pub mode: String,
    pub selection: DoctorSelection,
    pub summary: DoctorSummary,
    pub checks: Vec<CheckResult>,
    pub repair_plan: Option<RepairPlan>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorSelection {
    pub check: Option<String>,
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairPlan {
    pub backup_dir: Option<String>,
    pub safe_actions: Vec<RepairAction>,
    pub manual_actions: Vec<RepairAction>,
    pub execution: ExecutionPlan,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExecutionPlan {
    pub requested: bool,
    pub dry_run: bool,
    pub approved: bool,
    pub applied_actions: usize,
    pub blocked_actions: usize,
    pub note: String,
}

pub async fn run(options: DoctorOptions) -> Result<()> {
    if crate::host::is_managed() {
        return crate::host::doctor(&options);
    }
    if (options.fix || options.refresh) && options.yes && !options.dry_run {
        let preflight_report = build_report(&options).await;
        let execution = execute_safe_actions(&options, &preflight_report)?;
        let final_report = build_report(&options).await;
        let manifest_path = write_refresh_manifest(&options, &execution, &final_report)?;

        if options.json {
            println!("{}", serde_json::to_string_pretty(&final_report)?);
        } else {
            println!(
                "{}",
                format!(
                    "Applied {} safe action(s); backup: {}; manifest: {}",
                    execution.applied_actions.len(),
                    execution.backup_dir.display(),
                    manifest_path.display()
                )
                .cyan()
            );
            render_human(&final_report, &options);
        }

        if !execution.failed_actions.is_empty() {
            bail!(
                "doctor execution failed for action(s): {}",
                execution.failed_actions.join(", ")
            );
        }
        if final_report.summary.exit_code != 0 {
            bail!("doctor detected failing required checks");
        }

        return Ok(());
    }

    let report = build_report(&options).await;
    let exit_code = report.summary.exit_code;

    if options.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        render_human(&report, &options);
    }

    if (options.fix || options.refresh)
        && !options.dry_run
        && !options.yes
        && report
            .repair_plan
            .as_ref()
            .is_some_and(|plan| !plan.safe_actions.is_empty())
    {
        bail!("confirmation required before mutating doctor actions can run");
    }

    if exit_code != 0 {
        bail!("doctor detected failing required checks");
    }

    Ok(())
}

async fn build_report(options: &DoctorOptions) -> DoctorReport {
    let mut checks = Vec::new();
    let skills_only = skills_only_generation();
    macro_rules! run_check {
        ($id:literal, $group:literal, $check:expr) => {
            if check_selected(options, $id, $group) {
                if let Some(generation) = skills_only.as_deref().filter(|_| full_profile_component($id)) {
                    checks.push(CheckResult {
                        id: $id.into(),
                        group: $group.into(),
                        label: $id.into(),
                        severity: Severity::Green,
                        status: CheckStatus::Skip,
                        summary: "Component is outside the installed skills profile".into(),
                        details: vec![format!("Installed skills profile for generation {generation} selected no services")],
                        optional: true,
                        actions: vec![],
                    });
                } else {
                    checks.push($check);
                }
            }
        };
    }

    run_check!(
        "services.plist-hardening",
        "services",
        check_plist_hardening()
    );
    run_check!("skills.directory", "skills", check_skills_directory());
    run_check!(
        "skills.installed-agents",
        "skills",
        check_installed_agents()
    );
    run_check!(
        "learning.surreal-memory",
        "learning",
        check_surreal_memory().await
    );
    run_check!(
        "review.judge-gateway",
        "review",
        check_judge_gateway().await
    );
    run_check!("binaries.manifest", "binaries", check_managed_binaries());
    run_check!(
        "execution.runtime",
        "execution",
        check_execution_runtime(options)
    );
    run_check!(
        "services.launch-agents",
        "services",
        check_managed_services()
    );
    run_check!("learning.worker", "learning", check_learning_worker());
    run_check!(
        "learning.queue",
        "learning",
        learning_queue::check_learning_queue(skills_only.is_none() || !full_profile_component("learning.surreal-memory")).await
    );
    run_check!("learning.snapshots", "learning", check_prompt_snapshots());
    run_check!("hooks.rotation", "hooks", check_hook_log_rotation());
    run_check!("mcp.config", "mcp", check_managed_mcp());
    run_check!("hooks.lifecycle", "hooks", check_managed_hooks());
    // One probe of the JS authority feeds both plugin checks; it only runs if one is selected.
    let plugin_source_probe = std::sync::OnceLock::new();
    run_check!(
        "plugins.source-topology",
        "plugins",
        plugin_source::source_topology_check(plugin_source_probe.get_or_init(plugin_source::probe))
    );
    run_check!(
        "plugins.native-cache-skew",
        "plugins",
        plugin_source::native_cache_skew_check(
            plugin_source_probe.get_or_init(plugin_source::probe)
        )
    );
    run_check!(
        "control.kbd-runtime",
        "control",
        check_kbd_control_plane().await
    );
    run_check!("state.kbd-orchestrator", "state", check_kbd_state());
    run_check!("control.kbd-rollout", "control", check_kbd_rollout());
    run_check!(
        "hooks.harness-adapters",
        "hooks",
        check_harness_adapter_parity()
    );
    run_check!(
        "skills.discovery-budget",
        "skills",
        check_instruction_budgets()
    );
    run_check!("state.evolver", "state", check_evolver_state());
    run_check!("learning.trace-store", "learning", check_trace_store());
    run_check!("codex.memories", "codex", check_codex_memories());

    let failed = checks
        .iter()
        .filter(|check| matches!(check.status, CheckStatus::Fail))
        .count();
    let warned = checks
        .iter()
        .filter(|check| matches!(check.status, CheckStatus::Warn))
        .count();
    let passed = checks
        .iter()
        .filter(|check| matches!(check.status, CheckStatus::Pass))
        .count();
    let skipped = checks
        .iter()
        .filter(|check| matches!(check.status, CheckStatus::Skip))
        .count();

    let mode = if options.refresh {
        "refresh"
    } else if options.fix {
        "fix"
    } else {
        "diagnose"
    };

    let exit_code = if failed > 0 { 1 } else { 0 };

    DoctorReport {
        schema_version: 1,
        contract_version: "2.0.0",
        mode: mode.to_string(),
        selection: DoctorSelection {
            check: options.check.clone(),
            excluded: options.exclude.clone(),
        },
        summary: DoctorSummary {
            failed,
            warned,
            passed,
            skipped,
            exit_code,
        },
        repair_plan: build_repair_plan(options, &checks),
        checks,
    }
}

fn check_selected(options: &DoctorOptions, id: &str, group: &str) -> bool {
    let included = options
        .check
        .as_deref()
        .is_none_or(|filter| filter == id || filter == group);
    included
        && !options
            .exclude
            .iter()
            .any(|excluded| excluded == id || excluded == group)
}

fn service_excluded(options: &DoctorOptions, service: &str) -> bool {
    let scope = format!("service:{service}");
    options.exclude.iter().any(|excluded| excluded == &scope)
}

fn render_human(report: &DoctorReport, options: &DoctorOptions) {
    println!("{}", "🩺 Health Check".bold());

    if options.fix || options.refresh {
        let mode = if options.refresh { "refresh" } else { "fix" };
        let preview = if options.dry_run { "dry-run " } else { "" };
        println!(
            "{}",
            format!(
                "  Mode: {preview}{mode}{}",
                if options.yes {
                    " (non-interactive)"
                } else {
                    ""
                }
            )
            .cyan()
        );
    }

    for check in &report.checks {
        let icon = match check.status {
            CheckStatus::Pass => "✅".green(),
            CheckStatus::Warn => "⚠️".yellow(),
            CheckStatus::Fail => "❌".red(),
            CheckStatus::Skip => "⏭".dimmed(),
        };
        println!("  {} {} {}", check.group, check.label, icon);
        println!("    {}", check.summary);
        for detail in &check.details {
            println!("      {} {}", "▸".dimmed(), detail);
        }
        for action in &check.actions {
            let prefix = if action.safe { "↺" } else { "!" };
            println!("      {} {}", prefix.dimmed(), action.description);
            if let Some(reason) = &action.reason_blocked {
                println!("        {} {}", "manual:".dimmed(), reason);
            }
            if let Some(command_hint) = &action.command_hint {
                println!("        {} {}", "hint:".dimmed(), command_hint);
            }
        }
    }

    if let Some(plan) = &report.repair_plan {
        println!("\n{}", "Repair plan".bold());
        if let Some(backup_dir) = &plan.backup_dir {
            println!("  {} {}", "backup".cyan(), backup_dir);
        }
        println!("  {} {}", "execution".cyan(), plan.execution.note);
        if !plan.safe_actions.is_empty() {
            println!("  {}", "safe actions".cyan());
            for action in &plan.safe_actions {
                println!("    {} {}", "•".dimmed(), action.description);
            }
        }
        if !plan.manual_actions.is_empty() {
            println!("  {}", "manual actions".cyan());
            for action in &plan.manual_actions {
                println!("    {} {}", "•".dimmed(), action.description);
            }
        }
        if (options.fix || options.refresh) && !options.dry_run && !options.yes {
            println!(
                "  {}",
                "Confirmation required: rerun with --yes or use --dry-run for a non-mutating plan."
                    .yellow()
            );
        }
    }

    println!("\n{}", "─".repeat(40));
    if report.summary.failed > 0 {
        println!(
            "{}",
            format!("❌ {} failing required check(s)", report.summary.failed)
                .red()
                .bold()
        );
    } else if report.summary.warned > 0 {
        println!(
            "{}",
            format!(
                "⚠️  {} warning(s), no required failures",
                report.summary.warned
            )
            .yellow()
            .bold()
        );
    } else {
        println!("{}", "✨ All required checks passed".green().bold());
    }
}

fn build_repair_plan(options: &DoctorOptions, checks: &[CheckResult]) -> Option<RepairPlan> {
    if !options.fix && !options.refresh {
        return None;
    }

    let mut safe_actions = Vec::new();
    let mut manual_actions = Vec::new();

    for check in checks {
        for action in &check.actions {
            if action.safe {
                safe_actions.push(action.clone());
            } else {
                manual_actions.push(action.clone());
            }
        }
    }

    let backup_dir = planned_backup_dir(options);
    let approved = options.yes || options.dry_run;
    let note = if options.dry_run {
        "dry-run only: no filesystem, service, or config changes were made".to_string()
    } else if !options.yes {
        "mutating execution is blocked until --yes is provided for safe, reversible actions"
            .to_string()
    } else if safe_actions.is_empty() {
        "no safe automated actions are available for the current findings".to_string()
    } else {
        "execution wiring remains deny-by-default here: doctor planned safe actions but did not run installers directly in this pass".to_string()
    };

    Some(RepairPlan {
        backup_dir,
        safe_actions,
        manual_actions: manual_actions.clone(),
        execution: ExecutionPlan {
            requested: true,
            dry_run: options.dry_run,
            approved,
            applied_actions: 0,
            blocked_actions: manual_actions.len(),
            note,
        },
    })
}

fn planned_backup_dir(options: &DoctorOptions) -> Option<String> {
    if !options.fix && !options.refresh {
        return None;
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let mode = if options.refresh { "refresh" } else { "fix" };
    Some(
        PathBuf::from(".prometheus")
            .join("repair")
            .join("doctor-backups")
            .join(format!("{mode}-{timestamp}"))
            .display()
            .to_string(),
    )
}

#[derive(Debug, Clone)]
struct ExecutionOutcome {
    backup_dir: PathBuf,
    applied_actions: Vec<String>,
    failed_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct RefreshManifest {
    schema_version: u32,
    generated_at: String,
    status: String,
    last_successful_refresh: Option<String>,
    applied_actions: Vec<String>,
    repo_head: Option<String>,
    submodule_heads: Vec<ManifestEntry>,
    build_hashes: Vec<HashedPath>,
    installed_hashes: Vec<HashedPath>,
    service_definition_hashes: Vec<HashedPath>,
    catalog_hash: Option<String>,
    mcp_health_snapshot: Option<String>,
    surreal_memory_readiness: Option<String>,
    plugin_generation: Option<String>,
    learning_status: Option<String>,
    execution_status: Option<String>,
    prompt_snapshot_pointers: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Serialize)]
struct ManifestEntry {
    name: String,
    value: String,
}

#[derive(Debug, Clone, Serialize)]
struct HashedPath {
    path: String,
    sha256: String,
}

fn execute_safe_actions(
    options: &DoctorOptions,
    report: &DoctorReport,
) -> Result<ExecutionOutcome> {
    let Some(plan) = &report.repair_plan else {
        bail!("repair plan missing for mutating doctor mode");
    };
    let backup_dir = PathBuf::from(
        plan.backup_dir
            .clone()
            .unwrap_or_else(|| ".prometheus/repair/doctor-backups/manual".into()),
    );
    fs::create_dir_all(&backup_dir)?;
    fs::write(
        backup_dir.join("preflight.json"),
        serde_json::to_vec_pretty(report)?,
    )?;

    let mut applied_actions = Vec::new();
    let mut failed_actions = Vec::new();
    let mut seen = BTreeSet::new();

    for action in &plan.safe_actions {
        if !seen.insert(action.id.clone()) {
            continue;
        }
        match run_safe_action(options, action) {
            Ok(()) => applied_actions.push(action.id.clone()),
            Err(_) => failed_actions.push(action.id.clone()),
        }
    }

    Ok(ExecutionOutcome {
        backup_dir,
        applied_actions,
        failed_actions,
    })
}

fn run_safe_action(options: &DoctorOptions, action: &RepairAction) -> Result<()> {
    let mut command = Command::new("bash");
    match action.id.as_str() {
        "binaries.install-binaries" => {
            command.arg("scripts/install-binaries.sh");
        }
        "skills.sync-codex-skills" => {
            command.arg("scripts/codex-sync-skills.sh");
        }
        "services.install-mcp-services" => {
            command.arg("scripts/install-mcp-services.sh");
        }
        "mcp.configure-all-tools" => {
            command.arg("scripts/configure-mcp-all-tools.sh");
        }
        other => bail!("no executor wired for safe doctor action {other}"),
    };

    if options.dry_run {
        command.arg("--dry-run");
    }

    let status = command.status()?;
    if !status.success() {
        bail!("doctor action {} failed with status {status}", action.id);
    }

    Ok(())
}

fn write_refresh_manifest(
    options: &DoctorOptions,
    execution: &ExecutionOutcome,
    final_report: &DoctorReport,
) -> Result<PathBuf> {
    let manifest_path = PathBuf::from(".prometheus/repair/install-refresh-manifest.json");
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let success = final_report.summary.exit_code == 0 && execution.failed_actions.is_empty();
    let timestamp = chrono::Utc::now().to_rfc3339();
    let home_dir = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let local_bin = home_dir.join(".local/bin");
    let manifest = RefreshManifest {
        schema_version: 1,
        generated_at: timestamp.clone(),
        status: if success {
            "ok".into()
        } else {
            "degraded".into()
        },
        last_successful_refresh: if options.refresh && success {
            Some(timestamp)
        } else {
            None
        },
        applied_actions: execution.applied_actions.clone(),
        repo_head: command_stdout(&["git", "rev-parse", "HEAD"]),
        submodule_heads: collect_submodule_heads(),
        build_hashes: collect_hashed_paths_from_paths(
            &managed_binary_sources()
                .into_iter()
                .map(|(_, source)| source)
                .collect::<Vec<_>>(),
        ),
        installed_hashes: collect_hashed_paths_from_paths(&[
            local_bin.join("prometheus"),
            local_bin.join("pk"),
            local_bin.join("pk-cherry"),
            local_bin.join("prometheus-learning-worker"),
            local_bin.join("surreal-memory-server"),
            local_bin.join("prometheus-exec"),
        ]),
        service_definition_hashes: collect_hashed_paths(&[
            "shared/launchagents/ai.prometheus.surreal-memory-native.plist",
            "shared/launchagents/ai.prometheus.pk-cherry.plist",
            "shared/launchagents/ai.prometheus.learning-worker.plist",
            "shared/launchagents/ai.prometheus.hooks-logrotate.plist",
            "shared/systemd/ai.prometheus.surreal-memory-native.service",
            "shared/systemd/ai.prometheus.pk-cherry.service",
            "shared/systemd/ai.prometheus.learning-worker.service",
            "shared/systemd/ai.prometheus.hooks-logrotate.service",
            "shared/launchagents/ai.prometheus.exec.plist",
        ]),
        catalog_hash: hash_file("config/codex-catalog.txt"),
        mcp_health_snapshot: command_stdout(&["bash", "scripts/check-mcp-health.sh", "--json"]),
        surreal_memory_readiness: command_stdout(&["curl", "-fsS", "http://127.0.0.1:23001/ready"]),
        plugin_generation: command_stdout(&[
            "node",
            "scripts/install-plugin-generation.js",
            "--verify",
        ]),
        learning_status: command_stdout(&["prometheus", "learning", "status", "--json"]),
        execution_status: collect_execution_status(&home_dir),
        prompt_snapshot_pointers: collect_prompt_snapshot_pointers(&home_dir),
    };

    fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(manifest_path)
}

fn collect_execution_status(home: &Path) -> Option<String> {
    let binary = home.join(".local/bin/prometheus-exec");
    if !binary.is_file() {
        return None;
    }
    let output = Command::new(binary)
        .args(["doctor", "--socket"])
        .arg(home.join(".prometheus/run/prometheus-exec.sock"))
        .args(["--state-dir"])
        .arg(home.join(".prometheus/exec"))
        .args(["--identity"])
        .arg(home.join(".prometheus/exec/identity.json"))
        .args(["--plugin-root"])
        .arg(home.join(".prometheus/plugins/prometheus-skill-pack"))
        // "remote-queue" (not "service:sovereign-sync" — that scope was retired
        // in prometheus-exec's own doctor.rs, change-cpc-009 task 1; sovereign-sync
        // never lived in this repo's execution engine). This manifest-collection
        // context has no remote-queue transport configured, so the remote-queue
        // check would otherwise fail on a condition this snapshot isn't set up
        // to satisfy — unrelated to what state the queue check itself reports.
        .args(["--exclude", "remote-queue", "--format", "json"])
        .output()
        .ok()?;
    (!output.stdout.is_empty()).then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn collect_submodule_heads() -> Vec<ManifestEntry> {
    let Some(output) = command_stdout(&["git", "submodule", "status", "--recursive"]) else {
        return Vec::new();
    };

    output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let mut parts = trimmed.split_whitespace();
            let sha = parts
                .next()?
                .trim_start_matches(['-', '+', 'U', ' '])
                .to_string();
            let name = parts.next()?.to_string();
            Some(ManifestEntry { name, value: sha })
        })
        .collect()
}

fn collect_prompt_snapshot_pointers(home: &Path) -> Vec<ManifestEntry> {
    let project_root = resolve_project_root().path;
    let global = home.join(".prometheus/knowledge");
    [
        (
            "project",
            project_root.join(".prometheus/knowledge/.prompt-snapshots/project/current"),
        ),
        (
            "shared",
            global.join("shared/.prompt-snapshots/shared/current"),
        ),
        ("global", global.join(".prompt-snapshots/global/current")),
    ]
    .into_iter()
    .filter_map(|(name, path)| {
        fs::read_to_string(path).ok().map(|value| ManifestEntry {
            name: name.into(),
            value: value.trim().into(),
        })
    })
    .collect()
}

fn collect_hashed_paths(paths: &[&str]) -> Vec<HashedPath> {
    paths
        .iter()
        .filter_map(|path| {
            hash_file(path).map(|sha256| HashedPath {
                path: (*path).to_string(),
                sha256,
            })
        })
        .collect()
}

fn collect_hashed_paths_from_paths(paths: &[PathBuf]) -> Vec<HashedPath> {
    paths
        .iter()
        .filter_map(|path| {
            hash_path(path).map(|sha256| HashedPath {
                path: path.display().to_string(),
                sha256,
            })
        })
        .collect()
}

fn hash_file(path: &str) -> Option<String> {
    hash_path(Path::new(path))
}

fn hash_path(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(data);
    Some(format!("{:x}", hasher.finalize()))
}

fn command_stdout(command: &[&str]) -> Option<String> {
    let (program, args) = command.split_first()?;
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    Some(stdout.trim().to_string())
}

/// Assert that every LaunchAgent template which restarts on failure also carries
/// a `ThrottleInterval`.
///
/// `KeepAlive` without a throttle respawns a failed job immediately. When the
/// failure is persistent -- an unwritable path, a bound port, a missing binary --
/// that is a tight loop that burns CPU and buries every other diagnostic. Worse,
/// launchd treats a job restarting more than ~5 times in 10s as misbehaving and
/// can stop respawning it, at which point `KeepAlive` is silently meaningless
/// and the service is simply gone while the install still reports success.
///
/// This was observed on 2026-07-28 (see the comment in
/// ai.prometheus.surface-bridge.plist) and is checked here so the fix cannot
/// regress the next time a plist is added by copy-paste.
fn check_plist_hardening() -> CheckResult {
    let dir = Path::new("shared/launchagents");
    if !dir.exists() {
        return CheckResult {
            id: "services.plist-hardening".into(),
            group: "services".into(),
            label: "LaunchAgent restart throttling".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: "shared/launchagents/ not present in this working directory".into(),
            details: vec![],
            optional: true,
            actions: vec![],
        };
    }

    let mut unthrottled: Vec<String> = Vec::new();
    let mut checked = 0usize;

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("plist") {
                continue;
            }
            let Ok(body) = fs::read_to_string(&path) else {
                continue;
            };
            // Only jobs that ask to be restarted can hot-loop. Timer- and
            // watch-triggered jobs (StartInterval / WatchPaths / calendar) have
            // no KeepAlive and are correctly out of scope.
            if !body.contains("<key>KeepAlive</key>") {
                continue;
            }
            checked += 1;
            if !body.contains("<key>ThrottleInterval</key>") {
                unthrottled.push(
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("<unknown>")
                        .to_string(),
                );
            }
        }
    }

    if unthrottled.is_empty() {
        CheckResult {
            id: "services.plist-hardening".into(),
            group: "services".into(),
            label: "LaunchAgent restart throttling".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: format!("{checked} restarting LaunchAgents all set ThrottleInterval"),
            details: vec![],
            optional: false,
            actions: vec![],
        }
    } else {
        unthrottled.sort();
        CheckResult {
            id: "services.plist-hardening".into(),
            group: "services".into(),
            label: "LaunchAgent restart throttling".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Fail,
            summary: format!(
                "{} of {checked} restarting LaunchAgents have no ThrottleInterval",
                unthrottled.len()
            ),
            details: unthrottled
                .iter()
                .map(|f| format!("{f}: KeepAlive is set but ThrottleInterval is not"))
                .collect(),
            optional: false,
            actions: vec![RepairAction {
                id: "manual.review-hooks".into(),
                description:
                    "Add <key>ThrottleInterval</key><integer>10</integer> to each listed plist, \
                     mirroring ai.prometheus.surface-bridge.plist."
                        .into(),
                safe: false,
                reversible: true,
                dry_run_only: false,
                command_hint: None,
                reason_blocked: Some(
                    "Editing a service template is a deliberate change; doctor reports it rather \
                     than rewriting launchd definitions."
                        .into(),
                ),
            }],
        }
    }
}

fn doctor_plugin_store() -> PathBuf {
    std::env::var_os("PROMETHEUS_PLUGIN_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| selected_doctor_home().join(".prometheus/plugins/prometheus-skill-pack"))
}

fn full_profile_component(id: &str) -> bool {
    // A configured standalone endpoint still belongs to this installation.
    if id == "learning.surreal-memory" || id == "review.judge-gateway" {
        let variable = if id == "learning.surreal-memory" { "SURREAL_MEMORY_URL" } else { "LITER_LLM_BASE_URL" };
        return std::env::var(variable).map_or(true, |value| value.trim().is_empty());
    }
    matches!(id, "binaries.manifest" | "execution.runtime" | "services.launch-agents"
        | "learning.worker" | "learning.snapshots" | "hooks.rotation")
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallSelection {
    schema_version: u32,
    generation: String,
    profile: String,
    targets: Vec<String>,
    services: Vec<String>,
    harnesses: Vec<String>,
    source_root: PathBuf,
}

fn installed_selections(store: &Path) -> Option<Vec<InstallSelection>> {
    let active = store.join("current").canonicalize().ok()?;
    let generations = store.join("generations").canonicalize().ok()?;
    if active.parent()? != generations { return None; }
    let id = active.file_name()?.to_str()?;
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(active.join("manifest.json")).ok()?).ok()?;
    if manifest["generation"].as_str() != Some(id) { return None; }
    let mut selections = Vec::new();
    for entry in fs::read_dir(store.join("receipts").join(id).join("install-profiles")).ok()? {
        let path = entry.ok()?.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") { continue; }
        let record: InstallSelection = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        if record.schema_version != 1 || record.generation != id || record.targets.is_empty()
            || !matches!(record.profile.as_str(), "skills" | "full")
            || record.targets.iter().any(|t| !matches!(t.as_str(), "agents" | "claude" | "qwen")) {
            return None;
        }
        selections.push(record);
    }
    (!selections.is_empty()).then_some(selections)
}

fn skills_only_generation() -> Option<String> {
    if selected_doctor_home().join(".prometheus/service-providers/full.json").exists() {
        return None;
    }
    let selections = installed_selections(&doctor_plugin_store())?;
    if selections.iter().any(|s| s.profile != "skills" || !s.services.is_empty()) {
        return None;
    }
    selections.into_iter().next().map(|s| s.generation)
}

fn check_skills_directory() -> CheckResult {
    let store = doctor_plugin_store();
    let active = store.join("current");
    let installed = store.is_dir();
    let skills = if installed { active.join("skills") } else { PathBuf::from("skills") };
    // The installed index lists top-level skill directories. A skill may carry
    // nested examples or subskills that are deliberately absent from that index.
    let count = if installed {
        fs::read_dir(&skills).ok().and_then(|items| {
            items.map(|entry| {
                let path = entry?.path().join("SKILL.md");
                Ok(usize::from(path.is_file()))
            }).sum::<std::io::Result<usize>>().ok()
        })
    } else {
        super::skill::inventory(&skills).ok().map(|inventory| inventory.0)
    };
    let expected = fs::read(active.join("manifest.json")).ok()
        .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok())
        .and_then(|manifest| manifest["skillIndex"]["entryCount"].as_u64());
    if count.is_some_and(|count| count > 0 && (!installed || expected == Some(count as u64))) {
        CheckResult {
            id: "skills.directory".into(),
            group: "skills".into(),
            label: "Skills directory".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: format!("{} skills in the selected catalog", count.unwrap_or_default()),
            details: vec![skills.display().to_string()],
            optional: false,
            actions: vec![],
        }
    } else {
        CheckResult {
            id: "skills.directory".into(),
            group: "skills".into(),
            label: "Skills directory".into(),
            severity: Severity::Red,
            status: CheckStatus::Fail,
            summary: "Selected skill catalog is missing, empty, or incomplete".into(),
            details: vec![format!("{}: expected {expected:?}, found {count:?}", skills.display())],
            optional: false,
            actions: vec![RepairAction {
                id: "manual.restore-checkout".into(),
                description:
                    "Restore the checked-out skills catalog before any automated repair run.".into(),
                safe: false,
                reversible: false,
                dry_run_only: false,
                command_hint: None,
                reason_blocked: Some(
                    "Doctor must not recreate or overwrite an unknown checkout tree automatically."
                        .into(),
                ),
            }],
        }
    }
}

fn check_installed_agents() -> CheckResult {
    let agents = detect_installed_agents();
    if agents.is_empty() {
        CheckResult {
            id: "skills.installed-agents".into(),
            group: "skills".into(),
            label: "Installed agents".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Warn,
            summary: "No supported agent homes detected".into(),
            details: vec![
                "At least one agent home should exist before broad sync or repair work.".into(),
            ],
            optional: true,
            actions: vec![RepairAction {
                id: "manual.install-agent-home".into(),
                description:
                    "Install or initialize the target agent home before syncing runtime skills."
                        .into(),
                safe: false,
                reversible: false,
                dry_run_only: false,
                command_hint: None,
                reason_blocked: Some(
                    "Doctor must not invent or overwrite an unknown user agent directory.".into(),
                ),
            }],
        }
    } else {
        CheckResult {
            id: "skills.installed-agents".into(),
            group: "skills".into(),
            label: "Installed agents".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: format!("Detected {} installed agent(s)", agents.len()),
            details: agents
                .into_iter()
                .map(|agent| agent.kind.display_name().to_string())
                .collect(),
            optional: false,
            actions: vec![RepairAction {
                id: "skills.sync-codex-skills".into(),
                description:
                    "Resync the managed Codex skill catalog into the installed Codex runtime."
                        .into(),
                safe: true,
                reversible: true,
                dry_run_only: false,
                command_hint: Some("bash scripts/codex-sync-skills.sh --dry-run".into()),
                reason_blocked: None,
            }],
        }
    }
}

async fn check_surreal_memory() -> CheckResult {
    let Some(client) = SurrealMemoryClient::from_env() else {
        return CheckResult {
            id: "learning.surreal-memory".into(),
            group: "learning".into(),
            label: "Surreal-memory".into(),
            severity: Severity::Red,
            status: CheckStatus::Fail,
            summary: "Surreal-memory is not configured".into(),
            details: vec!["Set SURREAL_MEMORY_URL or restore the default local service.".into()],
            optional: false,
            actions: vec![RepairAction {
                id: "services.install-mcp-services".into(),
                description:
                    "Re-render and reload the managed MCP service stack for the configured user."
                        .into(),
                safe: true,
                reversible: true,
                dry_run_only: false,
                command_hint: Some("bash scripts/install-mcp-services.sh --dry-run".into()),
                reason_blocked: None,
            }],
        };
    };

    let health = client.ping().await;
    let readiness = if matches!(health, Ok(true)) {
        client.readiness().await.ok()
    } else {
        None
    };
    let ledger_ready = readiness.as_ref().is_some_and(|payload| {
        payload["status"] == "ready"
            && payload["ingestion_ready"] == true
            && payload["capabilities"]["ledger"] == true
            && payload["capabilities"]["storage"] == true
            && payload["capabilities"]["coordinator"] == true
    });

    match (health, ledger_ready) {
        (Ok(true), true) => CheckResult {
            id: "learning.surreal-memory".into(),
            group: "learning".into(),
            label: "Surreal-memory".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: format!("Durable operation ledger is ready at {}", client.base_url()),
            details: vec![format!(
                "readiness: {}",
                serde_json::to_string(readiness.as_ref().expect("readiness was validated"))
                    .unwrap_or_else(|_| "unavailable".into())
            )],
            optional: false,
            actions: vec![],
        },
        _ => CheckResult {
            id: "learning.surreal-memory".into(),
            group: "learning".into(),
            label: "Surreal-memory".into(),
            severity: Severity::Red,
            status: CheckStatus::Fail,
            summary: format!("Surreal-memory is unhealthy or not ready at {}", client.base_url()),
            details: vec![
                "Required memory substrate must expose healthy ledger, storage, coordinator, and ingestion readiness before learning-loop work proceeds.".into(),
            ],
            optional: false,
            actions: vec![RepairAction {
                id: "services.install-mcp-services".into(),
                description:
                    "Re-render and reload the managed MCP service stack, then rescan health.".into(),
                safe: true,
                reversible: true,
                dry_run_only: false,
                command_hint: Some("bash scripts/install-mcp-services.sh --dry-run".into()),
                reason_blocked: None,
            }],
        },
    }
}

/// Report whether a judge gateway is reachable.
///
/// This exists because the failure it detects is SILENT. When no gateway
/// answers, adversarial review does not error — it falls back to a
/// harness-native model, still returns `PASS`, and records
/// `isolation_mode: harness-native` in the findings artifact. That is how eight
/// consecutive reviews in this repository were Claude grading Claude while the
/// pipeline reported success the entire time.
///
/// Optional by design: a user who never runs an adversarial review needs no
/// gateway, so this is Yellow/Warn rather than Red/Fail. What it must never do
/// is stay quiet, or report "not implemented" — an unreported degradation is
/// indistinguishable from a working gate.
async fn check_judge_gateway() -> CheckResult {
    // Candidates in the same precedence order the shell resolver uses:
    // LITER_LLM_BASE_URL wins, then openai-proxy, then a liter-llm api server.
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(explicit) = std::env::var("LITER_LLM_BASE_URL") {
        if !explicit.trim().is_empty() {
            candidates.push(explicit.trim().trim_end_matches('/').to_string());
        }
    }
    candidates.push("http://localhost:8181/v1".to_string());
    candidates.push("http://localhost:4000/v1".to_string());

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        // Loopback must not be sent through a corporate proxy; a proxied
        // localhost probe reports a false negative.
        .no_proxy()
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            return CheckResult {
                id: "review.judge-gateway".into(),
                group: "review".into(),
                label: "Adversarial judge gateway".into(),
                severity: Severity::Yellow,
                status: CheckStatus::Skip,
                summary: "could not construct an HTTP client to probe the gateway".into(),
                details: vec![],
                optional: true,
                actions: vec![],
            };
        }
    };

    for base in &candidates {
        let url = format!("{}/models", base);
        // A 401 still proves something is LISTENING and speaking the API — it is
        // an auth problem, not an availability one, and the two need different
        // fixes. Treat any HTTP response as "reachable" and report the status.
        if let Ok(resp) = client.get(&url).send().await {
            let status = resp.status();
            if status.is_success() {
                return CheckResult {
                    id: "review.judge-gateway".into(),
                    group: "review".into(),
                    label: "Adversarial judge gateway".into(),
                    severity: Severity::Green,
                    status: CheckStatus::Pass,
                    summary: format!("Reachable at {}", base),
                    details: vec![
                        "Adversarial review can resolve a judge distinct from the producer.".into(),
                    ],
                    optional: true,
                    actions: vec![],
                };
            }
            if status == reqwest::StatusCode::UNAUTHORIZED {
                let health_base = base.strip_suffix("/v1").unwrap_or(base);
                let health_url = format!("{health_base}/health");
                if let Ok(health) = client.get(&health_url).send().await {
                    if health.status().is_success() {
                        return CheckResult {
                            id: "review.judge-gateway".into(),
                            group: "review".into(),
                            label: "Adversarial judge gateway".into(),
                            severity: Severity::Green,
                            status: CheckStatus::Pass,
                            summary: format!("Reachable at {}", base),
                            details: vec![
                                "The public health endpoint passed; the model endpoint correctly requires authentication."
                                    .into(),
                            ],
                            optional: true,
                            actions: vec![],
                        };
                    }
                }
            }
            return CheckResult {
                id: "review.judge-gateway".into(),
                group: "review".into(),
                label: "Adversarial judge gateway".into(),
                severity: Severity::Yellow,
                status: CheckStatus::Warn,
                summary: format!("{} responded HTTP {}", base, status.as_u16()),
                details: vec![
                    "A gateway is listening but rejected the request. liter-llm returns 401 on \
                     every /v1/* route when [general] master_key is unset."
                        .into(),
                ],
                optional: true,
                actions: vec![RepairAction {
                    id: "review.configure-models".into(),
                    description: "Repair the liter-llm gateway config (merges, never clobbers)."
                        .into(),
                    safe: true,
                    reversible: true,
                    dry_run_only: false,
                    command_hint: Some(
                        "bash skills/process/liter-llm-bridge/scripts/configure-models.sh check"
                            .into(),
                    ),
                    reason_blocked: None,
                }],
            };
        }
    }

    CheckResult {
        id: "review.judge-gateway".into(),
        group: "review".into(),
        label: "Adversarial judge gateway".into(),
        severity: Severity::Yellow,
        status: CheckStatus::Warn,
        summary: format!(
            "No judge gateway reachable (tried {})",
            candidates.join(", ")
        ),
        details: vec![
            "Adversarial reviews will DEGRADE to a same-model self-review: they still \
             return PASS, recording isolation_mode: harness-native."
                .into(),
            "Start openai-proxy (:8181) or a liter-llm api server, then re-run doctor.".into(),
        ],
        optional: true,
        actions: vec![RepairAction {
            id: "review.install-judge-gateway".into(),
            description: "Build and install the optional openai-proxy judge gateway.".into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/install-binaries.sh --dry-run".into()),
            reason_blocked: None,
        }],
    }
}

/// Report typed values from a fully parsed config; absent and invalid differ.
fn codex_memory_setting(config: &toml::Value, section: &str, key: &str) -> &'static str {
    let Some(section) = config.get(section) else {
        return "unset";
    };
    let Some(table) = section.as_table() else {
        return "invalid";
    };
    match table.get(key) {
        None => "unset",
        Some(toml::Value::Boolean(false)) => "false",
        Some(toml::Value::Boolean(true)) => "true",
        Some(_) => "invalid",
    }
}

/// Execute only verifier code compiled into this CLI. Importing a script from
/// `current` would execute it before its generation had been authenticated.
fn verified_codex_memory_helper(
    home: &Path,
    plugin_root: &Path,
    codex_home: &Path,
) -> Result<PathBuf, String> {
    let sources = serde_json::json!({
        "install-plugin-generation.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/install-plugin-generation.js")),
        "lib/capabilities.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/capabilities.js")),
        "lib/jcs.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/jcs.js")),
        "lib/key-protection.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/key-protection.js")),
        "lib/payload-manifest.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/payload-manifest.js")),
        "lib/reviewed-skill-closures.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/reviewed-skill-closures.js")),
        "lib/skill-system.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/skill-system.js")),
        "lib/store-paths.js": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/lib/store-paths.js")),
    });
    let home = home
        .to_str()
        .ok_or_else(|| "installation home is not valid UTF-8".to_string())?;
    let plugin_root = plugin_root
        .to_str()
        .ok_or_else(|| "plugin root is not valid UTF-8".to_string())?;
    let codex_home = codex_home
        .to_str()
        .ok_or_else(|| "Codex home is not valid UTF-8".to_string())?;
    let input = serde_json::to_vec(&serde_json::json!({
        "home": home,
        "pluginRoot": plugin_root,
        "codexHome": codex_home,
        "sources": sources,
    }))
    .map_err(|_| "could not prepare installed-generation verification".to_string())?;
    // Reuse the installer's signed generation/receipt verification without its
    // CLI entry point or filesystem capability probes. No fixture API is used.
    let loader = r#"
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
const input = JSON.parse(fs.readFileSync(0, 'utf8'));
const urls = new Map();
function moduleUrl(name) {
  if (urls.has(name)) return urls.get(name);
  let source = input.sources[name];
  if (typeof source !== 'string') throw new Error('verifier dependency is not embedded');
  const imports = name === 'install-plugin-generation.js'
    ? ['capabilities', 'jcs', 'key-protection', 'payload-manifest', 'reviewed-skill-closures', 'skill-system', 'store-paths'].map(stem => [`'./lib/${stem}.js'`, `lib/${stem}.js`])
    : name === 'lib/payload-manifest.js' || name === 'lib/reviewed-skill-closures.js' ? [["'./jcs.js'", 'lib/jcs.js']] : [];
  for (const [specifier, dependency] of imports) {
    if (source.split(specifier).length !== 2) throw new Error('verifier import contract changed');
    source = source.replace(specifier, JSON.stringify(moduleUrl(dependency)));
  }
  if (/from (['"])(\.[^'"]+)\1/.test(source) || /import\s*\(/.test(source))
    throw new Error('verifier has an unsupported import edge');
  if (name === 'install-plugin-generation.js') {
    const guard = 'if (import.meta.main !== false) main();';
    if (source.split(guard).length !== 2) throw new Error('verifier entry contract changed');
    source = source.replace(guard, '') + `
const root = fs.realpathSync(${JSON.stringify(input.pluginRoot)});
const store = fs.realpathSync(path.join(root, 'generations'));
if (!isWithin(root, store) || store === root) throw new Error('generation store escapes plugin root');
const cache = JSON.parse(fs.readFileSync(path.join(${JSON.stringify(input.home)}, '.prometheus/capabilities.json'), 'utf8'));
const fields = ['symlinkFile', 'symlinkDirectory', 'junction', 'hardlink', 'executableBit', 'posixModes'];
if (cache.schemaVersion !== 1 || typeof cache.storeRoot !== 'string' || !path.isAbsolute(cache.storeRoot) ||
    fs.realpathSync(cache.storeRoot) !== store ||
    cache.installerVersion !== ${JSON.stringify(crypto.createHash('sha256').update(input.sources['install-plugin-generation.js']).digest('hex'))} ||
    !fields.every(key => typeof cache[key] === 'boolean')) throw new Error('installed capability record is missing or invalid');
CAPABILITIES = cache;
const home = path.resolve(${JSON.stringify(input.home)});
process.env.HOME = home;
process.env.CODEX_HOME = resolveCodexHome(home, { CODEX_HOME: ${JSON.stringify(input.codexHome)} });
const manifest = verifyActive(root, path.join(root, 'trust/allowed-signers.json'), null, TARGETS, home);
const generation = fs.realpathSync(path.join(root, 'generations', manifest.generation));
if (!isWithin(store, generation) || generation === store) throw new Error('verified generation escapes store');
const relative = 'shared/scripts/codex-memories-config.sh';
const owned = manifest.files.filter(entry => entry.path === relative);
if (owned.length !== 1 || owned[0].type !== 'file' || manifestExecutableLookup(manifest)(relative) !== true)
  throw new Error('memory helper is not owned as an executable file');
const ownedPath = path.join(generation, relative);
if (!fs.lstatSync(ownedPath).isFile()) throw new Error('memory helper is not a regular file');
const helper = fs.realpathSync(ownedPath);
if (!isWithin(generation, helper) || !fs.statSync(helper).isFile()) throw new Error('memory helper escapes generation or is missing');
process.stdout.write(JSON.stringify({ generation, helper }));
`;
  }
  const url = 'data:text/javascript;base64,' + Buffer.from(source).toString('base64');
  urls.set(name, url);
  return url;
}
try { await import(moduleUrl('install-plugin-generation.js')); }
catch (error) { process.stderr.write('installed generation/helper verification failed: ' + String(error?.message ?? error).split('\n')[0].slice(0, 300)); process.exitCode = 1; }
"#;
    let mut child = Command::new("node")
        .args(["--input-type=module", "--eval", loader])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Node.js is unavailable for installed-generation verification".to_string())?;
    let written = child
        .stdin
        .take()
        .ok_or_else(|| "verifier input pipe is unavailable".to_string())
        .and_then(|mut stdin| {
            stdin
                .write_all(&input)
                .map_err(|_| "could not send verifier input".to_string())
        });
    if let Err(error) = written {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "installed-generation verifier did not finish".to_string())?;
    if !output.status.success() {
        // The verifier's stderr is one bounded line it wrote itself; show it so a
        // stale `prometheus` binary or a missing capability record is diagnosable.
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.lines().next().unwrap_or("").trim();
        let detail: String = detail.chars().take(300).collect();
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(" ({detail})")
        };
        return Err(format!(
            "installed generation or owned memory helper could not be verified{suffix}; repair the installation first"
        ));
    }
    let result: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "installed-generation verifier returned invalid output".to_string())?;
    let helper = result["helper"]
        .as_str()
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "verified helper path is not absolute".to_string())?;
    Ok(helper)
}

fn quote_doctor_shell_path(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .ok_or_else(|| "repair path is not valid UTF-8".to_string())?;
    if value
        .chars()
        .any(|character| matches!(character, '\n' | '\r' | '\0'))
    {
        return Err("repair path contains unsupported control characters".into());
    }
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
}

fn selected_doctor_home() -> PathBuf {
    crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"))
}

/// Match path.resolve/abspath without requiring a directory to exist or
/// changing the meaning of a root selected through a symlink.
fn normalize_doctor_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|_| "working directory could not be resolved".to_string())?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    Ok(normalized)
}

fn effective_doctor_codex_home(home: &Path) -> Result<PathBuf, String> {
    let selected = std::env::var_os("CODEX_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    normalize_doctor_path(&selected)
}

/// Check persisted user policy and known summary files. This cannot establish
/// effective session overrides or whether previously started jobs have stopped.
fn check_codex_memories() -> CheckResult {
    let id = "codex.memories".to_string();
    let group = "codex".to_string();
    let label = "Codex memory generation".to_string();
    let roots = normalize_doctor_path(&selected_doctor_home())
        .and_then(|home| effective_doctor_codex_home(&home).map(|codex| (home, codex)));
    let (home, codex_dir) = match roots {
        Ok(roots) => roots,
        Err(error) => {
            return CheckResult {
                id,
                group,
                label,
                severity: Severity::Yellow,
                status: CheckStatus::Warn,
                summary: "Effective Codex home could not be resolved".into(),
                details: vec![error],
                optional: true,
                actions: vec![],
            }
        }
    };

    if !codex_dir.is_dir() {
        return CheckResult {
            id,
            group,
            label,
            severity: Severity::Green,
            status: CheckStatus::Skip,
            summary: "Codex is not installed; nothing to check".into(),
            details: vec![],
            optional: true,
            actions: vec![],
        };
    }

    let config_path = codex_dir.join("config.toml");
    let parsed = fs::read_to_string(&config_path)
        .map_err(|error| format!("could not read configuration: {error}"))
        .and_then(|contents| {
            contents
                .parse::<toml::Value>()
                .map_err(|_| "invalid TOML configuration".to_string())
        });
    let keys = [
        ("features", "memories"),
        ("memories", "generate_memories"),
        ("memories", "use_memories"),
    ];
    let settings = keys.map(|(section, key)| {
        parsed
            .as_ref()
            .map(|config| codex_memory_setting(config, section, key))
            .unwrap_or("invalid")
    });
    let summary_paths = [
        ("v1", codex_dir.join("memories").join("memory_summary.md")),
        (
            "v2",
            codex_dir.join("memories_v2").join("memory_summary.md"),
        ),
    ];
    let summary_states =
        summary_paths
            .each_ref()
            .map(|(_, path)| match fs::symlink_metadata(path) {
                Ok(_) => "present",
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => "absent",
                Err(_) => "unreadable",
            });
    let healthy = settings.iter().all(|state| *state == "false")
        && summary_states.iter().all(|state| *state == "absent");
    let mut details = Vec::new();
    if let Err(error) = &parsed {
        details.push(format!("{}: {error}", config_path.display()));
    }
    for ((section, key), state) in keys.iter().zip(settings) {
        details.push(format!(
            "{}: {section}.{key}={state}",
            config_path.display()
        ));
    }
    for ((version, path), state) in summary_paths.iter().zip(summary_states) {
        details.push(format!("{version} summary {}: {state}", path.display()));
    }
    details.push(
        "Static user configuration only; effective profile/CLI overrides and running sessions are not inspected."
            .into(),
    );

    if healthy {
        return CheckResult {
            id,
            group,
            label,
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: "All three memory settings are false; known v1/v2 summaries are absent".into(),
            details,
            optional: true,
            actions: vec![],
        };
    }

    let plugin_root = std::env::var_os("PROMETHEUS_PLUGIN_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".prometheus/plugins/prometheus-skill-pack"));
    let repair = normalize_doctor_path(&plugin_root)
        .and_then(|root| verified_codex_memory_helper(&home, &root, &codex_dir))
        .and_then(|helper| {
            Ok(format!(
                "env CODEX_HOME={} bash {}",
                quote_doctor_shell_path(&codex_dir)?,
                quote_doctor_shell_path(&helper)?,
            ))
        });
    let (command_hint, reason_blocked) = match repair {
        Ok(command) => {
            details.push(format!("Owner-approved apply: {command}"));
            (
                Some(command),
                Some("Applying policy requires owner approval; doctor only diagnoses.".into()),
            )
        }
        Err(reason) => {
            details.push(format!("Installation remediation required: {reason}"));
            details.push(format!(
                "Restore a verified plugin installation at {} before applying memory policy.",
                plugin_root.display()
            ));
            (None, Some(reason))
        }
    };
    details.push(
        "After applying policy, restart/drain sessions and inspect effective overrides; generation=false alone does not block startup consolidation."
            .into(),
    );
    CheckResult {
        id,
        group,
        label,
        severity: Severity::Yellow,
        status: CheckStatus::Warn,
        summary: "Codex memory policy or known summary disposition is unhealthy".into(),
        details,
        optional: true,
        actions: vec![RepairAction {
            id: "codex.disable-memories".into(),
            description: "Set features.memories, memories.generate_memories and memories.use_memories to false; archive known v1/v2 summaries.".into(),
            safe: false,
            reversible: true,
            dry_run_only: false,
            command_hint,
            reason_blocked,
        }],
    }
}

/// The Companion is an optional extension (D-02): the pack never installs it,
/// never assumes a specific service label for it, and stays silent — never a
/// warning — when its control endpoint is not discovered. This mirrors
/// `contract::report`'s own invariant exactly (see that module's header) and
/// deliberately shares its discovery order via `ControlTransport`, rather than
/// checking for a launchd/systemd service this repository does not install.
async fn check_kbd_control_plane() -> CheckResult {
    let contract = super::contract::report(".");
    if contract.endpoint.is_none() && !super::kbd::remote_control_enabled() {
        return CheckResult {
            id: "control.kbd-runtime".into(),
            group: "control".into(),
            label: "Optional control-plane extension".into(),
            severity: Severity::Green,
            status: CheckStatus::Skip,
            summary: "no control endpoint discovered; local KBD runtime is authoritative".into(),
            details: vec![
                "Ordinary KBD commands read and commit the signed local journal directly.".into(),
                "A control-plane extension (integration contract seam 1) is optional; \
                 the pack works fully without one."
                    .into(),
            ],
            optional: true,
            actions: vec![],
        };
    }
    if !Path::new(".prometheus/project.json").exists() {
        return CheckResult {
            id: "control.kbd-runtime".into(),
            group: "control".into(),
            label: "KBD runtime authority (via discovered control endpoint)".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: "project identity is not initialized".into(),
            details: vec!["Run `prometheus kbd migrate --check` from a KBD project.".into()],
            optional: true,
            actions: vec![],
        };
    }
    let runtime = Runtime::open(".");
    let project_id = runtime
        .replay()
        .ok()
        .filter(|state| state.revision > 0)
        .map(|state| state.project_id)
        .or_else(|| {
            runtime
                .project_manifest(false)
                .ok()
                .flatten()
                .map(|manifest| manifest.project_id)
        });
    enum ProbeFailure {
        Transport(anyhow::Error),
        Response(String, String),
        Invalid(anyhow::Error),
    }

    let result = async {
        let project_id = project_id
            .ok_or_else(|| anyhow::anyhow!("missing project id"))
            .map_err(ProbeFailure::Transport)?;
        let transport =
            ControlTransport::new(Duration::from_secs(2)).map_err(ProbeFailure::Transport)?;
        let response = transport
            .get(&format!("/api/v1/kbd/projects/{project_id}/diagnostics"))
            .await
            .map_err(ProbeFailure::Transport)?;
        if !response.status.is_success() {
            return Err(ProbeFailure::Response(
                response.status.to_string(),
                response.body,
            ));
        }
        serde_json::from_str::<serde_json::Value>(&response.body)
            .map_err(anyhow::Error::from)
            .map_err(ProbeFailure::Invalid)
    }
    .await;

    match result {
        Ok(diagnostics) => {
            let writer_available = diagnostics["singleWriter"]["available"]
                .as_bool()
                .unwrap_or(false);
            let journal_lamport = diagnostics["journal"]["lastLamport"].as_u64().unwrap_or(0);
            let journal_ingested = diagnostics["journal"]["ingested"]
                .as_bool()
                .unwrap_or(false);
            let document_revision = diagnostics["document"]["derivedRevision"]
                .as_u64()
                .unwrap_or(0);
            let projection_matches = diagnostics["projection"]["matchesRuntime"]
                .as_bool()
                .unwrap_or(false);
            let signatures = diagnostics["integrity"]["signatureChainValid"]
                .as_bool()
                .unwrap_or(false);
            let healthy = writer_available && journal_ingested && projection_matches && signatures;
            CheckResult {
                id: "control.kbd-runtime".into(),
                group: "control".into(),
                label: "KBD runtime authority (via discovered control endpoint)".into(),
                severity: if healthy {
                    Severity::Green
                } else {
                    Severity::Red
                },
                status: if healthy {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Fail
                },
                summary: format!(
                    "writer {}, replica L{}, document r{}, projection {}, signatures {}",
                    if writer_available {
                        "available"
                    } else {
                        "unavailable"
                    },
                    journal_lamport,
                    document_revision,
                    if projection_matches {
                        "current"
                    } else {
                        "stale"
                    },
                    if signatures { "valid" } else { "invalid" }
                ),
                details: vec![
                    format!(
                        "single writer authority/lock: {}/{}",
                        diagnostics["singleWriter"]["authority"]
                            .as_str()
                            .unwrap_or("unknown"),
                        diagnostics["singleWriter"]["lockPath"]
                            .as_str()
                            .unwrap_or("unknown")
                    ),
                    format!(
                        "journal path/bytes/lamport: {}/{}/{}",
                        diagnostics["journal"]["path"].as_str().unwrap_or("unknown"),
                        diagnostics["journal"]["bytes"].as_u64().unwrap_or(0),
                        journal_lamport
                    ),
                    format!(
                        "project document events/frontier/conflicts: {}/{}/{}",
                        diagnostics["document"]["eventCount"].as_u64().unwrap_or(0),
                        diagnostics["document"]["frontier"],
                        diagnostics["document"]["conflictCount"]
                            .as_u64()
                            .unwrap_or(0)
                    ),
                    format!(
                        "trusted devices active/revoked: {}/{}",
                        diagnostics["trust"]["activeDevices"].as_u64().unwrap_or(0),
                        diagnostics["trust"]["revokedDevices"].as_u64().unwrap_or(0)
                    ),
                    format!(
                        "signed events: {}",
                        diagnostics["integrity"]["eventCount"].as_u64().unwrap_or(0)
                    ),
                ],
                optional: true,
                actions: vec![],
            }
        }
        Err(ProbeFailure::Transport(error)) => kbd_control_unreachable(error),
        Err(ProbeFailure::Response(status, body)) => kbd_control_response_failure(&status, &body),
        Err(ProbeFailure::Invalid(error)) => kbd_control_invalid_response(error),
    }
}

/// A control endpoint WAS discovered (`contract.endpoint.is_some()` — the
/// caller already returned early otherwise) but connecting to it failed. That
/// is a real problem worth a warning: something advertised itself as present
/// and is not answering, which is different from nothing being configured.
fn kbd_control_unreachable(error: anyhow::Error) -> CheckResult {
    CheckResult {
        id: "control.kbd-runtime".into(),
        group: "control".into(),
        label: "KBD runtime authority (via discovered control endpoint)".into(),
        severity: Severity::Yellow,
        status: CheckStatus::Warn,
        summary: "a control endpoint was discovered but is not answering".into(),
        details: vec![
            error.to_string(),
            "`kbd-runtime` is an embedded library, not a standalone service.".into(),
            "Check the extension providing the control endpoint (see `prometheus contract show`)."
                .into(),
            "No direct compatibility-file fallback was used.".into(),
        ],
        optional: true,
        actions: vec![],
    }
}

fn kbd_control_response_failure(status: &str, body: &str) -> CheckResult {
    CheckResult {
        id: "control.kbd-runtime".into(),
        group: "control".into(),
        label: "KBD runtime authority (via discovered control endpoint)".into(),
        severity: Severity::Yellow,
        status: CheckStatus::Warn,
        summary: format!(
            "the discovered control endpoint answered, but KBD authority diagnostics returned {status}"
        ),
        details: vec![
            body.into(),
            "`kbd-runtime` is an embedded library, not a standalone service.".into(),
            "No direct compatibility-file fallback was used.".into(),
        ],
        optional: true,
        actions: vec![],
    }
}

fn kbd_control_invalid_response(error: anyhow::Error) -> CheckResult {
    CheckResult {
        id: "control.kbd-runtime".into(),
        group: "control".into(),
        label: "KBD runtime authority (via discovered control endpoint)".into(),
        severity: Severity::Yellow,
        status: CheckStatus::Warn,
        summary:
            "the discovered control endpoint returned an invalid KBD authority diagnostics response"
                .into(),
        details: vec![error.to_string()],
        optional: true,
        actions: vec![],
    }
}

fn check_kbd_state() -> CheckResult {
    if !Path::new(".kbd-orchestrator").exists() {
        return CheckResult {
            id: "state.kbd-orchestrator".into(),
            group: "state".into(),
            label: "KBD orchestrator".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: ".kbd-orchestrator is not initialized".into(),
            details: vec!["KBD state is absent in this working directory.".into()],
            optional: true,
            actions: vec![],
        };
    }

    let waypoint = fs::read(".kbd-orchestrator/current-waypoint.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let position = fs::read(".kbd-orchestrator/position.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    match (waypoint, position) {
        (Some(waypoint), Some(position)) => {
            let waypoint_revision = waypoint["sourceRevision"]
                .as_u64()
                .or_else(|| waypoint["revision"].as_u64());
            let position_revision = position["sourceRevision"].as_u64();
            let generated = waypoint["generatedBy"] == "kbd-runtime"
                && position["generatedBy"] == "kbd-runtime";
            let healthy =
                generated && waypoint_revision.is_some() && waypoint_revision == position_revision;
            CheckResult {
                id: "state.kbd-orchestrator".into(),
                group: "state".into(),
                label: "KBD compatibility projections".into(),
                severity: if healthy {
                    Severity::Green
                } else {
                    Severity::Yellow
                },
                status: if healthy {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Warn
                },
                summary: format!(
                    "revision {}, projections {}",
                    waypoint_revision
                        .map(|revision| revision.to_string())
                        .unwrap_or_else(|| "unknown".into()),
                    if healthy { "consistent" } else { "mismatched" }
                ),
                details: vec![
                    "Compatibility JSON is projection-only; control.kbd-runtime checks authority."
                        .into(),
                ],
                optional: false,
                actions: vec![],
            }
        }
        (None, None) => CheckResult {
            id: "state.kbd-orchestrator".into(),
            group: "state".into(),
            label: "KBD compatibility projections".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Warn,
            summary: "compatibility projections have not been generated".into(),
            details: vec!["The canonical runtime may still be available via the daemon.".into()],
            optional: false,
            actions: vec![],
        },
        _ => CheckResult {
            id: "state.kbd-orchestrator".into(),
            group: "state".into(),
            label: "KBD compatibility projections".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Warn,
            summary: "only one compatibility projection is readable".into(),
            details: vec!["Regenerate projections from committed runtime state.".into()],
            optional: false,
            actions: vec![],
        },
    }
}

fn check_kbd_rollout() -> CheckResult {
    if !Path::new(".prometheus/project.json").exists() {
        return CheckResult {
            id: "control.kbd-rollout".into(),
            group: "control".into(),
            label: "KBD production rollout gate".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: "rollout evidence is not applicable before project initialization".into(),
            details: vec![],
            optional: true,
            actions: vec![],
        };
    }
    let runtime = Runtime::open(".");
    let path = runtime.runtime_root().join("rollout-evidence.json");
    if matches!(path.try_exists(), Ok(false)) {
        if super::contract::report(".").endpoint.is_none() && !super::kbd::remote_control_enabled() {
            return CheckResult {
                id: "control.kbd-rollout".into(),
                group: "control".into(),
                label: "KBD production rollout gate".into(),
                severity: Severity::Green,
                status: CheckStatus::Skip,
                summary: "local KBD is authoritative; no connected rollout is configured".into(),
                details: vec![],
                optional: true,
                actions: vec![],
            };
        }
        return CheckResult {
            id: "control.kbd-rollout".into(),
            group: "control".into(),
            label: "KBD production rollout gate".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Warn,
            summary: "shadow evidence collection has not started".into(),
            details: vec![
                "Production remains blocked; run `prometheus kbd rollout observe` from a live control plane.".into(),
            ],
            optional: false,
            actions: vec![],
        };
    }
    match RolloutTracker::open(runtime.runtime_root()).load() {
        Ok(evidence) => {
            let gate = evidence.gate();
            let production = evidence.stage == kbd_runtime::rollout::RolloutStage::Production;
            CheckResult {
                id: "control.kbd-rollout".into(),
                group: "control".into(),
                label: "KBD production rollout gate".into(),
                severity: if production {
                    Severity::Green
                } else {
                    Severity::Yellow
                },
                status: if production {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Warn
                },
                summary: if production {
                    "all staged rollout gates are complete".into()
                } else {
                    format!(
                        "{:?} is active; next promotion {}",
                        evidence.stage,
                        if gate.passed {
                            "is eligible"
                        } else {
                            "is blocked"
                        }
                    )
                },
                details: vec![
                    format!(
                        "successful days: {}; real/synthetic mutations: {}/{}",
                        gate.consecutive_successful_days,
                        gate.real_mutations,
                        gate.synthetic_replay_mutations
                    ),
                    format!(
                        "projection mismatches: {}; harnesses/devices/replicas: {}/{}/{}",
                        gate.unexplained_projection_mismatches,
                        gate.harnesses.len(),
                        gate.devices.len(),
                        gate.max_replicas
                    ),
                    if gate.failures.is_empty() {
                        "no outstanding gate failures".into()
                    } else {
                        gate.failures.join("; ")
                    },
                ],
                optional: false,
                actions: vec![],
            }
        }
        Err(error) => CheckResult {
            id: "control.kbd-rollout".into(),
            group: "control".into(),
            label: "KBD production rollout gate".into(),
            severity: Severity::Red,
            status: CheckStatus::Fail,
            summary: "rollout evidence is unreadable".into(),
            details: vec![error.to_string()],
            optional: false,
            actions: vec![],
        },
    }
}

fn read_json_for_doctor(
    path: &Path,
    label: &str,
    failures: &mut Vec<String>,
) -> Option<serde_json::Value> {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => Some(value),
            Err(error) => {
                failures.push(format!("{label} is invalid JSON: {error}"));
                None
            }
        },
        Err(error) => {
            failures.push(format!(
                "{label} is unreadable at {}: {error}",
                path.display()
            ));
            None
        }
    }
}

#[derive(Debug)]
struct HookCommand {
    executable: String,
    arguments: Vec<String>,
}

/// Codex ignores `args`, so generated hooks carry the whole invocation in a
/// single `command` string (abf0ade). A structured `command` + `args` pair is
/// still accepted. Generated arguments never contain whitespace.
fn hook_command(command: &str, args: Option<&serde_json::Value>) -> HookCommand {
    if let Some(values) = args.and_then(serde_json::Value::as_array) {
        return HookCommand {
            executable: command.to_owned(),
            arguments: values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect(),
        };
    }
    let mut parts = command.split_whitespace().map(str::to_owned);
    HookCommand {
        executable: parts.next().unwrap_or_default(),
        arguments: parts.collect(),
    }
}

fn collect_hook_commands(value: &serde_json::Value, commands: &mut Vec<HookCommand>) {
    match value {
        serde_json::Value::Object(object) => {
            if let Some(command) = object.get("command").and_then(serde_json::Value::as_str) {
                commands.push(hook_command(command, object.get("args")));
            }
            for child in object.values() {
                collect_hook_commands(child, commands);
            }
        }
        serde_json::Value::Array(array) => {
            for child in array {
                collect_hook_commands(child, commands);
            }
        }
        _ => {}
    }
}

fn validate_codex_hook_graph(
    root: &Path,
    plugin_manifest: &Path,
    expected_bundle: &str,
    expected_hook_ids: &BTreeSet<String>,
    expected_hooks_sha: &str,
    label: &str,
    failures: &mut Vec<String>,
) -> Option<String> {
    let plugin = read_json_for_doctor(
        plugin_manifest,
        &format!("{label} plugin manifest"),
        failures,
    )?;
    let version = plugin["version"].as_str().unwrap_or_default().to_string();
    let hooks_reference = match plugin["hooks"].as_str() {
        Some("./hooks/codex-hooks.json") => "hooks/codex-hooks.json",
        Some(other) => {
            failures.push(format!(
                "{label} selects {other}, not ./hooks/codex-hooks.json"
            ));
            return Some(version);
        }
        None => {
            // Codex rejects the hooks field in native plugin manifests. The
            // universal signed generation still carries the generated hook
            // graph for compatibility checks; a native Codex cache does not.
            if root.join("hooks/codex-hooks.json").is_file() {
                "hooks/codex-hooks.json"
            } else {
                return Some(version);
            }
        }
    };
    let hooks_path = root.join(hooks_reference);
    let hooks = match read_json_for_doctor(
        &hooks_path,
        &format!("{label} selected hooks manifest"),
        failures,
    ) {
        Some(hooks) => hooks,
        None => return Some(version),
    };
    let actual_sha = hash_path(&hooks_path).unwrap_or_default();
    if actual_sha != expected_hooks_sha {
        failures.push(format!(
            "{label} selected hooks differ from the generated source manifest"
        ));
    }
    let mut commands = Vec::new();
    collect_hook_commands(&hooks, &mut commands);
    if commands.len() != expected_hook_ids.len() {
        failures.push(format!(
            "{label} exposes {} hook commands; expected {}",
            commands.len(),
            expected_hook_ids.len()
        ));
    }
    let mut actual_hook_ids = BTreeSet::new();
    for (index, command) in commands.iter().enumerate() {
        let hook_id = command.arguments.get(4).map(String::as_str);
        let invalid = command.executable != "node"
            || command.arguments.len() != 7
            || command.arguments.first().map(String::as_str)
                != Some("${CLAUDE_PLUGIN_ROOT}/scripts/hook-entry.mjs")
            || command.arguments.get(1).map(String::as_str) != Some("--bundle")
            || command.arguments.get(2).map(String::as_str) != Some(expected_bundle)
            || command.arguments.get(3).map(String::as_str) != Some("--hook")
            || hook_id.is_none_or(|value| !expected_hook_ids.contains(value))
            || command.arguments.get(5).map(String::as_str) != Some("--harness")
            || command.arguments.get(6).map(String::as_str) != Some("codex")
            || command
                .arguments
                .iter()
                .any(|argument| argument.contains("/stable/") || argument.contains("/current/"));
        if let Some(hook_id) = hook_id {
            actual_hook_ids.insert(hook_id.to_owned());
        }
        if invalid {
            failures.push(format!(
                "{label} hook command {} is not pinned to bundle {expected_bundle}",
                index + 1
            ));
        }
    }
    if &actual_hook_ids != expected_hook_ids {
        failures.push(format!(
            "{label} hook identities differ from the generated hook contract"
        ));
    }
    Some(version)
}

fn check_harness_adapter_parity() -> CheckResult {
    let mut failures = Vec::new();
    let store = doctor_plugin_store();
    let current = store.join("current");
    let mut cache_observation = String::new();
    let source = std::env::var_os("PROMETHEUS_SOURCE_ROOT").map(PathBuf::from)
        .or_else(|| fs::read_to_string(store.join(".source-repo")).ok()
            .map(|value| PathBuf::from(value.trim())).filter(|p| p.is_absolute() && p.is_dir()));
    let source_root = source.as_deref().unwrap_or(&current);
    let manifest_path = if source.is_some() {
        source_root.join("dist/plugins/codex/prometheus-skill-pack/.codex-plugin/plugin.json")
    } else {
        current.join(".codex-plugin/plugin.json")
    };
    let release_path = source_root.join("shared/harnesses/generated/release-manifest.json");
    let contract_path = source_root.join("shared/harnesses/hook-contract.json");
    let release = read_json_for_doctor(&release_path, "release manifest", &mut failures);
    let contract = read_json_for_doctor(&contract_path, "hook contract", &mut failures);
    let bundle = release
        .as_ref()
        .and_then(|value| value["bundleId"].as_str())
        .unwrap_or_default()
        .to_string();
    if bundle.len() != 64
        || !bundle
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        failures.push("release manifest has no valid bundle id".into());
    }
    if release
        .as_ref()
        .and_then(|value| value["dispatcherAbi"].as_str())
        != Some("hook-runtime-v1")
    {
        failures.push("release manifest does not select hook-runtime-v1".into());
    }
    let expected_hook_ids: BTreeSet<String> = contract
        .as_ref()
        .and_then(|value| value["events"].as_array())
        .map(|events| {
            events
                .iter()
                .filter(|event| {
                    event["harnesses"].as_array().is_none_or(|harnesses| {
                        harnesses
                            .iter()
                            .any(|harness| harness.as_str() == Some("codex"))
                    })
                })
                .filter_map(|event| event["hooks"].as_array())
                .flatten()
                .filter_map(|hook| hook["id"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if expected_hook_ids.is_empty() {
        failures.push("hook contract contains no hooks".into());
    }
    let source_hooks = source_root.join("hooks/codex-hooks.json");
    let expected_hooks_sha = hash_path(&source_hooks).unwrap_or_default();
    if expected_hooks_sha.is_empty() {
        failures.push(format!("{} is unreadable", source_hooks.display()));
    }
    let source_version = validate_codex_hook_graph(
        source_root,
        &manifest_path,
        &bundle,
        &expected_hook_ids,
        &expected_hooks_sha,
        "source",
        &mut failures,
    )
    .unwrap_or_default();

    if let Ok(home) = normalize_doctor_path(&selected_doctor_home()) {
        let plugin_root = std::env::var_os("PROMETHEUS_PLUGIN_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".prometheus/plugins/prometheus-skill-pack"));
        let generations = fs::canonicalize(plugin_root.join("generations"));
        let active = fs::canonicalize(plugin_root.join("current"));
        match (generations, active) {
            (Ok(generations), Ok(active)) if active.starts_with(&generations) => {
                validate_codex_hook_graph(
                    &active,
                    &active.join(".codex-plugin/plugin.json"),
                    &bundle,
                    &expected_hook_ids,
                    &expected_hooks_sha,
                    "active immutable generation",
                    &mut failures,
                );
                let generation_manifest = read_json_for_doctor(
                    &active.join("manifest.json"),
                    "active generation receipt",
                    &mut failures,
                );
                let installed_bundle = generation_manifest
                    .as_ref()
                    .and_then(|value| value["bundleId"].as_str())
                    .unwrap_or_default();
                if installed_bundle != bundle {
                    failures.push(format!(
                        "active immutable generation is bundle {installed_bundle}, not {bundle}"
                    ));
                }
                let runner = plugin_root.join("runtime/v1/run-hook");
                let expected_runner_sha = generation_manifest
                    .as_ref()
                    .and_then(|value| value["hookRuntime"]["runnerSha256"].as_str())
                    .unwrap_or_default();
                if hash_path(&runner).as_deref() != Some(expected_runner_sha) {
                    failures.push("fixed hook runtime differs from its generation receipt".into());
                }
                match fs::canonicalize(plugin_root.join("bundles").join(&bundle)) {
                    Ok(indexed) if indexed == active => {}
                    Ok(indexed) => failures.push(format!(
                        "bundle index resolves to {}, not the active generation",
                        indexed.display()
                    )),
                    Err(error) => {
                        failures.push(format!("bundle index {bundle} is not resolvable: {error}"))
                    }
                }
            }
            (Ok(_), Ok(active)) => failures.push(format!(
                "active generation escapes the immutable store: {}",
                active.display()
            )),
            (_, Err(error)) => failures.push(format!("active generation is unavailable: {error}")),
            (Err(error), _) => failures.push(format!("generation store is unavailable: {error}")),
        }

        if source_version.is_empty() {
            failures.push("source plugin version is missing".into());
        } else if let Ok(codex_home) = effective_doctor_codex_home(&home) {
            let cache_root = codex_home
                .join("plugins/cache/prometheus-skill-pack/prometheus-skill-pack")
                .join(&source_version);
            let config_file = codex_home.join("config.toml");
            let config = match fs::read_to_string(&config_file) {
                Ok(text) => match text.parse::<toml::Value>() {
                    Ok(config) => Some(config),
                    Err(error) => { failures.push(format!("{}: {error}", config_file.display())); None }
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => { failures.push(format!("{}: {error}", config_file.display())); None }
            };
            let enabled = config.as_ref()
                .and_then(|c| c.get("plugins"))
                .and_then(|plugins| plugins.get("prometheus-skill-pack@prometheus-skill-pack"))
                .is_some_and(|plugin| plugin.get("enabled").and_then(toml::Value::as_bool) != Some(false));
            if enabled || cache_root.parent().is_some_and(Path::exists) || installed_selections(&store).is_none() {
                validate_codex_hook_graph(
                    &cache_root, &cache_root.join(".codex-plugin/plugin.json"), &bundle,
                    &expected_hook_ids, &expected_hooks_sha, "Codex native cache", &mut failures,
                );
                cache_observation = format!("Native Codex plugin cache inspected at {}", cache_root.display());
            } else {
                cache_observation = format!("Native Codex plugin absent from {} and its cache. Checked installed generation and bundle.", config_file.display());
            }
        } else {
            failures.push("effective Codex home could not be resolved".into());
        }
    } else {
        failures.push("home directory cannot be resolved".into());
    }

    CheckResult {
        id: "hooks.harness-adapters".into(),
        group: "hooks".into(),
        label: "Installed Codex hook graph".into(),
        severity: if failures.is_empty() {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if failures.is_empty() {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: if failures.is_empty() {
            format!(
                "verified {} pinned hooks across selected install surfaces",
                expected_hook_ids.len()
            )
        } else {
            format!("{} installed hook graph defect(s)", failures.len())
        },
        details: if failures.is_empty() {
            vec![
                cache_observation,
                format!("bundle: {bundle}"),
                "No selected command resolves business logic through stable or current.".into(),
            ]
        } else {
            failures
        },
        optional: false,
        actions: vec![],
    }
}

fn check_instruction_budgets() -> CheckResult {
    discovery_budget::check(&selected_doctor_home())
}

fn check_evolver_state() -> CheckResult {
    if Path::new(".evolver").exists() {
        CheckResult {
            id: "state.evolver".into(),
            group: "state".into(),
            label: "Evolver state".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: ".evolver is initialized".into(),
            details: vec![],
            optional: true,
            actions: vec![],
        }
    } else {
        CheckResult {
            id: "state.evolver".into(),
            group: "state".into(),
            label: "Evolver state".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: ".evolver is not initialized".into(),
            details: vec![
                "Evolution state is optional until an evolution cycle is started.".into(),
            ],
            optional: true,
            actions: vec![],
        }
    }
}

fn check_trace_store() -> CheckResult {
    let trace_dir = Path::new(".prometheus/traces");
    if trace_dir.exists() {
        let store = prometheus_learn::TraceStore::default_for_project(Path::new("."));
        let count = store.count_all().unwrap_or(0);
        CheckResult {
            id: "learning.trace-store".into(),
            group: "learning".into(),
            label: "Trace store".into(),
            severity: Severity::Green,
            status: CheckStatus::Pass,
            summary: format!("Trace store present with {count} trace(s)"),
            details: vec![],
            optional: true,
            actions: vec![],
        }
    } else {
        CheckResult {
            id: "learning.trace-store".into(),
            group: "learning".into(),
            label: "Trace store".into(),
            severity: Severity::Yellow,
            status: CheckStatus::Skip,
            summary: "No trace store yet".into(),
            details: vec!["Trace capture has not yet produced .prometheus/traces.".into()],
            optional: true,
            actions: vec![],
        }
    }
}

/// Managed binaries built by a plain `cargo build --release`, with the workspace each
/// is built from (relative to the repository root).
const CARGO_BUILT_BINARIES: [(&str, &str); 5] = [
    ("prometheus", "tools/prometheus-cli"),
    ("pk", "tools/prometheus-knowledge"),
    ("pk-cherry", "tools/prometheus-knowledge"),
    ("prometheus-learning-worker", "tools/prometheus-knowledge"),
    ("surreal-memory-server", "tools/surreal-memory-server"),
];

/// `prometheus-exec` is built by `scripts/build-prometheus-exec.sh`, which always
/// copies its certified output to this fixed in-repository path whatever the cargo
/// target directory is.
const PROMETHEUS_EXEC_SOURCE: &str = "crates/prometheus-exec/target/release/prometheus-exec";

/// Every managed binary with the path its freshly built copy is read from.
fn managed_binary_sources() -> Vec<(&'static str, PathBuf)> {
    CARGO_BUILT_BINARIES
        .iter()
        .map(|(name, workspace)| {
            let file_name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            (
                *name,
                cargo_paths::release_dir(Path::new(workspace)).join(file_name),
            )
        })
        .chain(std::iter::once((
            "prometheus-exec",
            PathBuf::from(PROMETHEUS_EXEC_SOURCE),
        )))
        .collect()
}

fn check_managed_binaries() -> CheckResult {
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let bin_dir = std::env::var_os("PROMETHEUS_COMMAND_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/bin"));
    let mut failures = Vec::new();
    let mut details = Vec::new();
    for (name, source) in managed_binary_sources() {
        let installed = bin_dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let executable = is_executable(&installed);
        let Some(installed_hash) = hash_path(&installed) else {
            failures.push(format!("{name} is missing from {}", bin_dir.display()));
            continue;
        };
        if !executable {
            failures.push(format!("{name} is not executable"));
            continue;
        }
        let signed = !cfg!(target_os = "macos")
            || Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&installed)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
        if !signed {
            failures.push(format!("{name} does not have a valid macOS code signature"));
        }
        match release_binaries::provenance(&home, name, &installed, &installed_hash) {
            Ok(Some(release)) => {
                details.push(format!("{name}: installed sha256 {installed_hash}; GitHub release {release}"));
                continue;
            }
            Err(error) => {
                failures.push(format!("{name}: {error}"));
                continue;
            }
            Ok(None) => {}
        }
        let source_hash = hash_path(&source).unwrap_or_else(|| "not-built".into());
        details.push(format!(
            "{name}: installed sha256 {installed_hash}; source sha256 {source_hash}; signature {}",
            if signed { "valid" } else { "invalid" }
        ));
    }
    let healthy = failures.is_empty();
    CheckResult {
        id: "binaries.manifest".into(),
        group: "binaries".into(),
        label: "Managed binary manifest".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: if healthy {
            "6/6 managed binaries are executable, hashed, and signed".into()
        } else {
            format!("{} managed binary defect(s)", failures.len())
        },
        details: if healthy { details } else { failures },
        optional: false,
        actions: vec![RepairAction {
            id: "binaries.install-binaries".into(),
            description:
                "Rebuild and reinstall the managed binaries from the pinned source checkout.".into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/install-binaries.sh --dry-run".into()),
            reason_blocked: None,
        }],
    }
}

fn check_execution_runtime(options: &DoctorOptions) -> CheckResult {
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let binary = home.join(".local/bin/prometheus-exec");
    let socket = home.join(".prometheus/run/prometheus-exec.sock");
    let state = home.join(".prometheus/exec");
    let identity = state.join("identity.json");
    let plugin_root = home.join(".prometheus/plugins/prometheus-skill-pack");
    let service = home.join("Library/LaunchAgents/ai.prometheus.exec.plist");
    let mcp_schema = PathBuf::from("docs/reference/api/prometheus-exec.mcp.json");
    let remote_queue = state.join("remote");
    let mut failures = Vec::new();
    let mut details = Vec::new();
    if !binary.is_file() {
        failures.push(format!("prometheus-exec is missing: {}", binary.display()));
    }
    if !service.is_file() {
        failures.push(format!(
            "execution service is missing: {}",
            service.display()
        ));
    }
    if failures.is_empty() {
        let mut command = Command::new(&binary);
        command
            .args(["doctor", "--socket"])
            .arg(&socket)
            .args(["--state-dir"])
            .arg(&state)
            .args(["--identity"])
            .arg(&identity)
            .args(["--plugin-root"])
            .arg(&plugin_root)
            .args(["--service-definition"])
            .arg(&service)
            .args(["--mcp-schema"])
            .arg(&mcp_schema)
            .args(["--format", "json"]);
        for exclusion in &options.exclude {
            command.args(["--exclude", exclusion]);
        }
        if remote_queue.is_dir() && !service_excluded(options, "remote-queue") {
            command.args(["--remote-queue"]).arg(&remote_queue);
        }
        match command.output() {
            Ok(output) => {
                let payload: std::result::Result<serde_json::Value, _> =
                    serde_json::from_slice(&output.stdout);
                match payload {
                    Ok(payload) => {
                        if payload["healthy"] != true {
                            failures.push("prometheus-exec doctor reported unhealthy".into());
                        }
                        if let Some(checks) = payload["checks"].as_array() {
                            details.extend(checks.iter().filter_map(|check| {
                                Some(format!(
                                    "{}: {}",
                                    check["name"].as_str()?,
                                    check["detail"].as_str()?
                                ))
                            }));
                        }
                    }
                    Err(error) => failures.push(format!(
                        "prometheus-exec doctor returned invalid JSON: {error}: {}",
                        String::from_utf8_lossy(&output.stderr)
                    )),
                }
                if !output.status.success() && failures.is_empty() {
                    failures.push(format!("prometheus-exec doctor exited {}", output.status));
                }
            }
            Err(error) => failures.push(format!("prometheus-exec doctor failed: {error}")),
        }
    }
    let healthy = failures.is_empty();
    CheckResult {
        id: "execution.runtime".into(),
        group: "execution".into(),
        label: "Prometheus Exec runtime".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: if healthy {
            "binary, service, UDS, readiness, trust, receipts, CAS, and MCP schema verify".into()
        } else {
            format!("{} execution runtime defect(s)", failures.len())
        },
        details: if healthy { details } else { failures },
        optional: false,
        actions: vec![],
    }
}

fn check_managed_services() -> CheckResult {
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let labels = [
        "ai.prometheus.surreal-memory-native",
        "ai.prometheus.pk-cherry",
        "ai.prometheus.learning-worker",
        "ai.prometheus.hooks-logrotate",
    ];
    let mut failures = Vec::new();
    let mut details = Vec::new();
    for label in labels {
        let definition = if cfg!(target_os = "macos") {
            home.join("Library/LaunchAgents")
                .join(format!("{label}.plist"))
        } else {
            home.join(".config/systemd/user")
                .join(format!("{label}.service"))
        };
        if !definition.is_file() {
            failures.push(format!(
                "missing service definition: {}",
                definition.display()
            ));
            continue;
        }
        let loaded = if cfg!(target_os = "macos") {
            let target = format!(
                "gui/{}/{}",
                command_stdout(&["id", "-u"]).unwrap_or_else(|| "0".into()),
                label
            );
            Command::new("launchctl")
                .args(["print", &target])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        } else {
            Command::new("systemctl")
                .args(["--user", "is-enabled", label])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        if loaded {
            details.push(format!("{label}: loaded from {}", definition.display()));
        } else {
            failures.push(format!("{label} is installed but not loaded"));
        }
    }
    let healthy = failures.is_empty();
    CheckResult {
        id: "services.launch-agents".into(),
        group: "services".into(),
        label: "Managed LaunchAgents".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: if healthy {
            "4/4 deterministic learning services are installed and loaded".into()
        } else {
            format!("{} managed service defect(s)", failures.len())
        },
        details: if healthy { details } else { failures },
        optional: false,
        actions: vec![RepairAction {
            id: "services.install-mcp-services".into(),
            description:
                "Reload only the managed MCP service definitions owned by this repository.".into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/install-mcp-services.sh --dry-run".into()),
            reason_blocked: None,
        }],
    }
}

fn check_learning_worker() -> CheckResult {
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let worker = home.join(".local/bin/prometheus-learning-worker");
    let loaded = learning_service_loaded();
    let healthy = worker.is_file() && loaded;
    CheckResult {
        id: "learning.worker".into(),
        group: "learning".into(),
        label: "Asynchronous learning worker".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: format!(
            "worker {}, service {}",
            if worker.is_file() {
                "installed"
            } else {
                "missing"
            },
            if loaded { "loaded" } else { "unloaded" },
        ),
        details: vec![
            format!("worker binary: {}", worker.display()),
            "queue backlog is reported separately by learning.queue".into(),
        ],
        optional: false,
        actions: vec![RepairAction {
            id: "services.install-mcp-services".into(),
            description: "Install the learning worker and reload its supervised queue service."
                .into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/install-mcp-services.sh --restart".into()),
            reason_blocked: None,
        }],
    }
}

fn learning_service_loaded() -> bool {
    let status = if cfg!(target_os = "macos") {
        let target = format!(
            "gui/{}/ai.prometheus.learning-worker",
            command_stdout(&["id", "-u"]).unwrap_or_else(|| "0".into())
        );
        Command::new("launchctl")
            .args(["print", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    } else {
        Command::new("systemctl")
            .args(["--user", "is-enabled", "ai.prometheus.learning-worker.path"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    };
    status.is_ok_and(|status| status.success())
}

fn check_hook_log_rotation() -> CheckResult {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let root = home.join(".prometheus");
    let log = root.join("hooks.log");
    let config = root.join("logrotate/prometheus-hooks.conf");
    #[cfg(unix)]
    let mode = fs::metadata(&log)
        .ok()
        .map(|metadata| metadata.permissions().mode() & 0o777);
    #[cfg(not(unix))]
    let mode: Option<u32> = None;
    let plist = home.join("Library/LaunchAgents/ai.prometheus.hooks-logrotate.plist");
    let logrotate = configured_rotation_dependency(
        &plist,
        "EnvironmentVariables.PROMETHEUS_LOGROTATE_BIN",
        &[
            "/usr/local/sbin/logrotate",
            "/opt/homebrew/opt/logrotate/sbin/logrotate",
            "/usr/sbin/logrotate",
        ],
    );
    let flock = configured_rotation_dependency(
        &plist,
        "EnvironmentVariables.PROMETHEUS_FLOCK_BIN",
        &[
            "/usr/local/bin/flock",
            "/opt/homebrew/bin/flock",
            "/usr/bin/flock",
        ],
    );
    let logrotate_ready = logrotate.as_deref().is_some_and(is_executable);
    let flock_ready = flock.as_deref().is_some_and(is_executable);
    let loaded = if cfg!(target_os = "macos") {
        let target = format!(
            "gui/{}/ai.prometheus.hooks-logrotate",
            command_stdout(&["id", "-u"]).unwrap_or_else(|| "0".into())
        );
        Command::new("launchctl")
            .args(["print", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    } else {
        Command::new("systemctl")
            .args([
                "--user",
                "is-enabled",
                "ai.prometheus.hooks-logrotate.timer",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let healthy =
        config.is_file() && loaded && mode == Some(0o600) && logrotate_ready && flock_ready;
    CheckResult {
        id: "hooks.rotation".into(),
        group: "hooks".into(),
        label: "Hook log rotation".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: format!(
            "config {}, service {}, dependencies {}, hook-log mode {}",
            if config.is_file() {
                "installed"
            } else {
                "missing"
            },
            if loaded { "loaded" } else { "unloaded" },
            if logrotate_ready && flock_ready {
                "ready"
            } else {
                "missing"
            },
            mode.map(|value| format!("{value:04o}"))
                .unwrap_or_else(|| "missing".into())
        ),
        details: vec![
            dependency_detail("logrotate", logrotate.as_deref(), logrotate_ready),
            dependency_detail("flock", flock.as_deref(), flock_ready),
            "30 daily archives, delayed compression, and writer-lock coordination are required."
                .into(),
        ],
        optional: false,
        actions: vec![RepairAction {
            id: "services.install-mcp-services".into(),
            description: "Render and load the owner-only hook rotation service.".into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/install-mcp-services.sh --restart".into()),
            reason_blocked: None,
        }],
    }
}

fn configured_rotation_dependency(plist: &Path, key: &str, fallbacks: &[&str]) -> Option<PathBuf> {
    if cfg!(target_os = "macos") && plist.is_file() {
        let output = Command::new("plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(plist)
            .output()
            .ok();
        if let Some(path) = output
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|path| PathBuf::from(path.trim()))
            .filter(|path| !path.as_os_str().is_empty())
        {
            return Some(path);
        }
    }

    fallbacks
        .iter()
        .map(PathBuf::from)
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).ok().is_some_and(|metadata| {
        if !metadata.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

fn dependency_detail(name: &str, path: Option<&Path>, ready: bool) -> String {
    format!(
        "{name}: {} ({})",
        path.map(|path| path.display().to_string())
            .unwrap_or_else(|| "not found".into()),
        if ready { "executable" } else { "missing" }
    )
}

fn check_prompt_snapshots() -> CheckResult {
    let home = crate::paths::operator_home().unwrap_or_else(|| PathBuf::from("/"));
    let root = resolve_project_root();
    let global = home.join(".prometheus/knowledge");
    let snapshots = [
        ("project", root.path.join(".prometheus/knowledge")),
        ("shared", global.join("shared")),
        ("global", global),
    ];
    let mut failures = Vec::new();
    let mut details = Vec::new();
    for (scope, knowledge_root) in snapshots {
        let snapshot_root = knowledge_root.join(".prompt-snapshots").join(scope);
        let pointer = snapshot_root.join("current");
        let generation = fs::read_to_string(&pointer)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| {
                value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        match generation {
            Some(generation)
                if snapshot_root
                    .join("generations")
                    .join(format!("{generation}.json"))
                    .is_file() =>
            {
                details.push(format!("{scope}: committed generation {generation}"));
            }
            _ => failures.push(format!(
                "{scope}: no valid committed snapshot at {}",
                pointer.display()
            )),
        }
    }
    let healthy = failures.is_empty();
    let mut lines = vec![format!(
        "project root: {} (from {})",
        root.path.display(),
        root.source
    )];
    if !healthy {
        lines.extend(worktree_hint(&root, &failures));
    }
    CheckResult {
        id: "learning.snapshots".into(),
        group: "learning".into(),
        label: "Immutable prompt snapshots".into(),
        severity: if healthy {
            Severity::Green
        } else {
            Severity::Red
        },
        status: if healthy {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        summary: if healthy {
            "project/shared/global committed snapshot pointers are valid".into()
        } else {
            format!("{} prompt snapshot defect(s)", failures.len())
        },
        details: {
            lines.extend(if healthy { details } else { failures });
            lines
        },
        optional: false,
        actions: vec![RepairAction {
            id: "manual.publish-prompt-snapshots".into(),
            description: "Publish project, shared, and global snapshots with `pk snapshot`.".into(),
            safe: false,
            reversible: true,
            dry_run_only: false,
            command_hint: Some(
                "pk snapshot --scope project --scope shared; pk snapshot --scope global".into(),
            ),
            reason_blocked: Some(
                "Snapshot publication requires an explicit knowledge-root choice.".into(),
            ),
        }],
    }
}

/// When the project snapshot is missing and the doctor is looking at a linked
/// worktree, publishing here would create a second, divergent knowledge store.
fn worktree_hint(root: &ProjectRoot, failures: &[String]) -> Option<String> {
    let main = root.main_worktree.as_ref()?;
    if !failures
        .iter()
        .any(|failure| failure.starts_with("project:"))
    {
        return None;
    }
    Some(format!(
        "{} is a linked worktree of {}; do not run `pk snapshot` here (it would create a divergent project store). Publish in the main worktree, or run doctor with PROMETHEUS_PROJECT_ROOT={}",
        root.path.display(),
        main.display(),
        main.display()
    ))
}

fn check_managed_mcp() -> CheckResult {
    CheckResult {
        id: "mcp.config".into(),
        group: "mcp".into(),
        label: "Managed MCP configuration".into(),
        severity: Severity::Yellow,
        status: CheckStatus::Skip,
        summary: "MCP reconciliation checks are not implemented yet".into(),
        details: vec!["Doctor registry now reserves the mcp group for declarative client config verification.".into()],
        optional: true,
        actions: vec![RepairAction {
            id: "mcp.configure-all-tools".into(),
            description: "Reconcile only the managed MCP sections for supported client tools.".into(),
            safe: true,
            reversible: true,
            dry_run_only: false,
            command_hint: Some("bash scripts/configure-mcp-all-tools.sh --dry-run".into()),
            reason_blocked: None,
        }],
    }
}

fn check_managed_hooks() -> CheckResult {
    let home = selected_doctor_home();
    let plugin_root = doctor_plugin_store();
    let active = plugin_root.join("current");
    let targets = installed_selections(&plugin_root)
        .map(|selections| selections.into_iter().flat_map(|s| s.targets).collect::<BTreeSet<_>>()
            .into_iter().collect::<Vec<_>>().join(","))
        .unwrap_or_else(|| "all".to_owned());
    let output = Command::new("node")
        .arg(crate::paths::for_child_process(&active.join("scripts/install-plugin-generation.js")))
        .arg("--targets")
        .arg(&targets)
        .arg("--verify")
        .arg("--source-root")
        .arg(crate::paths::for_child_process(&active))
        .arg("--plugin-root")
        .arg(crate::paths::for_child_process(&plugin_root))
        .arg("--home")
        .arg(crate::paths::for_child_process(&home))
        .output();
    let generation = output
        .as_ref()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout.clone()).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| value.len() == 64);
    let healthy = generation.is_some();
    CheckResult {
        id: "hooks.lifecycle".into(),
        group: "hooks".into(),
        label: "Lifecycle hooks".into(),
        severity: if healthy { Severity::Green } else { Severity::Red },
        status: if healthy { CheckStatus::Pass } else { CheckStatus::Fail },
        summary: generation
            .as_ref()
            .map(|generation| format!("active generation {generation} passed manifest, dispatcher and target verification ({targets})"))
            .unwrap_or_else(|| "active plugin generation verification failed".into()),
        details: if healthy {
            vec![format!("plugin root: {}", plugin_root.display())]
        } else {
            vec![output
                .ok()
                .and_then(|output| String::from_utf8(output.stderr).ok())
                .filter(|stderr| !stderr.trim().is_empty())
                .unwrap_or_else(|| "plugin verifier did not return a certified generation".into())]
        },
        optional: false,
        actions: vec![RepairAction {
            id: "manual.review-hooks".into(),
            description: "Review hook ownership and payload integrity before any automatic replacement.".into(),
            safe: false,
            reversible: false,
            dry_run_only: false,
            command_hint: None,
            reason_blocked: Some(
                "Doctor must not overwrite unknown hook customizations or local user workflow hooks."
                    .into(),
            ),
        }],
    }
}

#[cfg(test)]
mod kbd_control_tests {
    use super::{kbd_control_response_failure, kbd_control_unreachable};

    #[test]
    fn unreachable_diagnostics_name_the_discovered_endpoint_not_a_specific_service() {
        let result = kbd_control_unreachable(anyhow::anyhow!("socket unavailable"));

        assert!(result.label.contains("discovered control endpoint"));
        assert!(!result.label.to_lowercase().contains("sovereign"));
        assert!(result.summary.contains("discovered but is not answering"));
        assert!(result
            .details
            .iter()
            .any(|detail| detail.contains("not a standalone service")));
    }

    #[test]
    fn reachable_http_failure_is_not_reported_as_transport_unreachable() {
        let result = kbd_control_response_failure("503 Service Unavailable", "initializing");

        assert!(result
            .summary
            .contains("discovered control endpoint answered"));
        assert!(result.summary.contains("503 Service Unavailable"));
        assert!(!result.summary.contains("is not answering"));
    }
}
