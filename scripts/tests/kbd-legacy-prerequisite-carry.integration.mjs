#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { eventCounts, step } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values: { binary: supplied, mode } } = parseArgs({
  options: { binary: { type: 'string' }, mode: { type: 'string' } },
});
assert.ok(supplied && ['accepted', 'denied'].includes(mode), 'requires --mode accepted|denied --binary PATH');
const binary = fs.realpathSync(supplied);
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-legacy-carry-')));
const suite = proofSuite({ root, binary, scratch });
const native = 'NATIVE-001';
const frontend = 'FRONTEND-001';
const commandsRun = ['native-prepare', 'native-case', 'native-control'];
const read = file => fs.readFileSync(file, 'utf8');
const readJson = file => JSON.parse(read(file));

const worker = [
  "import assert from 'node:assert/strict';",
  "import fs from 'node:fs';",
  "const operation = process.argv[2];",
  "const source = fs.readFileSync('src.txt', 'utf8');",
  "fs.appendFileSync(process.env.ORACLE, JSON.stringify({ operation, source }) + '\\n');",
  "if (operation === 'native-prepare') fs.writeFileSync('artifact.txt', source);",
  "else if (operation === 'native-case') assert.equal(fs.readFileSync('artifact.txt', 'utf8'), source);",
  "else if (operation === 'native-control') assert.notEqual(fs.readFileSync('artifact.txt', 'utf8'), source + ' altered');",
  "else throw new Error('unexpected prerequisite or sibling execution');",
  "console.log(operation + ' checked the prepared bytes');",
].join('\n');

