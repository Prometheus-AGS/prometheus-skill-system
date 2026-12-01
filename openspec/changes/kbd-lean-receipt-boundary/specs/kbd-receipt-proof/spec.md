## ADDED Requirements
### Requirement: Independent receipt progress
The pack SHALL route receipt decisions through the canonical native writer and SHALL preserve unresolved items other than the admitted item.

#### Scenario: One of two items clears
- **GIVEN** A and B are required in a fresh scope and the receipt applies to A
- **WHEN** the accepted receipt for A is recorded
- **THEN** A is accepted, B remains pending, and no terminal PASS is written

#### Scenario: Close still needs signed current evidence
- **GIVEN** B remains pending or another mandatory gate is unsatisfied
- **WHEN** the operator attempts a PASS close
- **THEN** the canonical authority refuses without changing the terminal disposition

### Requirement: Scope of proof
The Full release SHALL link checked Lean theorems to the extracted Rust admission and closure predicates; Mini SHALL use the same native source revision. Neither SHALL require Lean or hosted inference to run the shipped CLI.
