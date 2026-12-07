# Kimi Code

Kimi's optional `/goal next` queue can dispatch a successor immediately on completion. Keep the queue empty across the decision boundary. Use the current session directly if a queued successor cannot be suppressed.

## Skill Discovery

Kimi Code auto-discovers SKILL.md skills from `~/.kimi-code/skills/` and
injects them into the system prompt. KBD ships both `kbd-goal` and
`kbd-goal-check` here. Skills are invoked via `/skill:<name>` or auto-triggered
by the agent when the keyword triggers match.

## Queue and owner gates

1. At turn end invoke the installed `kbd-goal-check`. For ideation and specification, include the completed turn ID and critic or reviewer observations.
2. Publish the checker output. On CONTINUE, enqueue at most the single authorized action. Check again before taking it. PASS ends a satisfied goal.
3. On any STOP, end the current goal without queuing a review, repair, or next phase. A pending `pmpo-elicit` checkpoint produces STOP AWAITING_OWNER with the actual choice. Retain the checkpoint for the owner.
4. After an owner response, reconcile the checkpoint through `pmpo-elicit-resume.sh` and read the checker decision before scheduling. Use the same procedure when resuming a pre-existing goal with a pass-only stopping condition.

When auto-gates is enabled it affects the configured phase transitions. A B5 repair still requires separately attributable owner authority.
