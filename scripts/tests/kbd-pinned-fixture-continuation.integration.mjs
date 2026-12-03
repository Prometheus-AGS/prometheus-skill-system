#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values: { binary: supplied, mode } } = parseArgs({
  options: { binary: { type: 'string' }, mode: { type: 'string' } },
});
assert.ok(supplied && ['accepted', 'denied'].includes(mode), 'requires --mode accepted|denied --binary PATH');
const binary = fs.realpathSync(supplied);
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-pinned-fixture-')));
const suite = proofSuite({ root, binary, scratch });
const scenario = 'PINNED-FIXTURE-01';
const fixture = 'target/packets/fixture-set.json';
const launcher = 'scripts/packet.launch.mjs';
const diagnostic = 'scripts/support/packet-venue-inputs.mjs';
const reader = 'scripts/support/packet-reader.mjs';
const candidate = 'candidate.json';
const message = 'Independent vector row disagrees with the indexed upload';
const labelledMessage = '`' + message + "; ${fixtureId}: ${searchResult.content !== text ? 'content' : searchResult.metadata.ingestion_generation !== job.generation ? 'ingestion_generation' : searchResult.metadata.index !== 0 ? 'index' : ''}`";
const originalPredicate = `import assert from 'node:assert/strict';
export function verify(sources, { fixtureId, text, job }) {
  const matches = sources.filter(row => row.documentId === fixtureId);
  assert.equal(matches.length, 1, 'The known upload must be independently retrievable');
  const [searchResult] = matches;
  assert.ok(searchResult.content === text && searchResult.metadata.ingestion_generation === job.generation
    && searchResult.metadata.index === 0, '${message}');
}
`;
const improvedPredicate = originalPredicate.replace(`'${message}'`, labelledMessage);
const readerSource = digest => `import { strictEqual as equal } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
export function inspect(executable, project) {
  equal(hash(readFileSync(executable)), '${digest}', 'The qualified KBD executable changed');
  return JSON.parse(execFileSync(executable, ['kbd', '--path', project, 'validation', 'inspect'], { encoding: 'utf8' }));
}
`;
const launchSource = `import assert from 'node:assert/strict';
import fs from 'node:fs';
import { verify } from './support/packet-venue-inputs.mjs';
import { inspect } from './support/packet-reader.mjs';
const load = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const step = process.argv[2];
fs.appendFileSync(process.env.STARTS, JSON.stringify({ step, cwd: process.cwd(), pid: process.pid }) + '\\n');
const config = load(process.env.FIXTURE_SET);
const state = inspect(process.env.READER, process.env.PROJECT);
assert.equal(state.validationFreeze.membershipSha256, config.membershipSha256);
assert.equal(Object.values(state.activeGates).length, 1);
assert.deepEqual(load('candidate.json'), config.candidate);
if (step === 'case') {
  fs.writeFileSync(process.env.LEASE, String(process.pid), { flag: 'wx' });
  verify(load(process.env.READBACK), config.source);
} else {
  assert.equal(step, 'control');
  for (const [name, expected] of [['CONTROL_READBACK', 'index'], ['MISSING_METADATA_READBACK', 'content']]) {
    assert.throws(() => verify(load(process.env[name]), config.source),
      error => error.code === 'ERR_ASSERTION' && error.message ===
        'Independent vector row disagrees with the indexed upload; ' + config.source.fixtureId + ': ' + expected);
    console.log(JSON.stringify({ fixtureId: config.source.fixtureId, rejectedField: expected }));
  }
}
`;
const write = (base, name, bytes) => {
  const file = path.join(base, name);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, bytes, { mode: 0o600, flag: 'wx' });
};
const flags = signed => ['--authorization', signed.authorization, '--signature', signed.signature];
const scope = (id, position) => `focused:${id}:${position}`;
const receipt = (state, id, position) => state.latestGateReceipts[`integration:${scope(id, position)}`];
const digests = files => Object.fromEntries(Object.entries(files).map(([name, bytes]) => [name, suite.hash(bytes)]));

function evidenceStore(ctx, directory) {
  const captures = {};
  function read(name) {
    const file = path.join(directory, name);
    const bytes = fs.readFileSync(path.join(ctx.project, file), 'utf8');
    captures[file] = bytes;
    return { path: file, sha256: suite.hash(bytes) };
  }
  function retain(name, value) {
    const bytes = typeof value === 'string' ? value : JSON.stringify(value) + '\n';
    write(ctx.project, path.join(directory, name), bytes);
    return read(name);
  }
  return { captures, read, retain };
}

