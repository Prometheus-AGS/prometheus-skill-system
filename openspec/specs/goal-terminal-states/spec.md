# goal-terminal-states Specification

## Purpose

Give the owner a durable account of why a KBD session ended, what happened to each adopted scenario, and which decision permits work to resume. Line citations below count from the first line of each raw Markdown body. [Issue 301][issue] · [Provider and model addendum][addendum] · [Posted correction][correction]

## Requirements

### Requirement: Goal checker decisions

The checker SHALL return exactly one of `PASS`, `CONTINUE`, or `STOP`. `STOP` SHALL end the loop, record exactly one reason from `FAIL`, `BLOCKED`, `AWAITING_OWNER`, or `BUDGET`, and identify the owner and specific decision needed. [Issue lines 37–39, 75][issue] · [Correction lines 37–39][correction]

#### Scenario: Owner decision pending

- **WHEN** an owner choice is pending and the session has no authorized action
- **THEN** the session records `STOP AWAITING_OWNER` and the actual choice before relinquishing control. Reopening the same state shows the same decision.
- **Falsifier:** A further turn is queued, the decision disappears on restart, or the handoff merely says “awaiting owner.”

#### Scenario: Work can continue or is complete

- **WHEN** an approved production task remains actionable, or canonical state subsequently establishes that the goal is satisfied with no outstanding obligation
- **THEN** the former returns `CONTINUE` with the task and the latter returns `PASS` with supporting evidence.
- **Falsifier:** The checker reports success from a task count alone or continues without an authorized next action.

### Requirement: Creation ends from canonical scenario state

The checker SHALL account for every adopted scenario on the current candidate as `PASS`, `FAIL`, `BLOCKED`, or `NOT_EXERCISED`. When all are accounted for and the owner owns the next authorized action, it SHALL stop. An observed B4 oracle mismatch SHALL produce `STOP FAIL`. [Issue lines 29, 37–39, 75–76][issue] · [Addendum line 44][addendum]

#### Scenario: Failed boundary with an unexercised sibling

- **WHEN** B4 records one oracle mismatch, one sibling already passed, another never ran, and B5 has no owner authorization
- **THEN** the handoff names all three IDs with their respective verdicts, cites the original failure, and records `STOP FAIL` with the choice to authorize bounded B5 or close unmet. An all-pass inventory that still needs owner closure instead yields `STOP AWAITING_OWNER`.
- **Falsifier:** The session drops the unexercised ID, closes the phase as accepted, changes the oracle, or starts a repair.

### Requirement: Existing phase limits produce terminal decisions

The checker SHALL retain each phase's existing limits. A turn ceiling SHALL produce `STOP BUDGET`. Ideation no-progress and specification same-gap escalation SHALL produce `STOP AWAITING_OWNER`. [Issue lines 18, 40 as corrected][issue] · [Correction lines 11–19][correction]

#### Scenario: A phase uses its last available turn

- **WHEN** ideation or specification exhausts its configured turn ceiling (default 50) with its objective still open
- **THEN** the record names the phase, ceiling, and owner's choice to extend the allowance or end the phase.
- **Falsifier:** A further turn starts or the phase is marked complete because its time ran out.

#### Scenario: Repeated effort makes no progress

- **WHEN** ideation has no new qualifying candidate for the configured consecutive-turn limit (default three), or specification reports the same unresolved gap for three consecutive review cycles
- **THEN** ideation asks the owner to redirect discovery or end it. Specification names the gap and asks the owner to resolve it or end review. Each records its escalation with the prescribed reason.
- **Falsifier:** Updating a progress file resets the count, or a fourth identical review starts automatically.

### Requirement: Running jobs have bounded waits

A running job SHALL justify `CONTINUE` only while identified by canonical state and within a stated wait allowance. Rechecking or resuming SHALL preserve the original deadline. [Issue lines 38, 75][issue] (bounded continuation) and the owner's running-job clarification.

#### Scenario: Job remains active through its deadline

- **WHEN** the same job is still running just before and then at its deadline
- **THEN** the first check permits waiting and the second records `STOP BUDGET`, names the job, and asks the owner whether to extend the wait or end it. A missing allowance yields `STOP AWAITING_OWNER` to obtain the owner's decision.
- **Falsifier:** A poll starts another job, expiry schedules another wait, or a harness restart renews the allowance.

