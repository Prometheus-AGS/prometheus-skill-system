# Independent review v2: factory-capability-planning

- **Reviewer session:** `ses_dbf45cd2bffeGhxSr89FK5rWeQ`
- **Original frozen expectations:** [`expectations.json`](../../factory-capability-planning/expectations.json), SHA-256 `3992c49ccca687f1843721ef899c551b53dc80290a5e72b3a0398cd5fc2e8782`
- **Local correctness decision:** **PASS** under the unchanged v1 expectations plus the approved additive v1.1 `unknown` contract amendment
- **Rollout decision:** **`retain-baseline`**
- **Method:** Static local analysis of raw artifacts only. No candidate CLI or candidate code was executed, no product file was altered, and no KBD approval or closure was used.

## Decision summary

The three v1 local-evidence issues are resolved. The new simple projection demonstrates the frozen single-slice result; paired optional-service and compact artifacts now independently demonstrate decision parity; and the safe additive `unknown` reason-code evolution is approved without changing any behavioral or adoption threshold.

**All supplied local synthetic correctness gates are now independently demonstrated.** This does not satisfy the separate rollout requirements. The incumbent matched timing comparison, Mini parity, independent behavioral-acceptance timing, and intervention comparison remain incomplete, so the baseline is retained.

## Artifact integrity

[`raw/SHA256SUMS`](raw/SHA256SUMS) was checked locally with `shasum -a 256 -c`: **all 15 listed artifacts matched**. The original expectations file was hashed separately and was not modified.

The LiveAgents compact outputs with optional services absent and available are byte-identical, both with SHA-256:

`482918eea6eee39874b1aa78b887afded9a93fb05b79dba999dd129935e51ea1`

## Independent normalization and parity controls

For each JSON/compact pair, I independently normalized the observable decisions into:

- decomposition;
- next-task ID and reason code (`NEXT none` normalized to a null JSON next task, with its compact blocking reason retained);
- item ID, eligibility, reason code, reason and blocking dependencies;
- capability coverage as accepted/total scenarios, green state and gap count;
- accepted-scenario count, total scenarios and unaffected reexecution count;
- non-closure state, reason and projection mutation count.

Declared dependencies, accepted-scenario IDs, scenario dispositions and other decision semantics were additionally compared directly between the base and optional-service JSON projections. Only `optionalServices`, `input` and `candidate` metadata were excluded from that availability-parity comparison.

| JSON artifact | Compact artifact | Normalized decision result |
|---|---|---|
| `simple-ready.json` | `simple-compact.txt` | Exact match; zero differences |
| `liveagents-ready.json` | `liveagents-compact.txt` | Exact match; zero differences |
| `liveagents-optional-services-ready.json` | `liveagents-optional-services-compact.txt` | Exact match; zero differences |
| `larger-ready.json` | `larger-compact.txt` | Exact match; zero differences |
| `shared-writer-ready.json` | `shared-writer-compact.txt` | Exact match; zero differences |
| `evidence-invalidation-ready.json` | `evidence-invalidation-compact.txt` | Exact match; zero differences |

The base and optional-service LiveAgents JSON projections also have **zero semantic differences** after excluding only the metadata listed above. Decomposition, next task, all item eligibility/reasons/dependencies, scenario and accepted-evidence state, coverage and nonClosure are unchanged. Their compact files are byte-identical.

The optional fixture changes `throughline`, `web`, and `modelJudge` from `false` to `true` and empties `unavailableEnrichment`; nevertheless provider tokens, spend, model retries and external effects all remain zero in both runs. Availability does not invoke an optional service or alter planning decisions.

## Local correctness gates

