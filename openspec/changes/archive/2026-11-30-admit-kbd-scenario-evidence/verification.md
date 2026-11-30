# Scenario admission qualification

## Disposable UAR change

The local Full workflow exercised the archived `preserve-provider-verification-model-id` change through the installed public CLI. The new opt-in phase used its own enrolled runner, two frozen scenario IDs and copies of 16 digest-checked historical files. The original fixture digests matched after qualification. No provider request was required.

| Process | Initial starts | Repair starts | Signed receipt ID |
| --- | ---: | ---: | --- |
| VERIFY-001 checker | 1 | 0 | `6c2a6f82b5c304ea1e5c5b8b763948babca0b623d63eb888c0e889818166d44d` |
| VERIFY-001 shortened-model control | 1 | 0 | `3ff1eac431626064ac68534bd662c4d8ea686c204c03692a94eadc600598968a` |
| CHAT-001 checker | 1 | 0 | `db37540e1fbcdc87044fa3e79859c0cc1d20b1e7b85b9ad4beb4a960e18c7718` |
| CHAT-001 original control | 1 | 0 | `f0c113a83b9452749fc65fb992bd36bf6ef42fd46f053f1d612fdba354c4be39` |
| CHAT-001 repaired client-turn control | 0 | 1 | `65704d7868e5e6c8ede91946718c7ed7c7b682f80c2932edb2dad9fd412d120c` |

Settings preserved the provider-qualified model ID and 65,536-token limit. The controlled peer rejected the shortened ID. The saved chat showed “Hello” on the expected route with tools denied. Both the historical PASS and the revised approval prose left CHAT-001 blocked because its negative control changed the run ID. That close attempt produced zero terminal events. B5 held the run and conversation fixed, matched the observed turn and rejected the alternate turn. Both original positive receipt digests survived. The blocker set became empty, and closure plus two concurrent replays produced one event, `eb55b08b-9a1f-4dd2-882a-9ea002703279`. The qualification resumed in the original disposable phase after a repair-container interpreter path correction.

The production tree was `1d2a9ad3a01c2e3236718dbcf537f4bf8894cb06` on baseline `ec07eef85d3e0c58a29b903f0d2d18844e9abf1e`. Executable SHA-256 was `e45ba768239be3fc524f8a4620fdacc9fb09ec3ee7fd2fa949631304e2e15937`.

## Versioned local candidate

PR #272 merged as `f78eccac25cad2a72e04e020e2e92c76ce60d966` with the same Git tree as its qualified head. Full 1.21.0 and CLI 1.17.0 were prepared on that baseline. The local offline locked development build produced SHA-256 `eb9e6d6b64f46c7a72b3d3992bd7e61e838903ee00d1460cb8d251d7d420f656`. Old-reader → candidate → old-reader readback agreed on all 1,602 signed UAR events, plan 180, sealed task 3.3, and 165/177 completed. The changed-event-ID control was rejected.

The shared Full/Mini corpus is under `shared/references/conformance/kbd-scenario-admission/v1`. Nine concurrency cases passed against the versioned executable and Full adapter. Two competing admission writers produced one accepted event and one duplicate. Two racing closes with discarded responses produced one terminal event, recovered through a fresh wrapper. Four checker/control starts were observed in total, with zero starts from handoff or replay. The older closure corpus cases 01, 04, 17 and 23 passed against the same executable. Legacy unbound progression added zero canonical dispositions. Bound legacy close and replay retained one disposition.

All thirteen proof cases ran at B4. The enrolled checker recorded nine starts. Only the designated reviewer's valid post-attempt judgment satisfied the subjective scenario. Successful process exit without the adopted predicate remained blocked. Empty or edited evidence, an insufficient control, an interrupted checker and unsigned amendments preserved the relevant blockers.

Continuity checks demonstrated scenario-local, shared and unknown impact, candidate mismatch and wrong-attempt refusal. B4 failed the restoration step of DEP-LOCAL. A retained its exact receipt and had one checker dispatch. B was explicitly invalidated at revision 25. Restoring the original bytes and resubmitting B's original receipt returned exit 7 and `duplicate-scenario-decision`. Review also identified a historical checker-reference lookup against the current policy after an amendment. The operator authorized a bounded repair of native receipt re-admission.

## Authorized B5 repair

Full 1.21.0 uses CLI 1.17.0. The final local executable SHA-256 was `3a8ec5cd2d38bf8425cbda9943b261c044ca36d9a19b08bc595f313a110a5572`. The signed journal recorded the original B receipt as accepted, invalidated, and accepted again at revisions 22, 23 and 24. Both retry routes added zero events. A stale revision and a receipt for the wrong scenario were refused. A signed checker rename reopened B alone. A kept its exact receipt. Receipt restoration, replay and the checker amendment added zero checker starts. The final reader matched both legacy reads of UAR's signed history and rejected the altered-event-ID control.

Local entries included the following commands, with private fixture and executable paths supplied at invocation:

- `cargo build --offline --locked --manifest-path tools/prometheus-cli/Cargo.toml -p prometheus-cli --bin prometheus`
- `node scripts/tests/kbd-scenario-continuity.integration.mjs` and the affected B5 cases selected by `--b5-recovery`
- `node scripts/tests/kbd-scenario-proof.integration.mjs` and `node scripts/tests/kbd-scenario-concurrency.integration.mjs`
- `node scripts/tests/kbd-live-journal-readback.integration.mjs` with accepted and denied cases, plus the four targeted public legacy closure cases
- `npm run check:release-version`, `npm run validate`, `npm run validate:harness-adapters`, `npm run check:distribution` and final generated corpus parity via `npm run validate:codex`
