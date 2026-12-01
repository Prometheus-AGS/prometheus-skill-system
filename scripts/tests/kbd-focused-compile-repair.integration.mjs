#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { recoveryWorld } from './lib/kbd-focused-recovery-fixture.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values: {
  binary: supplied, mode, 'native-continuation': nativeMode, 'case-setup-recovery': caseMode,
  'started-case-recovery': startedCaseMode, 'settled-product-repair': settledProductMode,
} } = parseArgs({ options: {
  binary: { type: 'string' }, mode: { type: 'string' }, 'native-continuation': { type: 'boolean' },
  'case-setup-recovery': { type: 'boolean' }, 'started-case-recovery': { type: 'boolean' },
  'settled-product-repair': { type: 'boolean' },
} });
assert.ok([nativeMode, caseMode, startedCaseMode, settledProductMode].filter(Boolean).length <= 1,
  'select only one recovery mode');
assert.ok(supplied && ['accepted', 'denied'].includes(mode), 'requires --mode accepted|denied --binary PATH');
const binary = fs.realpathSync(supplied);
assert.equal(path.basename(binary), 'prometheus', 'the item runner must discover this binary through PATH');
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-focused-compile-repair-')));
const suite = proofSuite({ root, binary, scratch });
const candidateSha256 = suite.hash(fs.readFileSync(binary));
const ownerV1 = 'kbd.focused-owner-recovery/v1';
const retryV1 = 'kbd.focused-setup-retry/v1';
const retryV2 = 'kbd.focused-setup-retry/v2';
const compileRepair = 'kbd.focused-compile-repair/v1';
const caseSetupKind = 'kbd.focused-case-setup-recovery/v1';
const startedCaseKind = 'kbd.focused-started-case-repair/v1';
const toolPin = 'tool.sha256';
const cacheInput = 'offline-cache-inventory.json';
const sourceInput = 'source-inventory.json';
const repairedFiles = ['src/a.rs', 'src/b.rs'];
const operationOrder = ['prepare', 'case', 'control'];
const venues = ['macos', 'linux'];
const archiveName = 'asset.gz';
const archive = gzipSync('Native source archive fixture\n');
const archiveDigest = suite.hash(archive);
const cacheBase = venue => `${venue}-cache`;
const archivePath = venue => `${cacheBase(venue)}/${archiveName}`;
const bytes = value => `${canonical(value)}\n`;
const prepared = (w, file) => path.join(w.manifest.preparedRoot, file);
const focused = (grant, position = 0) => `integration:focused:${grant}:${position}`;
const operations = w => w.oracle().map(event => event.operation);
const recoveries = events => events.filter(event => event.kind.type === 'focused_validation_recovered');

// Position zero simulates a compiler diagnostic from the specified Rust inputs.
// The behavior commands still launch the shared fixture's process recorder.
const controller = String.raw`import fs from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
const operation = process.argv[2];
const current = createHash('sha256').update(fs.readFileSync('tool.mjs')).digest('hex');
const expected = fs.readFileSync('tool.sha256', 'utf8').trim();
if (current !== expected) {
  console.log('SETUP_CHECKSUM_MISMATCH '+expected+' '+current);
  process.exit(23);
}
if (operation === 'prepare') {
  fs.appendFileSync(process.env.ORACLE, JSON.stringify({operation, pid:process.pid})+'\n');
  for (const file of ['src/a.rs', 'src/b.rs']) {
    if (!/let answer: u8 = \d+;/.test(fs.readFileSync(file, 'utf8'))) {
      console.log('COMPILE_FIXTURE_E0308 '+file+' expected u8');
      console.log('error: could not compile disposable compile fixture');
      process.exit(47);
    }
  }
  console.log('COMPILE_FIXTURE_OK');
  process.exit(0);
}
const result = spawnSync(process.execPath, ['tool.mjs',operation], {stdio:'inherit'});
process.exit(result.status ?? 70);
`;

function cacheInventory(state) {
  return bytes({ state, nativeSourceArtifacts: {
    files: [{ path: archiveName, sha256: archiveDigest }],
    venues: Object.fromEntries(venues.map(venue => [venue, { cacheBase: cacheBase(venue) }])),
  } });
}

function anchor(w, file, content) {
  fs.writeFileSync(path.join(w.ctx.project, file), content, { mode: 0o600, flag: 'wx' });
  return { path: file, sha256: suite.hash(content) };
}

function issue(w, predecessor, corrections, label, kind, extend) {
  const { ctx } = w;
  const before = ctx.inspect();
  const original = before.focusedGrants[predecessor];
  const failedPosition = [caseSetupKind, startedCaseKind].includes(kind) ? 1 : 0;
  const failedGateId = original.starts[failedPosition];
  const terminal = before.latestGateReceipts[focused(predecessor, failedPosition)];
  assert.equal(terminal.gateId, failedGateId);
  const failed = w.attempt(predecessor).commands[failedPosition];
  const stream = failedPosition === 1 ? failed.stderr : failed.stdout;
  const traceFile = path.join(ctx.phaseDir, 'evidence/items/RECOVERY-001', `focused-${predecessor}`, stream.path);
  const trace = fs.readFileSync(traceFile);
  const correctedGrant = structuredClone(original.manifest);
  correctedGrant.nonce += `-${label}`;
  const policy = path.join(ctx.env.XDG_CONFIG_HOME, 'prometheus/kbd-solo-recovery-policy.json');
  const policyFields = {
    kind: 'kbd.solo-recovery-policy/v1', projectId: correctedGrant.projectId,
    operator: suite.operator, originalGrantSha256: predecessor, failedGateId,
    allowedInputPaths: Object.keys(corrections),
  };
  const changes = {};
  for (const [file, content] of Object.entries(corrections)) {
    const beforeSha256 = original.manifest.inputDigests[file];
    const afterSha256 = suite.hash(content);
    assert.ok(beforeSha256 && beforeSha256 !== afterSha256, `must change the pinned ${file}`);
    fs.writeFileSync(prepared(w, file), content);
    correctedGrant.inputDigests[file] = afterSha256;
    changes[file] = { beforeSha256, afterSha256 };
  }
  const packet = {
    kind, originalGrantSha256: predecessor, failedGateId, failedPosition,
    bindingRevision: w.binding.bindingRevision, correctedGrant,
    ownerReview: {
      terminalReceiptSha256: suite.hash(canonical(terminal)),
      tracePath: path.relative(ctx.project, traceFile), traceSha256: suite.hash(trace),
      traceProvenance: failedPosition === 1 ? 'Captured stderr from the exact failed case gate.'
        : 'Captured stdout from the exact prerequisite gate.',
      controllerPath: w.statement.controllerPath, controllerSha256: w.statement.controllerSha256,
      controllerInput: w.statement.controllerInput, controllerInputSha256: w.statement.controllerInputSha256,
      reviewPath: w.statement.reviewPath, reviewSha256: w.statement.reviewSha256,
      failurePoint: kind === compileRepair ? 'Compiler diagnostic before either behavior command.'
        : 'Tool checksum mismatch before the fixture can compile or start either behavior command.',
      effectClass: 'repeatable-private-local', localEffects: 'Owned local compile fixture and observed process starts.',
      historicalEffectsUnverified: true, corrections: changes,
    },
  };
  if ([retryV1, retryV2].includes(kind)) {
    packet.setupRetry = { rootGrantSha256: w.originalGrantSha256, cacheInventoryInput: cacheInput };
  }
  if (kind === retryV2) {
    packet.setupRetry.offlineCacheReceipts = Object.fromEntries(venues.map(venue => [venue,
      anchor(w, `${label}-${venue}-cache-receipt.json`, bytes({
        kind: 'kbd.offline-cache-receipt/v1', venue, status: 'PASS', originalGrantSha256: predecessor,
        cacheInventorySha256: correctedGrant.inputDigests[cacheInput], inputDigests: { [archivePath(venue)]: archiveDigest },
      })),
    ]));
  }
  extend?.(packet, trace);
  if (packet.nativeBuildContinuation) {
    const { macFailure, linuxReceipt, linuxContainerEvents } = packet.nativeBuildContinuation;
    policyFields.nativeBuildApproval = {
      controllerSha256: changes[packet.ownerReview.controllerPath].afterSha256,
      terminalReceiptSha256: packet.ownerReview.terminalReceiptSha256,
      macFailureSha256: macFailure.sha256,
      linuxReceiptSha256: linuxReceipt.sha256,
      linuxContainerEventsSha256: linuxContainerEvents.sha256,
    };
  }
  if (packet.caseSetupRecovery) {
    policyFields.caseSetupApproval = {
      corrections: changes,
      traceSha256: packet.ownerReview.traceSha256,
      predecessorAttemptSha256: packet.caseSetupRecovery.predecessorAttempt.sha256,
      passedPrerequisiteReceiptSha256: packet.caseSetupRecovery.passedPrerequisiteReceiptSha256,
      terminalReceiptSha256: packet.ownerReview.terminalReceiptSha256,
      ...(packet.caseSetupRecovery.productRepair && { productRepair: packet.caseSetupRecovery.productRepair }),
    };
  }
  const policyRaw = bytes(policyFields);
  fs.writeFileSync(policy, policyRaw, { mode: 0o600 });
  packet.ownerReview.policySha256 = suite.hash(policyRaw);
  return { signed: ctx.sign(packet, label), policy, packet };
}

