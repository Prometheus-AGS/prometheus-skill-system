---
name: rust-behavioral-porting
description: Use when porting a command, service or protocol to Rust and comparing behavior against a pinned reference. Preserve effects, refusal reasons and uncertainty. Skip routine Rust style changes.
license: MIT
compatibility: Node.js 22.20+ for the offline comparator. The optional Freefall observer requires a compatible isolated Rust workspace with its existing locked dependencies.
metadata:
  author: Prometheus AGS
  version: "1.0.0"
  category: rust
  tags: "rust, migration, parity, vlbv, bdd"
---

# Behavioral porting to Rust

## When to use

Use PRS-P01 when the port must preserve what a user can do, what must be refused and how a caller learns the outcome. Start with the installed Rust workspace guidance. For a simple refactor, use that guidance directly.

## Instructions

1. Name the original public operation, actor, intended outcome and observable evidence. Freeze the source revision, license, configuration, target, input bytes, expected outputs and prior releasable version. Inspect known defects. An existing failure cannot become a success criterion.
2. Inventory each behavior using the [comparison contract](references/contract.md). Resolve any disputed rule before adopting it. Give every supported scenario a positive path, an independent observation and a control that the checker must reject. Separate platform claims.
3. Reuse the candidate's real parser, policy and session path. Keep the original runtime in an isolated reference checkout. The candidate and its recording adapter must work with the legacy runtime absent. Perform no live input during comparison. Observers only read data.
4. Use the approved OpenSpec and VLBV/BDD contract. During B0–B3 inspect source and saved diagnostics only. Finish production before authoring BDD steps. At B4 invoke the adopted packet once, serializing Cargo. B5 requires an authorized repair and only reruns affected entries and controls.
5. Report the original reference, candidate identity, fixture digest, actual scope, expected and observed results, differences, deferred paths and rollback identity. Keep receipts under the authorized evidence directory. Preserve uncertainty and invalidate stale permissions on rollback. Release requires separate approval.

## Available scripts

Run [compare.mjs](scripts/compare.mjs) relative to this installed skill. Node built-ins are sufficient. The CLI reads local JSON, checks the frozen inputs and writes JSON to stdout. It never runs a candidate, contacts an external service or sends an action. Keep input packets and raw observations private.

For any port, supply an independently approved SHA-256 over the exact effect contract bytes. The contract contains the expected status and a separate observation made by the fixture owner.

```sh
node scripts/compare.mjs trace "$contract" "$approved_sha256" "$status" "$recorder"
```

For the pinned Freefall corpus, use [the observer instructions](references/contract.md#freefall-observer) and [frozen inventory](assets/freefall.json). The inventory, parser and gate comparison, and each observed effect are separate evidence scopes.

## Examples

A stop before dispatch should leave an unchanged target. A lost receipt after dispatch can leave a stopped task with an uncertain effect. Preserve that distinction in the contract and record it independently at the adapter. A second post after reconnect fails even if the final task status looks correct.

The original Freefall find case recorded 30 unsuccessful attempts with zero actions. Keep these as evidence of a legacy defect. For a supported browser find operation, require a fresh observation of the open find bar. For a supported scroll, require one ordered scroll and one observed offset change. An earlier preview alone does not establish either outcome.
