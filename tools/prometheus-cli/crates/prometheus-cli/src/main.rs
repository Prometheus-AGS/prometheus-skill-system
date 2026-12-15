use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::collections::BTreeMap;
use std::path::PathBuf;

mod commands;
mod host;
mod paths;

#[derive(Parser)]
#[command(name = "prometheus")]
#[command(
    about = "Self-improving skill execution engine — manage, optimize, and learn from AI skills"
)]
#[command(version)]
#[command(propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Install skills from a GitHub repository or local path
    Install {
        /// GitHub repo (user/repo) or local path
        source: String,
        /// Target specific platform(s) — comma-separated
        #[arg(short, long)]
        agent: Option<String>,
        /// Install to project scope instead of global
        #[arg(long)]
        local: bool,
        /// Copy files instead of creating symlinks
        #[arg(long)]
        no_symlink: bool,
        /// Install as plugin (preserve full repo structure)
        #[arg(long)]
        plugin: bool,
    },

    /// Remove installed skills
    Uninstall {
        /// Skill name to remove
        name: String,
        /// Target specific platform(s)
        #[arg(short, long)]
        agent: Option<String>,
    },

    /// List installed skills
    List {
        /// Show all scopes
        #[arg(long)]
        all: bool,
        /// Show only global skills
        #[arg(long)]
        global: bool,
        /// Show only project skills
        #[arg(long)]
        project: bool,
        /// Verbose output with symlink targets
        #[arg(short, long)]
        verbose: bool,
    },

    /// Search GitHub for skill repositories
    Search {
        /// Search query
        query: String,
        /// Maximum results
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },

    /// Security audit of installed skills
    Audit {
        /// Path to scan (default: all installed skills)
        #[arg(short, long)]
        path: Option<String>,
    },

    /// Verify skill integrity against Skills.lock checksums
    Verify {
        /// Update checksums instead of checking
        #[arg(long)]
        update: bool,
    },

    /// Health check — verify directories, platforms, connectivity
    Doctor {
        /// Emit machine-readable JSON output
        #[arg(long)]
        json: bool,
        /// Restrict output to a specific check id or group
        #[arg(long)]
        check: Option<String>,
        /// Exclude a check id, group, or managed service scope (repeatable)
        #[arg(long)]
        exclude: Vec<String>,
        /// Plan or apply safe repairs
        #[arg(long, conflicts_with = "refresh")]
        fix: bool,
        /// Refresh managed binaries, services, and catalogs from pinned source
        #[arg(long)]
        refresh: bool,
        /// Show the repair or refresh plan without mutating
        #[arg(long)]
        dry_run: bool,
        /// Suppress prompts for safe reversible actions
        #[arg(long)]
        yes: bool,
    },

    /// Show current status: Skills.toml, KBD waypoint, evolver state
    Status {
        /// Project path
        #[arg(short, long, default_value = ".")]
        path: String,
    },

    /// Read and validate the open integration contract (docs/integration-contract.md)
    Contract {
        /// Project path
        #[arg(short, long, default_value = ".")]
        path: String,
        #[command(subcommand)]
        action: ContractAction,
    },

    /// Control and audit the canonical KBD runtime
    Kbd {
        /// Project path (walks upward to find .kbd-orchestrator)
        #[arg(short, long, default_value = ".")]
        path: String,
        #[command(subcommand)]
        action: KbdAction,
    },

    /// Evaluate and budget the portable skill instruction plane
    Skill {
        /// Skill tree to inspect
        #[arg(long, default_value = "skills")]
        path: String,
        #[command(subcommand)]
        action: SkillAction,
    },

    /// Generate skills from source code repositories
    Generate {
        /// Path to source code
        path: String,
        /// Target language filter
        #[arg(short, long)]
        language: Option<String>,
    },

    /// Validate skills against agentskills.io specification
    Validate {
        /// Specific skill path (default: all)
        path: Option<String>,
    },

    /// Build Kustomize overlay and validate output
    Build {
        /// Service name
        #[arg(short, long)]
        service: String,
        /// Target overlay (e.g., gke-prod)
        #[arg(short, long)]
        overlay: String,
        /// GitOps root directory
        #[arg(long, default_value = "./gitops")]
        gitops_path: String,
    },

    /// Query surreal-memory server
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },

    /// Trigger an iterative evolution cycle
    Evolve {
        /// Evolution name for cross-session retrieval
        name: String,
        /// Domain (software, business, product, etc.)
        #[arg(short, long, default_value = "software")]
        domain: String,
        /// Specific phase to run
        #[arg(short, long)]
        phase: Option<String>,
    },

    /// Run the self-learning pipeline on execution traces
    Learn {
        /// Capture current session traces from all detected platforms
        #[arg(long)]
        capture_session: bool,
        /// Seed traces from Claude Code session history (curated import)
        #[arg(long)]
        seed: bool,
        /// Compile traces into knowledge wiki
        #[arg(long)]
        compile: bool,
        /// Run lint on compiled knowledge
        #[arg(long)]
        lint: bool,
        /// Dry run — show what would happen without writing
        #[arg(long)]
        dry_run: bool,
    },

    /// Inspect the durable Karpathy learning queue and worker
    Learning {
        #[command(subcommand)]
        action: LearningAction,
    },

    /// Optimize a skill's prompts using dspy-rs
    Optimize {
        /// Path to the skill directory
        skill: String,
        /// Minimum trace count required
        #[arg(long, default_value = "10")]
        min_traces: usize,
        /// Dry run — show optimization plan without applying
        #[arg(long)]
        dry_run: bool,
    },

    /// Manage Cedar governance policies
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },

    /// Detect and correct sycophantic patterns
    Sycophancy {
        #[command(subcommand)]
        action: SycophancyAction,
    },

    /// Detect machine setup gaps and interactively install missing components
    Setup {
        /// Include managed local background services (the KBD control plane remains disabled)
        #[arg(long)]
        full: bool,
        /// Assume yes to all install prompts (CI/automation mode)
        #[arg(long)]
        non_interactive: bool,
        /// Show what would be installed without executing
        #[arg(long)]
        dry_run: bool,
        /// Report status only — no install prompts
        #[arg(long)]
        check: bool,
        /// Force rebuild of all binary components from source (implies --non-interactive)
        #[arg(long)]
        rebuild: bool,
    },
}

