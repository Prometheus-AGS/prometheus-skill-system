import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import path from 'node:path';

const digest = bytes => createHash('sha256').update(bytes).digest('hex');
export const relativeOraclePath = p => typeof p === 'string' && p.length > 0
  && !/[\\:\x00-\x1f]/.test(p) && p.split('/').every(part => part && part !== '.' && part !== '..');

export function snapshotFromBytes(bytes, expected) {
  if (!/^[a-f0-9]{64}$/.test(expected) || digest(bytes) !== expected) throw new Error('Adopted oracle snapshot digest mismatch');
  const snapshot = JSON.parse(bytes);
  if (snapshot.kind !== 'kbd.adopted-contract') throw new Error('Expected a KBD adopted contract');
  return snapshot;
}

export function boundOracleContract(project, phase) {
  const get = args => JSON.parse(execFileSync('prometheus', ['kbd','--path',project,...args],
    {cwd:project, encoding:'utf8', maxBuffer:256 * 1024 * 1024, timeout:60000}));
  const view = get(['phase','disposition','--id',phase,'--json']);
  const binding = view.binding;
  if (!binding || !relativeOraclePath(binding.contractPath)) throw new Error('Phase has no usable bound contract');
  const bytes = binding.scenarioSnapshot ?? readFileSync(path.join(project, path.dirname(binding.contractPath),
    'adopted', binding.contractDigest + '.json'));
  const snapshot = snapshotFromBytes(bytes, binding.contractDigest);
  if (snapshot.identity?.phaseId !== phase || snapshot.identity?.projectId !== view.projectId || snapshot.identity?.runId !== view.runId) {
    throw new Error('Canonical binding and snapshot identify different project, run or phase');
  }
  return {snapshot, binding, view};
}

export function adoptedOraclePaths(snapshot) {
  const paths = new Set();
  for (const row of snapshot.scenarioMatrix) {
    const explicit = row.oracle?.paths ?? [];
    if (!Array.isArray(explicit) || !explicit.every(relativeOraclePath)) throw new Error('Invalid oracle paths for ' + row.id);
    for (const p of explicit) paths.add(p);
    const rule = snapshot.scenarioAdmission?.scenarios?.[row.id];
    const inputs = [...Object.keys(rule?.checker?.runtimeInputs ?? {}), ...rule?.dependencies ?? []];
    for (const p of inputs) {
      if (relativeOraclePath(p) && /(?:\.feature$|\.steps\.[^/]+$|(?:^|\/)(?:steps|step_definitions)\/)/.test(p)) paths.add(p);
    }
  }
  return paths;
}
