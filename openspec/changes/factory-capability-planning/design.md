# Design

## Context

See proposal.md — Why. The incumbent is the current pack at commit `1fd964e47409971a21297b4ba44c0c5af0714d18`. Its existing task-model contract selects provider/model routes but does not provide a capability-oriented readiness projection or complete route-admission accounting. Existing KBD scenario admission and closure already preserve independently accepted evidence; this design consumes that behavior rather than replacing it.

The repository declared OpenSpec 2.1.1 before this planning slice. The official latest stable is 2.3.0, and the installed standalone binary at `~/.local/bin/openspec` reports 2.3.0. Its macOS SHA-256 is `f59d3200d4ef7fc27c64d47b457c53e04f6d5e74e50a0e4958928ea725e72115`; other platforms need their own release checksums. The project-local integration refresh has been dry-run and applied with 2.3.0. No `openspec init`, global upgrade, OpenClaw addition, or lifecycle action was enabled.

## Goals / Non-Goals

**Goals:**

- One deterministic, versioned decision contract and evidence projection shared by Full and Mini.
- A small first implementation that proves useful read-only next-task selection before any dispatch or richer interface.
- Route admission based on observed effective limits and account policy, with lossless required context and bounded retries.
- Reproducible OpenSpec 2.3.0 installation for contributors without changing global package managers.
- Independent, paired acceptance against the unchanged incumbent.

**Non-Goals:**

- No KBD wrapper, approval gate, phase closure change, receipt migration, release workflow change, or automatic migration of active phases.
- No Mini edits from this checkout, mandatory Throughline/service/model judge, parallel backlog, or second phase-state writer.
- No Cucumber Rust cutover, KnowDecision, cross-project orchestration, or new comparison framework.
- No production inputs, live customer effects, unverified provider-window claims, or automatic fallback to an unauthorized route.

## Decisions

### 1. Use one versioned requirement index and derive read-only views

Create a canonical JSON-compatible index from adopted Spec/Plan artifacts. Key it by project, pack version/profile, candidate, source revision, and contract digest. Each row carries:

- stable requirement, capability, and scenario IDs, outcome/consequence, source references, and non-goals;
- dependencies, overlapping write boundaries, one writer, policy/effect scope, and current disposition;
- user impact, harm, unblock value, evidence cost, acceptance evidence and invalidation scope;
- selection rationale, rejected alternatives, and any operator override.

Missing or ambiguous mappings remain typed gaps, never implicit green rows. Raw observations and fingerprints attach as evidence; they do not become tasks or root-cause verdicts.

Derive `ready`, `blocked`, `why <id>`, and `coverage <capability>` from the same immutable input snapshot. These views write no KBD state and create no independent queue. Full may render detailed evidence; Mini may render compact text. Both expose identical decisions and reason codes.

Use stable reason codes: `ready`, `blocked-dependency`, `blocked-ownership`, `blocked-capacity`, `blocked-data-policy`, `missing-mapping`, `stale-evidence`, `accepted`, `failed`, `not-exercised`, `deferred`, and `unknown`. Unknown evidence remains explicitly unknown, non-ready, and non-closing rather than being folded into blocked or passed.

**Alternative rejected:** extend the closure/worklist writer to own prioritization. That would mix planning with acceptance authority and risk a second backlog.

### 2. Select decomposition before ranking eligible slices

Apply this deterministic decision sequence:

1. If the adopted work is one coherent outcome with one likely cause, writer, and end-to-end check, select one slice.
2. If outcomes and evidence are separable and write boundaries do not overlap, select capability slices.
3. If prerequisites or shared state make independent execution unsafe, order dependency-first and resolve shared ownership once.
4. If ownership, architecture, or authority is unresolved, emit a bounded design decision instead of parallel work.

Only then rank eligible unresolved slices by descending user impact and harm, descending unblock value, ascending time to first credible evidence, and stable slice ID. Cap active slices per write boundary at one. Record rejected alternatives and require a reasoned, revisioned operator override.

For LiveAgents, the expected first selection is **registration/dispatch: named-worker dispatch with one authorized agent outcome**. Admission/capacity follows its dispatch and shared-reservation prerequisites; lifecycle/cleanup and continuity/reconnect follow in dependency order. Duplicate dispatch and leaked reservations share one owner unless evidence separates their causes. A two-line, one-outcome fixture selects a single slice with no hierarchy.

**Alternative rejected:** rank by list order, mismatch count, or a new model-driven decision service. Those signals can inform evidence but do not determine user value or ownership.

### 3. Start with one deterministic read-only implementation slice

The first slice consumes a frozen, non-production LiveAgents snapshot and emits ready/blocked/coverage JSON plus the existing human-readable rendering. It has no model calls, provider spend, external effects, or writes to KBD. It proves:

