import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createPrivateKey, randomUUID, sign } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { canonical, step } from './kbd-phase-closure-adapter.mjs';

const item = 'FREEZE-REPAIR-001';
const reason = 'Preserve the registered work while validating its existing outcome.';
const successor = 'later-development';
const frozen = /validation membership is frozen.*not allowed/;
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const write = (file, value) => fs.writeFileSync(file, JSON.stringify(value));

function inventory(state) {
  return Object.entries(state.phases).map(([phaseKey, phase]) => [
    phaseKey, phase.id, phase.parentPhaseId ?? null,
    Object.entries(phase.changes).map(([changeKey, change]) => [
      changeKey, change.id, Object.entries(change.tasks).map(([taskKey, task]) => [taskKey, task.id]),
    ]),
  ]);
}

function auditFacts(events) {
  return events.map(event => ({
    id: event.eventId, hash: event.integrityHash, signer: event.signerKeyId,
    revision: event.revision, runId: event.runId, type: event.kind.type,
  }));
}

function freezeArgs(digest) {
  return ['validation', 'freeze', '--membership-sha256', digest, '--reason', reason];
}

function freeze(ctx) {
  const before = ctx.inspect();
  assert.equal(before.validationFreeze, null);
  const result = ctx.json(freezeArgs(before.membershipSha256));
  assert.deepEqual(result.validationFreeze, {
    runId: before.runId, sourceRevision: before.revision, membershipSha256: before.membershipSha256, reason,
  });
  const signed = ctx.audit().filter(event => event.kind.type === 'validation_frozen');
  assert.equal(signed.length, 1);
  assert.equal(signed[0].actor.kind, 'operator');
  assert.ok(signed[0].signature && signed[0].signerKeyId);
  return { before, result, event: auditFacts(signed)[0] };
}

function observe(ctx, suite, attempt, dir, status, observed) {
  const file = path.join(ctx.base, `observed-${attempt.boundary}.json`);
  const measured = value => ({ value, class: 'measured' });
  write(file, {
    status, attempted: 'Run the adopted case and control on the existing task.', observed,
    evidence: attempt.commands.map(command => command.stdout.path),
    sourceDigests: Object.fromEntries(['fixture-check.mjs', 'fixture-value.txt'].map(name => [
      name, suite.hash(fs.readFileSync(path.join(ctx.project, name))),
    ])),
    budgetConsumption: { source: 'item process observations',
      values: { timeMinutes: measured(1), toolCalls: measured(2), repairAttempts: measured(status === 'PASS' ? 1 : 0) } },
  });
  const result = ctx.command(suite.node, [
    path.join(suite.root, 'shared/scripts/kbd-item-run.mjs'), 'record',
    '--phase', ctx.phase, '--item', item, '--entry', file,
  ]);
  assert.match(suite.success(result, `record ${status} ${attempt.boundary} evidence`), new RegExp(`status=${status}`));
  const observation = read(path.join(dir, 'observation.json'));
  assert.equal(observation.attemptId, attempt.attemptId);
  assert.equal(observation.entry.status, status);
  for (const check of observation.evidenceFiles) {
    assert.equal(check.sha256, suite.hash(fs.readFileSync(path.join(dir, check.path))));
  }
  return observation;
}

function latestAttempt(ctx) {
  const ledger = path.join(ctx.phaseDir, 'evidence', 'items', item);
  const dir = path.join(ledger, fs.readdirSync(ledger).sort().at(-1));
  return { dir, attempt: read(path.join(dir, 'attempt.json')) };
}

function contract(ctx, implementationComplete) {
  const entry = ['node', 'fixture-check.mjs'];
  const scenario = ctx.scenario(item, 'T1', 'repair-control');
  scenario.invalidationKeys = ['fixture-check.mjs', 'fixture-value.txt'];
  return ctx.contract({ implementationComplete, scenarios: [scenario], commands: [
    { id: 'repair-case', argv: [...entry, 'case'], kind: 'scenario', scenarioIds: [item] },
    { id: 'repair-control', argv: [...entry, 'control'], kind: 'negativeControl', scenarioIds: [item] },
  ] });
}

