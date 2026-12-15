use kbd_runtime::{registry::ProjectRegistry, EventKind, Runtime, RuntimeError, WorkStatus};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// A gate command that exists and succeeds on every platform: the CLI under test
/// printing its version. Shell utilities such as `/usr/bin/true` do not exist on
/// Windows.
const SUCCEEDING_GATE_COMMAND: &str = env!("CARGO_BIN_EXE_prometheus");

struct KbdFixture {
    _temp: TempDir,
    project_root: PathBuf,
    data_root: PathBuf,
    device_key: PathBuf,
    runtime: Runtime,
}

impl KbdFixture {
    fn registered_but_uninitialized() -> Self {
        let temp = tempfile::tempdir().expect("create fixture root");
        let project_root = temp.path().join("project");
        let data_root = temp.path().join("data");
        let phase_root = project_root.join(".kbd-orchestrator/phases/legacy-phase");
        fs::create_dir_all(&phase_root).expect("create legacy phase directory");
        fs::write(
            project_root.join(".kbd-orchestrator/current-waypoint.json"),
            r#"{
                "phase":"legacy-phase",
                "status":"execute_ready",
                "planRevision":7,
                "exactNextCommand":"prometheus kbd stage enter --phase legacy-phase --id assess"
            }"#,
        )
        .expect("write legacy waypoint");
        fs::write(
            phase_root.join("progress.json"),
            r#"{
                "phase":"legacy-phase",
                "title":"Legacy phase",
                "changes":[
                    {"id":"change-1","title":"First change","status":"PENDING"}
                ]
            }"#,
        )
        .expect("write legacy phase progress");

        let key_runtime = Runtime::open(temp.path().join("key-runtime"));
        key_runtime
            .device_signer()
            .expect("create isolated signing key");
        let device_key = key_runtime.runtime_root().join("device-key.json");

        let runtime = Runtime::open_canonical_at(&project_root, &data_root)
            .expect("register canonical project without initializing a run");
        assert!(runtime_is_uninitialized(&runtime));

        Self {
            _temp: temp,
            project_root,
            data_root,
            device_key,
            runtime,
        }
    }

    fn registered_without_legacy_phase() -> Self {
        let temp = tempfile::tempdir().expect("create fixture root");
        let project_root = temp.path().join("project");
        let data_root = temp.path().join("data");
        fs::create_dir_all(project_root.join(".kbd-orchestrator"))
            .expect("create empty KBD directory");

        let key_runtime = Runtime::open(temp.path().join("key-runtime"));
        key_runtime
            .device_signer()
            .expect("create isolated signing key");
        let device_key = key_runtime.runtime_root().join("device-key.json");

        let runtime = Runtime::open_canonical_at(&project_root, &data_root)
            .expect("register canonical project without initializing a run");
        assert!(runtime_is_uninitialized(&runtime));

        Self {
            _temp: temp,
            project_root,
            data_root,
            device_key,
            runtime,
        }
    }

    fn command(&self, args: &[&str]) -> Output {
        let binary = std::env::var_os("PROMETHEUS_CLI_TEST_BINARY")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_prometheus").into());
        Command::new(binary)
            .current_dir(&self.project_root)
            .env("PROMETHEUS_DATA_DIR", &self.data_root)
            .env("PROMETHEUS_DEVICE_KEY_FILE", &self.device_key)
            .env("PROMETHEUS_CONTROL_ENDPOINT", "http://127.0.0.1:1")
            .env("PROMETHEUS_HARNESS", "cli-integration-test")
            .args(["kbd", "--path", path_str(&self.project_root)])
            .args(args)
            .output()
            .expect("run prometheus kbd command")
    }
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("fixture path must be UTF-8")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn runtime_is_uninitialized(runtime: &Runtime) -> bool {
    matches!(runtime.replay(), Ok(state) if state.revision == 0)
        || matches!(runtime.replay(), Err(RuntimeError::NotInitialized))
}

