# Boundaries (B0–B6) and the value-phase boundary sequence

This is the **only** definition of a gate, checkpoint or boundary in the pack.
Every skill, prompt, integration note and harness protocol that mentions one links
here and defines none of its own. VLBV is the method for every phase (see
`method-context.md`); a signed `KBD-METHOD` deviation may name another execution
cadence for one phase, and the closure packet discloses it.

Generated code executes at **B4**, once, and — only after an authorized repair —
at **B5**. Nowhere else. Editor/LSP diagnostics read while writing code are static
reading, not execution.

| ID | Boundary | Trigger | Allowed | Not allowed |
|---|---|---|---|---|
| B0 | Edit batch | Any edit | Reading, static reasoning, editor/LSP diagnostics | Any execution of generated code: tests, builds, compiler checks, imports, lint, typecheck, probes |
| B1 | Task end | `kbd-apply end-task` | Journal the transition | QA, review, tests, build |
| B2 | Change end | Last task of a change | Record implementation complete; `openspec validate --strict` (a static check of spec documents only) | Refiner, adversarial review, OpenSpec verify, archive, tests, build |
| B3 | Checkpoint | Cadence tick, time limit, compaction, pause, harness handoff | Save state, stop admitting new scope, write the handoff | Any execution; refreshing the pack or OpenSpec |
| B4 | Value-phase boundary | All planned production complete, contract amended to `implementationComplete`, separate current authority | The boundary packet, once, in order (below) | Commands outside the packet; retries |
| B5 | Repair boundary | B4 produced FAIL and the owner authorizes a bounded repair within `budgets.repairAttempts` | Complete the agreed repair, then rerun only the affected scenarios and their negative controls; invalidate affected evidence | New scope; weakening an oracle without a signed amendment |
| B6 | Release and publication | Phase CLOSED and release authority given | Delivery-cadence publication procedures | Treating publication as acceptance |

## The B4 sequence

One normative sequence. `kbd-execute`, `value-scenario-verify`, `delivery-cadence`,
`kbd-reflect` and `cross-tool-protocol.md` reference it; none restates it differently.

1. **Admit.** `kbd-phase-readiness-check.sh` confirms the latest non-superseded
   contract digest, complete production, method resolution and current boundary
   authority. The owner's authorization is recorded once, before any attempt, with
   `node shared/scripts/kbd-boundary-authorize.mjs --phase <id> --authorizer <who>`
   (an append-only event in `boundary-authorization.json`; `--boundary B5` for an
   authorized repair). Closure compares runner output under the contract's
   `boundaryPacket.runnerOutputGlobs` against this instant and lists anything older
   in the closure packet (passive evidence of early execution; it never blocks).
2. **Freeze the candidate.** Record source, build, configuration, fixture and
   reference identities. Delivery-cadence `candidate freeze` *is* this step.
3. **Run the boundary packet once, in order.** Commands are typed `build`, `run`,
   `scenario` and `negativeControl` (contract v2; v1 contracts list them as
   strings). The cadence checkpoint's build and functional run are the packet's
   `build` and `run` entries, not a separate execution.
4. **Record.** Write `boundary-results.json` with one verdict per scenario —
   `PASS`, `FAIL`, `BLOCKED` or `NOT_EXERCISED` — and `executedBy`
   (`harness`, `version`, `model`). Keep the original runner output beside it.
5. **Cumulative static QA and adversarial review.** One artifact-refiner pass and
   one cross-model adversarial review over the whole phase diff. The refiner
   triggers no build.
6. **Close.** `kbd-phase-close-eval.sh` evaluates against the bound contract and
   writes the closure object and `closure-packet.md`.
7. **After CLOSED only.** OpenSpec verify and bulk archive for every change in the
   phase (archiving earlier would write unverified behavior into `openspec/specs/`).
8. **Reflect.** Plan-versus-outcome differences and contract-accuracy metrics
   (`kbd-reflect`).

If step 3 yields any FAIL, steps 5–7 do not run: the owner either authorizes B5 or
closes the phase unmet. A later green receipt never overwrites an earlier failure.

## Working one open item at a time

