## ADDED Requirements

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
