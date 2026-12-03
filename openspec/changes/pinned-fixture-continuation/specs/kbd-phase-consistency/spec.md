## ADDED Requirements

### Requirement: Resume a failed case using its signed shared fixture

The runtime SHALL admit at most one signed diagnostic retry of a settled failed case on its original inputs. The retry grants no prior product credit.

#### Scenario: Preserve the original validation scope

- **GIVEN** both case and control pin the same environment-bound fixture, original executables and candidate
- **WHEN** the operator signs a fresh private root with independently reconciled prior effects
- **THEN** frozen membership, original signed failure, fixture bytes, executable identities, oracle, selectors and command order remain verifiable, and any updated reader pin identifies the qualified verifier

#### Scenario: Identify a failed comparison in a frozen case

- **GIVEN** a two-step signed grant references a pinned nested JSON fixture through the same environment variable on both commands and its only gate failed after execution started
- **WHEN** the owner signs one recovery with the original terminal receipt, independently reviewed settlement and exact diagnostic inputs
- **THEN** the actual CLI admits the new private root once, preserves the prior failure, and admits the control only after its own case succeeds

#### Scenario: Refuse a changed validation or uncertain settlement

- **GIVEN** the signed original grant and failed gate
- **WHEN** a recovery substitutes a fixture, an unrelated or unpinned module, a changed oracle, binary or command, omits settlement, repeats the grant, or dispatches the control early
- **THEN** the CLI rejects that operation before the affected process starts

#### Scenario: A real mismatch stays failed and names the source row

- **GIVEN** the disposable signed fixture returns one matching document with a deliberately incorrect chunk index
- **WHEN** the CLI starts the signed retry against the original assertion with the diagnostic enabled
- **THEN** the receipt names the fixture ID and index mismatch, the case remains failed and there are zero control starts

The operator-signed recovery SHALL bind the before and after hashes of the diagnostic helper and, when required, the reader-pin helper. The original fixture, launcher, full predicate and command definitions stay intact. The reader-pin correction changes only the exact qualified CLI digest literal. Independent pre-dispatch review checks the retained inputs and compares each approved edit. The successful case and intentionally failing case run in separate disposable projects.
