# Design

## Context

The goal checker currently offers two answers and tells the implementer to take another turn on `CONTINUE`. Canonical KBD already distinguishes a failed product oracle, an unavailable prerequisite, and a scenario that was never exercised. A session can therefore stop truthfully even while the phase is open for an owner decision. [Current checker, lines 116–127][checker] · [Boundary sequence, lines 42–56][bounds]

## Corrections to issue 301

**Specification.** Line 155 belongs to the specification phase. Both the summary and the loop at line 160 omit two exits. Keep reviewer PASS as the route to the approval gate. At the configured phase turn ceiling (default 50), record `STOP BUDGET` and ask whether to extend the allowance or end specification. After three consecutive review cycles with the same unresolved gap, record `STOP AWAITING_OWNER`, identify the gap, and ask the owner to resolve it or end review. [Phase summaries, lines 143–161][summaries] · [Specification template, lines 50–56][spec-limit]

**Ideation.** The summary at lines 145–151 describes only convergence on three candidates scoring at least 7.0. Include the existing turn ceiling and its budget decision. When there are no new qualifying candidates for `max_no_progress_turns` (default three), record `STOP AWAITING_OWNER` with the decision to redirect discovery or end ideation. Neither phase gains a new cap. [Phase summaries][summaries] · [Ideation template, lines 42–48][idea-limit] · [Correction, lines 11–19][correction]

**Enforcement today.** The launcher defaults `--max-turns` to 50, stores the phase ceiling and no-progress setting, and copies their numbers to the generic outer-loop tick limits. When invoked, the tick script checks its loop-wide tick count and escalates after generic no-progress ticks. Its configured feedback is the existence of `STATE.md`, which the launcher creates before the first tick. It neither counts per-phase turns nor compares survivors or repeated reviewer gaps. The template-specific rules are instruction-only. Preserve the settings and make the checker act on completed turns, newly qualifying candidates, and the reviewer's identified gap across consecutive reviews. Repeated reads of one turn or review count once. [Launcher defaults, lines 14–26][defaults] · [Stored settings, lines 168–171][settings] · [Tick configuration, lines 258–272][tick-config] · [Tick ceiling, lines 62–71][tick-ceiling] · [Progress and escalation, lines 101–141][tick-progress]

**Task promotion.** The issue accurately quotes the instruction at line 173. The launcher lists the third failure as an escalation point. Inspection found no script invoking the promotion helper at that threshold. If invoked, the helper reads a threshold for the handoff text, checks for required files and prior promotion, and extracts failure descriptions. It does not count failures or authenticate an owner decision. It creates a child with goals and handoff, registers the phase or writes its legacy state, marks the parent task promoted, and records that the parent can continue. This moves an unresolved obligation into new scope. The creation template explicitly requires separate scope authority. [Goal instruction, lines 171–175][promotion-text] · [Trigger label][tick-config] · [Preconditions and child creation, lines 28–79][promotion-start] · [Registration and parent update, lines 125–180][promotion-end] · [Creation template, line 14][creation]

**Oracle authorship.** The posted correction withdraws pre-generation test authoring. Section 3 is a separate change. For acceptance scenario 3 here, use the existing receipt-based path with an adopted predicate/control and recorded pattern. Missing evidence of that comparison prevents a passing acceptance claim. [Correction, lines 21–25][correction] · [Receipt-based verification, lines 130–138][verify]

## Goals / Non-Goals

One code-based decision must work on the five goal strategies and with no native goal controller. The implementation-first policy, local-only validation, B0–B6, phase-close writer, build, verification, test infrastructure, and release process constrain the design. The capability matrix, execution interception, independent-oracle redesign and global prose changes belong to other changes. The stopping decision happens before the adapter schedules its next turn. No hook edit is needed. The existing position Stop hook permits the stop and records footer advice. Hook registration is sourced from `shared/harnesses/hook-contract.json`; generated hook files and `dist/` are outside the edit set. [Position Stop hook, lines 2–6][hook] · [Issue scope][issue]

## Decisions

### Separate session termination from phase closure

Read the current phase, run, contract and candidate. Obtain canonical readiness using `prometheus kbd --path <root> phase readiness --id <phase> --json`. For journal-backed phases use its revision, owner, blockers, exact scenario IDs and authorized action. For legacy phases combine the binding with verified results and the existing item ledger. The shell readiness checker admits a plan for execution. The close evaluator can leave open items without a whole-phase disposition. Neither a READY token nor that evaluator's exit status alone settles a goal. Honor an already-authorized canonical close when applicable. A session STOP never supplies close authority. [Plan readiness, lines 2–33][plan-ready] · [Readiness identity, lines 142–149][ready] · [Closure paths, lines 35–49][close]