#[derive(Subcommand)]
enum ContractAction {
    /// Print the contract version, the discovered control endpoint, and the service manifest
    Show {
        /// Emit JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate a connected skill package declaration (skill-package.json)
    Validate {
        /// Path to the declaration
        file: String,
    },
}

#[derive(Subcommand)]
enum PolicyAction {
    /// Display currently loaded Cedar policies
    Show,
    /// Validate Cedar policy syntax
    Validate,
    /// Check a specific mutation against current policies
    Check {
        /// Agent ID
        #[arg(short, long, default_value = "pmpo-optimizer")]
        agent: String,
        /// Operation: skill.mutate, skill.generate, skill.promote, trace.capture
        #[arg(short, long)]
        operation: String,
        /// Skill ID
        #[arg(short, long)]
        skill: String,
        /// Environment: development, staging, production
        #[arg(short, long, default_value = "development")]
        environment: String,
    },
}

#[derive(Subcommand)]
enum SycophancyAction {
    /// Detect sycophantic patterns in a file
    Detect {
        /// File to scan (use "-" for stdin)
        file: String,
        /// Strictness level
        #[arg(short, long, default_value = "standard")]
        strictness: String,
    },
    /// Return numeric sycophancy score only (0.0-1.0)
    Score {
        /// File to scan (use "-" for stdin)
        file: String,
    },
    /// Detect patterns and provide correction guidance
    Correct {
        /// File to correct (use "-" for stdin)
        file: String,
        /// Strictness level
        #[arg(short, long, default_value = "standard")]
        strictness: String,
    },
}

#[derive(Subcommand)]
enum SkillAction {
    /// Validate Agent Skills frontmatter, limits, duplicate names, and collisions
    Lint {
        #[arg(long)]
        json: bool,
    },
    /// Measure discovery inventory against a captured harness character budget
    Budget {
        #[arg(long)]
        harness: String,
        #[arg(long)]
        budget_chars: Option<usize>,
        #[arg(long)]
        json: bool,
    },
    /// Validate or grade the critical-skill activation corpus
    Eval {
        #[arg(long)]
        harness: String,
        #[arg(long, default_value = "evals/skill-activation/critical-30.json")]
        corpus: String,
        #[arg(long)]
        trace: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum KbdAction {
    /// Show lifecycle, revision, plan, checkpoint, and workflow state
    Status {
        #[arg(long)]
        json: bool,
        /// Read only from the configured Companion endpoint
        #[arg(long)]
        receiver_only: bool,
    },
    /// List all registered projects and replicas on this machine
    Projects {
        #[arg(long)]
        json: bool,
        /// Inventory registrations whose checkout path no longer exists
        #[arg(long)]
        prune_missing: bool,
        /// Apply missing-registration pruning after a locked re-evaluation
        #[arg(long, requires = "prune_missing")]
        apply: bool,
    },
    /// Register a checkout that already declares .prometheus/project.json
    Register { path: String },
    /// List replicas for a project UUID (defaults to the current project)
    Replicas {
        #[arg(long)]
        project_id: Option<String>,
        /// Recheck locking for the current checkout, or the named replica of this project
        #[arg(long)]
        reprobe: bool,
        #[arg(long, requires = "reprobe")]
        replica: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Adopt an existing checkout into a registered project identity
    Adopt {
        path: String,
        #[arg(long = "into")]
        into_project_id: String,
        /// Apply after printing the same evidence returned by dry-run
        #[arg(long)]
        apply: bool,
    },
    /// List deterministic CRDT conflicts and their candidate events
    Conflicts {
        #[arg(long)]
        json: bool,
    },
    /// Append an operator-signed conflict adjudication
    Resolve {
        conflict_id: String,
        #[arg(long = "winner")]
        winner_event_id: String,
        #[arg(long)]
        reason: String,
    },
    /// Inspect or mutate CRDT work claims
    Claim {
        #[command(subcommand)]
        action: KbdClaimAction,
    },
    /// Inspect or record parent-owned Git submodule pins
    Submodules {
        /// Scan gitlinks and append signed pin events to the parent project
        #[arg(long)]
        scan: bool,
        #[arg(long)]
        json: bool,
    },
    /// Start a successor run after the current run reaches a terminal lifecycle
    Run {
        #[command(subcommand)]
        action: KbdRunAction,
    },
    /// Gracefully checkpoint and pause the run
    Pause {
        #[arg(long)]
        reason: String,
    },
    /// Record a course correction as a new immutable plan revision
    Revise {
        #[arg(long)]
        reason: String,
        #[arg(long)]
        exact_next_work: Option<String>,
    },
    /// Resume a paused run at a validated plan revision
    Resume {
        #[arg(long)]
        plan_revision: Option<u64>,
    },
    /// Gracefully terminate the run
    Cancel {
        #[arg(long)]
        reason: String,
    },
    /// Show immutable events
    Audit {
        #[arg(long)]
        since: Option<String>,
        #[arg(long)]
        json: bool,
        /// Export the full converged chain to refs/heads/audit/kbd without checkout
        #[arg(long, conflicts_with_all = ["since", "json"])]
        export_git: bool,
        /// Read only from the configured Companion endpoint
        #[arg(long, conflicts_with = "export_git")]
        receiver_only: bool,
    },
    /// Follow new events until interrupted
    Watch {
        /// Resume after this signed event ID, excluding the cursor event itself
        #[arg(long)]
        after_event: Option<String>,
        /// Read only from the configured Companion endpoint
        #[arg(long)]
        receiver_only: bool,
    },
    /// Inventory/apply legacy state, or migrate phase projections without events
    Migrate {
        #[arg(long, conflicts_with = "apply")]
        check: bool,
        #[arg(long)]
        apply: bool,
        /// Adopt matching unmarked projections or archive originals; no state import
        #[arg(long, conflicts_with_all = ["check", "apply"])]
        projections: bool,
        /// Read-only projection inventory: no startup, recovery, locks or writes
        #[arg(long, requires = "projections", conflicts_with_all = ["check", "apply"])]
        dry_run: bool,
    },
    /// Record shadow/canary evidence and enforce promotion thresholds
    Rollout {
        #[command(subcommand)]
        action: KbdRolloutAction,
    },
    /// Evaluate canonical task, phase, and change boundaries
    Guard {
        #[command(subcommand)]
        action: KbdGuardAction,
    },
    /// Run a compiler, integration, or certification gate with signed receipts
    Gate {
        #[command(subcommand)]
        action: KbdGateAction,
    },
    /// Submit evidence for a single adopted scenario
    Evidence {
        #[command(subcommand)]
        action: KbdEvidenceAction,
    },
    /// Inspect or authorize a canonical validation scope
    Validation {
        #[command(subcommand)]
        action: KbdValidationAction,
    },
    /// Create, activate, or transition a canonical phase
    Phase {
        #[command(subcommand)]
        action: KbdPhaseAction,
    },
    /// Enter or transition a canonical stage
    Stage {
        #[command(subcommand)]
        action: KbdStageAction,
    },
    /// Register or transition a canonical change
    Change {
        #[command(subcommand)]
        action: KbdChangeAction,
    },
    /// Register or transition a canonical task
    Task {
        #[command(subcommand)]
        action: KbdTaskAction,
    },
    /// Set an independent completion dimension
    Completion {
        #[command(subcommand)]
        action: KbdCompletionAction,
    },
    /// Record an immutable architectural or plan decision
    Decision {
        #[command(subcommand)]
        action: KbdDecisionAction,
    },
    /// Record or clear a blocker
    Blocker {
        #[command(subcommand)]
        action: KbdBlockerAction,
    },
    /// Share this machine's key, or enroll teammates' devices and co-operators
    Device {
        #[command(subcommand)]
        action: commands::kbd::DeviceAction,
    },
}

#[derive(Clone, clap::ValueEnum)]
enum KbdBoundaryKind {
    Task,
    Change,
    Phase,
}

impl From<KbdBoundaryKind> for kbd_runtime::BoundaryKind {
    fn from(value: KbdBoundaryKind) -> Self {
        match value {
            KbdBoundaryKind::Task => Self::Task,
            KbdBoundaryKind::Change => Self::Change,
            KbdBoundaryKind::Phase => Self::Phase,
        }
    }
}

#[derive(Clone, clap::ValueEnum)]
enum KbdBoundaryEdge {
    Before,
    After,
}

impl From<KbdBoundaryEdge> for kbd_runtime::BoundaryEdge {
    fn from(value: KbdBoundaryEdge) -> Self {
        match value {
            KbdBoundaryEdge::Before => Self::Before,
            KbdBoundaryEdge::After => Self::After,
        }
    }
}

#[derive(Clone, clap::ValueEnum)]
enum KbdGateKind {
    CompilerCheck,
    Integration,
    Certification,
}

impl From<KbdGateKind> for kbd_runtime::GateKind {
    fn from(value: KbdGateKind) -> Self {
        match value {
            KbdGateKind::CompilerCheck => Self::CompilerCheck,
            KbdGateKind::Integration => Self::Integration,
            KbdGateKind::Certification => Self::Certification,
        }
    }
}

#[derive(Subcommand)]
enum KbdGuardAction {
    /// Read advisory recommendations for repeated blockers (writes nothing)
    Advise {
        #[arg(long)]
        json: bool,
    },
    /// Evaluate one precommit or postcommit lifecycle boundary
    Evaluate {
        #[arg(long, value_enum)]
        boundary: KbdBoundaryKind,
        #[arg(long, value_enum)]
        edge: KbdBoundaryEdge,
        #[arg(long)]
        subject: String,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        repair_projections: bool,
        #[arg(long, hide = true)]
        precommit: bool,
    },
}

#[derive(Subcommand)]
enum KbdGateAction {
    /// Run argv directly and record a signed gate start and finish
    Run {
        #[arg(long, value_enum)]
        kind: KbdGateKind,
        #[arg(long)]
        scope: String,
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Record a blocked finish for a gate whose runner never reported back
    Settle {
        #[arg(long)]
        id: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        observed_disposition: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum KbdValidationAction {
    /// Read validation mode, focused grants, and the exact current membership digest
    Inspect,
    /// Read one focused grant, its current binding and receipts for one prepared root
    InspectFocus {
        #[arg(long)]
        phase: String,
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        prepared_root: PathBuf,
        #[arg(long)]
        position: u32,
    },
    /// Freeze the current run inventory under operator authority
    Freeze {
        #[arg(long)]
        membership_sha256: String,
        #[arg(long)]
        reason: String,
    },
    /// Admit a detached operator-signed grant for one existing validation
    AuthorizeFocus {
        #[arg(long)]
        authorization: PathBuf,
        #[arg(long)]
        signature: PathBuf,
    },
    /// Authorize one corrected focused packet after an independently attested setup failure
    RecoverFocus {
        #[arg(long)]
        authorization: PathBuf,
        #[arg(long)]
        signature: PathBuf,
    },
}

#[derive(Subcommand)]
enum KbdRunAction {
    /// Start one causally ordered successor run
    Start {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        exact_next_work: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, clap::ValueEnum)]
enum KbdClaimMode {
    Shared,
    Exclusive,
}

impl From<KbdClaimMode> for kbd_runtime::ClaimMode {
    fn from(value: KbdClaimMode) -> Self {
        match value {
            KbdClaimMode::Shared => Self::Shared,
            KbdClaimMode::Exclusive => Self::Exclusive,
        }
    }
}

#[derive(Subcommand)]
enum KbdClaimAction {
    /// List claims and any claim conflicts
    List {
        #[arg(long)]
        json: bool,
    },
    /// Acquire a shared or exclusive work-scope claim
    Acquire {
        scope: String,
        #[arg(long, value_enum, default_value = "exclusive")]
        mode: KbdClaimMode,
        #[arg(long, default_value_t = 900)]
        ttl: u64,
        #[arg(long)]
        holder: Option<String>,
        /// Reuse this ID when retrying this claim acquisition
        #[arg(long)]
        command_id: Option<String>,
    },
    /// Renew a claim with a larger monotonic token
    Renew {
        claim_id: String,
        #[arg(long, default_value_t = 900)]
        ttl: u64,
    },
    /// Release a claim
    Release { claim_id: String },
}

#[derive(Subcommand)]
enum KbdRolloutAction {
    /// Show the current rollout stage and next promotion gate
    Status,
    /// Add one idempotent, non-authoritative observation
    Observe {
        #[arg(long)]
        observation_id: String,
        #[arg(long)]
        observed_at: Option<String>,
        #[arg(long, default_value_t = 0)]
        real_mutations: u64,
        #[arg(long, default_value_t = 0)]
        synthetic_replay_mutations: u64,
        #[arg(long, default_value_t = 0)]
        unexplained_projection_mismatches: u64,
        #[arg(long)]
        harness: Option<String>,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value_t = 1)]
        replicas: u64,
        #[arg(long)]
        failed: bool,
    },
    /// Advance only when every acceptance threshold for the current stage passes
    Promote,
}

#[derive(clap::Args, Clone)]
struct KbdMutationArgs {
    #[arg(long)]
    command_id: String,
}

#[derive(Clone, clap::ValueEnum)]
enum KbdWorkStatus {
    Pending,
    InProgress,
    Blocked,
    Complete,
    Cancelled,
}

impl From<KbdWorkStatus> for kbd_runtime::WorkStatus {
    fn from(value: KbdWorkStatus) -> Self {
        match value {
            KbdWorkStatus::Pending => Self::Pending,
            KbdWorkStatus::InProgress => Self::InProgress,
            KbdWorkStatus::Blocked => Self::Blocked,
            KbdWorkStatus::Complete => Self::Complete,
            KbdWorkStatus::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Clone, clap::ValueEnum)]
enum KbdCompletionDimension {
    Implementation,
    Evidence,
    Certification,
    Publication,
}

impl From<KbdCompletionDimension> for kbd_runtime::CompletionDimension {
    fn from(value: KbdCompletionDimension) -> Self {
        match value {
            KbdCompletionDimension::Implementation => Self::Implementation,
            KbdCompletionDimension::Evidence => Self::Evidence,
            KbdCompletionDimension::Certification => Self::Certification,
            KbdCompletionDimension::Publication => Self::Publication,
        }
    }
}

#[derive(Subcommand)]
enum KbdEvidenceAction {
    /// Sign the designated reviewer's observation after inspecting the attempt
    Attest {
        #[arg(long)]
        phase: String,
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        receipt: String,
        #[arg(long)]
        observation_file: PathBuf,
    },
    /// Admit one immutable execution receipt against its adopted behavior
    Admit {
        #[arg(long)]
        phase: String,
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        receipt: String,
        #[arg(long)]
        expected_revision: u64,
        /// Advisory narrative; omitted from the signed admission request
        #[arg(long)]
        summary: Option<String>,
        /// Optional signed observation from the adopted subjective reviewer
        #[arg(long)]
        reviewer_judgment: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum KbdPhaseAction {
    Create {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long)]
        title: String,
        #[arg(long)]
        parent: Option<String>,
        /// Opt in: scope the phase to one useful outcome. Resume then prefers
        /// eligible pending work over blocked work. Existing phases are unaffected.
        #[arg(long)]
        outcome_first: bool,
        /// One-line statement of the user outcome the phase must prove.
        #[arg(long, requires = "outcome_first")]
        outcome: Option<String>,
    },
    Activate {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long = "ancestor")]
        ancestors: Vec<String>,
        #[arg(long)]
        exact_next_work: Option<String>,
    },
    Transition {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long, value_enum)]
        status: KbdWorkStatus,
    },
    /// Bind the phase to its adopted contract digest; a changed digest needs a
    /// signed amend-contract manifest
    BindContract {
        /// Optional; must equal the identity-derived id when given
        #[arg(long)]
        command_id: Option<String>,
        #[arg(long)]
        id: String,
        #[arg(long)]
        contract_path: String,
        #[arg(long)]
        contract_digest: String,
        /// Per-scenario digest as ID=SHA256 (repeat for every adopted scenario)
        #[arg(long = "scenario-digest", required = true)]
        scenario_digests: Vec<String>,
        #[arg(long)]
        plan_revision: u64,
        #[arg(long)]
        adoption_decision: String,
        #[arg(long)]
        amendment: Option<PathBuf>,
        #[arg(long)]
        signature: Option<PathBuf>,
    },
    /// Query current blockers and the next authorized action without dispatch
    Readiness {
        #[arg(long)]
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Record the canonical phase disposition from boundary evidence
    Close {
        #[arg(long)]
        command_id: Option<String>,
        #[arg(long)]
        id: String,
        #[arg(long)]
        evidence_file: Option<PathBuf>,
        #[arg(long, requires = "signature", conflicts_with = "evidence_file")]
        manifest: Option<PathBuf>,
        #[arg(long, requires = "manifest")]
        signature: Option<PathBuf>,
        #[arg(long, value_enum)]
        disposition: KbdPhaseDisposition,
        /// Revision observed by the caller of a journal-backed scenario close
        #[arg(long)]
        expected_revision: Option<u64>,
        /// Cumulative budget consumption for journal-backed closure (repeatable KEY=VALUE)
        #[arg(long = "budget")]
        budgets: Vec<String>,
        #[arg(long)]
        reason_code: Option<String>,
    },
    /// Validate an unsigned operator-exit manifest against current evidence before signing
    ValidateExit {
        #[arg(long)]
        id: String,
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Print the canonical phase disposition, including operator-decided terminal outcomes
    Disposition {
        #[arg(long)]
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Successor phases start only from a closed phase under signed authority
    Successor {
        #[command(subcommand)]
        action: KbdSuccessorAction,
    },
}

#[derive(Subcommand)]
enum KbdSuccessorAction {
    Start {
        #[arg(long)]
        command_id: Option<String>,
        #[arg(long)]
        predecessor: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long)]
        exact_next_work: Option<String>,
        #[arg(long)]
        authorization: PathBuf,
        #[arg(long)]
        signature: PathBuf,
    },
}

#[derive(Clone, clap::ValueEnum)]
enum KbdPhaseDisposition {
    Superseded,
    Pass,
    Fail,
    Blocked,
}

impl From<KbdPhaseDisposition> for kbd_runtime::PhaseDisposition {
    fn from(value: KbdPhaseDisposition) -> Self {
        match value {
            KbdPhaseDisposition::Superseded => Self::Superseded,
            KbdPhaseDisposition::Pass => Self::Pass,
            KbdPhaseDisposition::Fail => Self::Fail,
            KbdPhaseDisposition::Blocked => Self::Blocked,
        }
    }
}

#[derive(Subcommand)]
enum KbdStageAction {
    Enter {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value_t = 0)]
        sequence: u64,
    },
    Transition {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        id: String,
        #[arg(long, value_enum)]
        status: KbdWorkStatus,
    },
}

#[derive(Subcommand)]
enum KbdChangeAction {
    /// Inspect map keys, embedded identities and exact source digests without repair.
    InspectIdentity {
        #[arg(long)]
        phase: String,
    },
    /// Explicit signed repair of damaged canonical change identities.
    RepairIdentity {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        resolution_file: std::path::PathBuf,
        #[arg(long)]
        reason: String,
    },
    Register {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value_t = 0)]
        sequence: u64,
        /// Change ids in the same phase that must be complete first. Used by
        /// resume only in a phase created with `--outcome-first`.
        #[arg(long = "depends-on")]
        depends_on: Vec<String>,
    },
    Transition {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        id: String,
        #[arg(long, value_enum)]
        status: KbdWorkStatus,
    },
}

