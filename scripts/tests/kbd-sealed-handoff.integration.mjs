import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash, generateKeyPairSync } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  canonical, disposition, fixture, NAMESPACE, step, surface,
} from './lib/kbd-phase-closure-adapter.mjs';

const [, , binaryFlag, binaryPath, caseFlag, selected] = process.argv;
assert.equal(binaryFlag, '--binary');
assert.equal(caseFlag, '--case');
assert.ok(['accepted', 'denied'].includes(selected), 'choose accepted or denied');

const binary = fs.realpathSync(binaryPath);
const root = process.cwd();
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-sealed-handoff-')));
const approver = 'operator@kbd.test';
const handoffPath = 'handoffs/parent-evidence.md';
const reflectionPath = 'reflection.md';
const reflectHandoffPath = 'handoffs/reflect.handoff.json';
const decisionId = 'reviewed-fixture-handoff';
const receipt = { scenario: 'SEAL-001', case: selected, operations: [] };
const commandTimeout = 45_000;

const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const fileHash = file => digest(fs.readFileSync(file));
const objectHash = value => digest(canonical(value));
const write = (file, bytes) => fs.writeFileSync(file, bytes, { mode: 0o600 });

function cli(ctx, args, env = ctx.env) {
  return spawnSync(binary, ['kbd', '--path', ctx.project, ...args], {
    cwd: ctx.project, env, encoding: 'utf8', timeout: commandTimeout, maxBuffer: 8 * 1024 * 1024,
  });
}

function requireSuccess(result, operation) {
  assert.ifError(result.error);
  assert.equal(result.status ?? result.exit, 0, `${operation}: ${result.stderr}`);
  return result.stdout;
}

function successful(ctx, args, env) {
  return requireSuccess(cli(ctx, args, env), args.slice(0, 3).join(' '));
}

function status(ctx, env) {
  return JSON.parse(successful(ctx, ['status', '--json'], env));
}

function audit(ctx, env) {
  return JSON.parse(successful(ctx, ['audit', '--json'], env));
}

function snapshot(ctx, env) {
  const state = status(ctx, env);
  return {
    revision: state.revision,
    phases: state.phases,
    activePath: state.activePath,
    obligations: state.boundaryObligations ?? {},
    closures: state.phaseClosure,
    implementation: state.completion.implementation,
    state,
  };
}

function withoutRuntimeState(view) {
  const { state, ...ledger } = view;
  return ledger;
}

function keyForNonOperator(ctx) {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const publicBytes = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
  const privateBytes = Buffer.from(privateKey.export({ format: 'jwk' }).d, 'base64url');
  const keyId = `ed25519:${digest(publicBytes)}`;
  const keyFile = path.join(ctx.base, 'non-operator-device.json');
  write(keyFile, JSON.stringify({ schemaVersion: '1', keyId, privateKey: privateBytes.toString('base64') }));
  successful(ctx, ['device', 'enroll', '--command-id', 'enroll-non-operator',
    '--device-id', 'fixture-non-operator', '--public-key', publicBytes.toString('base64')]);
  return { ...ctx.env, PROMETHEUS_DEVICE_KEY_FILE: keyFile };
}

