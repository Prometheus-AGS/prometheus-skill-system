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

For independently attested recovery the native writer SHALL require a distinct verifier and a signed correction of a settled position-zero prerequisite. It SHALL bind exact grant, gate, scope, owner, inputs and ordered commands to the recovery event. Replay SHALL preserve the original failure and downstream unexercised observations.

#### Scenario: Correct once and replay both attempts

- **WHEN** the prerequisite exited on a setup-only checksum mismatch before physical work, the independent verifier authenticates that finding, and the operator signs the corrected packet
- **THEN** one corrected sequence may run in prerequisite, case, control order; any failed predecessor stops dispatch; replay recovers the immutable failure, unexercised downstream outcomes and corrected attempt with zero new effects.

#### Scenario: Refuse ambiguity, changed scope and reuse

- **WHEN** signature, provenance, ordering, settlement, owner or binding checks fail, any downstream command started, or two requests claim the same failed grant
- **THEN** only an independently valid request that wins the exclusive first recovery can commit, and all parent obligations and frozen membership remain intact.

### Requirement: Preserve legacy signed journal readback

The qualified executable SHALL replay historical signed journals without applying a recovery or changing frozen membership.

#### Scenario: Read a frozen historical project

- **WHEN** the same qualified candidate reads a private read-only copy of the historical journal
- **THEN** the signed frontier and complete frozen change and task identity sets match the baseline, and an intentionally incorrect expected freeze is rejected using only the saved readback.

### Requirement: Solo-owner recovery requires exact opt-in

The native writer SHALL require an out-of-project policy entry tied to the exact project, operator, original grant, failed gate and allowed setup inputs. A signed owner declaration SHALL identify the retained trace, terminal receipt, reviewed local repeat and uncertainty, and input corrections. The event SHALL retain the exact verified policy snapshot and identify owner-reviewed authority.

#### Scenario: Sole operator approves a bounded repeat

- **GIVEN** a failed and settled position-zero local prerequisite with no recorded downstream start, original receipt and observations preserved, and an exact solo-owner policy entry for its operator and permitted setup inputs. The permitted effect class is a repeatable local prerequisite confined to reviewed private or disposable outputs and no external or irreversible effects
- **WHEN** the operator signs one recovery explicitly accepting the bounded local repeat despite uncertainty about whether the previous attempt produced temporary effects, with immutable command coordinates and corrected input digests
- **THEN** one recovered grant is appended with owner-reviewed authority, the corrected steps run in order, and replay retains both attempts and the admitted policy without dispatch, consulting current policy, or changing membership. The recovered grant shares the same one-use limit as independent recovery. The historical receipt retains its original evidence limits.

#### Scenario: A solo request cannot expand authority

- **WHEN** the opt-in is absent, the signature, evidence, or configured scope fails verification, the correction changes an executable or an unapproved input, the prior gate is unsettled, or a downstream position already started
- **THEN** KBD refuses without adding a recovery or starting a child.

### Requirement: Admit one setup-only retry after a settled focused recovery

KBD SHALL admit one signed owner setup retry after a direct owner-reviewed
recovery settles failed at position zero with no downstream starts. The
authority SHALL bind both prior grants, failed gate, current binding,
reviewed disposition, and exact setup corrections. Effects SHALL be repeatable
and confined to reviewed private local outputs. KBD SHALL preserve the
earlier evidence, frozen inventory, owner and command identity.

#### Scenario: Retry a corrected cache prerequisite under the same binding

- **GIVEN** an original failed focused prerequisite and its direct owner-reviewed recovery, also settled failed before either behavior command starts
- **WHEN** the operator signs the setup-only correction and the exact policy and artifacts verify
- **THEN** KBD appends one recovery with the immediate predecessor as its lineage, dispatches its setup, case and control in order, and preserves both earlier failures, unexercised observations, and the unchanged inventory on replay without dispatch or a live policy lookup. The one designated existing cache inventory may be at most 2 MiB. All other owner corrections remain capped at 1 MiB

#### Scenario: Refuse an additional or expanded retry

- **WHEN** a request reuses the edge, targets a deeper predecessor, cites an unbound or active receipt, could repeat a behavior that already started, alters scope or command bytes, lacks exact owner consent, or exceeds its input limit
- **THEN** KBD refuses without adding a recovery or starting a child. This one edge is shared by the whole original lineage across all modes. It is spent at admission and a failed setup leaves both dependent commands unexercised. The two v1 modes retain their existing first-generation-only rules.

