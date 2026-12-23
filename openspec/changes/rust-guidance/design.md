## Context

Update `skills/rust/prometheus-rust-workspace`, both async guides, performance, best-practices and generator references. Remove conflicting early-check advice. Use stable, target-appropriate examples, retained task handles and supervised shutdown. Replace blanket allocator, lock and release recommendations with workload-specific tradeoffs. Distinguish an Arc reference increment from copying underlying data. Covers PRS-R01–R03 and PRS-F01.

## Decisions

Use one workspace policy and route to optional installed specialists with bundled fallbacks. Treat lock, allocator and release settings as decisions requiring evidence.

## Risks and rollback

- SK-01 — Missing routes drop guidance
- SK-02 — Stale context invalidates evidence
- SK-07 — Preview and effect are separate

Invalidate dependent receipts on drift. Do not resume old grants. Restore the prior generation only after reconciling any outstanding effects.

## Evidence

- [ ] **SK-01** Given an isolated installation with optional specialists absent, when a maintainer requests a Rust service change, then select the minimum available guidance, resolve flattened references and use local fallbacks. Demonstrate detection of a deliberately broken reference.
- [ ] **SK-02** Given a changed feature and a request for an early Clippy run, when routing the task, then flag stale context and defer the command. A receipt from before the approved boundary must not qualify.
- [ ] **Lifecycle** Given a supervised subscription, when a window closes or cancellation arrives, then observe shutdown or explicit incomplete cleanup. Verify portable signal handling on each claimed target and detect a detached task.
- [ ] **SK-07** Given faster preview and unchanged effect, when interpreting the result, then limit the claim to feedback. Reject unrelated percentile subtraction, an unmeasured allocator claim and platform extrapolation.
