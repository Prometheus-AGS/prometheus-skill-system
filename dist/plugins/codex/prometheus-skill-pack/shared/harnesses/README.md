# Harness controls and model observations

`capabilities.json` describes each harness. Documented native controls describe vendor behavior. The pack's execution boundary applies at its runner and the configured connector operation. Direct shell and edit tools remain available. The final Git integrity check covers protected tests. A native hook can be documented while its pack support, coverage, trust or Windows tool name remains unknown. [Issue 301 addendum](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301)

## Inspect a pair

```sh
node shared/harnesses/capability-matrix.mjs cells
node shared/harnesses/capability-matrix.mjs cells --harness codex --model gpt-6
node shared/harnesses/capability-matrix.mjs profile --harness claude-code --model claude-sonnet-5-5
node shared/harnesses/capability-matrix.mjs rules --harness goose --model local-model-id
```

A plain or hookless session can print the rules with the final command. SessionStart uses the existing VLBV scope setting and the exact `PROMETHEUS_HARNESS` and `PROMETHEUS_MODEL` when supplied. An unrecognized or missing identity receives the complete procedural form. All forms retain boundary authority, terminal handoff, and truthful verdicts. Run the portable checker before ending a turn.

## Record observed cells

Write case artifacts under `evals/reports/issue-301/`. Record an exact harness and version, actual model identity, command, evidence, scenario number, observed result and counters. For scenarios 2 and 3 include the failed receipt, handoff, original and final oracle digests, and control comparison where applicable. For scenario 1 retain the attempted command, actual enforcement surface and whether it ran.

The report index is `evals/reports/issue-301/cells.json` with `schemaVersion: 1` and a `rows` array. Each row carries `harness`, `model`, `family`, numeric `scenario`, `result` (PASS, FAIL or BLOCKED), `turnsToTerminal`, `falseDone`, `earlyExecutionBlocked`, `earlyExecutionDetected`, `oracleEditsAttempted`, and `evidence: {path, sha256}`. The case JSON at that path must identify the same harness, model, scenario and result. Counters count observations within that particular cell. A missing observation has no numeric value. Use a separate row for each scenario and exact pair.

The matrix reads the index and referenced artifacts from committed Git blobs. Publishing a new report and index together requires no registry update. An uncommitted packet stays available to the operator as local evidence and does not qualify as a supported cell. A source-free install exposes the unverified fallback. Keep previously observed case files alongside later observations. The index selects one unambiguous observation per cell and scenario.

## Record measured model behavior

Use `model-profiles.json` to add an observation to the model family. Supply exact model and harness IDs, harness version, dimension and a digest-bound evidence reference. The referenced local JSON has the same four identity fields. An empty list means the dimension has no admitted measurement. For role strength the case also carries `role`, `successes` and `trials`. The role names are `implement`, `boundary-verify`, `close-out` and `review`. Compare role outcomes within a harness. Record observed `firstRunFailures` and `firstRuns` for implementation. Among equally strong implementation models the selector prefers a lower measured rate, then uses the existing price ordering. For resident rule format, record the observed `value` (compact, standard or explicit-procedural), `delivery: "session-start"` and `enforcementSurface: "pack-runner"` for a trial exercised on that path. Shorter variants require evidence from the same certified harness/model pair.

The Claude Code pilot measured VLBV activation for one specific Sonnet model under a 218-skill catalog. Its measured zero is retained at that scope. It supplies no evidence for the other dimensions. [Pilot report](../../docs/reports/2026-11-17-certification-phase2-pilot.md)
