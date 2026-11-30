import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';

const schema = 'kbd.uar-journal-readback/v1';
const scenarioId = 'UAR-READ-001';
const common = ['case', 'receipt', 'expected-event-id'];
const liveOptions = [
  'binary', 'legacy-binary', 'legacy-sha256', 'project', 'expected-revision',
  'expected-plan-revision', 'expected-active-phase', 'expected-completed', 'expected-total',
  'expected-event-revision', 'expected-event-hash', 'expected-proof-sha256',
  'task-phase', 'task-change', 'task-id',
];
const digest = input => createHash('sha256').update(input).digest('hex');
const jsonDigest = input => digest(canonical(input));
const executableDigest = binary => digest(fs.readFileSync(binary));

function requireEqual(actual, expected, field) {
  if (actual !== expected) throw new Error('UAR journal comparison failed for ' + field);
}

function matchEventIdentity(event, id) {
  requireEqual(event.id, id, 'signed event ID');
}

function integer(text, option) {
  assert.match(text, /^(0|[1-9][0-9]*)$/, 'Expected a nonnegative integer for ' + option);
  const value = Number(text);
  assert.ok(Number.isSafeInteger(value), 'Unsafe integer for ' + option);
  return value;
}

function parseJson(text, field) {
  try {
    return JSON.parse(text);
  } catch {
    throw new Error('Invalid JSON for ' + field);
  }
}