#[test]
fn projects_prune_missing_enforces_apply_authority_and_reports_human_and_json_evidence() {
    let fixture = KbdFixture::registered_without_legacy_phase();
    let stale_checkout = fixture._temp.path().join("stale-checkout");
    fs::create_dir_all(stale_checkout.join(".prometheus"))
        .expect("create stale checkout manifest directory");
    fs::copy(
        fixture.project_root.join(".prometheus/project.json"),
        stale_checkout.join(".prometheus/project.json"),
    )
    .expect("copy declared project identity");

    let registry = ProjectRegistry::open_at(&fixture.data_root);
    let stale = registry
        .register_existing(&stale_checkout)
        .expect("register checkout that will become stale");
    let registry_before = fs::read(registry.registry_path()).expect("read registry before prune");
    fs::remove_dir_all(&stale_checkout).expect("remove registered checkout");

    let invalid_apply = fixture.command(&["projects", "--apply"]);
    assert!(!invalid_apply.status.success());
    assert!(stderr(&invalid_apply).contains("--prune-missing"));
    assert_eq!(
        fs::read(registry.registry_path()).expect("read registry after rejected apply"),
        registry_before
    );

    let human_dry_run = fixture.command(&["projects", "--prune-missing"]);
    assert!(human_dry_run.status.success(), "{}", stderr(&human_dry_run));
    let human_dry_run = stdout(&human_dry_run);
    assert!(human_dry_run.contains("Registry prune dry run"));
    assert!(human_dry_run.contains("Candidates: 1"));
    assert!(human_dry_run.contains(&stale.path));
    assert!(human_dry_run.contains("Removed: 0"));
    assert!(human_dry_run.contains("--prune-missing --apply"));
    assert_eq!(
        fs::read(registry.registry_path()).expect("read registry after human dry run"),
        registry_before
    );

    let json_dry_run = fixture.command(&["projects", "--prune-missing", "--json"]);
    assert!(json_dry_run.status.success(), "{}", stderr(&json_dry_run));
    let json_dry_run: serde_json::Value =
        serde_json::from_slice(&json_dry_run.stdout).expect("parse dry-run report");
    assert_eq!(json_dry_run["applyRequested"], false);
    assert_eq!(json_dry_run["applied"], false);
    assert_eq!(json_dry_run["candidates"][0]["path"], stale.path);
    assert_eq!(json_dry_run["removed"].as_array().unwrap().len(), 0);

    let json_apply = fixture.command(&["projects", "--prune-missing", "--apply", "--json"]);
    assert!(json_apply.status.success(), "{}", stderr(&json_apply));
    let json_apply: serde_json::Value =
        serde_json::from_slice(&json_apply.stdout).expect("parse apply report");
    assert_eq!(json_apply["applyRequested"], true);
    assert_eq!(json_apply["applied"], true);
    assert_eq!(json_apply["removed"][0]["path"], stale.path);
    for field in ["backupPath", "backupSha256", "checksumPath", "receiptPath"] {
        assert!(
            json_apply[field]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "missing apply evidence field {field}"
        );
    }
    assert!(Path::new(json_apply["backupPath"].as_str().unwrap()).is_file());
    assert!(Path::new(json_apply["checksumPath"].as_str().unwrap()).is_file());
    assert!(Path::new(json_apply["receiptPath"].as_str().unwrap()).is_file());

    let repeated_human_apply = fixture.command(&["projects", "--prune-missing", "--apply"]);
    assert!(
        repeated_human_apply.status.success(),
        "{}",
        stderr(&repeated_human_apply)
    );
    let repeated_human_apply = stdout(&repeated_human_apply);
    assert!(repeated_human_apply.contains("Registry prune apply"));
    assert!(repeated_human_apply.contains("Candidates: 0"));
    assert!(repeated_human_apply.contains("Removed: 0"));
    assert!(repeated_human_apply.contains("No registry changes were required."));
}

