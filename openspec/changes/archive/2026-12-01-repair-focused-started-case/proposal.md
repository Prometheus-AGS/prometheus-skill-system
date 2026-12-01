## Why

An operator recovering a settled, failed focused case needs to run the corrected case under the same signed contract. GRAPH-06 consumed its start and settled before checkpoint resume, with unchanged binaries and no dependent control.

## What Changes

Admit a signed repair of the exact started case after verifying its archived failure and private worker cleanup. Carry forward the exact build result and execute the existing case and dependent control once.

## Capabilities

### Modified Capabilities

- `kbd-phase-consistency`: Recover a started focused case from signed, settled evidence.

## Impact

KBD recovery admission and its local qualification. UAR ledger membership and the GRAPH-06 oracle stay fixed.
