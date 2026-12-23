## Context

Change `tools/prometheus-rust-auditor/src/phases/`, the CLI and its skill together. Remove CI generation from aggregate inspection. Keep workflow creation behind explicit preview and write intent, preserving existing files on conflict. Enumerate requested, completed and unavailable coverage, including the pending partition and autonomous implementations. Document migration for JSON, SARIF, text and existing callers. Covers PRS-A01 and PRS-E01.

## Decisions

Separate aggregate inspection from CI creation. Incomplete coverage takes precedence for exit status while preserving every known finding.

## Risks and rollback

- SK-08 — A skipped analyzer could appear clean

Invalidate dependent receipts on drift. Do not resume old grants. Restore the prior generation only after reconciling any outstanding effects.

## Evidence

- [ ] **SK-08** Given existing source, lockfiles and CI workflow, when invoking the installed aggregate audit, then preserve tracked bytes and create no workflow. An absent workflow must also stay absent. Demonstrate explicit CI generation separately in a disposable target.
- [ ] **Given** a complete clean run, a policy finding and a missing required analyzer, **when** evaluating results, **then** return 0, 1 and 2 respectively. Retain findings and exit 2 on mixed incomplete coverage. A requested stub cannot be clean.
- [ ] **Negative control** Given a child process failure, malformed record or zero exit with an omitted required phase, when the audit is consumed, then identify incomplete coverage. Attach exit status, coverage report, source diff and relevant redacted output for each case.
