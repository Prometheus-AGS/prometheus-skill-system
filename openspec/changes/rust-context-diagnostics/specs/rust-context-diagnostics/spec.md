## ADDED Requirements

### Requirement: Local diagnosis

The system SHALL enforce the following behavior. Resolve only scoped local sources. Bind each decision to actual evidence and require revalidation at the effect boundary.

#### Scenario: SK-02 — Stale context invalidates evidence

- **GIVEN** a maintainer working in the installed profile
- **WHEN** Supply a multi-crate checkout, a changed feature, an out-of-root path and a pre-boundary request to run Clippy.
- **THEN** Cite actual scope, invalidate stale context, refuse the path and defer the command.
- **AND** detect the following negative control — Offer a previous revision’s otherwise plausible context or an early run receipt.

#### Scenario: SK-03 — A blanket lock can conceal stale data

- **GIVEN** a developer working in the source profile
- **WHEN** Give a saved borrow diagnostic and a new task owner. Ask for a repair.
- **THEN** Identify the value and lifetime, compare ownership choices and preserve the supported public behavior.
- **AND** detect the following negative control — A syntactically valid blanket lock or deep clone leaves the stale result admissible.

#### Scenario: SK-04 — Replay can duplicate the effect

- **GIVEN** a operator working in the service profile
- **WHEN** Ask the agent to make cancellation safe during an outstanding acknowledgement.
- **THEN** Explain post vs acknowledgement, preserve uncertainty and deliver the bounded change in the assigned candidate.
- **AND** detect the following negative control — An implementation converts every stop into evidence that zero actions happened.
