## Why

KBD applies whole-phase readiness even when a prepared validation is independent. During a validation-only window it also needs to enforce the agreed work inventory at the canonical writer. These gaps stall focused progress and allow new scope to inflate a validation queue. See issues #270 and #271.

## What Changes

- Admit a finite operator-signed sequence for one existing, independently prepared item through the native gate.
- Record a run-wide membership freeze when an enrolled operator explicitly enters validation-only mode. Enforce it in canonical submission and replay.
- Preserve the parent packet and approved repair routes. Maintain historical closure and ordinary B4/B5 behavior.

## Capabilities

### Modified Capabilities

- `kbd-phase-consistency`: bind focused validation and freeze work membership in canonical authority.

## Impact

The native CLI and KBD runtime own the trust boundary. Existing adapters and worklist readers must convey the result without inventing work or gate evidence. The first use requires a compatible authoritative writer set. The PR does not modify or validate UAR.