function retireProcess(start) {
  assert.ok(Number.isSafeInteger(start.pid) && start.pid > 0, 'child recorder must identify a PID');
  assert.throws(() => process.kill(start.pid, 0), { code: 'ESRCH' });
  return { resourceId: 'process-' + start.pid, observed: 'retired', pid: start.pid, signalResult: 'ESRCH' };
}

function retireCase(start, lease) {
  assert.equal(start.step, 'case');
  assert.equal(Number(fs.readFileSync(lease, 'utf8')), start.pid);
  const processObservation = retireProcess(start);
  fs.unlinkSync(lease);
  assert.throws(() => fs.lstatSync(lease), { code: 'ENOENT' });
  return [processObservation, { resourceId: lease, observed: 'retired', ownerPid: start.pid, lstatResult: 'ENOENT' }];
}

function retainSettlement(files, lineage, observations) {
  const resources = observations.map((observation, index) => ({
    resourceId: observation.resourceId, observed: observation.observed,
    evidence: files.retain('host-observation-' + index + '.json', observation),
  }));
  const independentReview = files.retain('independent-inventory.json', {
    kind: 'kbd.independent-resource-inventory/v1', ...lineage, resources,
  });
  const dispositionBody = { kind: 'kbd.resource-disposition/v1', ...lineage,
    resources: observations.map(row => ({ resourceId: row.resourceId, decision: 'retired' })) };
  const disposition = files.retain('disposition.json', dispositionBody);
  const settlementBody = { kind: 'kbd.independent-resource-settlement/v1', ...lineage, independentReview, disposition, resources };
  return { settlement: files.retain('settlement.json', settlementBody), dispositionBody, settlementBody };
}

function readPredecessor(ctx, originalId, failed, starts, lease) {
  const directory = path.relative(ctx.project, path.join(ctx.phaseDir, 'evidence/items', scenario, 'focused-' + originalId));
  const files = evidenceStore(ctx, directory);
  const attempt = files.read('attempt.json');
  const body = JSON.parse(files.captures[attempt.path]);
  assert.equal(body.commands.length, 1);
  const [record] = body.commands;
  assert.equal(record.gateId, failed.gateId);
  assert.equal(record.exitCode, failed.exitCode);
  assert.equal(record.outcome, 'failed');
  assert.ok(record.runnerExit > 0);
  for (const stream of ['stdout', 'stderr']) {
    const pin = files.read(record[stream].path);
    assert.equal(pin.sha256, record[stream].sha256);
    if (stream === 'stderr') assert.ok(files.captures[pin.path].includes(message));
  }
  assert.equal(starts.length, 1);
  const observations = retireCase(starts[0], lease);
  const lineage = { originalGrantSha256: originalId, failedGateId: failed.gateId, predecessorAttemptSha256: attempt.sha256 };
  return { ...files, attempt, body, lineage, observations, ...retainSettlement(files, lineage, observations) };
}

function copyAttempt(ctx, sourceEvidence) {
  // Preserve every public identity and re-pin the changed capture and its dependent evidence.
  const files = evidenceStore(ctx, path.join('copied-evidence', path.dirname(sourceEvidence.attempt.path)));
  const body = structuredClone(sourceEvidence.body);
  const directory = path.dirname(sourceEvidence.attempt.path);
  for (const stream of ['stdout', 'stderr']) {
    const capture = body.commands[0][stream];
    const bytes = sourceEvidence.captures[path.join(directory, capture.path)];
    const copy = files.retain(capture.path, stream === 'stderr' ? bytes + 'Copied capture.\n' : bytes);
    capture.sha256 = copy.sha256;
  }
  const attempt = files.retain('attempt.json', body);
  assert.notEqual(attempt.sha256, sourceEvidence.attempt.sha256);
  const lineage = { ...sourceEvidence.lineage, predecessorAttemptSha256: attempt.sha256 };
  const { settlement } = retainSettlement(files, lineage, sourceEvidence.observations);
  return { predecessorAttempt: attempt, settlement };
}

