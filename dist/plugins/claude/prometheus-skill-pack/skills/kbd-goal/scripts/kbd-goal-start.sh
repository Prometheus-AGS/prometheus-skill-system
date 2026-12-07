#!/usr/bin/env bash
# kbd-goal-start.sh — Create goal state and spawn child phases
# Usage: kbd-goal-start.sh <description> [--phases p1,p2,...] [--stop <condition>] [--tokens N] [--max-turns N] [--slug <slug>] [--auto-gates]
set -euo pipefail

SCRIPT_DIR="$(cd -P "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
REPO_ROOT="${KBD_GOAL_REPO_ROOT:-$PWD}"
if [[ -z "${KBD_GOAL_REPO_ROOT:-}" ]]; then
  cursor="$REPO_ROOT"
  while [[ "$cursor" != "/" && ! -d "$cursor/.kbd-orchestrator" ]]; do cursor="$(dirname "$cursor")"; done
  [[ ! -d "$cursor/.kbd-orchestrator" ]] || REPO_ROOT="$cursor"
fi
KBD_ROOT="${KBD_GOAL_ROOT:-$REPO_ROOT/.kbd-orchestrator}"

# ── Parse arguments ──────────────────────────────────────────────────────────
DESCRIPTION=""
PHASES="ideation,spec,creation"
STOP_CONDITION=""
TOKEN_BUDGET="200000"
MAX_TURNS="50"
SLUG=""
AUTO_GATES=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --phases)   PHASES="$2"; shift 2 ;;
    --stop)     STOP_CONDITION="$2"; shift 2 ;;
    --tokens)   TOKEN_BUDGET="$2"; shift 2 ;;
    --max-turns) MAX_TURNS="$2"; shift 2 ;;
    --slug)     SLUG="$2"; shift 2 ;;
    --auto-gates) AUTO_GATES=true; shift ;;
    --resume)
      SLUG="$2"
      exec node "$SCRIPT_DIR/../../kbd-goal-check/scripts/check.mjs" --project "$REPO_ROOT" --goal "$SLUG"
      ;;
    -*) echo "Unknown flag: $1" >&2; exit 1 ;;
    *)  DESCRIPTION="$1"; shift ;;
  esac
done

if [[ -z "$DESCRIPTION" ]]; then
  echo "Usage: kbd-goal-start.sh <description> [--phases p1,p2,...] [--stop <condition>]" >&2
  exit 1
fi

# ── Detect tool ───────────────────────────────────────────────────────────────
TOOL="${TOOL:-}"
if [[ -z "$TOOL" ]]; then
  WAYPOINT="$KBD_ROOT/current-waypoint.json"
  if [[ -f "$WAYPOINT" ]]; then
    TOOL=$(jq -r '.tool // "claude-code"' "$WAYPOINT" 2>/dev/null || echo "claude-code")
  else
    TOOL="claude-code"
  fi
fi

# These existing fields identify the selected harness bridge. Every bridge
# consults the same decision source even when a native controller is absent.
LOOP_OWNER="kbd"
LOOP_MODE="kbd-managed"
NATIVE_GOAL_SUPPORTED=false
EVALUATOR_MODE="kbd-goal-evaluator"
STOP_GUARD="position-stop-gate"

case "$TOOL" in
  claude-code)
    LOOP_MODE="native-goal-supervised"
    NATIVE_GOAL_SUPPORTED=true
    EVALUATOR_MODE="native-goal+position-stop-gate"
    ;;
  codex)
    LOOP_MODE="native-goal-supervised"
    NATIVE_GOAL_SUPPORTED=true
    EVALUATOR_MODE="native-goal+continuation-prompt"
    ;;
  kimi)
    LOOP_MODE="queue-goal-supervised"
    EVALUATOR_MODE="kbd-goal-check"
    ;;
  opencode)
    LOOP_MODE="plugin-goal-supervised"
    NATIVE_GOAL_SUPPORTED=true
    EVALUATOR_MODE="plugin-goal+state-checkpoint"
    ;;
  zed)
    LOOP_MODE="bridge-supervised"
    EVALUATOR_MODE="bridge-goal+state-checkpoint"
    ;;