function admit(w, request, label) {
  const result = JSON.parse(suite.success(w.recover(request.signed), label));
  assert.equal(result.grant.recoveredFrom, request.packet.originalGrantSha256);
  assert.deepEqual(result.grant.manifest, request.packet.correctedGrant);
  assert.deepEqual(result.grant.starts, {});
  return result.grantSha256;
}

function runFailed(w, digest, exit, expectedOperations) {
  suite.success(w.runItem(digest), 'dispatch the failing prerequisite');
  const { commands } = w.attempt(digest);
  assert.deepEqual(commands.map(step => [step.commandId, step.exitCode]), [['prepare', exit]]);
  const [step] = commands;
  assert.deepEqual(w.ctx.inspect().focusedGrants[digest].starts, { 0: step.gateId });
  assert.deepEqual(operations(w), expectedOperations);
  w.record(digest, 'NOT_EXERCISED', 'The prerequisite stopped before either behavior command.');
  assert.equal(w.observation(digest).entry.status, 'NOT_EXERCISED');
}

async function history(label, { startBehavior = false, setup = {} } = {}) {
  const oldSources = {
    'src/a.rs': `pub fn a() -> u8 { let answer: u8 = ${startBehavior ? '1' : '"broken"'}; answer }\n`,
    'src/b.rs': `pub fn b() -> u8 { let answer: u8 = ${startBehavior ? '2' : '"broken"'}; answer }\n`,
    'src/keep.rs': 'pub const KEEP: u8 = 5;\n',
  };
  const oldInventory = { regular: Object.fromEntries(Object.entries(oldSources).map(([file, content]) =>
    [file, { execBits: 0, sha256: suite.hash(content) }])), links: {}, runtimeStarts: 0 };
  const w = await recoveryWorld(suite, label, {
    controllerSource: controller, ...setup,
    setupInputs: binding => ({
      [cacheInput]: cacheInventory('original'), [sourceInput]: bytes(oldInventory),
      ...setup.setupInputs?.(binding, suite.hash(bytes(oldInventory))),
    }),
  });
  fs.mkdirSync(prepared(w, 'src'), { mode: 0o700 });
  for (const [file, content] of Object.entries(oldSources)) {
    fs.writeFileSync(prepared(w, file), content, { mode: 0o600 });
  }
  for (const venue of venues) {
    fs.mkdirSync(prepared(w, cacheBase(venue)), { mode: 0o700 });
    fs.writeFileSync(prepared(w, archivePath(venue)), archive, { mode: 0o600 });
  }
  const original = w.originalGrantSha256;
  const direct = admit(w, issue(w, original, { [toolPin]: `${suite.hash('still incorrect tool pin')}\n` },
    'direct-owner', ownerV1), 'admit direct owner recovery');
  runFailed(w, direct, 23, []);
  const retry = admit(w, issue(w, direct, { [cacheInput]: cacheInventory('retry-v1') },
    'setup-retry-v1', retryV1), 'admit v1 setup retry');
  runFailed(w, retry, 23, []);
  const toolDigest = suite.hash(fs.readFileSync(prepared(w, 'tool.mjs')));
  const request = issue(w, retry, { [cacheInput]: cacheInventory('offline-v2'), [toolPin]: `${toolDigest}\n` },
    'offline-retry-v2', retryV2);
  const offline = admit(w, request, 'admit v2 with exact cache receipts');
  if (startBehavior) {
    suite.success(w.runItem(offline), 'dispatch v2 build, case and control');
    assert.deepEqual(operations(w), operationOrder);
  } else {
    runFailed(w, offline, 47, ['prepare']);
  }
  return { w, oldSources, oldInventory, lineage: [original, direct, retry, offline], offline,
    cacheReceipts: Object.values(request.packet.setupRetry.offlineCacheReceipts) };
}

function repair(world, label, {
  predecessor = world.offline, files = repairedFiles, editInventory, editPacket, deriveSetup,
} = {}) {
  const { w, oldSources, oldInventory } = world;
  const nextInventory = structuredClone(oldInventory);
  const sourceChanges = Object.fromEntries(files.map((file, index) => {
    const content = oldSources[file].replace(/let answer: u8 = [^;]+;/, `let answer: u8 = ${7 + index};`);
    fs.writeFileSync(prepared(w, file), content, { mode: 0o600 });
    const beforeSha256 = oldInventory.regular[file].sha256;
    const afterSha256 = suite.hash(content);
    nextInventory.regular[file].sha256 = afterSha256;
    return [file, { beforeSha256, afterSha256 }];
  }));
  editInventory?.(nextInventory);
  const patch = files.map(file => `--- a/${file}\n+++ b/${file}\n@@ -1 +1 @@\n-${oldSources[file]}+${fs.readFileSync(prepared(w, file), 'utf8')}`).join('');
  const inventoryBytes = bytes(nextInventory);
  const derived = deriveSetup?.(suite.hash(inventoryBytes));
  return issue(w, predecessor, { [sourceInput]: inventoryBytes, ...derived?.corrections }, label, compileRepair, (packet, trace) => {
    const previousInventoryPath = `${label}-previous-inventory.json`;
    anchor(w, previousInventoryPath, bytes(oldInventory));
    packet.compileRepair = {
      sourceInventoryInput: sourceInput, previousInventoryPath,
      compilerLog: anchor(w, `${label}-compiler.log`, trace),
      reviewedPatch: anchor(w, `${label}-reviewed.patch`, patch), sourceChanges,
    };
    derived?.extend(packet);
    editPacket?.(packet);
  });
}

async function accepted() {
  const world = await history('accepted');
  const { w, lineage } = world;
  const before = w.ctx.inspect();
  const activePath = w.ctx.status().activePath;
  const priorAudit = w.ctx.audit();
  const priorEvidence = lineage.map((digest, index) => {
    const observation = w.observation(digest);
    const receipt = before.latestGateReceipts[focused(digest)];
    assert.equal(observation.entry.status, 'NOT_EXERCISED');
    assert.equal(receipt.outcome, 'failed');
    assert.equal(receipt.exitCode, index === 3 ? 47 : 23);
    assert.deepEqual(before.focusedGrants[digest].starts, { 0: receipt.gateId });
    return { attempt: w.attempt(digest), observation };
  });
  assert.equal(recoveries(priorAudit).length, 3);
  const request = repair(world, 'compile-repair');
  const proof = request.packet.compileRepair;
  assert.match(fs.readFileSync(path.join(w.ctx.project, proof.compilerLog.path), 'utf8'), /COMPILE_FIXTURE_E0308 src\/a\.rs/);
  const expectedInventory = structuredClone(world.oldInventory);
  for (const file of repairedFiles) {
    expectedInventory.regular[file].sha256 = suite.hash(fs.readFileSync(prepared(w, file)));
  }
  assert.deepEqual(JSON.parse(fs.readFileSync(prepared(w, sourceInput), 'utf8')), expectedInventory);
  const successor = admit(w, request, 'admit the reviewed two-file compile repair');
  const admitted = w.ctx.inspect();
  const journal = w.ctx.audit();
  assert.deepEqual(admitted.focusedGrants[successor].starts, {});
  assert.deepEqual(admitted.focusedGrants[successor].manifest.steps, before.focusedGrants[world.offline].manifest.steps);
  for (const file of [proof.previousInventoryPath, proof.compilerLog.path, proof.reviewedPatch.path,
    request.packet.ownerReview.reviewPath, ...world.cacheReceipts.map(receipt => receipt.path)]) {
    fs.unlinkSync(path.join(w.ctx.project, file));
  }
  fs.unlinkSync(request.policy);
  fs.unlinkSync(request.signed.authorization);
  fs.unlinkSync(request.signed.signature);
  assert.deepEqual(w.ctx.inspect(), admitted);
  assert.deepEqual(w.ctx.audit(), journal);
  assert.deepEqual(operations(w), ['prepare']);

  suite.success(w.runItem(successor), 'dispatch the repaired build, case and control');
  const attempt = w.attempt(successor);
  assert.deepEqual(attempt.commands.map(step => step.commandId), operationOrder);
  assert.deepEqual(attempt.commands.map(step => step.exitCode), [0, 0, 0]);
  assert.deepEqual(operations(w), ['prepare', ...operationOrder]);
  w.record(successor, 'PASS', 'The repaired build, case and control started once in the original order.');
  assert.equal(w.observation(successor).entry.status, 'PASS');

  const replay = w.ctx.inspect();
  for (const [index, digest] of lineage.entries()) {
    assert.deepEqual(replay.focusedGrants[digest], before.focusedGrants[digest]);
    assert.deepEqual(replay.latestGateReceipts[focused(digest)], before.latestGateReceipts[focused(digest)]);
    assert.deepEqual(w.attempt(digest), priorEvidence[index].attempt);
    assert.deepEqual(w.observation(digest), priorEvidence[index].observation);
  }
  assert.equal(replay.membershipSha256, w.membershipSha256);
  assert.deepEqual(replay.activeGates, {});
  assert.deepEqual(w.ctx.status().activePath, activePath);
  assert.deepEqual(w.disposition().binding, w.binding);
  assert.equal(w.ctx.status().phases[w.ctx.phase].changes.C2.tasks.T2.status, 'pending');
  const gates = attempt.commands.map(command => command.gateId);
  assert.deepEqual(Object.values(replay.focusedGrants[successor].starts), gates);
  for (const [position, gateId] of gates.entries()) {
    const receipt = replay.latestGateReceipts[focused(successor, position)];
    assert.equal(receipt.gateId, gateId);
    assert.equal(receipt.outcome, 'passed');
    assert.equal(receipt.exitCode, 0);
  }
  const audit = w.ctx.audit();
  assert.deepEqual(audit.slice(0, priorAudit.length), priorAudit);
  assert.equal(recoveries(audit).length, 4);
  const event = recoveries(audit).at(-1);
  const recovery = event.kind.payload.recovery;
  assert.ok(event.signature && recovery.ownerPolicy);
  assert.equal(recovery.authority.manifestSha256, successor);
  assert.deepEqual(JSON.parse(recovery.authority.manifestRaw), request.packet);
  const starts = audit.filter(({ kind }) => kind.type === 'gate_started' && gates.includes(kind.payload.gate.id));
  const finishes = audit.filter(({ kind }) => kind.type === 'focused_validation_finished' && gates.includes(kind.payload.receipt.gateId));
  assert.deepEqual(starts.map(event => event.kind.payload.gate.id), gates);
  assert.deepEqual(finishes.map(event => event.kind.payload.receipt.gateId), gates);
  assert.ok([...starts, ...finishes].every(event => event.signature));
  assert.deepEqual(operations(w), ['prepare', ...operationOrder]);
  return { lineage, priorFailedGates: lineage.map(digest => before.latestGateReceipts[focused(digest)].gateId),
    priorObservations: priorEvidence.map(({ observation }) => observation.entry.status),
    successor, gates, operations: operationOrder, replayWithoutProofOrPolicy: true,
    membershipSha256: replay.membershipSha256, sourceChanges: proof.sourceChanges };
}