### Requirement: Admit one verified offline cache recovery after the setup retry

KBD SHALL admit at most one separately signed v2 setup recovery after a settled failed position-zero v1 setup retry of a direct owner recovery. It SHALL verify the root, direct owner recovery, v1 retry, exact failed gate, current binding, unchanged execution coordinates and reviewed local effects. Prior grants, receipts, active owner and frozen membership SHALL remain intact.

#### Scenario: Recover with two effective offline cache receipts

- **GIVEN** an original failed prerequisite, its failed direct owner recovery and v1 setup retry settled failed at position zero on a reviewed missing offline cache input, with no behavior starts, and matching signed evidence for the complete pinned Mac and Linux cache mirrors. Effective build paths, UID and Linux isolation are checked by the separate venue preflight
- **WHEN** an enrolled operator signs the exact v2 recovery and the ordinary owner review, setup correction, cache evidence and source pins verify
- **THEN** KBD admits a single recovery, preserves the authorized position order, and replays the lineage without a policy file or child dispatch. Qualification observes the native gate order in a disposable signed journal. Actual UAR dispatch requires a separate verified operator signature and fresh inventory readback

#### Scenario: Refuse a repeat or unverified setup

- **WHEN** the v2 request omits or misbinds either venue receipt, cites a different or deeper lineage, conflicts with a prior behavior start, expands the signed packet, or attempts to spend the same edge after its successful admission
- **THEN** KBD records no new admission or child start. A failed admitted setup leaves both behavior commands unexercised.

### Requirement: Admit one signed compiler repair after an offline setup recovery

KBD SHALL admit at most one signed compile repair after a settled failed
position-zero v2 offline setup recovery. The repair SHALL preserve the
current binding, owner, scoped commands and frozen membership. It SHALL
bind the failed receipt and compiler log, the old and new inventory and
the exact reviewed Rust source changes. Fresh intake SHALL verify that the reviewed patch and staged source rederive the pinned preimage. Older recovery rules SHALL remain
in force for their existing requests.

#### Scenario: Retain the failed history and admit the corrected candidate

- **GIVEN** the exact v2 predecessor and its prior lineage had only failed prerequisite starts, and the retained compiler log matches the repair manifest while the prior source inventory matches the consumed grant
- **WHEN** the operator signs one compile repair with the same commands and matching old and new source inventories and file hashes
- **THEN** KBD admits one edge and waits for a passing build before starting the case, then waits for the required settled case result before starting its control. The journal replays prior records unchanged with the mutable proof and policy files removed.

#### Scenario: Refuse an expanded or repeated repair

- **WHEN** the predecessor is unsettled or mislinked, the log or source inventory fails its signed check, the correction changes any extra source entry, link, executable mode, command, owner, or binding, or the operator requests another repair after admission
- **THEN** KBD records no new admission or child start. A failed admitted build leaves case and control unexercised.

### Requirement: Admit one signed continuation after partial native build settlement

KBD SHALL admit at most one signed continuation of a settled position-zero compiler-repair grant with no downstream starts and a matching live binding. The recovery SHALL preserve the packet and historical results. It SHALL accept only the exact prior Linux build settlement and the approved Mac setup correction.

#### Scenario: The operator continues the remaining builds once

- **GIVEN** a signed failed compiler-repair prerequisite, a matching successful Linux server build with settled containment and a Mac sccache socket failure
- **WHEN** the operator signs the continuation with only the approved corrections
- **THEN** KBD admits one successor and the original behavior commands remain dependent on a successful prerequisite

#### Scenario: Evidence or scope no longer matches

- **GIVEN** a missing or changed receipt, changed command scope, downstream start or consumed continuation edge
- **WHEN** an operator submits the continuation
- **THEN** KBD refuses it before a new grant or command start

### Requirement: Recover a focused case only after a zero-start launcher failure

KBD SHALL admit a single signed successor per independently read-back failed edge after a passed prerequisite and a settled failed case launcher with zero starts. It SHALL preserve the existing binding, command coordinates and frozen membership. The successor SHALL verify the original passing prerequisite evidence and its unchanged candidate before the case and dependent control.

#### Scenario: Resume the original case with the same binaries

- **GIVEN** a passed prerequisite, a settled failed case launcher with a zero-start guard and no control start
- **WHEN** the operator signs a recovery binding those exact receipts and a reviewed setup correction
- **THEN** an ordered prerequisite readback, case and dependent control can settle once and historical receipts replay unchanged

