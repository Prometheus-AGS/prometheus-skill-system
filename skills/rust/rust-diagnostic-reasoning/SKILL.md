---
name: rust-diagnostic-reasoning
description: Use when ownership, lifetime, trait, non-Send or cancellation diagnostics require a design decision or a repair explanation. Do NOT use to launch compiler probes or approve an implementation.
license: MIT
compatibility: Node.js 22.20+ and a fresh rust-context-builder schema version 1 record
metadata:
  version: "1.0.0"
  category: rust
  tags: "rust, diagnostics, ownership, cancellation"
---

# Explain a Rust design conflict

Read `prometheus-rust-workspace` first. Keep source observations, editor advice and authorized compiler receipts distinct. Run no compiler probe. During implementation of this skill, defer helper execution to the adopted VLBV boundary.

## Instructions

1. Establish the actor and behavior at risk. Group related spans by cause and retain the raw diagnostic in protected local evidence. Never copy secrets, credentials or source text into a decision. Revalidate the `rust-context-builder` digest against the approved local workspace. Reject incomplete or mismatched sources.
2. Identify the owner, the value, its last use, all readers and writers, every point where control can suspend and the cleanup party. Explain the conflict in those terms. Compare viable strategies and state why the chosen one preserves observable behavior. Include allocation, copying, retained lifetime, synchronization, API and cancellation costs where relevant. Keep unsupported cases explicitly unresolved.
3. Invoke [decision.mjs](scripts/decision.mjs) on one JSON object via stdin. Use `context` for the intact current record. Use `symbol`, `owner` and `value` for simple Rust identifiers. Supply `code`, `origin` and `strategy` from the table and rules below. Each record binds a primary source citation and optional `related` array of `{path,line}` positions. Use the same receipt to group multiple diagnostics from a common cause.
4. Review the emitted proposal against source and discard inapplicable alternatives. Store the decision with the actual rationale, accepted OpenSpec requirement and independent behavioral evidence. A strategy label cannot guarantee a safe patch. Invalidate decisions when ownership, authorization, features, caller, target or signatures change.

| Signal | Permitted design choices | Required judgment |
|---|---|---|
| E0382 | borrow, transfer, independent-copy | Which consumer must keep a separate value? |
| E0499 or E0502 | split, snapshot-revalidate | Prove disjointness or revalidate after releasing the borrow. |
| E0515 or E0597 | outer-owner, owned-result | Identify storage that lives through the final use. |
| E0277 | bound-api, adapt-value | Locate the actual missing bound and its downstream callers. |
| NON_SEND | local-owner, snapshot-revalidate | Identify the guard surviving suspension and the task owner. |
| STOP_ACK | reconcile, receipt-lookup | Preserve uncertainty between dispatch and independent observation. |

Use `source-inspection` for a source observation. It requires a uniquely identifiable declaration or explicit location. For `editor` and `compiler-receipt`, set `path` and one-based `line` to a matching context hit. The latter also requires `receipt`, a lowercase SHA-256 from the approved evidence manifest. Keep full diagnostic details and linked columns in the original local receipt. The helper cannot authorize or verify that receipt by itself.

## Worked decision

With `CONTEXT_FILE` pointing to the approved context JSON for `Brain::stop`, and `SKILL_DIR` pointing to this installed skill, run the following in the authorized packet.

```sh
node --input-type=module -e '
  import { readFileSync } from "node:fs";
  const context = JSON.parse(readFileSync(process.argv[1], "utf8"));
  console.log(JSON.stringify({ context, code:"STOP_ACK", origin:"source-inspection",
    symbol:"stop", owner:"Brain", value:"job", strategy:"reconcile" }));
' "$CONTEXT_FILE" | node "$SKILL_DIR/scripts/decision.mjs"
```

The operator wants to stop an outstanding action without repeating it. Approval permits one action. If revocation wins the final post barrier, the adapter must report zero posts. If the action was dispatched but the acknowledgement was lost, the effect remains uncertain. Stop invalidates old authority. Reconnect must never replay the action. A receipt still needs independent observation before the operator can rely on success.

The selected strategy requires fresh observation and explicit resolution. A durable independent receipt could narrow the uncertainty, but only if its identifier and authority bind this exact job. Preserve this tradeoff when handing off the decision. A copied frame or blanket lock alone cannot rule out a late callback. Check job identity, frame revision and grant generation immediately at dispatch.

See [the versioned output contract](references/decision.schema.json). Success emits one JSON line. A strategy outside the selected policy exits 1. Invalid, ambiguous or unbound input exits 2. Keep unresolved cases open until the agreed boundary provides evidence.
