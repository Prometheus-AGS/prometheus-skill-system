# KBD scenario admission conformance, version 1

Full #273 and Mini #109 share the operations and expected outcomes in [cases.json](cases.json). The root keys `contract` and `wire` give repository-relative paths to the operator-adopted contract schema and the public response schema. Resolve them against the same Full revision as this corpus. In a packaged installation, the schemas are under `skills/kbd-process-orchestrator/references/schemas/`.

## Running a case

Each suite has a Full runner in `fullRunners`. Each case has a stable ID, inputs describing the action to perform, and expected observations. Mini can drive its own installed adapters using these same inputs and expectations. Use the combined native CLI, fresh disposable projects and enrolled signers, per-scenario operator-adopted predicates and real checker/control processes. Dynamic IDs such as phase, grant, signing key, gate and terminal event ID come from that run. Use the fixture's two scenario IDs for logical A and B, preserving the tie-break order for equal adopted priorities.

Query the native CLI and installed adapter on the same signed facts. Compare the protocol fields in `narrative-parity`. Compare reason codes inside the scenario blocker or native refusal as applicable. Use a scenario-level reason even when the CLI itself exits successfully after recording a blocked fact. For refusals that preserve the authority state, check the retained binding, journal and accepted receipts before and after the operation.

## Evidence

- Count actual launches in the checker's external process-start log. Capture its position before repair, then compare the appended operations with the expected sequence. An attempted dispatch and a real process start are different observations.
- Read signed audit events and resolve exact checker and control gate IDs. An unchanged receipt means the identical ID from before the operation remains applicable. Compare ordered journal identities across a fresh process, including the single terminal event and closure key where specified.
- Read native validation inventory before and after the workflow and compare the phase/change/task membership. Record elapsed time, total dispatches and unchanged refusals separately.
- Exercise the historical cases through the [legacy closure corpus](../../kbd-phase-closure/v1/README.md). For UAR use the existing read-only status/audit old-reader, replacement, old-reader comparison. The pinned historical project and its private receipts stay on the authorized host.
- Record binary digest, revision, adapter identity, executed case IDs and observed outcomes. An unavailable signer, host, fixture or unexercised branch is a reported coverage gap. The corpus describes expected behavior; release evidence comes from an actual run.

The authorized Skill System integration boundary governs local execution. Optional cross-provider comparisons can reuse the workflow case after product qualification.
