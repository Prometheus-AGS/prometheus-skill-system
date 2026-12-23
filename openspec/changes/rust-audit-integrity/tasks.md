## 1. Implementation

- [x] 1.1 Change `tools/prometheus-rust-auditor/src/phases/`, the CLI and its skill together.
- [x] 1.2 Document supported scope, failure handling and rollback.

## 2. VLBV acceptance

- [ ] 2.1 **SK-08** Given existing source, lockfiles and CI workflow, when invoking the installed aggregate audit, then preserve tracked bytes and create no workflow. An absent workflow must also stay absent. Demonstrate explicit CI generation separately in a disposable target.
- [ ] 2.2 **Given** a complete clean run, a policy finding and a missing required analyzer, **when** evaluating results, **then** return 0, 1 and 2 respectively. Retain findings and exit 2 on mixed incomplete coverage. A requested stub cannot be clean.
- [ ] 2.3 **Negative control** Given a child process failure, malformed record or zero exit with an omitted required phase, when the audit is consumed, then identify incomplete coverage. Attach exit status, coverage report, source diff and relevant redacted output for each case.
- [ ] 2.4 Retain evidence and independent review before closure.
