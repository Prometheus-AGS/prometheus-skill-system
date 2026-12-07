# Zed

Zed can run a connected ACP backend or a standalone prompt session. Both use the same portable goal checker and publish its complete output before ending a turn.

## ACP Detection

KBD detects which mode Zed is in using `scripts/kbd-goal-zed-detect.sh`:

```bash
bash scripts/kbd-goal-zed-detect.sh
# Outputs: "claude-code", "codex", "opencode", or "standalone"
```

Detection logic:
1. Check `$ZED_ACP_AGENT` env var (set by Zed when launching an ACP-connected session)
2. Check `~/.zed/acp-agents.json` for an active connection entry
3. If neither found: output `standalone`

## Connected backend

Use the connected Claude Code, Codex or OpenCode adapter when its discovered controller can honor PASS and STOP. Forward the checker output through ACP, including readiness JSON when the evaluator reads the transcript. A terminal result ends backend continuation and suppresses any new Zed prompt. If the backend cannot honor STOP, work in the current session with the portable checker instead.

## Standalone

Call the installed `kbd-goal-check` before injecting any continuation through `session/prompt`. Supply the completed turn ID and phase-specific observations for ideation or specification. CONTINUE allows exactly the named action. PASS ends the goal. STOP ends the prompt cycle and displays the recorded owner decision. A failed boundary, an owner checkpoint or an expired wait cannot seed another repair prompt.

On resume, read the recorded result through the checker before choosing a task. Existing goal, phase and owner evidence belongs to KBD across both modes.
