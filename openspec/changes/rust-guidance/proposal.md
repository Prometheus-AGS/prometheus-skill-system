## Why

Missing routes drop guidance. Stale context invalidates evidence. Preview and effect are separate. See #307.

## What Changes

Update `skills/rust/prometheus-rust-workspace`, both async guides, performance, best-practices and generator references. Remove conflicting early-check advice. Use stable, target-appropriate examples, retained task handles and supervised shutdown. Replace blanket allocator, lock and release recommendations with workload-specific tradeoffs. Distinguish an Arc reference increment from copying underlying data. Covers PRS-R01–R03 and PRS-F01.

## Capabilities

### New Capabilities

- `rust-guidance` — Installed Rust guidance

### Modified Capabilities

None.

## Impact

**Blocked by** Prometheus-AGS/prometheus-skill-system#306 (W0).

Coordinate with the existing installed-profile tooling. No new compiler hooks or automatic dependency installs.

Keep the baseline immutable. No publication in this phase.