esac

# ── Generate slug ─────────────────────────────────────────────────────────────
if [[ -z "$SLUG" ]]; then
  SLUG=$(echo "$DESCRIPTION" | tr '[:upper:]' '[:lower:]' | sed 's/[^a-z0-9]/-/g' | sed 's/--*/-/g' | sed 's/^-\|-$//g' | cut -c1-48)
  SLUG="${SLUG}-$(date +%Y%m%d)"
fi

GOAL_DIR="$KBD_ROOT/goals/$SLUG"

if [[ -d "$GOAL_DIR" ]]; then
  echo "Goal already exists: $SLUG (use --resume $SLUG to continue)" >&2
  exit 1
fi

mkdir -p "$GOAL_DIR"

# ── Run skill/MCP discovery ───────────────────────────────────────────────────
DISCOVER_SCRIPT="$REPO_ROOT/scripts/kbd-goal-discover.sh"
if [[ -x "$DISCOVER_SCRIPT" ]]; then
  echo ""
  echo "── Skill & MCP Discovery ─────────────────────────────────────────"
  "$DISCOVER_SCRIPT" "$DESCRIPTION" || true
  echo "─────────────────────────────────────────────────────────────────"
  echo ""
fi

# ── Build phases array ────────────────────────────────────────────────────────
IFS=',' read -ra PHASE_LIST <<< "$PHASES"

PHASES_JSON="[]"
for p in "${PHASE_LIST[@]}"; do
  p=$(echo "$p" | xargs)  # trim whitespace
  case "$p" in
    ideation)
      STOP="Three qualifying candidates, a turn ceiling, or a no-progress escalation. End on the portable checker's PASS or STOP."
      TYPE="ideation"
      ;;
    spec)
      STOP="Reviewer approval, a turn ceiling, or an unresolved repeated gap. End on the portable checker's PASS or STOP."
      TYPE="spec"
      ;;
    creation)
      STOP="End on the portable checker's PASS or STOP. Use canonical scenario verdicts and the next authorized action."
      if [[ -n "$STOP_CONDITION" ]]; then STOP+=" Requested outcome: $STOP_CONDITION"; fi
      TYPE="creation"
      ;;
    deployment)
      STOP="${STOP_CONDITION:-deployment smoke test passes}"
      TYPE="deployment"
      ;;
    *)
      STOP="${STOP_CONDITION:-phase complete}"
      TYPE="custom"
      ;;
  esac

  HUMAN_GATE="true"
  if [[ "$AUTO_GATES" == "true" ]]; then
    HUMAN_GATE="false"
  fi

  PHASES_JSON=$(echo "$PHASES_JSON" | jq \
    --arg name "$p" \
    --arg type "$TYPE" \
    --arg stop "$STOP" \
    --arg gate "$HUMAN_GATE" \
    '. + [{"name": $name, "type": $type, "stopping_condition": $stop, "human_gate": ($gate == "true")}]')
done

FIRST_PHASE=$(echo "$PHASES_JSON" | jq -r '.[0].name')