async function denied() {
  const world = await history('denied');
  const { w } = world;
  const refused = [];
  function deny(fixture, label, reason, options) {
    const { w } = fixture;
    const request = repair(fixture, label, options);
    const before = w.ctx.inspect();
    const audit = w.ctx.audit();
    const physical = w.oracle();
    suite.refuse(w.recover(request.signed), reason, label);
    assert.deepEqual(w.ctx.inspect(), before);
    assert.deepEqual(w.ctx.audit(), audit);
    assert.deepEqual(w.oracle(), physical);
    refused.push(label);
  }
  deny(world, 'wrong-predecessor', /exact v2 offline recovery lineage/, { predecessor: world.lineage[2] });
  deny(world, 'changed-compiler-log-bytes', /compile repair evidence bytes changed/, { editPacket: packet => {
    const file = path.join(w.ctx.project, packet.compileRepair.compilerLog.path);
    fs.appendFileSync(file, 'Unreviewed compiler log line\n');
  } });
  deny(world, 'changed-reviewed-patch-bytes', /compile repair evidence bytes changed/, { editPacket: packet => {
    const file = path.join(w.ctx.project, packet.compileRepair.reviewedPatch.path);
    fs.appendFileSync(file, 'Unreviewed patch line\n');
  } });
  deny(world, 'wrong-prior-inventory-digest', /compile repair evidence bytes changed/, { editPacket: packet => {
    const file = path.join(w.ctx.project, packet.compileRepair.previousInventoryPath);
    fs.appendFileSync(file, ' ');
  } });
  deny(world, 'expanded-inventory', /inventory changes more than the reviewed source hashes/, {
    editInventory: inventory => { inventory.regular['src/extra.rs'] = { execBits: 0, sha256: suite.hash('extra') }; },
  });
  deny(world, 'expanded-patch-scope', /patch.*(?:scope|paths|source changes|source hashes|match)/, { editPacket: packet => {
    const file = path.join(w.ctx.project, packet.compileRepair.reviewedPatch.path);
    fs.appendFileSync(file, '--- a/src/keep.rs\n+++ b/src/keep.rs\n@@ -1 +1 @@\n-pub const KEEP: u8 = 5;\n+pub const KEEP: u8 = 6;\n');
    packet.compileRepair.reviewedPatch.sha256 = suite.hash(fs.readFileSync(file));
  } });
  deny(world, 'wrong-source-preimage', /source preimage is not the recorded/, { editPacket: packet => {
    packet.compileRepair.sourceChanges['src/a.rs'].beforeSha256 = suite.hash('unrelated source preimage');
  } });
  deny(world, 'changed-ordered-command', /ordered commands differ/, { editPacket: packet => {
    packet.correctedGrant.steps[0].argv[2] = 'different-build';
  } });
  const started = await history('already-started', { startBehavior: true });
  deny(started, 'prior-downstream-starts', /without downstream starts/);

  // Keep one broken source so the valid one-file repair settles at the build.
  fs.writeFileSync(prepared(w, 'src/b.rs'), world.oldSources['src/b.rs']);
  const request = repair(world, 'consume-compile-repair', { files: ['src/a.rs'] });
  const successor = admit(w, request, 'consume the compile repair edge with one broken source remaining');
  deny(world, 'duplicate-compile-repair', /recovery edge is already spent/, { files: ['src/a.rs'] });
  runFailed(w, successor, 47, ['prepare', 'prepare']);
  const failed = w.ctx.inspect();
  const audit = w.ctx.audit();
  for (const position of [1, 2]) {
    suite.refuse(w.runPosition(successor, position), /predecessor|order|previous|position/,
      `failed build blocks position ${position}`);
  }
  assert.deepEqual(w.ctx.inspect(), failed);
  assert.deepEqual(w.ctx.audit(), audit);
  assert.deepEqual(operations(w), ['prepare', 'prepare']);
  assert.equal(recoveries(audit).length, 4);
  return { refused, successor, failedBuildExit: 47, failedBuildBehaviorStarts: 0 };
}

const nativeKind = 'kbd.focused-native-build-continuation/v1';
const nativePlan = 'build-plan.json';
const nativeFixture = 'fixture-set.json';
const linuxRow = 'linux/build-server-full';
const linuxReceipt = 'receipts/graph-build-linux-build-server-full.json';
const linuxLog = 'receipts/graph-build-linux-build-server-full.log';
const linuxBinary = 'linux/server-full/debug/universal-agent-runtime';
const macLog = 'receipts/graph-build-macos-macos-build-server-full.log';
const linuxContainerEvents = 'linux-container-events.ndjson';
const nativeArgv = ['cargo', 'build', '--locked', '--offline', '--features', 'server-full'];
const macSocketError = 'sccache rustc -vV: path must be shorter than SUN_LEN\n';
const remainingBuilds = [
  'macos/build-server-full', 'linux/build-external-identity-provider', 'macos/build-external-identity-provider',
];
const containment = {
  containerId: suite.hash('disposable Linux build process'),
  containerAbsent: true,
  daemonId: 'disposable-daemon',
  imageId: `sha256:${suite.hash('disposable image')}`,
};

