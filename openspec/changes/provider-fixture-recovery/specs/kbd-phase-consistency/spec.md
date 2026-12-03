## ADDED Requirements

### Requirement: Recover a focused validation after a private provider setup failure

The CLI SHALL admit at most one signed setup recovery from a two-command focused text-fixture recovery whose case physically failed at private chat admission and whose control never started. The CLI MUST preserve the original, pinned diagnostic and text-recovery receipts, stop on missing or unsettled evidence, and retain the same product candidate, frozen membership, contract, commands, and oracle.

#### Scenario: A reviewed private provider correction admits one ordered case and control

- **GIVEN** the original, diagnostic and text-recovery grants form an exact signed chain with a settled failed case on each, and the operator has preserved the prior effects
- **WHEN** the operator signs a fresh root with exact reviewed edits to verify the configured provider/model, serve its real verification request, retain failed response bodies, and bind the qualified reader if necessary
- **THEN** the ordinary gate admits one case and allows its original dependent control only after that case passes, retaining earlier evidence on its original inputs

#### Scenario: An unsupported correction cannot produce a start

- **GIVEN** the complete prior lineage and frozen case and control
- **WHEN** a correction changes an oracle, product or unrelated input, presents stale, missing or contradictory evidence, attempts control before a passing case, or reuses spent authority
- **THEN** the challenged operation is refused before a process starts and the earlier receipts and validation membership remain intact
