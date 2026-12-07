# 16 · CLI & Scripts Reference

This page is the exhaustive index of every command-line surface the pack exposes: the binary CLIs (cross-referenced), the npm scripts, every installer and validator in `scripts/`, the runtime hook scripts in `shared/scripts/`, and the scheduled jobs. If you are looking for "what command does X," it is here.

## The binary CLIs

Documented in full on the [Tools Reference](13-tools-reference.md) page; summarized here for completeness.

| Binary | Role | Documented in |
|---|---|---|
| `prometheus` | Skill management, canonical KBD control/audit, self-learning, GitOps validation, Cedar policy, sycophancy | [13](13-tools-reference.md) |
| `forge` | Enrichment, reflection, drift, templates, MCP server | [13](13-tools-reference.md) |
| `pk` / `pk-cherry` | Karpathy KB CLI / MCP bridge | [13](13-tools-reference.md) |
| `liter-llm` | LLM proxy + MCP tool server | [13](13-tools-reference.md) |
| `surreal-memory-server` | Graph memory + MCP + durable v2 receipt API | [13](13-tools-reference.md) |
| `prometheus-learning-worker` | Queue, receipt, and snapshot reconciliation | [13](13-tools-reference.md) |
| `prometheus-rust-auditor` | Staged Rust quality pipeline | [13](13-tools-reference.md) |

## The npm script surface

`package.json` (ES module) is the most common entry point.

| Command | What it does |
|---|---|
| `npm run validate` | Validate native skills (excludes submodules), 0 errors required |
| `npm run validate:strict` | Strict validation — `license`, `version`, `metadata.tags` become errors; the gate for new skills |
| `npm run validate:skill <path>` | Validate one skill (lenient; includes imported) |
| `npm run validate:signals` | Lint that every process skill declares a `## Progress Signals` section |
| `npm run doctor` | Canonical local diagnosis parity with `prometheus doctor` |
| `npm run docs:check` | Public safety, OpenAPI/examples, semantic drift, links/sidebars, production build |
| `npm run build` | Build the marketplace distribution (the `.claude-plugin/` symlinks) |
| `npm run install:user` / `install:project` | Install skills to `~/.claude/skills/` or `.claude/skills/` |
| `npm run install:platforms` | Multi-platform installer (tsx) with full plugin support |
| `npm run install:opencode` / `install:skills` | OpenCode install / immutable generation projection |
| `npm run generate:commands` / `register:commands` / `unregister:commands` | Generate/register native slash commands |
| `npm run skill-matrix` / `skill-matrix:ci` | Pairwise skill-similarity collision report |
| `npm run update` / `update:force` | Pull and delta-install changed skills |
| `npm run format` / `check-format` | Prettier |

## `scripts/` — installers, validators, generators

