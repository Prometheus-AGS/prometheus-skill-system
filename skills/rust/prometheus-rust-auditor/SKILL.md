---
name: prometheus-rust-auditor
description: Inspect a local Rust workspace for Clippy, formatting, dependency and inventory evidence. Use to interpret missing audit coverage, review findings or preview an explicitly requested CI workflow. Defer executable checks to the adopted verification boundary.
license: MIT
metadata:
  version: '1.1.0'
  author: travis-james
  category: rust
  tags: "rust, auditor, clippy, quality, invariants, ci, workspace, cargo"
argument-hint: "[--config path] [--format text|json|sarif] [--verbose] <phase>"
---

# Prometheus Rust auditor

Start with `prometheus-rust-workspace` and the active VLBV contract. Read manifests
and existing receipts during implementation. Plan only the relevant checks. Run
approved packet entries locally once at B4, or the affected checks after an
authorized bounded repair at B5. Keep one Cargo build active at a time. Do not
install additional tools, invoke providers or change project policy as part of
an inspection. Never infer behavioral acceptance from a successful audit.

## Choose the requested scope

Global options precede the command. These are candidate entries for an authorized
local packet in a trusted, isolated workspace. Cargo build scripts and plugins
can execute code. Respect sandbox permissions and keep prior builds intact.

```bash
prometheus-rust-auditor --format json inventory
prometheus-rust-auditor --verbose --format text format
prometheus-rust-auditor --format sarif enforce
prometheus-rust-auditor --config ./prometheus-auditor.toml --format json audit
```

| Command | Requested work |
|---|---|
| `inventory` | Frozen Cargo metadata without dependencies. Verbose mode lists workspace members and assigned partitions on stderr. |
| `format` | Formatting differences from rustfmt in check mode. |
| `enforce` | Workspace Clippy with frozen dependencies and Cargo's JSON stream. Findings use the project's active lint settings. |
| `deps` | Both cargo-deny and cargo-audit, using local databases. Missing tools, lockfile, invalid reports and unavailable inputs block coverage. |
| `partition` | Pending architectural analysis. Returns 2 even with no configured partitions. |
| `autonomous` | Pending model-assisted review. Returns 2 without invoking a model. |
| `audit` | Sequential enforce, format, both dependency checks, inventory and partition. Always incomplete until partition analysis ships. Excludes autonomous review and CI. |

Optional `prometheus-auditor.toml` uses the invoking directory as the reference
for workspace paths. An explicitly supplied missing configuration now exits 2 instead of selecting defaults. Set `[workspace]` and `path = "."` to inspect the current
workspace. Partition definitions categorize inventory. A configured invariant
or lint preference alone provides no proof it ran. Record tool versions,
database dates and workspace identity separately. Missing advisory freshness
evidence cannot support a claim about current advisories.

## Migrate callers

- **0** means all requested checks completed without a reportable violation.
  Informational observations are permitted.
- **1** means coverage completed with policy findings.
- **2** means required coverage was incomplete or a command, configuration or
  reporting error occurred. Preserve available findings, including those from
  earlier phases. Missing or invalid output also blocks the claim.

Text includes requested and completed checks plus unavailability reasons.
Read JSON stdout as **one document** per invocation. It retains `phase` and
`findings` and adds `exit_code`, `coverage.requested`, `coverage.completed` and
`coverage.unavailable` (a name-to-reason map). The aggregate previously printed
multiple documents. For SARIF 2.1 use `runs[0].properties.coverage`,
`runs[0].invocations[0]` and `runs[0].results`. Incomplete execution reports
`executionSuccessful = false`. Diagnostic output may be sensitive. Redact
before sharing.

Compare the **adopted** checks with reported coverage and require a matching
revision and tool identity. Reject missing, inconsistent or duplicate receipts,
including a zero exit with an omitted required check. Do not narrow an adopted
audit to obtain a successful exit. Keep failed and repaired evidence separate.

## Separate workflow generation

The aggregate never writes a workflow. `ci` now previews the proposed YAML by
default. For a separate, explicitly authorized generation task in a disposable
target, review `prometheus-rust-auditor ci --preview` first. Only
`prometheus-rust-auditor ci --write` creates `.github/workflows/rust-audit.yml`.
Existing files are preserved and conflicts return 2. The generated template
requires manual dispatch. Do not run hosted validation for this repository.

## Design references

[Architectural invariants](references/INVARIANTS.md) and [review prompts](references/AI_AUDIT_PROMPT.md)
describe future coverage. Keep it recorded as unavailable until implemented.
