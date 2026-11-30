# Preserve the signed UAR journal across a CLI replacement

## Why

The Mac Pro operator cannot use the new focused-validation CLI when its journal reader rejects an existing signed task 3.3 event. The old installation can read the exact history and report the completed task and 165/177. The published PR branch needs that previously qualified reader and command behavior as well as its focused and validation-only features.

## What changes

Reuse the qualified task handoff implementation from the sealed handoff child, merge the four overlapping native files, and retain the existing command documentation. Bind the combined binary to disposable compatibility and existing focused/freeze proof, then require an exact read-only comparison of the real journal before any installed replacement.

## Capabilities

- `kbd-phase-consistency` gains an exact native-reader continuity rule for existing signed handoff records.

## Impact

One Skill System change and task. No Cargo pin, pack release lane, UAR record, deployment writer or validation-list change. The same PR receives the fix. The approved installed pair remains the fallback until the exact replacement passes.
