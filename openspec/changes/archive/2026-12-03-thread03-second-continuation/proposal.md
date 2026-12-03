# One more settled two-command recovery

## Why
THREAD-03 stopped before its control because the verifier's own reads could update the durable record it was measuring. The installed Skill System can admit a first correction but refuses a second one, even when the direct failed receipt and cleaned-up fixture are available.

## What changes
- Preserve the locally qualified first continuation when promoting it to main.
- Accept one further operator-signed correction of the exact first continuation's settled case.
- Keep the original case, control, frozen membership, and immutable candidate facts pinned.

## Capabilities
### Modified Capabilities
- `kbd-phase-consistency` defines a bounded second continuation of two-command validation.

## Impact
The native KBD recovery validator, replay, and focused integration qualification change. UAR ledger membership and the published RC.7 candidate stay fixed.