#[test]
fn first_typed_mutation_initializes_and_imports_registered_legacy_project_once() {
    let fixture = KbdFixture::registered_but_uninitialized();

    let human_status = fixture.command(&["status"]);
    assert!(human_status.status.success(), "{}", stderr(&human_status));
    assert!(stdout(&human_status).contains("first typed mutation initializes automatically"));
    assert!(!stdout(&human_status).contains("migrate --apply"));

    let json_status = fixture.command(&["status", "--json"]);
    assert!(json_status.status.success(), "{}", stderr(&json_status));
    let status: serde_json::Value =
        serde_json::from_slice(&json_status.stdout).expect("parse status JSON");
    assert_eq!(status["runtimeInitialized"], false);
    assert_eq!(status["initializationRequired"], true);
    assert_eq!(
        status["runtimePath"].as_str(),
        Some(path_str(fixture.runtime.runtime_root()))
    );
    assert!(runtime_is_uninitialized(&fixture.runtime));

    let first = fixture.command(&[
        "stage",
        "enter",
        "--command-id",
        "first-stage-enter",
        "--phase",
        "legacy-phase",
        "--id",
        "assess",
        "--title",
        "Assess",
        "--sequence",
        "1",
    ]);
    assert!(
        first.status.success(),
        "first mutation failed\nstdout:\n{}\nstderr:\n{}",
        stdout(&first),
        stderr(&first)
    );
    assert!(
        !stderr(&first).contains("control plane"),
        "ordinary typed mutations must not probe or warn about the optional control plane: {}",
        stderr(&first)
    );

    let after_first = fixture.runtime.replay().expect("replay first mutation");
    assert_eq!(after_first.revision, 3);
    assert_eq!(after_first.plan_revision, 7);
    assert_eq!(
        after_first.exact_next_work.as_deref(),
        Some("prometheus kbd stage enter --phase legacy-phase --id assess")
    );
    assert!(after_first.run_id.starts_with("legacy-phase-"));
    assert_eq!(
        after_first.phases["legacy-phase"].stages["assess"].status,
        WorkStatus::InProgress
    );

    let first_run_id = after_first.run_id.clone();
    let second = fixture.command(&[
        "stage",
        "transition",
        "--command-id",
        "complete-assess",
        "--phase",
        "legacy-phase",
        "--id",
        "assess",
        "--status",
        "complete",
    ]);
    assert!(second.status.success(), "{}", stderr(&second));
    assert!(
        !stderr(&second).contains("control plane"),
        "successive local mutations must remain daemon-free: {}",
        stderr(&second)
    );

    let after_second = fixture.runtime.replay().expect("replay second mutation");
    assert_eq!(after_second.revision, 4);
    assert_eq!(after_second.run_id, first_run_id);
    assert_eq!(
        fixture
            .runtime
            .events()
            .expect("read events")
            .iter()
            .filter(|event| matches!(event.kind, EventKind::RunInitialized { .. }))
            .count(),
        1
    );

    let rejected = fixture.command(&[
        "stage",
        "enter",
        "--command-id",
        "duplicate-stage-enter",
        "--phase",
        "legacy-phase",
        "--id",
        "assess",
        "--title",
        "Assess again",
        "--sequence",
        "2",
    ]);
    assert!(
        !rejected.status.success(),
        "rejected typed mutation must exit nonzero; stdout:\n{}",
        stdout(&rejected)
    );
    assert!(!stdout(&rejected).contains("committedLocally"));
    let after_rejection = fixture.runtime.replay().expect("replay after rejection");
    assert_eq!(after_rejection.revision, 4);
    assert!(!after_rejection
        .command_revisions
        .contains_key("duplicate-stage-enter"));
}

#[test]
fn initialization_failure_names_the_canonical_runtime_path() {
    let fixture = KbdFixture::registered_but_uninitialized();
    fs::remove_file(&fixture.device_key).expect("remove isolated signing key");

    let failed = fixture.command(&[
        "stage",
        "enter",
        "--command-id",
        "missing-key-stage-enter",
        "--phase",
        "legacy-phase",
        "--id",
        "assess",
        "--title",
        "Assess",
    ]);

    assert!(!failed.status.success());
    assert!(
        stderr(&failed).contains(path_str(fixture.runtime.runtime_root())),
        "initialization failure omitted runtime path\nstderr:\n{}",
        stderr(&failed)
    );
    assert!(runtime_is_uninitialized(&fixture.runtime));
}

#[test]
fn first_typed_mutation_without_legacy_phase_creates_one_ready_run() {
    let fixture = KbdFixture::registered_without_legacy_phase();

    let first = fixture.command(&[
        "phase",
        "create",
        "--command-id",
        "first-phase-create",
        "--id",
        "first-phase",
        "--title",
        "First phase",
    ]);

    assert!(
        first.status.success(),
        "first mutation failed\nstdout:\n{}\nstderr:\n{}",
        stdout(&first),
        stderr(&first)
    );
    let state = fixture.runtime.replay().expect("replay first mutation");
    assert_eq!(state.revision, 2);
    assert_eq!(state.lifecycle, kbd_runtime::LifecycleState::Ready);
    assert!(state.phases.contains_key("first-phase"));
    assert_eq!(
        fixture
            .runtime
            .events()
            .expect("read events")
            .iter()
            .filter(|event| matches!(event.kind, EventKind::RunInitialized { .. }))
            .count(),
        1
    );
}

fn require_success(output: &Output, operation: &str) {
    assert!(
        output.status.success(),
        "{operation} failed\nstdout:\n{}\nstderr:\n{}",
        stdout(output),
        stderr(output)
    );
}

fn create_receipt_fixture() -> KbdFixture {
    let fixture = KbdFixture::registered_without_legacy_phase();
    require_success(
        &fixture.command(&[
            "phase",
            "create",
            "--command-id",
            "receipt-phase-create",
            "--id",
            "receipt-phase",
            "--title",
            "Receipt phase",
        ]),
        "create phase",
    );
    require_success(
        &fixture.command(&[
            "phase",
            "activate",
            "--command-id",
            "receipt-phase-activate",
            "--id",
            "receipt-phase",
        ]),
        "activate phase",
    );
    require_success(
        &fixture.command(&[
            "phase",
            "transition",
            "--command-id",
            "receipt-phase-start",
            "--id",
            "receipt-phase",
            "--status",
            "in-progress",
        ]),
        "start phase",
    );
    require_success(
        &fixture.command(&[
            "change",
            "register",
            "--command-id",
            "receipt-change-register",
            "--phase",
            "receipt-phase",
            "--id",
            "receipt-change",
            "--title",
            "Receipt change",
            "--sequence",
            "1",
        ]),
        "register change",
    );
    require_success(
        &fixture.command(&[
            "task",
            "register",
            "--command-id",
            "receipt-task-register",
            "--phase",
            "receipt-phase",
            "--change",
            "receipt-change",
            "--id",
            "task-1",
            "--title",
            "Canonical integration task",
            "--sequence",
            "1",
        ]),
        "register task",
    );
    fixture
}

