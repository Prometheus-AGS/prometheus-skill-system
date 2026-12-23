---
name: rust-context-builder
description: Use when a Rust change crosses crates, features, targets or a public API and the agent needs bounded source evidence. Do NOT use for isolated syntax help or compiler execution.
license: MIT
compatibility: Node.js 22.20+ with a local, approved Cargo source tree
metadata:
  version: "1.0.0"
  category: rust
  tags: "rust, cargo, context, ownership"
---

# Build a bounded Rust context

Start with `prometheus-rust-workspace`. Observe the adopted OpenSpec requirements and VLBV execution boundaries. During skill implementation use static reading only. Invoke this helper as an installed read-only tool or via its adopted B4/B5 packet. It never runs Cargo, Git, a compiler or a network client.

## Instructions

1. Identify the actor, intended result and source requirement. Pin the revision, target, toolchain and selected features from the operator's manifest. Choose only relevant source files, caller paths, manifests and lockfile. Use an immutable checkout. Omit private, ignored, generated and credential-bearing files. The operator controls the working directory and explicit file list. Never interpolate a model request into the command.
2. Run [context.mjs](scripts/context.mjs) from that approved workspace. Supply a single JSON request on standard input. Use portable forward-slash relative paths and public identifiers. The helper hashes the exact bytes of each input. It rejects symlinks, multiply linked files, traversal, unapproved file types and excessive input. It emits relative positions, declared metadata and hashes, with no raw excerpts.
3. At each cited location, read the actual declaration or use. Trace the entry point to its consumers, borrowed and owned values, suspension or thread boundaries, error conversion, teardown and externally visible outcome. Record the paths and spans of affected behavior scenarios. Resolve inherited workspace fields against the root manifest. Treat dependency and feature hints as provisional. Strings, comments, macros and target conditions can produce misleading lexical hits.
4. Rebuild using the previous `digest` as `expectedDigest` before reusing evidence. A different revision, source, feature set, target, toolchain or selection invalidates the record. Preserve both attempts. A missing caller or unresolved safety condition blocks the affected conclusion. Log omissions and obtain current, approved inputs before proceeding. Defer new compiler or metadata commands to the authorized boundary.

## Example

With `SKILL_DIR` set to this installed skill's absolute path, start in the Freefall `clients` workspace at the pinned baseline. Replace the example revision and toolchain when the candidate changes.

```sh
node "$SKILL_DIR/scripts/context.mjs" Cargo.toml Cargo.lock brain/service/Cargo.toml \
  brain/service/src/main.rs brain/service/src/engine.rs <<'JSON'
{"workspace":"freefall","revision":"41463c8ad313dbab16a67a908c85ea237ed64d85","target":"x86_64-unknown-linux-gnu","toolchain":"1.100.1","features":[],"requirement":"PRS-T01","symbols":["stop","Pending","Brain"]}
JSON
```

Follow `Brain::stop` back to the tool invocation and forward through task readback. The Rust service owns a thread and a WebSocket loop. Inspect its actual cancellation semantics before applying guidance from the asynchronous SDK client.

See [the versioned output contract](references/context.schema.json). A successful invocation returns one record on stdout. Check `omissions` before using it. The digest is SHA-256 of the compact UTF-8 JSON in emitted field order excluding the digest itself. It detects drift but cannot authenticate a caller-supplied revision. Bind revision and digest to the independent phase manifest.

The limits are 48 files, 1 MiB each, 4 MiB total, 16 symbols and 64 matches per file. A symbol overflow is listed as an omission. Any failed request exits 2 with a redacted error on stderr. Use `rust-diagnostic-reasoning` for decisions about conflicts.