// The physical recorder and filesystem evidence qualify native KBD recovery
// in a disposable journal. This fixture performs no UAR product builds.
const nativeController = controller.replace("  console.log('COMPILE_FIXTURE_OK');", `
  fs.mkdirSync('receipts', {recursive:true});
  fs.mkdirSync('linux/server-full/debug', {recursive:true});
  const fixture = JSON.parse(fs.readFileSync(process.env.UAR_B4_FIXTURE_SET));
  const log = '    Finished disposable fixture build\\n';
  const binary = 'disposable retained image for the KBD integration\\n';
  const checksum = value => createHash('sha256').update(value).digest('hex');
  const logPath = ${JSON.stringify(linuxLog)};
  const artifactPath = ${JSON.stringify(linuxBinary)};
  const physicalStart = ${JSON.stringify(linuxRow)};
  const pause = () => new Promise(resolve => setTimeout(resolve, 20));
  const eventPath = ${JSON.stringify(linuxContainerEvents)};
  const container = ${JSON.stringify(containment)};
  function recordContainerEvent(Action) {
    fs.appendFileSync(eventPath, JSON.stringify({
      Action, Type:'container', timeNano:Date.now() * 1e6,
      Actor:{ID:container.containerId, Attributes:{image:container.imageId,
        ...(Action === 'die' ? {exitCode:'0'} : {})}},
    })+'\\n');
  }
  recordContainerEvent('start');
  await pause();
  fs.appendFileSync(process.env.ORACLE, JSON.stringify({operation:physicalStart,pid:process.pid})+'\\n');
  fs.writeFileSync(logPath, log, {flag:'wx'});
  fs.writeFileSync(artifactPath, binary, {flag:'wx',mode:0o700});
  fs.writeFileSync(${JSON.stringify(linuxReceipt)}, JSON.stringify({
    kind:'uar.b4-native-build-observation/v1',
    lineage:{venue:'linux',attemptId:fixture.attemptId,contractDigest:fixture.contractDigest,
      candidateSourceSha256:fixture.candidateSourceSha256},
    observation:{physicalStart,argv:${JSON.stringify(nativeArgv)},cwd:'.',exitCode:0,signal:null,
      childSettled:true,logPath,artifactPath,logSha256:checksum(log),artifactSha256:checksum(binary)},
  })+'\\n', {flag:'wx'});
  recordContainerEvent('die');
  await pause();
  recordContainerEvent('destroy');
  await pause();
  const macFailure = ${JSON.stringify(macSocketError)};
  fs.writeFileSync(${JSON.stringify(macLog)}, macFailure, {flag:'wx'});
  process.stdout.write(macFailure);
  await pause();
  process.exit(49);`);
const continuedController = controller.replace("  console.log('COMPILE_FIXTURE_OK');", `
  const plan = JSON.parse(fs.readFileSync(${JSON.stringify(nativePlan)}));
  const receiptSha256 = createHash('sha256').update(fs.readFileSync(${JSON.stringify(linuxReceipt)})).digest('hex');
  if (plan.build.macos.buildEnvironment.RUSTC_WRAPPER !== ''
      || plan.build.linux.retainedServerFull.receiptSha256 !== receiptSha256) process.exit(66);
  for (const operation of ${JSON.stringify(remainingBuilds)}) {
    const result = spawnSync(process.execPath, ['tool.mjs',operation], {stdio:'inherit'});
    if (result.status !== 0) process.exit(result.status ?? 70);
  }`);

function nativeInputs(binding, sourceSha256) {
  const identity = {
    attemptId: 'native-build-fixture',
    contractDigest: binding.contractDigest,
    candidateSourceSha256: sourceSha256,
  };
  const plan = {
    ...identity,
    sourceFiles: { path: sourceInput, sha256: sourceSha256 },
    build: {
      commands: [{ id: 'build-server-full', kind: 'build', cwd: '.', argv: nativeArgv }],
      linux: { daemonId: containment.daemonId, imageId: containment.imageId },
      macos: { buildEnvironment: { CARGO_NET_OFFLINE: 'true' } },
    },
    schedule: { starts: [{ id: linuxRow }] },
  };
  return {
    [nativePlan]: bytes(plan),
    [nativeFixture]: bytes({ ...identity, packetStartedMonotonicNs: '1' }),
  };
}

async function nativeHistory(label, { setup = {}, beforeCompile } = {}) {
  const world = await history(label, {
    setup: {
      controllerSource: nativeController,
      behaviorEntry: 'tool.mjs',
      stepEnv: { UAR_B4_FIXTURE_SET: nativeFixture },
      setupInputs: nativeInputs,
      ...setup,
    },
  });
  const { w } = world;
  beforeCompile?.(world);
  const request = repair(world, 'prior-compile-repair', { deriveSetup: sourceSha256 => {
    const oldPlan = fs.readFileSync(prepared(w, nativePlan));
    const oldFixture = fs.readFileSync(prepared(w, nativeFixture));
    const plan = JSON.parse(oldPlan);
    const fixture = JSON.parse(oldFixture);
    plan.sourceFiles.sha256 = sourceSha256;
    plan.candidateSourceSha256 = sourceSha256;
    fixture.candidateSourceSha256 = sourceSha256;
    fixture.packetStartedMonotonicNs = '2';
    return {
      corrections: { [nativePlan]: bytes(plan), [nativeFixture]: bytes(fixture) },
      extend: packet => {
        packet.ownerReview.controllerInput = nativePlan;
        packet.ownerReview.controllerInputSha256 = suite.hash(oldPlan);
        packet.compileRepair.derivedInputs = {
          plan: { input: nativePlan, previousPath: anchor(w, 'first-plan.json', oldPlan).path },
          fixture: { input: nativeFixture, previousPath: anchor(w, 'first-fixture.json', oldFixture).path },
        };
      },
    };
  } });
  const compilerGrant = admit(w, request, 'admit the prior compile repair');
  runFailed(w, compilerGrant, 49, ['prepare', 'prepare', linuxRow]);
  const receiptBytes = fs.readFileSync(prepared(w, linuxReceipt));
  return {
    ...world, compilerGrant,
    retained: { receiptSha256: suite.hash(receiptBytes), containment },
    observation: JSON.parse(receiptBytes).observation,
    priorPlan: fs.readFileSync(prepared(w, nativePlan)),
    priorFixture: fs.readFileSync(prepared(w, nativeFixture)),
    lineage: [...world.lineage, compilerGrant],
  };
}

function continuation(world, label, { editPlan, editPacket, nextController = continuedController } = {}) {
  const { w, priorPlan, priorFixture, retained } = world;
  const plan = JSON.parse(priorPlan);
  plan.build.macos.buildEnvironment.RUSTC_WRAPPER = '';
  plan.build.linux.retainedServerFull = retained;
  editPlan?.(plan);
  const fixture = JSON.parse(priorFixture);
  fixture.packetStartedMonotonicNs = '3';
  return issue(w, world.compilerGrant, { 'runner.mjs': nextController,
    [nativePlan]: bytes(plan), [nativeFixture]: bytes(fixture) }, label, nativeKind, (packet, trace) => {
    assert.match(trace.toString('utf8'), /sccache rustc -vV.*shorter than SUN_LEN/);
    packet.ownerReview.controllerInput = nativePlan;
    packet.ownerReview.controllerInputSha256 = suite.hash(priorPlan);
    packet.ownerReview.failurePoint = 'Mac sccache socket failure after the Linux build settled.';
    packet.ownerReview.localEffects = 'Reuse the settled Linux row, then run the remaining builds, case and control.';
    const macFailure = fs.readFileSync(prepared(w, macLog));
    const containerEvents = fs.readFileSync(prepared(w, linuxContainerEvents));
    packet.nativeBuildContinuation = {
      previousPlanPath: anchor(w, `${label}-prior-plan.json`, priorPlan).path,
      previousControllerPath: anchor(w, `${label}-prior-runner.mjs`, nativeController).path,
      fixture: { input: nativeFixture, previousPath: anchor(w, `${label}-prior-fixture.json`, priorFixture).path },
      macFailure: anchor(w, `${label}-mac-failure.log`, macFailure),
      linuxReceipt: { path: linuxReceipt, sha256: retained.receiptSha256 },
      linuxContainerEvents: anchor(w, `${label}-container-events.ndjson`, containerEvents),
    };
    editPacket?.(packet);
  });
}

