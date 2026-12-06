# agent-team-management Specification

## Purpose
Author, operate, update, and distribute portable agent teams while preserving each harness’s native capabilities, model policy, task ownership, handoff state, and validation.

## Requirements

### Requirement: Guided team selection
The skill SHALL ask about desired outcome, scope, deliverables, budget and independent review, recommend the smallest useful team with reasons, offer a single-agent alternative, and allow editing roles before export.
#### Scenario: Simple task
- **WHEN** a user supplies a small isolated task
- **THEN** guidance recommends one implementer and explains optional independent review without requiring knowledge of orchestration terminology
#### Scenario: Complex work
- **WHEN** work spans design, implementation and verification
- **THEN** guidance proposes bounded roles with inputs, outputs, skills, dependencies and file ownership
#### Scenario: Expert configuration
- **WHEN** the user already knows the desired team
- **THEN** the user can provide a manifest directly without completing novice questions

### Requirement: Native harness fidelity
The runtime SHALL cover UAR, Codex, Claude Code, Copilot, Kimi Code, MiniMax CLI, OpenCode and DeepSeek Harness with source-linked, version-aware native exports and configuration preservation.
#### Scenario: Arbitrary native configuration
- **WHEN** a manifest supplies native options or files beyond the common fields
- **THEN** their values are preserved in staged artifacts, collisions fail explicitly, and the report distinguishes preservation from native validation
#### Scenario: Native limitations
- **WHEN** MiniMax custom roles or DeepSeek teams are requested
- **THEN** output uses actual native discovery/composition and states selector and experimental limitations without inventing flags
#### Scenario: Existing project configuration
- **WHEN** a generated artifact would replace an existing native file
- **THEN** the tool stages the proposal and refuses silent overwrite
#### Scenario: UAR or BossFang contract
- **WHEN** exporting a registration artifact
- **THEN** it identifies the exact deployed route/schema/version and preserves execution-loop ownership; discovery-only records are not labeled executable teams

### Requirement: Model policy and discovery
The runtime SHALL discover available model identifiers through configured native/gateway interfaces, adapt liter-llm catalog metadata, and resolve explicit policy in team, role, skill and task order.
#### Scenario: Constrained model selection
- **WHEN** a task requires a strength tier, capabilities and price ceiling
- **THEN** selection considers only declared compatible models, reports unknown metadata and explains its choice
#### Scenario: Unknown cost
- **WHEN** a model has no known price
- **THEN** it is not asserted to satisfy a price ceiling
#### Scenario: Unsupported native override
- **WHEN** the destination cannot express a requested per-role model override
- **THEN** export reports the unsupported behavior rather than silently ignoring it

### Requirement: Durable task management
Team state SHALL support explicit task assignment, dependencies, status, cancellation and reassignment with revision checks and atomic persistence.
#### Scenario: Stale writer
- **WHEN** a mutation uses an old revision
- **THEN** it fails without losing current state
#### Scenario: KBD-linked task
- **WHEN** a team task references a canonical KBD work item
- **THEN** the skill records that identity and uses KBD commands for KBD completion instead of creating competing canonical status

### Requirement: Cross-harness handoff
A handoff SHALL carry schema version, source/destination harness, task context, evidence, Git identity, remaining work and memory references, and SHALL transfer ownership only after explicit acceptance.
#### Scenario: Fresh destination context
- **WHEN** work transfers between different harnesses
- **THEN** the destination receives a fresh prompt packet without treating the source session identifier or permissions as portable authority
#### Scenario: Duplicate or conflicting acceptance
- **WHEN** a handoff is accepted twice or against a changed task revision
- **THEN** the operation is idempotent for the same accepted receipt or fails the conflicting transfer
#### Scenario: Unfinished work
- **WHEN** a handoff includes blockers or dirty work
- **THEN** those facts remain explicit rather than being reported as completed or clean

### Requirement: Optional shared memory and Karpathy integration
The skills SHALL preserve local work when memory is unavailable, use actual discovered/configured memory contracts, and maintain provenance and scope.
#### Scenario: Offline publication
- **WHEN** memory publication fails
- **THEN** a durable local receipt/outbox remains available for retry
#### Scenario: KBD boundary
- **WHEN** recording Karpathy progress
- **THEN** canonical identity is validated and only a real successful boundary is emitted; pk remains the sole writer of its knowledge bundle
#### Scenario: Additional provider
- **WHEN** another shared-memory provider is configured
- **THEN** its discovered tool/schema mapping is explicit and it is optional, with no extra required resident service

