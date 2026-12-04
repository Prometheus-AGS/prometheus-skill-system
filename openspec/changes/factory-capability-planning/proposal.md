# Proposal

## Why

After Analyze and Spec, long adopted requirement sets still make it hard for an operator to identify the highest-value independently provable outcome, understand blocked siblings, and dispatch a model route that can actually hold the required context. Improve KBD Plan without making KBD the authority for this change or altering its established phase-closure and release behavior.

## What Changes

- Add a canonical, versioned requirement/capability/scenario index and a read-only ready/blocked/coverage projection over adopted requirements and existing KBD state. Missing mappings, stale evidence, dependencies, ownership conflicts, and capacity or policy blockers remain explicit.
- Make Plan choose and explain one of four outcomes: a capability slice, one coherent single slice, dependency-first sequencing, or a bounded design decision. Rank eligible work by user impact, harm, unblock value, and time to credible evidence rather than list order or fingerprint frequency.
- Share requirement IDs, eligibility ordering, reason codes, and evidence semantics with Mini. Full may provide a richer projection; Mini may provide a compact view over identical inputs. Throughline remains optional, and no second backlog or phase-state writer is introduced.
- Add per-slice, per-role route envelopes for the effective provider/proxy/model: verified context and input/output limits, reserved visible output and reasoning, serialized-context accounting, data permissions, spend or plan quota, retries, time, and concurrency. Recompute fit and permissions on fallback; narrow the slice or report a blocker instead of dropping required context.
- Standardize the change on exactly OpenSpec 2.3.0. Use the standalone binary with a reproducible version pin shared with Mini, refresh project-local generated integrations without enabling lifecycle actions, and plan installer/docs/pin alignment without requiring a global npm upgrade or a floating latest.
- Evaluate a pinned incumbent against isolated candidates using the LiveAgents Phase 1 dispatch plan and one larger real requirements set. Independent reviewers define expectations and acceptance, measure time to accepted behavior and interventions, and retain the baseline if the candidate does not materially help.
- Defer Cucumber Rust cutover, KnowDecision, cross-project orchestration, and new comparison infrastructure. Existing phase closure, receipts, and release workflows remain unchanged.

## Capabilities

### New Capabilities

- `capability-work-planning`: Versioned requirement mapping, deterministic capability decomposition, read-only eligibility and coverage projections, one-writer ownership, and preservation of independently accepted evidence.
- `model-route-budgeting`: Provider-route-specific context, output/reasoning, quota, retry, time, concurrency, and data-permission budgets, including fallback refit and explicit capacity blockers.

### Modified Capabilities

None. Existing KBD phase consistency, scenario admission, receipts, and release requirements are constraints on this change, not specifications being rewritten.

## Impact

- **Planning and status:** KBD Plan guidance, requirement-index and read-only projection code, Full/Mini shared reason and evidence contracts, and operator documentation.
- **Model dispatch:** Existing task-model assignment guidance and route metadata consumed before dispatch; no new provider, worker runtime, mandatory service, or automatic fallback chain.
- **Tooling:** Exact OpenSpec 2.3.0 pins, standalone binary retrieval in the skills-package installation path, project-local generated OpenSpec integrations, and contributor documentation. No global tool upgrade is required.
- **Acceptance:** Read-only LiveAgents and larger-requirements fixtures, pinned incumbent/candidate comparisons, independent reviewer records, and measured adoption evidence. No production inputs or duplicated external effects.
- **Governance:** Native OpenSpec owns this proposal and its implementation lifecycle. KBD is the system under evaluation and does not approve, gate, or close changes to itself.
