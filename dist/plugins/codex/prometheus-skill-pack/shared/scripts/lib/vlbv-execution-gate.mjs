// Optional policing for pack-owned effects. An early allow is never a grant.
import fs from 'node:fs';
import path from 'node:path';

const modes = new Set(['off', 'observe', 'enforce']);
const states = new Set(['generation', 'ready', 'unknown']);

export function executionMode(project, methodContext) {
  if (methodContext?.methodSource === 'signed-decision' && methodContext.deviation &&
      methodContext.status === 'RESOLVED_REFERENCES') return 'off';
  const file = path.join(project, '.prometheus', 'vlbv-execution-mode');
  if (!fs.existsSync(file)) return 'enforce';
  const requested = fs.readFileSync(file, 'utf8').trim();
  if (!modes.has(requested)) throw new Error('vlbv-execution-mode must be off, observe or enforce');
  return requested;
}

export function decideExecution({ mode = 'enforce', phase, state, action, authorized, nextAction }) {
  if (!modes.has(mode) || !states.has(state) || !action || !nextAction || typeof authorized !== 'boolean') {
    throw new Error('invalid execution decision input');
  }
  const gap = state === 'unknown';
  const violation = mode !== 'off' && !gap && !authorized;
  const decision = violation && mode === 'enforce' ? 'refuse' : 'allow';
  const reason = gap ? 'state-unavailable' : mode === 'off' ? 'control-off' : violation ? 'authority-required' : 'authorized';
  return { decision, record: gap || violation, reason, mode, phase, state, action, nextAction };
}

export function recordExecutionDecision(directory, result) {
  if (!result.record) return;
  fs.mkdirSync(directory, { recursive: true });
  const filename = path.join(directory, 'execution-gate.jsonl');
  const event = { at: new Date().toISOString(), ...result };
  fs.appendFileSync(filename, JSON.stringify(event) + '\n', { mode: 0o600 });
}
