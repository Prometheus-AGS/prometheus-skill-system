## 1. Baseline and adoption

- [x] 1.1 Integrate PR #272 at ec07eef8 or its merged equivalent. Identify the candidate revision and reuse its signed first-run grant, frozen inventory and bounded repair authority. Track implementation and resume through this OpenSpec checklist.
- [x] 1.2 Define the versioned opt-in contract, adoption and amendment fields, observation/receipt bindings, native decision and reason shapes, operator priorities, and legacy mode for Full and Mini.

Local implementation baseline: `ec07eef85d3e0c58a29b903f0d2d18844e9abf1e` (PR #272), on `codex/admit-kbd-scenario-evidence`.

## 2. Production implementation

- [x] 2.1 Capture the pinned checker's output outside the repair agent's write authority. Authenticate bytes or digest through the enrolled harness and implement designated reviewer signatures for subjective observations.
- [x] 2.2 Implement native receipt resolution and predicate/control verification, journaled admission, rejection and bounded invalidation, conflict handling and deterministic replay. Reuse the existing writer lock and revision discipline.
- [x] 2.3 Implement read-only readiness, deterministic blocker selection, current applicability and atomic close across direct and wrapper routes. Preserve all existing exit predicates, authority and legacy behavior.
- [x] 2.4 Expose the native operations and route the installed Full adapters and skill through them. Suppress unchanged retries across restart, reread after ambiguous responses and immediately invoke authorized close. Provide the common interface for Mini #109.

## 3. Local integration boundary

Complete all production work before authoring or running integration scenarios. Execute the local B4 packet once. Use B5 only after an authorized bounded repair.

- [x] 3.1 After implementation, author the shared conformance corpus and independent oracles for 3.2–3.6. Use an external process-start recorder, exact receipt IDs, frozen membership and ordered signed events.
- [x] 3.2 Run the installed combined CLI through an existing VLBV entry point on a fresh opt-in phase. Admit A with unfinished sibling work using #270, observe B fail, inspect readiness, authorize and prove only B under #271, and let the authorized workflow close. Require zero A redispatches, the same A receipt ID, zero inventory additions and exactly one terminal event.
- [x] 3.3 Exercise independent versus shared input/artifact, environment or requirement changes, unknown impact, unrelated later receipts, missing lineage, incompatible candidates and stale/wrong-attempt evidence. Check exact affected IDs, preserved receipts and blocker reasons.
- [x] 3.4 Exercise a successful process without behavioral proof, signed insufficient assertions, missing/tampered bytes, editable PASS files, wrong checker, missing or wrong reviewer and valid post-attempt reviewer judgment, failed controls and interrupted attempts. Check amendment authority for expectation/checker/inventory changes. Compare direct CLI and adapter normalized decisions on contradictory summaries using shared Full/Mini vectors.
- [x] 3.5 Exercise priority ties, unchanged refusals across handoff with zero new starts, two competing admission writers, change between readiness and close, racing closes, ambiguous responses, restart and exact/conflicting replay. Check read-only readiness, current gate reasons, journal reconstruction and exactly one terminal event.
- [x] 3.6 Exercise legacy phase replay and closure. Run the existing local-only UAR status/audit old-reader → candidate → old-reader comparison on signed history, including sealed task 3.3 and 165/177. Record the combined revision, installed executable digest, commands, external starts, receipt identities and journal outcomes. Record elapsed time and repeated refusals separately. Supply contract and corpus references for Mini #109.

### Disposable UAR qualification, 2026-11-30

The local combined build used PR #272 at `ec07eef85d3e0c58a29b903f0d2d18844e9abf1e` and production tree `1d2a9ad3a01c2e3236718dbcf537f4bf8894cb06`. Installed executable SHA-256 was `e45ba768239be3fc524f8a4620fdacc9fb09ec3ee7fd2fa949631304e2e15937`.

The installed Full adapter exercised the archived UAR change in a fresh, frozen two-scenario phase. The historical PASS and revised approval prose both left CHAT-001 as the sole blocker. The refused close produced zero terminal events. The process-start log recorded VERIFY, its control, CHAT, its failed control, then one repaired client-turn control. Both original positive receipts survived byte for byte. Fresh readiness returned an empty blocker set. Closure and two concurrent replays yielded one signed terminal event. Read-only signed UAR comparison preserved plan 180, revision 1602, sealed task 3.3 and completion 165/177. All 16 original fixture file digests still matched after the run.

Local signed qualification and readback reports are in `/private/tmp/kbd273-qualification.anEdI4by/resumed.json` and `signed-history-readback.json`. The repair continued in the same phase after correcting the isolated proposer's Python path.

The authorized B5 repair passed restored-input readmission, replay and a signed checker change. See `verification.md` for the versioned candidate and public-entry outcomes.