Owner decision, 2026-11-28 (issue #267), on how the Implementation-First policy's
"run the boundary packet once" reads for a single scenario: **per item**. The
first run of an item's commands is part of the one B4 run and needs the B4
authorization with production complete. Any rerun of that item is B5: it needs
the owner's B5 authorization (`--boundary B5 --item <scenario>`) and counts
against `budgets.repairAttempts`. An item that was never exercised therefore has
a route that is not a repair.

For a phase adopting `scenarioAdmission`, query
`prometheus kbd --path <root> phase readiness --id <phase> --json`. This
read-only view gives the selected scenario, reason, owner and next action. Use
its operator-priority order and stable scenario-ID tie-break. Dispatch only the
selected eligible item through its existing signed authority. After the checker
and control run, submit the exact checker gate ID with
`kbd-item-run.mjs record --phase <phase> --item <id> --receipt <gate-id>`.
For subjective observations include `--reviewer-judgment <signed-file>`.
The native writer verifies the captured evidence and returns the admission decision.

If a signed B5 amendment authorizes a control-only repair, native readiness
identifies the failed control receipt, retained checker receipt and exact control
command. Run the selected item normally. The adapter dispatches only that control
and resubmits the retained checker receipt for admission against the replacement
control. A new reviewer judgment is required when the adopted judgment binds
different evidence. If interrupted, reread readiness before taking another action.

Use the journal for recovery. An unchanged refusal starts zero additional runs.
Report the missing evidence and named owner or required decision. After an
ambiguous operation reread canonical readiness before acting. The installed
record workflow calls canonical close when the next authorized action is
`close`. If budget measurements are needed, supply `--budget-file <report>`
with the phase, run, bound contract digest and existing budgetConsumption
accounting. Independent time, dispatch and refusal measurements are diagnostics.
Handoffs carry the revision, adopted outcome, open IDs, receipt references and
authorized action. Keep provider-specific continuation data inside its adapter.

For a legacy phase, `node shared/scripts/kbd-item-run.mjs` works one scenario of a version 2 contract:

| Step | Command | Effect |
|---|---|---|
| Run | `run --phase <id> --item <scenario>` | Runs only that scenario's commands, its negative control and the packet's `build`/`run` prerequisites (skipped only when that item already passed them on the same clean tracked tree), each through `prometheus kbd gate run` (signed start before, signed finish after). Writes an attempt record before the first start. |
| Record | `record --phase <id> --item <scenario> --entry <file>` | Stores the observed verdict once. The entry cites the attempt's own output files. PASS is refused unless every scenario command exited 0, each command and the negative control has a gate receipt, and each one's output is cited. An exit status never produces a verdict. |
| Settle | `settle --phase <id> --item <scenario> --reason <text>` | After a lost run (start with no finish) and a B5 authorization: records a blocked finish so an authorized rerun can start. Reconcile the lost run's effects first. |

One B5 authorization backs one rerun: an event already recorded on an attempt is
spent, for every item. `settle` and the rerun that follows it for the same item
are one repair and share an event. A PASS clears an item only while the files it
cites still match the digests the runner recorded when it captured them.

Attempts live in `<phase-dir>/evidence/items/<scenario>/<attempt>/` and are never
rewritten. Once that ledger exists, `kbd-phase-close-eval.sh` lists the open
items with a reason and next action for each and exits **8** without recording a
whole-phase disposition. When no item is open it composes
`evidence/closure-input.json` from the cleared items and decides the phase once.
An item reopens only when a source it recorded changes or a signed amendment
touches its scenario. A result already proven in a whole-packet
`boundary-results.json` stays valid under the rules it was recorded under and is
not rerun. `worklist.json` and `worklist.md` are regenerated views, never
authority. Whether a negative control's output shows the expected rejection
remains the recording agent's observation.

## Closure states

The four states are separate and never inferred from each other:
`implementationComplete`, `behaviorAccepted` (B4/B5 passed every mandatory
scenario), `releaseEligible`, `releaseAuthorized` (a separate owner decision).

## Control level

On every harness, the pack's item run and record commands check execution authority
and evidence at their own entry points. An unauthorized generation request in
`enforce` records the phase, state, attempted action and next step in
`<phase-dir>/execution-gate.jsonl` and ends before dispatch. A missing canonical
projection is logged as a gap in the phase directory when resolved, or at
`.kbd-orchestrator/execution-gate.jsonl` when only the project is known.
`observe`, `off` and a current signed method override preserve the ordinary
B4/B5 and receipt requirements. See the VLBV skill's Control level for settings.

The campaign connector applies the same early decision and checks separately
approved send scope before delivery. Shell and editor tools remain unrestricted.
Outside the pack entry points, declared output mtimes provide passive evidence;
the final Git integrity check covers protected test paths. Contract digest,
staleness and amendment checks remain enforced by canonical KBD commands.