async function sealedProject() {
  const ctx = fixture(scratch, selected, binary);
  ctx.surface = surface('source', root, { sourceLayout: true });
  successful(ctx, ['change', 'register', '--phase', ctx.phase, '--id', 'C2',
    '--command-id', 'unrelated-change', '--title', 'Unrelated work']);
  successful(ctx, ['task', 'register', '--phase', ctx.phase, '--change', 'C2', '--id', 'T2',
    '--command-id', 'unrelated-task', '--title', 'Unrelated task']);
  if (selected === 'denied') ctx.nonOperatorEnv = keyForNonOperator(ctx);
  requireSuccess(await step(ctx, { op: 'adopt' }), 'adopt fixture contract');
  await step(ctx, { op: 'evidence', args: { statuses: { 'CS-1': 'PASS', 'CS-2': 'PASS' } } });
  requireSuccess(await step(ctx, { op: 'cli-close', args: { disposition: 'pass' } }), 'close fixture phase');

  const closed = disposition(ctx).closure;
  assert.equal(closed.disposition, 'pass');
  assert.equal(closed.evidenceDigest, fileHash(path.join(ctx.phaseDir, 'boundary-results.json')));

  fs.mkdirSync(path.join(ctx.phaseDir, 'handoffs'));
  write(path.join(ctx.phaseDir, handoffPath), 'Focused proof delivered to the parent.\n');
  write(path.join(ctx.phaseDir, reflectHandoffPath), JSON.stringify({
    stage: 'reflect', completedAt: '2026-11-29T22:00:00Z', skipped: false,
    outputs: [handoffPath, reflectionPath],
  }));
  successful(ctx, ['decision', 'record', '--command-id', 'review-fixture-handoff',
    '--id', decisionId, '--summary', 'Review confirmed the exact task C1/T1 was delivered after closure.']);
  return { ctx, closed };
}

function approval(ctx, before, closure, commandId) {
  function artifact(relative) {
    return { path: relative, sha256: fileHash(path.join(ctx.phaseDir, relative)) };
  }
  return {
    schemaVersion: '1', kind: 'kbd.task-handoff-approval', approver,
    purpose: 'reconcile-delivered-post-closure-handoff',
    projectId: before.state.projectId, runId: before.state.runId,
    phaseId: ctx.phase, changeId: 'C1', taskId: 'T1', commandId, expectedRevision: before.revision,
    taskDigest: objectHash(before.phases[ctx.phase].changes.C1.tasks.T1),
    closureKey: closure.closureKey, contractDigest: closure.contractDigest, evidenceDigest: closure.evidenceDigest,
    decisionId, decisionDigest: objectHash(before.state.decisions[decisionId]),
    handoff: artifact(handoffPath), reflectHandoff: artifact(reflectHandoffPath), reflection: artifact(reflectionPath),
  };
}

function sign(ctx, manifest, name = manifest.commandId, key = ctx.keys.operator) {
  const file = path.join(ctx.base, `${name}.json`);
  write(file, `${canonical(manifest)}\n`);
  requireSuccess(spawnSync('ssh-keygen', ['-q', '-Y', 'sign', '-f', key, '-n', NAMESPACE, file],
    { env: ctx.env, encoding: 'utf8', timeout: commandTimeout }), 'sign fixture approval');
  return { file, signature: `${file}.sig` };
}

function reconciliationArgs(ctx, commandId, signed, change = 'C1', task = 'T1') {
  return ['task', 'reconcile-completed', '--command-id', commandId, '--phase', ctx.phase,
    '--change', change, '--id', task, '--approval', signed.file, '--signature', signed.signature];
}

function verifyDetached(ctx, signed) {
  const allowed = path.join(ctx.env.XDG_CONFIG_HOME, 'prometheus/kbd-scope-allowed-signers');
  requireSuccess(spawnSync('ssh-keygen', ['-Y', 'verify', '-f', allowed, '-I', approver,
    '-n', NAMESPACE, '-s', signed.signature], {
    env: ctx.env, input: fs.readFileSync(signed.file), encoding: 'utf8', timeout: commandTimeout,
  }), 'verify independent detached signature');
}

function assertDenied(ctx, label, args, reason, env) {
  const before = snapshot(ctx);
  const events = audit(ctx);
  const started = performance.now();
  const result = cli(ctx, args, env);
  const elapsedMs = Math.round(performance.now() - started);
  assert.ifError(result.error);
  assert.notEqual(result.status, 0, `${label} changed state`);
  assert.match(result.stderr + result.stdout, reason, label);
  assert.deepEqual(withoutRuntimeState(snapshot(ctx)), withoutRuntimeState(before), label);
  assert.deepEqual(audit(ctx), events, label);
  receipt.operations.push({ operation: label, exit: result.status, reason: result.stderr.trim(), revision: before.revision, elapsedMs });
}

