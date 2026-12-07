# Value-led scenario workflow

Three small, instruction-only procedures turn a broad intent into a finite set of
useful behavior scenarios and an honest, scoped verdict. They reuse the existing
BDD adapters and the KBD adopted contract; they add no runner, ledger or phase
system. Method background: the independently published VLBV paper cited by
`value-scenario-discovery`.

| Invoke | Does | Never does |
|---|---|---|
| `/value-scenario-discovery <phase-or-contract>` | Proposes a finite, owner-calibrated frontier (SCN-001) | Adopts scope, authors executable tests, runs anything |
| `/bdd-cucumber-js author-only <contract> <IDs>` and `/bdd-cucumber-rs author-only <contract> <IDs>` | Writes features, real assertions, steps and config for adopted IDs with an assertion map (SCN-002) | Executes, imports test support code, installs, dry-runs, edits protected scenarios |
| `/value-scenario-verify <contract>` | Runs the adopted packet at the authorized complete value-phase boundary and reports scoped evidence (VER-001-003) | Replaces a runner, starts early checks, retries blindly, publishes, creates a successor |

## Order of use

1. **Define** during Assess/Spec/Plan with `value-scenario-discovery`. Review
   the proposal; only owner-adopted cases enter the contract's `scenarioMatrix`
   (stable ID, owner task, production entry, oracle, negative control,
   fixtures, evidence). Acceptance-bearing calibration documents are
   identity-bound through the contract's own adoption or amendment mechanism.
2. **Implement** every planned production change. No test, build, lint, probe
   or runner command runs against the unfinished code.
3. **Author** after production is complete. Export the adopted scenario with
   `node shared/scripts/kbd-oracle-author-input.mjs --project . --phase PHASE --item SCENARIO`.
   Give only that brief to a fresh author in an empty workspace. Keep the maker
   transcript, implementation diff and checkout outside that session. Choose a
   different checker model family when team policy allows and record the actual
   pairing. Authored features and steps remain `NOT_EXERCISED` until observed.
4. **Verify** once the complete value phase is implemented and a separate
   authorization names the actual boundary, candidate and effects. Record that
   authorization before the first attempt:

   ```bash
   node shared/scripts/kbd-boundary-authorize.mjs --phase <phase-id> \
     --authorizer "<who authorized it, and how>"
   ```

   Phase closure compares runner output against that instant and lists anything
   older. See [boundary authorization](/docs/kbd/boundary-authorization).

A task, hour, commit, checkpoint, reviewer request or compiler problem is not
step 4's boundary.

When the phase's value is that agents on several harnesses follow the method,
the packet's scenarios are the [protocol evals](/docs/kbd/protocol-evals-and-capability-evidence).

## Hand a stopped session back to the owner

Use the portable checker from the pack on Claude Code, Codex, OpenCode, Kimi,
Zed (ACP or standalone), or a plain session. It needs no native goal command.

```bash
node shared/scripts/kbd-goal-check.mjs --project . --phase PHASE --handoff
```

Return the handoff output verbatim before ending the turn so transcript-only
evaluators see the actual canonical readiness. Each adopted scenario carries
`PASS`, `FAIL`, `BLOCKED` or `NOT_EXERCISED`. When the next authorized action
belongs to the owner, the session ends with that owner's decision. Session
completion and phase closure have separate records.

| Checker result | Next action |
|---|---|
| `PASS` | End the satisfied goal. |
| `CONTINUE` | Take only the authorized next action. A running job needs an explicit wait deadline. |
| `STOP FAIL` | Preserve the B4 mismatch. The owner can authorize a scoped B5 repair or close unmet. |
| `STOP BLOCKED` | Report the missing prerequisite and affected scenarios, including the receipt of a failed shared build. |
| `STOP AWAITING_OWNER` | Present the pending decision, including no-progress or repeated-gap escalation. |
| `STOP BUDGET` | State the exhausted allowance and the owner's choice to extend it or end the session. |

A STOP ends the loop before another dispatch, edit or successor turn. Reflection
retains the distinct first-run failures and adopted ceiling for the phase,
including after an authorized B5. A shared failed build counts once and its
blocked dependents are listed separately. [Boundary authorization](/docs/kbd/boundary-authorization)

## Validation-only mode

When the operator switches a run to validation-only work, read the exact
membership with `prometheus kbd validation inspect`. Give the enrolled operator
the reported `membershipSha256` and the work inventory they are freezing. The
operator starts the mode with the exact digest.

```bash
prometheus kbd validation freeze --membership-sha256 <digest> --reason <reason>
```

The canonical writer preserves phase, change and task identities for that run.
Existing verdicts and evidence, eligible progress, and approved B5 repairs on
existing identities can continue. Record new features and improvements as
follow-ups for later development. An authorized successor run can open a new
inventory once the frozen run reaches its terminal lifecycle disposition.

