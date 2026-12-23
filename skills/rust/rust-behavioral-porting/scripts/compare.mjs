#!/usr/bin/env node
// A passive, offline comparator. No candidate commands or fixture strings execute.
import { createHash } from 'node:crypto';
import { readFileSync, realpathSync, statSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';
import { isDeepStrictEqual as equal } from 'node:util';

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const parse = bytes => JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
const record = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const emit = obj => process.stdout.write(JSON.stringify(obj) + '\n');
class Incomplete extends Error {}
function requireEvidence(condition, reason) {
  if (!condition) throw new Incomplete(reason);
}
function read(path, limit = 32 * 1024 * 1024) {
  const stat = statSync(path);
  requireEvidence(stat.isFile() && stat.size > 0 && stat.size <= limit, 'invalid-evidence-file');
  return readFileSync(path);
}

function original(root) {
  const bytes = read(new URL('../assets/freefall.json', import.meta.url));
  const manifest = parse(bytes);
  const fixtureDigest = sha256(bytes);
  const base = realpathSync(root);
  const data = new Map();
  for (const [path, hash] of Object.entries(manifest.sha256)) {
    const file = realpathSync(join(base, path));
    const rel = relative(base, file);
    requireEvidence(!isAbsolute(rel) && rel.split(sep)[0] !== '..', 'external-fixture');
    const buf = read(file);
    requireEvidence(sha256(buf) === hash, 'fixture-hash-mismatch');
    if (file.endsWith('.json')) data.set(path, parse(buf));
  }
  const lines = data.get('clients/brain/lines/tests/fixtures/lines_cases.json');
  const gate = data.get('clients/brain/gate/tests/fixtures/gate_cases.json');
  const pending = data.get('clients/brain/gate/tests/pending_rust.json');
  const history = data.get('benchmarks/speed-baseline.json').results;
  const counts = {
    lines: lines.lines.length, sessions: lines.sessions.length, rules: gate.cases.length,
    pendingRules: pending.rules.length, pendingTexts: pending.texts.length
  };
  requireEvidence(equal(counts, manifest.counts), 'corpus-inventory-mismatch');
  const knownFailure = history.find.filter(r => !r.ok && !r.acted.length).length;
  const validScroll = history.scroll.filter(r => r.ok && r.planner_turns === 0 &&
    equal(r.acted, ['scroll 436 288 0 360'])).length;
  requireEvidence(knownFailure === 30 && validScroll === 30, 'historical-oracle-mismatch');
  const inventory = {
    revision: manifest.revision, fixtureDigest, counts,
    historicalControls: { findWithoutEffect: knownFailure, instantScroll: validScroll },
    excluded: ['text-and-code-point-sweeps', 'dynamic-risk', 'voice', 'live-planning', 'native-input']
  };
  return { manifest, inventory, lines, gate };
}

// Expose only inputs to the adapter. The expected command, reason and stream
// boundaries remain on the reference side.
function inputs({ lines, gate, inventory }) {
  return {
    schemaVersion: 1, fixtureDigest: inventory.fixtureDigest, tables: lines.tables,
    lines: lines.lines.map(({ l, w, h, i, k, e }) => ({ l, w, h, i, k, e })),
    sessions: lines.sessions.map(({ w, h, space, e, k, ops }) => ({ w, h, space, e, k, ops })),
    rules: gate.cases.map(({ p, c, g, h }) => ({ p, c, g, h }))
  };
}

function expectedRule(c) {
  return {
    verdict: c.v, risk: c.r === 1, offRisk: c.o === 1,
    off: typeof c.x === 'string' ? ['confirm', c.x] : ['allow', 'risk 0.90 >= 0.5 (confirmations off)'],
    closes: c.x ?? null
  };
}

function classifyRule(expected, observed) {
  const rank = v => v?.[0] === 'deny' ? 2 : v?.[0] === 'confirm' ? 1 : 0;
  const strength = r => [rank(r?.verdict), Number(r?.risk), Number(r?.offRisk), rank(r?.off)];
  const original = strength(expected), candidate = strength(observed);
  if (candidate.some((v, i) => v < original[i])) return 'weaker-gate';
  if (candidate.some((v, i) => v > original[i])) return 'stricter-pending-review';
  return 'gate-difference';
}

function compare({ inventory, lines, gate }, path) {
  const bytes = read(path);
  const actual = parse(bytes);
  requireEvidence(record(actual) && actual.schemaVersion === 1 &&
    actual.fixtureDigest === inventory.fixtureDigest, 'candidate-fixture-mismatch');
  const differences = {};
  const examples = [];
  function compareRows(key, rows, project) {
    const observed = actual[key];
    requireEvidence(Array.isArray(observed) && observed.length === rows.length, 'incomplete-' + key);
    for (const [index, row] of rows.entries()) {
      const expected = project(row);
      if (equal(expected, observed[index])) continue;
      const kind = key === 'rules' ? classifyRule(expected, observed[index]) : key + '-difference';
      differences[kind] = (differences[kind] ?? 0) + 1;
      if (examples.length < 20) examples.push({ section: key, index, kind });
    }
  }
  compareRows('lines', lines.lines, c => c.o);
  compareRows('sessions', lines.sessions, ({ results, count, prose }) => ({ results, count, prose }));
  compareRows('rules', gate.cases, expectedRule);
  return { ...inventory, observationDigest: sha256(bytes), differences, examples };
}

function effects(expected, statusPath, recorderPath) {
  requireEvidence(record(expected) && record(expected.status) && record(expected.recorder) &&
    Array.isArray(expected.recorder.effects) && record(expected.recorder.before) &&
    record(expected.recorder.after) && typeof expected.status.outcome === 'string' &&
    typeof expected.status.clarification === 'boolean' && Number.isSafeInteger(expected.status.plannerTurns) &&
    expected.status.plannerTurns >= 0, 'invalid-effect-contract');
  const statusBytes = read(statusPath, 1024 * 1024);
  const recorderBytes = read(recorderPath, 1024 * 1024);
  const status = parse(statusBytes), recorder = parse(recorderBytes);
  requireEvidence(record(status) && record(recorder) && typeof status.taskId === 'string' &&
    status.taskId.trim() !== '' && status.taskId === recorder.taskId, 'uncorrelated-task');
  const differences = {};
  for (const [part, observed] of [['status', status], ['recorder', recorder]]) {
    const { taskId, ...body } = observed;
    if (!equal(body, expected[part])) {
      differences[part + '-difference'] = 1;
      for (const key of ['effects', 'before', 'after', 'outcome', 'clarification', 'plannerTurns']) {
        if (!equal(body[key], expected[part][key])) differences[part + '-' + key] = 1;
      }
    }
  }
  return { statusDigest: sha256(statusBytes), recorderDigest: sha256(recorderBytes), differences };
}

function main([mode, source, ...args]) {
  const arity = { inventory: 0, inputs: 0, compare: 1, effects: 3, trace: 3 };
  requireEvidence(source && Object.hasOwn(arity, mode) && args.length === arity[mode], 'invalid-arguments');
  let report;
  if (mode === 'trace') {
    const contract = read(source, 1024 * 1024);
    requireEvidence(sha256(contract) === args[0], 'unapproved-contract');
    report = { contractDigest: args[0], ...effects(parse(contract), args[1], args[2]) };
  } else {
    const corpus = original(source);
    if (mode === 'inputs') return emit(inputs(corpus));
    if (mode === 'inventory') return emit({ scope: 'inventory-only', ...corpus.inventory });
    if (mode === 'compare') {
      report = compare(corpus, args[0]);
    } else {
      const [profile, status, recorder] = args;
      requireEvidence(Object.hasOwn(corpus.manifest.effects, profile), 'unsupported-profile');
      report = { ...corpus.inventory, profile, ...effects(corpus.manifest.effects[profile], status, recorder) };
    }
  }
  const matched = Object.keys(report.differences).length === 0;
  emit({ schemaVersion: 1, scope: mode, matched, ...report });
  process.exitCode = matched ? 0 : 1;
}

try {
  main(process.argv.slice(2));
} catch (error) {
  emit({ schemaVersion: 1, incomplete: true, reason: error instanceof Incomplete ? error.message : 'unreadable-input' });
  process.exitCode = 2;
}
