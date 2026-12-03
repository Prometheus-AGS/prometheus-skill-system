# kbd-scenario-admission Specification

## Purpose

Let an operator retain each independently proven user behavior and see precisely what prevents the adopted phase from closing.

## Requirements

### Requirement: Readiness for an adopted inventory
The runtime SHALL expose a read-only, revision-bound projection of every required scenario in a phase explicitly adopting scenario admission, including contract identity, exact unresolved IDs, stable reason codes, required evidence and next authorized action. All adapters SHALL render the same decisions.

#### Scenario: Query an incomplete phase
- **WHEN** an operator requests readiness after A is accepted and B fails
- **THEN** only B is unresolved, its reason and permitted next action are visible, and no dispatch, event or disposition occurs.

### Requirement: Independent durable decisions
The canonical writer SHALL validate one scenario under lock against its adopted requirement, scope, effective authority, attempt, exact execution receipts, candidate provenance, observed behavior and dependent control. It SHALL journal versioned decisions and reconstruct them on replay.

#### Scenario: Scoped repair
- **WHEN** A passes through an eligible focused first run with a sibling unfinished, B fails and the operator repairs B through its authorized scope
- **THEN** admitting fresh proof for B clears B alone and A retains its original applicable receipt without another dispatch.

#### Scenario: Insufficient proof
- **WHEN** a receipt belongs to another candidate or attempt, lacks per-item lineage or behavior evidence, records a rejected control or comes from an interrupted execution
- **THEN** the scenario stays unresolved with the applicable typed reason, including when the command exited successfully or an adapter supplies a free-text resolution.

#### Scenario: Concurrent admission and restart
- **WHEN** two writers submit identical, conflicting or stale decisions and the process restarts
- **THEN** exact replay adds zero events, competing or stale decisions cannot overwrite an accepted fact, and replay restores the same receipt identities and blockers.

### Requirement: Bounded applicability
The runtime SHALL bind artifacts, inputs, dependencies, deployment/environment and evidence digests per scenario and retain acceptance only where continuity can be proved.

#### Scenario: Change impact
- **WHEN** an independent input, a shared dependency, an environment or the adopted requirement changes
- **THEN** known affected IDs become invalid, independently proven IDs stay accepted, and unknown impact blocks every ID within the unprovable scope with an explicit reason.

#### Scenario: Later unrelated receipt
- **WHEN** another attempt settles in the same scope
- **THEN** the earlier accepted item's immutable receipt still resolves and incompatible provenance cannot be combined into a passing result.

### Requirement: One terminal decision
Direct and wrapper close SHALL check current applicability, authority and other exit conditions under the canonical writer lock and commit at most one disposition.

#### Scenario: Change between query and close
- **WHEN** readiness reported no blockers but a relevant fact changes before close
- **THEN** close returns a typed conflict with the current open IDs or actual gate reason and emits no terminal decision.

#### Scenario: Close and replay
- **WHEN** all required scenarios are currently accepted, other gates hold and the operator closes through either route
- **THEN** the journal contains one terminal disposition and an exact retry through either route adds no event.

#### Scenario: Historical phase
- **WHEN** a phase with no adopted admission mode replays or closes
- **THEN** it follows its existing contract and local ledger files cannot opt it in or import unproven passes.

### Requirement: Blocker-directed execution
Native readiness SHALL order eligible blockers by operator-adopted priority and break ties by stable scenario ID. The skill SHALL follow that order within the frozen inventory.

#### Scenario: Repeated refusal
- **WHEN** the same refusal recurs without new facts
- **THEN** the installed workflow starts zero additional runs, including after handoff, and names the responsible owner, required action or architecture decision without expanding the phase or dispatching accepted siblings.

### Requirement: Adopted checker and authenticated observation
The operator SHALL adopt the starting condition, expected observable result, checker identity/version, dependency scope, required control and repair path. Changes to the expectation, checker or inventory SHALL require existing amendment authority. The native writer SHALL evaluate authenticated observation bytes against the adopted predicate.

#### Scenario: Enrolled harness proves checker provenance
- **WHEN** the enrolled harness runs the pinned checker and authenticates the observation captured outside the repair agent's write authority
- **THEN** the writer verifies the observation bytes and their bindings to the attempt, exact execution receipts, adopted scenario, candidate, environment and control before deciding admission.

#### Scenario: Signed but insufficient evidence
- **WHEN** the command succeeds but the signed assertion fails to demonstrate the outcome, the referenced bytes are missing or altered, or the supplied PASS file is agent-editable with unproven provenance
- **THEN** the writer reports the missing or invalid proof and leaves the ID unresolved.

#### Scenario: Subjective observation
- **WHEN** the requirement calls for a named reviewer's judgment
- **THEN** missing judgment identifies that reviewer as the blocker owner and only their signed observation after observing the bound attempt can supply that judgment.

#### Scenario: Contradictory summaries
- **WHEN** direct CLI and installed adapters receive identical authenticated facts accompanied by opposite narrative conclusions
- **THEN** they return the same normalized decision and reason, including on missing or failed observations.

### Requirement: Authorized workflow exit and recovery
The installed workflow SHALL invoke the existing close transition immediately when readiness and authority allow it. A standalone readiness query SHALL remain read-only.

#### Scenario: Ambiguous close response
- **WHEN** the authorized workflow loses its response to close
- **THEN** it rereads canonical state and returns the recorded disposition on exact replay, with exactly one terminal event across competing closes, restart and replay.

### Requirement: Legacy prerequisite corrections preserve applicable focused results

The legacy worklist SHALL retain an applicable focused result after a canonical operator-signed amendment that narrows prerequisite selectors. It SHALL verify the original grant, receipts, captured evidence and pinned inputs under the same project, run and Plan revision.

#### Scenario: Keep a reviewed pass after correcting prerequisite applicability

- **WHEN** the operator narrows an unscoped frontend prerequisite to the existing scenario it serves, and a retained native result has a passing case, dependent control and all prerequisites still applicable to it
- **AND** the prerequisite execution definitions and the retained scenario, case and control are identical
- **THEN** the native result clears in the legacy worklist under its original attempt identity without a dispatch, and an unfinished frontend sibling keeps its prerequisite and remains open.

#### Scenario: Refuse credit for an altered or incomplete result

- **WHEN** the current selector change lacks matching signed authority, a case, control, or executed prerequisite changes, pinned evidence bytes or candidate inputs differ, or a still-applicable command has no passing receipt
- **THEN** the affected scenario remains unresolved and canonical state records no new start or terminal disposition.
