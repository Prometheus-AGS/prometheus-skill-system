---
name: kbd-goal
license: MIT
description: >
  Manage ideation, specification and creation on Claude Code, Codex, OpenCode,
  Kimi and Zed. Use the portable checker before continuing. End a satisfied
  goal or hand a failed, blocked, owner-pending or exhausted session to its owner.
metadata:
  version: '1.0.0'
  author: Prometheus AGS
  category: process
  tags: "process, orchestration, goal, autonomous, loop, multi-platform"
triggers:
  keywords:
    - /kbd-goal
    - goal loop
    - autonomous goal
    - ideation phase
    - specification phase
    - creation loop
    - goal-driven
  semantic: >
    User wants to drive a project or feature from idea to implementation
    autonomously, with KBD managing the iterative loop across phases.
---

# /kbd-goal

## User goals, value, and business rules

Always think in terms of user goals and value—not in tests or assumptions.

Before selecting or planning a unit of work, state the user's intended outcome
and why it matters. Anchor intended behavior in exact representative examples
and observed evidence; distinguish confirmed requirements from assumptions.
Before proposing a solution, query, or test, record plain-language, verifiable
business rules in the existing accepted specification or behavior contract:
condition, expected outcome, supporting evidence, exceptions, and unresolved
assumptions. Do not invent a separate workflow or treat assumptions as rules.
Trace scoped end-of-phase BDD scenarios to those rules. Test outcomes verify
user value; they do not define it. Preserve established build, release, phase-end
BDD/VLBV processes and approval gates unchanged.



Drive a complete goal from statement to implementation using KBD's iterative
loop engine — platform-agnostic, multi-phase, with bias-resistant evaluation.

## Progress Signals (MANDATORY)

Before any other action, emit:

```
Starting kbd-goal — <goal slug>
```

When the goal waypoint is written and the loop is configured, emit:

```
Completed kbd-goal — <goal slug> (phases: <list>)
```

Emit to plain response text — no tool call needed.

## Quick Start

```
/kbd-goal "build a weekly standup generator CLI in Go"
/kbd-goal "add dark mode to the dashboard" --phases spec,creation
/kbd-goal "refactor auth module" --phases creation
```

## Invocation Modes

### 1. Full pipeline (default)
```
/kbd-goal "<description>"
```
Runs all three phases: Ideation → Specification → Creation.
Human gate between each phase.

### 2. Multi-phase, explicit
```
/kbd-goal "<description>" --phases ideation,spec,creation
/kbd-goal "<description>" --phases ideation,spec,creation,deployment
```
Specify which phases to run. `deployment` requires `--deploy-target <env>`.

### 3. Creation only (fastest)
```
/kbd-goal "<description>" --phases creation --stop "<stopping condition>"
```
Skip ideation and specification. An optional `--stop` describes the desired outcome. The portable checker decides when to end from canonical state, including for older goals with a pass-only condition.

### 4. With budget
```
/kbd-goal "<description>" --tokens 200000 --max-turns 30
```
Sets the token ceiling and the per-phase turn limit.

## What Happens at Start

1. **Skill/MCP discovery** — `kbd-goal-discover.sh` prints recommended skills
   and MCP servers for your goal's domain (advisory, non-blocking).
2. **Goal state created** — `.kbd-orchestrator/goals/<slug>/goal.json` written.
3. **Phase registration** — use approved KBD scope and its registered phase ID for canonical readiness. A task failure creates no new phase.
4. **Platform routing** — active tool detected; platform-specific strategy selected.
5. **Loop starts** — first phase begins; completed delivery boundaries govern build and functional operation.

## Platform Detection

The skill reads `$TOOL` env var → `.kbd-orchestrator/current-waypoint.json → tool`
→ defaults to `claude-code`.

| Detected Tool | Strategy |
|---|---|
| `claude-code` | For a native creation goal, end on the checker's PASS or STOP in the transcript. |
| `codex` | Continuation and budget prompts publish the checker output and schedule work only on CONTINUE. |
| `opencode` | The plugin consumes the checker result before deciding whether another turn is due. |
| `kimi` | Keep the successor unqueued until the checker identifies an authorized action. |
| `zed` | Propagate the result through the ACP bridge. Standalone Zed emits another prompt only on CONTINUE. |

## Evaluate before continuing

Use the installed `kbd-goal-check` skill at turn end, before dispatching any successor, and on resume. Print its complete output, including canonical readiness, before ending a turn that a transcript-only evaluator will read. A plain session uses the same procedure. Use a native controller only when it can end on both PASS and STOP without scheduling more work.