function recordedLegacy(ctx, suite) {
  const fixture = path.join(suite.root, 'substrate/kbd-runtime/tests/fixtures/pre-219-closure-journal');
  const expected = read(path.join(fixture, 'status-prometheus-1.13.2.json'));
  const journal = fs.readFileSync(path.join(fixture, 'events.jsonl'));
  const events = journal.toString('utf8').trim().split('\n').map(line => JSON.parse(line));
  assert.ok(events.length > 1 && events.every(event => event.signature && event.signerKeyId));
  const project = path.join(ctx.base, 'legacy-readback');
  fs.mkdirSync(path.join(project, '.prometheus'), { recursive: true });
  fs.mkdirSync(path.join(project, '.kbd-orchestrator'));
  write(path.join(project, '.prometheus', 'project.json'), {
    schemaVersion: '1', projectId: expected.projectId, repositoryFingerprint: `sha256:${suite.hash(journal)}`,
  });
  const cli = args => JSON.parse(suite.success(ctx.command(suite.binary, ['kbd', '--path', project, ...args]), args.join(' ')));
  const registration = cli(['register', project]).registration;
  const nativeJournal = path.join(ctx.env.PROMETHEUS_DATA_DIR, 'prometheus', 'kbd', 'projects',
    expected.projectId, 'replicas', registration.replicaId, 'events.jsonl');
  fs.mkdirSync(path.dirname(nativeJournal), { recursive: true });
  fs.writeFileSync(nativeJournal, journal, { flag: 'wx' });
  const status = cli(['status', '--json']);
  const history = cli(['audit', '--json']);
  assert.equal(status.revision, expected.revision);
  assert.equal(status.runId, expected.runId);
  assert.equal(status.projectId, expected.projectId);
  assert.equal(status.validationFreeze ?? null, null);
  assert.deepEqual(inventory(status), inventory(expected));
  for (const [id, phase] of Object.entries(expected.phaseClosure.phases)) {
    assert.deepEqual(status.phaseClosure.phases[id].terminal, phase.terminal);
  }
  assert.deepEqual(auditFacts(history), auditFacts(events));
  assert.deepEqual(fs.readFileSync(nativeJournal), journal);
  return { id: 'signed-legacy-readback', starts: [], receipts: {
    statusRevision: status.revision, legacyJournalSha256: suite.hash(journal),
    signedAudit: auditFacts(history), inventory: inventory(status),
  } };
}