#[test]
fn boundary_receipts_projection_repair_and_gate_receipts_complete_end_to_end() {
    let fixture = create_receipt_fixture();

    let before_precommit = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "Canonical integration task",
        "--json",
        "--repair-projections",
        "--precommit",
    ]);
    require_success(&before_precommit, "precommit task start");
    let revision_before_start = fixture.runtime.replay().expect("replay precommit").revision;

    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "receipt-task-start",
            "--phase",
            "receipt-phase",
            "--change",
            "receipt-change",
            "--id",
            "task-1",
            "--status",
            "in-progress",
        ]),
        "start task",
    );
    let before = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "Canonical integration task",
        "--json",
        "--repair-projections",
    ]);
    require_success(&before, "record task start receipt");
    let before_json: serde_json::Value =
        serde_json::from_slice(&before.stdout).expect("parse start receipt JSON");
    assert!(matches!(
        before_json["outcome"].as_str(),
        Some("pass" | "repaired")
    ));
    assert_eq!(
        before_json["exactSignal"],
        "Starting task 1 out of 1: Canonical integration task"
    );
    assert!(before_json["authoritativeRevision"].as_u64().unwrap() > revision_before_start);
    assert_eq!(
        fixture.runtime.replay().unwrap().boundary_obligations.len(),
        1
    );

    let after_precommit = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "after",
        "--subject",
        "Canonical integration task",
        "--json",
        "--repair-projections",
        "--precommit",
    ]);
    require_success(&after_precommit, "precommit task completion");
    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "receipt-task-complete",
            "--phase",
            "receipt-phase",
            "--change",
            "receipt-change",
            "--id",
            "task-1",
            "--status",
            "complete",
        ]),
        "complete task",
    );

    fs::write(
        fixture
            .project_root
            .join(".kbd-orchestrator/current-waypoint.json"),
        "{}\n",
    )
    .expect("corrupt compatibility projection");
    let source_revision = fixture.runtime.replay().unwrap().revision;
    let after = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "after",
        "--subject",
        "Canonical integration task",
        "--json",
        "--repair-projections",
    ]);
    require_success(&after, "record completion receipt and repair projection");
    let after_json: serde_json::Value =
        serde_json::from_slice(&after.stdout).expect("parse completion receipt JSON");
    assert_eq!(after_json["outcome"], "repaired");
    assert_eq!(after_json["sourceRevision"], source_revision);
    assert_eq!(after_json["authoritativeRevision"], source_revision + 1);
    assert_eq!(
        after_json["exactSignal"],
        "Completed task 1 out of 1: Canonical integration task"
    );
    assert!(fixture
        .runtime
        .replay()
        .unwrap()
        .boundary_obligations
        .is_empty());

    require_success(
        &fixture.command(&[
            "gate",
            "run",
            "--kind",
            "integration",
            "--scope",
            "receipt-phase",
            "--",
            SUCCEEDING_GATE_COMMAND,
            "--version",
        ]),
        "run integration gate",
    );
    require_success(
        &fixture.command(&[
            "gate",
            "run",
            "--kind",
            "certification",
            "--scope",
            "receipt-phase",
            "--",
            SUCCEEDING_GATE_COMMAND,
            "--version",
        ]),
        "run certification gate",
    );
    let state = fixture.runtime.replay().expect("replay certified state");
    assert!(state.active_gates.is_empty());
    assert!(state.latest_gate_receipts.values().any(|receipt| {
        receipt.kind == kbd_runtime::GateKind::Integration
            && receipt.outcome == kbd_runtime::GateOutcome::Passed
    }));
    assert!(state.latest_gate_receipts.values().any(|receipt| {
        receipt.kind == kbd_runtime::GateKind::Certification
            && receipt.outcome == kbd_runtime::GateOutcome::Passed
    }));
}