A completed ideation or specification turn supplies a stable turn ID and its actual critic or reviewer observations. A read without a turn ID only inspects the existing decision. Preserve independent review and keep scenario execution at B4 and owner-authorized B5.

## Goal State Files

The goal definition and planning files live in `.kbd-orchestrator/goals/<slug>/`. The checker points to the durable session handoff in its `record` field.

| File | Contents |
|---|---|
| `goal.json` | Goal definition, phases, status, tool, budgets |
| `IDEAS.md` | Ideation phase output — scored candidates, survivor table |
| `SPEC.md` | Specification phase output — user stories, CLI/API contract, acceptance criteria |
| `TASKS.md` | Creation phase task checklist (`[ ]`, `[/]`, `[x]`, `[~]`) |
| `STATE.md` | Execution state — completed/total, active task, fail counts, escalations, promotions |

## Ideation Phase

Three candidates scoring at least 7.0 qualify for owner selection. At the per-phase turn ceiling (default 50), return `STOP BUDGET` and ask the owner whether to extend or end ideation. After `max_no_progress_turns` consecutive turns (default three) without a new qualifying candidate, return `STOP AWAITING_OWNER` and ask the owner to redirect discovery or end ideation. [Ideation template](references/templates/ideation-phase.md)

## Specification Phase

Reviewer PASS opens the existing approval gate. Reaching the turn ceiling (default 50) records `STOP BUDGET` with the choice to extend or end specification. Three consecutive review cycles with the same unresolved gap record `STOP AWAITING_OWNER`; name the gap and ask the owner to resolve it or end review. [Specification template](references/templates/spec-phase.md)

## Creation Phase

Implement the full approved increment, then run its authorized boundary packet. Report every adopted scenario as PASS, FAIL, BLOCKED or NOT_EXERCISED on the current candidate. When the owner holds the next authorized action, record STOP with the reason and decision. A B4 mismatch ends the session with `STOP FAIL`, the retained observation, and the owner's choice of bounded B5 repair or closing unmet. [Creation template](references/templates/creation-phase.md)

## Child scope after repeated failure

On the third task failure, retain the unresolved parent failure. Write the existing elicitation checkpoint under `goals/<slug>/elicitations/<id>/` with the task ID, proposed child scope and the owner's choice to approve that scope or leave the task unresolved. Run the checker and end on its STOP. Only the owner's explicit approval authorizes the promotion helper to create a child and mark the parent task promoted.

For the owner's review, `scripts/kbd-goal-promote.sh <goal> <task> --print-authorization --authorizer <principal>` prints the requested scope. After the owner independently signs it, supply `--authorization <file> --signature <sig>` to the helper. A goal flag or failure count cannot sign that approval.

## Stopping conditions

- `PASS` ends a satisfied goal.
- `CONTINUE` permits its named action. For a running job it permits waiting only within the owner's stated deadline.
- `STOP FAIL`, `STOP BLOCKED`, `STOP AWAITING_OWNER` and `STOP BUDGET` end the current session. Show the affected evidence, owner and decision. Leave the phase and the original attempts available for that decision.

## Skill/MCP Discovery

At goal start, `kbd-goal-discover.sh` analyzes the goal description and prints:
```
Recommended skills: golang-patterns, golang-testing
Recommended MCPs:   context7, surreal-memory
Rationale: Goal mentions Go; golang-patterns covers idioms; context7 for Go docs
```
Load recommended skills with `/skill-name` before the loop begins.

## Resuming

Goals are resumable across sessions:
```
/kbd-goal --resume <slug>
```
Resume reads the durable checker decision first. An unchanged STOP returns the same handoff and schedules no work. On CONTINUE take only the authorized action.

## Human Gates

The ideation and specification transitions use human gates (unless `--auto-gates` is set). The flag supplies no B5 or child-scope authority. Gates use
`/pmpo-elicit` to collect the decision with provenance and record it in `goal.json`.

### Ideation → Spec gate after three qualifying candidates

When `--auto-gates` is NOT set:

1. Invoke `/pmpo-elicit` with the candidate list from `IDEAS.md`:
   - `question`: "Ideation complete. `IDEAS.md` has `<N>` candidates. Which direction to pursue?"
   - `options`: 2–4 candidate names extracted from IDEAS.md
   - `criticality`: high
   - `caller`: kbd-goal/ideation

   Preserve the pending question with `pmpo-elicit-checkpoint.sh` under
   `goals/<slug>/elicitations/<id>/`. Publish the pending checkpoint through
   the checker and end on STOP AWAITING_OWNER. Present the choice through the
   current harness's owner interface.

