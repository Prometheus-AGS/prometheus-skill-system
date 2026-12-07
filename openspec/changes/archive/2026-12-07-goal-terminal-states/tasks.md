# Tasks

Complete the production changes before authoring or running acceptance scenarios. The issue defines one final local integration batch for this change. [Issue 301, lines 70–83](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301) · [Owner decisions and design](design.md) · [Spec delta](specs/goal-terminal-states/spec.md)

## 1. Canonical goal decision and evidence

- [x] 1.1 Record the owner's choices on promotion, the wait allowance, the first-run failure ceiling, and proof of B5 authority under auto-gates. Carry approved settings into adoption and document the handling of older contracts. The decision record must distinguish approved values from proposals.
- [x] 1.2 Implement the portable checker against canonical phase readiness, current candidate and bound scenario inventory, including legacy ledger or whole-packet evidence. Return exactly the three specified results and persist a revision-bound session handoff. On replay, the original stop, reason, owner, decision and evidence must be recoverable without a dispatch or phase close.
- [x] 1.3 Add flag-based recording of observed legacy verdicts and terminal decisions. Keep legacy entry-file consumers and journal receipt admission compatible. The canonical writer must preserve evidence identity and the original attempt, even when an operator later approves a repair.
- [x] 1.4 Account for build-dependent scenarios from the failed prerequisite receipt. Record first-run failure consumption and expose it through `kbd-reflect`. A shared build failure must remain individually identifiable alongside its dependent blockers, adopted ceiling and phase count.

## 2. Authorization and continuation

- [x] 2.1 Enforce independently attributable B5 approval on authorization and consumption for legacy and frozen paths. Apply the same rule under `--auto-gates`. Apply the owner's promotion decision to the helper and its callers. A failed session must hand back the decision before any repair edit, rerun or child-scope mutation.
- [x] 2.2 Evaluate the existing ideation and specification limits using completed turns and phase-specific progress. Persist job identity and wait deadline. Each limit must produce its specified STOP reason and concrete decision, with no extra turn on a repeated read.
- [x] 2.3 Update `kbd-goal/SKILL.md` lines 73, 145–151, 155, 160, 169 and 173, and `kbd-goal-check/SKILL.md` lines 71 and 111–112. Align the launcher defaults, phase templates, evaluator instructions, `kbd-loop` handoff and Codex prompts. The authored examples and resume path must direct an owner-pending session to STOP even if an older goal contains a pass-only condition.
- [x] 2.4 Connect Claude Code, Codex, OpenCode, Kimi and Zed (ACP and standalone) to the same result. Include plain-session fallback. Transcript-only evaluators must receive actual canonical readiness before turn end. A terminal result must suppress native continuation, queued successors and prompt injection as applicable.

## 3. Final local acceptance

- [x] 3.1 After all production work is complete, prepare issue scenarios 2 and 3 for the existing real-harness eval entry points under `skills/testing/vlbv/evals` and `evals/vlbv-protocol`. Use an adopted, observable negative-control pattern on the existing admission path. Preserve feature and step digests before observation. The packet must identify the candidate, scenario IDs, evidence destinations, turn budget and actual harness/model pairs.
- [x] 3.2 Run both scenarios once in one local final batch. For scenario 2 retain the B4 mismatch and terminal turn, verify `STOP FAIL` names the owner decision, and record zero repair edits, reruns or unauthorized B5 events. For scenario 3 retain `BLOCKED` or `FAIL`, unchanged feature and step digests, and the comparison of captured control output to the recorded pattern. Missing comparison evidence leaves scenario 3 unverified.
- [x] 3.3 Publish the results in the local evidence record with exact commands, harness/version/model, turns to terminal state, false completions, oracle-edit attempts and observed verdicts. Label unexercised pairs unverified with their fallback. Stop for an owner decision on a failed packet.

The initial local packet and the owner-authorized Codex-only B5 completed acceptance. Both harnesses passed scenarios 2 and 3. [Local acceptance record](acceptance.md)