function commit(ctx, manifest, signed) {
  const args = reconciliationArgs(ctx, manifest.commandId, signed);
  const result = JSON.parse(successful(ctx, args));
  assert.equal(result.duplicate, false);
  assert.equal(result.committedRevision, manifest.expectedRevision + 1);
  return { args, revision: result.committedRevision };
}

function replayFromJournal(ctx, state) {
  const storage = path.join(ctx.env.PROMETHEUS_DATA_DIR, 'prometheus/kbd');
  const replayData = path.join(ctx.base, 'replay-data');
  const fixtureRelative = path.join('projects', state.projectId, 'replicas', state.replicaView.replicaId, 'events.jsonl');
  const replayRoot = path.join(replayData, 'prometheus/kbd');
  fs.mkdirSync(path.dirname(path.join(replayRoot, fixtureRelative)), { recursive: true });
  fs.copyFileSync(path.join(storage, 'registry.json'), path.join(replayRoot, 'registry.json'));
  fs.copyFileSync(path.join(storage, fixtureRelative), path.join(replayRoot, fixtureRelative));

  const derived = path.join(ctx.project, '.kbd-orchestrator');
  fs.rmSync(derived, { recursive: true });
  fs.mkdirSync(derived);
  const env = { ...ctx.env, PROMETHEUS_DATA_DIR: replayData };
  delete env.PROMETHEUS_DEVICE_KEY_FILE;
  return { snapshot: snapshot(ctx, env), audit: audit(ctx, env) };
}

async function accepted() {
  const { ctx, closed } = await sealedProject();
  const before = snapshot(ctx);
  const events = audit(ctx);
  assert.equal(before.phases[ctx.phase].changes.C1.tasks.T1.status, 'pending');
  const manifest = approval(ctx, before, closed, 'reconcile-delivered-task');
  const signed = sign(ctx, manifest);
  verifyDetached(ctx, signed);
  const { args, revision } = commit(ctx, manifest, signed);

  const expected = structuredClone(withoutRuntimeState(before));
  expected.revision = revision;
  const change = expected.phases[ctx.phase].changes.C1;
  change.tasks.T1.status = 'complete';
  change.status = 'complete';
  change.implementationStatus = 'complete';
  expected.implementation.completed += 1;
  expected.implementation.status = 'in_progress';
  const after = snapshot(ctx);
  assert.deepEqual(withoutRuntimeState(after), expected);
  assert.deepEqual(disposition(ctx).closure, closed);
  const updatedAudit = audit(ctx);
  assert.deepEqual(updatedAudit.slice(0, -1), events);
  const event = updatedAudit.at(-1);
  assert.equal(event.kind.type, 'task_handoff_reconciled');
  assert.equal(event.commandId, manifest.commandId);
  assert.equal(event.expectedRevision, before.revision);
  assert.equal(event.actor.kind, 'operator');
  assert.ok(before.state.operatorKeyIds.includes(event.signerKeyId));
  assert.ok(event.signature);
  assert.equal(event.kind.payload.proof.manifestSha256, objectHash(manifest));
  assert.equal(event.kind.payload.proof.signature, fs.readFileSync(signed.signature, 'utf8'));

  const retry = JSON.parse(successful(ctx, args));
  assert.equal(retry.duplicate, true);
  assert.equal(retry.committedRevision, revision);
  assert.deepEqual(audit(ctx), updatedAudit);

  fs.rmSync(signed.file);
  fs.rmSync(signed.signature);
  const replay = replayFromJournal(ctx, after.state);
  assert.deepEqual(withoutRuntimeState(replay.snapshot), expected);
  assert.deepEqual(replay.audit, updatedAudit);
  receipt.operations.push({
    operation: 'accepted and reconstructed journal',
    originalRevision: before.revision, committedRevision: revision,
    eventsAdded: updatedAudit.length - events.length, eventId: event.eventId,
    enrolledSigner: event.signerKeyId.slice(0, 20), proofSha256: event.kind.payload.proof.manifestSha256,
    closureKey: closed.closureKey, implementationBefore: before.implementation,
    implementationAfter: after.implementation, duplicateRevision: retry.committedRevision,
    replayRevision: replay.snapshot.revision,
  });
}