async function prepareRepair(suite, label) {
  const ctx = suite.make(label);
  const { success, refuse } = suite;
  const source = path.join(ctx.project, 'fixture-check.mjs');
  const value = path.join(ctx.project, 'fixture-value.txt');
  const startsFile = path.join(ctx.project, 'fixture-starts.jsonl');
  fs.writeFileSync(source, `import { spawnSync } from 'node:child_process';
import { createPrivateKey, randomUUID, sign } from 'node:crypto';
import fs from 'node:fs';
const [mode] = process.argv.slice(2);
const expected = mode === 'case';
const candidate = fs.readFileSync('fixture-value.txt', 'utf8').trim();
const admitted = (mode === 'control' ? 'disabled' : candidate) === 'ready';
fs.appendFileSync('fixture-starts.jsonl', JSON.stringify({ mode, candidate, admitted }) + '\\n');
console.log(mode + ': ' + (admitted ? 'admitted' : 'rejected'));
process.exitCode = admitted === expected ? 0 : 1;
`);
  fs.writeFileSync(value, 'incomplete\n');
  const initial = ctx.status();
  const initialIds = inventory(initial);
  const freezeRecord = freeze(ctx);
  assert.equal(freezeRecord.before.membershipSha256, suite.hash(JSON.stringify(initialIds)));
  for (const status of ['in-progress', 'complete']) {
    success(ctx.cli(['task', 'transition', '--command-id', `freeze-task-${status}`, '--phase', ctx.phase,
      '--change', 'C1', '--id', 'T1', '--status', status]), `transition existing task ${status}`);
    const change = ctx.status().phases[ctx.phase].changes.C1;
    assert.equal(change.implementationStatus, status === 'in-progress' ? 'in_progress' : status);
  }
  await ctx.adopt(contract(ctx, true));
  const authorize = (...args) => ctx.command(suite.node, [
    path.join(suite.root, 'shared/scripts/kbd-boundary-authorize.mjs'), '--phase', ctx.phase,
    '--authorizer', suite.operator, ...args,
  ]);
  const run = () => ctx.command(suite.node, [
    path.join(suite.root, 'shared/scripts/kbd-item-run.mjs'), 'run', '--phase', ctx.phase, '--item', item,
  ]);
  success(authorize(), 'authorize the original B4');
  success(run(), 'run the original B4 on the frozen item');
  const b4 = latestAttempt(ctx);
  assert.equal(b4.attempt.boundary, 'B4');
  assert.deepEqual(b4.attempt.commands.map(command => [command.outcome, command.exitCode]), [['failed', 1], ['passed', 0]]);
  const failed = observe(ctx, suite, b4.attempt, b4.dir, 'FAIL', 'The case rejected the incomplete input and the control rejected its disabled input.');
  fs.writeFileSync(value, 'ready\n');
  const beforeRepair = ctx.audit();
  refuse(run(), /needs an owner B5 authorization/, 'refuse a B5 retry before explicit authorization');
  assert.deepEqual(ctx.audit(), beforeRepair);
  const failedGateId = b4.attempt.commands[0].gateId;
  const priorBinding = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).binding;
  const repair = contract(ctx, true);
  repair.scenarioMatrix[0].fixtures += ' The same fixture input now contains ready after the observed failure.';
  const repairPath = path.join(ctx.phaseDir, 'frozen-repair-contract.json');
  write(repairPath, repair);
  const repairReason = `Validation repair ${item} after gate ${failedGateId}`;
  const template = ctx.command('bash', [
    path.join(ctx.surface.scripts, 'kbd-scope-authority-template.sh'), 'amend-contract',
    '--phase', ctx.phase, '--contract', path.relative(ctx.project, repairPath),
    '--reason', repairReason, '--approver', suite.operator,
  ]);
  const signed = ctx.sign(JSON.parse(success(template, 'prepare the exact frozen repair amendment')), 'frozen-b5-repair');
  success(ctx.command('bash', [
    path.join(ctx.surface.scripts, 'kbd-contract-adopt.sh'), repairPath,
    '--supersedes', priorBinding.adoptionDecisionId,
    '--amendment', signed.authorization, '--signature', signed.signature,
  ]), 'adopt the signed existing-item repair');
  const repairBinding = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).binding;
  assert.equal(priorBinding.contractDigest, b4.attempt.contractDigest);
  assert.notEqual(repairBinding.contractDigest, priorBinding.contractDigest);
  success(authorize('--boundary', 'B5', '--item', item, '--reason', repairReason),
    'authorize a bounded B5 for the existing failed gate');
  return { ctx, initial, initialIds, freezeRecord, b4, failed, failedGateId, repairBinding, run, startsFile };
}