#[test]
fn duplicate_missing_and_rust_contention_boundaries_fail_closed() {
    let fixture = create_receipt_fixture();
    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "blocked-task-start",
            "--phase",
            "receipt-phase",
            "--change",
            "receipt-change",
            "--id",
            "task-1",
            "--status",
            "in-progress",
        ]),
        "start blocked task fixture",
    );
    let missing = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "after",
        "--subject",
        "task-1",
        "--json",
        "--repair-projections",
    ]);
    assert!(!missing.status.success());
    let after_missing = fixture.runtime.replay().expect("replay missing boundary");
    assert!(after_missing.boundary_obligations.is_empty());
    assert_eq!(
        after_missing.phases["receipt-phase"].changes["receipt-change"].tasks["task-1"].status,
        WorkStatus::InProgress
    );
    assert!(after_missing
        .blockers
        .values()
        .any(|blocker| !blocker.resolved));

    let before = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "task-1",
        "--json",
        "--repair-projections",
    ]);
    require_success(&before, "record first start boundary");
    let duplicate = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "task-1",
        "--json",
        "--repair-projections",
    ]);
    assert!(!duplicate.status.success());
    assert_eq!(
        fixture
            .runtime
            .replay()
            .expect("replay duplicate boundary")
            .boundary_obligations
            .len(),
        1
    );

    let rust_gate = fixture.command(&[
        "gate",
        "run",
        "--kind",
        "compiler-check",
        "--scope",
        "receipt-change",
        "--",
        "cargo",
        "--version",
    ]);
    assert!(!rust_gate.status.success());
    assert!(stdout(&rust_gate).contains("another Cargo/rustc process is active"));
    let state = fixture.runtime.replay().expect("replay blocked Rust gate");
    assert!(state.active_gates.is_empty());
    assert!(state.latest_gate_receipts.values().any(|receipt| {
        receipt.kind == kbd_runtime::GateKind::CompilerCheck
            && receipt.outcome == kbd_runtime::GateOutcome::Blocked
    }));
}

#[test]
fn ambiguous_signed_authority_writes_only_an_atomic_recovery_receipt() {
    let fixture = create_receipt_fixture();
    let journal_path = fixture.runtime.events_path();
    let journal_before = fs::read(&journal_path).expect("read signed journal");
    let document_path = fixture
        .runtime
        .project_document()
        .expect("canonical project document")
        .path();
    fs::write(&document_path, b"not-a-loro-project-document")
        .expect("corrupt canonical project document");

    let evaluation = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "task-1",
        "--json",
        "--precommit",
        "--repair-projections",
    ]);
    assert!(!evaluation.status.success());
    assert_eq!(
        fs::read(&journal_path).expect("reread signed journal"),
        journal_before,
        "ambiguous authority must not mutate the canonical journal"
    );

    let recovery_root = fixture
        .project_root
        .join(".kbd-orchestrator/recovery/bottleneck");
    let receipts = fs::read_dir(&recovery_root)
        .expect("recovery receipt directory")
        .collect::<Result<Vec<_>, _>>()
        .expect("read recovery receipts");
    assert_eq!(receipts.len(), 1);
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(receipts[0].path()).expect("read recovery receipt"))
            .expect("parse recovery receipt");
    assert_eq!(receipt["outcome"], "blocked");
    assert_eq!(receipt["canonicalMutation"], false);
    assert!(fs::read_dir(recovery_root).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with('.')));
}

