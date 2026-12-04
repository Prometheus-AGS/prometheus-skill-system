# Factory capability-planning validation evidence

Date: 2026-12-04. Scope: completed-production local boundary for Full #295 / OpenSpec `factory-capability-planning`. No hosted CI was used.

| Command | Result |
| --- | --- |
| `npm run build` | PASS — generated 218 Claude/Codex skills. |
| `FACTORY_CAPABILITY_CLI=dist/plugins/claude/prometheus-skill-pack/shared/scripts/factory-capability-plan.mjs npm run test:factory-capability-planning` | PASS — packaged CLI, schema/manifest validation, LiveAgents/simple/shared-writer/missing-mapping/larger-corpus/evidence-invariant checks, route narrowing and fallback denial, reconciliation, installer dry-run and version-only spoof refusal. Exercised 21 requirements/44 larger-corpus scenarios and recorded five candidate-only timings per corpus. |
| `PROMETHEUS_COMMAND_DIRECTORY=<isolated-temp>/bin bash scripts/install-openspec.sh` (fresh, then repeated) | PASS — official darwin-arm64 archive and release `SHA256SUMS` verification, standalone `2.3.0` readback, binary-hash receipt, and verified idempotent receipt skip. The existing `~/.local/bin/openspec` hash was unchanged. |
| `node skills/process/kbd-process-orchestrator/shared/openspec/cli.mjs run --project /Volumes/T7/Projects/prometheus/prometheus-skill-pack -- --version` | PASS — managed runner executed `2.3.0`; receipt policy `pack-pin`, `latestVerified:false` (freshness is not claimed). |
| `npm run validate:strict skills/process/kbd-process-orchestrator` | PASS — 24 skills validated. Non-fatal warnings concern existing description trigger/exclusion recommendations and top-level skill length. |
| `npm run docs:check` | PASS — docs sync, workflow policy, public sanitizer, OpenAPI, examples, Mermaid, doc contracts, catalog, and Docusaurus production build. |
| `node scripts/verify-protected-tests.mjs` | PASS — protected-test changes: 0. |
| `git diff --check` | PASS — no whitespace errors. |
| `/Users/gqadonis/.local/bin/openspec validate factory-capability-planning --type change --strict --no-interactive` | PASS — change valid with OpenSpec 2.3.0. |
| `npm run validate:codex` | PASS — generated distribution is current. |

## Evidence locations

- Candidate correctness/timings: `candidate-evidence.json`.
- Raw packaged CLI output and hashes: `raw/`.
- Independent expectation author and frozen sources: `../../factory-capability-planning/`.
- Reviewer-owned rollout result: `rollout-decision.json` and `independent-review.md`.

## Independent rollout decision

The independent v2 review confirms **local correctness PASS** under the unchanged frozen expectations plus the approved additive v1.1 `unknown` amendment. All 15 raw checksums matched, all six JSON/compact pairs matched after independent normalization, and optional-service availability produced identical decision semantics with zero provider effects. See `independent-review-v2.md`, `rollout-decision-v2.json`, and `../../factory-capability-planning/contract-amendment-unknown-v1.json`.

Rollout remains **retain-baseline** because matched incumbent timings, Mini parity, behavioral-acceptance timing, and intervention measurements remain incomplete. Original expectations and adoption thresholds were not modified or weakened.

## Operator baseline preparation

The owner selected an independent operator baseline. `bash -n scripts/factory-capability-operator-baseline.sh` passed, and `shellcheck -e SC1087,SC2329 scripts/factory-capability-operator-baseline.sh` passed with exclusions limited to unused/immutable generic wizard-template diagnostics. Seven authored stages and `TOTAL_STAGES=7` were statically verified. The interactive study was not run by the implementation agent.

Run `bash scripts/factory-capability-operator-baseline.sh` once for each of five independent operators. Protocol: `../../factory-capability-planning/operator-baseline-protocol.md`. Reviewer-owned scorer and judgment schema are present at `scripts/factory-capability-operator-score.mjs` and `evals/factory-capability-planning/operator-review.schema.json`. `evals/factory-capability-planning/operator-input-pin.json` pins incumbent revision, manifest `e09ac6dfa04aa4993bfd8439683093eaff5e1dc3d673ec3eec793919f4224ded`, and exact per-mode artifact paths/hashes; 10 entries covering eight unique artifacts passed static digest verification. The scorer also enforces timestamp-verified execution order and supports `--input-pin` (defaulting to that file). No human evidence, scoring run, or accepted result has been created. Final independent static review of exact input identity and timestamp-verified counterbalancing returned PASS.

## Explicit limitations

- Candidate timings are not matched incumbent measurements. The incumbent has a real KBD worklist/readiness CLI but no semantics-compatible requirement-index/next-task projection for the frozen corpora; faithful automated adaptation would require new planner logic. See `baseline-feasibility.md`. No baseline timings were fabricated.
- Mini parity was not evaluated or edited in this checkout.
- All provider routes, prices, quotas, and observed attempts in the fixtures are synthetic/non-production. No real model dispatch or provider spend occurred.
- Fresh standalone installation was exercised on macOS arm64. Windows standalone installation and other release platforms remain unverified.
- Candidate correctness does not imply adoption. The predeclared matched-comparison and Mini gates remain required.
- No product commit, push, KBD approval, phase closure, receipt migration, or release workflow change occurred.