#[derive(Subcommand)]
enum KbdTaskAction {
    Register {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        change: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value_t = 0)]
        sequence: u64,
    },
    Transition {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        change: String,
        #[arg(long)]
        id: String,
        #[arg(long, value_enum)]
        status: KbdWorkStatus,
        #[arg(long)]
        summary: Option<String>,
    },
    /// Record an already-delivered handoff against a passing sealed phase.
    ReconcileCompleted {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        phase: String,
        #[arg(long)]
        change: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        approval: std::path::PathBuf,
        #[arg(long)]
        signature: std::path::PathBuf,
    },
}

#[derive(Subcommand)]
enum KbdCompletionAction {
    Set {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long, value_enum)]
        dimension: KbdCompletionDimension,
        #[arg(long)]
        completed: u64,
        #[arg(long)]
        total: u64,
        #[arg(long, value_enum)]
        status: KbdWorkStatus,
        #[arg(long)]
        summary: Option<String>,
        #[arg(long)]
        blocker: Vec<String>,
    },
}

#[derive(Subcommand)]
enum KbdDecisionAction {
    Record {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        supersedes: Option<String>,
    },
}

#[derive(Clone, clap::ValueEnum)]
enum KbdBlockerClass {
    Product,
    Setup,
    Measurement,
    Authority,
    ApprovalWait,
    ResourceWait,
}

