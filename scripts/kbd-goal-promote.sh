#!/usr/bin/env bash
# Promote a task only under a separate signed owner decision.
# Prepare the exact scope:
#   kbd-goal-promote.sh <goal> <task> --print-authorization --authorizer <principal>
# The owner signs that output with SSH namespace prometheus-kbd-scope-amendment.
# Apply: kbd-goal-promote.sh <goal> <task> --authorization <file> --signature <sig>
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec node "$SCRIPT_DIR/kbd-goal-promote.mjs" "$@"
