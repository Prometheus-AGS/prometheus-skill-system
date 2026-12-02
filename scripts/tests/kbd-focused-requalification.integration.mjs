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
assert.equal(path.basename(binary), 'prometheus');
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-requalification-')));
const suite = proofSuite({ root, binary, scratch });
const focus = 'CANDIDATE-001';
const order = ['prepare', 'case', 'control'];
const filenames = {
  sourceInventoryInput: 'target/b4/source-inventory.json', planInput: 'target/b4/native-plan.json',
  fixtureInput: 'target/b4/fixture-set.json', cacheInventoryInput: 'target/b4/cache-inventory.json',
};
const bytes = value => canonical(value) + '\n';
const read = file => fs.readFileSync(file, 'utf8');
const json = file => JSON.parse(read(file));
const digestFile = file => suite.hash(fs.readFileSync(file));
const scoped = (grant, i) => 'focused:' + grant + ':' + i;
const receipts = (state, grant) => order.map((_, i) => state.latestGateReceipts['integration:' + scoped(grant, i)]);
const receiptDigests = rows => rows.map(row => suite.hash(canonical(row)));
const script = String.raw`import assert from 'node:assert/strict';
import fs from 'node:fs';
import {createHash} from 'node:crypto';
const operation = process.argv[2];
const source = fs.readFileSync('src.txt');
const output = 'target/b4/server-full/output';
const verifyOutput = observed => assert.deepEqual(observed, source, 'Prepared bytes differ from the candidate source');
fs.appendFileSync(process.env.ORACLE, JSON.stringify({operation, pid:process.pid, root:process.cwd(),
  sourceSha256:createHash('sha256').update(source).digest('hex')})+'\n');
if (operation === 'prepare') {
  fs.mkdirSync('target/b4/server-full', {recursive:true});
  fs.copyFileSync('src.txt', output, fs.constants.COPYFILE_EXCL);
} else if (operation === 'case') {
  verifyOutput(fs.readFileSync(output));
} else {
  assert.equal(operation, 'control');
  const observed = fs.readFileSync(output);
  verifyOutput(observed);
  assert.throws(() => verifyOutput(Buffer.concat([observed, Buffer.from('wrong result')])),
    {code:'ERR_ASSERTION', message:/Prepared bytes differ from the candidate source/});
}
console.log(operation, source.toString().trim());
`;

function prepareTree(ctx, label, source, contractDigest) {
  const snapshots = path.join(ctx.project, 'target', 'snapshots');
  fs.mkdirSync(snapshots, { recursive: true });
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(snapshots, label + '-')));
  fs.mkdirSync(path.join(dir, 'target/b4'), { recursive: true });
  const regular = {};
  for (const [file, content] of Object.entries({ 'src.txt': source, 'worker.mjs': script })) {
    fs.writeFileSync(path.join(dir, file), content, { mode: 0o600, flag: 'wx' });
    regular[file] = { execBits: 0, sha256: suite.hash(content) };
  }
  const inputDigests = { 'worker.mjs': suite.hash(script) };
  const write = (file, value) => {
    const raw = bytes(value);
    fs.writeFileSync(path.join(dir, file), raw);
    inputDigests[file] = suite.hash(raw);
    return inputDigests[file];
  };
  const sourceDigest = write(filenames.sourceInventoryInput, {
    kind: 'uar.graph06-source-file-inventory/v1', regular, links: {}, runtimeStarts: 0,
  });
  const homes = Object.fromEntries(['macos', 'linux'].map(venue => {
    const home = path.join(dir, '.native', venue, 'cargo');
    fs.mkdirSync(home, { recursive: true });
    return [venue, { path: home, inputFileHashes: {} }];
  }));
  const cacheDigest = write(filenames.cacheInventoryInput, {
    kind: 'uar.graph06-offline-cache-readback/v1', preparedRoot: dir, venues: homes,
  });
  const fixture = { kind: 'uar.b4-fixture-set/v1', attemptId: 'attempt-001', contractDigest,
    candidateSourceSha256: sourceDigest, packetStartedMonotonicNs: process.hrtime.bigint().toString(),
    commands: { case: 'compare prepared output', control: 'reject altered output' } };
  write(filenames.fixtureInput, fixture);
  const linux = { cargoHome: homes.linux.path, targets: Object.fromEntries(['identity', 'server-full'].map(name =>
    [name, path.join(dir, '.native/linux/targets', name)])) };
  write(filenames.planInput, { kind: 'uar.graph06-native-focus-plan/v1', contractDigest, attemptId: fixture.attemptId,
    schedule: { budget: { serialCeilingSeconds: 3600 }, packetFinalization: { totalSeconds: 60 },
      starts: [{ definition: 'case', id: 'macos/controller/case', terminalSeconds: 30 },
        { definition: 'control', id: 'macos/controller/control', terminalSeconds: 120 }] },
    candidateSourceSha256: sourceDigest, sourceFiles: { path: filenames.sourceInventoryInput, sha256: sourceDigest },
    offlineCaches: { path: filenames.cacheInventoryInput, sha256: cacheDigest },
    build: { commands: [[path.basename(suite.node), 'worker.mjs', 'prepare']], linux,
      macos: { buildEnvironment: { CARGO_HOME: homes.macos.path } } },
  });
  return { dir, inputDigests, sourceDigest, sourceSha256: suite.hash(source) };
}

