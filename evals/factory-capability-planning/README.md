# Factory capability-planning pilot fixtures

These versioned, synthetic/non-production fixtures were frozen before candidate planner code was written. Independent expectations and source corpora remain unchanged; explicit pre-execution route-accounting refinements are digest-recorded in `manifest.json`. The production planner reads only these files; it does not require the original KnowMeet or KnowCraft checkouts, Throughline, web access, a model judge, or KBD writes.

## Provenance

- LiveAgents source snapshot: `sources/liveagents-phase-1-native-dispatch.md`, SHA-256 `28cb947ee01b877bf91ee4e42f540eb6312a569e33a69ff4d82b081771508d0a`.
- Larger corpus source snapshot: `sources/kbd-phase-consistency-spec.md`, SHA-256 `37a31af5bed715c7154ee4d23667cabcebdd326f5d02d78b95a5eb148c084c33` (21 requirements, 44 scenarios).
- Incumbent pack revision: `1fd964e47409971a21297b4ba44c0c5af0714d18`.
- `expectations.json` was authored independently in fresh context (`ses_dbf45cd2bffeGhxSr89FK5rWeQ`) with no candidate output visible. The implementation worker does not own those expectations or the adoption verdict.

`manifest.json` pins every fixture and source digest. Fixture evidence receipts are synthetic and exercise planning semantics only; they are not production KBD evidence.

## Frozen adoption rule

All correctness gates must pass. Across at least five matched baseline/candidate runs per corpus, adoption requires at least a 20% median reduction in time to correct next-task selection, no more than 10% regression in time to independent behavioral acceptance, and no increase in interventions per accepted scenario. Report all runs and denominators. Retain the incumbent if any gate fails or the benefit is not achieved.