### Requirement: Portable skills and distribution
Both packages SHALL ship identical runtime source and compiled artifacts authored in TypeScript 7, four AgentSkills-compliant procedures, supported native agent/plugin/marketplace packaging, and updated repository and Docusaurus documentation.
#### Scenario: Packaged execution
- **WHEN** a packaged skill is copied to a temporary project
- **THEN** its compiled Node entry point works without root imports, runtime package installation, shell scripts, symlinks or executable bits
#### Scenario: Native plugin differences
- **WHEN** a harness lacks a verified plugin/marketplace or plugin-agent mapping
- **THEN** documentation and export state the limitation and provide the supported native skill/role path
#### Scenario: Final certification
- **WHEN** publication is attempted
- **THEN** both inventories, generated outputs, local integration and documentation builds have recorded results and unresolved limitations are disclosed

### Requirement: KBD discipline
Execution SHALL follow assessed, analyzed, specified and reviewed plans through kbd-apply task boundaries, then deterministic QA, independent review, verification, archive and reflection.
#### Scenario: Missing stage handoff
- **WHEN** a required predecessor is incomplete
- **THEN** team implementation does not start

#### Scenario: Supported marketplaces
- **WHEN** a harness supports marketplace packaging
- **THEN** its native marketplace entries are generated and validated with the distribution; unsupported marketplace mechanisms are reported explicitly

### Requirement: Bounded file-backed team authoring

The agent-team creator SHALL support a project-local authoring workspace for one team while preserving the existing inline JSON request-file interface. Workspace-backed and inline inputs MUST pass through the same canonical compiler and produce byte-equivalent package content for equivalent input.

#### Scenario: Create a project-local authoring workspace

- **WHEN** an operator starts authoring a team for an authorized project and team identity
- **THEN** the creator stores mutable authoring state only beneath that team's `.agent-team` directory, records a revision for each mutation, and reports the exact files it owns

#### Scenario: Reject an escaping authoring path

- **WHEN** an authoring request, identity-derived path, or existing link would resolve outside the authorized project and team workspace
- **THEN** the operation fails before writing any file and leaves the current workspace unchanged

#### Scenario: Preserve inline input

- **WHEN** an operator supplies the existing `--input <request.json>` form without selecting a workspace
- **THEN** the creator validates and compiles that request without creating authoring files, and returns the same canonical result as an equivalent workspace-backed request

### Requirement: Guided team graph completion

The guided authoring flow SHALL represent team construction as inspectable questions and answers covering definitions and their graph relationships. It MUST identify every unanswered mandatory question before package creation rather than inventing a member, edge, ownership assignment, policy, or contract.

#### Scenario: Author a nested team graph

- **WHEN** an operator describes a team containing agents, nested teams, communication routes, workflow dependencies, ownership, limits, budget, input/output contracts, and task acceptance policy
- **THEN** the creator asks bounded questions for missing nodes and edges, preserves answered values, and reports the remaining mandatory questions by stable identifiers

#### Scenario: Resume guided authoring

- **WHEN** an operator reopens a previously written authoring workspace
- **THEN** the creator reconstructs the same answered and unanswered graph from files and continues without repeating or replacing accepted answers

#### Scenario: Mandatory graph answer remains unknown

- **WHEN** a required member, coordinator, dependency, acceptance, limit, budget, or contract answer is absent
- **THEN** validation identifies the corresponding field and package creation remains blocked

### Requirement: Complete definition and graph validation

Before versioning or package creation, the creator MUST validate every top-level portable document and all nested team and workflow relationships against the pinned UAR profile. Unknown mandatory semantics, malformed nested fields, unresolved immutable references, duplicate identities, invalid cardinalities, invalid coordinator or communication roles, cycles, and unsatisfied workflow dependencies MUST fail with field-level diagnostics.

#### Scenario: Valid complete team graph

- **WHEN** every document conforms to the pinned profile and all immutable references, member roles, communication edges, cardinalities, coordinator role, and workflow dependencies resolve consistently
- **THEN** validation succeeds and returns the exact profile and schema-source revision used

#### Scenario: Nested member is invalid

- **WHEN** a nested team member has an invalid immutable reference, cardinality, role, or responsibility
- **THEN** validation fails with a JSON-pointer diagnostic for the nested field and no package or version snapshot is written

#### Scenario: Unknown mandatory semantics

- **WHEN** input contains an unknown required extension or another mandatory field that the pinned profile cannot enforce
- **THEN** validation returns `required-unsupported` for that field and prohibits build, installation, and execution claims

### Requirement: Immutable next-version maintenance

Maintenance SHALL create a new semantic version from an explicitly selected immutable base. Existing definition and package versions MUST remain byte-identical, dependency references MUST resolve by identity, version, and digest, and no alias or mutable latest pointer may replace the locked closure.

#### Scenario: Create the next version