Before handoff, account for every adopted ID on the current candidate. Use `FAIL` for an exercised mismatch, `BLOCKED` for an identified prerequisite failure, and `NOT_EXERCISED` for an untouched obligation. Preserve independently valid passes. Persist the session result bound to goal, phase, run, contract and observed revision, with evidence references, exactly one STOP reason, owner and decision. A stale revision triggers a fresh read. Replay of a recorded stop on unchanged facts returns the record before scheduling work.

Choose the reason from the cause that ended work. A B4 mismatch keeps `FAIL` even if the count also exceeds budget or an owner decision is pending. A failed build with only dependent blockers yields `BLOCKED`. Expired waits and exhausted turn ceilings yield `BUDGET`. An outstanding choice, including a phase-specific no-progress escalation, yields `AWAITING_OWNER`. Report other applicable facts in the handoff. A genuinely running job can justify `CONTINUE` up to an explicit durable deadline. Without an allowance the next action is the owner's. Only satisfied goals with no outstanding obligation receive `PASS`.

### Preserve evidence at the recording boundary

Expose scalar and repeatable CLI flags for the item, attempt, verdict, attempted operation, observation and evidence references on the legacy recording path. The writer derives digests and serializes the existing observation format. Preserve existing entry-file callers and the receipt, source and immutability checks. Journal-backed callers keep `--receipt` and the applicable signed judgment. The native writer decides admission. For a failed prerequisite, link each dependent blocked verdict to the single authentic build receipt, including dependents that never acquired an attempt directory. Inventing execution evidence for those dependents would corrupt first-run counts. [Admission, lines 214–240][admit] · [Prerequisite dispatch, lines 525–550][prereq] · [Legacy reader and checks, lines 567–637][legacy]

Count distinct first-run failures on the bound phase's original B4 evidence. A shared failed build contributes one failure; its blocked dependents are reported separately. Preserve first-run counts across retries and reflection, including after an authorized B5 succeeds. Exceeding the adopted threshold requires a stop and owner decision. Being within it supplies no repair authority. Older contracts lacking the new field retain their evidence and normal mismatch stop. Surface the missing allowance to the owner before relying on it to continue.

### B5 authority today and under auto-gates

The normative B5 trigger is an exercised B4 failure and a bounded repair authorized by the owner. The authorization writer requires a phase and authorizer, resolves the binding, and appends a dated event. On the unfrozen legacy path, a prior B4 event and a recorded attempt are prerequisites; the authorizer is caller-supplied text. This path alone does not authenticate who authorized the repair. With validation freeze, the writer verifies a current operator-signed amendment tied to the exact failed item, gate and contract. Journal admission additionally requires matching canonical repair readiness. [B5 definition, line 20][bounds] · [Inputs, lines 34–50][auth-inputs] · [Branches and event write, lines 103–144][auth-event] · [Frozen proof, lines 302–350][proof]

At dispatch the runner checks the current contract, appropriate item, event freshness and prior use, revalidates frozen repair proof, and enforces the remaining repair budget. An unfrozen legacy event can be unscoped today. The launcher sets `human_gate` false with `--auto-gates`, persists the flag, and the skill describes implicit phase-transition approval. Neither the B5 writer nor the dispatch check reads that flag. It changes human phase transitions and provides no authority for repair. [Runner, lines 270–309][rerun] · [Flag handling, lines 141–151][auto] · [Persisted flag][settings] · [Human gates, lines 204–234][human]

Require independently attributable owner approval for the affected repair on both recording and consumption. A session can present an owner's existing proof but cannot manufacture it by naming the owner or changing a goal flag. Preserve approved prior attempts. A new repair requires current authority. Generic phase approval, promotion or a count of failures cannot supply it.

### Deliver the result on every platform

| Strategy | What happens before control returns |
|---|---|
| Claude Code | Print canonical readiness for a transcript-only evaluator. Its terminal condition accepts both satisfied and stopped sessions and preserves the distinction. |
| Codex | Use the same condition in continuation and budget prompts. A persisted STOP prevents another implementation turn. |
| OpenCode | Let the plugin consume the decision if available. A STOP ends continuation without advancing the phase. |
| Kimi | Enqueue only an authorized successor. A STOP, including pending elicitation, leaves the successor unqueued. |
| Zed | Propagate the decision through the connected ACP adapter, or suppress the next standalone prompt on STOP. |

