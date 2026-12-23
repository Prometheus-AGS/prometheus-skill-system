## ADDED Requirements

### Requirement: Comparable candidate identity

The system SHALL enforce the following behavior. Bind source, locks, fixtures, features and target before comparing runs. A paired trial varies only the pack. Use the attached matrix for scope and controls.

#### Scenario: PRS-BASE — Mismatched inputs invalidate a comparison

- **GIVEN** a release owner working in the isolated profile
- **WHEN** comparing matching manifests
- **THEN** Admit only the identical configuration and fixture identities.
- **AND** detect the following negative control — Change one feature or fixture digest.
