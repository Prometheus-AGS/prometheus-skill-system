## ADDED Requirements

### Requirement: Preserve signed handoff history through native reader replacement

A replacement native KBD CLI SHALL replay previously accepted signed task handoffs with their original identity and completion effects. Its supplied handoff command SHALL retain its existing signed proof and retry rules. The exact replacement executable SHALL pass a read-only comparison with the installed reader on the existing UAR journal before installation.

#### Scenario: Continue from the existing signed UAR history

- **WHEN** the operator has a qualified replacement CLI for the same Mac Pro and an existing UAR journal containing a signed task handoff
- **THEN** the old and replacement readers report the same signed history, work identities, task completion, closure, active phase and implementation count
- **AND** the verified executable installed after the PR update has the same digest as the executable that passed the comparison

#### Scenario: Refuse a replacement if the existing history differs

- **WHEN** the candidate cannot read the signed event or its settled baseline, signature identity, task status, inventory, or audit digest differs
- **THEN** deployment is blocked and the existing readable CLI and pack remain active
- **AND** neither comparison writes to UAR or changes its frozen work set
