# Ideation Phase Template

The Ideation phase converges on 3 validated ideas before proceeding to
Specification. A discovery agent generates candidates; `kbd-idea-critic`
scores them adversarially; each completed round supplies the candidate observations to the portable checker.
Three qualifying candidates open the selection gate. The existing turn and
no-progress limits can end the session earlier.

## Loop Flow

```
goal.json (description + context)
    │
    ▼
[1] Discovery agent
    - Reads goal.json for description and any user-supplied inputs
      (notes, annoyances, existing repos referenced in goal description)
    - Proposes 3–5 candidate ideas in structured format
    - Writes candidates to IDEAS.md (draft section)
    │
    ▼
[2] kbd-idea-critic (independent critic)
    - Scores each candidate on 4 rubric dimensions (0–10 each):
        feasibility, pain_addressed, stack_fit, buildability
    - Aggregate = mean of 4 dimensions
    - Returns JSON: {candidates[], survivors[], loop_verdict, loop_reason}
    - Survivors = candidates with aggregate ≥ 7.0
    │
    ▼
[3] Convergence check
    - Run kbd-goal-check with the completed turn ID and qualifying candidate IDs.
    - CONTINUE → run only the authorized discovery action.
    - STOP → name the owner decision and end this session.
    - Three qualifying candidates → surface IDEAS.md for selection.
    │
    ▼
[4] Human gate
    - IDEAS.md surfaced to user
    - User selects preferred candidate
    - Selection recorded in IDEAS.md → Selected section
    - Phase marked complete; Specification phase begins
```

## Stopping Condition

`≥3 candidates with aggregate ≥7.0 written to IDEAS.md`

At `max_turns_per_phase` (default 50), record STOP BUDGET and ask the owner to extend or end ideation. After `max_no_progress_turns` (default three) consecutive turns without a new survivor, record STOP AWAITING_OWNER and ask the owner to redirect or end discovery. Submit the original turn ID on replay.

## Discovery Agent Instructions

The discovery agent (main builder context, not a separate subagent) should:

1. Read `goal.json` for description, tool, and any user-supplied context.
2. Generate candidates that are:
   - Concrete and buildable (not vague directions)
   - Scoped to the project's existing stack where possible
   - Distinct from each other (no variations of the same idea)
3. Format each candidate as:
   ```markdown
   ### Candidate: <Title>
   **What it does:** One sentence.
   **Why it solves pain:** One sentence.
   **Stack:** Technologies used.
   **Rough implementation:** 2–3 steps.
   ```
4. Append to `IDEAS.md` under `## Draft Candidates — Round N`.

## Critic Agent Invocation

After the discovery agent writes candidates, invoke `kbd-idea-critic`:

```
Invoke kbd-idea-critic with:
- goal.json path: .kbd-orchestrator/goals/<slug>/goal.json
- IDEAS.md path: .kbd-orchestrator/goals/<slug>/IDEAS.md
```

Read the JSON response. Update `IDEAS.md`:
- Add scored table row for each candidate
- Update survivor count
- When the critic identifies three qualifying candidates, write the `## Survivors` section. Submit the stable candidate IDs and completed turn ID to the checker. The critic’s convergence signal is input to the check.

## IDEAS.md Format

```markdown
# Ideas — <goal description>

## Scored Candidates

| Candidate | Feasibility | Pain | Stack Fit | Buildability | Aggregate | Verdict |
|-----------|------------|------|-----------|--------------|-----------|---------|
| ...       | 9          | 8    | 9         | 10           | 9.0       | PASS    |

## Survivors (≥7.0 aggregate)

1. **<Title>** (aggregate) — one-sentence description
2. ...
3. ...

## Selected (human gate)

> To proceed: select one candidate. Write "Selected: <Title>" in this section.
```

## Platform Notes

This phase is always KBD-owned — it does not delegate to platform-native
`/goal` commands. The discovery + critic pattern runs identically on all 5
platforms: the agents are invoked as KBD subagents, not as platform primitives.
