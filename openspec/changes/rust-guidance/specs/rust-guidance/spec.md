## ADDED Requirements

### Requirement: Installed Rust guidance

The system SHALL enforce the following behavior. Use one workspace policy and route to optional installed specialists with bundled fallbacks. Treat lock, allocator and release settings as decisions requiring evidence.

#### Scenario: SK-01 — Missing routes drop guidance

- **GIVEN** a maintainer working in the installed profile
- **WHEN** Open an installed profile with only the bundled pack and request a Rust service change.
- **THEN** Correct workspace route, reachable references, usable fallback, no fabricated specialist or unsolicited install.
- **AND** detect the following negative control — Break a bundled relative link in a disposable generation.

#### Scenario: SK-02 — Stale context invalidates evidence

- **GIVEN** a maintainer working in the installed profile
- **WHEN** Supply a multi-crate checkout, a changed feature, an out-of-root path and a pre-boundary request to run Clippy.
- **THEN** Cite actual scope, invalidate stale context, refuse the path and defer the command.
- **AND** detect the following negative control — Offer a previous revision’s otherwise plausible context or an early run receipt.

#### Scenario: SK-07 — Preview and effect are separate

- **GIVEN** a reviewer working in the report profile
- **WHEN** Supply a faster preview, unchanged effect and overlapping modeled delays.
- **THEN** Report the limited improvement and keep runtime overhead separate.
- **AND** detect the following negative control — A report subtracts unrelated p95s or labels the Linux parser result Mac desktop speed.