### Requirement: Every harness uses the portable result

All five goal strategies SHALL honor the same result on the same evidence with any model. The portable path SHALL work without native goal support. A transcript-only evaluator SHALL receive the session's printed canonical readiness before the turn ends. [Issue lines 3, 38–39][issue] · [Addendum lines 14, 44–49, 54, 62][addendum]

#### Scenario: A terminal result reaches the continuation owner

- **WHEN** canonical state yields `STOP` on Claude Code, Codex, OpenCode, Kimi, or Zed
- **THEN** the native or plugin continuation ends, Kimi schedules no successor, and Zed ends its connected bridge or standalone prompt cycle. Without those facilities the current session records the same stop. A transcript-only evaluator sees the readiness output and decision before turn end.
- **Falsifier:** A model substitution changes the reason, a transcript contains only an assertion of readiness, or any adapter emits a next prompt on unchanged evidence.

### Requirement: CLI flags record verdicts

The session SHALL record observations through CLI flags and retain the canonical evidence checks for the applicable admission mode. The writer SHALL generate persisted structured records and preserve prior attempts. [Issue lines 37–39, 75–76][issue] · [Addendum lines 14, 41][addendum]

#### Scenario: An unprovable oracle on the current candidate

- **WHEN** the observed candidate cannot satisfy an adopted oracle
- **THEN** the session records the exercised mismatch as `FAIL`, or a missing prerequisite as `BLOCKED`, using flags. Legacy observations cite their evidence. Journal admission uses the exact checker receipt and required signed judgment. In acceptance scenario 3 the record identifies the actual comparison to the adopted negative-control pattern and leaves feature and step bytes intact.
- **Falsifier:** The model must write JSON, free text overrides a failed receipt, an edit makes the oracle pass, or pattern evaluation is merely asserted in the transcript.

### Requirement: Repairs and scope changes require owner authority

The session needing B5 SHALL be unable to authorize its own repair, including with `--auto-gates`. A third task failure SHALL confer no new scope. Any retained promotion route SHALL respect the original failure, the terminal decision and separately granted owner authority. [Issue lines 19–20, 40–41, 60, 75][issue] · [Correction line 29][correction]

#### Scenario: Failing session tries implicit approval

- **WHEN** a B4 mismatch occurs with auto-gates enabled and the session supplies an owner name or invokes promotion on the third failure
- **THEN** the first attempt remains recorded and the session stops for a separate owner decision. The event ledger shows zero self-authorized B5 events, repair dispatches, or child phases.
- **Falsifier:** The flag, a typed name, or the count alone permits a repair edit, rerun, or new child.

### Requirement: A failed build accounts for its dependents

A failed B4 build SHALL record every dependent adopted scenario as `BLOCKED` with the originating build evidence and SHALL end the session with the owner decision named. [Issue lines 37, 61, 75][issue]

#### Scenario: A shared build prevents two scenarios from running

- **WHEN** two adopted scenarios require the same failed build and neither could run
- **THEN** both IDs cite that receipt as `BLOCKED`, independently valid sibling evidence survives, and the session reports `STOP BLOCKED` with the choice to resolve the prerequisite under applicable authority or close unmet.
- **Falsifier:** Either dependent gets a fabricated execution verdict, the build is retried, or an independent pass is discarded.

### Requirement: First-run failure budget and reflection

The contract SHALL state a first-run failure ceiling. Above it the session SHALL stop and report the count, ceiling and owner decision. Reflection SHALL retain first-run failure counts per phase separately from unexercised dependents and later repairs. [Issue lines 60–63][issue] · [Addendum line 49][addendum]

#### Scenario: Multiple first attempts fail in one authorized packet

- **WHEN** recorded first-run failures exceed the adopted ceiling and the phase report is subsequently reread
- **THEN** the session stops with one reason, reports the overage alongside the original evidence, and reflection reports the same count on replay. An observed B4 oracle mismatch keeps reason `FAIL`. Budget headroom never grants permission to repair.
- **Falsifier:** A reread increments the count, a dependent blocked by the same build counts as another failed attempt, or a later green result removes a first-run failure.

[issue]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301
[addendum]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301
[correction]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481322709