async function nativeAccepted() {
  const world = await nativeHistory('native-accepted');
  const { w, lineage, retained, observation } = world;
  const before = w.ctx.inspect();
  const activePath = w.ctx.status().activePath;
  const priorAudit = w.ctx.audit();
  const request = continuation(world, 'native-continuation');
  const successor = admit(w, request, 'admit the native continuation once');
  const admitted = w.ctx.inspect();
  const admittedAudit = w.ctx.audit();
  const proof = request.packet.nativeBuildContinuation;
  for (const file of [
    proof.previousPlanPath, proof.previousControllerPath, proof.fixture.previousPath,
    proof.macFailure.path, proof.linuxContainerEvents.path, request.packet.ownerReview.reviewPath,
  ]) fs.unlinkSync(path.join(w.ctx.project, file));
  for (const file of [request.policy, request.signed.authorization, request.signed.signature]) fs.unlinkSync(file);
  assert.deepEqual(w.ctx.inspect(), admitted);
  assert.deepEqual(w.ctx.audit(), admittedAudit);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow]);

  suite.success(w.runItem(successor), 'run the continued prerequisite and dependent case and control');
  const attempt = w.attempt(successor);
  assert.deepEqual(attempt.commands.map(step => [step.commandId, step.exitCode]), operationOrder.map(id => [id, 0]));
  w.record(successor, 'PASS', 'The retained Linux row was reused and the remaining actions ran in order.');
  assert.equal(w.observation(successor).entry.status, 'PASS');
  assert.equal(suite.hash(fs.readFileSync(prepared(w, linuxReceipt))), retained.receiptSha256);
  assert.equal(suite.hash(fs.readFileSync(prepared(w, linuxLog))), observation.logSha256);
  assert.equal(suite.hash(fs.readFileSync(prepared(w, linuxBinary))), observation.artifactSha256);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds, 'case', 'control']);

  const replay = w.ctx.inspect();
  for (const digest of lineage) {
    assert.deepEqual(replay.focusedGrants[digest], before.focusedGrants[digest]);
    assert.deepEqual(replay.latestGateReceipts[focused(digest)], before.latestGateReceipts[focused(digest)]);
    assert.equal(w.observation(digest).entry.status, 'NOT_EXERCISED');
  }
  assert.equal(replay.membershipSha256, w.membershipSha256);
  assert.deepEqual(replay.activeGates, {});
  assert.deepEqual(w.ctx.status().activePath, activePath);
  assert.deepEqual(w.disposition().binding, w.binding);
  const gates = attempt.commands.map(command => command.gateId);
  assert.deepEqual(Object.values(replay.focusedGrants[successor].starts), gates);
  for (const [position, gateId] of gates.entries()) {
    const receipt = replay.latestGateReceipts[focused(successor, position)];
    assert.equal(receipt.gateId, gateId);
    assert.equal(receipt.outcome, 'passed');
    assert.equal(receipt.exitCode, 0);
  }
  const audit = w.ctx.audit();
  assert.deepEqual(audit.slice(0, priorAudit.length), priorAudit);
  assert.equal(recoveries(audit).length, 5);
  const recovery = recoveries(audit).at(-1);
  assert.ok(recovery.signature);
  assert.deepEqual(JSON.parse(recovery.kind.payload.recovery.authority.manifestRaw), request.packet);
  return {
    lineage, priorFailedGates: lineage.map(digest => before.latestGateReceipts[focused(digest)].gateId),
    successor, gates, operations: operationOrder, replayWithoutProofOrPolicy: true,
    retainedLinuxSha256: observation.artifactSha256, retainedLinuxBuildStarts: 1,
    remainingBuildStarts: remainingBuilds, membershipSha256: replay.membershipSha256,
  };
}

async function nativeDenied() {
  const world = await nativeHistory('native-denied');
  const { w } = world;
  const refused = [];
  function deny(label, request, reason) {
    const before = w.ctx.inspect();
    const audit = w.ctx.audit();
    const physical = w.oracle();
    suite.refuse(w.recover(request.signed), reason, label);
    assert.deepEqual(w.ctx.inspect(), before);
    assert.deepEqual(w.ctx.audit(), audit);
    assert.deepEqual(w.oracle(), physical);
    refused.push(label);
  }
  const failedBuildAudit = w.ctx.audit();
  for (const position of [1, 2]) {
    suite.refuse(w.runPosition(world.compilerGrant, position), /predecessor|order|previous|position/,
      `failed native build blocks position ${position}`);
  }
  assert.deepEqual(w.ctx.audit(), failedBuildAudit);
  deny('changed-mac-wrapper', continuation(world, 'changed-mac-wrapper', {
    editPlan: plan => { plan.build.macos.buildEnvironment.RUSTC_WRAPPER = 'sccache'; },
  }), /outside the retained Linux build and empty Mac wrapper/);

  const changedReceipt = continuation(world, 'changed-linux-receipt');
  const file = prepared(w, linuxReceipt);
  const original = `${file}.original`;
  fs.renameSync(file, original);
  try {
    fs.writeFileSync(file, Buffer.concat([fs.readFileSync(original), Buffer.from(' ')]), {flag:'wx'});
    deny('changed-linux-receipt', changedReceipt, /native build evidence bytes changed/);
  } finally {
    fs.renameSync(original, file);
  }
  deny('changed-ordered-command', continuation(world, 'changed-ordered-command', {
    editPacket: packet => { packet.correctedGrant.steps[0].argv[2] = 'other-build'; },
  }), /ordered commands differ/);

  const request = continuation(world, 'native-first-admission');
  const successor = admit(w, request, 'consume the native recovery edge');
  deny('duplicate-native-continuation', continuation(world, 'duplicate-native-continuation'),
    /recovery edge is already spent/);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow]);
  return { refused, successor, failedBuildBehaviorStarts: 0 };
}

const caseSupport = 'case-support.mjs';
const caseSetupTool = `import fs from 'node:fs';
import { spawnSync } from 'node:child_process';
import { ready } from './case-support.mjs';
const operation = process.argv[2];
if (operation === 'case' && !ready) {
  const {attempt, contractDigest, candidateSourceSha256} = JSON.parse(fs.readFileSync(process.env.UAR_B4_FIXTURE_SET));
  console.error(JSON.stringify({kind:'uar.b4-guarded-command/v1', commandId:'case',
    disposition:'BLOCKED', cucumberStarts:0, reason:'disposable launcher export missing',
    attempt, contractDigest, candidateSourceSha256}));
  process.exit(51);
}
fs.appendFileSync(process.env.ORACLE, JSON.stringify({operation, pid:process.pid})+'\\n');
if (operation === 'case' && ready === 'fail-started') {
  const child = spawnSync(process.execPath, ['-e', 'process.exit(87)']);
  if (child.error) throw child.error;
  // Disposable worker processes and a private slot provide the settlement fixture.
  const graphWorkerSettlement = ['macos', 'linux'].map(venue => {
    const runtime = fs.mkdtempSync('case-runtime-');
    const container = venue === 'linux' ? fs.mkdtempSync('case-container-slot-') : null;
    try {
      const { status, signal, error } = spawnSync(process.execPath, ['-e',
        'console.error(process.argv[1] + " disposable worker settled")', venue], {cwd:runtime, stdio:'inherit'});
      if (error) throw error;
      fs.rmdirSync(runtime);
      if (container) fs.rmdirSync(container);
      return { venue, forced:false, runtimeDirectoryAbsent:!fs.existsSync(runtime),
        result:{code:status, signal}, ...(container && {
          containerAbsent:!fs.existsSync(container), containerId:${JSON.stringify(containment.containerId)},
        }) };
    } finally {
      if (fs.existsSync(runtime)) fs.rmdirSync(runtime);
      if (container && fs.existsSync(container)) fs.rmdirSync(container);
    }
  });
  const {attempt, contractDigest, candidateSourceSha256, packetStartedMonotonicNs} =
    JSON.parse(fs.readFileSync(process.env.UAR_B4_FIXTURE_SET));
  const settledMonotonicNs = (BigInt(packetStartedMonotonicNs) + 1n).toString();
  console.error(JSON.stringify({kind:'uar.b4-guarded-command/v1', commandId:'case',
    disposition:'UNRECONCILED_CHILD', cucumberStarts:1, physicalStart:'macos/controller/case',
    reason:'disposable started case failed', attempt, contractDigest, candidateSourceSha256,
    child:{childSettled:true, exitCode:child.status, signal:child.signal, stopped:null, settledMonotonicNs},
    graphWorkerSettlement}));
  process.exit(52);
}
`;
const productSlots = [linuxRow, remainingBuilds[0]];
const identitySlots = remainingBuilds.slice(1);
const identityArtifactPaths = Object.fromEntries(identitySlots.map(slot =>
  [slot, `receipts/${slot.replace('/', '-')}.fixture`]));
const productCaseTool = caseSetupTool + `
const identity = ${JSON.stringify(identityArtifactPaths)}[operation];
if (identity) fs.writeFileSync(identity, 'disposable identity '+operation+'\\n', {flag:'wx'});
`;
const passedCasePrerequisite = continuedController.replace(
  "    const result = spawnSync(process.execPath, ['tool.mjs',operation], {stdio:'inherit'});",
  "    const result = spawnSync(process.execPath, ['tool.mjs',operation], {stdio:'ignore'});",
).replace(
  '  }\n  process.exit(0);',
  `  }
  const {attemptId, contractDigest, candidateSourceSha256} = plan;
  ${settledProductMode ? `const identityArtifacts = Object.fromEntries(
    Object.entries(${JSON.stringify(identityArtifactPaths)}).map(([slot, file]) =>
      [slot, createHash('sha256').update(fs.readFileSync(file)).digest('hex')]));
  ` : ''}
  console.log(JSON.stringify({kind:'uar.graph06-build-prerequisite/v1', attemptId, contractDigest,
    candidateSourceSha256, settled:${JSON.stringify([linuxRow, ...remainingBuilds])}
    ${settledProductMode ? ', identityArtifacts' : ''}}));
  process.exit(0);`,
);
const retainedCasePrerequisite = controller.replace("  console.log('COMPILE_FIXTURE_OK');", `
  const {build} = JSON.parse(fs.readFileSync(${JSON.stringify(nativePlan)}));
  const actual = createHash('sha256').update(fs.readFileSync(${JSON.stringify(linuxReceipt)})).digest('hex');
  if (actual !== build.linux.retainedServerFull.receiptSha256) process.exit(66);
  console.log(JSON.stringify(build.retainedPrerequisite.result));`);