async function qualify() {
  const ctx = suite.make('bounded-candidate-' + mode);
  const cli = (args, label) => suite.success(ctx.cli(args), label);
  const git = (...args) => suite.success(ctx.command('git', args), 'disposable git ' + args[0]).trim();
  git('init', '--quiet');
  const commit = (content, message) => {
    fs.writeFileSync(path.join(ctx.project, 'src.txt'), content);
    fs.writeFileSync(path.join(ctx.project, 'worker.mjs'), script);
    git('add', '--', 'src.txt', 'worker.mjs');
    git('-c', 'user.name=Fixture', '-c', 'user.email=fixture@kbd.test', '-c', 'commit.gpgSign=false', 'commit', '--quiet', '-m', message);
    return { commit: git('rev-parse', 'HEAD'), tree: git('rev-parse', 'HEAD^{tree}') };
  };
  const firstSource = 'candidate one\n';
  const nextSource = 'candidate two\n';
  const firstGit = commit(firstSource, 'Original disposable candidate');
  const mutate = (command, label, ...args) => cli([...command, '--phase', ctx.phase, '--command-id', label, ...args], label);
  mutate(['change', 'register'], 'register-sibling', '--id', 'C2', '--title', 'Unfinished sibling', '--sequence', '2');
  mutate(['task', 'register'], 'register-sibling-task', '--change', 'C2', '--id', 'T2', '--title', 'Sibling task');
  mutate(['change', 'transition'], 'start-owner', '--id', 'C1', '--status', 'in-progress');
  mutate(['task', 'transition'], 'start-task', '--change', 'C1', '--id', 'T1', '--status', 'in-progress');
  const commands = [['prepare', 'run'], ['case', 'scenario'], ['control', 'negativeControl'],
    ['sibling-case', 'scenario'], ['sibling-control', 'negativeControl']].map(([id, kind], i) =>
    ({ id, kind, argv: [path.basename(suite.node), 'worker.mjs', id], scenarioIds: [i < 3 ? focus : 'SIBLING-001'] }));
  await ctx.adopt(ctx.contract({ scenarios: [ctx.scenario(focus, 'C1/T1', 'control'),
    ctx.scenario('SIBLING-001', 'C2/T2', 'sibling-control')], commands }));
  const binding = () => ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).binding;
  const priorBinding = binding();
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  cli(['validation', 'freeze', '--membership-sha256', membershipSha256, '--reason', 'Qualify the existing focused item.'], 'freeze');
  const freeze = ctx.inspect().validationFreeze;
  const original = prepareTree(ctx, 'previous', firstSource, priorBinding.contractDigest);
  const oracle = path.join(ctx.base, 'effects.jsonl');
  const effects = () => read(oracle).trim().split('\n').map(JSON.parse);
  const manifest = { kind: 'kbd.focused-grant/v1', projectId, runId, phaseId: ctx.phase, planRevision,
    contractDigest: priorBinding.contractDigest, scenarioId: focus, scenarioDigest: priorBinding.scenarioDigests[focus],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: 'original', preparedRoot: original.dir,
    inputDigests: original.inputDigests, steps: commands.slice(0, 3).map(c => ({ commandRef: c.id,
      argv: c.argv, cwd: '.', executablePath: suite.node, executableSha256: digestFile(suite.node),
      env: { ORACLE: oracle, ...(c.id === 'prepare' ? {} : { UAR_B4_SELECTION_ID: c.id }) } })) };
  const flags = signed => ['--authorization', signed.authorization, '--signature', signed.signature];
  const priorId = ctx.json(['validation', 'authorize-focus', ...flags(ctx.sign(manifest, 'previous'))]).grantSha256;
  const item = (op, ...args) => ctx.command(suite.node, [path.join(root, 'shared/scripts/kbd-item-run.mjs'),
    op, '--phase', ctx.phase, '--project', ctx.project, '--item', focus, ...args]);
  const evidence = id => path.join(ctx.phaseDir, 'evidence/items', focus, 'focused-' + id);
  const observe = (id, source) => {
    suite.success(item('run', '--grant', id), 'dispatch the exact three positions');
    const attempt = json(path.join(evidence(id), 'attempt.json'));
    const physical = effects().slice(-3);
    assert.deepEqual(physical.map(e => [e.operation, e.root, e.sourceSha256]),
      order.map(name => [name, source.dir, source.sourceSha256]));
    assert.ok(physical.every(e => Number.isSafeInteger(e.pid) && e.pid > 0));
    const rows = receipts(ctx.inspect(), id);
    assert.deepEqual(attempt.commands.map(c => [c.commandId, c.gateId, c.outcome, c.exitCode]),
      rows.map((row, index) => [order[index], row.gateId, 'passed', 0]));
    for (const [index, row] of rows.entries()) {
      assert.equal(row.scope, scoped(id, index));
      assert.equal(row.outcome, 'passed');
      assert.equal(row.exitCode, 0);
      if (index) assert.ok(row.sourceRevision > rows[index - 1].sourceRevision);
    }
    const entry = path.join(ctx.base, id + '-entry.json');
    fs.writeFileSync(entry, bytes({ status: 'PASS', attempted: 'Prepare a new output, compare it, then check an altered result.',
      observed: 'Three ordered commands matched the source and signed gates.', evidence: attempt.commands.map(c => c.stdout.path),
      sourceDigests: { [path.relative(ctx.project, path.join(source.dir, 'src.txt'))]: source.sourceSha256,
        [path.relative(ctx.project, path.join(source.dir, 'worker.mjs'))]: suite.hash(script) } }));
    suite.success(item('record', '--attempt', id, '--entry', entry), 'record observed PASS');
    assert.equal(json(path.join(evidence(id), 'observation.json')).entry.status, 'PASS');
    return { grantSha256: id, gateIds: rows.map(row => row.gateId), receiptDigests: receiptDigests(rows) };
  };
  const predecessor = { ...firstGit, ...observe(priorId, original) };
  const priorObservation = read(path.join(evidence(priorId), 'observation.json'));
  const initialState = ctx.inspect();
  const priorGrant = initialState.focusedGrants[priorId];
  const priorAudit = ctx.audit();
  const initialPhase = ctx.status().phases[ctx.phase];
  const nextGit = commit(nextSource, 'New disposable candidate');
  assert.notEqual(firstGit.tree, nextGit.tree);
  const next = prepareTree(ctx, 'candidate', nextSource, priorBinding.contractDigest);
  const candidate = { ...nextGit, ...filenames, moduleGitDirs: {} };
  const beforeAdmission = item('worklist', '--compose', path.join(ctx.base, 'whole-parent.json'));
  suite.refuse(beforeAdmission, /open=1 cleared=1/, 'the historical pass and open sibling coexist');
  assert.equal(fs.existsSync(path.join(ctx.base, 'whole-parent.json')), false);
  const worklist = () => json(path.join(ctx.phaseDir, 'worklist.json'));
  assert.deepEqual(worklist().cleared.map(row => row.id), [focus]);
  const packet = { kind: 'kbd.focused-candidate-requalification/v1', originalGrantSha256: priorId,
    bindingRevision: priorBinding.bindingRevision, membershipSha256, passedReceiptSha256: predecessor.receiptDigests, candidate,
    correctedGrant: { ...manifest, nonce: 'successor', preparedRoot: next.dir, inputDigests: next.inputDigests } };
  const recover = signed => ctx.cli(['validation', 'recover-focus', ...flags(signed)]);
  const refusals = [];
  function denied(label, result, pattern) {
    suite.refuse(result, pattern, label);
    refusals.push(label);
  }
  if (mode === 'denied') {
    function altered(label, edit, pattern) {
      const changed = structuredClone(packet);
      edit(changed);
      denied(label, recover(ctx.sign(changed, label)), pattern);
    }
    altered('stale-receipt', p => { p.passedReceiptSha256[1] = '0'.repeat(64); }, /receipt/i);
    altered('wrong-git-tree', p => { p.candidate.tree = firstGit.tree; }, /tree/i);
    altered('broadened-command', p => { p.correctedGrant.steps[1].argv.push('extra'); }, /command|immutable|scope/i);
    const fixturePath = path.join(next.dir, filenames.fixtureInput);
    const saved = read(fixturePath);
    const changed = json(fixturePath);
    changed.commands.case = 'take any output';
    fs.writeFileSync(fixturePath, bytes(changed));
    altered('altered-oracle', p => { p.correctedGrant.inputDigests[filenames.fixtureInput] = digestFile(fixturePath); }, /oracle|fixture/i);
    // At age 3,480s, finalization and the case still fit. The control's larger terminal reserve does not.
    const expired = JSON.parse(saved);
    const origin = process.hrtime.bigint() - 3480n * 1_000_000_000n;
    assert.ok(origin > 0n, 'the disposable clock needs at least 3,480 seconds of host uptime');
    expired.packetStartedMonotonicNs = origin.toString();
    fs.writeFileSync(fixturePath, bytes(expired));
    altered('insufficient-terminal-reserve', p => { p.correctedGrant.inputDigests[filenames.fixtureInput] = digestFile(fixturePath); },
      /signed window has expired/i);
    fs.writeFileSync(fixturePath, saved);
    const unlistedConfig = path.join(next.dir, '.native/linux/cargo/config.toml');
    fs.writeFileSync(unlistedConfig, '[net]\noffline = true\n', { flag: 'wx' });
    denied('unlisted-cargo-config', recover(ctx.sign(packet, 'config-drift')), /cargo|config|unlisted/i);
    fs.unlinkSync(unlistedConfig);
    assert.deepEqual(ctx.audit(), priorAudit);
    assert.deepEqual(ctx.inspect().focusedGrants, initialState.focusedGrants);
    assert.equal(effects().length, 3);
  }
  const signed = ctx.sign(packet, 'valid');
  const admitted = JSON.parse(suite.success(recover(signed), 'admit signed new candidate'));
  const id = admitted.grantSha256;
  assert.equal(id, suite.hash(canonical(packet)));
  const admittedState = ctx.inspect();
  assert.equal(admittedState.focusedGrants[id].recoveredFrom, priorId);
  assert.deepEqual(admittedState.focusedGrants[id].starts, {});
  const pending = item('worklist');
  suite.refuse(pending, /open=2 cleared=0/, 'the signed candidate and unfinished sibling are pending');
  const row = worklist().open.find(entry => entry.id === focus);
  assert.equal(row?.reason, 'candidate-requalification-pending');
  assert.equal(row.candidateGrant, id);
  denied('unscoped-item-dispatch', item('run'), /use the admitted candidate-specific grant/i);
  denied('predecessor-item-dispatch', item('run', '--grant', priorId), /use the admitted candidate-specific grant/i);
  assert.deepEqual(ctx.inspect().focusedGrants[id].starts, {});
  assert.equal(effects().length, 3);
  let successor = { grantSha256: id, gateIds: [], receiptDigests: [] };
  if (mode === 'accepted') {
    successor = observe(id, next);
    suite.refuse(item('worklist'), /open=1 cleared=1/, 'the new pass clears only its own item');
    assert.deepEqual(worklist().cleared.map(row => [row.id, row.attemptId]), [[focus, id]]);
  } else {
    const gate = index => ctx.cli(['gate', 'run', '--kind', 'integration', '--scope', scoped(id, index), '--', ...manifest.steps[index].argv]);
    const audit = ctx.audit();
    denied('duplicate-successor', recover(signed), /spent|once|already|successor/i);
    denied('case-before-prepare', gate(1), /predecessor/i);
    denied('control-before-case', gate(2), /predecessor/i);
    const product = path.join(next.dir, 'src.txt');
    fs.writeFileSync(product, 'changed after signature\n');
    denied('changed-prepared-product', gate(0), /bytes|inventory|git|source/i);
    fs.writeFileSync(product, nextSource);
    assert.deepEqual(ctx.audit(), audit);
    assert.deepEqual(ctx.inspect().focusedGrants[id].starts, {});
  }
  const after = ctx.inspect();
  assert.deepEqual(after.activeGates, {});
  assert.deepEqual(after.focusedGrants[priorId], priorGrant);
  assert.deepEqual(Object.keys(after.focusedGrants).sort(), [priorId, id].sort());
  assert.deepEqual(receipts(after, priorId), receipts(initialState, priorId));
  assert.deepEqual(after.validationFreeze, freeze);
  assert.equal(after.membershipSha256, membershipSha256);
  assert.equal(read(path.join(evidence(priorId), 'observation.json')), priorObservation);
  assert.deepEqual(binding(), priorBinding);
  assert.deepEqual(ctx.status().phases[ctx.phase], initialPhase);
  const audit = ctx.audit();
  assert.deepEqual(audit.slice(0, priorAudit.length), priorAudit);
  const additions = audit.slice(priorAudit.length);
  const admittedEvents = additions.filter(e => e.kind.type === 'focused_validation_recovered');
  assert.equal(admittedEvents.length, 1);
  assert.ok(admittedEvents[0].signature);
  assert.deepEqual(additions.filter(e => e.kind.type === 'gate_started').map(e => e.kind.payload.gate.id), successor.gateIds);
  assert.deepEqual(additions.filter(e => e.kind.type === 'focused_validation_finished').map(e => e.kind.payload.receipt.gateId), successor.gateIds);
  assert.equal(effects().length, mode === 'accepted' ? 6 : 3);
  return { schema: 'kbd.focused-candidate-requalification-proof/v1', status: 'PASS', mode,
    candidateBinarySha256: digestFile(binary), projectId, membershipSha256, predecessor,
    candidate: { ...nextGit, sourceInventorySha256: next.sourceDigest }, successor, effects: effects(), refusals };
}

try {
  console.log(JSON.stringify(await qualify()));
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true });
}