#[test]
fn canonical_position_survives_task_advancement_child_exit_and_restart() {
    let fixture = KbdFixture::registered_without_legacy_phase();
    for (id, title, parent) in [
        ("root-phase", "Root phase", None),
        ("child-phase", "Child phase", Some("root-phase")),
    ] {
        let mut args = vec![
            "phase",
            "create",
            "--command-id",
            if parent.is_some() {
                "continuity-child-create"
            } else {
                "continuity-root-create"
            },
            "--id",
            id,
            "--title",
            title,
        ];
        if let Some(parent) = parent {
            args.extend(["--parent", parent]);
        }
        require_success(&fixture.command(&args), "create continuity phase");
    }
    require_success(
        &fixture.command(&[
            "phase",
            "activate",
            "--command-id",
            "continuity-child-activate",
            "--id",
            "child-phase",
            "--ancestor",
            "root-phase",
            "--exact-next-work",
            "/kbd-apply change-a",
        ]),
        "activate child phase",
    );
    require_success(
        &fixture.command(&[
            "phase",
            "transition",
            "--command-id",
            "continuity-child-start",
            "--id",
            "child-phase",
            "--status",
            "in-progress",
        ]),
        "start child phase",
    );

    for (change, sequence) in [("change-a", "1"), ("change-b", "2")] {
        require_success(
            &fixture.command(&[
                "change",
                "register",
                "--command-id",
                &format!("continuity-register-{change}"),
                "--phase",
                "child-phase",
                "--id",
                change,
                "--title",
                &format!("Change {change}"),
                "--sequence",
                sequence,
            ]),
            "register continuity change",
        );
        require_success(
            &fixture.command(&[
                "task",
                "register",
                "--command-id",
                &format!("continuity-task-{change}"),
                "--phase",
                "child-phase",
                "--change",
                change,
                "--id",
                "1",
                "--title",
                "Repeated task title",
                "--sequence",
                "1",
            ]),
            "register repeated task identity",
        );
    }

    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "change",
            "--edge",
            "before",
            "--subject",
            "change-a",
            "--json",
            "--repair-projections",
            "--precommit",
        ]),
        "precommit change start",
    );
    let start_precommit = fixture.command(&[
        "guard",
        "evaluate",
        "--boundary",
        "task",
        "--edge",
        "before",
        "--subject",
        "change-a/1",
        "--json",
        "--repair-projections",
        "--precommit",
    ]);
    require_success(&start_precommit, "precommit qualified repeated task");
    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "continuity-task-a-start",
            "--phase",
            "child-phase",
            "--change",
            "change-a",
            "--id",
            "1",
            "--status",
            "in-progress",
        ]),
        "start first repeated task",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "change",
            "--edge",
            "before",
            "--subject",
            "change-a",
            "--json",
            "--repair-projections",
        ]),
        "record change start",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "task",
            "--edge",
            "before",
            "--subject",
            "change-a/1",
            "--json",
            "--repair-projections",
        ]),
        "record qualified repeated task start",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "task",
            "--edge",
            "after",
            "--subject",
            "change-a/1",
            "--json",
            "--repair-projections",
            "--precommit",
        ]),
        "precommit qualified repeated task completion",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "change",
            "--edge",
            "after",
            "--subject",
            "change-a",
            "--json",
            "--repair-projections",
            "--precommit",
        ]),
        "precommit change completion",
    );
    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "continuity-task-a-complete",
            "--phase",
            "child-phase",
            "--change",
            "change-a",
            "--id",
            "1",
            "--status",
            "complete",
        ]),
        "complete first repeated task",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "task",
            "--edge",
            "after",
            "--subject",
            "change-a/1",
            "--json",
            "--repair-projections",
        ]),
        "record qualified repeated task completion",
    );
    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "change",
            "--edge",
            "after",
            "--subject",
            "change-a",
            "--json",
            "--repair-projections",
        ]),
        "record change completion",
    );
    assert!(fixture
        .runtime
        .replay()
        .expect("replay completed change boundary")
        .latest_boundary_receipts
        .values()
        .any(|receipt| {
            receipt.boundary == kbd_runtime::BoundaryKind::Change
                && receipt.change_id.as_deref() == Some("change-a")
                && receipt.edge == kbd_runtime::BoundaryEdge::After
        }));

    let restarted = fixture.command(&["status", "--json"]);
    require_success(&restarted, "read canonical position after CLI restart");
    let restarted: serde_json::Value =
        serde_json::from_slice(&restarted.stdout).expect("parse restarted status");
    assert_eq!(
        restarted["activePath"]["phasePath"],
        serde_json::json!(["root-phase", "child-phase"])
    );
    assert_eq!(restarted["activePath"]["changeId"], "change-b");
    assert_eq!(restarted["activePath"]["taskId"], "1");
    assert_eq!(restarted["exactNextWork"], "/kbd-apply change-a");

    let waypoint_path = fixture
        .project_root
        .join(".kbd-orchestrator/current-waypoint.json");
    let waypoint: serde_json::Value =
        serde_json::from_slice(&fs::read(&waypoint_path).expect("read waypoint"))
            .expect("parse waypoint");
    assert_eq!(waypoint["activePhase"], "child-phase");
    assert_eq!(waypoint["parentPhase"], "root-phase");
    assert_eq!(waypoint["nextChange"], "change-b");
    assert_eq!(waypoint["nextTask"], "1");
    assert_eq!(waypoint["exactNextCommand"], "/kbd-apply change-a");
    let reminder = fs::read_to_string(
        fixture
            .project_root
            .join(".kbd-orchestrator/position-reminder.txt"),
    )
    .expect("read position reminder");
    assert!(reminder.contains("root-phase › child-phase"), "{reminder}");
    assert!(
        reminder.contains("Next work: change change-b, task 1"),
        "{reminder}"
    );

    require_success(
        &fixture.command(&[
            "phase",
            "activate",
            "--command-id",
            "continuity-exit-child",
            "--id",
            "root-phase",
            "--exact-next-work",
            "/kbd-status",
        ]),
        "reset active path to top-level phase",
    );
    let exited = fixture.runtime.replay().expect("replay child exit");
    assert_eq!(exited.active_path.phase_path, vec!["root-phase"]);
    assert_eq!(exited.active_path.change_id, None);
    assert_eq!(exited.active_path.task_id, None);

    require_success(
        &fixture.command(&[
            "phase",
            "activate",
            "--command-id",
            "continuity-resume-child",
            "--id",
            "child-phase",
            "--ancestor",
            "root-phase",
            "--exact-next-work",
            "/kbd-status",
        ]),
        "resume child phase",
    );
    let resumed_human = fixture.command(&["status"]);
    require_success(&resumed_human, "render resumed human status");
    let rendered = stdout(&resumed_human);
    assert!(
        rendered.contains("Position: root-phase › child-phase › change-b › 1"),
        "{rendered}"
    );
    assert!(
        rendered.contains("Next work: change change-b, task 1"),
        "{rendered}"
    );
    assert!(
        rendered.contains("Operator note: /kbd-status"),
        "{rendered}"
    );

    require_success(
        &fixture.command(&[
            "guard",
            "evaluate",
            "--boundary",
            "task",
            "--edge",
            "before",
            "--subject",
            "change-b:1",
            "--json",
            "--repair-projections",
            "--precommit",
        ]),
        "resolve colon-qualified repeated task",
    );
    for (status, command_id) in [
        ("in-progress", "continuity-task-b-start"),
        ("complete", "continuity-task-b-complete"),
    ] {
        require_success(
            &fixture.command(&[
                "task",
                "transition",
                "--command-id",
                command_id,
                "--phase",
                "child-phase",
                "--change",
                "change-b",
                "--id",
                "1",
                "--status",
                status,
            ]),
            "transition second repeated task without receipt",
        );
    }
    require_success(
        &fixture.command(&[
            "gate",
            "run",
            "--kind",
            "integration",
            "--scope",
            "child-phase",
            "--",
            SUCCEEDING_GATE_COMMAND,
            "--version",
        ]),
        "record integration gate before certification",
    );
    let certification = fixture.command(&[
        "gate",
        "run",
        "--kind",
        "certification",
        "--scope",
        "child-phase",
        "--",
        SUCCEEDING_GATE_COMMAND,
        "--version",
    ]);
    assert!(!certification.status.success());
    assert!(
        format!("{}{}", stdout(&certification), stderr(&certification))
            .contains("completed task change-b/1 has no valid kbd-apply receipt")
    );
}

