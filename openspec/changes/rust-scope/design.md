## Context

Give the release owner a reproducible comparison of agent decisions and product behavior. Freeze the current and candidate pack generations, current consumer and prior proven build, and isolated legacy reference. Record full revisions, lockfiles, fixtures, toolchains, policy, permissions, data restrictions, rollback IDs and target matrix. Treat the PRS-03 budgets as proposals pending adoption.

## Decisions

Bind source, locks, fixtures, features and target before comparing runs. A paired trial varies only the pack. Use the [machine-readable matrix](../../../scripts/rust-pilot/contract.json) and [scope](profiles.md) for scope and controls.

## Risks and rollback

- PRS-BASE — Mismatched inputs invalidate a comparison

Invalidate dependent receipts on drift. Do not resume old grants. Restore the prior generation only after reconciling any outstanding effects.

## Evidence

- [ ] **Given** the three baselines, **when** preparing the OpenSpec change, **then** map SK-01–SK-10 and FR-01–FR-08 to requirements, actors, profile, risk, oracle, positive and negative controls, evidence owner, authorization and repair limits. Explicitly defer unsupported scopes.
- [ ] **Given** identical tasks and profiles, **when** freezing the paired comparison, **then** vary only the pack. Fix model, harness, sampling, budget, permissions and source. Predeclare counterbalanced fresh sessions, hidden controls and independent scoring. Use one deterministic run per arm and three paired generative sessions per task and combination unless amended before execution.
- [ ] **Given** a matching manifest and a copy with a changed feature or fixture hash, **when** evaluating readiness, **then** admit the matching scope and reject the changed evidence. Include the owner-adopted contract and documented budget decisions.