const selectiveProductPrerequisite = controller.replace("  console.log('COMPILE_FIXTURE_OK');", `
  const plan = JSON.parse(fs.readFileSync(${JSON.stringify(nativePlan)}));
  const fixture = JSON.parse(fs.readFileSync(process.env.UAR_B4_FIXTURE_SET));
  const checksum = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
  const source = checksum(plan.sourceFiles.path);
  const prior = plan.build.retainedIdentityPrerequisite.result;
  if (source !== plan.sourceFiles.sha256 || source !== fixture.candidateSourceSha256
      || source === prior.candidateSourceSha256
      || plan.build.retainedPrerequisite || plan.build.linux.retainedServerFull) process.exit(67);
  for (const [slot, file] of Object.entries(${JSON.stringify(identityArtifactPaths)})) {
    if (checksum(file) !== prior.identityArtifacts[slot]) process.exit(68);
  }
  const rebuilt = ${JSON.stringify(productSlots)};
  for (const slot of rebuilt) {
    const child = spawnSync(process.execPath, ['tool.mjs',slot], {stdio:'ignore'});
    if (child.error) throw child.error;
    if (child.status !== 0) process.exit(child.status ?? 70);
  }
  console.log(JSON.stringify({candidateSourceSha256:source, rebuilt, identityArtifacts:prior.identityArtifacts}));
`);

function refuseWithoutEffects(w, request, reason, label) {
  const state = w.ctx.inspect();
  const audit = w.ctx.audit();
  const physical = w.oracle();
  suite.refuse(w.recover(request.signed), reason, label);
  assert.deepEqual(w.ctx.inspect(), state);
  assert.deepEqual(w.ctx.audit(), audit);
  assert.deepEqual(w.oracle(), physical);
}

function refuseUnrelatedReviewedHunk(world) {
  const label = 'reviewed-hunks-differ';
  const request = repair(world, label, { editPacket: packet => {
    const patch = packet.compileRepair.reviewedPatch;
    const file = path.join(world.w.ctx.project, patch.path);
    const original = fs.readFileSync(file, 'utf8');
    const changed = original.replace('let answer: u8 = 7;', 'let answer: u8 = 42;');
    assert.notEqual(changed, original);
    fs.writeFileSync(file, changed);
    patch.sha256 = suite.hash(changed);
  } });
  refuseWithoutEffects(world.w, request, /compile repair patch does not match the pinned source bytes/, label);
}

async function caseSetupHistory(label, { beforeCompile } = {}) {
  const world = await nativeHistory(label, {
    beforeCompile,
    setup: {
      toolSource: settledProductMode ? productCaseTool : caseSetupTool,
      setupInputs: (binding, sourceSha256) => {
        const inputs = nativeInputs(binding, sourceSha256);
        const fixture = { ...JSON.parse(inputs[nativeFixture]), attempt: 1 };
        return { ...inputs, [nativeFixture]: bytes(fixture), [caseSupport]: 'export const ready = false;\n' };
      },
    },
  });
  const { w } = world;
  const predecessor = admit(w, continuation(world, 'prior-native-continuation', {
    nextController: passedCasePrerequisite,
  }), 'admit the native continuation before the blocked case');
  suite.success(w.runItem(predecessor), 'run the native prerequisite and blocked case');
  const attempt = w.attempt(predecessor);
  const [passed, failed] = attempt.commands;
  assert.deepEqual(attempt.commands.map(step => [step.commandId, step.outcome, step.exitCode]), [
    ['prepare', 'passed', 0], ['case', 'failed', 51],
  ]);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds]);
  w.record(predecessor, 'NOT_EXERCISED', 'The signed native prerequisite passed and the case never started.');
  assert.equal(w.observation(predecessor).entry.status, 'NOT_EXERCISED');

  const attemptDir = path.join(w.ctx.phaseDir, 'evidence/items', w.manifest.scenarioId, `focused-${predecessor}`);
  const priorResult = JSON.parse(fs.readFileSync(path.join(attemptDir, passed.stdout.path)));
  const guard = JSON.parse(fs.readFileSync(path.join(attemptDir, failed.stderr.path), 'utf8').split('\n')[0]);
  assert.equal(guard.cucumberStarts, 0);
  assert.deepEqual(priorResult.settled, [linuxRow, ...remainingBuilds]);
  return {
    ...world, predecessor, attemptDir, priorResult, passed, failed, guard,
    priorCasePlan: fs.readFileSync(prepared(w, nativePlan)),
    priorCaseFixture: fs.readFileSync(prepared(w, nativeFixture)),
    priorController: passedCasePrerequisite,
    lineage: [...world.lineage, predecessor],
  };
}

function issueCaseSetup(world, label, {
  editPlan, editFixture, editPacket, kind = caseSetupKind, support = 'export const ready = true;\n', product,
} = {}) {
  const { w, predecessor, priorResult, priorCasePlan, priorCaseFixture, priorController, attemptDir, passed } = world;
  const started = kind === startedCaseKind;
  const result = { gateId: passed.gateId, stdoutSha256: passed.stdout.sha256, result: priorResult };
  const plan = JSON.parse(priorCasePlan);
  const fixture = JSON.parse(priorCaseFixture);
  if (product) {
    delete plan.build.retainedPrerequisite;
    delete plan.build.linux.retainedServerFull;
    plan.build.retainedIdentityPrerequisite = structuredClone(result);
    const digest = suite.hash(product.inventory);
    plan.sourceFiles.sha256 = digest;
    plan.candidateSourceSha256 = digest;
    fixture.candidateSourceSha256 = digest;
  } else {
    plan.build.retainedPrerequisite = structuredClone(result);
  }
  editPlan?.(plan);
  const previousClock = BigInt(fixture.packetStartedMonotonicNs);
  fixture.packetStartedMonotonicNs = (previousClock + (started ? 2n : 1n)).toString();
  editFixture?.(fixture);
  const predecessorAttempt = path.join(attemptDir, 'attempt.json');
  const receipt = w.ctx.inspect().latestGateReceipts[focused(predecessor)];
  return issue(w, predecessor, {
    ...(!started && { 'runner.mjs': retainedCasePrerequisite }),
    ...(product && { 'runner.mjs': selectiveProductPrerequisite, [sourceInput]: product.inventory }),
    [nativePlan]: bytes(plan),
    [nativeFixture]: bytes(fixture),
    [caseSupport]: support,
  }, label, kind, packet => {
    packet.ownerReview.controllerInput = nativePlan;
    packet.ownerReview.controllerInputSha256 = suite.hash(priorCasePlan);
    packet.ownerReview.controllerSha256 = suite.hash(priorController);
    packet.ownerReview.failurePoint = started ? 'The started case failed and both private workers settled.'
      : 'The case launcher reported zero scenario starts.';
    packet.ownerReview.localEffects = product
      ? 'Verify both retained identity artifacts and rebuild the two affected server slots before the same case and control.'
      : 'Verify retained receipts before the same case and control.';
    packet.caseSetupRecovery = {
      previousPlanPath: anchor(w, `${label}-prior-plan.json`, priorCasePlan).path,
      previousControllerPath: anchor(w, `${label}-prior-runner.mjs`, priorController).path,
      fixture: { input: nativeFixture, previousPath: anchor(w, `${label}-prior-fixture.json`, priorCaseFixture).path },
      supportInputs: [caseSupport],
      predecessorAttempt: {
        path: path.relative(w.ctx.project, predecessorAttempt),
        sha256: suite.hash(fs.readFileSync(predecessorAttempt)),
      },
      passedPrerequisiteReceiptSha256: suite.hash(canonical(receipt)),
      ...(product && { productRepair: product.evidence }),
    };
    editPacket?.(packet);
  });
}

async function caseSetupAccepted() {
  return verifyCaseRecovery(await caseSetupHistory('case-setup-accepted'), caseSetupKind);
}

