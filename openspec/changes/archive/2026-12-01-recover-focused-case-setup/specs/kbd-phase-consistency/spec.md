## ADDED Requirements

### Requirement: Recover a focused case only after a zero-start launcher failure

KBD SHALL admit a single signed successor per independently read-back failed edge after a passed prerequisite and a settled failed case launcher with zero starts. It SHALL preserve the existing binding, command coordinates and frozen membership. The successor SHALL verify the original passing prerequisite evidence and its unchanged candidate before the case and dependent control.

#### Scenario: Resume the original case with the same binaries

- **GIVEN** a passed prerequisite, a settled failed case launcher with a zero-start guard and no control start
- **WHEN** the operator signs a recovery binding those exact receipts and a reviewed setup correction
- **THEN** an ordered prerequisite readback, case and dependent control can settle once and historical receipts replay unchanged

#### Scenario: Refuse further effect on changed or used scope

- **WHEN** a changed prerequisite, nonzero case start, altered command scope, or duplicate recovery is submitted
- **THEN** KBD refuses it before a new run starts