/// Issue #256: the opt-in is reachable through the shipped CLI. A phase
/// created with `--outcome-first` records its outcome, `change register
/// --depends-on` records the dependency, and the projected waypoint selects
/// the independent pending change ahead of the blocked one.
#[test]
fn outcome_first_phase_and_dependencies_are_reachable_through_the_cli() {
    let fixture = KbdFixture::registered_without_legacy_phase();
    let outcome = "An operator can export a signed report from the CLI";
    require_success(
        &fixture.command(&[
            "phase",
            "create",
            "--command-id",
            "outcome-phase-create",
            "--id",
            "outcome-phase",
            "--title",
            "Outcome phase",
            "--outcome-first",
            "--outcome",
            outcome,
        ]),
        "create outcome-first phase",
    );
    require_success(
        &fixture.command(&[
            "phase",
            "activate",
            "--command-id",
            "outcome-phase-activate",
            "--id",
            "outcome-phase",
        ]),
        "activate phase",
    );
    require_success(
        &fixture.command(&[
            "phase",
            "transition",
            "--command-id",
            "outcome-phase-start",
            "--id",
            "outcome-phase",
            "--status",
            "in-progress",
        ]),
        "start phase",
    );
    for (sequence, id, depends_on) in [
        ("1", "change-a", None),
        ("2", "change-b", None),
        ("3", "change-c", Some("change-a")),
    ] {
        let command_id = format!("register-{id}");
        let mut args = vec![
            "change",
            "register",
            "--command-id",
            command_id.as_str(),
            "--phase",
            "outcome-phase",
            "--id",
            id,
            "--title",
            id,
            "--sequence",
            sequence,
        ];
        if let Some(dependency) = depends_on {
            args.extend(["--depends-on", dependency]);
        }
        require_success(&fixture.command(&args), "register change");
        let task_command_id = format!("register-{id}-task");
        require_success(
            &fixture.command(&[
                "task",
                "register",
                "--command-id",
                task_command_id.as_str(),
                "--phase",
                "outcome-phase",
                "--change",
                id,
                "--id",
                "1",
                "--title",
                "Build it",
                "--sequence",
                "1",
            ]),
            "register task",
        );
    }

    // A dependency that names no registered change is refused.
    let refused = fixture.command(&[
        "change",
        "register",
        "--command-id",
        "register-change-d",
        "--phase",
        "outcome-phase",
        "--id",
        "change-d",
        "--title",
        "change-d",
        "--sequence",
        "4",
        "--depends-on",
        "change-missing",
    ]);
    assert!(
        !refused.status.success(),
        "an unknown dependency must be refused\nstdout:\n{}",
        stdout(&refused)
    );
    assert!(stderr(&refused).contains("change-missing"));

    require_success(
        &fixture.command(&[
            "task",
            "transition",
            "--command-id",
            "block-change-a",
            "--phase",
            "outcome-phase",
            "--change",
            "change-a",
            "--id",
            "1",
            "--status",
            "blocked",
        ]),
        "block change-a",
    );

    let waypoint: serde_json::Value = serde_json::from_slice(
        &fs::read(
            fixture
                .project_root
                .join(".kbd-orchestrator/current-waypoint.json"),
        )
        .expect("read waypoint"),
    )
    .expect("parse waypoint");
    assert_eq!(waypoint["outcomeFirst"], true);
    assert_eq!(waypoint["outcome"], outcome);
    assert_eq!(waypoint["nextChange"], "change-b");
    assert_eq!(waypoint["nextAuthorizedAction"], "change change-b, task 1");
    assert_eq!(waypoint["blockedChanges"][0]["id"], "change-a");

    let reminder = fs::read_to_string(
        fixture
            .project_root
            .join(".kbd-orchestrator/position-reminder.txt"),
    )
    .expect("read reminder");
    assert!(reminder.contains(&format!("Outcome: {outcome}")));
    assert!(reminder.contains("Blocked, not selected: change-a"));

    let state = fixture.runtime.replay().expect("replay canonical state");
    assert!(state.phases["outcome-phase"].outcome_first);
    assert_eq!(
        state.phases["outcome-phase"].changes["change-c"].depends_on,
        vec!["change-a".to_string()]
    );
    assert!(!state.phases["outcome-phase"]
        .changes
        .contains_key("change-d"));
}