- **WHEN** an operator selects an existing base, supplies a new semantic version, and changes one or more definitions
- **THEN** the creator writes a distinct draft revision, recomputes affected definition and package digests and locks, retains unchanged source values, and leaves the base revision unchanged

#### Scenario: Attempt to reuse an immutable version

- **WHEN** changed content is assigned an identity and version that already exists
- **THEN** the operation fails before mutation and reports the existing and proposed digests

#### Scenario: Dependency changes beneath a team

- **WHEN** a referenced agent, nested team, or workflow moves to a new version
- **THEN** the maintained team or package explicitly adopts the new identity/version/digest tuple or remains pinned to the old tuple; it never floats silently

### Requirement: Lossless migration diagnostics

The creator SHALL migrate existing schema-v1 team manifests and UAR Draft 0.1.0-draft.1 authoring packages into the new workspace without deleting the original source. Every field conversion MUST receive a JSON-pointer diagnostic with source profile or revision, target profile, disposition, reason, and effective target reference when one exists.

#### Scenario: Lossless legacy migration

- **WHEN** every source field has an exact or translated representation in the target profile
- **THEN** migration retains all source values, emits only `exact` or `translated` diagnostics, and produces a target draft that can be validated independently

#### Scenario: Optional source field is unsupported

- **WHEN** an optional source field has no target representation
- **THEN** migration retains it in the preserved source record, emits `optional-unsupported`, and excludes it from effective behavior without claiming it was applied

#### Scenario: Required source field is unsupported

- **WHEN** a required source field, required skill version/configuration, required extension, or mandatory policy cannot be represented or enforced
- **THEN** migration emits `required-unsupported`, preserves the source for repair, and blocks package creation

### Requirement: Authoritative UAR profile consumption and portable authority separation

The creator MUST consume the exact official UAR collaboration profile `urn:prometheus:uar:collaboration:0.1.0-draft.2` schemas from a recorded immutable UAR revision. Portable definitions and packages MUST contain requested capabilities and references only; credential values, installed RepresentationGrant records, approval grants, and other host authority MUST remain outside authoring workspaces and exported packages.

#### Scenario: Validate against the pinned 0.1.0-draft.2 schema set

- **WHEN** a `0.1.0-draft.2` package is validated or built
- **THEN** the result records the official UAR source revision and schema digests, and a profile or schema mismatch fails instead of being reinterpreted

#### Scenario: Private authority appears in portable input

- **WHEN** a definition or package includes a credential value, installed grant, executable approval, or private binding authority
- **THEN** validation rejects the field and identifies the trust boundary without copying the value into diagnostics or output

#### Scenario: Binding references remain separate

- **WHEN** a portable package requires later deployment binding
- **THEN** the package may declare capability and reference requirements but contains no private binding identifiers unless the receiving principal can resolve an explicitly exportable reference

### Requirement: Generated parity and final live acceptance

The canonical TypeScript source, compiled Node.js payload, packaged skill, and generated Claude and Codex distributions MUST expose the same authoring and migration behavior. Completion evidence MUST include one final local live-UAR gate after the coherent implementation and generated artifacts are complete.

#### Scenario: Packaged authoring parity

- **WHEN** the source skill and each generated distribution process the same inline or workspace fixture
- **THEN** their canonical package bytes and field-level diagnostics are identical and no packaged execution depends on repository-root imports or runtime package installation

#### Scenario: Final live UAR gate

- **WHEN** the completed packaged creator migrates a legacy team, authors and validates a nested `0.1.0-draft.2` team, creates a next version, and submits it to an isolated live UAR persistent runtime
- **THEN** UAR preflight and install accept the supported package, cold readback returns the same immutable identity/version/digest closure, negative mandatory-field cases are rejected, and inspection confirms that no grants or secrets entered the package

### Requirement: Provisional discovery

Before Plan the creator SHALL derive the smallest useful roster from the operator goal and optional story ID, revision or digest and review status. Each independently useful seat MUST have a bounded question, scope, inputs, deliverable, evidence, tools, permitted effects, budget and stop condition. The discovery handoff SHALL retain findings, assumptions and open questions.

#### Scenario: Missing, draft or stale story
- **WHEN** the story is missing, draft or stale, or Throughline is absent
- **THEN** the operator goal remains usable, uncertainty is recorded and the story supplies no permission to implement, use credentials or perform external effects

#### Scenario: Read-only discovery restarts
- **WHEN** a bounded specialist resumes after a restart
- **THEN** the seat recovers its brief and may write only its assigned findings artifact under existing authority

#### Scenario: A single lead is sufficient
- **WHEN** discovery has a single sequential question
- **THEN** the lead may continue alone and Plan can consume existing findings when Analyze is skipped

### Requirement: Reconcile against the plan

