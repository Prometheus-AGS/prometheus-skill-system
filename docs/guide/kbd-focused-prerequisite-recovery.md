# Recover a focused prerequisite after a setup failure

Use this procedure when position zero of a focused grant failed during setup, before any physical work started. Preserve the original attempt, signed gate receipt, and unexercised case and control. A recovery authorizes a second attempt with its own identity. It does not complete the owner task or a parent obligation.

1. Use the qualified native binary to inspect the original grant, gate and current binding. Confirm the original runner settled, the failure occurred in the prerequisite, and neither case nor control started.
2. Have an independently trusted verifier authenticate the retained trace, its provenance, the pinned controller bytes and the ordering of **every** physical launch route. The verifier must be able to explain why the authenticated failure point precedes each route. If the trace could have been substituted, a route is unknown, or settlement is unresolved, stop. Empty output directories and an exit code cannot establish zero starts.
3. Preserve the original signed packet and evidence. Stage the reviewed correction at the pinned input path and rehash the corrected packet. Keep the prepared root, owner, bound scope, command references, argv, working directories, executable pins and environment. Link every changed input to reviewed before/after digests.
4. Sign the canonical verifier statement under the verifier namespace. Bind its exact bytes and signature into the operator's recovery manifest, then obtain the operator's detached signature. Each signer uses their own key. Serialize each payload as RFC 8785 canonical JSON. Sign a file containing those bytes followed by one LF. Use the canonical bytes alone for the embedded manifestRaw string and its SHA-256.

Submit the signed correction from the same active phase and owner:

```sh
"$QUALIFIED_PROMETHEUS" kbd --path "$PROJECT" validation recover-focus \
  --authorization "$RECOVERY_MANIFEST" --signature "$OPERATOR_SIGNATURE"
```

Admission and dispatch are separate operations. Save the returned grant digest. When the owner is ready to execute, put the same qualified executable first on the item runner's PATH and supply the returned digest:

```sh
node "$PACK/shared/scripts/kbd-item-run.mjs" run \
  --project "$PROJECT" --phase "$PHASE" --item "$SCENARIO" --grant "$RECOVERY_DIGEST"
```

A repeated admission cannot create a second recovery. If a response is lost, use `validation inspect` and the signed journal to recover its identity and position. A failed successor prerequisite consumes its position. Record the class of failure and the unexercised downstream work.

## Signed manifest fields

The operator signs `kbd.focused-recovery/v1` under `prometheus-kbd-scope-amendment`. Include `originalGrantSha256`, `failedGateId`, `failedPosition: 0`, the current `bindingRevision`, and `correctedGrant`. Copy the original grant into `correctedGrant`, supply a fresh nonce and change only the declared input digests. Include the verifier's canonical statement and armored signature in `attestation.manifestRaw` and `attestation.signature`. Set `attestationSha256` to the SHA-256 of the exact statement bytes.

The verifier signs `kbd.focused-recovery-attestation/v1` under `prometheus-kbd-focused-recovery-attestation`. Provision its public principal in `kbd-recovery-allowed-verifiers` beside the operator's allowed-signers file, outside the project and prepared root. Signatures must come from distinct principals and keys. The verifier statement contains:

- `verifier`, `originalGrantSha256`, `failedGateId`, and `terminalReceiptSha256` (SHA-256 over the canonical native terminal receipt).
- `tracePath`, `traceSha256`, `traceProvenance`, `reviewPath` and `reviewSha256`. Use separate project-relative regular files for the original trace and independent review.
- `controllerPath`, `controllerSha256`, `controllerInput` and `controllerInputSha256`. Identify the controller relative to the prepared root and its original grant input anchor.
- `failurePoint`, the distinct `launchRoutes` examined, `allRoutesAfterFailure: true`, `physicalStarts: 0` and `runnerSettled: true`. The review explains how those findings were established.
- `corrections` keyed by original prepared input path, each with `beforeSha256` and `afterSha256`. Retain historical bytes separately. The new bytes must already be present at the original execution coordinates when admission checks them.
