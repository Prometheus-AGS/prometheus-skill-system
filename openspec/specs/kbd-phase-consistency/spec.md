# kbd-phase-consistency Specification

## Purpose
Keep KBD phase creation, position, progress, instructions, verification, authorizations, and backend-owned execution boundaries consistent.

## Requirements

### Requirement: Phase creation completes shared postconditions
Runtime-authoritative and legacy phase creation SHALL update project activePhase without losing unknown fields and SHALL dispatch phase:before exactly once before success.
#### Scenario: Runtime phase creation
- **WHEN** a new phase is created through the production helper with canonical runtime authority
- **THEN** canonical active phase and project activePhase agree, unrelated project fields survive, and a real configured hook observes the new phase exactly once
#### Scenario: Canonical registration rejects creation
- **WHEN** canonical phase creation rejects the requested identity
- **THEN** the helper emits no success, writes no local goals artifact for that rejected attempt and does not update project activePhase or invoke the phase hook
#### Scenario: Invalid project configuration
- **WHEN** existing project JSON is malformed
- **THEN** creation fails before creating a phase or mutating state
#### Scenario: Hook unavailable
- **WHEN** metadata and canonical activation succeed but the hook fails
- **THEN** the helper reports the failure without claiming the hook succeeded and preserves the created phase

### Requirement: Phase progress does not inherit run completion
Phase progress SHALL report phase-local implementation and SHALL NOT attribute run-wide evidence, certification or publication to the phase.
#### Scenario: New phase after certified earlier work
- **WHEN** the run has complete evidence and a new empty phase is projected
- **THEN** the new phase has zero local changes, its unsupported phase-specific dimensions are NOT_TRACKED, and old run evidence remains unchanged in explicitly scoped runCompletion
#### Scenario: Repeated replay
- **WHEN** the same journal revision is replayed and projected twice
- **THEN** output is deterministic and the journal contains no compensating edits to erase run history

### Requirement: Position distinguishes stage and lifecycle
The waypoint and reminder SHALL expose the actual active stage separately from run lifecycle and SHALL identify the immediate parent or null.
#### Scenario: Assessment in a ready run
- **WHEN** activePath.stageId is assess and lifecycle is ready
- **THEN** the reminder shows assess as stage and ready as lifecycle
#### Scenario: Top-level and nested phases
- **WHEN** a top-level or nested phase is active
- **THEN** parentPhase is null for the top level and the immediate parent for the nested phase

### Requirement: Current instructions share one authority contract
Current KBD instructions SHALL route mutations through typed commands, execution through kbd-apply boundaries, and required predecessor handoffs through the implemented gate.
#### Scenario: Missing predecessor
- **WHEN** a required stage handoff is missing
- **THEN** instructions describe the actual failure and remediation, not an automatic legacy exemption
#### Scenario: Execution dispatch is not completion
- **WHEN** execution.md and the dispatch contract are prepared while phase work remains pending
- **THEN** Execute remains active and its completion handoff is deferred until every phase change finishes implementation, QA, independent review and verification/archive
#### Scenario: Completion report
- **WHEN** a tool reports phase completion
- **THEN** it uses phase-local state, separates implementation from evidence, and does not edit generated projections

### Requirement: Verification and authorization are explicit
Current instructions SHALL require completed production before integration evidence, SHALL preserve current QA/adversarial gates, and SHALL distinguish explicit operator authorization from generic defaults.
#### Scenario: This phase scope
- **WHEN** this phase edits and later pushes the two requested code repositories
- **THEN** its authorization is recorded without granting permission to push personal/team knowledge logs or change other products
#### Scenario: Documentation-only change
- **WHEN** a full-pack change contains only documentation
- **THEN** it is not exempt from the current QA/adversarial-review requirements

### Requirement: Apply boundaries require real backend progress
The apply driver SHALL refuse task boundary mutation when backend progress cannot be read. It SHALL NOT substitute synthetic completed or remaining counts.
#### Scenario: Backend launcher fails
- **WHEN** the configured OpenSpec launcher fails before begin-task or end-task
- **THEN** the driver exits nonzero before marking task state or firing completion hooks, preserving pending work
#### Scenario: Backend fails after task mutation
- **WHEN** task mutation succeeds but refreshed progress cannot be read
- **THEN** the driver reports the read failure and does not fabricate final change completion

### Requirement: Admit a signed focused validation gate
KBD SHALL admit only the exact command sequence authorized by an operator for one existing prepared item under its current parent binding. Focused admission SHALL preserve the parent packet, work identities, dispositions and unresolved obligations.

