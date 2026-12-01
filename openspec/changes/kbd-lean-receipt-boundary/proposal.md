## Why
A user must be able to clear a single validation without asking whether the whole phase is complete, preserve evidence from other items and close only when independently allowed.

## What Changes
- Bind the native receipt and closure predicates to a checked Lean proof via Rust extraction.
- Record a scoped receipt without a preceding whole-phase readiness scan.
- Preserve canonical authority, existing workflows and replay. Use the same native implementation in Full and Mini.
- Ship the next compatible minor release. No decision model, migration or changes to authorization.

## Impact
KBD per-item record and close, proof tooling for maintainers, Full and Mini release metadata. No Lean runtime installation requirement.
