# KBD receipt admission: Lean 4 proof boundary

The same Rust module used by the native runtime is the input to Charon and Aeneas. Lean checks the extracted current-attempt identity gate and the aggregate closing predicate for all Boolean inputs, plus a reference model for one-item progress, replay, and pending evidence. Toolchain: Aeneas release nightly-2026.12.01-b434e6e and bundled Charon (Rust nightly-2026-11-25), and Lean 4.36.0; use the Mathlib and transitive revisions in that release's Lake manifest. The kernel is opt-in for maintainers to verify, not a Lean dependency for CLI builds or installation. No hosted model.

With those tools installed in an isolated workspace and the pinned Aeneas backend plus dependencies on LEAN_PATH, run:

    node docs/formal/kbd-receipt/verify.mjs /path/to/aeneas /path/to/lean /new/proof-output

Do not interpret the proof as validating signature verification, extraction tool correctness, file freshness, replay of arbitrary distributed journals, the compiler, or evidence authenticity. The enclosing Rust and canonical signed commands enforce those boundaries. No change to journal schema or per-scenario acceptance authority. Use VLBV against the exact installed candidate and new signed journal to prove that recording A leaves B outstanding, stale evidence and premature closure are refused, and the authorized close succeeds after B passes. Existing phases and their evidence must not be reset.