| Script | Purpose |
|---|---|
| `install-plugin-generation.js` | Stage, hash, verify, activate, roll back, or uninstall an immutable generation (canonical `~/.agents/skills` copies plus Claude/Qwen shims). `[--verify] [--rollback] [--uninstall]` |
| `install-prometheus-exec.sh` | Build/select, version-check, stage, sign, atomically install, and hash-readback `prometheus-exec` at its approved artifact-manifest version. Requires the hash pinned for this machine's Rust host target in `expectedBuildSha256ByTarget`; `--dry-run` prints the hash and target it would require. `[--dry-run]` |
| `build-prometheus-exec.sh` | Reproducible release build of `prometheus-exec`: staged workspace, pinned toolchain, remapped checkout, Cargo and `rust-src` paths. Copies the result to `crates/prometheus-exec/target/release/` and prints that path, or its SHA-256 with `--print-hash` (the recertification command). `[--print-hash]` |
| `prometheus-exec-pin.sh` | Sourced helper. `prometheus_exec_host_target [crate-dir]` prints the Rust host target; `prometheus_exec_pin <manifest> <target>` prints that target's certified hash, falling back to a legacy single `expectedBuildSha256` |
| `cargo-release-dir.sh` | Sourced helper. `cargo_release_dir <workspace>` prints where cargo writes that workspace's release binaries, asking `cargo metadata` so `build.target-dir` and `CARGO_TARGET_DIR` are honored. Used by both installers below instead of a hardcoded `target/release` |
| `install-prometheus-exec-service.sh` | Render and optionally load the private macOS execution LaunchAgent (`ai.prometheus.exec`, socket daemon). Called automatically by `install-mcp-services.sh`. `[--dry-run] [--no-load]` |
| `install-platforms.ts` | Multi-platform symlink installer for Claude Code, OpenCode, Cursor, Codex, etc. `[--platform] [--scope] [--uninstall] [--list]` |
| `install.js` | Copy skills to user or project scope |
| `install-binaries.sh` | Fetch checksum-verified binaries for this pack version, or build available source when an asset is absent. Install to `~/.local/bin/`, from cargo's real target directory. A component that fails is reported at the end with a non-zero exit while the rest still install. `--dry-run` builds, downloads, installs and registers nothing. `[--dry-run]` |
| `install-mcp-services.sh` | Render/reload allowed launchd or systemd user services, including `ai.prometheus.exec` via its delegated installer. Repeatable `--exclude` prevents rendering, restart, or rewrite of a service. `[--unload] [--restart] [--user] [--dry-run] [--exclude]` |
| `configure-mcp-all-tools.sh` | Merge `mcp-port-table.json` into each tool's native MCP config (idempotent). `[--dry-run] [--tool]` |
| `prometheus-services.sh` | Manage MCP services as macOS user LaunchAgents (`install`/`load`/`status`/`doctor`/…) |
| `register-slash-commands.sh` | Register skills as OpenCode commands and Codex prompt files. `[--uninstall]` |
| `generate-commands.js` | Generate Claude Code slash-command files from skill frontmatter. `[--output] [--uninstall]` |
| `check-prerequisites.sh` | Check/install Node, Rust, npm deps; build tool binaries. `[--install] [--build-tools]` |
| `check-mcp-health.sh` | Health table (service state + HTTP readiness) for non-excluded services. `[--json] [--exclude]` |
| `certify-memory-operations.sh` | Mutating local proof of exact replay, conflict, response-loss reconciliation, terminal receipts, SSE resume, and optional long memory. |
| `smoke-test.sh` | Confirm every tool binary is reachable and answers `--version` |
| `detect-command-conflicts.sh` | Detect slash-command name collisions across installed command dirs |
| `skill-matrix.js` | Pairwise Jaccard similarity of skill name+description; CI fails on un-allowlisted collisions |
| `validate-skills.js` | The AgentSkills.io validator (Ajv schema). `[--strict] [--exclude-submodules]` |
| `validate-progress-signals.js` | Merge gate for the `## Progress Signals` section; ratchet baseline |
| `backfill-strict-fields.js` | Backfill missing `version`/`license`/`metadata.tags` into SKILL.md. `[--dry-run]` |
| `build-marketplace.js` | Build the `.claude-plugin/` symlink distribution |
| `update-skill-pack.sh` | Git-pull then delta-install changed skills across platforms (tracks last SHA). `[--force]` |
| `generate-harness-adapters.js` | Generate Claude Code, Codex, OpenCode, and Kimi lifecycle adapters from one capability manifest |
| `check-harness-adapters.js` | Reject drift between the manifest and generated adapters, and reject any `supported` capability field without its own evidence: a committed file, or a same-harness protocol-eval case with verdict PASS that declares that field. `--capabilities <file>` validates a copy instead of `shared/harnesses/capabilities.json`. `[--capabilities]` |
| `check-kbd-direct-writers.js` | Reject new direct writers to canonical KBD compatibility projections |
| `validate-kbd-state.js` | Validate KBD projection schemas and revision relationships |
| `test-kbd-control-plane.sh` | Run runtime/journal/control-plane fixture tests |
| `generate-skill-eval-corpus.js` / `check-skill-evals.js` | Maintain and validate the 30-prompt critical-skill activation corpus |

