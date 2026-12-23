## Why

Stale context invalidates evidence. A blanket lock can conceal stale data. Replay can duplicate the effect. See #309.

## What Changes

Ship `rust-context-builder` and `rust-diagnostic-reasoning` under `skills/rust/` with shared, versioned context and decision schemas. Resolve manifests, caller paths, target, features, toolchain, public contracts, error ownership and resource lifetime from bounded local inputs. Preserve diagnostic origin, primary and related spans, assumptions, alternative designs and cost. Use read-only workspace roots, redaction, explicit truncation and freshness checks. Covers PRS-C01/C02, D01 and T01.

## Capabilities

### New Capabilities

- `rust-context-diagnostics` — Local diagnosis

### Modified Capabilities

None.

## Impact

**Blocked by** Prometheus-AGS/prometheus-skill-system#307 (W1).

Coordinates the stop-path example with Prometheus-AGS/freefall-rs#48. W5 owns the executable consumer change.

Keep the baseline immutable. No publication in this phase.
