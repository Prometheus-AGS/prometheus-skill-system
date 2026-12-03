## ADDED Requirements

### Requirement: Recover a physically failed focused owner stream after a qualified repair

The native runtime SHALL admit one operator-signed recovery from a settled, physically failed authority-read leaf. It SHALL verify the predecessor chain and review, require separate build authority and matching receipts for each changed runtime, and preserve frozen membership, access checks, unaffected inputs, command order and historical failures.

#### Scenario: Repaired candidate can use the single remaining case and dependent control

- **GIVEN** a five-grant history with a spent failed case, a recorded HTTP 403, settled owned resources, one product start and an unstarted dependent control
- **WHEN** the operator binds the reviewed correction, obtains matching build receipts for both replacement runtime binaries, and submits the exact signed recovery
- **THEN** one case in a fresh private root can start with its pinned inputs, a passing case admits the one dependent control, and every historical failure remains inspectable

#### Scenario: Incomplete or replayed authority refuses before the challenged start

- **GIVEN** the same signed history
- **WHEN** the operator supplies an unsettled effect, mismatched failure, unauthorized edit, substituted binary, missing build receipt, early control, repeated start or replayed authority
- **THEN** the native runtime refuses the affected operation without admitting the challenged process or changing the frozen membership
