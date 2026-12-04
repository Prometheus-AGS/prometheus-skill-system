# Spec Delta

## Purpose

Ensure every dispatched slice and model role fits the effective provider route and data policy without silently dropping required context, overspending quota, or treating an advertised model limit as observed capacity.

## ADDED Requirements

### Requirement: Actual route envelope per slice and role
Before dispatch, the system SHALL record the effective provider/proxy/model route, alias resolution, data boundary, tokenizer source, verified limits, quota or spend basis, retry/time/concurrency caps, and observation time for each slice and model role.

#### Scenario: Alias resolves to another deployment
- **WHEN** a requested model alias resolves to a different provider deployment
- **THEN** the envelope records the resolved route and its limits rather than treating the alias spelling as identity evidence

#### Scenario: Unknown price or quota
- **WHEN** route cost, account quota, or effective limits are unknown
- **THEN** the budget shows them as unknown and does not treat them as zero, unlimited, or satisfied

### Requirement: Serialized context admission math
Admission SHALL include all serialized instructions, tool schemas, attachments, skills, turns, and selected context, plus reserved visible output, separately counted reasoning, and a safety margin. The lowest applicable route limit SHALL win and reasoning SHALL NOT be double-counted.

#### Scenario: Shared-window route
- **WHEN** input and generation share one context window
- **THEN** serialized input plus visible-output reserve, applicable in-window reasoning, and safety margin must fit while independent input and output caps also hold

#### Scenario: Reasoning already included
- **WHEN** the provider includes reasoning in the generation allowance
- **THEN** admission accounts for it once and records the accounting convention

### Requirement: Role and attempt budgets
Planner, builder, critic, judge, and summarizer roles SHALL have explicit output/reasoning reserves, worst-case spend or plan-quota reservations, retry and time limits, and concurrency caps per slice and phase. Estimated and observed usage SHALL be reconciled.

#### Scenario: Retry-aware quota exceeds the limit
- **WHEN** uncached input, output or reasoning, tool charges, and bounded retries exceed the available cost or plan quota
- **THEN** dispatch is blocked or narrowed before spending the route quota

#### Scenario: Read-only planning slice
- **WHEN** the selected slice performs only deterministic local projection
- **THEN** its provider-token, spend, and model-retry counts are zero and no model route is implicitly invoked

### Requirement: Required context survives budgeting
The system SHALL preserve a lossless anchor containing intent and contract identity, selected scenario, allowed effects, blockers, approval facts, and original evidence references. Required constraints SHALL NOT be compacted away or replaced by an unsourced summary.

#### Scenario: Required packet exceeds capacity
- **WHEN** required context cannot fit the effective route
- **THEN** the system narrows the slice without changing acceptance or reports a capacity blocker and does not mark unread evidence as verified

#### Scenario: Supplemental history is trimmed
- **WHEN** expendable history must be reduced
- **THEN** a route- and role-specific narrowed-slice manifest preserves every required requirement, capability, scenario, evidence reference and mapping, recomputes its serialized parts and new contract digest, and retains source references for excluded supplemental material
- **AND** absent or invalid narrowing evidence returns `blocked-capacity` rather than admitting a truncated packet

### Requirement: Fallback requires fresh fit and permission checks
Every fallback SHALL be re-tokenized and rechecked for effective limits, required tools or structured output, account quota, and data permissions before use. A larger or cheaper route SHALL NOT override data restrictions.

#### Scenario: Smaller approved fallback
- **WHEN** a 40,000-token required packet cannot fit a 32,000-window fallback
- **THEN** the system reloads only necessary evidence and narrows the slice, or reports a blocker instead of replaying the original packet

#### Scenario: Prohibited data boundary
- **WHEN** a fallback route is not authorized for the slice's data class or its observed region is absent from the approved residency set
- **THEN** no private content is sent to that route and the fallback returns `blocked-data-policy` regardless of available capacity

#### Scenario: Local model capacity
- **WHEN** a local fallback has lower configured sequence, KV-memory, slot, or latency capacity than its published model maximum
- **THEN** the lower effective resource limit controls admission

### Requirement: Budget evidence remains visible and comparable
Full and Mini SHALL share route-budget fields and evidence semantics, including selected and excluded context, overflow, retries, cache behavior, estimated and actual spend or quota, and accepted outcome. Missing fit evidence SHALL NOT appear green.

#### Scenario: Route usage is reconciled
- **WHEN** an attempt finishes or exhausts its retry limit
- **THEN** the result records actual route, token or resource usage, quota impact, retries, and any divergence from the estimate without changing acceptance based on cost alone

#### Scenario: Mini lacks rich reporting
- **WHEN** Mini renders a compact budget view
- **THEN** all blockers and required budget facts retain the same meaning and severity as Full's view