// These bounded facts survive scratch cleanup in the outer B5 stderr on an unexpected failure.
// Grant manifests, environments, keys, raw assertion payloads and local paths are excluded.
const diagnosticState = { mode, operation: 'prepare', recent: [], receipts: [], starts: [] };
function observe(operation, result) {
  diagnosticState.operation = operation;
  const reason = (result.stderr ?? '').split('\n').find(line => line.startsWith('Error:') || line.startsWith('AssertionError'));
  const known = ['gate failed', 'predecessor', 'immutable', 'spent', 'canonical item ledger', 'independent inventory',
    'unsettled', 'digest', 'settled failure', 'only the error message', 'only the checked verifier', 'already-pinned', 'invalid pinned fixture'];
  diagnosticState.recent.push({ operation, status: result.status, reason: known.find(word => reason?.includes(word)) ?? null,
    stdoutSha256: suite.hash(result.stdout ?? ''), stderrSha256: suite.hash(result.stderr ?? '') });
  if (diagnosticState.recent.length > 5) diagnosticState.recent.shift();
  return result;
}

try {
  const ctx = suite.make(mode);
  const bin = path.join(ctx.base, 'bin');
  fs.mkdirSync(bin);
  fs.symlinkSync(suite.node, path.join(bin, 'node'));
  fs.symlinkSync(binary, path.join(bin, 'prometheus'));
  assert.equal(fs.realpathSync(path.join(bin, 'prometheus')), binary);
  ctx.env.PATH = bin + path.delimiter + ctx.env.PATH;
  for (const [resource, args] of [['change', ['--id', 'C1']], ['task', ['--change', 'C1', '--id', 'T1']]]) {
    suite.success(ctx.cli([resource, 'transition', '--phase', ctx.phase, '--command-id', 'start-' + resource,
      ...args, '--status', 'in-progress']), 'start ' + resource);
  }
  const commands = [['case', 'scenario'], ['control', 'negativeControl']].map(([id, kind]) => ({
    id, kind, argv: [path.basename(suite.node), launcher, id], scenarioIds: [scenario],
  }));
  await ctx.adopt(ctx.contract({ scenarios: [ctx.scenario(scenario, 'C1/T1', 'control')], commands }));
  const { binding } = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  suite.success(ctx.cli(['validation', 'freeze', '--membership-sha256', membershipSha256, '--reason',
    'Qualify one original fixture and its dependent control.']), 'freeze');
  const original = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'original-')));
  const next = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'next-')));
  const source = { fixtureId: 'document-' + mode, text: 'known uploaded text', job: { generation: 7 } };
  const product = { name: 'disposable-vector-reader', version: 1 };
  const snapshot = index => JSON.stringify([{ documentId: source.fixtureId, content: source.text,
    metadata: { ingestion_generation: source.job.generation, index } }]);
  const sourcePath = path.join(ctx.base, 'active-readback.json');
  write(ctx.base, 'previous-readback.json', snapshot(3));
  write(ctx.base, 'retry-readback.json', snapshot(mode === 'accepted' ? 0 : 3));
  write(ctx.base, 'missing-metadata.json', JSON.stringify([{ documentId: source.fixtureId, content: 'different text' }]));
  fs.symlinkSync(path.join(ctx.base, 'previous-readback.json'), sourcePath);
  // The original checked reader forwards to the real native CLI. The retry checks that CLI directly.
  const readerPath = path.join(ctx.base, 'active-reader');
  const forward = '#!/bin/sh\nexec "$NATIVE_CLI" "$@"\n';
  write(ctx.base, 'previous-reader', forward);
  fs.chmodSync(path.join(ctx.base, 'previous-reader'), 0o700);
  fs.symlinkSync(path.join(ctx.base, 'previous-reader'), readerPath);
  const qualified = suite.hash(fs.readFileSync(binary));
  const previous = suite.hash(forward);
  const priorFiles = { [launcher]: launchSource, [diagnostic]: originalPredicate, [reader]: readerSource(previous),
    [fixture]: JSON.stringify({ membershipSha256, candidate: product, source }), [candidate]: JSON.stringify(product) };
  const nextFiles = { ...priorFiles, [diagnostic]: improvedPredicate, [reader]: readerSource(qualified) };
  for (const [directory, files] of [[original, priorFiles], [next, nextFiles]]) {
    for (const [name, bytes] of Object.entries(files)) write(directory, name, bytes);
  }
  const starts = path.join(ctx.base, 'starts.ndjson');
  const lease = path.join(ctx.base, 'case.lease');
  const launches = () => fs.readFileSync(starts, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  const env = { ...ctx.env, NATIVE_CLI: binary, READER: readerPath, PROJECT: ctx.project, FIXTURE_SET: fixture,
    STARTS: starts, LEASE: lease, READBACK: sourcePath, MISSING_METADATA_READBACK: path.join(ctx.base, 'missing-metadata.json'), CONTROL_READBACK: path.join(ctx.base, 'previous-readback.json') };
  const grant = { kind: 'kbd.focused-grant/v1', projectId, runId, phaseId: ctx.phase, planRevision,
    contractDigest: binding.contractDigest, scenarioId: scenario, scenarioDigest: binding.scenarioDigests[scenario],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: 'original', preparedRoot: original,
    inputDigests: digests(priorFiles), steps: commands.map(cmd => ({ commandRef: cmd.id, argv: cmd.argv, cwd: '.',
      executablePath: suite.node, executableSha256: suite.hash(fs.readFileSync(suite.node)), env })) };
  const { grantSha256: originalId } = ctx.json(['validation', 'authorize-focus', ...flags(ctx.sign(grant, 'original'))]);
  const gate = (id, position) => observe((id === originalId ? 'original-' : 'successor-') + commands[position].id,
    ctx.cli(['gate', 'run', '--kind', 'integration', '--scope', scope(id, position), '--', ...grant.steps[position].argv]));
  const originalDispatch = observe('record-original-attempt', ctx.command(suite.node, [
    path.join(root, 'shared/scripts/kbd-item-run.mjs'), 'run', '--phase', ctx.phase, '--item', scenario,
    '--project', ctx.project, '--grant', originalId,
  ]));
  suite.success(originalDispatch, 'record original case with the item runner');
  assert.ok(originalDispatch.stdout.includes('attempt=' + originalId));
  const before = ctx.inspect();
  const failed = receipt(before, originalId, 0);
  assert.equal(failed.outcome, 'failed');
  assert.equal(failed.exitCode, 1);
  diagnosticState.receipts.push({ gateId: failed.gateId, outcome: failed.outcome, exitCode: failed.exitCode });
  const predecessorStarts = launches();
  assert.equal(predecessorStarts[0]?.cwd, original);
  const evidence = readPredecessor(ctx, originalId, failed, predecessorStarts, lease);
  const correctedGrant = { ...grant, nonce: 'retry', preparedRoot: next, inputDigests: digests(nextFiles) };
  const edit = name => ({ path: name, beforeSha256: grant.inputDigests[name], afterSha256: correctedGrant.inputDigests[name] });
  const retry = { kind: 'kbd.focused-pinned-fixture-continuation/v1', originalGrantSha256: originalId,
    failedGateId: failed.gateId, failedReceiptSha256: suite.hash(canonical(failed)), membershipSha256,
    bindingRevision: binding.bindingRevision, fixtureEnv: 'FIXTURE_SET', diagnostic: { ...edit(diagnostic), fixtureIdIdentifier: 'fixtureId' },
    reader: { ...edit(reader), previousCliSha256: previous, qualifiedCliSha256: qualified },
    predecessorAttempt: evidence.attempt, settlement: evidence.settlement, correctedGrant };
  const recover = (signed, name) => observe(name, ctx.cli(['validation', 'recover-focus', ...flags(signed)]));
  const refusals = [];
  function deny(name, result, pattern) {
    suite.refuse(result, pattern, name);
    refusals.push({ name, reason: result.stderr.trim() });
  }
  if (mode === 'denied') {
    function refuseEdit(name, alter, pattern) {
      const changed = structuredClone(retry);
      alter(changed);
      deny(name, recover(ctx.sign(changed, name), name), pattern);
    }
    function refuseBytes(name, file, changed, editKey, pattern) {
      fs.writeFileSync(path.join(next, file), changed);
      try {
        refuseEdit(name, value => {
          const digest = suite.hash(changed);
          value.correctedGrant.inputDigests[file] = digest;
          if (editKey) value[editKey].afterSha256 = digest;
        }, pattern);
      } finally {
        fs.writeFileSync(path.join(next, file), nextFiles[file]);
      }
    }
    refuseBytes('substituted-nested-fixture', fixture, JSON.stringify({ source: 'elsewhere' }), null, /immutable/);
    refuseBytes('changed-candidate', candidate, JSON.stringify({ ...product, version: 2 }), null, /immutable/);
    refuseBytes('changed-oracle', diagnostic, improvedPredicate.replace('metadata.index === 0', 'metadata.index === 3'),
      'diagnostic', /only the error message/);
    refuseBytes('extra-reader-edit', reader, nextFiles[reader] + '\nexport const changed = true;\n', 'reader', /only the checked verifier digest/);
    refuseEdit('substituted-executable', value => { value.correctedGrant.steps[0].executableSha256 = qualified; }, /immutable/);
    refuseEdit('reordered-commands', value => { value.correctedGrant.steps.reverse(); }, /immutable|ordered commands/);
    refuseEdit('unpinned-helper', value => { value.diagnostic.path = 'scripts/support/packet-unpinned.mjs'; }, /already-pinned/);
    refuseEdit('unrelated-helper', value => { value.diagnostic.path = launcher; }, /already-pinned/);
    refuseEdit('missing-settlement', value => { delete value.settlement; }, /invalid pinned fixture recovery manifest/);
    const unresolved = structuredClone(evidence.settlementBody);
    unresolved.resources[0].observed = 'unknown';
    unresolved.independentReview = evidence.retain('unresolved-inventory.json', {
      kind: 'kbd.independent-resource-inventory/v1', ...evidence.lineage, resources: unresolved.resources,
    });
    refuseEdit('unresolved-effect', value => {
      value.settlement = evidence.retain('unresolved-settlement.json', unresolved);
    }, /unsettled/);
    const omitted = structuredClone(evidence.settlementBody);
    const partialDisposition = structuredClone(evidence.dispositionBody);
    const omittedId = omitted.resources.pop().resourceId;
    assert.equal(partialDisposition.resources.pop().resourceId, omittedId);
    omitted.disposition = evidence.retain('partial-disposition.json', partialDisposition);
    refuseEdit('same-resource-omitted-from-settlement-and-disposition', value => {
      value.settlement = evidence.retain('partial-settlement.json', omitted);
    }, /independent inventory/);
    const mismatched = structuredClone(evidence.settlementBody);
    const [first] = mismatched.resources;
    first.evidence = evidence.retain('different-host-observation.json', { ...evidence.observations[0], copy: true });
    refuseEdit('replaced-independent-resource-proof', value => {
      value.settlement = evidence.retain('mismatched-settlement.json', mismatched);
    }, /independent inventory/);
    refuseEdit('substituted-attempt-directory', value => Object.assign(value, copyAttempt(ctx, evidence)), /canonical item ledger/);
    refuseEdit('wrong-terminal-receipt', value => { value.failedReceiptSha256 = '0'.repeat(64); }, /settled failure/);
    assert.deepEqual(ctx.inspect().focusedGrants, before.focusedGrants);
    assert.equal(launches().length, 1);
  }
  fs.unlinkSync(sourcePath);
  fs.symlinkSync(path.join(ctx.base, 'retry-readback.json'), sourcePath);
  fs.unlinkSync(readerPath);
  fs.symlinkSync(binary, readerPath);
  const signed = ctx.sign(retry, 'recovery');
  const { grantSha256: retryId } = JSON.parse(suite.success(recover(signed, 'admit-retry'), 'admit one signed retry'));
  assert.equal(retryId, suite.hash(canonical(retry)));
  assert.equal(ctx.inspect().focusedGrants[retryId].recoveredFrom, originalId);
  if (mode === 'denied') {
    deny('repeat-admission', recover(signed, 'repeat-admission'), /spent/);
    deny('spent-original-case', gate(originalId, 0), /spent/);
    deny('original-control-after-failure', gate(originalId, 1), /predecessor/);
    deny('early-control', gate(retryId, 1), /predecessor/);
    assert.equal(launches().length, 1);
  }
  const retryResult = gate(retryId, 0);
  const mismatch = message + '; ' + source.fixtureId + ': index';
  let controlOutput = null;
  if (mode === 'accepted') {
    suite.success(retryResult, 'matching external row allows the corrected case');
    controlOutput = suite.success(gate(retryId, 1), 'dependent control checks external row mismatches');
    for (const rejectedField of ['index', 'content']) {
      assert.ok(controlOutput.includes(JSON.stringify({ fixtureId: source.fixtureId, rejectedField })));
    }
  } else {
    suite.refuse(retryResult, /gate failed/, 'the retained wrong index still fails');
    assert.ok(retryResult.stderr.split('\n').some(line => line.endsWith(mismatch)), retryResult.stderr);
    deny('control-after-mismatch', gate(retryId, 1), /predecessor/);
  }
  const state = ctx.inspect();
  const cases = launches();
  diagnosticState.starts = cases.map(({ step, pid }) => ({ step, pid }));
  assert.deepEqual(cases.map(event => [event.step, event.cwd]), mode === 'accepted' ?
    [['case', original], ['case', next], ['control', next]] : [['case', original], ['case', next]]);
  assert.deepEqual(receipt(state, originalId, 0), failed);
  assert.deepEqual(state.focusedGrants[originalId], before.focusedGrants[originalId]);
  assert.equal(receipt(state, originalId, 1), undefined);
  assert.deepEqual(state.validationFreeze, before.validationFreeze);
  assert.equal(state.membershipSha256, membershipSha256);
  assert.deepEqual(state.activeGates, {});
  for (const dir of [original, next]) {
    assert.deepEqual(fs.readFileSync(path.join(dir, fixture)), Buffer.from(priorFiles[fixture]));
  }
  const successorCase = receipt(state, retryId, 0);
  const control = receipt(state, retryId, 1);
  assert.equal(successorCase.outcome, mode === 'accepted' ? 'passed' : 'failed');
  assert.equal(successorCase.exitCode, mode === 'accepted' ? 0 : 1);
  if (mode === 'accepted') {
    assert.equal(control.outcome, 'passed');
    assert.ok(control.sourceRevision > successorCase.sourceRevision);
  } else {
    assert.equal(control, undefined);
    assert.deepEqual(Object.keys(state.focusedGrants[retryId].starts), ['0']);
  }
  diagnosticState.receipts.push(...[successorCase, control].filter(Boolean).map(({ gateId, outcome, exitCode }) => ({ gateId, outcome, exitCode })));
  diagnosticState.operation = 'settle-successor';
  const successorSettlement = retireCase(cases[1], lease);
  if (control) successorSettlement.push(retireProcess(cases[2]));
  deny('consumed-successor-case', gate(retryId, 0), /spent/);
  if (control) deny('consumed-successor-control', gate(retryId, 1), /spent/);
  const replay = ctx.inspect();
  assert.deepEqual(replay.latestGateReceipts, state.latestGateReceipts);
  assert.deepEqual(replay.focusedGrants, state.focusedGrants);
  assert.deepEqual(replay.activeGates, {});
  assert.deepEqual(launches(), cases);
  assert.throws(() => fs.lstatSync(lease), { code: 'ENOENT' });
  console.log(JSON.stringify({ mode, verdict: 'PASS', qualifiedCliSha256: qualified, membershipSha256, fixtureSha256: grant.inputDigests[fixture],
    originalGrant: originalId, originalFailure: failed, originalAttempt: evidence.attempt.sha256, settlement: evidence.settlement.sha256,
    originalAuthority: before.focusedGrants[originalId].authority, retryGrant: retryId,
    retryAuthority: state.focusedGrants[retryId].authority, predecessorEvidence: evidence.captures,
    successorCase, successorCapture: { stdout: retryResult.stdout, stderr: retryResult.stderr },
    control: control ?? null, controlOutput, starts: cases, successorSettlement, refusals,
    externalRows: JSON.parse(fs.readFileSync(sourcePath, 'utf8')),
    diagnostic: mode === 'denied' ? retryResult.stderr.split('\n').find(line => line.endsWith(mismatch)) : null }, null, 2));
} catch (error) {
  const location = error.stack?.split('\n').map(line => line.match(/kbd-pinned-fixture-continuation\.integration\.mjs:(\d+:\d+)/)?.[1]).find(Boolean);
  const recordedStarts = path.join(scratch, mode, 'starts.ndjson');
  if (fs.existsSync(recordedStarts)) {
    diagnosticState.starts = fs.readFileSync(recordedStarts, 'utf8').trim().split('\n').slice(-6).flatMap(line => {
      try {
        const { step, pid } = JSON.parse(line);
        return ['case', 'control'].includes(step) && Number.isSafeInteger(pid) ? [{ step, pid }] : [];
      } catch { return []; }
    });
  }
  diagnosticState.leasePresentAtFailure = fs.existsSync(path.join(scratch, mode, 'case.lease'));
  const code = typeof error.code === 'string' && /^[A-Z_]{1,48}$/.test(error.code) ? error.code : 'UNEXPECTED';
  console.error(JSON.stringify({ verdict: 'FAIL', ...diagnosticState, code, location }));
  process.exitCode = 1;
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true, force: true });
}
