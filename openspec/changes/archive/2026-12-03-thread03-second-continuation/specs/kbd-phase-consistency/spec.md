## ADDED Requirements

### Requirement: Bound a two-command verification continuation

KBD SHALL preserve the original signed continuation format and admit one further signed verifier correction after its direct case failure settles. Admission SHALL bind the original root, direct predecessor, failed gate receipt, corrected support inputs, separate retained output and unchanged two-command packet.

#### Scenario: Continue the same validation a second time
- **WHEN** the first continuation's case failed and settled before its control, and an operator binds the exact root, direct predecessor and new verifier inputs
- **THEN** the runtime admits one second continuation under the same frozen scope, runs the original case then its control, and preserves both original failed receipts.

#### Scenario: Refuse an unproven or repeated continuation
- **WHEN** the proposed retry changes the root, case, control or immutable artifact, lacks the exact settled failure, or attempts to spend the bounded second continuation twice
- **THEN** no additional grant or start is recorded.
