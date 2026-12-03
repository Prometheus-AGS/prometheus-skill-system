#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values: { binary: supplied, mode } } = parseArgs({
  options: { binary: { type: 'string' }, mode: { type: 'string' } },
});
assert.ok(supplied && ['case', 'control'].includes(mode), 'requires --binary PATH --mode case|control');
const root = fileURLToPath(new URL('../..', import.meta.url));
const binary = fs.realpathSync(supplied);
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-zero-start-')));
const bin = path.join(scratch, 'bin');
const reader = path.join(bin, 'prometheus');
const suite = proofSuite({ root, scratch, binary: reader });
const scenario = 'ZERO-START-01';
const load = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const digest = file => suite.hash(fs.readFileSync(file));
const packet = path.join(root, 'shared/scripts/kbd-item-run.mjs');

// The dependent process must be able to consume the case receipt and its guard
// from the canonical item directory while the control is physically running.
const child = String.raw`import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const operation = process.argv[2];
assert.ok(['case', 'control'].includes(operation));
fs.appendFileSync(process.env.STARTS, operation + '\n');
const guard = JSON.stringify({ operation: 'case', fixture: 'published document' });
if (operation === 'case') {
  fs.writeFileSync('reports/case-guard.json', guard, { flag: 'wx' });
  console.error(guard);
} else {
  const state = JSON.parse(execFileSync(process.env.READER,
    ['kbd', '--path', process.env.PROJECT, 'validation', 'inspect'], { encoding: 'utf8' }));
  const [[grant, record]] = Object.entries(state.focusedGrants);
  const receipt = state.latestGateReceipts['integration:focused:' + grant + ':0'];
  const dir = path.join(process.env.LEDGER, 'focused-' + grant);
  const prior = JSON.parse(fs.readFileSync(path.join(dir, 'attempt.json'), 'utf8'));
  const fact = prior.commands[0];
  assert.deepEqual([prior.focusedGrantSha256, fact.commandId, fact.gateId, fact.outcome, fact.stderr.path],
    [grant, 'case', record.starts['0'], 'passed', 'stderr-case.txt']);
  assert.deepEqual([receipt.gateId, receipt.outcome, receipt.exitCode], [fact.gateId, 'passed', 0]);
  const bytes = fs.readFileSync(path.join(dir, fact.stderr.path));
  assert.equal(createHash('sha256').update(bytes).digest('hex'), fact.stderr.sha256);
  assert.equal(bytes.toString('utf8').trimEnd().split('\n').at(-1), fs.readFileSync('reports/case-guard.json', 'utf8'));
  console.log('Verified the canonical case receipt and guard');
}
for (let i = 3; i < process.argv.length; i += 2) {
  assert.equal(process.argv[i], '--format');
  const [, target] = process.argv[i + 1].split(':');
  fs.writeFileSync(target, JSON.stringify({ operation }) + '\n', { flag: 'wx' });
}
`;

