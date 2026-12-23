## Context

Deliver `rust-behavioral-porting`, a fixture manifest, behavior inventory, comparison rules and auditable divergence report for PRS-P01. Reuse existing Rust parsing and gate components. Preserve origin, license and hashes. Classify required parity, reviewed correction, stricter safety pending review, deferred behavior and unsupported targets. Keep the legacy comparator isolated from the Python-free candidate and never double-post during replay.

## Decisions

Keep the legacy baseline independent. Use a Rust observer over the public parser and gate and a separate effects ledger. Report every missing row.

## Risks and rollback

- SK-06 — Legacy failures need explicit review
- FR-01 — Denials must survive porting
- FR-02 — Completion can conceal missing effects

Invalidate dependent receipts on drift. Do not resume old grants. Restore the prior generation only after reconciling any outstanding effects.

## Evidence

- [ ] **SK-06** Given a known legacy failure and a valid command, when comparing final outcomes, then preserve valid behavior and flag the defect. A terminal success flag without the intended fixture change must fail.
- [ ] **FR-01** Given pinned parser and gate fixtures, when the production path handles complete, split, malformed and Unicode input, then match canonical arguments, order and refusal reasons. Report corpus counts and pending exceptions. Detect a deliberately weakened verdict.
- [ ] **FR-02** Given scripted streams, when duplicates, interruptions or target changes arrive, then compare ordered effects, clarification, terminal state and independent fixture state. Verify planner-free scrolling and target-restricted shortcuts where supported. Reject a duplicate effect or false success. Mark unexercised voice and planner paths explicitly.
