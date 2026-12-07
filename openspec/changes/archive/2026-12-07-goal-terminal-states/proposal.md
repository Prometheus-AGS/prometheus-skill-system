# Proposal

## Why

A KBD session can have a recorded boundary failure and still receive an instruction to keep working until everything passes. The owner needs the session to end with the original evidence and a concrete decision, including on a harness without a native goal loop. [Issue 301, sections 1 and 4](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301)

## What Changes

- **BREAKING** for goal-check consumers that assume two results. The checker returns exactly `PASS`, `CONTINUE`, or `STOP`. A stop carries one reason and the decision the owner must make. Only an authorized next action permits continuation.
- Derive creation outcomes from canonical readiness and a verdict for every adopted scenario. A B4 mismatch ends the session with `STOP FAIL`. A failed build records its dependent scenarios as blocked. Preserve the first attempt for the owner and for phase reflection.
- Apply the existing ideation and specification limits. Record a turn ceiling as `STOP BUDGET` and a no-progress or repeated-gap escalation as `STOP AWAITING_OWNER`. Bound waits for running jobs. [Posted correction](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481322709)
- Use one checker across Claude Code, Codex, OpenCode, Kimi and Zed. Record verdicts through CLI flags. Print canonical readiness before ending a turn wherever the evaluator sees only the transcript. [Provider and model addendum](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301)
- Require separate owner authority for B5, including with `--auto-gates`. Surface a proposed child phase as an owner scope decision. Adopt a first-run failure budget and report the count per phase.

## Capabilities

### New Capabilities

- `goal-terminal-states` governs the session result, evidence, continuation and handoff to the owner.

### Modified Capabilities

None. The checker consumes existing scenario admission and phase disposition.

## Impact

The affected surfaces are the goal launcher, checker, harness instructions, verdict and authorization writers, and reflection. The change preserves the existing boundary definitions and local build, verification, test-infrastructure and release processes. Its implementation evidence comes from issue acceptance scenarios 2 and 3, once at the final local boundary. This proposal requests owner review of promotion policy, wait and first-run budgets, and the evidence required for legacy B5 approval. [Design](design.md) · [Behavioral requirements](specs/goal-terminal-states/spec.md) · [Implementation tasks](tasks.md)