async function accepted(suite) {
  const { success, refuse } = suite;
  const { ctx, initial, initialIds, freezeRecord, b4, failed, failedGateId, repairBinding, run, startsFile } =
    await prepareRepair(suite, 'frozen-accepted');
  success(run(), 'run the bounded B5 on the same item');
  const b5 = latestAttempt(ctx);
  assert.equal(b5.attempt.boundary, 'B5');
  assert.equal(b5.attempt.scenarioId, b4.attempt.scenarioId);
  assert.equal(b5.attempt.contractDigest, repairBinding.contractDigest);
  assert.equal(b5.attempt.authorization.event.validationRepair.failedGateId, failedGateId);
  assert.equal(b5.attempt.authorization.event.validationRepair.failedAttemptId, b4.attempt.attemptId);
  assert.equal(b5.attempt.authorization.event.validationRepair.authoritySha256, repairBinding.authority.manifestSha256);
  assert.deepEqual(b5.attempt.commands.map(command => [command.outcome, command.exitCode]), [['passed', 0], ['passed', 0]]);
  const passed = observe(ctx, suite, b5.attempt, b5.dir, 'PASS', 'The corrected case admitted the input and the dependent control still rejected its disabled input.');
  const starts = fs.readFileSync(startsFile, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  assert.deepEqual(starts, [
    { mode: 'case', candidate: 'incomplete', admitted: false },
    { mode: 'control', candidate: 'incomplete', admitted: false },
    { mode: 'case', candidate: 'ready', admitted: true },
    { mode: 'control', candidate: 'ready', admitted: false },
  ]);
  const audit = ctx.audit();
  const recordedStarts = audit.filter(event =>
    ['gate_started', 'frozen_repair_gate_started'].includes(event.kind.type));
  assert.deepEqual(recordedStarts.map(event => event.kind.type), [
    'gate_started', 'gate_started', 'frozen_repair_gate_started', 'frozen_repair_gate_started',
  ]);
  for (const event of recordedStarts.slice(2)) {
    const { snapshot, workingDirectory } = event.kind.payload.proof;
    assert.equal(suite.hash(snapshot), repairBinding.contractDigest);
    assert.equal(workingDirectory, fs.realpathSync(ctx.project));
  }
  const recordedFinishes = audit.filter(event => event.kind.type === 'gate_finished');
  const actual = [...b4.attempt.commands, ...b5.attempt.commands];
  assert.deepEqual(recordedStarts.map(event => event.kind.payload.gate.id), actual.map(command => command.gateId));
  assert.deepEqual(recordedFinishes.map(event => {
    const { gateId, outcome, exitCode } = event.kind.payload.receipt;
    return [gateId, outcome, exitCode];
  }), actual.map(command => [command.gateId, command.outcome, command.exitCode]));
  for (const event of [...recordedStarts, ...recordedFinishes]) {
    assert.ok(event.signature && event.signerKeyId);
  }
  const afterRepair = ctx.status();
  assert.deepEqual(inventory(afterRepair), initialIds);
  assert.equal(afterRepair.completion.implementation.total, initial.completion.implementation.total);
  assert.equal(afterRepair.completion.implementation.completed, initial.completion.implementation.completed + 1);
  assert.equal(afterRepair.phases[ctx.phase].changes.C1.tasks.T1.status, 'complete');
  assert.deepEqual(ctx.inspect().validationFreeze, freezeRecord.result.validationFreeze);

  success(ctx.cli(['pause', '--reason', 'Verify a frozen checkpoint and its continuation.']), 'pause the frozen run');
  assert.equal(ctx.status().lifecycle, 'paused');
  assert.deepEqual(ctx.inspect().validationFreeze, freezeRecord.result.validationFreeze);
  success(ctx.cli(['resume']), 'resume the frozen run');
  const afterResume = ctx.status();
  assert.equal(afterResume.lifecycle, 'running');
  assert.deepEqual(inventory(afterResume), initialIds);
  assert.deepEqual(afterResume.completion.implementation, afterRepair.completion.implementation);
  const beforeReplay = ctx.audit();
  const replayed = JSON.parse(success(await step(ctx, { op: 'restart' }), 'replay the signed frozen run without folded checkpoints'));
  assert.deepEqual(inventory(replayed), initialIds);
  assert.deepEqual(replayed.validationFreeze, freezeRecord.result.validationFreeze);
  assert.deepEqual(replayed.completion.implementation, afterRepair.completion.implementation);
  assert.deepEqual(replayed.latestGateReceipts, afterRepair.latestGateReceipts);
  assert.deepEqual(ctx.audit(), beforeReplay);

  const rollover = ['run', 'start', '--run-id', successor, '--reason',
    'Begin separately authorized development after the frozen run terminates.', '--json'];
  refuse(ctx.cli(rollover), /successor run requires a terminal lifecycle/, 'refuse recovery by starting a run before terminal disposition');
  assert.deepEqual(ctx.audit(), beforeReplay);
  success(ctx.cli(['cancel', '--reason', 'Retire the disposable validation run after recording its evidence.']), 'record a real terminal disposition');
  const terminal = ctx.status();
  assert.equal(terminal.lifecycle, 'cancelled');
  assert.deepEqual(inventory(terminal), initialIds);
  assert.deepEqual(terminal.validationFreeze, freezeRecord.result.validationFreeze);
  const terminalAudit = ctx.audit();
  const next = ctx.json(rollover);
  assert.equal(next.runId, successor);
  assert.equal(next.lifecycle, 'ready');
  assert.equal(next.validationFreeze ?? null, null);
  success(ctx.cli(['phase', 'create', '--command-id', 'new-run-phase', '--id', 'new-work', '--title', 'Separately authorized development']), 'register new work in the successor run');
  assert.deepEqual(inventory(ctx.status()), [['new-work', 'new-work', null, []]]);
  const nextAudit = ctx.audit();
  assert.deepEqual(nextAudit.slice(0, terminalAudit.length), terminalAudit);
  assert.equal(nextAudit[terminalAudit.length].kind.payload.previous_run_id, terminal.runId);
  return [
    { id: 'existing-repair-and-replay', starts, receipts: {
      frozen: freezeRecord.event, inventory: initialIds, implementation: afterRepair.completion.implementation,
      b4: { authorization: b4.attempt.authorization.sha256, observation: failed.entry, outputs: failed.evidenceFiles },
      b5: { authorization: b5.attempt.authorization.sha256, observation: passed.entry, outputs: passed.evidenceFiles },
      gateStarts: auditFacts(recordedStarts), gateFinishes: auditFacts(recordedFinishes), replayRevision: replayed.revision,
    } },
    { id: 'terminal-only-new-run', starts: [], receipts: {
      previousRun: terminal.runId, previousDisposition: terminal.lifecycle, previousInventory: initialIds,
      successorRun: next.runId, successorInventory: inventory(ctx.status()),
      terminalAndSuccessorAudit: auditFacts(nextAudit.slice(beforeReplay.length)),
    } },
    recordedLegacy(ctx, suite),
  ];
}

function signedPhaseSuccessor(ctx, suite) {
  const { success } = suite;
  const template = (action, ...args) => JSON.parse(success(ctx.command('bash', [
    path.join(suite.root, 'shared/scripts/kbd-scope-authority-template.sh'), action,
    '--phase', ctx.phase, '--approver', suite.operator, '--reason', 'Prove the frozen limit on later development.',
    ...args,
  ]), `prepare ${action} authority`));
  const before = ctx.inspect();
  const evidence = 'frozen-readback.json';
  const bytes = JSON.stringify({ revision: before.revision, digest: before.membershipSha256, freeze: before.validationFreeze });
  fs.writeFileSync(path.join(ctx.project, evidence), bytes);
  const operatorDecision = { reference: 'held-in-next-cycle', text: 'Carry the unexercised work to a later development cycle.' };
  success(ctx.cli(['decision', 'record', '--command-id', operatorDecision.reference,
    '--id', operatorDecision.reference, '--summary', operatorDecision.text]), 'record the scoped phase withdrawal');
  const details = path.join(ctx.base, 'operator-exit-details.json');
  write(details, {
    operatorDecision, exercised: [{ id: 'FROZEN-READBACK', verdict: 'PASS',
      evidence: [{ path: evidence, sha256: suite.hash(bytes) }] }],
    withdrawn: ['scenario', 'scope'].map(kind => ({ kind, id: item, destination: successor })),
    budgetAccounting: { class: 'unmetered' }, limits: ['The original scenario was withdrawn without exercise.'],
  });
  const signedExit = ctx.sign(template('supersede-exit', '--details', details), 'close-with-withdrawal');
  success(ctx.cli(['phase', 'close', '--id', ctx.phase, '--disposition', 'superseded',
    '--manifest', signedExit.authorization, '--signature', signedExit.signature]), 'close the phase without claiming the unexercised scenario');
  const predecessor = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  assert.equal(predecessor.disposition, 'CLOSED_SUPERSEDED');
  assert.equal(predecessor.successorAllowed, true);
  const title = 'Follow-up development';
  const manifest = template('start-successor', '--successor', successor, '--title', title);
  assert.equal(manifest.predecessorClosureKey, predecessor.closure.closureKey);
  const signed = ctx.sign(manifest, 'successor-control');
  return {
    args: ['phase', 'successor', 'start', '--predecessor', ctx.phase, '--id', successor, '--title', title,
      '--authorization', signed.authorization, '--signature', signed.signature],
    closureKey: predecessor.closure.closureKey, signedManifestSha256: suite.hash(fs.readFileSync(signed.authorization)),
  };
}

function rejectLegacyReplay(ctx, suite, state, source) {
  // Only the owned disposable fixture uses a deliberately invalid signed tail.
  const projectData = path.join(ctx.env.PROMETHEUS_DATA_DIR, 'prometheus', 'kbd', 'projects', state.projectId);
  assert.ok(projectData.startsWith(ctx.base + path.sep));
  const head = state.replicaHeads[source.replicaId];
  const journal = path.join(projectData, 'replicas', source.replicaId, 'events.jsonl');
  const loro = path.join(projectData, 'project.loro');
  const preserved = path.join(ctx.base, 'original-project.loro');
  const raw = fs.readFileSync(journal);
  const tail = JSON.parse(raw.toString('utf8').trim().split('\n').at(-1));
  assert.equal(tail.eventId, head.eventId);
  const { signature: _oldSignature, ...unsigned } = structuredClone(source);
  const gate = unsigned.kind.payload.gate;
  gate.sourceRevision = state.revision;
  gate.startedAt = tail.timestamp;
  gate.id = suite.hash([state.projectId, state.runId, 'Integration', gate.scope,
    String(state.revision), gate.commandSha256, ''].join('\0'));
  Object.assign(unsigned, {
    commandId: randomUUID(), eventId: randomUUID(), revision: state.revision + 1,
    expectedRevision: state.revision, frontier: state.frontier,
    lamport: state.frontier[source.replicaId] + 1, previousHash: head.integrityHash,
    causalParent: head.eventId, timestamp: tail.timestamp, integrityHash: '',
  });
  const privateKeyFile = read(ctx.env.PROMETHEUS_DEVICE_KEY_FILE);
  assert.equal(privateKeyFile.keyId, source.signerKeyId);
  const secret = createPrivateKey({ format: 'jwk', key: {
    kty: 'OKP', crv: 'Ed25519', x: Buffer.from(source.signerPublicKey, 'base64').toString('base64url'),
    d: Buffer.from(privateKeyFile.privateKey, 'base64').toString('base64url'),
  } });
  const bytes = Buffer.from(canonical(unsigned));
  const digest = suite.hash(bytes);
  const signature = sign(null, bytes, secret).toString('base64');
  const offered = { ...unsigned, integrityHash: digest, signature };
  const refusal = /repeated ordinary scenario gates require a signed, same-item repair amendment and typed admission/;
  // A read-only status folds the journal when no Loro document is present.
  fs.renameSync(loro, preserved);
  try {
    fs.appendFileSync(journal, JSON.stringify(offered) + '\n');
    const replay = ctx.cli(['status', '--json']);
    if (replay.status === 0) {
      const folded = JSON.parse(replay.stdout);
      assert.deepEqual(inventory(folded), inventory(state));
      assert.deepEqual(folded.latestGateReceipts, state.latestGateReceipts);
      assert.deepEqual(folded.activeGates ?? {}, state.activeGates ?? {});
      const conflict = Object.values(folded.conflicts).find(entry => entry.slot === `fold:${offered.eventId}`);
      assert.match(conflict?.candidates[0]?.value?.foldError ?? '', refusal);
    } else {
      suite.refuse(replay, refusal, 'refuse legacy repeat while folding the signed journal');
    }
  } finally {
    fs.writeFileSync(journal, raw);
    fs.renameSync(preserved, loro);
  }
  assert.deepEqual(fs.readFileSync(journal), raw);
  return { rejectedEvent: offered.eventId, proposedGate: gate.id, signedEventSha256: digest };
}

async function deniedRepair(suite) {
  const { ctx, b4, repairBinding, startsFile } = await prepareRepair(suite, 'frozen-repair-denied');
  const failed = b4.attempt.commands[0];
  const before = ctx.status();
  const audit = ctx.audit();
  const starts = fs.readFileSync(startsFile);
  const argv = ['gate', 'run', '--kind', 'integration', '--scope', failed.scope, '--', ...failed.argv];
  suite.refuse(ctx.cli([...argv, '--unapproved']), /frozen repair argv differs/,
    'refuse altered arguments before a reservation');
  const otherCwd = path.join(ctx.project, 'different-working-directory');
  fs.mkdirSync(otherCwd);
  const wrongCwd = spawnSync(suite.binary, ['kbd', '--path', ctx.project, ...argv], {
    cwd: otherCwd, env: ctx.env, encoding: 'utf8', timeout: 60_000,
  });
  suite.refuse(wrongCwd, /frozen repair working directory differs/,
    'refuse an altered working directory before a reservation');
  assert.deepEqual(ctx.audit(), audit);
  const donor = audit.find(event => event.kind.type === 'gate_started'
    && event.kind.payload.gate.id === failed.gateId);
  assert.ok(donor, 'use a real legacy start from the earlier failed invocation');
  const replay = rejectLegacyReplay(ctx, suite, before, donor);
  assert.deepEqual(ctx.audit(), audit);
  assert.deepEqual(ctx.status().latestGateReceipts, before.latestGateReceipts);
  assert.deepEqual(fs.readFileSync(startsFile), starts);
  return { id: 'frozen-repair-dispatch-refused', starts: [], receipts: {
    failedGate: failed.gateId, signedRepair: repairBinding.authority.manifestSha256,
    rejected: ['argv', 'working-directory', 'legacy-repeat-on-replay'], ...replay,
  } };
}

async function denied(suite) {
  const ctx = suite.make('frozen-denied');
  const { success, refuse } = suite;
  const initial = ctx.inspect();
  success(ctx.cli(['change', 'register', '--command-id', 'freeze-empty-change', '--phase', ctx.phase, '--id', 'C2',
    '--title', 'An original change without a registered task']), 'register existing work before freeze');
  const ordinaryDevice = ctx.nonOperatorEnv();
  await ctx.adopt(contract(ctx, false));
  const ready = ctx.inspect();
  assert.notEqual(initial.membershipSha256, ready.membershipSha256);
  const wrongActorAudit = ctx.audit();
  refuse(ctx.cli(freezeArgs(ready.membershipSha256), ordinaryDevice), /active enrolled operator/i, 'refuse freeze by non-operator device');
  assert.deepEqual(ctx.audit(), wrongActorAudit);
  assert.equal(ctx.inspect().validationFreeze, null);
  refuse(ctx.cli(freezeArgs(initial.membershipSha256)), /membership digest does not match/i, 'refuse a stale membership digest');
  assert.deepEqual(ctx.audit(), wrongActorAudit);
  assert.equal(ctx.inspect().validationFreeze, null);
  const authority = freeze(ctx);
  const state = ctx.status();
  const initialIds = inventory(state);
  assert.deepEqual(initialIds, [[ctx.phase, ctx.phase, null, [['C1', 'C1', [['T1', 'T1']]], ['C2', 'C2', []]]]]);
  const refusals = [];
  const reject = (id, invoke, pattern) => {
    const before = ctx.status();
    const audit = ctx.audit();
    const result = invoke();
    refuse(result, pattern, id);
    assert.notEqual(result.status, null, `${id} must exit normally`);
    const after = ctx.status();
    assert.equal(after.revision, before.revision);
    assert.deepEqual(inventory(after), initialIds);
    assert.deepEqual(after.completion, before.completion);
    assert.deepEqual(after.validationFreeze, authority.result.validationFreeze);
    assert.deepEqual(ctx.audit(), audit);
    const message = `${result.stderr ?? ''}\n${result.stdout ?? ''}`.split('\n').find(line => pattern.test(line))?.trim();
    refusals.push({ id, exit: result.status, revision: before.revision,
      message: message?.replaceAll(ctx.project, '<project>').replaceAll(ctx.base, '<scratch>') });
  };
  reject('direct-phase', () => ctx.cli(['phase', 'create', '--command-id', 'deny-phase',
    '--id', 'growth-phase', '--title', 'Unapproved phase']), frozen);
  reject('child-phase', () => ctx.cli(['phase', 'create', '--command-id', 'deny-child',
    '--id', 'growth-child', '--title', 'Unapproved child', '--parent', ctx.phase]), frozen);
  reject('direct-change', () => ctx.cli(['change', 'register', '--command-id', 'deny-change',
    '--phase', ctx.phase, '--id', 'growth-change', '--title', 'Unapproved change']), frozen);
  reject('direct-task', () => ctx.cli(['task', 'register', '--command-id', 'deny-task', '--phase', ctx.phase,
    '--change', 'C1', '--id', 'growth-task', '--title', 'Unapproved task']), frozen);

  const backend = path.join(ctx.project, '.kbd-orchestrator', 'changes', 'C2');
  fs.mkdirSync(backend, { recursive: true });
  const tasksPath = path.join(backend, 'tasks.json');
  fs.writeFileSync(path.join(backend, 'spec.md'), '# Disposable missing task\n');
  write(tasksPath, { changeId: 'C2', schemaVersion: '1', tasks: [
    { id: 'growth-adapter', title: 'Unapproved adapter task', done: false, doneAt: null, doneBy: null },
  ] });
  const tasksBytes = fs.readFileSync(tasksPath);
  const orchestrator = path.join(suite.root, 'skills/process/kbd-process-orchestrator');
  reject('adapter-fallback-registration', () => ctx.command('bash', [
    path.join(orchestrator, 'skills/kbd-apply/kbd-apply.sh'), 'begin-task', 'C2', 'growth-adapter', '1', '1', 'Unapproved adapter task',
  ], { ...ctx.env, KBD_ORCHESTRATOR_ROOT: orchestrator }), frozen);
  assert.deepEqual(fs.readFileSync(tasksPath), tasksBytes);

  const identity = ctx.json(['change', 'inspect-identity', '--phase', ctx.phase]);
  const original = identity.changes.find(row => row.key === 'C1');
  assert.match(original.sha256, /^[a-f0-9]{64}$/);
  const mapping = path.join(ctx.base, 'change-identity-resolution.json');
  write(mapping, { sources: { C1: original.sha256 }, survivorKey: 'C1', targetKey: 'C1',
    taskMappings: [{ sourceKey: 'C1', sourceTaskKey: 'T1', targetTaskKey: 'growth-replacement' }], receiptMappings: [] });
  reject('identity-replacement', () => ctx.cli(['change', 'repair-identity', '--command-id', 'deny-repair',
    '--phase', ctx.phase, '--expected-revision', String(ctx.inspect().revision), '--resolution-file', mapping,
    '--reason', 'Attempt to substitute an existing frozen task identifier.']), /validation membership is frozen.*repairing a change identity/);

  const suggestion = path.join(ctx.project, '.kbd-orchestrator', 'next-phase-issues.md');
  const beforeSuggestion = ctx.audit();
  fs.writeFileSync(suggestion, '# Next development cycle\n\n- Consider the suggested improvement after validation.\n');
  assert.deepEqual(ctx.audit(), beforeSuggestion);
  assert.deepEqual(inventory(ctx.status()), initialIds);

  const eligible = signedPhaseSuccessor(ctx, suite);
  reject('signed-phase-successor', () => ctx.cli(eligible.args), /validation membership is frozen.*starting a successor phase/);
  const end = ctx.status();
  assert.equal(ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).successor, null);
  const audit = ctx.audit();
  assert.equal(audit.filter(event => event.kind.type === 'gate_started').length, 0);
  assert.ok(!audit.some(event => ['change_identity_repaired', 'phase_successor_started'].includes(event.kind.type)));
  return [
    { id: 'stale-or-unenrolled-freeze', starts: [], receipts: {
      revisionBeforeAuthority: ready.revision, staleDigest: initial.membershipSha256,
      currentDigest: ready.membershipSha256, deniedEvents: 0, acceptedAuthority: authority.event,
    } },
    { id: 'membership-growth-denied', starts: [], receipts: {
      refused: refusals, unchangedInventory: initialIds, implementation: end.completion.implementation,
      closureKey: eligible.closureKey, successorAuthorizationSha256: eligible.signedManifestSha256,
      deferredIssueSha256: suite.hash(fs.readFileSync(suggestion)), signedAudit: auditFacts(audit),
    } },
    await deniedRepair(suite),
  ];
}

export async function freezeCases(suite, selection) {
  assert.ok(selection === 'accepted' || selection === 'denied');
  return selection === 'accepted' ? accepted(suite) : denied(suite);
}