# ── Write goal.json ───────────────────────────────────────────────────────────
NOW=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
DESCRIPTION_JSON=$(jq -n --arg description "$DESCRIPTION" '$description')
STATE_PATH_JSON=$(jq -n --arg file "$GOAL_DIR/STATE.md" '$file')
GOAL_JSON_TMP=$(mktemp)
cat > "$GOAL_JSON_TMP" << GOALJSON
{
  "name": $DESCRIPTION_JSON,
  "slug": "$SLUG",
  "description": $DESCRIPTION_JSON,
  "phases": $(echo "$PHASES_JSON"),
  "active_phase": "$FIRST_PHASE",
  "status": "running",
  "tool": "$TOOL",
  "token_budget": $TOKEN_BUDGET,
  "max_turns_per_phase": $MAX_TURNS,
  "max_no_progress_turns": 3,
  "auto_gates": $AUTO_GATES,
  "loop_controller": {
    "owner": "$LOOP_OWNER",
    "tool": "$TOOL",
    "mode": "$LOOP_MODE",
    "native_goal_supported": $NATIVE_GOAL_SUPPORTED,
    "evaluator_mode": "$EVALUATOR_MODE",
    "stop_guard": "$STOP_GUARD",
    "decision_source": "kbd-goal-check",
    "checkpoint_files": ["STATE.md", "TASKS.md", "SPEC.md"]
  },
  "created": "$NOW",
  "updated": "$NOW"
}
GOALJSON
mv "$GOAL_JSON_TMP" "$GOAL_DIR/goal.json"

# ── Initialize empty artifact files ──────────────────────────────────────────
for f in IDEAS.md SPEC.md TASKS.md; do
  touch "$GOAL_DIR/$f"
done

cat > "$GOAL_DIR/STATE.md" << STATEMD
# STATE — $DESCRIPTION

**Goal slug:** $SLUG
**Status:** running
**Active phase:** $FIRST_PHASE
**Tool:** $TOOL

## Progress

- completed: 0
- total: 0
- active_task: null

## Tasks

| ID | Status | Fail Count |
|----|--------|-----------|

## Escalations

_None_

## Promotions

_None_
STATEMD

cat > "$GOAL_DIR/CONTROL.md" << CONTROLMD
# Goal Control — $DESCRIPTION

- owner: $LOOP_OWNER
- tool: $TOOL
- mode: $LOOP_MODE
- native_goal_supported: $NATIVE_GOAL_SUPPORTED
- evaluator_mode: $EVALUATOR_MODE
- stop_guard: $STOP_GUARD
- decision_source: kbd-goal-check (portable)

## Invariants

1. KBD owns the durable state in \`.kbd-orchestrator/goals/$SLUG/\`.
2. Run the installed kbd-goal-check before scheduling a turn and on resume.
   Print its output in the transcript, including canonical readiness.
3. CONTINUE authorizes only its named action. PASS ends a satisfied goal. STOP
   ends the session and preserves the reason, owner, and required decision.
4. If the controller cannot express both terminal outcomes, use the current
   session directly. Only separately granted owner authority can open a repair.

## Resume

- resume command: \`/kbd-goal --resume $SLUG\`
- state file: \`.kbd-orchestrator/goals/$SLUG/STATE.md\`
- durable handoff: the checker's \`record\` field
CONTROLMD

# ── Write corresponding loop.json ─────────────────────────────────────────────
LOOPS_DIR="$KBD_ROOT/loops/$SLUG"
mkdir -p "$LOOPS_DIR"
cat > "$LOOPS_DIR/loop.json" << LOOPJSON
{
  "name": "$SLUG",
  "goal": {
    "description": $DESCRIPTION_JSON,
    "measurable_criteria": [$(echo "$PHASES_JSON" | jq -r '[.[].stopping_condition | @json] | join(",")')]
  },
  "phases": $(echo "$PHASES_JSON"),
  "goal_slug": "$SLUG",
  "feedback_sources": [
    {"type": "file", "path": $STATE_PATH_JSON, "interpret": "read current phase progress"}
  ],
  "termination": {
    "goal_satisfied": true,
    "max_ticks": $MAX_TURNS,
    "max_no_progress_ticks": 3,
    "budget": {"max_tokens": $TOKEN_BUDGET}
  },
  "escalation_points": [
    "human_gate after each phase",
    "task fail_count >= 3",
    "ambiguity or security concern detected"
  ],
  "cadence": {"mode": "manual"},
  "evolution_name": "$SLUG"
}
LOOPJSON

echo "Goal created: $SLUG"
echo "Goal dir: $GOAL_DIR"
echo "Active phase: $FIRST_PHASE"
echo ""
echo "Next: use /kbd-goal-check to read the current authorized action."