async function qualify() {
  const ctx = suite.make(mode);
  const bin = path.join(ctx.base, 'bin');
  fs.mkdirSync(bin);
  fs.symlinkSync(suite.node, path.join(bin, 'node'));
  fs.symlinkSync(binary, path.join(bin, 'prometheus'));
  ctx.env.PATH = bin + path.delimiter + ctx.env.PATH;
  const mutate = (command, id, ...args) => suite.success(
    ctx.cli([...command, '--phase', ctx.phase, '--command-id', id, ...args]), id,
  );
  mutate(['change', 'register'], 'register-frontend', '--id', 'C2', '--title', 'Frontend sibling');
  mutate(['task', 'register'], 'register-frontend-task', '--change', 'C2', '--id', 'T2', '--title', 'Frontend validation');
  mutate(['change', 'transition'], 'start-native', '--id', 'C1', '--status', 'in-progress');
  mutate(['task', 'transition'], 'start-native-task', '--change', 'C1', '--id', 'T1', '--status', 'in-progress');
  function command(id, kind, scenarioIds) {
    return { id, kind, argv: [path.basename(suite.node), 'worker.mjs', id], ...(scenarioIds && { scenarioIds }) };
  }
  const commands = [
    command('frontend-build', 'build'),
    ...(mode === 'denied' ? [command('still-required', 'run')] : []),
    command('native-prepare', 'run', [native]),
    command('native-case', 'scenario', [native]),
    command('native-control', 'negativeControl', [native]),
    command('frontend-case', 'scenario', [frontend]),
    command('frontend-control', 'negativeControl', [frontend]),
  ];
  const contract = ctx.contract({
    scenarios: [ctx.scenario(native, 'C1/T1', 'native-control'), ctx.scenario(frontend, 'C2/T2', 'frontend-control')],
    commands,
  });
  await ctx.adopt(contract);
  const binding = () => ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).binding;
  const firstBinding = binding();
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  suite.success(ctx.cli(['validation', 'freeze', '--membership-sha256', membershipSha256,
    '--reason', 'Preserve the two existing validation records']), 'freeze disposable inventory');

  const prepared = path.join(ctx.project, 'prepared');
  fs.mkdirSync(prepared, { mode: 0o700 });
  const candidate = path.join(prepared, 'src.txt');
  const bytes = read(path.join(ctx.project, 'src.txt'));
  fs.writeFileSync(candidate, bytes);
  fs.writeFileSync(path.join(prepared, 'worker.mjs'), worker);
  const oracle = path.join(ctx.base, 'processes.jsonl');
  const inputDigests = { 'src.txt': suite.hash(bytes), 'worker.mjs': suite.hash(worker) };
  const manifest = {
    kind: 'kbd.focused-grant/v1', projectId, runId, phaseId: ctx.phase, planRevision,
    contractDigest: firstBinding.contractDigest, scenarioId: native, scenarioDigest: firstBinding.scenarioDigests[native],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: 'legacy-carry-' + mode,
    preparedRoot: prepared, inputDigests,
    steps: commands.filter(row => commandsRun.includes(row.id)).map(row => ({
      commandRef: row.id, argv: row.argv, cwd: '.', executablePath: suite.node,
      executableSha256: suite.hash(fs.readFileSync(suite.node)), env: { ORACLE: oracle },
    })),
  };
  const signed = ctx.sign(manifest);
  const { grantSha256 } = ctx.json(['validation', 'authorize-focus', '--authorization', signed.authorization,
    '--signature', signed.signature]);
  const script = path.join(root, 'shared/scripts/kbd-item-run.mjs');
  const item = (op, ...args) => ctx.command(suite.node, [script, op, '--phase', ctx.phase, '--project', ctx.project, ...args]);
  suite.success(item('run', '--item', native, '--grant', grantSha256), 'run original focused item');
  const dir = path.join(ctx.phaseDir, 'evidence/items', native, 'focused-' + grantSha256);
  const attempt = readJson(path.join(dir, 'attempt.json'));
  const outcomes = attempt.commands.map(entry => [entry.commandId, entry.outcome, entry.exitCode]);
  const expected = commandsRun.map(id => [id, 'passed', 0]);
  if (JSON.stringify(outcomes) !== JSON.stringify(expected)) {
    for (const row of attempt.commands) {
      console.error(JSON.stringify({ command: row.commandId, summary: row.summary, runnerExit: row.runnerExit,
        stdout: read(path.join(dir, row.stdout.path)), stderr: read(path.join(dir, row.stderr.path)) }));
    }
  }
  assert.deepEqual(outcomes, expected);
  assert.deepEqual(read(oracle).trim().split('\n').map(line => JSON.parse(line).operation), commandsRun);
  const entry = path.join(ctx.base, 'entry.json');
  fs.writeFileSync(entry, JSON.stringify({
    status: 'PASS', attempted: 'Run the signed native preparation, case and control.',
    observed: 'The prepared artifact matched the original native source and differed from the altered bytes.',
    evidence: attempt.commands.map(row => row.stdout.path),
    sourceDigests: Object.fromEntries(Object.entries(inputDigests).map(([file, hash]) => ['prepared/' + file, hash])),
  }));
  suite.success(item('record', '--item', native, '--attempt', grantSha256, '--entry', entry), 'record original observation');
  const originalObservation = read(path.join(dir, 'observation.json'));
  const processLog = read(oracle);
  const originalStarts = ctx.inspect().focusedGrants[grantSha256].starts;
  const worklist = () => {
    const prior = ctx.inspect();
    const counts = eventCounts(ctx);
    suite.refuse(item('worklist'), /OPEN phase=/u, 'at least the sibling remains open');
    const after = ctx.inspect();
    assert.equal(after.revision, prior.revision);
    assert.equal(after.membershipSha256, membershipSha256);
    assert.deepEqual(after.focusedGrants[grantSha256].starts, originalStarts);
    assert.deepEqual(after.activeGates, {});
    assert.deepEqual(eventCounts(ctx), counts);
    assert.equal(read(oracle), processLog);
    assert.equal(read(path.join(dir, 'observation.json')), originalObservation);
    return readJson(path.join(ctx.phaseDir, 'worklist.json'));
  };
  const reason = list => list.open.find(item => item.id === native)?.reason;
  assert.match(reason(worklist()), /focused-partial-evidence\(frontend-build/u);

  const narrower = structuredClone(contract);
  narrower.boundaryPacket.commands.find(row => row.id === 'frontend-build').scenarioIds = [frontend];
  if (mode === 'accepted') {
    await ctx.amend(narrower);
    const view = worklist();
    assert.deepEqual(view.open.map(item => item.id), [frontend]);
    assert.deepEqual(view.cleared.map(item => [item.id, item.attemptId]), [[native, grantSha256]]);
    console.log(JSON.stringify({ mode, outcome: 'PASS', originalGrant: grantSha256, receiptGateIds: Object.values(originalStarts),
      cleared: native, open: frontend, additionalGateStarts: 0 }));
    return;
  }

  const draft = path.join(ctx.phaseDir, 'adopted-contract.json');
  const adopted = read(draft);
  fs.writeFileSync(draft, JSON.stringify(narrower));
  suite.refuse(await step(ctx, { op: 'adopt' }), /requires .*--amendment.*--signature/u, 'refuse unsigned selector change');
  assert.equal(binding().contractDigest, firstBinding.contractDigest);
  fs.writeFileSync(draft, adopted);
  assert.match(reason(worklist()), /focused-partial-evidence\(frontend-build/u);
  await ctx.amend(narrower);
  assert.match(reason(worklist()), /focused-partial-evidence\(still-required/u);

  fs.appendFileSync(candidate, 'altered after the original receipt\n');
  assert.match(reason(worklist()), /stale-source/u);
  fs.writeFileSync(candidate, bytes);

  const altered = structuredClone(narrower);
  altered.boundaryPacket.commands.find(row => row.id === 'native-control').argv.push('different-control');
  await ctx.amend(altered);
  assert.equal(reason(worklist()), 'amended-scenario-commands');

  const fullyScoped = structuredClone(narrower);
  fullyScoped.boundaryPacket.commands.find(row => row.id === 'still-required').scenarioIds = [frontend];
  await ctx.amend(fullyScoped);
  assert.deepEqual(worklist().cleared.map(item => [item.id, item.attemptId]), [[native, grantSha256]]);
  suite.success(ctx.cli(['revise', '--reason', 'Advance the disposable Plan without rebinding retained evidence']),
    'change the current Plan revision');
  assert.equal(ctx.inspect().planRevision, planRevision + 1);
  assert.equal(reason(worklist()), 'amended-scenario-commands');
  console.log(JSON.stringify({ mode, outcome: 'PASS', originalGrant: grantSha256,
    refused: ['unsigned-scope', 'still-applicable-prerequisite', 'altered-candidate', 'changed-control', 'changed-plan'],
    additionalGateStarts: 0 }));
}

try {
  await qualify();
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true, force: true });
}