For a frozen B5 repair, adopt a signed amendment that names the item and its
observed failed gate. A repeated command must use the adopted arguments and
working directory. KBD records the exact authorization and start together.
Run the item through the existing item runner so it can validate and retain
the matching evidence.

## Signed focused B4

An operator can authorize one independently prepared item while its parent
remains open. Use the current bound parent and its exact signed item grant.
Bind the existing owner and scenario, command order, prepared input hashes,
absolute executable paths and hashes, and the environment the child will see.
Keep the full parent packet. Use a private prepared root for the actual inputs.

```bash
node shared/scripts/kbd-boundary-authorize.mjs --phase <phase-id> \
  --boundary B4 --item <scenario-id> --authorizer <signed-approver> \
  --authorization <signed-grant.json> --signature <signed-grant.json.sig>
node shared/scripts/kbd-item-run.mjs run --phase <phase-id> \
  --item <scenario-id> --grant <grant-sha256>
```

Each gate start is claimed once in the signed journal. A dependent control
needs successful preceding receipts. Use `prometheus kbd validation inspect`
for those receipts and active starts. If a focused runner loses its finish,
an enrolled operator must observe the child disposition before abandoning it.
Pass `--observed-disposition <file>` to `prometheus kbd gate settle` with the
exact `gateId` and terminal `outcome`. Include `exitCode` for `exited` or
`signal` for `signalled`. Use `not-started` only after confirming that the
reserved child never launched. Abandonment leaves the grant spent. Focused
evidence earns credit only for the matching item.

Qualify the native CLI and pack locally before activating these operations in a
shared project. Use one authoritative writer and fence all other writable peers
and fallback writers before the first grant or freeze. Product launcher,
staged artifacts and release still need their own qualification.

## Journal-backed scenario results