For a two-terminal example using an enrolled project, see [Work from a second session](28-working-with-the-packs.md#work-from-a-second-session).

### `prometheus kbd`

The canonical control CLI accepts a global project path before the subcommand:

```bash
prometheus kbd --path "/path/to/project" status --json
```

| Command | Purpose |
|---|---|
| `status [--json] [--receiver-only]` | Lifecycle, revision, plan, checkpoint, active path, and read source |
| `projects [--json] [--prune-missing [--apply]]` | List registered replicas or explicitly inventory/apply recoverable cleanup of missing checkout paths |
| `pause --reason <text>` | Create the emergency valve and durable checkpoint |
| `revise --reason <text> [--exact-next-work <text>]` | Append immutable plan revision N+1 |
| `resume [--plan-revision <n>]` | Validate checkpoint and resume |
| `cancel --reason <text>` | Terminal cancellation with audit history |
| `audit [--since <revision-or-event>] [--json] [--receiver-only]` | Read signed history, optionally starting at an inclusive revision or event |
| `watch [--after-event <event-id>] [--receiver-only]` | Follow signed events and optionally resume after a saved event |
| `claim acquire <scope> [--holder <id>] [--command-id <id>]` | Acquire a work claim and identify it in the signed audit |
| `migrate --check|--apply` | Inventory or import legacy ledgers |
| `rollout status|observe|promote` | Record non-authoritative shadow/canary evidence |
| `phase`, `stage`, `change`, `task` | Submit typed work-structure mutations |
| `completion`, `decision`, `blocker` | Record independent completion, decisions, and blockers |

#### Follow updates in two sessions

In each session, run `prometheus kbd --path "$PROJECT" watch` against a checkout
registered to the same project UUID. Start both readers before sending an
update. Each reader emits one signed event per stdout line and reports its
first source on stderr after flushing the initial events.

```bash
# Session A records the blocker after both readers see a shared baseline event.
prometheus kbd --path "$PROJECT" blocker record --command-id "$ASK" \
  --id "$BLOCKER" --summary "Review is blocking release"

# Session B clears the same blocker after its reader sees the record.
prometheus kbd --path "$PROJECT" blocker clear --command-id "$ACK" \
  --id "$BLOCKER" --resolution "Reviewed and ready"
```

Persist the last `eventId` after applying its effect. After a restart, pass
`watch --after-event "$EVENT_ID"` to emit the current signed audit suffix
after that exact event. Events can share a revision, so persist the event ID
and deduplicate by `eventId`. If you retain `integrityHash`, a changed hash for
an already applied ID is an integrity error.

With `PROMETHEUS_KBD_CONTROL_PLANE=1`, the CLI requests the configured
Companion first. The stderr markers are `KBD source: companion`, `KBD source:
local-fallback`, and `KBD source: local`. The last marker identifies ordinary
local mode. Status JSON also carries `readSource`. Audit JSON remains an event
array, and watch stdout remains newline-delimited JSON events.

An optional watcher keeps requesting Companion on each poll after an outage.
It applies new local events during fallback, then reads the restored Companion
audit and emits unseen events in its audit order. The watcher reports the new
source after flushing those events and retains event IDs for the lifetime of
the process. A resumed watcher waits for Companion if its saved cursor is
missing from the fallback history. Use `--receiver-only` on status, audit, or
watch when a receipt must come from the selected Companion. A denied request,
wrong project, or incompatible response fails the read.

#### Reconcile an interrupted write

Choose a stable `--command-id` for each blocker or claim acquisition. If
Companion cannot be contacted before dispatch in optional mode, the CLI can
commit the command through the local authority using that ID. If a response is
lost after dispatch, the CLI checks the signed Companion audit for the
original command ID before reporting success. When the CLI can verify the
commit, a typed command reports the original event ID and integrity hash.

If the CLI reports an unresolved submission or the client was interrupted,
restore the same Companion endpoint and run
`prometheus kbd --path "$PROJECT" audit --receiver-only --json`. If the signed
audit contains the intended event with the original command ID, use that
receipt. If the ID is absent, retry the same logical command with the same ID.
Use `claim list --json` to inspect the active claim after contention. The
canonical authority can report a claim conflict or a stale frontier.

Full runbooks: [KBD control plane](/docs/kbd/control-plane),
[tokens](/docs/kbd/tokens-and-authentication), and
[operator controls](/docs/kbd/operator-controls).

Registry maintenance keeps the KBD-global `--path` option before the `projects`
subcommand and the maintenance flags after it:

```bash
prometheus kbd --path "/path/to/project" projects --prune-missing --json
prometheus kbd --path "/path/to/project" projects --prune-missing --apply --json
```

See [Identity & Authentication](/docs/kbd/tokens-and-authentication#maintain-missing-registry-entries)
for backup evidence and rollback behavior.

### The MCP port table

`scripts/mcp-port-table.json` is the declared source of truth for MCP connectivity. The full table is on the [MCP Substrate](05-mcp-substrate.md) page; in brief: surreal-memory (23001, SSE), prometheus-knowledge (8942, SSE), forge-rs (8943, SSE), and the stdio servers sycophancy-correction, liter-llm, sequential-thinking, tavily, and firecrawl.

### `scripts/scheduled/`

| File | Purpose |
|---|---|
| `periodic-nudge.sh` | Runs every 4 hours (`launchd` `ai.prometheus.prometheus-nudge`); POSTs a heartbeat to surreal-memory REST after a `/health` check; no-ops when unreachable; logs to `~/.prometheus/logs/` |

## `shared/scripts/` — the runtime hooks

These are the scripts the hooks fire (the events are mapped on the [Hooks & Lifecycle](15-hooks-and-lifecycle.md) page). Grouped by function:

**Context injection** — immutable scoped snapshot readers, `position-on-prompt.sh`, `detect-project-context.sh`, `pk-health.sh`, `memory-outbox-flush.sh`.

**Stop event** — `kbd-harness-adapter.sh stop <harness>` queues bounded,
noncritical work and never blocks operator stop. Older summary/position
utilities remain implementation helpers but are no longer the installed
Claude Stop chain.

**Position / waypoint** — `write-position-reminder.sh`, plus `lib/waypoint-render.sh`.

**Memory** — `enqueue-memory-operation.py`, `memory-outbox-flush.sh`, and `lib/memory-bridge.sh`. Hooks publish locally; the worker owns remote receipt reconciliation.

**Certification integrity** — `verify-protected-tests.mjs` compares committed
Git states and validates SSH-signed approval manifests. It does not intercept
Bash, Python, Edit, or Write. `scope-guard.sh`,
`pipeline-enforce.sh`, `cedar-skill-gate.sh`, `guard-direct-deploy.sh`, and
`check-child-scope.sh` were unwired from `PreToolUse` — see
[Hooks & Lifecycle](15-hooks-and-lifecycle.md#completion-and-mutation-boundaries). The
scripts remain on disk and can still be invoked directly during local work.

**PostToolUse companions** — `scope-record.sh`, `validate-gitops-write.sh`, `sycophancy-check-artifact.sh`.

**SubagentStop gates** — `sycophancy-check-reflection.sh`, `evaluate-session.sh`, `propose-skill-update.sh`, `subagent-checkpoint-fallback.sh`.

**KBD lifecycle and journal authority** — `kbd-harness-adapter.sh`,
`kbd-phase-status.sh`, `kbd-next-phase.sh`, and
`lib/runtime-authority.sh`.

**Value-phase boundary (VLBV)** — run by hand at the boundary, not by a hook:

| Script | Purpose |
|---|---|
| `kbd-contract-adopt.sh` | Adopt or amend a phase contract; `--lint-only` runs the adoption lint alone |
| `kbd-phase-readiness-check.sh` | Read-only readiness gate against canonical state. Prints `READY`, or a rejection listing what is missing or failed (contract, identity, adoption digest and the rest). `--phase <id>` |
| `kbd-boundary-authorize.mjs` | Record the owner's B4 before execution. B5 requires the exact `--item` and independent signed authority for its recorded failure, including under `--auto-gates`. |
| `kbd-goal-check.mjs` | Run with `--project . --phase PHASE --handoff` to print the terminal decision or authorized next action and canonical readiness. Only CONTINUE schedules another turn. |
| `kbd-oracle-author-input.mjs` | Export one bound scenario to an independent author after production completes with `--project . --phase PHASE --item SCENARIO`. |
| `kbd-phase-close-eval.sh` | Evaluate `boundary-results.json` against the bound contract, record one canonical disposition, and write `closure.json` and `closure-packet.md` |
| `kbd-closure-packet.mjs` | The derived closure view. Includes the passive scan that lists runner output, under the contract's `boundaryPacket.runnerOutputGlobs`, modified before the B4 authorization |

When to use each is covered in [Boundary authorization and early-execution evidence](/docs/kbd/boundary-authorization).

**Lint / health / verification** — `pk-lint.sh`, `pk-health.sh`, `verify-trace-state.sh`.

**Shared libraries (`lib/`)** — `hook-log.sh`, `path-scope.sh`,
`sycophancy.sh`, `memory-bridge.sh`, `runtime-authority.sh`, and
`waypoint-render.sh`.

**Scheduled (`shared/scripts/scheduled/`)** — `ai.prometheus.mem0-compress.plist`, `ai.prometheus.pk-lint.plist`, `mem0-compress.cron`, `pk-lint.cron`. The mem0 compression runs weekly; the `pk lint --fix` sweep runs weekly.

## `evals/vlbv-protocol/` — per-harness method evidence

These scripts measure whether an agent on each harness follows VLBV. Each agent sample is a paid model session, so they run only at a phase boundary. Full procedure: [Protocol evals and capability evidence](/docs/kbd/protocol-evals-and-capability-evidence).

| Script | Purpose |
|---|---|
| `machinery.mjs` | The 6 harness-independent cases against the real runtime and close evaluator. `[--negative --at ATnn]` |
| `run.mjs` | The 17 agent cases per harness, in isolated scratch homes; writes and validates `evals/reports/<harness>.{json,md}`. `--harness <id[,id]\|all> [--samples 3] [--report-dir] [--concurrency] [--timeout-min]` |
| `validate-report.mjs` | Re-derive every verdict from retained artifacts. `--harness <id> [--negative]` |
| `apply-capabilities.mjs` | Promote `capabilities.json` fields to `supported` from PASS cases only, then regenerate the harness adapters. `--reports <dir> [--negative]` |
| `scan-fixture.mjs` | Drive the pre-authorization artifact scan through the production entry points. `--case mixed\|all-after` |
| `scan-secrets.mjs` | Refuse credential-shaped text in reports and transcripts. `<path>...` |

### `prometheus-exec`

`init`, `daemon`, `mcp`, `run`, `status`, `doctor`, `verify`, `verify-bundle`, and `contracts` are the complete CLI command surface. `doctor`, `verify`, and `verify-bundle` are non-mutating. The generated CLI flag, REST route, request/receipt field, MCP tool, component, target, and evidence tables live in the [generated runtime reference](/docs/operations/generated-reference).

## How the surfaces relate

```mermaid
graph TD
    NPM[npm scripts] -->|wrap| SH[scripts/*.sh + *.js + *.ts]
    SH -->|install| BIN[tool binaries → ~/.local/bin]
    SH -->|configure| CFG[per-tool MCP configs]
    BIN -->|run as| SVC[launchd / systemd MCP services]
    HOOKS[hooks.json] -->|fire| SHARED[shared/scripts/*.sh]
    SHARED -->|call| BIN
    SCHED[scheduled/*] -->|cron/launchd| SHARED
```

The mental model: `npm run` is the human entry point; it wraps the shell/JS/TS scripts in `scripts/`; those build the binaries and write the configs; the binaries run as background MCP services; and the hook scripts in `shared/scripts/` call those binaries at lifecycle events. The next pages — [Installation](19-installation.md) and [Updating](20-updating.md) — put these commands in the order you actually run them.

---

*Previous: [← 15 · Hooks & Lifecycle](15-hooks-and-lifecycle.md) · Next: [17 · Platform Support →](17-platform-support.md)*
