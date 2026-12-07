---
name: kbd-goal-evaluator
description: >
  Relay the recorded KBD goal decision, owner action, and canonical readiness to
  the current harness. Use for independent, evidence-based goal evaluation.
disable-model-invocation: false
allowed-tools:
  - Read
---

# Goal condition evaluator

Read the full output of the portable `kbd-goal-check` command supplied by the calling session. Relay its actual first line and evidence, including canonical readiness for a transcript-only controller. If the output is missing, require the calling session to run the checker before dispatch. The caller records the result through the CLI.

PASS ends a satisfied goal. CONTINUE permits its single named action. STOP with FAIL, BLOCKED, AWAITING_OWNER or BUDGET ends the session with the recorded owner decision. Only the existing owner workflow can authorize a bounded repair. Do not synthesize a verdict by grading free-form text or inferring completion from a file or exit status.
