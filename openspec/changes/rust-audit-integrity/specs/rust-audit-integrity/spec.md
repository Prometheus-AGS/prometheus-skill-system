## ADDED Requirements

### Requirement: Trustworthy inspection

The system SHALL enforce the following behavior. Separate aggregate inspection from CI creation. Incomplete coverage takes precedence for exit status while preserving every known finding.

#### Scenario: SK-08 — A skipped analyzer could appear clean

- **GIVEN** a reviewer working in the cli profile
- **WHEN** Invoke the installed auditor on an existing workflow, a valid clean fixture and an unavailable required phase.
- **THEN** Preserve tracked files, distinguish clean, finding and incomplete exits and cite coverage.
- **AND** detect the following negative control — An empty successful response omits the requested phase.