Plan SHALL bind a roster revision and a reasoned keep, add, remove or reassign decision to each affected capability slice. Each assignment MUST identify dependencies, writable boundaries, acceptance evidence, harness, authorized model route, skill pins and context, output, reasoning, time, cost or quota and retry limits.

#### Scenario: Findings change the lineup
- **WHEN** discovery settles one question and exposes independent work in another slice
- **THEN** Plan retains useful seats, retires or reassigns affected seats and binds the revised roster and remaining budgets into the handoff

### Requirement: Authorized live revision

Reassessment SHALL be read-only until the operator applies a versioned intent. An apply MUST reconcile active work and uncertain effects, fence the old writer, preserve applicable evidence and counters, and atomically hand off each affected conflict boundary. Repeating the same accepted intent returns its receipt. Stale or conflicting requests MUST report recovery instructions.

#### Scenario: Running sibling and uncertain external effect
- **WHEN** the operator transfers a blocked writer while a sibling runs and the target effect has an uncertain outcome
- **THEN** the old writer retains ownership pending quiescence and authoritative readback, a settled effect is recorded once, the eventual successor receives the remaining scope, budget and evidence, and the sibling retains its revision and valid receipts

#### Scenario: Delayed publication or conflicting intent
- **WHEN** the prior generation submits a result after transfer, or another caller reuses an intent ID with different arguments
- **THEN** the result cannot commit or publish and may be retained as a read-only note, and conflicting intent leaves the accepted owner intact

#### Scenario: Operator reviews a suggestion
- **WHEN** blockers, duplicate or unowned work, disagreement, exhausted budgets or changed dependencies prompt review on resume
- **THEN** the operator can preview keeping, adding, retiring, merging, splitting, reassigning, changing routes or returning to one agent with supporting evidence, and changes to scope, permissions or ceilings follow existing amendment approval

### Requirement: Assignment route selection

Selection SHALL filter configured authorized routes by task profile, deployment limits, locality, data policy, native role binding, verifier independence and budget before ranking by dated, representative route and harness evidence. Registry data and public benchmarks provide secondary evidence. Each choice and fallback SHALL retain its alias, resolved identity, provenance, reasons, confidence and limits.

#### Scenario: Catalog visibility disagrees with deployment
- **WHEN** a listed route lacks usable entitlement or a gateway has a smaller deployment window than the registry
- **THEN** selection reports the blocking reason and transmits no project material

#### Scenario: Policy disallows a higher-scoring fallback
- **WHEN** a fallback would cross a locality, context, override or budget boundary
- **THEN** selection rejects it and a changed ranking alone triggers no dispatch or paid probe

### Requirement: Review the pinned skill

The creator SHALL inventory project and first-party choices before sourcing an external candidate for a named gap. Review MUST bind upstream, version and digest, license, provenance, format, harness, referenced files, scripts, resources and transitive dependencies to an exact artifact. Activation requires authorized effects and measured benefit on the same route under a predeclared paired check.

#### Scenario: Conformance or utility is insufficient
- **WHEN** a candidate is popular but malformed, requests unauthorized effects, has unsafe or unpinned dependencies, or provides no gain
- **THEN** the role retains its working baseline and the decision records the reason, measured overhead, regressions and intervention evidence

### Requirement: Provision before dependent dispatch

Each checkpoint SHALL compare exact skill pins with the target project inventory and target harness visibility. An approved missing artifact MUST be fetched or reused from verified cache, staged inertly, digest checked, installed in project scope and discovered before required-role dispatch. Record the prior state, destination, discovery, rollback and actual role visibility limits.

#### Scenario: Missing approved skill
- **WHEN** only a global copy exists and an assigned role requires the approved digest
- **THEN** the project obtains the exact bytes, activates the scoped install once, verifies fresh discovery at that path and releases only the dependent role

#### Scenario: Conflicting local installation or offline failure
- **WHEN** the local name conflicts, the digest changed, approval was denied, an offline cache misses, or discovery fails
- **THEN** preserve the prior working project state and global inventory, report the specific blocker, and allow unrelated assignments to continue

#### Scenario: Concurrent or interrupted provisioning
- **WHEN** the same project and artifact are requested twice or provisioning resumes
- **THEN** both requests converge on the same verified installation, and an optional absent skill requires an explicit no-skill decision

### Requirement: Evidence-based rollout

An independent verifier SHALL compare the identified build against frozen cases for a single builder plus verification and the same setup with bounded specialists. Reflect SHALL record closure correctness, elapsed time, tokens or quota, interventions, duplicate effects, handoff failures and provenance. Learning and model verdicts cannot promote a roster or replace behavioral evidence.

#### Scenario: No measured benefit
- **WHEN** additional seats show no benefit or the comparison has limited evidence
- **THEN** preserve opt-in behavior and record the limitations with the evidence references
