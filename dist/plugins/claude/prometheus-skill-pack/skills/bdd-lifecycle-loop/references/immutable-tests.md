# Protected BDD tests at certification time

BDD tests remain the independent statement of intended behavior. Agents may
use Bash, Python, Edit, and Write freely while developing, including when an
intentional test change is part of the task. No hook parses or blocks a tool
call.

Final local certification compares two committed Git revisions:

```bash
node scripts/verify-protected-tests.mjs --base <certified-base> --candidate <candidate>
```

The verifier detects content changes, deletion, renames, and mode changes in:

- `tests/steps/*.steps.ts`
- `tests/support/*.ts`
- non-draft `tests/features/*.feature`

Adopt custom feature and step files in each scenario's `oracle.paths`.
Final certification also reads those paths, and conventional feature and step
paths named by native admission, from digest-checked snapshots in both Git
revisions. Include `--phase PHASE` on certification and approval-template
commands for a KBD phase, including phases whose snapshots live only in the
canonical binding. Supply the last certified base and the actual candidate
commit. The default signer list comes from the certified base. A separate
certification operator can supply a trusted `--allowed-signers` file.

New scenarios under `tests/features/drafts/` remain unprotected candidates.
The check is method-independent: the Git result is the same whether Bash,
Python, Edit, Write, an IDE, or a formatter produced it.

## Intentional protected changes

Generate a canonical manifest template:

```bash
node scripts/verify-protected-tests.mjs \
  --base <certified-base> --candidate <candidate> \
  --template --approver <allowed-identity> \
  --reason "Why this test change is intentional" > approval.json
```

Sign the exact bytes under the dedicated namespace:

```bash
ssh-keygen -Y sign -f <private-key> \
  -n prometheus-test-change approval.json
```

Then certify with the checked-in trust policy:

```bash
node scripts/verify-protected-tests.mjs \
  --base <certified-base> --candidate <candidate> \
  --approval approval.json --signature approval.json.sig
```

The manifest binds the base and candidate commits, status, old/new paths,
modes, SHA-256 content hashes, reason, approver, and timestamp. Environment
variables and hosted PR labels cannot bypass the check.
