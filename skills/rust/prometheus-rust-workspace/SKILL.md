---
name: prometheus-rust-workspace
description: Route Rust and Cargo work to the minimum relevant installed skills and enforce phase-gated, serialized Cargo verification. Use when working with .rs files, Cargo.toml, Cargo.lock, compiler or Clippy diagnostics, Rust architecture, async Rust, unsafe Rust, Rust MCP servers, or Rust reviews. Do NOT use for non-Rust code or tasks that do not touch a Cargo workspace.
license: MIT
metadata:
  tags: "rust, cargo, routing, verification"
  version: "1.1.0"
---

# Prometheus Rust Workspace

Use installed Rust skills proactively for static analysis, design, implementation,
and review. Skill activation does not imply immediate command execution. Repository
dependency pins, architecture rules, and acceptance-test requirements remain
authoritative.

## Start every Rust task

1. Identify the actor, required outcome and applicable OpenSpec behavior. Read
   the nearest project rules, manifests, lockfile and relevant crate boundaries.
   Flag conflicts that affect safety, authority or observable behavior.
2. Resolve names against the **installed** inventory. An available `rust-router`
   may suggest specialists. Load the smallest set for this task. Use
   `rust-best-practices` for general work, `rust-async-patterns` for Tokio
   lifecycles or `rust-mcp-server-generator` for MCP transport. A simple Rust
   service edit needs only general guidance unless the behavior warrants more.
3. For missing or specialized capabilities, use the
   [local routing table](references/skill-routing.md). Keep references relative
   to the installed skill root. Do not infer sibling paths, install tools or
   fetch replacements. Report a broken bundled reference with its name and
   path. Block the affected claim if required evidence cannot be obtained.
4. Bind conclusions to revision, toolchain, target, features, affected signatures
   and the installed generation. If one changes, mark dependent records stale
   and rebuild context from current sources before relying on it. List unresolved
   assumptions and omitted inputs. Keep private data local.

## Command execution rule

Complete all production work for the adopted phase before authoring executable
BDD steps. During implementation use code inspection, existing editor diagnostics
and static reasoning. A request for an early Clippy run belongs in the packet
proposal. It does not grant execution authority.
Do not run unit tests or filtered function tests as completion evidence. Do not start
background Cargo commands, watchers, repeated check loops, or concurrent commands
against the same workspace or target directory.

In a KBD-managed project, or wherever VLBV is enabled, load the `vlbv` skill
before any verification step unless the operator names another method. Before
the first Cargo command, read
[phase-gated verification](references/phase-gated-verification.md). Choose the
smallest set of boundary-packet entries that exercises the completed production
path. Under VLBV, Cargo build/check/lint/test commands run only as packet entries at
the value-phase boundary (B4) or an authorized repair (B5) — there is no
change-level gate and no intermediate compiler check; rust-analyzer diagnostics are
static reading and stay available.

When routing to a testing, review, performance, safety, or verification skill,
collect its recommended checks as candidate packet entries; none runs before B4.

## Finish accurately

Reject early or stale receipts as acceptance evidence. Preserve their history.
Report the commands actually run, their results, checks intentionally deferred, and
whether a broader workspace gate remains recommended. Never report a deferred check
as passed.
