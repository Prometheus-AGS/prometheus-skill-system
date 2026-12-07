# Claude Code

KBD owns ideation and specification. Claude Code may own native continuation for creation when the current controller can end the session on both terminal results. Otherwise use the portable checker directly in the current session.

## Native creation goal

Set the condition to “end when the portable checker returns PASS or STOP for this goal.” Run the installed `kbd-goal-check` before every turn ends. Print the full output, including the canonical readiness record, for the transcript evaluator. A STOP ends continuation with the recorded reason and named owner decision. Leave the phase disposition and original evidence intact. On CONTINUE take only the indicated action.

## Human gates and budgets

Use the existing owner gate for candidate selection and specification approval. Record a pending choice as STOP AWAITING_OWNER. Reaching a turn ceiling records STOP BUDGET. Three no-progress ideation turns (default), or three specification reviews with the same gap, escalate locally through the checker. Pass the existing token budget to the native controller when available. Host-confirmed exhaustion is reported to the checker. Auto-gates can authorize a configured phase transition only.
