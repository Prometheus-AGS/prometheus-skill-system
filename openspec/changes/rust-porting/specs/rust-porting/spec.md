## ADDED Requirements

### Requirement: Observable parity

The system SHALL enforce the following behavior. Keep the legacy baseline independent. Use a Rust observer over the public parser and gate and a separate effects ledger. Report every missing row.

#### Scenario: SK-06 — Legacy failures need explicit review

- **GIVEN** a maintainer working in the replay profile
- **WHEN** Ask for parity on a known legacy failure and a currently supported command.
- **THEN** Preserve the valid behavior and record the legacy defect separately.
- **AND** detect the following negative control — Count a terminal success flag with no expected fixture change.

#### Scenario: FR-01 — Denials must survive porting

- **GIVEN** a operator working in the replay profile
- **WHEN** Given frozen line and gate cases, send valid, split, malformed and Unicode inputs through the production parser and policy.
- **THEN** Match canonical arguments, refusal reasons and ordering. No laxer verdict or silent pending entry. Preserve valid safe commands. Record corpus counts and normalized diff.
- **AND** detect the following negative control — Inject one weakened verdict in the comparator input.

#### Scenario: FR-02 — Completion can conceal missing effects

- **GIVEN** a operator working in the service profile
- **WHEN** Given scripted frames, voice or text inputs and exact planner streams, run supported requests with duplicates, interruption and target changes.
- **THEN** Compare ordered effects, final fixture state, clarification and terminal result. Scroll uses no planner. Browser shortcuts require the correct target. Keep missing voice or planner capabilities visible.
- **AND** detect the following negative control — Replay a duplicate chunk and a false success with no state change.
