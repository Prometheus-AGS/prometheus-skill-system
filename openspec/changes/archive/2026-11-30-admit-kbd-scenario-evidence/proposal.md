## Why

Issue #273 asks an operator to be able to repair one failed behavior and close a phase while retaining independently proven behaviors. Full 1.20.0 records item attempts, but its worklist can select a later receipt and its terminal evaluator reconstructs evidence from local files. Neither gives an operator a durable decision about one scenario.

## What Changes

- Allow new phases to adopt journal-backed scenario admission and query the exact blockers, evidence needed and next authorized action.
- Admit results independently with immutable receipt references. Re-evaluate applicability across candidate changes and keep decisions reconstructible after restart.
- Use the existing locked disposition writer for direct and wrapper close. Give Full and Mini a versioned contract and common conformance examples.

## Capabilities

### New Capabilities

- `kbd-scenario-admission` — per-scenario VLBV acceptance, applicability, readiness and terminal consumption.

### Modified Capabilities

None.

## Impact

The change spans the adopted contract, Rust KBD runtime and public CLI, item and close adapters, orchestration guidance and local integration evidence. It consumes the scoped gate from #270 and the inventory/repair authority from #271. Mini packaging belongs to Mini #109. Existing phases retain their original close semantics.

## Implementation baseline and delivery

Use PR #272 at `ec07eef85d3e0c58a29b903f0d2d18844e9abf1e` or its merged equivalent. Its signed native grant governs the first scoped execution (#270). Its freeze and repair authority govern inventory membership (#271). For #273 the operator adopts an observable predicate and checker per scenario. The native writer verifies the enrolled harness's captured checker observation, or the designated reviewer's signed observation for subjective work, before admitting the result. When the last blocker clears, the authorized installed workflow invokes canonical close.

OpenSpec owns this change's implementation checklist and resume point. Qualify the combined candidate on a new Skill System phase and identify its installed executable by digest. Use the existing read-only UAR comparison for historical compatibility. The Full repository supplies the common machine-readable contract and conformance corpus to Mini #109. Cross-provider framing experiments are optional post-change research.