#### Scenario: An independent item runs while its parent stays open
- **WHEN** the current signed grant matches the active run, plan, contract, scenario, owner and prepared inputs
- **THEN** the CLI checks the executable, environment and inputs before KBD atomically records the exact start
- **AND** the CLI launches that command, rechecks inputs at settlement, and records its observed finish before a dependent command can start
- **AND** fresh canonical readback preserves the parent and every other work item

#### Scenario: An invalid, spent or unresolved grant cannot start work
- **WHEN** a grant is stale, occupied, mismatched, or a required predecessor fails or remains unsettled
- **THEN** no inadmissible command starts, no pass is fabricated, and the exact blocking reason remains inspectable
- **AND** an enrolled operator may abandon a lost start only with an observed child disposition. Abandonment leaves that position spent and grants no retry

### Requirement: Freeze work membership during validation-only mode
An enrolled operator SHALL freeze the exact phase, change and task identities of the current run. All entry points and replay SHALL preserve that inventory. A repeated frozen gate SHALL bind its start to the existing item, observed failure, current signed amendment and exact command and working directory. An authorized successor MAY define a new inventory after the frozen run becomes terminal.

#### Scenario: Existing validation continues without scope growth
- **WHEN** the operator starts validation-only mode and resumes the run from its canonical history
- **THEN** existing work accepts its eligible progress, evidence and scoped repair outcomes
- **AND** direct registration, implicit task registration, new phases and other membership changes are refused without enlarging the frozen inventory
- **AND** a separately authorized new development run can register work without editing the former run

#### Scenario: A frozen repair cannot be redirected
- **WHEN** a signed recovery admits one existing item after its observed failure
- **THEN** the exact approved command can retry from its adopted working directory
- **AND** changed arguments or a different working directory cannot start a child or acquire a gate receipt
- **AND** an untyped repeat is refused by canonical admission and replay, while ordinary first starts and historical journals remain compatible

### Requirement: Preserve signed handoff history through native reader replacement

A replacement native KBD CLI SHALL replay previously accepted signed task handoffs with their original identity and completion effects. Its supplied handoff command SHALL retain its existing signed proof and retry rules. The exact replacement executable SHALL pass a read-only comparison with the installed reader on the existing UAR journal before installation.

#### Scenario: Continue from the existing signed UAR history

- **WHEN** the operator has a qualified replacement CLI for the same Mac Pro and an existing UAR journal containing a signed task handoff
- **THEN** the old and replacement readers report the same signed history, work identities, task completion, closure, active phase and implementation count
- **AND** the verified executable installed after the PR update has the same digest as the executable that passed the comparison

#### Scenario: Refuse a replacement if the existing history differs

- **WHEN** the candidate cannot read the signed event or its settled baseline, signature identity, task status, inventory, or audit digest differs
- **THEN** deployment is blocked and the existing readable CLI and pack remain active
- **AND** neither comparison writes to UAR or changes its frozen work set

### Requirement: Recover a settled prerequisite before physical work

The native writer SHALL admit at most one operator-signed correction of the consumed prerequisite of an existing focused grant. The correction SHALL bind original grant, failed gate, project, run, plan, phase, binding, owner, scenario, corrected input digests, exact ordered commands and an independent verifier attestation. The writer SHALL bind native settlement and the independent attestation atomically.

#### Scenario: Correct once and replay both attempts

- **WHEN** the prerequisite exited on a setup-only checksum mismatch before physical work, the independent verifier authenticates that finding, and the operator signs the corrected packet
- **THEN** one corrected sequence may run in prerequisite, case, control order; any failed predecessor stops dispatch; replay recovers the immutable failure, unexercised downstream outcomes and corrected attempt with zero new effects.

#### Scenario: Refuse ambiguity, changed scope and reuse

- **WHEN** signature, provenance, ordering, settlement, owner or binding checks fail, any downstream command started, or two requests claim the same failed grant
- **THEN** only an independently valid eligible first request can commit a recovery, and all parent obligations and frozen membership remain intact.

### Requirement: Preserve legacy signed journal readback

The qualified executable SHALL replay historical signed journals without applying a recovery or changing frozen membership.

#### Scenario: Read a frozen historical project

- **WHEN** the same qualified candidate reads a private read-only copy of the historical journal
- **THEN** the signed frontier and complete frozen change and task identity sets match the baseline, and an intentionally incorrect expected freeze is rejected using only the saved readback.
