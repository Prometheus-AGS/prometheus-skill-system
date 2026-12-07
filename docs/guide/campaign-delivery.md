# Deliver an approved campaign to local Maildirs

Use `shared/scripts/kbd-campaign-deliver.mjs` when the authorized outcome is delivery to local recipient mailboxes. Drafting a message, approving a send, delivering it and measuring conversions are separate outcomes. A delivery receipt proves that the connector deposited the exact message in the named audience’s Maildirs. A conversion claim needs its own metric, data source and observation window.

The operator provisions a delivery root with a private `.kbd-delivery/` directory for state and a read-only, operator-owned OpenSSH allowed-signers file at `.kbd-campaign-allowed-signers` in the delivery root. Use the enrolled principals permitted to send to this destination and the namespace `prometheus-kbd-scope-amendment`. Each local mailbox ID has a Maildir under this root with real `tmp/`, `new/` and `cur/` directories. Give the delivery identity write access and keep the operator signing key separate. A deployment in which the drafting agent can write directly to mailboxes or change the signer policy has a bypass. The connector controls only its own sends.

1. Prepare the complete RFC 5322 message bytes, including headers. Put one local mailbox ID per line in an audience file. The sender identifies the project, phase, campaign ID, named audience, delivery root, currency and accounting cost per recipient. These identify the authorized effect. The local connector records spend in minor currency units at the signed rate. It does not charge an account.
2. Use the template command to produce the proposed decision. The owner reviews the audience and message, verifies their digests against the proposal and sets a maximum spend. An independently enrolled operator signs the exact resulting bytes with the existing KBD SSH signer policy.
3. Send with the signed decision. The connector verifies the signature, destination, content digest, exact recipient set, audience name, unit cost and spend limit before delivery. It prints a receipt after depositing the message for every approved recipient. Repeating the same completed campaign returns the same receipt. An uncertain partial delivery or interrupted lock requires reconciliation from delivery evidence before a retry.

From the source checkout these commands use the same arguments for preparation and delivery. Run the signing command under the owner identity. Supply absolute paths for the provisioned delivery root, the local project and the private key.

```bash
campaign=(--project "$project" --phase launch --campaign launch-review
  --delivery-root "$mailboxes" --audience editorial --recipients audience.txt
  --message edition.eml --currency USD --unit-cost-minor 0)
node shared/scripts/kbd-campaign-deliver.mjs template "${campaign[@]}" \
  --authorizer "$principal" --max-spend-minor 0 > approval.json
ssh-keygen -Y sign -f "$owner_key" -n prometheus-kbd-scope-amendment approval.json
node shared/scripts/kbd-campaign-deliver.mjs send "${campaign[@]}" \
  --authorization approval.json --signature approval.json.sig
```

For content, a draft task can end with an editorial decision on that version. Publication requires a separately approved destination and a publication receipt. For business work, a reviewed recommendation can finish the analysis while contracting or spending remains owner-controlled. An unresolved reviewer or release choice returns `STOP AWAITING_OWNER`. Use a domain connector that checks authority at the point of effect before claiming an external publication, payment or purchase.
