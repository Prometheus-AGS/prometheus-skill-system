# KBD goal continuation

Before taking any action, invoke the installed `kbd-goal-check` for `{{GOAL_SLUG}}` and the current canonical phase. Use the checker's documented CLI. Pass the existing turn/review IDs when replaying observations. An invocation on resume without new observations reads the durable decision.

Only CONTINUE permits the named action. PASS ends a satisfied goal. Every STOP ends this session with its recorded reason, owner and decision; suppress the next prompt. Preserve failed receipts and unexercised obligations. These rules also govern goals whose saved condition predates the three-result checker.

At turn end invoke the checker with actual phase observations. Print its complete output, including canonical readiness, in the transcript before returning control to the evaluator. A native controller may use “end when the portable checker returns PASS or STOP for this goal.” Use the current session directly when that condition cannot be represented.