2. On result:
   - Record in `goal.json → phases[ideation].human_gate_result`:
     `{"decision": "<candidate>", "provenance": "<provenance>", "elicitation_id": "<id>"}`
   - "revision-needed": re-enter ideation loop with revision notes
   - Named candidate: proceed to Spec phase, seed SPEC.md from the selected idea

When `--auto-gates` IS set:
   - Record: `{"decision": "auto-approved", "provenance": "implicit", "elicitation_id": null}`

### Spec → Creation gate after reviewer approval

When `--auto-gates` is NOT set:

1. Invoke `/pmpo-elicit`:
   - `question`: "Specification complete. SPEC.md is ready. How do you want to proceed?"
   - `options`: ["Approve — begin Creation", "Request revision", "Stop here"]
   - `criticality`: high
   - `caller`: kbd-goal/spec

   Save the pending question through the same checkpoint writer. Print the
   checker result before ending the turn.

2. On result:
   - "Approve — begin Creation": record approved, proceed to Creation phase
   - "Request revision": re-enter Spec loop with revision notes as evaluator feedback
   - "Stop here": write the goal state summary, set `goal.json → status = "paused"` and retain the owner's decision
   - Record in `goal.json → phases[spec].human_gate_result` (same structure as above)

### STATE.md escalations[] — Creation phase

When any elicitation is triggered during the Creation phase (ambiguity, security concern,
or blocked task):

- On checkpoint written: call the checker to record STOP AWAITING_OWNER with the actual owner decision. Retain the elicitation reference in `STATE.md → escalations[]`:
  `{"id": "<elicitation-id>", "question": "<question>", "status": "pending", "task_id": "<active-task>"}`
- On result received: update the entry:
  `{"status": "resolved", "provenance": "<provenance>", "answer": "<answer>"}`

See `skills/process/pmpo-elicit/references/escalation-points.md` for the full
platform routing table and async checkpoint contract.

## References

- [Platform: Claude Code](references/platforms/claude-code.md)
- [Platform: Codex CLI](references/platforms/codex.md)
- [Platform: OpenCode](references/platforms/opencode.md)
- [Platform: Kimi Code](references/platforms/kimi.md)
- [Platform: Zed](references/platforms/zed.md)
- [Ideation Phase Template](references/templates/ideation-phase.md)
- [Specification Phase Template](references/templates/spec-phase.md)
- [Creation Phase Template](references/templates/creation-phase.md)
- [Goal Directory Layout](references/goal-directory-layout.md)
- [Skill Discovery](references/skill-discovery.md)

## Portable cadence mode

When a cadence profile is requested, use delivery-cadence and kbd-loop directly with Node .mjs scripts. Preserve an existing goal.json.loop_controller owner and reference the selected cadence profile in its cadence configuration. This mode does not invoke the legacy shell launchers or auto-install plugins. Detect the current native goal capability; otherwise remain in the current session with resumable state. Phase architecture approvals remain mandatory unless the operator explicitly approved them.

## Cadence child recovery

When a cadence binding exists, use delivery-cadence `child enter` after the canonical child transition, and `child return` after canonical parent restoration with explicit return evidence. Keep the parent clock running and preserve publication debt. Nested children do not count as separate deliveries. On every resumed session, reconcile canonical position before admitting scope. Load delivery-cadence/references/child-recovery.md for commands and failure recovery. An architectural approval is never implied by autonomous iteration policy.

## Bounded delivery pipeline

Use the authored dispatch contract to retain the named capability, complete featureOperation, approved creation task when needed, source/output ownership and candidate/work-ahead references. A child or change split cannot silently move the only operation to a later delivery. KBD owns scope revisions and completion; Cadence dispatch metadata does not authorize either.

After the completed current candidate is frozen, admit at most one approved independent work-ahead scope in isolated roots. Work-ahead is an assignment, not a second active iteration or phase. Preserve firstWorkAt; promote only after local delivery, required hooks, child return, review and repaired-base conditions are satisfied. At a boundary failure, return the portable STOP and name the owner decision before admitting further work.

Do not hold the entire team idle for platform publication. Track candidate-specific obligations and one in-flight/one pending release; protect any version/branch the existing publisher consumes. Required remote capabilities must be observed, not inferred from local locks. Installed acceptance can remain explicitly pending independently of publication scheduling. Preserve approved duration and recurrence rather than asking again after every delivery. No background continuation is implied.