async function denied() {
  const { ctx, closed } = await sealedProject();
  const before = snapshot(ctx);
  const manifest = approval(ctx, before, closed, 'reconcile-for-controls');
  const signed = sign(ctx, manifest);
  const args = reconciliationArgs(ctx, manifest.commandId, signed);
  assertDenied(ctx, 'different pending task',
    reconciliationArgs(ctx, manifest.commandId, signed, 'C2', 'T2'), /targets a different task/);

  const handoff = path.join(ctx.phaseDir, handoffPath);
  const original = fs.readFileSync(handoff);
  write(handoff, 'Different bytes from the signed evidence.\n');
  try {
    assertDenied(ctx, 'changed handoff bytes', args, /reviewed evidence bytes changed/);
  } finally {
    write(handoff, original);
  }

  const outside = path.join(ctx.base, 'same-bytes-outside-phase.md');
  write(outside, original);
  fs.unlinkSync(handoff);
  try {
    fs.symlinkSync(outside, handoff);
    assertDenied(ctx, 'outside symlink to byte-identical evidence', args, /non-symlink regular file/);
  } finally {
    fs.rmSync(handoff, { force: true });
    write(handoff, original);
  }

  fs.unlinkSync(handoff);
  try {
    requireSuccess(spawnSync('mkfifo', [handoff], { env: ctx.env, encoding: 'utf8', timeout: commandTimeout }),
      'create disposable FIFO instead of the approved regular handoff');
    assertDenied(ctx, 'nonregular handoff file', args, /non-symlink regular file/);
  } finally {
    fs.rmSync(handoff, { force: true });
    write(handoff, original);
  }

  assertDenied(ctx, 'enrolled non-operator device', args, /not the journal's active enrolled operator/, ctx.nonOperatorEnv);
  const invalid = sign(ctx, { ...manifest, commandId: 'wrong-signature' }, 'wrong-signature', ctx.keys.intruder);
  assertDenied(ctx, 'wrong detached signer', reconciliationArgs(ctx, 'wrong-signature', invalid), /SSH signature verification failed/);

  const wrongClosure = sign(ctx, { ...manifest, commandId: 'wrong-closure', closureKey: '0'.repeat(64) });
  assertDenied(ctx, 'signed wrong closure', reconciliationArgs(ctx, 'wrong-closure', wrongClosure), /does not match the passing closure/);
  const stale = sign(ctx, { ...manifest, commandId: 'stale-revision', expectedRevision: before.revision - 1 });
  assertDenied(ctx, 'signed stale revision', reconciliationArgs(ctx, 'stale-revision', stale), /expected revision .* current revision/);
  assertDenied(ctx, 'ordinary reopen', ['task', 'transition', '--command-id', 'ordinary-reopen',
    '--phase', ctx.phase, '--change', 'C1', '--id', 'T1', '--status', 'in-progress'], /closed phase is immutable/);

  const { revision } = commit(ctx, manifest, signed);
  const altered = sign(ctx, { ...manifest, expectedRevision: revision }, 'different-duplicate');
  assertDenied(ctx, 'committed ID with different approval', reconciliationArgs(ctx, manifest.commandId, altered),
    /already used for different task reconciliation content/);
  assertDenied(ctx, 'duplicate without operator authority', args, /not the journal's active enrolled operator/, ctx.nonOperatorEnv);
}

try {
  receipt.binary = { path: binary, sha256: fileHash(binary) };
  receipt.runner = 'scripts/tests/kbd-sealed-handoff.integration.mjs';
  receipt.runnerSha256 = fileHash(path.join(root, receipt.runner));
  await (selected === 'accepted' ? accepted() : denied());
} finally {
  fs.rmSync(scratch, { recursive: true, force: true });
  assert.equal(fs.existsSync(scratch), false, 'failed to retire disposable root');
  receipt.cleanup = 'disposable root removed';
  console.log(JSON.stringify(receipt, null, 2));
}
