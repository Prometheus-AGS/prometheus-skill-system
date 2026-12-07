// Read one coherent phase projection. These commands inspect state only.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { deriveGoalInventory } from './kbd-goal-inventory.mjs';
import { isDigest, isSafeId, readJson } from './kbd-worklist.mjs';

export function kbd(root, args) {
  const out = spawnSync('prometheus', ['kbd', '--path', root, ...args], {
    cwd: root, encoding: 'utf8', timeout: 60_000, maxBuffer: 256 * 1024 * 1024,
  });
  if (out.status !== 0) throw new Error((out.error?.message || out.stderr.trim() || 'canonical command failed') + ' (' + args.join(' ') + ')');
  return JSON.parse(out.stdout);
}

function directory(root, status, phase) {
  const helper = fileURLToPath(new URL('./kbd-phase-directory.mjs', import.meta.url));
  const out = spawnSync(process.execPath, [helper, root, phase], {input: JSON.stringify(status), encoding: 'utf8'});
  if (out.status !== 0) throw new Error(out.stderr.trim() || 'phase directory unavailable');
  return out.stdout.trimEnd();
}

export function goalContext(root, requestedPhase, { review = false } = {}) {
  let status = kbd(root, ['status', '--json']);
  const phase = requestedPhase || status.activePath?.phaseId;
  if (!phase && review && !requestedPhase) return {root, status, disposition: {}, readiness: null};
  if (!isSafeId(phase) || !Object.hasOwn(status.phases ?? {}, phase)) throw new Error('Select a registered KBD phase');
  const phaseDir = directory(root, status, phase);
  const disposition = kbd(root, ['phase', 'disposition', '--id', phase, '--json']);
  const readiness = kbd(root, ['phase', 'readiness', '--id', phase, '--json']);
  const binding = disposition.binding;
  if (readiness.phaseId !== phase || readiness.revision !== status.revision ||
      (readiness.mode === 'scenario-admission' && readiness.contractDigest !== binding?.contractDigest)) {
    throw new Error('Phase identity or revision changed while reading readiness');
  }
  if (binding?.contractDigest && !status.focusedValidationGrants && !status.focusedGrants) {
    const inspection = kbd(root, ['validation', 'inspect']);
    if (!['projectId', 'runId', 'revision', 'planRevision'].every(key => inspection[key] === status[key])) {
      throw new Error('Validation inspection belongs to a different phase revision');
    }
    status = {...status, focusedGrants: inspection.focusedGrants, latestGateReceipts: inspection.latestGateReceipts,
      activeGates: inspection.activeGates, validationFreeze: inspection.validationFreeze};
  }
  const context = {root, phase, phaseDir, status, binding, readiness, disposition};
  if (binding?.contractDigest) {
    if (!isDigest(binding.contractDigest)) throw new Error('Invalid bound digest');
    const audit = kbd(root, ['audit', '--json']);
    context.inventory = deriveGoalInventory({...context, audit});
    context.snapshot = binding.scenarioSnapshot ? JSON.parse(binding.scenarioSnapshot)
      : readJson(path.join(phaseDir, 'adopted', binding.contractDigest + '.json'));
    const file = path.join(phaseDir, 'boundary-authorization.json');
    context.authorizations = fs.existsSync(file) ? readJson(file).events : [];
  }
  return context;
}