function readNative(binary, project, action) {
  const args = ['kbd', '--path', project, action, '--json'];
  const result = spawnSync(binary, args, {
    env: { ...process.env, PROMETHEUS_KBD_CONTROL_PLANE: '0' },
    encoding: 'utf8', timeout: 60_000, maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error || result.status !== 0) {
    throw new Error('Native local ' + action + ' did not complete successfully');
  }
  return parseJson(result.stdout, 'native local ' + action);
}

function summarize(binary, project, expected) {
  const state = readNative(binary, project, 'status');
  requireEqual(state.readSource, 'local', 'reader source');
  requireEqual(state.revision, expected.revision, 'project revision');
  requireEqual(state.planRevision, expected.planRevision, 'plan revision');
  requireEqual(state.activePath?.phaseId, expected.activePhase, 'active phase');
  assert.ok(state.projectId && state.runId && state.phases, 'Native status omits canonical identity or inventory');

  const completion = state.completion?.implementation;
  requireEqual(completion?.completed, expected.completed, 'implementation completed');
  requireEqual(completion?.total, expected.total, 'implementation total');
  const { phaseId, changeId, taskId } = expected.task;
  const task = state.phases[phaseId]?.changes?.[changeId]?.tasks?.[taskId];
  requireEqual(task?.id, taskId, 'reconciled task identity');
  requireEqual(task.status, 'complete', 'reconciled task status');
  const closure = state.phaseClosure?.phases?.[phaseId]?.terminal;
  requireEqual(closure?.disposition, 'pass', 'sealed task phase disposition');
  assert.ok(closure.closureKey, 'Native status omits the sealed phase closure key');

  const audit = readNative(binary, project, 'audit');
  assert.ok(Array.isArray(audit), 'Native audit did not return the ordered events');
  const reconciled = audit.filter(event => event.eventId === expected.event.id);
  requireEqual(reconciled.length, 1, 'count of matching signed events');
  const [event] = reconciled;
  matchEventIdentity({ id: event.eventId }, expected.event.id);
  requireEqual(event.kind?.type, 'task_handoff_reconciled', 'event type');
  requireEqual(event.revision, expected.event.revision, 'event revision');
  requireEqual(event.integrityHash, expected.event.hash, 'event integrity hash');
  requireEqual(event.projectId, state.projectId, 'event project');
  requireEqual(event.runId, state.runId, 'event run');
  assert.ok(event.signature && event.signerKeyId, 'Original event has no enrolled signature evidence');

  const proof = event.kind.payload?.proof;
  requireEqual(proof?.manifestSha256, expected.event.proofSha256, 'original proof hash');
  requireEqual(digest(proof.manifestRaw), proof.manifestSha256, 'original proof bytes');
  const manifest = parseJson(proof.manifestRaw, 'original signed proof');
  requireEqual(manifest.phaseId, phaseId, 'original proof phase');
  requireEqual(manifest.changeId, changeId, 'original proof change');
  requireEqual(manifest.taskId, taskId, 'original proof task');
  requireEqual(manifest.closureKey, closure.closureKey, 'original proof sealed closure');

  return {
    projectId: state.projectId,
    runId: state.runId,
    revision: state.revision,
    planRevision: state.planRevision,
    activePhase: state.activePath.phaseId,
    activePathSha256: jsonDigest(state.activePath),
    inventorySha256: jsonDigest(state.phases),
    signedAuditSha256: jsonDigest(audit),
    auditEventCount: audit.length,
    completion: { completed: completion.completed, total: completion.total },
    task: { ...expected.task, status: task.status, sha256: jsonDigest(task) },
    closure: { key: closure.closureKey, sha256: jsonDigest(closure) },
    event: { id: event.eventId, revision: event.revision, hash: event.integrityHash,
      proofSha256: proof.manifestSha256 },
  };
}

const { values } = parseArgs({
  options: Object.fromEntries([...common, ...liveOptions].map(name => [name, { type: 'string' }])),
});
assert.ok(values.case === 'accepted' || values.case === 'denied', 'Choose accepted or denied');
const required = values.case === 'accepted' ? [...common, ...liveOptions] : common;
assert.ok(required.every(name => values[name]) && Object.keys(values).length === required.length,
  'Supply only the required options for the selected case');
assert.ok(path.isAbsolute(values.receipt), 'The evidence path must be absolute');

if (values.case === 'denied') {
  const stat = fs.lstatSync(values.receipt);
  assert.ok(stat.isFile() && (stat.mode & 0o077) === 0, 'Require the private accepted receipt');
  const receipt = JSON.parse(fs.readFileSync(values.receipt, 'utf8'));
  requireEqual(receipt.schema, schema, 'receipt schema');
  requireEqual(receipt.scenarioId, scenarioId, 'receipt scenario');
  requireEqual(receipt.case, 'accepted', 'receipt case');
  requireEqual(receipt.status, 'PASS', 'receipt status');
  requireEqual(jsonDigest(receipt.observation), receipt.comparisonSha256, 'receipt content digest');
  assert.throws(() => matchEventIdentity(receipt.observation.event, values['expected-event-id']),
    /UAR journal comparison failed for signed event ID/);
  console.log(JSON.stringify({
    schema, scenarioId, case: 'denied', status: 'PASS', candidateSha256: receipt.candidateSha256,
    comparisonSha256: receipt.comparisonSha256, rejected: 'signed event ID', liveReads: 0,
  }));
} else {
  const expected = {
    revision: integer(values['expected-revision'], 'expected-revision'),
    planRevision: integer(values['expected-plan-revision'], 'expected-plan-revision'),
    activePhase: values['expected-active-phase'],
    completed: integer(values['expected-completed'], 'expected-completed'),
    total: integer(values['expected-total'], 'expected-total'),
    event: {
      id: values['expected-event-id'],
      revision: integer(values['expected-event-revision'], 'expected-event-revision'),
      hash: values['expected-event-hash'], proofSha256: values['expected-proof-sha256'],
    },
    task: { phaseId: values['task-phase'], changeId: values['task-change'], taskId: values['task-id'] },
  };
  const project = fs.realpathSync(values.project);
  const binary = fs.realpathSync(values.binary);
  const legacy = fs.realpathSync(values['legacy-binary']);
  const candidateSha256 = executableDigest(binary);
  const legacySha256 = executableDigest(legacy);
  requireEqual(legacySha256, values['legacy-sha256'], 'saved reader executable digest');
  assert.notEqual(candidateSha256, legacySha256, 'The replacement must be the changed candidate');
  assert.ok(binary.startsWith(fs.realpathSync(process.cwd()) + path.sep), 'Candidate must be in the admitted worktree');

  const before = summarize(legacy, project, expected);
  const candidate = summarize(binary, project, expected);
  const after = summarize(legacy, project, expected);
  const comparisonSha256 = jsonDigest(before);
  requireEqual(jsonDigest(after), comparisonSha256, 'old reader baseline after the comparison');
  requireEqual(jsonDigest(candidate), comparisonSha256, 'candidate journal and work state');
  requireEqual(executableDigest(legacy), legacySha256, 'old reader digest after comparison');
  requireEqual(executableDigest(binary), candidateSha256, 'candidate digest after comparison');

  const receipt = {
    schema, scenarioId, case: 'accepted', status: 'PASS', candidateSha256, legacySha256,
    comparisonSha256, observation: candidate,
    readOrder: ['legacy status and audit', 'candidate status and audit', 'legacy status and audit'],
  };
  const output = JSON.stringify(receipt);
  fs.writeFileSync(values.receipt, output + '\n', { flag: 'wx', mode: 0o600 });
  console.log(output);
}
