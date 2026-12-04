# Tasks

Verification listed below runs at the repository's completed-production boundary, not as per-edit test loops. Each group includes its required documentation and fixture evidence.

## 1. Tooling, fixtures, and independent expectations

- [x] 1.1 Verify the official latest stable and standalone binary are OpenSpec 2.3.0, dry-run `openspec update --dry-run --json`, and refresh project-local generated integrations with that binary. Verified during planning: 12 generated skill updates plus the shared `openspec` skill/reference files and Devin link; no lifecycle action, OpenClaw initialization, global upgrade, or npm install.
- [x] 1.2 Align repository OpenSpec pins and add a guarded standalone-binary bootstrap to `scripts/install-binaries.sh`, using `OPENSPEC_VERSION=v2.3.0`, `config/spec-engines.json` as the version source, the configured command directory, version readback, and platform checksums. Keep the Node-managed runner on the same exact pin, leave `config/release-binaries.json` unchanged, and document PATH shadowing and contributor environments; verify at the boundary that a fresh supported environment retrieves 2.3.0 without a global npm install or modified global package-manager configuration.
- [x] 1.3 Freeze sanitized LiveAgents and `kbd-phase-consistency` fixtures, the simple/shared-writer/fallback/no-Throughline variants, and the pinned incumbent snapshot with the source digests in design.md. Record independent reviewers' expected next slices, dependency reasons, accepted scenarios, non-closure outcomes, and adoption thresholds before candidate output is visible; verify the expectation artifacts and digests are complete before implementation starts.

## 2. First read-only LiveAgents planning slice

- [x] 2.1 Implement the versioned requirement/capability/scenario index and immutable fixture loader, including original source IDs, dependencies, one writer, evidence/disposition, missing-mapping diagnostics, and versioned reason codes. Document the schema and verify at the boundary that every adopted fixture requirement is either mapped or explicitly blocked with no silent drop.
- [x] 2.2 Implement deterministic decomposition and ready/blocked/why/coverage projections with no model calls, provider spend, external effects, KBD writes, or Throughline dependency. Document the read-only commands and verify at the boundary that LiveAgents selects named-worker dispatch with one authorized agent outcome first, dependent items explain their blockers, shared reservation ownership has one writer, the simple case stays one slice, accepted work is not reselected, and missing coverage cannot appear green.

## 3. Full capability and route-budget behavior

- [x] 3.1 Extend the projection to the larger requirements corpus, operator overrides, dependency-first explanations, stale/unknown evidence, and scoped evidence invalidation while preserving accepted receipts and the existing KBD closure path. Document coverage semantics and verify at the boundary that only relevant evidence is invalidated and no false closure or second backlog is produced.
- [x] 3.2 Implement actual route envelopes and per-role admission budgets, including serialized context, output/reasoning reserves, retry/time/concurrency caps, worst-case spend or plan quota, lossless anchors, and usage reconciliation. Document route discovery and verify at the boundary that unknown quota is not free, reasoning is not double-counted, and required context is narrowed or blocked rather than dropped.
- [x] 3.3 Implement fallback refit and data-permission checks for smaller, prohibited, and local routes, plus the optional richer Full report. Document fallback reason codes and verify at the boundary that a 40,000-token packet cannot silently replay into a 32,000-window route, prohibited content is never sent, local resource limits win, and Full's richer presentation does not change decisions.

## 4. Independent comparison and rollout decision

- [ ] 4.1 Run the pinned-incumbent versus isolated-candidate comparison on identical inputs for both corpora and all variants, using at least five matched alternating-order runs per corpus. Verify every correctness gate and publish raw time-to-selection, time-to-accepted-behavior, interventions, accepted-scenario denominators, repeated accepted work, false closures, and estimated/actual route spend or quota with failures included.
- [x] 4.2 Record the independent reviewers' adoption or retain-baseline decision and the opt-in/rollback outcome in the operator documentation. Verify that the predeclared thresholds are applied unchanged, no default behavior or active phase changes without acceptance, and phase closure, receipts, and release workflows remain unchanged.
- [x] 4.3 Run the final local integration and supported-environment checks once after production is complete, including `openspec validate factory-capability-planning --type change --strict --no-interactive` with the pinned 2.3.0 binary, and record exact commands/results plus any unverified Mini or provider-route limitations. Do not use hosted CI as validation evidence or invoke KBD to approve this change.

## Implementation pause

- Task 4.1 remains incomplete: candidate-only timings were recorded, but zero matched incumbent/candidate runs exist. The incumbent CLI is real but not semantics-compatible with the frozen requirement-DAG/accepted-child projection; honest automated adaptation would require a new baseline algorithm. The owner selected independent operator timing. The bounded five-operator wizard, immutable incumbent snapshots, reviewer-owned scorer, and exact input pin are prepared; human paired runs and independent scoring remain to be executed. See `evals/factory-capability-planning/operator-input-pin.json` and `operator-baseline-protocol.md`. Behavioral-acceptance time and operator interventions were not measured, and Mini parity was not evaluated. See `evals/reports/factory-capability-planning/baseline-feasibility.md`.
- Independent v2 review confirms **local correctness PASS** under the unchanged frozen expectations plus the approved additive v1.1 `unknown` amendment. Simple output, all six JSON/compact pairs, and optional-service parity controls are resolved; original expectations and adoption thresholds were not weakened.
- Rollout remains **retain-baseline** pending the four measured/parity blockers above. See `evals/reports/factory-capability-planning/rollout-decision-v2.json`, `independent-review-v2.md`, and `evals/factory-capability-planning/contract-amendment-unknown-v1.json`. No adoption or archive is authorized.

## Workflow follow-up

- Mini applies and evaluates the same versioned contract in its own `factory-capability-planning` change and checkout; compare identical input snapshots and evidence semantics without editing Mini from Full.
- After reviewer and owner approval, use the native OpenSpec verify/archive workflow and inspect the archived spec result. KBD does not govern, approve, or close this change.