All strategies use the portable checker when a controller cannot represent the distinction. Any evaluator restricted to the transcript receives canonical readiness before the turn ends, including when the backend is reached through a bridge. Preserve the current controller and avoid parallel schedulers. [Strategy table, lines 115–125][platforms] · [Addendum, lines 44–54][addendum]

Update the confirmed pass-only example at `kbd-goal/SKILL.md:73`, the ideation/specification summaries at 145–151, 155 and 160, the repair instruction at 169 and promotion at 173. Replace `kbd-goal-check/SKILL.md:71` and the evidence example beginning at 111. Align the launcher defaults, checker/evaluator instructions, platform examples and Codex prompts. An old goal carrying a pass-only string must still honor an authoritative STOP on resume. [Goal examples][example] · [Creation wording][promotion-text] · [Checker examples, lines 67–80 and 109–114][checker-examples] · [Launcher stop strings, lines 118–130][launcher-stop]

## Approved owner decisions

The owner approved all four rules on 2026-12-07 in this change’s implementation chat. Numeric values are supplied for each actual job or contract.

| Decision | Approved rule |
|---|---|
| Retain promotion after three failures? | Make the threshold an owner decision. Keep the helper for expressly approved child scope and retain the unresolved parent failure. |
| Running-job wait budget | Adopt a per-job elapsed-time ceiling. Owner sets the duration. Without it, stop for a decision. Rechecks and resumption retain the deadline. |
| First-run failure budget | Owner sets a numeric ceiling at contract adoption. Count distinct first-run failures once and separately report dependent blockers. |
| B5 under `--auto-gates` | Owner-only authorization is already required. Use independently verifiable operator-signed approval for legacy repairs, with exact affected scope, regardless of the flag. |

## Risks / Trade-offs

- **False closure.** Ending a session leaves owner-controlled phase disposition to the existing writer. A remaining unexercised scenario is visible even when all implementation tasks are checked.
- **Conflicting historical guidance.** Update all continuation consumers together. Keep previous observations readable; preserve their original authority and evidence.
- **Overclaiming cross-model support.** Record the real harness, version, model, turn count and outcome for each exercised pair. Label other pairs unverified with the portable fallback. Use only acceptance scenarios 2 and 3 in the final local batch. [Issue lines 70–83][issue] · [Addendum line 62][addendum]

[issue]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301
[addendum]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301
[correction]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481322709
[checker]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal-check/SKILL.md#L116-L127
[bounds]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-process-orchestrator/references/boundaries.md#L19-L56
[summaries]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/SKILL.md#L143-L161
[spec-limit]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/references/templates/spec-phase.md#L50-L56
[idea-limit]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/references/templates/ideation-phase.md#L42-L48
[defaults]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/scripts/kbd-goal-start.sh#L14-L26
[settings]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/scripts/kbd-goal-start.sh#L168-L171
[tick-config]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/scripts/kbd-goal-start.sh#L258-L272
[tick-ceiling]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/pmpo-outer-loop/scripts/loop-tick.sh#L62-L71
[tick-progress]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/pmpo-outer-loop/scripts/loop-tick.sh#L101-L141
[promotion-text]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/SKILL.md#L167-L175
[promotion-start]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/scripts/kbd-goal-promote.sh#L28-L79
[promotion-end]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/scripts/kbd-goal-promote.sh#L125-L180
[creation]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/references/templates/creation-phase.md#L13-L15
[verify]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/testing/value-scenario-verify/SKILL.md#L130-L138
[hook]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/position-stop-gate.sh#L2-L6
[plan-ready]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-phase-readiness-check.sh#L2-L33
[ready]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-item-run.mjs#L142-L149
[close]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-phase-close-eval.sh#L35-L49
[admit]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-item-run.mjs#L214-L240
[prereq]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-item-run.mjs#L525-L550
[legacy]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-item-run.mjs#L567-L637
[auth-inputs]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-boundary-authorize.mjs#L34-L50
[auth-event]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-boundary-authorize.mjs#L103-L144
[proof]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/lib/kbd-worklist.mjs#L302-L350
[rerun]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/shared/scripts/kbd-item-run.mjs#L270-L309
[auto]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/scripts/kbd-goal-start.sh#L141-L151
[human]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/SKILL.md#L204-L234
[platforms]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/SKILL.md#L115-L125
[example]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/SKILL.md#L68-L74
[checker-examples]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal-check/SKILL.md#L67-L114
[launcher-stop]: https://github.com/Prometheus-AGS/prometheus-skill-system/blob/ef563e9/skills/process/kbd-goal/scripts/kbd-goal-start.sh#L118-L130
