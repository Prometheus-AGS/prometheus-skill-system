# Porting contract and Freefall behavior inventory

## Scope and decisions

For each operation bind the source requirement, actor, profile, target, platform, source revision, fixture hash, expected sequence, independently observed state, planned control, decision owner and rollback version. Use a separate store for each attempt. Require a review reference for any approved divergence.

| Classification | Treatment |
|---|---|
| Required parity | Match command order, argument values, reasons, effects, state, clarification, uncertainty and terminal disposition exactly. |
| Approved correction | Record the prior defect, owner decision and signed replacement oracle. Retain the old failure as a control. |
| Stricter safety pending review | Keep the difference visible and block the affected scope until adjudicated. |
| Deferred capability | Record the missing path and owner. Exclude only by prior scope decision. |
| Unsupported target | Name the platform or adapter. Do not infer a result from another host. |

No weaker gate is acceptable. Do not rewrite a reference file to make a mismatch disappear. A stricter verdict or a missing case cannot pass through a whitelist.

## Independent observation

Use the exact expected JSON structure below for the generic `trace` mode. The status and recorder are supplied in two files, each containing its corresponding object plus the same nonempty string `taskId`. Capture this correlation from the real process and independent recorder. Do not derive one from the other.

```json
{
  "status": {"outcome": "completed", "clarification": false, "plannerTurns": 0},
  "recorder": {
    "effects": ["scroll 640 360 0 360"],
    "before": {"scrolled": 0},
    "after": {"scrolled": 1}
  }
}
```

Use the actual application schema to add fields for target binding, event identity, acknowledgement state or refusal details to the expected and observed records. Keep ordered effects as an array. Never collapse duplicate events. Preserve all decision-bearing fields during extraction. If source and candidate IDs differ, store a one-to-one mapping in the attempt, verify it and project both into that namespace. Declare one clock origin per interval before projection. The comparator performs no fuzzy matching, timestamp subtraction or implicit ID normalization.

Freeze the contract digest before executing the candidate. Keep the trusted oracle outside the candidate's write scope. Give each producer a separate evidence path, correlate their receipts and retain the source hashes. Reading a pair of files cannot establish their independent provenance. Missing trustworthy evidence blocks the claim even when the payloads match.

## Freefall observer

Reference [Freefall 0.3.0](https://github.com/GQAdonis/freefall/tree/67d375713405aab12cea4bc5eadab121d822af71) supplies the corpus and projection conventions under the [Freefall MIT license](../assets/FREEFALL-LICENSE). The comparator reads reference data locally. No network or Python is required. The [manifest](../assets/freefall.json) pins input hashes and the independent effects expected for each named profile. It binds the six files in scope, not an entire source tree. Record the actual pinned checkout, target and binary identity separately.

| Scenario | Projection and evidence |
|---|---|
| SK-06 | The historical baseline recorded 30 successful instant scrolls on 872 × 576 frames and 30 failed finds. Treat an unchanged find bar with a completion message as a false positive. |
| FR-01 | Compare 20,609 complete lines, 332 streamed sessions and 11,987 gate cases. The frozen pending inventory has zero rule and zero text exceptions. The observer reads actual Rust APIs. It checks the element and table binding before projecting their markers and retains reasons, stream boundaries, held-key decisions and confirmation-off behavior. |
| FR-02 | The 1,280 × 720 recording profiles are `scroll`, `scroll-interrupted` and `scroll-target-changed`. Preserve zero planner turns, exact coordinate order, terminal outcome and independent before/after state. Inject duplicate chunks or stop before approval through real session paths. The output must show exactly one or zero posts as specified. |
| Conditional coverage | `browser-find` and `clarify` define additional expected outputs only. Require a known browser and a separate non-browser policy control before claiming shortcut support. A real eligible host and a scripted planner are required where applicable. Unsupported features remain NOT_EXERCISED or BLOCKED according to the adopted scope. |

Do not extrapolate this profile to full Unicode sweeps, all text-deny probes, dynamic policy, voice, live planning, native input, host interoperability or resource performance. Preserve the original candidate's wider parity integrations as separately scoped entries.

### Candidate preparation

Use a disposable candidate, never the proven checkout. Include [freefall_observe.rs](../assets/freefall_observe.rs) as `clients/brain/service/examples/freefall_observe.rs` in that candidate before freeze. Stop on a conflicting file. It uses the existing freefall-gate, freefall-lines and serde_json dependencies and exposes no adapter for posting an action. The observation streams contain synthetic command text and must never be interpreted as shell commands.

### Adopted boundary packet

Use absolute paths. Set `skill` to the installed directory, `original` to the pinned source tree, `candidate` to the separate service workspace root and `attempt` to a fresh private directory. Capture each command, exit, hash and output separately. Stop the dependent comparison if any prerequisite failed.

```sh
node "$skill/scripts/compare.mjs" inventory "$original"
node "$skill/scripts/compare.mjs" inputs "$original" > "$attempt/inputs.json"
(cd "$candidate/clients" && cargo run --locked -p freefall-rs --example freefall_observe) \
  < "$attempt/inputs.json" > "$attempt/observed.json"
node "$skill/scripts/compare.mjs" compare "$original" "$attempt/observed.json"
node "$skill/scripts/compare.mjs" effects "$original" scroll "$attempt/status.json" "$attempt/recorder.json"
```

The first command reports inventory only. The second emits input rows with the expected outputs removed. The observer returns ordered projections using the packet's digest. Compare only against the corresponding frozen input receipt. The final command requires independent service and recording-adapter traces collected through the actual session. Repeat only for separately adopted profiles.

### Reading results

- **Exit 0** indicates successful inventory or extraction, or matching complete evidence within the exact comparison scope. It does not grant acceptance.
- **Exit 1** reports differences, including weaker verdicts, stricter decisions pending review, changed refusal reasons and unexpected effects. Corpus differences include totals and the first 20 zero-based locations. Use the pinned reference plus the private observation to inspect the underlying values.
- **Exit 2** indicates malformed or unavailable evidence, incorrect corpus size, mismatched fixture identity, an unapproved trace contract or an uncorrelated task. Identify the blocked claim.
- Negative controls must produce their expected reason. A crash or unreadable file cannot count as detecting a weaker verdict. Preserve the original receipt. Use isolated copies to challenge the checker with a weakened deny, duplicated effect or unchanged target despite reported success.

Attach the redacted report, observation digests, process-tree evidence for the Python-free candidate and any unsupported scopes to the adopted VLBV record. Keep the old build available. Roll back by withdrawing the candidate, revoking affected grants and inspecting uncertain effects before allowing any new action.