New phases opt in at adoption through [the scenario admission contract](https://github.com/Prometheus-AGS/prometheus-skill-system/blob/main/skills/process/kbd-process-orchestrator/references/schemas/scenario-admission.v1.schema.json). For each required behavior, pin its starting condition, observable predicate, checker/version and enrolled harness, dependencies, environment, dependent control, priority and repair path. Subjective checks also name their reviewer. The native writer evaluates evidence captured outside the repair agent's write authority.

Use `prometheus kbd --path <project> phase readiness --id <phase> --json` to inspect the canonical blockers, their reasons and the authorized action. Submit the exact checker gate ID through the installed item runner. A scoped repair can retain the checker receipt and replace just a failed dependent control. Readiness ordering and evidence credit are shared by direct CLI, Full and Mini. The authorized workflow requests closure after the last blocker clears.

Qualification uses the versioned [Full/Mini case corpus and independent observation guide](https://github.com/Prometheus-AGS/prometheus-skill-system/tree/main/shared/references/conformance/kbd-scenario-admission/v1). Its machine-readable manifest names both protocol schemas and the Full public-entry runners. Consumers should pin the published Full revision and record the binary digest they used.

## Protect the adopted oracle

Adopt custom feature and step files in each scenario's `oracle.paths`. A journal
control uses the adopted `controlPredicate` to compare captured output from its
signed receipt. An ordinary legacy control needs an exact nonzero child exit
(`negativeControl.expectedExit`, 1–125) on its scoped receipt to record a new
PASS. A failed comparison keeps the original evidence and goes to the owner.

At final local certification, supply the last certified Git base, actual
candidate commit and KBD phase to `scripts/verify-protected-tests.mjs`.
Changes to protected files require an exact, independently SSH-signed
`prometheus-test-change` approval. Changing the adopted contract itself
requires the separate signed KBD amendment. [Protected-file certification](/docs/kbd/bash-mutation-guard)

## Calibration

Provide a few reviewed examples: an ordinary useful operation, an available but
irrelevant test (deferred with its reason), and a rare mandatory constraint such
as an integrity or authorization requirement. Likelihood stays qualitative or
`UNKNOWN`; no probabilities are invented. A material model or context change
sends unfamiliar candidates back through review instead of silently making them
blocking.

## Dispositions

| Situation | Disposition |
|---|---|
| Exercised production oracle is unmet | `FAIL` |
| Required assertion never observed (or disabled/always true) | `NOT_EXERCISED` |
| Stale candidate/config/oracle, missing runner/permission/fixture, failed cleanup, uncertain effect | `BLOCKED` |
| Correct scoped observation, effective negative control, limits and cleanup met | `PASS` within that scope |

A zero process exit never passes. A disconnected `return false` probe proves
nothing about oracle sensitivity; challenge the real assertion or comparison
with its agreed plausible false positive. Earlier failures, consumed budget and
unknown effects are kept. After a failure the authorized repair is a complete
implementation batch followed by the smallest confirming run, with lineage kept.

## Worked example — changing the default provider in Settings

In a disposable Settings pilot, the browser saved a new default and showed it after reload. The service also reported the new value as saved and effective. The next browser conversation returned HTTP 401 before either synthetic provider saw the request. These observations answer two different questions. The operator could see that the value persisted. With an admitted principal and verified synthetic models, the observer saw provider A serve a marked turn before the switch and provider B serve one afterward. Both replies rendered in the browser. After UAR rejected an invalid configuration, B still served a fresh turn. On the Settings page that was open across the rejection, the observer found no matching warning text or visible alert during a 5.16-second window. Routing and visible failure reporting therefore had different outcomes on the same build.

Suppose the owner has adopted separate scenarios for persistence and routing. Keep their existing IDs, fixtures, protected oracles and acceptance criteria. Record the following outcomes in the adopted packet when the corresponding conditions occur.

| Observation | What to record |
|---|---|
| The browser reload and the independent settings read agree on the new default. | Record the persistence observation for its scenario. Award a scoped PASS only when that scenario's agreed controls and evidence are complete. |
| A valid, authorized request goes to the old provider. | Record FAIL for routing. The provider observation contradicts the promised outcome even if the Settings UI looks correct. |
| The disposable principal cannot start a conversation, as in the 401 attempt. | Record BLOCKED for the attempt and identify the missing prerequisite. The provider assertion was NOT_EXERCISED. Keep the earlier persistence observation. |
| An invalid candidate is rejected. | Record the rejection. A claim that the last good provider still serves requires a fresh observed request. An empty observer log supplies no PASS. |

For a later authorized boundary, compare each receipt with the current candidate. If a budget-only amendment kept the same phase lineage, scenario, serving artifacts, inputs, fixture and oracle, an earlier admitted PASS for persistence can be carried. Record the unchanged `scenarioDigest` on the carried outcome and set its `carriedFrom.contractDigest` to the prior binding's `contractDigest`. Retain the original receipt and source identities. Check the previous binding and receipt in the phase record. A pair of digest fields alone cannot demonstrate that the operator observed the outcome.

If fixing the principal changes the configuration used by a scenario, repeat that scenario on the new configuration. Changed code or served assets, changed inputs, a changed oracle, and unknown impact also require fresh evidence for the affected claim. Retain the earlier attempt as history. To challenge the comparison, present a receipt for a different serving artifact to the same oracle and confirm it cannot earn PASS. The existing closure command remains responsible for admission.

This example uses the bounded closure, method selection, scenario calibration and evidence admission already delivered in [#184](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/184), [#195](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/195), [#196](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/196) and [#219](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/219).

## Closure

Evidence goes to the existing canonical writer through `boundary-results.json`
(consumed by `shared/scripts/kbd-phase-close-eval.sh`). The report keeps six
claims apart: authored implementation, measured contract acceptance,
demonstrated runtime value, unresolved gaps, release eligibility and release
authority. Unsupported closure dispositions stay refused.

## Limits

- The procedures are instructions. They cannot force a model to obey and do not
  intercept arbitrary commands; enforcement is exactly what the host and the
  KBD runtime provide. Qualify the host sessions and runtime paths you rely on.
- The default frontier is small by design. A full multi-hundred-scenario
  catalog with a completeness contract is not covered here.
- Execution is deferred to the authorized boundary; this guide claims no
  behavior has been run.
- `bdd-testing` is a deprecated redirect; use the adapters above.

## Non-coding delivery

Choose the observable result before dispatch. A reviewer can accept a particular draft, while a send requires separate approval of the message, audience, destination and spend and a receipt from the delivery system. [Deliver an approved campaign to local Maildirs](campaign-delivery.md)

## Traceability

| Requirement / scenario | Where it lives |
|---|---|
| SCN-001 bounded, calibrated discovery | `skills/testing/value-scenario-discovery/SKILL.md` |
| SCN-002 author-only JS/Rust, ID and oracle linkage | `skills/testing/bdd-cucumber-{js,rs}/references/author-only.md` and mode routes in each `SKILL.md` |
| VER-001 real operation and sensitivity challenge | `skills/testing/value-scenario-verify/SKILL.md` ("Run the smallest adequate real path") |
| VER-002 attempt lineage, FAIL/BLOCKED/NOT_EXERCISED | same skill, "Retain every material attempt" |
| VER-003 canonical closure and stop | same skill, "Use the actual canonical writer" |
| Replaced conflicting guidance | `skills/testing/bdd-lifecycle-loop/SKILL.md`, `skills/process/kbd-process-orchestrator/references/integrations/bdd-testing.md`, `references/architecture.md` |
| Policy authority from #195 | [Selected method recovery](kbd-selected-method-recovery.md) |
