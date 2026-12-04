# Independent operator baseline protocol

Purpose: complete the frozen matched incumbent/candidate acceptance comparison without adding planner logic to the incumbent. This is a non-production human-operator study, not an automated claim about the incumbent CLI.

## Participants and allocation

- Five independent operators, numbered 1–5. Each operator contributes one incumbent/candidate pair for LiveAgents and one pair for the larger corpus.
- No operator may inspect candidate source code, frozen expected answers, prior operator records, or these instructions' reviewer section before submitting.
- Odd operator numbers use incumbent→candidate for LiveAgents and candidate→incumbent for the larger corpus. Even numbers reverse those assignments. This counterbalances order without repeating the same condition for one operator.
- An operator may use only the documents opened by the wizard for that run. No search, hints, or correction after the timer starts; any help actually received is recorded as an intervention.

## Runs

Run once per operator:

```bash
bash scripts/factory-capability-operator-baseline.sh
```

Each of the four runs records mode, corpus, order, start/submission timestamps, time to selected task, selected task ID, blocked-reason summary, and intervention count. The wizard appends to a mode-0600 JSONL file under `evals/reports/factory-capability-planning/operator-runs/` and skips a run already completed by the same operator on resume.

Incumbent runs open the unmodified incumbent planning/model-assignment snapshots plus the shared source/input artifacts. Candidate runs open the accepted compact projection. Candidate code and expected answers are never displayed.

## Approved input pin and execution order

`evals/factory-capability-planning/operator-input-pin.json` pins incumbent revision `1fd964e47409971a21297b4ba44c0c5af0714d18`, manifest `evals/factory-capability-planning/manifest.json` at SHA-256 `e09ac6dfa04aa4993bfd8439683093eaff5e1dc3d673ec3eec793919f4224ded`, and the exact artifact relative-path/SHA-256 set for every corpus and mode.

Each incumbent record must contain only its corpus source and fixture plus the two incumbent documentation snapshots. Each candidate record must contain only the accepted compact artifact for that corpus. The scorer verifies current manifest/artifact bytes and requires every operator record to match the pin exactly, making the approved bytes identical across all five operators. Missing, additional, reordered-with-different-content, or drifted artifacts are rejected; the manifest must not be changed after computing the pin.

Counterbalanced labels are necessary but insufficient: for each operator and corpus, the `pairOrder=1` run's `submissionEpochMs` must be less than or equal to the `pairOrder=2` run's `startedEpochMs`. The scorer rejects any contrary timestamp sequence.

## Independent reviewer

After all five files exist, the independent reviewer prepares judgments conforming to `evals/factory-capability-planning/operator-review.schema.json`, then runs:

```bash
node scripts/factory-capability-operator-score.mjs \
  --operator <operator-1.jsonl> --operator <operator-2.jsonl> \
  --operator <operator-3.jsonl> --operator <operator-4.jsonl> \
  --operator <operator-5.jsonl> \
  --review <reviewer-judgment.json> \
  --input-pin evals/factory-capability-planning/operator-input-pin.json \
  --output <new-operator-score.json>
```

The output must be new and cannot overwrite an input. `--input-pin` is optional and defaults to `evals/factory-capability-planning/operator-input-pin.json`. The independent reviewer scores every submission against the unchanged frozen expectations plus the approved v1.1 `unknown` amendment. The reviewer must:

1. Verify the exact pinned revision, manifest digest and per-run artifact path/hash sets, five matched pairs per corpus, counterbalanced labels and chronological execution order.
2. Score correctness without allowing post-submission corrections; retain incorrect or censored runs.
3. Measure active independent review time and determine time to accepted behavior. Waiting time between operator and reviewer sessions is reported separately, not hidden inside active time.
4. Compute per-pair interventions and accepted-scenario denominators, median time to correct selection, median active time to independent behavioral acceptance, and all raw denominators.
5. Apply the frozen thresholds unchanged: all correctness gates; >=20% median reduction in correct-selection time; <=10% regression in independent acceptance time; no increase in interventions per accepted scenario.
6. Record a new reviewer-owned decision. Mini parity remains a separate gate in Mini's own checkout.

Do not replace missing or incorrect runs with candidate-only automated timings. Do not drop failures or claim adoption from local correctness alone.