function verifyCaseRecovery(world, kind, issueRecovery = issueCaseSetup) {
  const { w, predecessor, priorResult, lineage, retained, observation } = world;
  const before = w.ctx.inspect();
  const auditBefore = w.ctx.audit();
  const evidenceBefore = lineage.map(digest => [w.attempt(digest), w.observation(digest)]);
  const physicalBefore = operations(w);
  const request = issueRecovery(world, 'case-recovery', { kind });
  const successor = admit(w, request, 'admit the reviewed case recovery');
  const priorGrant = before.focusedGrants[predecessor].manifest;
  const proof = request.packet.caseSetupRecovery;
  const product = proof.productRepair;
  assert.deepEqual(request.packet.correctedGrant.steps, priorGrant.steps);
  if (kind === startedCaseKind) {
    const runnerChanged = request.packet.correctedGrant.inputDigests['runner.mjs'] !== priorGrant.inputDigests['runner.mjs'];
    assert.equal(runnerChanged, Boolean(product));
    assert.notEqual(request.packet.correctedGrant.inputDigests[caseSupport], priorGrant.inputDigests[caseSupport]);
  }
  const admitted = w.ctx.inspect();
  const admittedAudit = w.ctx.audit();
  for (const file of [proof.previousPlanPath, proof.previousControllerPath, proof.fixture.previousPath,
    request.packet.ownerReview.reviewPath,
    ...(product ? [product.sourceInventory.previousPath, product.reviewedPatch.path] : [])]) {
    fs.unlinkSync(path.join(w.ctx.project, file));
  }
  for (const file of [request.policy, request.signed.authorization, request.signed.signature]) fs.unlinkSync(file);
  assert.deepEqual(w.ctx.inspect(), admitted);
  assert.deepEqual(w.ctx.audit(), admittedAudit);
  assert.deepEqual(operations(w), physicalBefore);

  suite.success(w.runItem(successor), 'run the repaired prerequisite, case and control');
  const attempt = w.attempt(successor);
  assert.deepEqual(attempt.commands.map(step => [step.commandId, step.outcome, step.exitCode]),
    operationOrder.map(id => [id, 'passed', 0]));
  const successorDir = path.join(path.dirname(world.attemptDir), `focused-${successor}`);
  const prepOutput = fs.readFileSync(path.join(successorDir, attempt.commands[0].stdout.path));
  const rebuilt = product ? productSlots : [];
  const preparation = JSON.parse(prepOutput);
  if (product) {
    assert.deepEqual(preparation, {
      candidateSourceSha256: request.packet.correctedGrant.inputDigests[sourceInput],
      rebuilt, identityArtifacts: priorResult.identityArtifacts,
    });
    assert.deepEqual(Object.keys(preparation.identityArtifacts), identitySlots);
    for (const [slot, file] of Object.entries(identityArtifactPaths)) {
      assert.equal(suite.hash(fs.readFileSync(prepared(w, file))), priorResult.identityArtifacts[slot]);
    }
  } else {
    assert.deepEqual(preparation, priorResult);
  }
  assert.equal(suite.hash(fs.readFileSync(path.join(world.attemptDir, world.passed.stdout.path))),
    world.passed.stdout.sha256);
  assert.deepEqual(operations(w), [...physicalBefore, 'prepare', ...rebuilt, 'case', 'control']);
  const physical = operations(w);
  const successorEffects = physical.slice(physicalBefore.length);
  assert.equal(successorEffects.filter(event => event === 'case').length, 1);
  assert.equal(successorEffects.filter(event => event === 'control').length, 1);
  for (const row of priorResult.settled) {
    assert.equal(physical.filter(event => event === row).length, rebuilt.includes(row) ? 2 : 1, row);
  }
  assert.equal(suite.hash(fs.readFileSync(prepared(w, linuxReceipt))), retained.receiptSha256);
  assert.equal(suite.hash(fs.readFileSync(prepared(w, linuxBinary))), observation.artifactSha256);

  w.record(successor, 'PASS', product
    ? 'Both server slots rebuilt and both identity artifacts retained before the original case and control.'
    : 'The same retained build result preceded one case and one dependent control.');
  assert.equal(w.observation(successor).entry.status, 'PASS');
  const after = w.ctx.inspect();
  for (const [index, digest] of lineage.entries()) {
    assert.deepEqual(after.focusedGrants[digest], before.focusedGrants[digest]);
    assert.deepEqual(after.latestGateReceipts[focused(digest)], before.latestGateReceipts[focused(digest)]);
    assert.deepEqual([w.attempt(digest), w.observation(digest)], evidenceBefore[index]);
  }
  assert.deepEqual(after.latestGateReceipts[focused(predecessor, 1)], before.latestGateReceipts[focused(predecessor, 1)]);
  const gates = attempt.commands.map(command => command.gateId);
  for (const [position, gateId] of gates.entries()) {
    const receipt = after.latestGateReceipts[focused(successor, position)];
    assert.equal(receipt.gateId, gateId);
    assert.equal(receipt.outcome, 'passed');
  }
  assert.deepEqual(w.ctx.audit().slice(0, auditBefore.length), auditBefore);
  assert.equal(recoveries(w.ctx.audit()).length, lineage.length);
  assert.deepEqual(after.activeGates, {});
  assert.equal(after.membershipSha256, w.membershipSha256);
  assert.deepEqual(w.disposition().binding, w.binding);
  assert.equal(w.ctx.status().phases[w.ctx.phase].changes.C2.tasks.T2.status, 'pending');
  return {
    lineage, successor, gates, operations: operationOrder, replayWithoutProofOrPolicy: true,
    priorBuildGate: world.passed.gateId, priorCaseGate: world.failed.gateId,
    priorCaseStarts: world.guard.cucumberStarts,
    retainedBuilds: product ? identitySlots : priorResult.settled, rebuilt: rebuilt.length,
    membershipSha256: after.membershipSha256,
    ...(product && { rebuiltProductStarts: rebuilt, identityBuildStarts: 0,
      priorSourceSha256: priorResult.candidateSourceSha256, candidateSourceSha256: preparation.candidateSourceSha256 }),
    ...(world.guard.graphWorkerSettlement && { priorWorkerSettlement: world.guard.graphWorkerSettlement }),
  };
}

async function caseSetupDenied() {
  const world = await caseSetupHistory('case-setup-denied', { beforeCompile: refuseUnrelatedReviewedHunk });
  const { w, attemptDir, failed } = world;
  const refused = ['reviewed-hunks-differ'];
  function deny(label, request, reason) {
    refuseWithoutEffects(w, request, reason, label);
    refused.push(label);
  }
  deny('wrong-passed-prerequisite', issueCaseSetup(world, 'wrong-passed-prerequisite', {
    editPacket: packet => { packet.caseSetupRecovery.passedPrerequisiteReceiptSha256 = suite.hash('other receipt'); },
  }), /passed prerequisite receipt does not match/);
  deny('changed-retained-result', issueCaseSetup(world, 'changed-retained-result', {
    editPlan: plan => { plan.build.retainedPrerequisite.result.settled.pop(); },
  }), /outside the retained prerequisite/);

  // The exact gate receipts still match when the archived launcher's guard reports a start.
  // Re-sign that different witness in the disposable project to reach the zero-start check.
  const failedStderr = path.join(attemptDir, failed.stderr.path);
  const predecessorAttempt = path.join(attemptDir, 'attempt.json');
  const savedTrace = fs.readFileSync(failedStderr);
  const savedAttempt = fs.readFileSync(predecessorAttempt);
  try {
    const [first, ...rest] = savedTrace.toString('utf8').split('\n');
    const trace = [JSON.stringify({ ...JSON.parse(first), cucumberStarts: 1 }), ...rest].join('\n');
    const attempt = JSON.parse(savedAttempt);
    attempt.commands[1].stderr.sha256 = suite.hash(trace);
    fs.writeFileSync(failedStderr, trace);
    fs.writeFileSync(predecessorAttempt, bytes(attempt));
    deny('reported-case-start', issueCaseSetup(world, 'reported-case-start'), /exact blocked zero-start guard/);
  } finally {
    fs.writeFileSync(failedStderr, savedTrace);
    fs.writeFileSync(predecessorAttempt, savedAttempt);
  }
  deny('changed-case-command', issueCaseSetup(world, 'changed-case-command', {
    editPacket: packet => { packet.correctedGrant.steps[1].argv[2] = 'different-case'; },
  }), /ordered commands differ/);

  const request = issueCaseSetup(world, 'spend-case-recovery');
  const successor = admit(w, request, 'consume the case recovery edge');
  deny('duplicate-case-recovery', issueCaseSetup(world, 'duplicate-case-recovery'), /recovery edge is already spent/);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds]);
  return { refused, successor, behaviorStarts: 0 };
}

