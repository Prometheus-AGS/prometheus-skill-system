# Agent team management

## ADDED Requirements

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
