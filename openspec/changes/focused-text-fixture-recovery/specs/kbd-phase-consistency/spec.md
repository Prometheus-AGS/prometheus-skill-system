## ADDED Requirements

### Requirement: Recover a text fixture after a physically failed diagnostic case

The CLI SHALL admit at most one owner-signed setup correction after an original two-command focus and its pinned diagnostic continuation both physically failed at the case. Both original native failures, evidence inventories and unsettled-guard history SHALL remain bound to their original inputs. The caller MUST reconcile prior effects independently before starting corrected work.

#### Scenario: The same case can finish after the diagnosed setup error

- **GIVEN** the current freeze and contract still match and the exact failed diagnostic receipt identifies the original fixture row and content mismatch
- **WHEN** the operator signs a fresh private root containing the reviewed literal processor insertion in the KB setup request and, if required, the qualified CLI reader digest
- **THEN** admission keeps the corpus, selectors, oracle, binaries, remaining input pins and commands identical and permits one ordered case followed by its control only after the case passes

#### Scenario: Refuse altered behavior and spent or uncertain authority

- **GIVEN** the predecessor history including the failed case and zero dependent control starts
- **WHEN** a caller changes any assertion, uses a different failure or lineage, supplies incomplete resource settlement, changes the reader outside the digest literal, dispatches the control early or spends the continuation twice
- **THEN** the affected process never starts, no new passing evidence is created and both earlier failed histories remain available
