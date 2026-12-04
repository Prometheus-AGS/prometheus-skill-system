# Independent review: factory-capability-planning

- **Reviewer session:** `ses_dbf45cd2bffeGhxSr89FK5rWeQ`
- **Frozen expectations:** [`expectations.json`](../../factory-capability-planning/expectations.json), schema `factory-capability-planning-expectations/v1`
- **Decision:** **`retain-baseline`**
- **Scope:** Static comparison of the supplied candidate summary and every supplied raw artifact. No candidate code was executed and no KBD approval or closure was used.

## Overall finding

Where the raw artifacts contain the relevant behavior, the candidate selects the expected tasks, preserves accepted evidence, blocks unsafe or unresolved work, and avoids false closure and read-only provider effects. Those raw-observed behaviors pass.

The raw set does **not** independently establish every frozen correctness gate: the standalone simple-result projection is absent, exact no-Throughline/compact parity lacks paired control outputs or digests, and the unknown-evidence case introduces reason code `unknown`, which was not in the frozen reason-code set. The summary's `candidate.correctness: "passed"` does not replace those raw artifacts. Complete frozen correctness is therefore **not independently established**, although no incorrect task selection or false closure was observed.

Independently of those evidence gaps, adoption is blocked by the incomplete incumbent matched comparison, missing Mini parity, and unmeasured independent-acceptance and intervention thresholds.

## Evidence-linked findings

| Corpus or gate | Finding | Status |
|---|---|---|
| LiveAgents first task | [`raw/liveagents-ready.json`](raw/liveagents-ready.json) selects `LA-S1-registration-dispatch` with `ready`, matching the frozen expectation. Its additional unresolved `named-worker-registration` scenario explains why the slice remains eligible while `one-agent-for-one-authorized-role` stays accepted. | Confirmed |
| LiveAgents dependencies | In the same artifact, `LA-S2-admission-capacity` is `blocked-dependency` on S1; S3 and S4 are `blocked-dependency` on S1 and S2. IDs, dependencies and reason codes match; the raw prose is a narrower unresolved-dependency explanation than the frozen narrative, not a behavioral conflict. | Confirmed |
| LiveAgents accepted evidence and non-closure | `one-agent-for-one-authorized-role` is in `acceptedScenariosExcludedFromExecution`, `unaffectedReexecutionCount` is `0`, all four capabilities are non-green, and `nonClosure` is `closed=false`, `reasonCode=blocked-dependency`, `projectionMutationCount=0`. | Confirmed |
| Simple | [`raw/missing-mapping-coverage.json`](raw/missing-mapping-coverage.json) contains `SIMPLE-C1-explicit-authorized-dispatch` with one requirement, one scenario and no mapping gaps, and lists `SIMPLE-S1-explicit-authorized-dispatch` as unresolved. No supplied raw projection contains the frozen simple `nextTaskId`, `hierarchy=[]`, parent/child fields or standalone single-slice result. | **Not independently demonstrated** |
| Shared writer | [`raw/shared-writer-ready.json`](raw/shared-writer-ready.json) returns `nextTask=null`; S2 and S4 are `blocked-ownership` because multiple owners claim `SHARED-B1-dispatch-intent-and-reservation-state`; S3 remains dependency-blocked; accepted S1 scenarios are excluded; non-closure is `blocked-ownership`. | Confirmed |
| Larger corpus selection and non-closure | [`raw/larger-ready.json`](raw/larger-ready.json) selects `Requirement: Phase creation completes shared postconditions` with `failed`/`repair`. `Requirement: Phase progress does not inherit run completion` is blocked on that requirement. `Scenario: New phase after certified earlier work` remains accepted and excluded while `Scenario: Repeated replay` remains unresolved. `nonClosure` is `closed=false`, `reasonCode=not-exercised`, with zero projection mutations. | Confirmed |
| Accepted exclusion and scoped revalidation | [`raw/evidence-invalidation-ready.json`](raw/evidence-invalidation-ready.json) invalidates only `INV-A-proof` for `lib-a:known:synthetic-lib-a-v2`; pre-existing stale `INV-D-preexisting-stale` is also scheduled. Unaffected `INV-B-proof` remains accepted, has `rerunRequired=false`, is excluded from execution, and `unaffectedReexecutionCount=0`. Global reexecution is exactly `INV-A-proof` plus `INV-D-preexisting-stale`; dependent C remains blocked. | Confirmed |
| Unknown evidence | `INV-E-unknown-evidence` is non-ready, has `nextAction=inspect-evidence`, non-green coverage and unresolved non-closure; it is not fabricated as accepted. However, both its eligibility and reason code are `unknown`, outside the frozen enumerated reason-code contract. | Behavior confirmed; **contract mismatch** |
| Missing mapping | [`raw/missing-mapping-coverage.json`](raw/missing-mapping-coverage.json) places `MISSING-R1-unmapped-required-outcome` under `(unmapped)`, enumerates missing `capabilityId`, `scenarioIds`, `writeOwner`, and `writeBoundary`, sets `green=false`, and emits `nonClosure.reasonCode=missing-mapping`. | Confirmed |
| No-Throughline and compact parity | The LiveAgents, shared-writer, larger and invalidation projections set `throughline=false` and `deterministicWithoutOptionalServices=true`. [`raw/full-compact-report.txt`](raw/full-compact-report.txt) retains the expected LiveAgents next task and blocked reasons. The raw set has no Throughline-present control and no separate full-versus-compact projection digests, so exact parity is supported by assertions/a shared report rather than independently demonstrated by paired outputs. | Partially confirmed |
| Approved route narrowing | [`raw/route-budgets.json`](raw/route-budgets.json) admits the synthetic fallback planner at `22000` selected tokens into a `32000` window, excluding `18000` supplemental tokens. It preserves the `4000`-token lossless anchor, `16000` required context tokens, required evidence references, requirement/capability/scenario IDs, and mappings `dependencies`, `writeOwner`, `writeBoundary`, `allowedEffects`, `acceptanceScenarioIds`. The narrowed acceptance digest is `ee7fe161e143537e836c59b31f5a148db7de050506e1bdb6e52b86133f09723d`, distinct from base digest `synthetic-acceptance-digest`. Other roles that cannot fit are explicitly `blocked-capacity`; no all-role readiness is inferred. | Confirmed for planner admission |
| Residency and data denial | All `fallback-data-prohibited` and `fallback-region-prohibited` roles return `blocked-data-policy` / `data-class-or-region-prohibited` with `externalTransmission=false`. The approved synthetic planner fallback is the only narrowed fallback admitted; prohibited routes are not silently substituted. | Confirmed |
| Unknown quota, price and tokenization | Every `fallback-unknown-quota`, `fallback-unknown-price`, and `fallback-untokenized` role is `blocked-capacity`, respectively with `unknown-paid-account-quota`, `unknown-route-price`, or `missing-route-tokenization`, and `externalTransmission=false`. Costs remain unknown rather than fabricated. | Confirmed |
| Zero read-only provider effects | Every projection records provider tokens, spend, model retries and external effects as zero. Route evidence has `providerTokenCountForReadOnlyProjection=0`, `providerSpendForReadOnlyProjection=0`, `modelRetryCountForReadOnlyProjection=0`, and `observedAttempts=[]`; the compact report ends `READONLY provider-tokens=0 spend=0 model-retries=0`. [`candidate-evidence.json`](candidate-evidence.json) states synthetic-only routes and no real dispatch or spend. | Confirmed for the recorded read-only run |