#### Scenario: Refuse further effect on changed or used scope

- **WHEN** a changed prerequisite, nonzero case start, altered command scope, or duplicate recovery is submitted
- **THEN** KBD refuses it before a new run starts

### Requirement: Recover a started and settled focused case

KBD SHALL admit one signed successor to an exact failed focused case that started once, settled its child and both native workers, retired its owned private runtime stores and Linux container, and left its dependent control unstarted. Admission SHALL preserve the parent binding, scenario owner, command order, and unchanged artifact inputs. It SHALL verify the signed prerequisite receipt and exact archived result before the successor can execute the original case and control.

#### Scenario: Exact owned started case can recover

- **GIVEN** a focused prerequisite passed and its started case failed with both native workers and private resources settled
- **WHEN** the operator signs the exact gate and failure capture, retained prerequisite, and reviewed support correction
- **THEN** KBD accepts one successor that verifies the retained builds, runs the existing case and control in order, and preserves history and frozen membership

#### Scenario: Started case repair without exact settlement is rejected

- **GIVEN** a focused case is consumed under its existing owner
- **WHEN** a proposed repair lacks unique case or settlement evidence, changes the command or retained result, or tries to spend the failed edge again
- **THEN** KBD refuses it without starting a process or advancing validation

### Requirement: Adopt a reviewed product repair for a settled focused case

An eligible started-case repair MAY carry an explicitly signed product delta. KBD SHALL verify archived settlement, predecessor bytes reconstructed from the reviewed patch, and unchanged unrelated inventory. The derived plan SHALL retain only unaffected identity proof and require fresh server builds. Preserve the original case, control, order, owner and frozen membership.

#### Scenario: An operator recovers the same focused case on its repaired product source

- **GIVEN** a settled failed focused case and exact passing prerequisite receipts
- **WHEN** the operator binds a reviewed source patch and the derived selective build plan
- **THEN** the same case and dependent control can run once with unaffected artifacts reused and changed source rebuilt

#### Scenario: A product repair cannot expand or conceal changed inputs

- **GIVEN** a signed product repair for an existing focused owner
- **WHEN** the patch preimage, unrelated inventory, retained proof, fixture identity or command differs from its admitted scope
- **THEN** KBD refuses without adding a grant or starting another effect

### Requirement: Requalify one exact Git candidate after a settled focused pass

The KBD host SHALL admit one explicitly signed candidate-specific successor to a fully passed focused grant. It SHALL verify the original owner, binding, three terminal receipts, new Git commit and tree, fresh prepared root and candidate-specific inputs. It SHALL enforce the adopted oracle and command order and preserve the original evidence and frozen parent scope.

#### Scenario: Candidate-specific preparation precedes the same focused case and control

- **GIVEN** the current owner has three distinct, successfully settled gates in the same focused grant
- **AND** the operator signs the permitted successor for a different exact source candidate and a fresh verified prepared root
- **WHEN** the operator admits the successor and dispatches its unchanged commands through the focused runner
- **THEN** exactly one successor is admitted, its prerequisite completes before the case, and the dependent control follows the case
- **AND** the three resulting receipts and actual starts belong to the successor while the parent, freeze and historical receipts retain their identities

#### Scenario: Reject stale, duplicate, altered or broadened candidate authority

- **GIVEN** the fully settled predecessor and an existing frozen scope
- **WHEN** the submitted authority repeats a consumed edge, changes the predecessor, receipt, candidate contents, commands, command order, fixture or ownership beyond the permitted candidate-specific substitutions
- **THEN** the host refuses the invalid operation without adding an unauthorized edge or starting the disallowed process
- **AND** submitting a later command before its prerequisite has settled is refused

### Requirement: Bound a two-command verification continuation

KBD SHALL preserve the original signed continuation format and admit one further signed verifier correction after its direct case failure settles. Admission SHALL bind the original root, direct predecessor, failed gate receipt, corrected support inputs, separate retained output and unchanged two-command packet.

#### Scenario: Continue the same validation a second time
- **WHEN** the first continuation's case failed and settled before its control, and an operator binds the exact root, direct predecessor and new verifier inputs
- **THEN** the runtime admits one second continuation under the same frozen scope, runs the original case then its control, and preserves both original failed receipts.

#### Scenario: Refuse an unproven or repeated continuation
- **WHEN** the proposed retry changes the root, case, control or immutable artifact, lacks the exact settled failure, or attempts to spend the bounded second continuation twice
- **THEN** no additional grant or start is recorded.
