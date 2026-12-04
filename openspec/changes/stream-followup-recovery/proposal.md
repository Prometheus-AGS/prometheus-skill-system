## Why

A single operator needs to finish a frozen knowledge validation. The first stream-refusal recovery admitted one repaired build and one case. That case reached the live product and failed for a new, diagnosed reason: a fixture setup defect and a product defect in the checkpoint source snapshot. The current CLI admits a stream build or case only after an authority-read leaf. It refuses any further chain while the spent build and case exist outside that chain. The operator therefore cannot rerun the validation with the reviewed repairs, and the frozen record stays open.

## What Changes

Admit one owner-signed follow-up build and one follow-up case after a physically failed stream-refusal recovery case. The follow-up continues the existing chain: the failed stream case and its build become ancestors, not rival siblings. The follow-up build must diff a reviewed Rust repair against the previous build's verified tree. The follow-up case may change only the reader digest, artifacts, plan and fixture digests, and an explicit list of reviewed fixture edits, each pinned by before and after digest. Settlement, observation, resource, build-result, single-use and ordering checks are unchanged. Existing recovery kinds keep their behaviour.

## Capabilities

### Modified Capabilities
- `kbd-phase-consistency` governs the signed follow-up recovery and its single-use boundary.

## Impact

The native CLI and its local integration qualification change. Historical grants, failed receipts and unaffected inputs keep their original identities. A follow-up can itself fail; a further follow-up then needs the same evidence again and a newly qualified CLI, because each follow-up's reader must advance from the previous qualified CLI. That two-level path is not exercised here. Fixture support modules beside the reader hold scenario assertions, and the directory rule does not cover them. The runtime therefore refuses a follow-up patch that removes or rewrites any line containing `assert` or `throw `. That is a line rule, not a proof that the verdict is unchanged. It does not catch a loosened continuation line of a multi-line assertion, a removed check that is not named assert (such as an artifact digest check), an added line that skips or swallows a check (a dead branch, early return or catch), or a changed value an assertion compares against. The signed fixture review remains the gate for those. A disposable phase pass cannot establish the repaired product outcome.
