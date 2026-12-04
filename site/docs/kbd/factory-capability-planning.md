---
title: Factory capability planning
sidebar_label: Factory capability planning
description: Read-only capability selection, evidence coverage, and actual model-route budgets.
---

# Factory capability planning

`shared/scripts/factory-capability-plan.mjs` projects an adopted requirement index without writing KBD state, creating a second backlog, invoking a model, or requiring Throughline. It is opt-in and never issues a closure decision. Existing KBD closure, receipts, and release workflows remain authoritative and unchanged.

## Immutable input

The versioned index schema is `schemas/factory-capability-planning-index.schema.json`. A manifest pins the input and source digests; the loader refuses unlisted or changed bytes. Requirement and scenario IDs remain stable, accepted evidence carries its receipt and evidence dependencies, and every slice names dependencies, one writer, a write boundary, allowed effects, user impact, harm, unblock value, and evidence cost.

The portable pilot inputs and independent expectations are under `evals/factory-capability-planning/`. Their receipts are synthetic and non-production.

## Read-only commands

```bash
node shared/scripts/factory-capability-plan.mjs ready --index evals/factory-capability-planning/fixtures/liveagents.json
node shared/scripts/factory-capability-plan.mjs blocked --index evals/factory-capability-planning/fixtures/liveagents.json --format text
node shared/scripts/factory-capability-plan.mjs why --index evals/factory-capability-planning/fixtures/liveagents.json --id LA-S2-admission-capacity
node shared/scripts/factory-capability-plan.mjs coverage --index evals/factory-capability-planning/fixtures/larger-corpus.json
```

The deterministic decomposition is one single slice, capability slices, dependency-first work, or a bounded design decision. Among eligible unresolved slices, ordering is user impact, harm, unblock value, time to credible evidence, then stable ID. An operator override is explicit and revisioned:

```bash
node shared/scripts/factory-capability-plan.mjs ready \
  --index evals/factory-capability-planning/fixtures/larger-corpus.json \
  --override 'Requirement: Position distinguishes stage and lifecycle' \
  --rationale 'Operator chooses the independent position outcome first' \
  --revision override-1
```

A blocked override is reported, not promoted. Missing mappings cannot produce green coverage. Accepted scenarios retain their receipts and are not reselected; scoped invalidation marks only affected accepted evidence stale. Fingerprints remain suspected-cause evidence and never create automatic tasks.

Full JSON and compact text render the same next task, blockers, reason codes, coverage, accepted evidence, and non-closure state. Optional services do not change those decisions.

## Actual route budgets

The route schema is `schemas/factory-capability-route-budgets.schema.json`. Each route records the effective provider/proxy/model and alias resolution, account/region checked against the slice's approved residency set, data boundary, tokenizer, observed context/input/output/reasoning accounting, capabilities, price or plan quota, and local resource limits. Unknown paid quota is blocked, not free.

```bash
node shared/scripts/factory-capability-plan.mjs budget --routes evals/factory-capability-planning/fixtures/route-budgets.json --role planner
node shared/scripts/factory-capability-plan.mjs report \
  --index evals/factory-capability-planning/fixtures/liveagents.json \
  --routes evals/factory-capability-planning/fixtures/route-budgets.json \
  --format text
```

For a shared window, admission requires serialized input + visible output + applicable in-window reasoning + safety margin to fit. The serialized input includes instructions, tools, attachments, skills, turns, and selected context. The lowest deployed or local resource limit wins. Included reasoning is counted once.

Planner, builder, critic, judge, and summarizer envelopes carry explicit reserves, retry/time limits, and concurrency. Worst-case cost includes uncached tokens, explicit per-attempt tool and retrieval charges, and all allowed attempts; cache discounts affect cost only. Unknown prices or charges block, while explicit numeric zero is required for a free route. `primaryRouteId`, not a route-name convention, determines fallback identity. The lossless anchor is never compacted away. A fallback is re-tokenized and rechecked for fit, capabilities, quota, and data permission. A route with a different tokenizer must provide `tokenizedSlice` accounting; otherwise it returns `missing-route-tokenization` rather than reusing the primary packet size. Narrowing is allowed only within explicitly declared `narrowableSupplementalTokens`; the lossless anchor and `requiredEvidenceTokens` must fit intact. A route- and role-specific narrowed-slice manifest must preserve all required IDs, evidence references, and mappings, revalidate serialized parts, and carry a newly computed narrowed-contract digest linked to the base digest. Missing or invalid manifests block. The output names the narrowed slice, retains source references for excluded supplemental material, and never marks excluded evidence verified.

The read-only projection itself uses zero provider tokens, zero model retries, and zero provider spend. Route-budget fixtures describe synthetic routes and do not authorize a real dispatch.

## Usage reconciliation

Pass an array of observed attempts to compare actual route usage with the reserved estimate:

```bash
node shared/scripts/factory-capability-plan.mjs reconcile \
  --routes evals/factory-capability-planning/fixtures/route-budgets.json \
  --actual /path/to/non-production-attempts.json
```

The result retains actual route, tokens/resources, retries, cache and spend, estimates and deltas, and accepted outcome. Cost never changes behavioral acceptance.

## Acceptance and rollout

The frozen acceptance protocol requires correct next-task and dependency decisions on LiveAgents and the larger corpus, no unaffected accepted reruns, no false closure or unauthorized effects, and explicit capacity/data-policy blockers. Adoption compares the pinned incumbent and isolated candidate over identical inputs and retains the incumbent when the predeclared benefit is not achieved. Mini evaluates the same contract in its own checkout.