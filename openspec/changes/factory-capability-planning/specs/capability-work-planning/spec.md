# Spec Delta

## Purpose

Make adopted requirements navigable so Plan can select the next independently valuable outcome, expose blocked work and coverage, and preserve accepted evidence without becoming another phase authority.

## ADDED Requirements

### Requirement: Canonical requirement index
The system SHALL maintain a versioned index linking stable requirement, capability, and acceptance-scenario IDs to outcomes, dependencies, owner, evidence, and current KBD disposition. Original IDs and unresolved mappings SHALL remain visible.

#### Scenario: Missing required mapping
- **WHEN** an adopted requirement lacks a capability owner or acceptance scenario
- **THEN** coverage reports the exact gap and the affected work cannot appear accepted or ready for closure

#### Scenario: Duplicate outcome wording
- **WHEN** two adopted requirements describe the same outcome in different words
- **THEN** the index may group them under one capability while preserving every original requirement ID and source reference

#### Scenario: Unknown evidence state
- **WHEN** an adopted scenario has unknown evidence
- **THEN** its slice remains explicitly unknown and non-ready, coverage cannot become green, and the state is not folded into blocked or passed

### Requirement: Plan chooses the decomposition
Plan SHALL choose and record a capability slice, one coherent single slice, dependency-first sequencing, or a bounded design decision, including reasons, rejected alternatives, prerequisites, ownership, and acceptance IDs.

#### Scenario: One coherent outcome
- **WHEN** one outcome has one likely cause, one writer, and independently checkable behavior
- **THEN** Plan selects a single slice and does not introduce a capability hierarchy

#### Scenario: Independent user outcomes
- **WHEN** several outcomes have separable evidence and write boundaries
- **THEN** Plan selects capability slices and records the independent acceptance for each

#### Scenario: Unsafe independent execution
- **WHEN** a prerequisite or shared boundary makes independent execution unsafe
- **THEN** Plan orders the work dependency-first or escalates a bounded design decision instead of pretending the slices are independent

### Requirement: Eligible work is ranked transparently
The system SHALL rank eligible unresolved slices by user impact and harm, then unblock value and time to credible evidence, with deterministic tie-breaking and an explained operator override.

#### Scenario: LiveAgents first outcome
- **WHEN** the adopted LiveAgents Phase 1 requirements are projected
- **THEN** named-worker dispatch with one authorized agent outcome is selected before capacity, teardown, and reconnect because it is the earliest material user outcome

#### Scenario: List order disagrees with value
- **WHEN** a lower-listed eligible slice has higher user harm or unblock value
- **THEN** the higher-value slice is selected and the reason is shown rather than following raw list or fingerprint frequency

### Requirement: One writer per shared boundary
Each active slice SHALL have one write owner. Shared state or a shared suspected cause SHALL NOT create competing writers, and unresolved ownership SHALL block parallel dispatch.

#### Scenario: Shared reservation ownership
- **WHEN** duplicate dispatch and leaked capacity plausibly share one reservation-ownership defect
- **THEN** both outcomes link to one owned corrective slice unless evidence establishes distinct causes

#### Scenario: Disputed ownership
- **WHEN** two proposed slices require conflicting writes to the same boundary
- **THEN** the projection marks them blocked for a bounded design decision and names the conflicting boundary

### Requirement: Read-only ready blocked and coverage views
The system SHALL provide ready, blocked, why, and coverage projections over identical adopted inputs and current KBD state. Queries SHALL NOT dispatch work, mutate phase state, or create a parallel backlog.

#### Scenario: Blocked sibling explanation
- **WHEN** one slice is eligible and a sibling has an unmet dependency
- **THEN** the view identifies the eligible slice, the blocked sibling, its dependency reason, and the permitted next action without changing either disposition

#### Scenario: Optional services absent
- **WHEN** Throughline, web access, or a model judge is unavailable
- **THEN** the same adopted snapshot still produces a static scoped projection with unavailable enrichment explicitly identified

### Requirement: Accepted evidence is preserved
Already accepted scenarios SHALL remain accepted unless a relevant input or dependency invalidates their evidence. The projection SHALL NOT require re-execution of unaffected accepted work or issue a closure decision.

#### Scenario: One failure is repaired
- **WHEN** scenario A is accepted and scenario B subsequently receives valid repair evidence
- **THEN** B alone changes disposition and A retains its original receipt without another execution

#### Scenario: Relevant evidence changes
- **WHEN** a shared dependency changes with known or unknown impact
- **THEN** only affected scenarios are invalidated, while independently applicable receipts remain accepted and unprovable impact is blocked explicitly

### Requirement: Full and Mini share decision semantics
Full and Mini SHALL return the same next eligible work, dependency reasons, reason codes, and coverage for identical versioned inputs. Presentation detail MAY differ, but decisions SHALL NOT depend on a richer interface.

#### Scenario: Compact Mini projection
- **WHEN** Full and Mini consume the same requirement index and KBD snapshot
- **THEN** both select the same slice and blocked reasons even when Mini renders only compact text

### Requirement: Fingerprints are evidence not verdicts
Capability and first-divergence fingerprints SHALL inform ownership and prioritization without automatically creating tasks or declaring root causes. Confirmed and suspected causes SHALL remain distinct.

#### Scenario: Repeated mismatch pattern
- **WHEN** multiple observations share a normalized first-divergence fingerprint
- **THEN** the projection links them to one suspected owner and exposure denominator while requiring evidence before a root-cause claim or corrective split
