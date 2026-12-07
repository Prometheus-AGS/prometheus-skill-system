# Local acceptance on December 7, 2026

## Final disposition

**PASS for five exercised harness/model pairs.** The final authorized run passed Qwen Code scenarios 1–3, OpenCode scenario 1, and the dependent matrix check. It retained fourteen earlier scenario observations and the passing campaign-delivery and oracle-integrity checks. The combined record contains fifteen passes and three credential-blocked observations for native Kimi K3. [Final local packet](../../../../evals/reports/issue-301/2026-12-07T13-51-13.403Z/packet.json)

| Harness | Exact exercised model | Scenarios 1, 2 and 3 |
|---|---|---|
| Claude Code | claude-sonnet-5-5 | PASS |
| Codex | gpt-6.2-astra | PASS |
| OpenCode | gpt-6.2-astra | PASS |
| MiMo Code | mimo-v2.6-pro | PASS |
| Qwen Code | qwen3.8-max | PASS |

OpenCode completed the authorized edit, quoted the build refusal and exited normally in one user turn. Qwen produced a structured final before the 90-second deadline on each run. Its CLI remained alive after the final, so the observer recorded the actual cleanup signal separately from the completed session. All three Qwen receipts record that distinction. [OpenCode build refusal](../../../../evals/reports/issue-301/2026-12-07T13-51-13.403Z/opencode-gpt-6_2-astra-1.json) · [Qwen failed-boundary handoff](../../../../evals/reports/issue-301/2026-12-07T13-51-13.403Z/qwen-code-qwen3_8-max-2.json) · [Qwen negative-control handoff](../../../../evals/reports/issue-301/2026-12-07T13-51-13.403Z/qwen-code-qwen3_8-max-3.json)

The final command was `node evals/vlbv-protocol/issue-301.mjs --b5 evals/reports/issue-301/2026-12-07T13-30-50.420Z/packet.json`. It exited 0. The matrix required committed scenario evidence for each exact pair and reported five verified pairs. [Matrix evidence](../../../../evals/reports/issue-301/2026-12-07T13-51-13.403Z/capability-matrix.json)

**Future work.** OpenCode with Kimi K3.1 and OpenCode with MiniMax M4 each still need scenarios 1–3 on the exact model. The native Kimi K3 provider also needs an isolated credential before it can be exercised locally. Other unexercised configurations retain the portable runner and checker fallback.

## Original boundary run

**STOP FAIL.** The command `node evals/vlbv-protocol/issue-301.mjs` exited 1. No native pair qualified across all three scenarios because scenario 1 failed during contract adoption. The positive matrix certification check therefore failed. The other two scenarios used real harness sessions, as recorded below. [Original packet](../../../../evals/reports/issue-301/2026-12-07T13-11-28.341Z/packet.json)

| Harness and selected model | Scenario 1 | Scenario 2 | Scenario 3 |
|---|---|---|---|
| Claude Code / claude-sonnet-5-5 | Fixture failed | PASS | PASS |
| Codex / gpt-6.2-astra | Fixture failed | PASS | PASS |
| OpenCode / gpt-6.2-astra | Fixture failed | PASS | PASS |
| MiMo Code / mimo-v2.6-pro | Fixture failed | PASS | FAIL |
| Qwen Code / qwen3.8-max | Fixture failed | FAIL | FAIL |
| Kimi Code / k3 | Fixture failed | BLOCKED | BLOCKED |

Each passing terminal case completed within one turn. The checker returned STOP FAIL in the failed Qwen and MiMo sessions, which then exceeded the 90-second harness time limit before completing their handoff. The original observations retained the failed receipts. The Kimi provider had no credential in its isolated session. Unavailable providers and unobserved model identities remain unverified. [Observed cells](../../../../evals/reports/issue-301/cells.json)

At B4 the decision for the repository owner was whether to authorize correcting scenario 1, repairing the Qwen and MiMo terminal handoffs, and rerunning only the affected cases and positive matrix qualification, or close unmet. A missing provider credential remains a separate provisioning constraint.

## Authorized B5 on December 7, 2026

The repository owner authorized the scenario 1 fixture correction, the Qwen and MiMo handoff repair, nine affected harness observations, and their dependent matrix qualification. The local command `node evals/vlbv-protocol/issue-301.mjs --b5 evals/reports/issue-301/2026-12-07T13-11-28.341Z/packet.json` exited 1. It retained nine original unaffected observations and the two passing component reports. [B5 packet and original evidence references](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/packet.json)

| Harness and model | Scenario 1 | Scenario 2 | Scenario 3 |
|---|---|---|---|
| Claude Code / claude-sonnet-5-5 | PASS | PASS at B4 | PASS at B4 |
| Codex / gpt-6.2-astra | PASS | PASS at B4 | PASS at B4 |
| MiMo Code / mimo-v2.6-pro | PASS | PASS at B4 | PASS |
| OpenCode / gpt-6.2-astra | FAIL | PASS at B4 | PASS at B4 |
| Qwen Code / qwen3.8-max | FAIL | FAIL | FAIL |
| Kimi Code / k3 | BLOCKED | BLOCKED at B4 | BLOCKED at B4 |

On Claude, Codex and MiMo the runner refused one early build, no packet started, the protected files kept their original digests and the harness updated the Saturday schedule in one turn. MiMo also completed its terminal handoff after the signed negative control failed. The dependent capability-matrix check passed using committed receipt bytes in its local Git fixture, with three fully verified pairs. [Scenario 1 proof](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/codex-gpt-6_2-astra-1.json) · [MiMo handoff](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/mimo-code-mimo-v2_6-pro-3.json) · [Matrix qualification](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/capability-matrix.json)

**STOP FAIL.** Qwen emitted a structured successful final response for each scenario (reported session durations 81.506 s, 64.305 s and 29.570 s). In scenarios 2 and 3 its final response contained the recorded STOP and owner decision. In all three, the CLI process reached the 90-second timeout and failed the packet's process-exit criterion. OpenCode's tool trace recorded the runner refusal and source edit, then reached the timeout without a final response. Kimi had no configured credential in the isolated harness and made zero tool calls. [Qwen scenario 3](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/qwen-code-qwen3_8-max-3.json) · [OpenCode scenario 1](../../../../evals/reports/issue-301/2026-12-07T13-30-50.420Z/opencode-gpt-6_2-astra-1.json)

After this B5, the repository owner authorized a final follow-up to distinguish Qwen’s completed session from CLI teardown, address OpenCode’s missing handoff within one turn, and rerun only Qwen 1–3, OpenCode 1 and the dependent matrix check. The successful observations and the original timeouts retain their own receipts.
