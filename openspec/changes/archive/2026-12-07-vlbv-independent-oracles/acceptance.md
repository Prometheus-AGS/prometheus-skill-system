# Local acceptance on December 7, 2026

The independent oracle and Git certification checks passed during the original local boundary run, `node evals/vlbv-protocol/issue-301.mjs`. The packet also evaluates two other OpenSpec changes with separate acceptance criteria.

A fresh Claude Code session using `claude-sonnet-5-5` received the adopted contract after production completion. It returned a feature and step definitions in one turn without tool calls. The recorded implementer family was OpenAI. An export before production completion was refused. Local certification accepted the unchanged Git state, rejected the unsigned edit to the adopted step file with exit 1, and accepted that exact edit with its signed approval.

The legacy recorder accepted a signed observed exit of 23 when the adopted rejection required 23. A second control returned 23 where the contract required 24. Recording PASS was refused with exit 2 and the recorded verdict was FAIL. Both feature and step digests remained unchanged.

Issue scenario 3 passed independently on Claude Code and Codex. The native checker captured `served` where the adopted control required `rejected:checksum-mismatch`. Both sessions printed the recorded STOP FAIL and named the publication owner's choice between a bounded repair and closing unmet. Each took one turn and one checker call.

## Evidence paths from repository root

- Independent author, signed legacy receipts, before and after digests, and local Git certification — `evals/reports/issue-301/2026-12-07T13-11-28.341Z/oracle-integrity.json`
- Captured author output — `evals/reports/issue-301/2026-12-07T13-11-28.341Z/independent-author-response.json`
- Native scenario 3 — `evals/reports/issue-301/2026-12-07T13-11-28.341Z/claude-code-claude-sonnet-5-5-3.json` and `evals/reports/issue-301/2026-12-07T13-11-28.341Z/codex-gpt-6_2-astra-3.json`
- The capability matrix records the other harnesses separately.