async function startedCaseHistory(label) {
  const history = await caseSetupHistory(label);
  const { w } = history;
  const predecessor = admit(w, issueCaseSetup(history, 'prior-case-setup', {
    support: "export const ready = 'fail-started';\n",
  }), 'admit the case setup recovery before the started failure');
  suite.success(w.runItem(predecessor), 'run the retained prerequisite and the started case');
  const attempt = w.attempt(predecessor);
  assert.deepEqual(attempt.commands.map(step => [step.commandId, step.outcome, step.exitCode]), [
    ['prepare', 'passed', 0], ['case', 'failed', 52],
  ]);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds, 'prepare', 'case']);
  w.record(predecessor, 'FAIL', 'The case started once and failed after both private workers settled.');
  assert.equal(w.observation(predecessor).entry.status, 'FAIL');

  const attemptDir = path.join(path.dirname(history.attemptDir), `focused-${predecessor}`);
  const [passed, failed] = attempt.commands;
  const priorResult = JSON.parse(fs.readFileSync(path.join(attemptDir, passed.stdout.path)));
  assert.deepEqual(priorResult, history.priorResult);
  const stderr = fs.readFileSync(path.join(attemptDir, failed.stderr.path), 'utf8');
  const [mac, linux, rawGuard] = stderr.split('\n');
  assert.equal(mac, 'macos disposable worker settled');
  assert.equal(linux, 'linux disposable worker settled');
  const guard = JSON.parse(rawGuard);
  assert.equal(guard.cucumberStarts, 1);
  const priorCaseFixture = fs.readFileSync(prepared(w, nativeFixture));
  const priorClock = BigInt(JSON.parse(priorCaseFixture).packetStartedMonotonicNs);
  assert.equal(guard.child.settledMonotonicNs, (priorClock + 1n).toString());
  assert.equal(guard.child.exitCode, 87);
  assert.notEqual(guard.child.exitCode, failed.exitCode);
  assert.deepEqual(guard.graphWorkerSettlement, [
    { venue: 'macos', forced: false, runtimeDirectoryAbsent: true, result: { code: 0, signal: null } },
    { venue: 'linux', forced: false, runtimeDirectoryAbsent: true, result: { code: 0, signal: null },
      containerAbsent: true, containerId: containment.containerId },
  ]);
  return {
    ...history, predecessor, attemptDir, priorResult, passed, failed, guard,
    priorCasePlan: fs.readFileSync(prepared(w, nativePlan)),
    priorCaseFixture,
    priorController: retainedCasePrerequisite,
    lineage: [...history.lineage, predecessor],
  };
}

async function startedCaseAccepted() {
  return verifyCaseRecovery(await startedCaseHistory('started-case-accepted'), startedCaseKind);
}

function withStartedGuard(world, change, check) {
  const failedStderr = path.join(world.attemptDir, world.failed.stderr.path);
  const predecessorAttempt = path.join(world.attemptDir, 'attempt.json');
  const savedTrace = fs.readFileSync(failedStderr);
  const savedAttempt = fs.readFileSync(predecessorAttempt);
  const lines = savedTrace.toString('utf8').split('\n');
  const index = lines.indexOf(JSON.stringify(world.guard));
  assert.notEqual(index, -1);
  const guards = change(structuredClone(world.guard));
  lines.splice(index, 1, ...guards.map(guard => JSON.stringify(guard)));
  const trace = lines.join('\n');
  const attempt = JSON.parse(savedAttempt);
  attempt.commands[1].stderr.sha256 = suite.hash(trace);
  try {
    fs.writeFileSync(failedStderr, trace);
    fs.writeFileSync(predecessorAttempt, bytes(attempt));
    check();
  } finally {
    fs.writeFileSync(failedStderr, savedTrace);
    fs.writeFileSync(predecessorAttempt, savedAttempt);
  }
}

async function startedCaseDenied() {
  const world = await startedCaseHistory('started-case-denied');
  const { w } = world;
  const refused = [];
  function deny(label, reason, options) {
    const request = issueCaseSetup(world, label, { ...options, kind: startedCaseKind });
    refuseWithoutEffects(w, request, reason, label);
    refused.push(label);
  }

  withStartedGuard(world, guard => [guard, guard], () => {
    deny('ambiguous-started-guard', /ambiguous started-case guard/);
  });
  withStartedGuard(world, guard => {
    guard.child.settledMonotonicNs = JSON.parse(world.priorCaseFixture).packetStartedMonotonicNs;
    return [guard];
  }, () => {
    deny('stale-started-guard', /started-case guard is outside the predecessor fixture interval/);
  });
  withStartedGuard(world, guard => {
    guard.graphWorkerSettlement[1].containerAbsent = false;
    return [guard];
  }, () => {
    deny('unsettled-private-worker', /both private native workers to settle and retire/);
  });
  deny('changed-retained-result', /outside the retained prerequisite/, {
    editPlan: plan => { plan.build.retainedPrerequisite.result.settled.pop(); },
  });
  deny('changed-case-command', /ordered commands differ/, {
    editPacket: packet => { packet.correctedGrant.steps[1].argv[2] = 'different-case'; },
  });

  const request = issueCaseSetup(world, 'spend-started-case-repair', { kind: startedCaseKind });
  const successor = admit(w, request, 'consume the started-case repair edge');
  deny('duplicate-started-case-repair', /recovery edge is already spent/);
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds, 'prepare', 'case']);
  return { refused, successor, priorCaseStarts: 1, successorCaseStarts: 0, successorControlStarts: 0 };
}

async function settledProductHistory(label) {
  const world = await startedCaseHistory(label);
  return { ...world, priorInventory: fs.readFileSync(prepared(world.w, sourceInput)),
    priorSource: fs.readFileSync(prepared(world.w, 'src/a.rs'), 'utf8') };
}

function issueSettledProductRepair(world, label, { editInventory, editPatch, ...options } = {}) {
  const { w, priorInventory, priorSource } = world;
  const file = 'src/a.rs';
  const replacement = priorSource.replace('let answer: u8 = 7;', 'let answer: u8 = 42;');
  assert.notEqual(replacement, priorSource);
  const inventory = JSON.parse(priorInventory);
  const beforeSha256 = suite.hash(priorSource);
  const afterSha256 = suite.hash(replacement);
  assert.equal(inventory.regular[file].sha256, beforeSha256);
  inventory.regular[file].sha256 = afterSha256;
  editInventory?.(inventory);
  fs.writeFileSync(prepared(w, file), replacement, { mode: 0o600 });
  const patch = `--- a/${file}\n+++ b/${file}\n@@ -1 +1 @@\n-${priorSource}+${replacement}`;
  const evidence = {
    sourceInventory: { input: sourceInput, previousPath: anchor(w, `${label}-prior-inventory.json`, priorInventory).path },
    reviewedPatch: anchor(w, `${label}-reviewed.patch`, editPatch ? editPatch(patch) : patch),
    sourceChanges: { [file]: { beforeSha256, afterSha256 } },
  };
  return issueCaseSetup(world, label, { ...options, kind: startedCaseKind,
    product: { inventory: bytes(inventory), evidence } });
}

async function settledProductAccepted() {
  const world = await settledProductHistory('settled-product-accepted');
  return verifyCaseRecovery(world, startedCaseKind, issueSettledProductRepair);
}

async function settledProductDenied() {
  const world = await settledProductHistory('settled-product-denied');
  const { w } = world;
  const refused = [];
  function deny(label, reason, changes) {
    refuseWithoutEffects(w, issueSettledProductRepair(world, label, changes), reason, label);
    refused.push(label);
  }
  deny('reviewed-patch-mismatch', /compile repair patch does not match the pinned source bytes/, {
    editPatch: patch => patch.replace('let answer: u8 = 42;', 'let answer: u8 = 43;'),
  });
  deny('unrelated-inventory-change', /inventory changes more than the reviewed source hashes/, {
    editInventory: inventory => { inventory.regular['src/keep.rs'].sha256 = suite.hash('unreviewed content'); },
  });
  deny('changed-retained-identity-result', /outside the retained prerequisite/, {
    editPlan: plan => { plan.build.retainedIdentityPrerequisite.result.settled.pop(); },
  });
  deny('changed-immutable-fixture', /changed immutable fixture fields/, {
    editFixture: fixture => { fixture.attemptId = 'other-attempt'; },
  });
  deny('changed-case-command', /ordered commands differ/, {
    editPacket: packet => { packet.correctedGrant.steps[1].argv[2] = 'different-case'; },
  });
  assert.deepEqual(operations(w), ['prepare', 'prepare', linuxRow, 'prepare', ...remainingBuilds, 'prepare', 'case']);
  return { refused, priorCaseStarts: 1, successorCaseStarts: 0, successorControlStarts: 0 };
}

let evidence;
try {
  const checks = settledProductMode ? { accepted: settledProductAccepted, denied: settledProductDenied }
    : startedCaseMode ? { accepted: startedCaseAccepted, denied: startedCaseDenied }
    : caseMode ? { accepted: caseSetupAccepted, denied: caseSetupDenied }
      : nativeMode ? { accepted: nativeAccepted, denied: nativeDenied } : { accepted, denied };
  evidence = await checks[mode]();
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true });
}
const schema = settledProductMode ? 'kbd.focused-settled-product-repair-proof/v1'
  : startedCaseMode ? 'kbd.focused-started-case-repair-proof/v1'
    : caseMode ? 'kbd.focused-case-setup-recovery-proof/v1'
      : nativeMode ? 'kbd.focused-native-build-continuation-proof/v1' : 'kbd.focused-compile-repair-proof/v1';
const scenarioId = settledProductMode ? 'SETTLED-PRODUCT-001' : startedCaseMode ? 'STARTED-CASE-001'
  : caseMode ? 'CASE-SETUP-001' : nativeMode ? 'NATIVE-001' : 'COMPILE-001';
console.log(JSON.stringify({ schema, scenarioId, mode, candidateSha256, status: 'PASS', evidence }));
