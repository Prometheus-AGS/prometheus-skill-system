# Incumbent baseline feasibility

## Conclusion

The pinned incumbent has a real runnable KBD worklist/readiness CLI, but it has no semantics-compatible requirement-index/next-task projection for the frozen LiveAgents and larger-corpus expectations. Faithfully adapting those fixtures would require new baseline planner logic, which would not measure the unmodified incumbent.

## Existing entry point

```bash
node "$INCUMBENT/shared/scripts/kbd-item-run.mjs" worklist --project "$SCRATCH_PROJECT" --phase "$PHASE"
```

A valid run needs an isolated signed KBD project and adopted contract. Legacy worklist returns sorted `open[]`, `cleared[]`, reasons, and next actions, but no selected next task. Scenario-admission readiness returns `selectedId` using integer priority and scenario ID, not requirement-DAG dependencies or the frozen ranking/aggregation semantics.

## Why automated matched comparison is not honest

- LiveAgents and larger-corpus IDs require mapping to KBD scenario IDs.
- KBD file dependencies are evidence-invalidation inputs, not requirement-DAG edges.
- The incumbent cannot represent the frozen blocked-sibling and accepted-child/requirement aggregation semantics without added logic.
- Native priority ordering is not the candidate's user-impact/harm/unblock/evidence-time ordering. Precomputing equivalent priorities would create a new baseline algorithm.
- Synthetic planning receipts are not canonical KBD evidence; real checker/control gates would be needed.

Raw incumbent process latency is measurable in a signed scratch fixture, and a different explicitly KBD-native benchmark is possible. Neither supplies the frozen matched comparison by itself.

## Allowed paths

1. **Independent operator baseline:** show the unmodified incumbent artifacts/worklist to an operator, time correct next-task selection on the frozen corpora, and pair those observations with candidate operation. Preserve all raw timings and interventions. This path is selected; use `bash scripts/factory-capability-operator-baseline.sh` with five independent operators and the protocol at `evals/factory-capability-planning/operator-baseline-protocol.md`.
2. **Separately approved KBD-native benchmark:** version the benchmark and acceptance contract explicitly; do not present it as the original frozen corpus comparison.
3. **Retain baseline:** leave task 4.1 incomplete and make no adoption/archive claim.

See the read-only investigation session `ses_dbebf188effeQ1A226e5bWSa6h` for file/line citations. No incumbent code, canonical KBD state, or production service was changed.