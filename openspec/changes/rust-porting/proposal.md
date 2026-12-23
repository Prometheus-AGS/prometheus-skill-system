## Why

Legacy failures need explicit review. Denials must survive porting. Completion can conceal missing effects. See #310.

## What Changes

Deliver `rust-behavioral-porting`, a fixture manifest, behavior inventory, comparison rules and auditable divergence report for PRS-P01. Reuse existing Rust parsing and gate components. Preserve origin, license and hashes. Classify required parity, reviewed correction, stricter safety pending review, deferred behavior and unsupported targets. Keep the legacy comparator isolated from the Python-free candidate and never double-post during replay.

## Capabilities

### New Capabilities

- `rust-porting` — Observable parity

### Modified Capabilities

None.

## Impact

**Blocked by** Prometheus-AGS/prometheus-skill-system#309 (W3).

Use the scoped inventory from Prometheus-AGS/freefall-rs#2 and record consumer evidence under Prometheus-AGS/freefall-rs#48. Coordinate parser, policy and protocol evidence with Prometheus-AGS/freefall-rs#5 and Prometheus-AGS/freefall-rs#8. Only supported FR-02 paths enter this pilot.

Keep the baseline immutable. No publication in this phase.
