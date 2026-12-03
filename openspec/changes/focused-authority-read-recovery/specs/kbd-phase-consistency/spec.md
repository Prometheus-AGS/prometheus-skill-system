## ADDED Requirements

### Requirement: Inspect and recover a focused validation after a failed authority read

The CLI SHALL return canonical, read-only evidence for one matching phase, scenario, prepared root and command position. The corrected launcher's finite subprocess allowance SHALL be at most 90 seconds and 8 MiB per read. The CLI MUST retain the grant, binding, freeze, native start/receipt and dependent-control distinctions required by the launcher. A terminal failed launcher gate MUST remain spent even if its guard established that zero product workers started.

#### Scenario: Read both selected positions at project scale before dispatch

- **GIVEN** the existing 177-record UAR project with a signed two-position case and control and the settled native leaf
- **WHEN** the candidate's read-only CLI is invoked for each position under the corrected launcher limits before dispatch
- **THEN** both responses identify the same exact signed grant and membership with canonical phase, scenario, binding, starts and receipts, preserving the spent case and untouched control; the evidence includes duration and bytes for each read and the reads cause no UAR gate, worker or journal mutation

#### Scenario: One signed correction can execute after proved zero product starts

- **GIVEN** the spent provider-fixture grant, exact prior signed lineage and failed native receipt, original observations of zero product starts, complete authority diagnostic and independent evidence of prior effects
- **WHEN** the operator signs a fresh private root changing only the supported authority reader and qualified CLI identity and the scoped read is exercised on the selected active grant
- **THEN** the recovery binds the same existing case, dependent control, oracles and product candidate, preserves previous failures and receipts, permits one corrected case, and permits the control only after its native pass

#### Scenario: Refuse stale or contradictory evidence before the claimed action

- **GIVEN** a signed grant with one consumed native position and no passing case
- **WHEN** a caller presents a mismatched selector, omits credible zero-start or settled evidence, changes protected inputs, uses stale authority, starts the control early or replays the grant
- **THEN** it cannot produce an authorized new process or pass for the challenged operation; the earlier receipts keep their original outcomes
