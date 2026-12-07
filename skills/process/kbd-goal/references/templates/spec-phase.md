# Specification Phase Template

The Specification phase turns a selected idea into a spec precise enough to
drive the Creation loop's stopping condition. A spec-writer drafts `SPEC.md`;
`kbd-spec-reviewer` stress-tests it adversarially; the writer may revise on CONTINUE.
Reviewer PASS opens the approval gate. The existing review limits can also end the session.

## Why This Phase Matters

The loop's stopping condition IS the spec's acceptance criteria. A vague spec
produces a vague evaluator check, which produces a self-certifying builder.
The reviewer's job is to make the spec airtight before a single line of code
is written.

## Loop Flow

```
IDEAS.md (selected idea)
    │
    ▼
[1] Spec-writer (main builder context)
    - Reads IDEAS.md → Selected candidate
    - Reads goal.json for stack and constraints
    - Drafts SPEC.md with:
        • User stories (As a / I want / So that)
        • Exact CLI/API signatures (not "a CLI" — the actual flags and formats)
        • I/O formats (exact schema or examples)
        • Acceptance criteria per story (machine-checkable)
        • Explicit non-goals
    │
    ▼
[2] kbd-spec-reviewer (independent reviewer)
    - Reads SPEC.md
    - Tests each acceptance criterion: is it machine-verifiable?
    - Returns {verdict: PASS|FAIL, gaps[], verdict_reason}
    │
    ▼
[3] Convergence check
    - reviewer verdict == PASS → write final SPEC.md → human gate
    - Submit the turn ID, review result and stable unresolved gap IDs to kbd-goal-check.
    - CONTINUE permits revision. STOP ends the session with the named owner decision.
    │
    ▼ (on reviewer approval)
[4] Human gate
    - SPEC.md surfaced to user
    - User approves or requests changes
    - On approval: phase marked complete; Creation phase begins
      (the approved criteria inform the adopted creation-phase contract)
```

## Stopping Condition

`kbd-spec-reviewer returns PASS on SPEC.md`

At `max_turns_per_phase` (default 50), record STOP BUDGET with the owner’s choice to extend or end review. After three consecutive reviews with the same unresolved gap, record STOP AWAITING_OWNER. Name the gap and ask the owner to resolve it or end specification.

## Spec-Writer Instructions

The spec-writer (main builder context) should produce a `SPEC.md` with:

### Required Sections

**User Stories**
```markdown
| # | As a... | I want to... | So that... |
|---|---------|-------------|------------|
| US-01 | developer | run `standup` with no args | I get yesterday's commits grouped by day |
```

**CLI / API Contract**
```markdown
## CLI Contract

\`\`\`
standup [--since <YYYY-MM-DD>] [--repo <path>] [--format slack|markdown|json]
\`\`\`

Defaults: `--since` = yesterday, `--repo` = current directory, `--format` = markdown
```

**Acceptance Criteria**
```markdown
| ID   | Story | Criterion | Verifiable by |
|------|-------|-----------|---------------|
| AC-01 | US-01 | Output groups commits by calendar day (UTC) | test/verify-grouping.sh |
| AC-02 | US-01 | Each day has max 5 bullets; overflow truncated with count | test/verify-truncation.sh |
| AC-03 | US-02 | Exit code 0 on success, 1 on invalid flag, 2 on missing repo | test/exit-codes.sh |
```

**Non-Goals**
```markdown
## Non-Goals

- Does NOT send to Slack automatically
- Does NOT parse linked issue tracker tickets
- Does NOT support multiple repos in one run
```

## Reviewer Invocation

After the spec-writer writes `SPEC.md`, invoke `kbd-spec-reviewer`:

```
Invoke kbd-spec-reviewer with:
- SPEC.md path: .kbd-orchestrator/goals/<slug>/SPEC.md
```

Read the JSON response:
- `verdict == PASS`: proceed to human gate
- `verdict == FAIL`: report the gaps to the checker with stable IDs and the completed turn ID. Only CONTINUE authorizes revision.

## Platform Notes

This phase is always KBD-owned. The reviewer runs as a KBD subagent on all
5 platforms. The `SPEC.md` acceptance criteria table becomes the stopping
condition input for adoption of the Creation phase contract. The portable checker reads its canonical readiness.
