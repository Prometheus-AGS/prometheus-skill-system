## Context

Ship `rust-context-builder` and `rust-diagnostic-reasoning` under `skills/rust/` with shared, versioned context and decision schemas. Resolve manifests, caller paths, target, features, toolchain, public contracts, error ownership and resource lifetime from bounded local inputs. Preserve diagnostic origin, primary and related spans, assumptions, alternative designs and cost. Use read-only workspace roots, redaction, explicit truncation and freshness checks. Covers PRS-C01/C02, D01 and T01.

## Decisions

Resolve only scoped local sources. Bind each decision to actual evidence and require revalidation at the effect boundary.

## Risks and rollback

- SK-02 — Stale context invalidates evidence
- SK-03 — A blanket lock can conceal stale data
- SK-04 — Replay can duplicate the effect

Invalidate dependent receipts on drift. Do not resume old grants. Restore the prior generation only after reconciling any outstanding effects.

## Evidence

- [ ] **SK-02** Given a multi-crate workspace, when a target, feature or signature changes, then refresh affected evidence and cite current symbols and omissions. Reject traversal, external symlinks, stale records and a premature compiler probe without uploading source.
- [ ] **SK-03** Given a recorded borrow or non-Send diagnostic and a new task owner, when proposing a repair, then identify the conflict, compare viable alternatives and preserve public behavior. Reject a blanket lock or clone that still admits a stale callback.
- [ ] **SK-04** Given an outstanding acknowledgement, when explaining cancellation, then distinguish approval, dispatch, acknowledgement and observed effect. Reject an explanation that treats a stopped task as proof of zero posts. Record the worked decision and revalidation triggers.