async function qualify() {
  // The fixture deliberately changes HOME. Exclude user tool-manager shims from
  // the first fixture command onward, including children of shell entry points.
  fs.mkdirSync(bin, { mode: 0o700 });
  fs.symlinkSync(suite.node, path.join(bin, 'node'));
  fs.symlinkSync(binary, reader);
  assert.equal(fs.realpathSync(path.join(bin, 'node')), suite.node);
  assert.equal(fs.realpathSync(reader), binary);
  const safePath = [bin, '/usr/bin', '/bin', '/usr/sbin', '/sbin'].join(path.delimiter);
  process.env.PATH = safePath;
  const ctx = suite.make(mode);
  ctx.env.PATH = safePath;
  const prepared = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'prepared-')));
  const starts = path.join(ctx.base, 'starts.txt');
  const ledger = path.join(ctx.phaseDir, 'evidence/items', scenario);
  const launcher = path.join(prepared, 'child.mjs');
  fs.writeFileSync(launcher, child);
  for (const [resource, args] of [['change', ['--id', 'C1']], ['task', ['--change', 'C1', '--id', 'T1']]]) {
    suite.success(ctx.cli([resource, 'transition', '--phase', ctx.phase, '--command-id', 'start-' + resource,
      ...args, '--status', 'in-progress']), 'start ' + resource);
  }
  const commands = [['case', 'scenario'], ['control', 'negativeControl']].map(([id, kind]) => ({
    id, kind, scenarioIds: [scenario], argv: [suite.node, 'child.mjs', id,
      '--format', 'json:reports/' + id + '.json', '--format', 'message:reports/' + id + '.ndjson'],
  }));
  const contract = ctx.contract({ scenarios: [ctx.scenario(scenario, 'C1/T1', 'control')], commands });
  const contractFile = path.join(ctx.phaseDir, 'adopted-contract.json');
  fs.writeFileSync(contractFile, JSON.stringify(contract, null, 2) + '\n');
  const adoption = ctx.start('/bin/bash', [path.join(ctx.surface.scripts, 'kbd-contract-adopt.sh'),
    path.relative(ctx.project, contractFile)]);
  suite.success(await adoption.result, 'adopt disposable contract');
  const { binding } = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  suite.success(ctx.cli(['validation', 'freeze', '--membership-sha256', membershipSha256, '--reason',
    'Keep the signed item and command roster fixed during resume.']), 'freeze');
  const manifest = { kind: 'kbd.focused-grant/v1', projectId, runId, planRevision, phaseId: ctx.phase,
    contractDigest: binding.contractDigest, scenarioId: scenario, scenarioDigest: binding.scenarioDigests[scenario],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: mode, preparedRoot: prepared,
    inputDigests: { 'child.mjs': digest(launcher) }, steps: commands.map(({ id, argv }) => ({
      commandRef: id, argv, cwd: '.', executablePath: suite.node, executableSha256: digest(suite.node),
      env: { ...ctx.env, STARTS: starts, LEDGER: ledger, PROJECT: ctx.project, READER: binary },
    })) };
  const signed = ctx.sign(manifest);
  const { grantSha256: grant } = ctx.json(['validation', 'authorize-focus', '--authorization', signed.authorization,
    '--signature', signed.signature]);
  const dir = path.join(ledger, 'focused-' + grant);
  const item = (action, args) => ctx.start(suite.node, [packet, action, '--project', ctx.project,
    '--phase', ctx.phase, '--item', scenario, ...args]).result;
  const run = (...args) => item('run', ['--grant', grant, ...args]);
  const attempt = () => load(path.join(dir, 'attempt.json'));
  const setupReceipt = path.join(dir, 'report-directory-preflight.json');
  const record = async (status, observed) => {
    const data = attempt();
    const file = path.join(ctx.base, status + '.json');
    const sourceDigests = Object.fromEntries([launcher, path.join(dir, 'attempt.json'), setupReceipt].map(
      source => [path.relative(ctx.project, source), digest(source)]));
    fs.writeFileSync(file, JSON.stringify({ status, attempted: 'Dispatch through the production item runner.', observed,
      evidence: data.commands.flatMap(fact => [fact.stdout.path, fact.stderr.path]), sourceDigests }));
    suite.success(await item('record', ['--attempt', grant, '--entry', file]), 'record ' + status);
    const recorded = load(path.join(dir, 'observation.json'));
    assert.equal(recorded.entry.status, status);
    for (const [source, expected] of Object.entries(recorded.sourceDigests)) {
      assert.equal(digest(path.join(ctx.project, source)), expected);
    }
  };
  const captureFiles = directory => Object.fromEntries(fs.readdirSync(directory).sort().map(name =>
    [name, digest(path.join(directory, name))]));
  const checkUnstarted = () => {
    const state = ctx.inspect();
    assert.deepEqual(state.focusedGrants[grant].starts, {});
    assert.equal(Object.values(state.latestGateReceipts).some(r => r.scope.startsWith('focused:' + grant + ':')), false);
    assert.deepEqual(state.activeGates, {});
    assert.equal(state.membershipSha256, membershipSha256);
    assert.equal(fs.existsSync(starts), false);
  };

  // Reproduce the physical preflight failure rather than manufacturing a stub.
  suite.success(await run(), 'record the native pre-start failure');
  const initial = attempt();
  assert.equal(initial.state, 'dispatched');
  assert.equal(initial.commands.length, 1);
  const [fact] = initial.commands;
  assert.deepEqual([fact.gateId, fact.outcome, fact.exitCode, fact.runnerExit], [null, 'unknown', null, 1]);
  assert.equal(fs.readFileSync(path.join(dir, fact.stderr.path), 'utf8').trimEnd(),
    'Error: No such file or directory (os error 2)');
  checkUnstarted();
  const reports = path.join(prepared, 'reports');
  assert.equal(fs.existsSync(reports), false);
  fs.mkdirSync(reports, { mode: 0o700 });
  assert.equal(fs.realpathSync(reports), reports);
  const permissions = '0o' + (fs.statSync(reports).mode & 0o777).toString(8);
  const reportFilesAbsent = commands.flatMap(({ argv }) => argv.filter((arg, i) => argv[i - 1] === '--format')
    .map(arg => arg.slice(arg.indexOf(':') + 1)));
  assert.equal(reportFilesAbsent.length, 4);
  assert.ok(reportFilesAbsent.every(file => !fs.existsSync(path.join(prepared, file))));
  const proof = JSON.stringify({ absentBefore: true, preparedRoot: prepared,
    createdDirectory: 'reports', permissions, reportFilesAbsent, productStarts: 0 }) + '\n';
  fs.writeFileSync(setupReceipt, proof, { flag: 'wx' });
  await record('BLOCKED', 'The signed report directory was missing before reservation and has been restored with all four destinations empty.');
  const original = captureFiles(dir);
  const resume = () => run('--resume-zero-start');
  const expectRefusal = async (pattern, label) => {
    const result = await resume();
    assert.ifError(result.error);
    assert.equal(result.signal, null, label);
    assert.equal(result.status, 2, label + ': ' + result.stderr);
    assert.match(result.stdout, /^REFUSED /, label);
    assert.match(result.stdout, pattern, label);
  };
  if (mode === 'control') {
    fs.unlinkSync(setupReceipt);
    await expectRefusal(/original observation source evidence is missing or changed/, 'missing setup proof');
    fs.writeFileSync(setupReceipt, JSON.stringify({ ...JSON.parse(proof), productStarts: 1 }));
    await expectRefusal(/original observation source evidence is missing or changed/, 'replaced setup proof');
    fs.writeFileSync(setupReceipt, proof);
    fs.rmdirSync(reports);
    await expectRefusal(/signed report parent is missing, noncanonical or not private/, 'missing output directory');
    fs.mkdirSync(reports, { mode: 0o700 });
    const occupied = path.join(reports, 'control.ndjson');
    fs.writeFileSync(occupied, 'previous report\n', { flag: 'wx' });
    await expectRefusal(/signed report destination already exists/, 'occupied dependent output');
    assert.equal(fs.readFileSync(occupied, 'utf8'), 'previous report\n');
    fs.unlinkSync(occupied);
    fs.appendFileSync(launcher, '\n');
    await expectRefusal(/stale-source\([^\n]*child\.mjs\)/, 'changed signed launcher');
    checkUnstarted();
    assert.deepEqual(captureFiles(dir), original);
    return { grant, membershipSha256, original, starts: [], refusals: ['missing-setup-proof', 'changed-setup-proof', 'missing-parent', 'occupied-report', 'changed-input'] };
  }

  suite.success(await resume(), 'resume one case and its dependent control');
  const result = attempt();
  const archive = path.join(dir, 'zero-start-original');
  assert.deepEqual(captureFiles(archive), original);
  assert.equal(result.attemptId, initial.attemptId);
  assert.equal(result.sequence, initial.sequence);
  const state = ctx.inspect();
  const outcomes = result.commands.map(({ commandId, gateId, outcome, exitCode }, index) => {
    const receipt = state.latestGateReceipts['integration:focused:' + grant + ':' + index];
    assert.deepEqual([commandId, gateId, outcome, exitCode], [commands[index].id, receipt.gateId, 'passed', 0]);
    assert.equal(state.focusedGrants[grant].starts[index], gateId);
    return { commandId, gateId, outcome, exitCode };
  });
  assert.equal(outcomes.length, 2);
  assert.equal(state.membershipSha256, membershipSha256);
  assert.deepEqual(state.activeGates, {});
  assert.deepEqual(fs.readFileSync(starts, 'utf8').trimEnd().split('\n'), ['case', 'control']);
  assert.match(fs.readFileSync(path.join(dir, result.commands[1].stdout.path), 'utf8'), /Verified the canonical case receipt and guard/);
  await expectRefusal(/has a recorded start/, 'refuse a spent grant');
  await record('PASS', 'The signed case and control each ran once and the control read the matching case receipt and guard.');
  assert.deepEqual(ctx.inspect().latestGateReceipts, state.latestGateReceipts);
  assert.equal(fs.readFileSync(starts, 'utf8'), 'case\ncontrol\n');
  assert.deepEqual(captureFiles(archive), original);
  const historical = load(path.join(archive, 'observation.json'));
  for (const [source, expected] of Object.entries(historical.sourceDigests)) {
    const file = path.join(ctx.project, source);
    const pinned = path.dirname(file) === dir ? path.join(archive, path.basename(file)) : file;
    assert.equal(digest(pinned), expected);
  }
  return { grant, membershipSha256, original, starts: ['case', 'control'], receipts: outcomes, replay: 'refused' };
}

try {
  const result = await qualify();
  console.log(JSON.stringify({ verdict: 'PASS', mode, cliSha256: digest(binary), ...result }));
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true, force: true });
}
