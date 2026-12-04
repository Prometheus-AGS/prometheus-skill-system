## ADDED Requirements

### Requirement: Continue a physically failed stream recovery with one signed follow-up

The native runtime SHALL admit one operator-signed follow-up build and case after a settled, physically failed stream-refusal recovery case. The failed case and its build SHALL be ancestors of the follow-up, and only reviewed, pinned repairs and edits SHALL change. Frozen membership, access checks, command order and historical failures SHALL be preserved.

#### Scenario: Reviewed repairs can use one follow-up build, case and dependent control

- **GIVEN** a stream-recovery history with a spent failed case whose guard shows one start, settled owned resources and an unstarted dependent control
- **WHEN** the operator binds the reviewed repair, obtains matching build receipts for the follow-up artifacts, and submits the exact signed follow-up case with its listed fixture edits
- **THEN** one case in a fresh private root can start with its pinned inputs, a passing case admits the one dependent control, and every historical failure remains inspectable

#### Scenario: Unsupported continuation refuses before the challenged start

- **GIVEN** the same signed history
- **WHEN** the operator supplies an unsettled effect, mismatched failure line, unlisted, mispinned or unreviewed edit, edit to the scenario oracle, edit whose reviewed patch removes or rewrites a line containing `assert` or `throw `, substituted binary, missing build receipt, repeated start or replayed authority
- **THEN** the native runtime refuses the affected operation without admitting the challenged process or changing the frozen membership