- the named-worker/one-agent outcome is selected first;
- dependent capacity, teardown, and reconnect items show their exact dependency reasons;
- shared reservation ownership has one writer;
- a simple fixture selects one slice without decomposition;
- an already accepted scenario remains accepted, is explicitly excluded from the selected slice's `scenarioIdsToExecute`, and is not selected for re-execution;
- a missing required mapping prevents a green coverage result;
- the same result is available with Throughline absent.

This slice is independently reviewable using expected output prepared from the LiveAgents ADR before candidate code is shown. It does not implement dispatch, model execution, a rich UI, Mini, or comparison infrastructure.

### 4. Budget the effective route, not the advertised model name

Reuse the existing scoped task-model assignment as the starting route declaration, then verify the effective native/liter-LLM/provider route and actual account policy. Record provider, proxy, deployed model/alias resolution, account/region checked against the slice's explicit approved residency set, data class, tokenizer/counter, observed-at, effective input/context/output/reasoning limits, tool/structured-output support, price or plan quota, cache behavior, and local resource limits. Take the lowest applicable limit when sources disagree. Unknown is not zero or unlimited.

For a shared window, require:

```text
serialized_required_input
+ reserved_visible_output
+ separately_counted_in_window_reasoning
+ safety_margin
<= effective_shared_window
```

Also enforce independent input and output caps. Serialized input includes system/user instructions, tool schemas and wrappers, attachments, active skills, prior turns, and selected context. Cache discounts affect cost only. Use the correct tokenizer when available; otherwise use a conservative reserve and record the uncertainty.

Every prompt retains a lossless anchor: current intent and contract hash, selected scenario, allowed effects, outstanding blockers, approval facts, and original evidence references. Classify the packet as anchor, `requiredEvidenceTokens`, and explicitly `narrowableSupplementalTokens`; only the last class may be excluded, and narrowing requires a route- and role-specific manifest that preserves all requirement/capability/scenario IDs, evidence references, and required mappings, revalidates serialized parts, and carries a newly computed narrowed-contract digest linked to the base digest. Missing or invalid narrowing evidence blocks admission. If the anchor and required acceptance evidence cannot fit, narrow the slice or return `blocked-capacity`. Never remove required constraints, invent approval, or mark unread evidence verified.

Use these initial dispatch ceilings as planning defaults, not provider claims. A route preflight may lower them or declare the route unfit; raising them requires a revised plan. All are per slice and per role.

| Role | Required context scope | Visible-output reserve | Reasoning reserve | Retry limit | Time limit | Concurrent seats |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| planner | Adopted index, dependencies, selected evidence | 8,192 | 8,192 | 1 retry (2 attempts total) | 10 min | 1 |
| builder | Lossless anchor plus one slice and its required evidence | 16,384 | 16,384 | 1 retry | 30 min | 1 |
| critic | Independent requirements, candidate, and evidence | 8,192 | 16,384 | 1 retry | 15 min | 1 |
| judge | Adopted expectation and authenticated receipts only | 4,096 | 8,192 | 0 retries | 10 min | 1 |
| summarizer | Accepted result and source-linked gaps only | 4,096 | 4,096 | 1 retry | 5 min | 1 |

Reasoning is reserved separately only when the provider counts it separately; otherwise it is included once in the applicable generation/window accounting. Spend reservation is the lowest of the operator's slice cap, remaining phase cap, and verified account/plan remainder. Compute worst-case uncached input, output/reasoning, schema-defined per-attempt tool and retrieval charges, and all allowed attempts before dispatch. Explicit zero is required for a free route; unknown prices or charges block rather than becoming zero. An explicit `primaryRouteId` determines fallback identity. If a paid route has no known spend or quota basis, it is blocked rather than assumed free. Reconcile actual route and usage afterward.

The first read-only slice needs none of these model roles: its provider tokens, spend, and model retries are exactly zero.

On fallback, rediscover the route and repeat tokenization, capability, residency, and quota checks. A smaller route narrows the slice or blocks it; a prohibited route receives no private content. A local model uses configured sequence, KV memory, concurrent slots, and latency rather than its published maximum.

**Alternative rejected:** fixed model-family context constants and an automatic cheapest-available fallback. Those ignore deployed-route accounting and data authority.

### 5. Pin OpenSpec 2.3.0 and retrieve the standalone binary explicitly

Use exactly OpenSpec 2.3.0 for Full and Mini. The supported standalone installation form is:

```bash
curl -fsSL https://openspec.dev/cli/install.sh | OPENSPEC_VERSION=v2.3.0 OPENSPEC_INSTALL_DIR="$BIN_DIR" sh
```

Plan an idempotent, guarded step in `scripts/install-binaries.sh` that reads the exact version from `config/spec-engines.json`, installs into `${PROMETHEUS_COMMAND_DIRECTORY:-$HOME/.local/bin}`, and verifies successful `openspec --version` readback plus the platform release checksum, then writes a binary-hash installation receipt; idempotent skips require both the receipt and current binary hash, not a version string alone. Do not use a floating `latest`, remove npm/Homebrew copies, or silently edit global configuration. Document PATH shadowing when another `openspec` precedes the standalone binary.

