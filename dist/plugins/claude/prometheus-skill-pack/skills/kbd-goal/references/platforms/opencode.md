# OpenCode

Use the installed `kbd-goal-check` directly in plain OpenCode sessions. Where an OpenCode goal plugin is installed, use it as the continuation controller only if it can stop immediately on a portable STOP and preserve the handoff.

## Plugin integration

Attach the active project, goal slug and phase ID to the plugin goal. Read the portable checker before any plugin-driven dispatch and on resume. Forward the complete result to the transcript.

| Result | Plugin action |
|---|---|
| PASS | Finish the satisfied goal. |
| CONTINUE | Schedule just the named authorized action. |
| STOP | End plugin continuation (pause the goal if that is the available mechanism), surface the owner and decision, and leave phase advancement to existing authority. |

The plugin's own progress estimate cannot stand in for the canonical decision. If its auto-continuation would schedule a successor before the decision is known, use the plain-session path. KBD manages ideation and specification gates on either path.