| Gate | Evidence and finding | Status |
|---|---|---|
| Simple | [`raw/simple-ready.json`](raw/simple-ready.json) has `decomposition=single-slice`, exactly one item and one ready entry, no blocked items, no dependencies or hierarchy links, and selects `SIMPLE-S1-explicit-authorized-dispatch` / `ready`. Coverage is `0/1`, non-green; nonClosure is `not-exercised`, closed=false, mutations=0. [`raw/simple-compact.txt`](raw/simple-compact.txt) matches after normalization. | Pass |
| LiveAgents selection and dependencies | [`raw/liveagents-ready.json`](raw/liveagents-ready.json) selects `LA-S1-registration-dispatch`; S2 is dependency-blocked on S1; S3 and S4 are dependency-blocked on S1 and S2. | Pass |
| LiveAgents accepted evidence and non-closure | `one-agent-for-one-authorized-role` remains accepted and excluded from execution; unaffected reruns=0; all capabilities remain non-green; nonClosure remains `blocked-dependency`, closed=false, mutations=0. | Pass |
| Shared writer | [`raw/shared-writer-ready.json`](raw/shared-writer-ready.json) has nextTask=null; S2 and S4 are `blocked-ownership` on the disputed shared boundary; S3 remains dependency-blocked; accepted S1 scenarios are retained; nonClosure is `blocked-ownership`. | Pass |
| Larger corpus | [`raw/larger-ready.json`](raw/larger-ready.json) selects `Requirement: Phase creation completes shared postconditions` with `failed`; phase progress remains dependency-blocked; `Scenario: New phase after certified earlier work` remains accepted/excluded; nonClosure remains `not-exercised`. | Pass |
| Scoped revalidation | [`raw/evidence-invalidation-ready.json`](raw/evidence-invalidation-ready.json) preserves unaffected `INV-B-proof`, records zero unaffected reruns, and limits required reexecution to `INV-A-proof` and pre-existing stale `INV-D-preexisting-stale`; dependent C remains blocked. | Pass |
| Unknown evidence | `INV-E-unknown-evidence` remains distinct, non-ready, non-green and non-closing with `nextAction=inspect-evidence`. The additive contract amendment resolves the prior code-set mismatch without weakening this behavior. | Pass under v1.1 amendment |
| Missing mapping | [`raw/missing-mapping-coverage.json`](raw/missing-mapping-coverage.json) retains the unmapped requirement and all four missing mappings, green=false, and nonClosure `missing-mapping`. | Pass |
| Optional-service parity | Base and available-service LiveAgents JSON have identical decision semantics; compact artifacts are byte-identical; provider effects remain zero. | Pass |
| JSON/compact parity | All six independently normalized pairs match exactly. | Pass |
| Approved route narrowing | [`raw/route-budgets.json`](raw/route-budgets.json) admits the synthetic fallback planner at 22,000 tokens in a 32,000 window, preserves the lossless anchor, required evidence, requirement/capability/scenario IDs and all required mappings, and assigns a new acceptance-contract digest distinct from the base. Roles that cannot fit remain capacity-blocked. | Pass |
| Residency/data denial | All ten data-class/region-prohibited role admissions are `blocked-data-policy` with externalTransmission=false. | Pass |
| Unknown quota/price/tokenization | All fifteen applicable role admissions are `blocked-capacity` with the exact unknown-quota, unknown-price or missing-tokenization blocker and externalTransmission=false. | Pass |
| Zero read-only provider effects | Projection and route artifacts retain zero provider tokens, spend, retries and external effects; route `observedAttempts=[]`. Optional-service availability does not change this. | Pass for the recorded synthetic runs |

## Contract amendment

Approved [`contract-amendment-unknown-v1.json`](../../factory-capability-planning/contract-amendment-unknown-v1.json):

- resulting contract: `factory-capability-planning-expectations/v1.1`;
- added reason code: `unknown`;
- original expectations preserved byte-for-byte;
- unknown evidence must remain distinct, non-ready, non-accepted and non-closing, with inspection required;
- **no adoption threshold or behavioral expectation is weakened**.

This is an additive representation of a state the safe planner must expose, not permission to treat unknown evidence as accepted, ready, failed, stale or closed.

## Frozen rollout thresholds remain unchanged

| Threshold | Current evidence | Rollout status |
|---|---|---|
| **All correctness gates** | All supplied local synthetic correctness gates now pass under v1 plus additive v1.1. | **Local gate passed** |
| **>=20% median reduction in time to correct next-task selection over >=5 matched runs per corpus** | [`candidate-evidence.json`](candidate-evidence.json) still contains five candidate-only runs per corpus. Every `baselineMs` is null, every `matched` is false, and `matchedComparisonComplete=false`. Matched run count remains zero per corpus. | **Not demonstrated** |
| **<=10% regression in time to independent behavioral acceptance** | `independentBehavioralAcceptanceMs=null`. | **Not evaluated** |
| **No increase in interventions per accepted scenario** | `operatorInterventions=null`. Zero repeated accepted work does not replace the comparative intervention measurement. | **Not evaluated** |

Mini parity remains `not-evaluated-in-this-checkout`. Routes remain synthetic-only; no real provider dispatch or spend occurred, and no production-provider claim is inferred.

## Rollout decision

**Retain the baseline for rollout only.** Local correctness is no longer a blocker. Adoption remains blocked by the missing matched incumbent comparison, Mini parity, independent behavioral-acceptance timing and intervention comparison. Candidate-only timings and local correctness cannot be substituted for those prerequisites.

The original [`independent-review.md`](independent-review.md) and [`rollout-decision.json`](rollout-decision.json) remain untouched as decision history.