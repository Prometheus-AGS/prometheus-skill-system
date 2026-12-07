#!/usr/bin/env node
// Finalizer-owned section of the phase report. Reading history never consumes an attempt.
import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { goalContext } from './lib/kbd-goal-context.mjs';
import { isDigest, readJson } from './lib/kbd-worklist.mjs';

const begin = '<!-- kbd:first-run-failures:begin -->';
const end = '<!-- kbd:first-run-failures:end -->';

function* observations(context) {
  const base = path.join(context.phaseDir, 'evidence', 'goal-sessions');
  if (fs.existsSync(base)) {
    for (const stream of fs.readdirSync(base, {withFileTypes: true})) {
      if (!stream.isDirectory() || !isDigest(stream.name)) continue;
      const dir = path.join(base, stream.name);
      for (const file of fs.readdirSync(dir).sort()) {
        if (!/^\d{9}\.json$/.test(file)) continue;
        const record = readJson(path.join(dir, file));
        if (record.schema === 'kbd.goal-decision/v1' && record.phase === context.phase
          && record.projectId === context.status.projectId && record.runId === context.status.runId
          && Number.isSafeInteger(record.revision) && record.revision <= context.status.revision) yield record;
      }
    }
  }
  yield context.inventory;
}

function inline(value) {
  return '<code>' + value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
    .replace(/[\r\n]+/g, ' ') + '</code>';
}

function reportSection(context) {
  const failures = new Map();
  const dependentEvidence = new Map();
  for (const record of observations(context)) {
    for (const failure of record.firstRunFailures) {
      const original = failures.get(failure.id) ?? { kind: failure.kind, evidence: new Set() };
      for (const ref of failure.evidence) original.evidence.add(ref);
      failures.set(failure.id, original);
    }
    for (const row of record.scenarios) {
      if (row.reason !== 'build-failed' || row.verdict !== 'BLOCKED') continue;
      const refs = dependentEvidence.get(row.id) ?? new Set();
      for (const ref of row.evidence.filter(isDigest)) refs.add(ref);
      dependentEvidence.set(row.id, refs);
    }
  }
  const ceiling = context.inventory.firstRunFailureCeiling;
  const lines = [begin, '## First-run failures', '',
    'Phase ' + inline(context.phase) + ' recorded **' + failures.size + '** distinct first-run failures.',
    'Adopted ceiling: ' + (ceiling ?? 'unspecified in the bound contract') + '.', ''];
  for (const id of [...failures.keys()].sort()) {
    const failure = failures.get(id);
    lines.push('- ' + inline(id) + ' — ' + [...failure.evidence].sort().map(inline).join(', '));
  }
  if (failures.size) lines.push('');
  lines.push('Scenarios blocked by a failed build: ' + dependentEvidence.size + '.');
  for (const id of [...dependentEvidence.keys()].sort()) {
    const refs = [...dependentEvidence.get(id)].sort();
    const firstBuilds = refs.filter(ref => failures.get('build:' + ref)?.kind === 'build');
    lines.push('- ' + inline(id) + ' — ' + (firstBuilds.length ? firstBuilds : refs).map(inline).join(', '));
  }
  lines.push(end);
  return lines.join('\n');
}

function writeReport(context) {
  if (!context.inventory) return;
  const file = path.join(context.phaseDir, 'reflection.md');
  const before = fs.readFileSync(file, 'utf8');
  const start = before.indexOf(begin);
  const finish = before.indexOf(end);
  if ((start < 0) !== (finish < 0) || finish < start
    || start !== before.lastIndexOf(begin) || finish !== before.lastIndexOf(end)) {
    throw new Error('Ambiguous first-run failure section in ' + file);
  }
  const section = reportSection(context);
  const after = start < 0 ? before.trimEnd() + '\n\n' + section + '\n'
    : before.slice(0, start) + section + before.slice(finish + end.length);
  if (before === after) return;
  const temp = path.join(context.phaseDir, '.reflection-' + randomUUID());
  fs.writeFileSync(temp, after, {flag: 'wx', mode: fs.statSync(file).mode});
  try {
    fs.renameSync(temp, file);
  } finally {
    fs.rmSync(temp, {force: true});
  }
}

try {
  const [root, phase] = process.argv.slice(2);
  if (!root || !phase) throw new Error('usage: kbd-reflect-first-run.mjs PROJECT PHASE');
  writeReport(goalContext(fs.realpathSync(root), phase));
} catch (error) {
  console.error('kbd-reflect-first-run: ' + error.message);
  process.exitCode = 2;
}