/// Issue #256: `guard advise` is reachable from the shipped binary, reports a
/// repeated blocker recorded with `blocker record --fingerprint`, and appends
/// nothing to the journal.
#[test]
fn guard_advise_reports_a_repeated_blocker_and_writes_nothing() {
    let fixture = KbdFixture::registered_without_legacy_phase();
    for attempt in ["pin-1", "pin-2"] {
        let command_id = format!("record-{attempt}");
        require_success(
            &fixture.command(&[
                "blocker",
                "record",
                "--command-id",
                command_id.as_str(),
                "--id",
                attempt,
                "--summary",
                "Release pin does not match the built binary",
                "--fingerprint",
                "setup:release-pin-mismatch",
                "--class",
                "setup",
                "--evidence",
                "logs/pin-check.txt",
            ]),
            "record fingerprinted blocker",
        );
    }
    require_success(
        &fixture.command(&[
            "blocker",
            "record",
            "--command-id",
            "record-wait",
            "--id",
            "wait-1",
            "--summary",
            "Waiting for owner approval",
            "--fingerprint",
            "approval:boundary-run",
            "--class",
            "approval-wait",
        ]),
        "record approval wait",
    );

    let status = |label: &str| -> serde_json::Value {
        let output = fixture.command(&["status", "--json"]);
        require_success(&output, label);
        serde_json::from_slice(&output.stdout).expect("parse status JSON")
    };
    let before = status("read status before advice");
    assert_eq!(
        before["blockers"]["pin-1"]["fingerprint"],
        "setup:release-pin-mismatch"
    );
    assert_eq!(before["blockers"]["pin-1"]["class"], "setup");
    assert_eq!(before["blockers"]["pin-1"]["evidenceRef"], "logs/pin-check.txt");

    let advised = fixture.command(&["guard", "advise", "--json"]);
    require_success(&advised, "read advisory recommendations");
    let advice: serde_json::Value =
        serde_json::from_slice(&advised.stdout).expect("parse advice JSON");
    assert_eq!(advice["advisory"], true);
    assert_eq!(advice["revision"], before["revision"]);
    let recommendations = advice["recommendations"].as_array().expect("recommendations");
    assert_eq!(recommendations.len(), 1, "{advice:#}");
    assert_eq!(recommendations[0]["kind"], "setup-repair");
    assert_eq!(recommendations[0]["attempts"], 2);
    assert_eq!(advice["waiting"][0]["blockerId"], "wait-1");

    let human = fixture.command(&["guard", "advise"]);
    require_success(&human, "render advisory recommendations");
    assert!(stdout(&human).contains("RECOMMEND setup-repair for setup:release-pin-mismatch"));
    assert!(stdout(&human).contains("WAITING wait-1"));

    let after = status("read status after advice");
    assert_eq!(after["revision"], before["revision"], "advice appends no event");
    assert_eq!(after["blockers"], before["blockers"]);
    assert_eq!(after["phases"], before["phases"]);
}
