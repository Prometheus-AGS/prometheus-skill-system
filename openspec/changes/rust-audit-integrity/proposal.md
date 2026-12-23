## Why

A skipped analyzer could appear clean. See #308.

## What Changes

Change `tools/prometheus-rust-auditor/src/phases/`, the CLI and its skill together. Remove CI generation from aggregate inspection. Keep workflow creation behind explicit preview and write intent, preserving existing files on conflict. Enumerate requested, completed and unavailable coverage, including the pending partition and autonomous implementations. Document migration for JSON, SARIF, text and existing callers. Covers PRS-A01 and PRS-E01.

## Capabilities

### New Capabilities

- `rust-audit-integrity` — Trustworthy inspection

### Modified Capabilities

None.

## Impact

**Blocked by** Prometheus-AGS/prometheus-skill-system#306 (W0).

Unblocks W5 and W7. Later analysis phases depend on this exit contract.

Keep the baseline immutable. No publication in this phase.
