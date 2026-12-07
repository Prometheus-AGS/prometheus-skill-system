---
name: kbd-goal-check
license: MIT
description: >
  Evaluate the current KBD goal from canonical phase readiness and its evidence.
  Use before scheduling another turn, at a phase limit or owner checkpoint, and
  on session resume. Works on every harness and in a plain session.
metadata:
  version: '2.0.0'
  author: Prometheus AGS
  category: process
  tags: "process, goal, evaluator, terminal-state"
triggers:
  keywords:
    - /kbd-goal-check
    - check goal condition
    - evaluate goal
    - is goal met
    - goal stopping condition
---

# Check a KBD goal

Run the packaged checker from any harness. Resolve `scripts/check.mjs` relative to this skill. The project is the KBD-managed working tree. A goal slug selects an existing goal; a plain creation session can omit it. Pass the registered phase ID if the caller already knows it.

```sh
node "<kbd-goal-check>/scripts/check.mjs" --project "<project>" --goal "<slug>" --phase "<phase-id>"
```

Emit `Starting kbd-goal-check — <slug or phase>` before the check. Print the complete command output in the transcript before ending the turn, including the readiness JSON when available. Then emit `Completed kbd-goal-check — <slug or phase> (<result>)`. The command records the session decision. Use its first line to control dispatch. A command error means the check could not record a decision; show the diagnostic and leave successors unscheduled.

## Owner handoff

For an owner-facing report on any harness, including Qwen Code and MiMo Code, choose the handoff form on the first invocation:

```sh
node "<kbd-goal-check>/scripts/check.mjs" --project "<project>" --phase "<phase-id>" --handoff
```

Run the checker once with `--handoff`. Return its stdout verbatim as your final response and end the turn. A STOP hands the next decision to the named owner. The output contains the scenario verdicts, available signed comparison values and receipts, owner decision and actual canonical readiness. An unavailable comparison is reported there. The default form remains available to machine consumers that need the full JSON decision record.

| First line | Action |
|---|---|
| `PASS` | End the satisfied goal. |
| `CONTINUE` | Take only the named authorized action. |
| `STOP FAIL` | Retain the observed B4 mismatch and present the owner's bounded-repair or close-unmet decision. |
| `STOP BLOCKED` | Present the unavailable prerequisite, affected scenarios and owner's decision. |
| `STOP AWAITING_OWNER` | Present the actual pending choice, including no-progress escalation. End the session. |
| `STOP BUDGET` | State the exhausted allowance and owner's choice to extend or end. |

Every STOP ends the loop. Leave the phase disposition and authority for B5 to the existing owner workflow. An unchanged stop survives handoff and resume. Render the checker's owner, decision and evidence directly. Record scenario observations through the recording CLI flags or exact checker receipts. The writer serializes its own record.

## Phase observations

- **Ideation.** For each completed turn add `--turn-id <stable-turn-id>` and repeat `--survivor <candidate-id>` for each qualifying candidate observed. A turn with no new survivor still has a turn ID. Preserve IDs across replay.
- **Specification.** For each completed review add `--turn-id <stable-review-turn-id> --review pass|fail` and repeat `--gap <stable-gap-id>` for every unresolved gap. Use consistent gap identities across consecutive reviews. A replay of the same review uses the original turn ID.
- **Creation.** The checker reads the bound scenario inventory and current candidate. An unattempted adopted ID remains NOT_EXERCISED. An exercised mismatch yields STOP FAIL. Every adopted ID gets a verdict before handing an owner-controlled action back.
- **Running job.** If local readiness identifies a running job, use `--job <canonical-gate-id>` and the owner's explicit `--wait-until <ISO-deadline>`. Preserve that deadline across polls and resumes. Without an allowance, hand the decision back to the owner. To apply an explicit extension, pass the new deadline and `--wait-decision <recorded-owner-decision-id>`. The canonical decision summary must be `Extend wait for <job> from <original-ISO> until <new-ISO>` using UTC timestamps with milliseconds.
- **Host token limit.** When the host reports exhaustion, pass `--budget-exhausted tokens` and publish the result. A read-only check without a new turn ID must never be counted as another review.

Run the same checker in Claude Code, Codex, OpenCode, Kimi, Zed and sessions without native goal support. Only CONTINUE authorizes a successor. For a transcript-only controller, use the condition “end when the portable checker returns PASS or STOP.” A STOP is a completed handoff to the owner.
