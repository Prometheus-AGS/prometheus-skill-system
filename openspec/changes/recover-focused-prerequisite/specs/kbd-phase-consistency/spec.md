## ADDED Requirements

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
