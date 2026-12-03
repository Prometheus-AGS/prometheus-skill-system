## ADDED Requirements

### Requirement: Resume an authorized focused validation after a pre-start report error

The item runner SHALL allow an explicit one-time resume of the existing signed case and dependent control when a missing report directory prevented the first native gate start and the original evidence and current journal establish that no physical work started.

#### Scenario: Correct the report directory and use the existing grant

- **GIVEN** the original signed grant is current, the failed dispatch has no native gate ID, its raw outputs and blocked observation are intact, and the journal has zero starts, active gates and receipts for this grant
- **WHEN** the operator corrects the report directory and requests resume on the original candidate, inputs and selectors
- **THEN** the runner preserves the previous attempt and its evidence byte for byte, admits a single physical case, and runs its dependent control only after the native case succeeds
- **AND** the control can read the case gate ID and the associated output bytes at their contracted location and the runner can record the result through its existing observation command

#### Scenario: Refuse replay or an ambiguous predecessor

- **GIVEN** the operator requests resume but the signed inputs or evidence have changed, the directory is still unusable, a case already started, or another resume has claimed the attempt
- **WHEN** the runner inspects the original evidence, grant and native journal
- **THEN** it refuses before an additional physical start and preserves the original evidence