impl From<KbdBlockerClass> for kbd_runtime::BlockerClass {
    fn from(value: KbdBlockerClass) -> Self {
        match value {
            KbdBlockerClass::Product => Self::Product,
            KbdBlockerClass::Setup => Self::Setup,
            KbdBlockerClass::Measurement => Self::Measurement,
            KbdBlockerClass::Authority => Self::Authority,
            KbdBlockerClass::ApprovalWait => Self::ApprovalWait,
            KbdBlockerClass::ResourceWait => Self::ResourceWait,
        }
    }
}

#[derive(Subcommand)]
enum KbdBlockerAction {
    Record {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long)]
        summary: String,
        /// Stable identity of the underlying problem, shared by repeat attempts
        #[arg(long)]
        fingerprint: Option<String>,
        #[arg(long, value_enum)]
        class: Option<KbdBlockerClass>,
        /// Reference to the evidence this attempt produced
        #[arg(long)]
        evidence: Option<String>,
    },
    Clear {
        #[command(flatten)]
        mutation: KbdMutationArgs,
        #[arg(long)]
        id: String,
        #[arg(long)]
        resolution: String,
    },
}

#[derive(Subcommand)]
enum MemoryAction {
    /// Check server health
    Ping,
    /// Show entity and memory stats
    Stats,
    /// Search the knowledge graph
    Search {
        /// Search query
        query: String,
        /// Filter by entity type
        #[arg(short, long)]
        r#type: Option<String>,
    },
    /// Install surreal-memory server
    Install {
        /// Dry run — show what would happen
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum LearningAction {
    /// Show queue, retry, dead-letter, and memory-delivery status
    Status {
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

/// Stack for the thread that drives the CLI's top-level future. `run` polls one
/// state machine spanning every subcommand on its calling thread; Windows gives
/// the process main thread 1 MiB, where Linux gives 8 MiB, and debug builds
/// overflow the smaller stack. Running on an explicit 8 MiB thread gives every
/// platform the same headroom.
const CLI_STACK_BYTES: usize = 8 * 1024 * 1024;

fn main() -> Result<()> {
    if let Some(code) = host::launch_if_needed()? {
        std::process::exit(code);
    }
    let cli = std::thread::Builder::new()
        .name("prometheus-cli".into())
        .stack_size(CLI_STACK_BYTES)
        .spawn(run)
        .context("cannot start the CLI thread")?;
    match cli.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

#[tokio::main]
async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Install {
            source,
            agent,
            local,
            no_symlink,
            plugin,
        } => commands::install::run(&source, agent.as_deref(), local, no_symlink, plugin).await,
        Commands::Uninstall { name, agent } => commands::uninstall::run(&name, agent.as_deref()),
        Commands::List {
            all,
            global,
            project,
            verbose,
        } => commands::list::run(all, global, project, verbose),
        Commands::Search { query, limit } => commands::search::run(&query, limit).await,
        Commands::Audit { path } => commands::audit::run(path.as_deref()),
        Commands::Verify { update } => commands::verify::run(update),
        Commands::Doctor {
            json,
            check,
            exclude,
            fix,
            refresh,
            dry_run,
            yes,
        } => {
            commands::doctor::run(commands::doctor::DoctorOptions {
                json,
                check,
                exclude,
                fix,
                refresh,
                dry_run,
                yes,
            })
            .await
        }
        Commands::Status { path } => commands::status::run(&path),
        Commands::Contract { path, action } => match action {
            ContractAction::Show { json } => commands::contract::show(&path, json),
            ContractAction::Validate { file } => commands::contract::validate(&file),
        },
        Commands::Kbd { path, action } => {
            let typed_command = |mutation: KbdMutationArgs, command: kbd_runtime::CommandKind| {
                commands::kbd::Action::Command {
                    command_id: mutation.command_id,
                    command,
                }
            };
            let action = match action {
                KbdAction::Status { json, receiver_only } => {
                    commands::kbd::Action::Status { json, receiver_only }
                }
                KbdAction::Projects {
                    json,
                    prune_missing,
                    apply,
                } => commands::kbd::Action::Projects {
                    json,
                    prune_missing,
                    apply,
                },
                KbdAction::Register { path } => commands::kbd::Action::Register { path },
                KbdAction::Replicas { project_id, json, reprobe, replica } => {
                    commands::kbd::Action::Replicas { project_id, json, reprobe, replica }
                }
                KbdAction::Adopt {
                    path,
                    into_project_id,
                    apply,
                } => commands::kbd::Action::Adopt {
                    path,
                    into_project_id,
                    apply,
                },
                KbdAction::Conflicts { json } => commands::kbd::Action::Conflicts { json },
                KbdAction::Resolve {
                    conflict_id,
                    winner_event_id,
                    reason,
                } => commands::kbd::Action::Resolve {
                    conflict_id,
                    winner_event_id,
                    reason,
                },
                KbdAction::Claim { action } => match action {
                    KbdClaimAction::List { json } => commands::kbd::Action::Claims { json },
                    KbdClaimAction::Acquire {
                        scope,
                        mode,
                        ttl,
                        holder,
                        command_id,
                    } => commands::kbd::Action::ClaimAcquire {
                        scope,
                        mode: mode.into(),
                        ttl_seconds: ttl,
                        holder_id: holder,
                        command_id,
                    },
                    KbdClaimAction::Renew { claim_id, ttl } => commands::kbd::Action::ClaimRenew {
                        claim_id,
                        ttl_seconds: ttl,
                    },
                    KbdClaimAction::Release { claim_id } => {
                        commands::kbd::Action::ClaimRelease { claim_id }
                    }
                },
                KbdAction::Submodules { scan, json } => {
                    commands::kbd::Action::Submodules { scan, json }
                }
                KbdAction::Run { action } => match action {
                    KbdRunAction::Start {
                        run_id,
                        reason,
                        exact_next_work,
                        json,
                    } => commands::kbd::Action::RunStart {
                        run_id,
                        reason,
                        exact_next_work,
                        json,
                    },
                },
                KbdAction::Pause { reason } => commands::kbd::Action::Pause { reason },
                KbdAction::Revise {
                    reason,
                    exact_next_work,
                } => commands::kbd::Action::Revise {
                    reason,
                    exact_next_work,
                },
                KbdAction::Resume { plan_revision } => {
                    commands::kbd::Action::Resume { plan_revision }
                }
                KbdAction::Cancel { reason } => commands::kbd::Action::Cancel { reason },
                KbdAction::Audit {
                    since,
                    json,
                    export_git,
                    receiver_only,
                } => commands::kbd::Action::Audit {
                    since,
                    json,
                    export_git,
                    receiver_only,
                },
                KbdAction::Watch { after_event, receiver_only } => {
                    commands::kbd::Action::Watch { after_event, receiver_only }
                }
                KbdAction::Migrate {
                    check,
                    apply,
                    projections,
                    dry_run,
                } => {
                    if projections {
                        commands::kbd::Action::MigrateProjections { dry_run }
                    } else {
                        commands::kbd::Action::Migrate { check, apply }
                    }
                }
                KbdAction::Rollout { action } => match action {
                    KbdRolloutAction::Status => commands::kbd::Action::RolloutStatus,
                    KbdRolloutAction::Observe {
                        observation_id,
                        observed_at,
                        real_mutations,
                        synthetic_replay_mutations,
                        unexplained_projection_mismatches,
                        harness,
                        device,
                        replicas,
                        failed,
                    } => commands::kbd::Action::RolloutObserve {
                        observation_id,
                        observed_at,
                        real_mutations,
                        synthetic_replay_mutations,
                        unexplained_projection_mismatches,
                        harness,
                        device,
                        replicas,
                        successful: !failed,
                    },
                    KbdRolloutAction::Promote => commands::kbd::Action::RolloutPromote,
                },
                KbdAction::Guard { action } => match action {
                    KbdGuardAction::Advise { json } => commands::kbd::Action::GuardAdvise { json },
                    KbdGuardAction::Evaluate {
                        boundary,
                        edge,
                        subject,
                        json,
                        repair_projections,
                        precommit,
                    } => commands::kbd::Action::GuardEvaluate {
                        boundary: boundary.into(),
                        edge: edge.into(),
                        subject,
                        json,
                        repair_projections,
                        precommit,
                    },
                },
                KbdAction::Gate { action } => match action {
                    KbdGateAction::Run {
                        kind,
                        scope,
                        command,
                    } => commands::kbd::Action::GateRun {
                        kind: kind.into(),
                        scope,
                        command,
                    },
                    KbdGateAction::Settle { id, reason, observed_disposition } => {
                        commands::kbd::Action::GateSettle { id, reason, observed_disposition }
                    }
                },
                KbdAction::Evidence {
                    action: KbdEvidenceAction::Attest { phase, scenario, receipt, observation_file },
                } => commands::kbd::Action::PhaseClosure(
                    commands::kbd::PhaseClosureAction::Attest {
                        phase_id: phase, scenario, receipt, observation_file,
                    },
                ),
                KbdAction::Evidence {
                    action: KbdEvidenceAction::Admit { phase, scenario, receipt, expected_revision, summary: _, reviewer_judgment },
                } => commands::kbd::Action::PhaseClosure(
                    commands::kbd::PhaseClosureAction::Admit {
                        phase_id: phase, scenario, receipt, expected_revision, reviewer_judgment,
                    },
                ),
                KbdAction::Validation { action } => {
                    use commands::kbd::ValidationAction;
                    commands::kbd::Action::Validation(match action {
                        KbdValidationAction::Inspect => ValidationAction::Inspect,
                        KbdValidationAction::InspectFocus { phase, scenario, prepared_root, position } =>
                            ValidationAction::InspectFocus { phase, scenario, prepared_root, position },
                        KbdValidationAction::Freeze { membership_sha256, reason } =>
                            ValidationAction::Freeze { membership_sha256, reason },
                        KbdValidationAction::AuthorizeFocus { authorization, signature } =>
                            ValidationAction::AuthorizeFocus { authorization, signature },
                        KbdValidationAction::RecoverFocus { authorization, signature } =>
                            ValidationAction::RecoverFocus { authorization, signature },
                    })
                },
                KbdAction::Phase { action } => match action {
                    KbdPhaseAction::Create {
                        mutation,
                        id,
                        slug,
                        title,
                        parent,
                        outcome_first,
                        outcome,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::PhaseDefine {
                            phase: kbd_runtime::Phase {
                                slug: slug.unwrap_or_else(|| id.clone()),
                                id,
                                title,
                                parent_phase_id: parent,
                                status: kbd_runtime::WorkStatus::Pending,
                                stages: BTreeMap::new(),
                                changes: BTreeMap::new(),
                                legacy_completion_baseline: None,
                                outcome_first,
                                outcome: outcome
                                    .map(|text| text.trim().to_string())
                                    .filter(|text| !text.is_empty()),
                                legacy_read_only: false,
                            },
                        },
                    ),
                    KbdPhaseAction::Activate {
                        mutation,
                        id,
                        mut ancestors,
                        exact_next_work,
                    } => {
                        ancestors.push(id.clone());
                        typed_command(
                            mutation,
                            kbd_runtime::CommandKind::ActivePathSet {
                                active_path: kbd_runtime::ActivePath {
                                    phase_path: ancestors,
                                    phase_id: Some(id),
                                    ..Default::default()
                                },
                                exact_next_work,
                            },
                        )
                    }
                    KbdPhaseAction::Transition {
                        mutation,
                        id,
                        status,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::PhaseTransition {
                            phase_id: id,
                            to: status.into(),
                        },
                    ),
                    KbdPhaseAction::BindContract {
                        command_id,
                        id,
                        contract_path,
                        contract_digest,
                        scenario_digests,
                        plan_revision,
                        adoption_decision,
                        amendment,
                        signature,
                    } => commands::kbd::Action::PhaseClosure(
                        commands::kbd::PhaseClosureAction::BindContract {
                            command_id,
                            phase_id: id,
                            contract_path,
                            contract_digest,
                            scenario_digests,
                            plan_revision,
                            adoption_decision,
                            amendment,
                            signature,
                        },
                    ),
                    KbdPhaseAction::Readiness { id, json } => commands::kbd::Action::PhaseClosure(
                        commands::kbd::PhaseClosureAction::Readiness { phase_id: id, json },
                    ),
                    KbdPhaseAction::Close {
                        command_id,
                        id,
                        evidence_file,
                        manifest,
                        signature,
                        disposition,
                        expected_revision,
                        budgets,
                        reason_code,
                    } => commands::kbd::Action::PhaseClosure(
                        commands::kbd::PhaseClosureAction::Close {
                            command_id,
                            phase_id: id,
                            evidence_file,
                            manifest,
                            signature,
                            disposition: disposition.into(),
                            expected_revision,
                            budgets,
                            reason_code,
                        },
                    ),
                    KbdPhaseAction::ValidateExit { id, manifest } =>
                        commands::kbd::Action::PhaseClosure(commands::kbd::PhaseClosureAction::ValidateExit {
                            phase_id: id, manifest,
                        }),
                    KbdPhaseAction::Disposition { id, json } => {
                        commands::kbd::Action::PhaseClosure(
                            commands::kbd::PhaseClosureAction::Disposition { phase_id: id, json },
                        )
                    }
                    KbdPhaseAction::Successor {
                        action:
                            KbdSuccessorAction::Start {
                                command_id,
                                predecessor,
                                id,
                                title,
                                slug,
                                exact_next_work,
                                authorization,
                                signature,
                            },
                    } => commands::kbd::Action::PhaseClosure(
                        commands::kbd::PhaseClosureAction::SuccessorStart {
                            command_id,
                            predecessor_phase_id: predecessor,
                            phase_id: id,
                            title,
                            slug,
                            exact_next_work,
                            authorization,
                            signature,
                        },
                    ),
                },
                KbdAction::Stage { action } => match action {
                    KbdStageAction::Enter {
                        mutation,
                        phase,
                        id,
                        title,
                        sequence,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::StageEnter {
                            phase_id: phase,
                            stage: kbd_runtime::Stage {
                                id,
                                title,
                                sequence,
                                status: kbd_runtime::WorkStatus::InProgress,
                            },
                        },
                    ),
                    KbdStageAction::Transition {
                        mutation,
                        phase,
                        id,
                        status,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::StageTransition {
                            phase_id: phase,
                            stage_id: id,
                            to: status.into(),
                        },
                    ),
                },
                KbdAction::Change { action } => match action {
                    KbdChangeAction::InspectIdentity { phase } => {
                        commands::kbd::Action::InspectChangeIdentity { phase }
                    }
                    KbdChangeAction::RepairIdentity {
                        mutation,
                        phase,
                        expected_revision,
                        resolution_file,
                        reason,
                    } => {
                        let bytes = std::fs::read(&resolution_file).with_context(|| {
                            format!("reading identity resolution {}", resolution_file.display())
                        })?;
                        let resolution: kbd_runtime::change_identity::Resolution =
                            serde_json::from_slice(&bytes).with_context(|| {
                                format!("invalid identity resolution {}", resolution_file.display())
                            })?;
                        typed_command(
                            mutation,
                            kbd_runtime::CommandKind::ChangeRepairIdentity {
                                phase_id: phase,
                                repair: kbd_runtime::change_identity::RepairInput {
                                    expected_revision,
                                    reason,
                                    resolution,
                                },
                            },
                        )
                    }
                    KbdChangeAction::Register {
                        mutation,
                        phase,
                        id,
                        title,
                        sequence,
                        depends_on,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::ChangeRegister {
                            phase_id: phase,
                            change: kbd_runtime::Change {
                                id,
                                title,
                                sequence,
                                status: kbd_runtime::WorkStatus::Pending,
                                depends_on,
                                implementation_status: kbd_runtime::WorkStatus::Pending,
                                tasks: BTreeMap::new(),
                            },
                        },
                    ),
                    KbdChangeAction::Transition {
                        mutation,
                        phase,
                        id,
                        status,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::ChangeTransition {
                            phase_id: phase,
                            change_id: id,
                            to: status.into(),
                        },
                    ),
                },
                KbdAction::Task { action } => match action {
                    KbdTaskAction::Register {
                        mutation,
                        phase,
                        change,
                        id,
                        title,
                        sequence,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::TaskRegister {
                            phase_id: phase,
                            change_id: change,
                            task: kbd_runtime::Task {
                                id,
                                title,
                                sequence,
                                status: kbd_runtime::WorkStatus::Pending,
                                summary: None,
                            },
                        },
                    ),
                    KbdTaskAction::Transition {
                        mutation,
                        phase,
                        change,
                        id,
                        status,
                        summary,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::TaskTransition {
                            phase_id: phase,
                            change_id: change,
                            task_id: id,
                            to: status.into(),
                            summary,
                        },
                    ),
                    KbdTaskAction::ReconcileCompleted {
                        mutation,
                        phase,
                        change,
                        id,
                        approval,
                        signature,
                    } => {
                        let raw = std::fs::read_to_string(&approval)
                            .with_context(|| format!("reading handoff approval {}", approval.display()))?;
                        let manifest_raw = raw.strip_suffix('\n')
                            .context("handoff approval must end with one newline")?.to_owned();
                        let signature = std::fs::read_to_string(&signature)
                            .with_context(|| format!("reading handoff signature {}", signature.display()))?;
                        typed_command(
                            mutation,
                            kbd_runtime::CommandKind::TaskReconcileCompleted {
                                phase_id: phase,
                                change_id: change,
                                task_id: id,
                                approval: kbd_runtime::ScopeAuthorityInput { manifest_raw, signature },
                            },
                        )
                    }
                },
                KbdAction::Completion { action } => match action {
                    KbdCompletionAction::Set {
                        mutation,
                        dimension,
                        completed,
                        total,
                        status,
                        summary,
                        blocker,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::CompletionSet {
                            dimension: dimension.into(),
                            completion: kbd_runtime::Completion {
                                completed,
                                total,
                                status: status.into(),
                                summary,
                                blockers: blocker,
                            },
                        },
                    ),
                },
                KbdAction::Device { action } => commands::kbd::Action::Device(action),
                KbdAction::Decision { action } => match action {
                    KbdDecisionAction::Record {
                        mutation,
                        id,
                        summary,
                        supersedes,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::DecisionRecord {
                            decision: kbd_runtime::Decision {
                                id,
                                summary,
                                plan_revision: 0,
                                supersedes,
                            },
                        },
                    ),
                },
                KbdAction::Blocker { action } => match action {
                    KbdBlockerAction::Record {
                        mutation,
                        id,
                        summary,
                        fingerprint,
                        class,
                        evidence,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::BlockerRecord {
                            blocker: kbd_runtime::Blocker {
                                id,
                                summary,
                                resolved: false,
                                resolution: None,
                                fingerprint,
                                class: class.map(Into::into),
                                evidence_ref: evidence,
                            },
                        },
                    ),
                    KbdBlockerAction::Clear {
                        mutation,
                        id,
                        resolution,
                    } => typed_command(
                        mutation,
                        kbd_runtime::CommandKind::BlockerClear {
                            blocker_id: id,
                            resolution,
                        },
                    ),
                },
            };
            commands::kbd::run(&path, action).await
        }
        Commands::Skill { path, action } => match action {
            SkillAction::Lint { json } => commands::skill::lint(std::path::Path::new(&path), json),
            SkillAction::Budget {
                harness,
                budget_chars,
                json,
            } => commands::skill::budget(std::path::Path::new(&path), &harness, budget_chars, json),
            SkillAction::Eval {
                harness,
                corpus,
                trace,
                json,
            } => commands::skill::eval(
                std::path::Path::new(&corpus),
                &harness,
                trace.as_deref().map(std::path::Path::new),
                json,
            ),
        },
        Commands::Generate { path, language } => {
            commands::generate::run(&path, language.as_deref())
        }
        Commands::Validate { path } => commands::validate::run(path.as_deref()),
        Commands::Build {
            service,
            overlay,
            gitops_path,
        } => commands::build::run(&gitops_path, &service, &overlay),
        Commands::Memory { action } => match action {
            MemoryAction::Ping => commands::memory::ping().await,
            MemoryAction::Stats => commands::memory::stats().await,
            MemoryAction::Search { query, r#type } => {
                commands::memory::search(&query, r#type.as_deref()).await
            }
            MemoryAction::Install { dry_run } => commands::memory::install(dry_run).await,
        },
        Commands::Evolve {
            name,
            domain,
            phase,
        } => commands::evolve::run(&name, &domain, phase.as_deref()),
        Commands::Learn {
            capture_session,
            seed,
            compile,
            lint,
            dry_run,
        } => commands::learn::run(capture_session, seed, compile, lint, dry_run).await,
        Commands::Learning { action } => match action {
            LearningAction::Status { json } => commands::learning::status(json),
        },
        Commands::Policy { action } => match action {
            PolicyAction::Show => commands::policy::show(),
            PolicyAction::Validate => commands::policy::validate(),
            PolicyAction::Check {
                agent,
                operation,
                skill,
                environment,
            } => commands::policy::check(&agent, &operation, &skill, &environment),
        },
        Commands::Optimize {
            skill,
            min_traces,
            dry_run,
        } => commands::optimize::run(&skill, min_traces, dry_run).await,
        Commands::Sycophancy { action } => match action {
            SycophancyAction::Detect { file, strictness } => {
                commands::sycophancy::detect(&file, &strictness)
            }
            SycophancyAction::Score { file } => commands::sycophancy::score(&file),
            SycophancyAction::Correct { file, strictness } => {
                commands::sycophancy::correct(&file, &strictness)
            }
        },
        Commands::Setup {
            full,
            non_interactive,
            dry_run,
            check,
            rebuild,
        } => commands::setup::run(full, non_interactive, dry_run, check, rebuild).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_terminal_run_start_command() {
        let cli = Cli::try_parse_from([
            "prometheus",
            "kbd",
            "run",
            "start",
            "--run-id",
            "run-b",
            "--reason",
            "new work",
            "--exact-next-work",
            "/kbd-new-phase",
            "--json",
        ])
        .unwrap();

        let Commands::Kbd {
            action:
                KbdAction::Run {
                    action:
                        KbdRunAction::Start {
                            run_id,
                            reason,
                            exact_next_work,
                            json,
                        },
                },
            ..
        } = cli.command
        else {
            panic!("expected kbd run start");
        };
        assert_eq!(run_id, "run-b");
        assert_eq!(reason, "new work");
        assert_eq!(exact_next_work.as_deref(), Some("/kbd-new-phase"));
        assert!(json);
    }
}
