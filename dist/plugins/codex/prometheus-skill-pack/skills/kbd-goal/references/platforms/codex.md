# Codex CLI

Use the KBD checker with or without a native Codex goal. When a native controller is available, set its condition to “end when the portable checker returns PASS or STOP for this goal.” A controller that can express success alone must yield to the plain-session path before starting the loop.

## Native integration

The repository's optional `scripts/kbd-goal-codex-setup.sh` installs the continuation and budget templates under `~/.codex/goals/`. Supply the current project, goal slug and phase ID to the session. Ideation and specification use their KBD review and owner gates.

The continuation prompt runs the checker before work. Publish its full output, including canonical readiness, before ending the turn so a transcript-only evaluator sees the decision. PASS ends a satisfied goal. STOP ends continuation, preserves the scenario verdicts, and names the owner's decision. Only CONTINUE permits its named action.

On host-confirmed token exhaustion, the budget prompt passes `--budget-exhausted tokens`. Resume consults the checker first and returns any unchanged STOP without another work turn.
