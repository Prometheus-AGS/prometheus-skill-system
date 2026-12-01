## ADDED Requirements

### Requirement: Recover a started and settled focused case

KBD SHALL admit one signed successor to an exact failed focused case that started once, settled its child and both native workers, retired its owned private runtime stores and Linux container, and left its dependent control unstarted. Admission SHALL preserve the parent binding, scenario owner, command order, and unchanged artifact inputs. It SHALL verify the signed prerequisite receipt and exact archived result before the successor can execute the original case and control.

#### Scenario: Exact owned started case can recover

- **GIVEN** a focused prerequisite passed and its started case failed with both native workers and private resources settled
- **WHEN** the operator signs the exact gate and failure capture, retained prerequisite, and reviewed support correction
- **THEN** KBD accepts one successor that verifies the retained builds, runs the existing case and control in order, and preserves history and frozen membership

#### Scenario: Started case repair without exact settlement is rejected

- **GIVEN** a focused case is consumed under its existing owner
- **WHEN** a proposed repair lacks unique case or settlement evidence, changes the command or retained result, or tries to spend the failed edge again
- **THEN** KBD refuses it without starting a process or advancing validation