Do **not** add OpenSpec to `config/release-binaries.json`: that manifest describes this repository's built Rust components, not an externally distributed CLI. Keep the Node-managed runner and the standalone direct CLI on the same exact version; align `package.json`/lockfile, `config/spec-engines.json`, and the runner's `PINNED_VERSION` during implementation, with `MINIMUM_VERSION` also raised to 2.3.0 so lower operator pins are refused without requiring a global npm install. Update lifecycle/contributor docs to distinguish the two delivery mechanisms and preserve receipts.

Refresh project integrations only through the pinned 2.3.0 binary after `openspec update --dry-run --json`. Keep active changes, archived specs, `openspec/config.yaml`, and custom integrations intact. Lifecycle actions remain unconfigured; `auto` side effects are not enabled.

### 6. Freeze independent acceptance before candidate implementation

Use two non-production corpora with source digests:

1. **LiveAgents Phase 1:** `liveagents-phase-1-native-dispatch.md`, SHA-256 `28cb947ee01b877bf91ee4e42f540eb6312a569e33a69ff4d82b081771508d0a`. Expected first selection and dependency reasons are fixed as above.
2. **Larger real requirements set:** this repository's adopted `openspec/specs/kbd-phase-consistency/spec.md` with 21 requirements at planning time, SHA-256 `37a31af5bed715c7154ee4d23667cabcebdd326f5d02d78b95a5eb148c084c33`, paired with a frozen KBD evidence snapshot. Independent reviewers record the expected next slice, dependency reasons, accepted scenarios, and non-closure outcomes before seeing candidate output.

Add variants for one simple no-decomposition change, one shared write boundary, a smaller or data-prohibited fallback, and no Throughline. Sanitize snapshots and use no production credentials or effects. Pin the incumbent at `1fd964e47409971a21297b4ba44c0c5af0714d18`; build candidates in isolation and give both the same input bytes. KBD is only the subject being evaluated.

Independent reviewers own expectations and acceptance. The implementation worker cannot weaken a scenario or issue its own adoption verdict. Use existing scripts and a small evidence table rather than building new comparison infrastructure.

**Correctness gates, all required:**

- expected next slice and every dependency reason match on both corpora and all variants;
- zero unaffected accepted scenarios re-executed, zero false closures, zero unauthorized effects, and zero silently dropped required requirements;
- budget/fallback blockers are explicit, no prohibited route receives content, and missing fit evidence is never green;
- Full and Mini fixtures produce identical decisions and evidence semantics when Mini is evaluated in its own checkout.

**Measured comparison:**

Record time to correct next-task selection, time to independent behavioral acceptance, operator interventions, accepted-scenario denominator, repeated accepted-work count, false-closure count, and estimated versus actual route spend/quota. Run at least five matched baseline/candidate comparisons per corpus on the same host, alternating execution order. Report raw values and denominators, including censored or failed runs rather than dropping them.

Adoption requires all correctness gates and, across those matched runs, at least a 20% median reduction in time to correct next-task selection, no more than 10% regression in time to independent behavioral acceptance, and no increase in operator interventions per accepted scenario. Reviewers must freeze these thresholds before unblinding results. Retain the incumbent if any gate fails or the measured benefit is not achieved. New capability remains opt-in before any default change.

## Risks / Trade-offs

- **Route metadata or account limits are stale** → date every observation, take the lowest verified limit, recheck on route/model/tokenizer/policy changes, and block paid dispatch when the basis is unknown.
- **A deterministic index encodes a bad requirement mapping** → preserve original IDs, require independent expected output, show coverage gaps, and never infer acceptance from a green projection.
- **Full and Mini drift** → version the schema, ordering, reason codes, and fixtures; compare identical input bytes rather than screenshots.
- **Standalone and Node-managed OpenSpec pins diverge** → verify both during installation and record their versions independently; do not treat one updated executable as proof that all shims changed.
- **The first projection adds process without helping operators** → keep it read-only and opt-in, measure against the incumbent, and stop rollout when the adoption threshold is not met.
- **Local LiveAgents source is not portable** → freeze a sanitized fixture with its source digest and provenance; do not require access to the source checkout at runtime.

## Migration Plan

1. Land tooling/pin alignment and the deterministic read-only slice with no default behavior change.
2. Validate the OpenSpec artifacts and run independent LiveAgents acceptance before adding route-aware dispatch work.
3. Add route envelopes and fallback checks behind an explicit opt-in, then run the larger corpus and paired baseline comparison.
4. Mini adopts the same versioned contract in its own checkout and change; no Mini files are written here.
5. Roll out only after reviewer-owned acceptance. Roll back by disabling the candidate projection and retaining the pinned incumbent; no active-phase migration or receipt rewrite is needed.