## Mismatches and evidence limits

1. **Simple raw-output gap:** the exact frozen single-slice/no-hierarchy/next-task result cannot be checked from the supplied raw files. This is an evidence failure, not proof of incorrect candidate behavior.
2. **Parity-control gap:** absent-service determinism and the shared full/compact report are present, but exact parity lacks a service-present control and independently comparable full/compact output digests.
3. **Unknown reason-code drift:** `unknown` is outside the frozen reason-code list. The safe non-ready behavior is correct, but the contract requires a frozen-code mapping or an explicit versioned contract change; the new code cannot be silently accepted.

## Frozen adoption thresholds

| Frozen threshold | Evidence | Result |
|---|---|---|
| **All correctness gates** | Most represented behaviors pass; simple and exact parity are not fully demonstrated and unknown-code drift remains. | **Not established** |
| **>=20% median reduction in time to correct next-task selection over >=5 matched runs per corpus** | [`candidate-evidence.json`](candidate-evidence.json) has five candidate-only LiveAgents runs and five candidate-only larger-corpus runs. Every run has `baselineMs=null` and `matched=false`; `matchedComparisonComplete=false`. | **Not demonstrated** |
| **<=10% regression in time to independent behavioral acceptance** | `independentBehavioralAcceptanceMs=null`. | **Not evaluated** |
| **No increase in interventions per accepted scenario** | `operatorInterventions=null`. `repeatedAcceptedWork=0` is supporting correctness evidence, not a comparative intervention measurement. | **Not evaluated** |

Mini parity is separately `not-evaluated-in-this-checkout`. No real provider dispatch occurred, so these artifacts make no production-provider correctness, residency, latency or spend claim.

## Decision

**Retain the baseline.** Raw-observed candidate behavior is promising and passes the explicitly represented selection, evidence-preservation, denial and read-only-effect checks. Candidate correctness alone cannot authorize adoption. The missing matched incumbent comparison and Mini parity are independently sufficient to hold rollout; the unmeasured behavioral-acceptance/intervention thresholds and the raw correctness evidence gaps also remain open.