// Issue #267: a fresh contract-bound phase is finished one open item at a time.
// Every scenario drives the shipped entry points (kbd-phase-close-eval,
// kbd-item-run, kbd-boundary-authorize) and the real `prometheus` binary against
// a real signed journal in an isolated HOME. Nothing is mocked.
//
//   PROMETHEUS_CLI_TEST_BINARY  the prometheus build under test (required)
//   PROMETHEUS_267_MINI_ROOT    a prometheus-skills-mini checkout with the port;
//                               when unset the mini scenarios report as skipped
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test, { after } from 'node:test';
import { fileURLToPath } from 'node:url';
import { disposition, eventCounts, fixture, step, surface } from './lib/kbd-phase-closure-adapter.mjs';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const binary = process.env.PROMETHEUS_CLI_TEST_BINARY;
assert.ok(binary && fs.statSync(binary).isFile(), 'supply the candidate PROMETHEUS_CLI_TEST_BINARY');
const miniRoot = process.env.PROMETHEUS_267_MINI_ROOT;
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-267-')));
after(() => fs.rmSync(scratch, { recursive: true, force: true }));

const FULL = { label: 'full', item: [process.execPath, path.join(repo, 'shared/scripts/kbd-item-run.mjs')],
  entry: ['bash', path.join(repo, 'shared/scripts/kbd-phase-close-eval.sh')],
  authorize: [process.execPath, path.join(repo, 'shared/scripts/kbd-boundary-authorize.mjs')] };
const MINI = miniRoot && { label: 'mini', item: [process.execPath, path.join(miniRoot, 'scripts/kbd-item-run.mjs')],
  entry: [process.execPath, path.join(miniRoot, 'scripts/kbd-phase-close-eval.mjs')],
  authorize: [process.execPath, path.join(miniRoot, 'scripts/kbd-boundary-authorize.mjs')] };
const A = 'WLA-1';
const B = 'WLB-1';
const DISPOSITION = 'phase_disposition_recorded';
const GATE_STARTED = 'gate_started';

const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const write = (file, text) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
};

function proc(ctx, [program, ...prefix], args) {
  const out = spawnSync(program, [...prefix, ...args], { cwd: ctx.project, env: ctx.env, encoding: 'utf8', timeout: 180_000, maxBuffer: 32 << 20 });
  if (out.error) throw out.error;
  return { code: out.status, stdout: out.stdout, stderr: out.stderr, text: out.stdout + out.stderr };
}
const kbd = (ctx, ...args) => proc(ctx, [binary, 'kbd', '--path', ctx.project], args);
const ok = out => {
  assert.equal(out.code, 0, out.text);
  return out;
};
const status = ctx => JSON.parse(ok(kbd(ctx, 'status', '--json')).stdout);
const item = (ctx, pack, ...args) => proc(ctx, pack.item, args);
const finish = (ctx, pack) => proc(ctx, pack.entry, ['--phase', ctx.phase]);
const authorize = (ctx, pack, ...args) => proc(ctx, pack.authorize, ['--phase', ctx.phase, '--authorizer', 'operator@kbd.test', ...args]);
const count = (ctx, kind) => eventCounts(ctx)[kind] ?? 0;
const scopes = ctx => Object.values(status(ctx).latestGateReceipts ?? {}).map(receipt => receipt.scope);
const setOracle = (ctx, letter, value) => write(path.join(ctx.project, 'oracle', `${letter}.txt`), value);

/** Two scenarios, each with one scenario command and one negative control, plus a shared build. */
function contract(ctx, { repairAttempts = 2, ownerA = 'T1', twoCommands = false } = {}) {
  const base = read(path.join(repo, 'shared/references/conformance/kbd-contract-v2/golden/contract.json'));
  const state = status(ctx);
  const scenario = (id, letter, owner) => ({ ...base.scenarioMatrix[0], id, name: `Item ${letter} holds`, scopeRefs: [`Outcome ${letter}`],
    ownerTask: owner, productionEntry: `node tools/scenario.mjs ${letter}`,
    negativeControl: { input: `oracle ${letter} disabled`, expectedRejection: 'the control reports the rejection', commandRef: `neg-${letter.toLowerCase()}` },
    invalidationKeys: [`src-${letter.toLowerCase()}.txt`] });
  const commands = letter => [
    { id: `scn-${letter.toLowerCase()}`, argv: ['node', 'tools/scenario.mjs', letter], kind: 'scenario', scenarioIds: [`WL${letter}-1`] },
    ...(twoCommands && letter === 'A'
      ? [{ id: 'scn-a2', argv: ['node', 'tools/scenario.mjs', 'A2'], kind: 'scenario', scenarioIds: [A] }] : []),
    { id: `neg-${letter.toLowerCase()}`, argv: ['node', 'tools/scenario.mjs', letter, '--negative'], kind: 'negativeControl', scenarioIds: [`WL${letter}-1`] },
  ];
  return { ...base,
    identity: { projectId: state.projectId, runId: state.runId, phaseId: ctx.phase },
    scenarioMatrix: [scenario(A, 'A', ownerA), scenario(B, 'B', 'T1')],
    functionalScope: ['Outcome A', 'Outcome B'],
    requiredSafetyChecks: [{ id: 'SAFE-1', description: 'Each item is proven on its own evidence', scenarioIds: [A, B] }],
    budgets: { ...base.budgets, repairAttempts },
    boundaryPacket: { ...base.boundaryPacket,
      commands: [{ id: 'build', argv: ['node', 'tools/build.mjs'], kind: 'build' }, ...commands('A'), ...commands('B')] },
    status: { implementationComplete: true },
    closure: { ...base.closure, implementationComplete: true } };
}

/** A phase with an adopted v2 contract, complete production and (optionally) the B4 authorization. */
async function setup(label, { pack = FULL, authorized = true, ...options } = {}) {
  const ctx = fixture(scratch, label, binary);
  ctx.surface = surface('full-source', repo, { sourceLayout: true });
  write(path.join(ctx.project, 'tools/build.mjs'), "import fs from 'node:fs';\nfs.writeFileSync('build.ok', 'built\\n');\nconsole.log('BUILD ok');\n");
  write(path.join(ctx.project, 'tools/scenario.mjs'), `import fs from 'node:fs';
const [id, mode] = process.argv.slice(2);
if (mode === '--negative') { console.log('NEGATIVE ' + id + ' rejected the disabled oracle'); process.exit(0); }
const oracle = fs.readFileSync('oracle/' + id + '.txt', 'utf8').trim();
if (oracle === 'hang') { fs.writeFileSync('started-' + id, 'started'); setInterval(() => {}, 1000); }
else { console.log('SCENARIO ' + id + ' oracle=' + oracle); process.exit(oracle === 'pass' ? 0 : 1); }
`);
  for (const letter of ['A', 'A2', 'B']) setOracle(ctx, letter, 'pass');
  write(path.join(ctx.project, 'src-a.txt'), 'production source for A\n');
  write(path.join(ctx.project, 'src-b.txt'), 'production source for B\n');
  write(path.join(ctx.phaseDir, 'adopted-contract.json'), `${JSON.stringify(contract(ctx, options), null, 2)}\n`);
  const adopted = await step(ctx, { op: 'adopt' });
  assert.equal(adopted.exit, 0, adopted.stdout + adopted.stderr);
  for (const to of ['in-progress', 'complete']) {
    kbd(ctx, 'task', 'transition', '--phase', ctx.phase, '--change', 'C1', '--id', 'T1', '--command-id', `wl-task-${to}`, '--status', to);
    kbd(ctx, 'change', 'transition', '--phase', ctx.phase, '--id', 'C1', '--command-id', `wl-change-${to}`, '--status', to);
  }
  assert.equal(status(ctx).phases[ctx.phase].changes.C1.implementationStatus, 'complete', 'fixture production is complete');
  if (authorized) ok(authorize(ctx, pack));
  return ctx;
}

function latestAttempt(ctx, id) {
  const dir = path.join(ctx.phaseDir, 'evidence/items', id);
  const name = fs.readdirSync(dir).sort().at(-1);
  return { dir: path.join(dir, name), attempt: read(path.join(dir, name, 'attempt.json')) };
}

/** Write an observation entry citing the attempt's own outputs; returns its path. */
function entryFile(ctx, id, { verdict = 'PASS', evidence, source } = {}) {
  const letter = id === A ? 'a' : 'b';
  const { attempt } = latestAttempt(ctx, id);
  const cited = evidence ?? attempt.commands.filter(command => command.kind !== 'build').map(command => command.stdout.path);
  const sourceFile = source ?? `src-${letter}.txt`;
  const file = path.join(ctx.base, `entry-${id}-${Date.now()}-${Math.random().toString(16).slice(2)}.json`);
  const measured = value => ({ value, class: 'measured' });
  write(file, JSON.stringify({ status: verdict, attempted: `ran the bound commands of ${id}`,
    observed: `read the captured output of ${id}: oracle ${verdict === 'PASS' ? 'held' : 'was not met'}`, evidence: cited,
    sourceDigests: { [sourceFile]: hash(fs.readFileSync(path.join(ctx.project, sourceFile))) },
    budgetConsumption: { source: 'test (self-reported)', values: { timeMinutes: measured(1), toolCalls: measured(1), repairAttempts: measured(0), noProgress: measured(0) } },
    executedBy: { harness: 'node-test', version: process.version, model: 'none' } }));
  return file;
}
const record = (ctx, pack, id, options) => item(ctx, pack, 'record', '--phase', ctx.phase, '--item', id, '--entry', entryFile(ctx, id, options));
const run = (ctx, pack, id) => item(ctx, pack, 'run', '--phase', ctx.phase, '--item', id);
function clear(ctx, pack, id) {
  ok(run(ctx, pack, id));
  ok(record(ctx, pack, id));
}

for (const pack of [FULL, ...(MINI ? [MINI] : [])]) {
  test(`${pack.label}: two open items clear one at a time and the phase is decided once (WL-02/03/04/05/11/01)`, async () => {
    const ctx = await setup(`${pack.label}-two-items`, { pack, authorized: false });

    // WL-02 fresh phase, nothing run: today's recorded refusal, plus the derived views.
    const first = finish(ctx, pack);
    assert.equal(first.code, 2, first.text);
    assert.match(first.stdout, /evidence-missing/);
    assert.equal(count(ctx, DISPOSITION), 1);
    assert.deepEqual(read(path.join(ctx.phaseDir, 'worklist.json')).open.map(entry => [entry.id, entry.reason]), [[A, 'never-run'], [B, 'never-run']]);

    // Without the B4 authorization nothing is dispatched.
    const unauthorized = run(ctx, pack, A);
    assert.equal(unauthorized.code, 2, unauthorized.text);
    assert.match(unauthorized.stdout, /no B4 authorization/);
    assert.equal(count(ctx, GATE_STARTED), 0);
    ok(authorize(ctx, pack));

    // WL-03 run A only: B's commands never start, and no phase decision is recorded.
    ok(run(ctx, pack, A));
    const afterA = scopes(ctx);
    assert.ok(afterA.includes(`scenario:${A}:scn-a`) && afterA.includes(`scenario:${A}:neg-a`) && afterA.includes(`scenario:${A}:build`), afterA.join());
    assert.ok(!afterA.some(scope => scope.startsWith(`scenario:${B}:`)), `B must not run: ${afterA.join()}`);

    // WL-05 exit 0 with no observation never clears.
    const unobserved = finish(ctx, pack);
    assert.equal(unobserved.code, 8, unobserved.text);
    assert.match(unobserved.stdout, new RegExp(`${A} B5 awaiting-observation`));
    assert.match(unobserved.stdout, new RegExp(`${B} B4 never-run`));
    assert.equal(count(ctx, DISPOSITION), 1, 'an open list records no whole-phase disposition');

    // WL-05 / WL-11 an observation must cite this attempt's scenario AND control output.
    const foreign = record(ctx, pack, A, { evidence: ['not-an-output.txt'] });
    assert.equal(foreign.code, 2, foreign.text);
    assert.match(foreign.stdout, /not an output file/);
    const uncited = record(ctx, pack, A, { evidence: ['stdout-scn-a.txt'] });
    assert.equal(uncited.code, 2, uncited.text);
    assert.match(uncited.stdout, /does not cite the output of neg-a/);
    ok(record(ctx, pack, A));
    const again = record(ctx, pack, A);
    assert.equal(again.code, 2, again.text);
    assert.match(again.stdout, /never rewritten/);

    const onlyB = finish(ctx, pack);
    assert.equal(onlyB.code, 8, onlyB.text);
    assert.doesNotMatch(onlyB.stdout, new RegExp(`${A} `));
    assert.match(onlyB.stdout, /open=1 cleared=1/);
    assert.equal(count(ctx, DISPOSITION), 1);
    assert.equal(disposition(ctx).disposition, 'REFUSED_BLOCKED');

    // WL-04 clearing the last item triggers exactly one whole-phase decision.
    clear(ctx, pack, B);
    const closed = finish(ctx, pack);
    assert.equal(closed.code, 0, closed.text);
    assert.match(closed.stdout, /CLOSED phase=/);
    assert.equal(count(ctx, DISPOSITION), 2);
    assert.equal(disposition(ctx).disposition, 'CLOSED');

    // WL-01 everything proven: the entry closes (here: is already closed) and runs nothing.
    const gates = count(ctx, GATE_STARTED);
    const repeat = finish(ctx, pack);
    assert.equal(repeat.code, 0, repeat.text);
    assert.match(repeat.stdout, /ALREADY-CLOSED/);
    assert.equal(count(ctx, GATE_STARTED), gates);
    assert.equal(count(ctx, DISPOSITION), 2);
  });
}

test('a receipt for different argv on the item scope does not clear it (WL-05)', async () => {
  const ctx = await setup('receipt-mismatch');
  clear(ctx, FULL, A);
  kbd(ctx, 'gate', 'run', '--kind', 'integration', '--scope', `scenario:${A}:scn-a`, '--', 'node', 'tools/scenario.mjs', 'A', 'extra');
  const out = finish(ctx, FULL);
  assert.equal(out.code, 8, out.text);
  assert.match(out.stdout, new RegExp(`${A} B5 receipt-mismatch\\(scn-a\\)`));
});

test('a failed item stays open; a rerun needs B5 authority and repair budget (WL-06)', async () => {
  const ctx = await setup('repair', { repairAttempts: 1 });
  setOracle(ctx, 'A', 'fail');
  ok(run(ctx, FULL, A));
  const optimistic = record(ctx, FULL, A);
  assert.equal(optimistic.code, 2, optimistic.text);
  assert.match(optimistic.stdout, /PASS refused: scenario command scn-a exited 1/);
  ok(record(ctx, FULL, A, { verdict: 'FAIL' }));
  const open = finish(ctx, FULL);
  assert.equal(open.code, 8, open.text);
  assert.match(open.stdout, new RegExp(`${A} B5 product-oracle-unmet`));

  setOracle(ctx, 'A', 'pass');
  const unauthorized = run(ctx, FULL, A);
  assert.equal(unauthorized.code, 2, unauthorized.text);
  assert.match(unauthorized.stdout, /needs an owner B5 authorization/);
  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', A, '--reason', 'oracle input corrected'));
  ok(run(ctx, FULL, A));
  assert.equal(latestAttempt(ctx, A).attempt.boundary, 'B5');
  ok(record(ctx, FULL, A));
  assert.match(finish(ctx, FULL).stdout, /open=1 cleared=1/);

  // The single repair is spent: a further rerun is refused even with authority.
  fs.appendFileSync(path.join(ctx.project, 'src-a.txt'), 'changed after the evidence\n');
  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', A, '--reason', 'source changed'));
  const exhausted = run(ctx, FULL, A);
  assert.equal(exhausted.code, 2, exhausted.text);
  assert.match(exhausted.stdout, /repair budget exhausted \(1 of 1/);
});

test('a lost first run is unsettled, never re-dispatched, and recoverable under B5 (WL-07)', async () => {
  const ctx = await setup('unsettled');
  setOracle(ctx, 'A', 'hang');
  const [program, ...prefix] = FULL.item;
  const child = spawn(program, [...prefix, 'run', '--phase', ctx.phase, '--item', A], { cwd: ctx.project, env: ctx.env, detached: true, stdio: 'ignore' });
  const started = path.join(ctx.project, 'started-A');
  for (let waited = 0; !fs.existsSync(started); waited += 100) {
    assert.ok(waited < 120_000, 'the scenario command never started');
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  process.kill(-child.pid, 'SIGKILL');
  await new Promise(resolve => child.on('close', resolve));

  const active = Object.values(status(ctx).activeGates ?? {});
  assert.equal(active.length, 1, 'the killed scenario command leaves one unsettled start');
  const listed = finish(ctx, FULL);
  assert.equal(listed.code, 8, listed.text);
  assert.match(listed.stdout, new RegExp(`${A} B5 unsettled\\(${active[0].id}\\)`));
  assert.equal(count(ctx, DISPOSITION), 0, 'a crashed first attempt is ledger mode: no phase decision');

  setOracle(ctx, 'A', 'pass');
  const redispatch = run(ctx, FULL, A);
  assert.equal(redispatch.code, 2, redispatch.text);
  assert.match(redispatch.stdout, /unsettled/);
  const noAuthority = item(ctx, FULL, 'settle', '--phase', ctx.phase, '--item', A, '--reason', 'runner was killed');
  assert.equal(noAuthority.code, 2, noAuthority.text);
  assert.match(noAuthority.stdout, /needs an owner B5 authorization/);

  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', A, '--reason', 'lost run reconciled'));
  ok(item(ctx, FULL, 'settle', '--phase', ctx.phase, '--item', A, '--reason', 'runner was killed'));
  assert.equal(Object.keys(status(ctx).activeGates ?? {}).length, 0);
  ok(run(ctx, FULL, A));
  ok(record(ctx, FULL, A));
  assert.match(finish(ctx, FULL).stdout, /open=1 cleared=1/);
});

test('changing one item\'s source reopens only that item (WL-08)', async () => {
  const ctx = await setup('invalidation');
  clear(ctx, FULL, A);
  clear(ctx, FULL, B);
  fs.appendFileSync(path.join(ctx.project, 'src-a.txt'), 'changed after the evidence\n');
  const out = finish(ctx, FULL);
  assert.equal(out.code, 8, out.text);
  assert.match(out.stdout, new RegExp(`${A} B5 stale-source\\(src-a.txt\\)`));
  assert.doesNotMatch(out.stdout, new RegExp(`${B} `));
  assert.match(out.stdout, /open=1 cleared=1/);
  assert.equal(count(ctx, DISPOSITION), 0);
});

test('a rerun needs only the item\'s own change complete; a first run still needs the whole phase (WL-09)', async () => {
  const ctx = await setup('sibling-change');
  setOracle(ctx, 'A', 'fail');
  ok(run(ctx, FULL, A));
  ok(record(ctx, FULL, A, { verdict: 'FAIL' }));
  ok(kbd(ctx, 'change', 'register', '--command-id', 'wl-c2', '--phase', ctx.phase, '--id', 'C2', '--title', 'Unrelated repair'));
  ok(kbd(ctx, 'task', 'register', '--command-id', 'wl-t2', '--phase', ctx.phase, '--change', 'C2', '--id', 'T2', '--title', 'Unrelated task'));
  assert.notEqual(status(ctx).phases[ctx.phase].changes.C2.implementationStatus, 'complete');

  setOracle(ctx, 'A', 'pass');
  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', A, '--reason', 'oracle input corrected'));
  ok(run(ctx, FULL, A));
  const rerun = latestAttempt(ctx, A).attempt;
  assert.deepEqual(rerun.commands.map(command => [command.commandId, command.outcome]), [['build', 'passed'], ['scn-a', 'passed'], ['neg-a', 'passed']]);
  ok(record(ctx, FULL, A));

  // B has never run: its first run is B4 and still needs every change complete.
  const firstRun = run(ctx, FULL, B);
  assert.equal(firstRun.code, 2, firstRun.text);
  assert.match(firstRun.stdout, /B4 needs complete production; change C2 is not complete/);
  const direct = kbd(ctx, 'gate', 'run', '--kind', 'integration', '--scope', `scenario:${B}:scn-b`, '--', 'node', 'tools/scenario.mjs', 'B');
  assert.notEqual(direct.code, 0);
  assert.match(direct.stdout, /implementation is incomplete for the active phase/);
});

test('an item proven in a whole-packet result is kept; only the failed item is rerun (WL-13)', async () => {
  const ctx = await setup('mixed');
  const state = status(ctx);
  const measured = value => ({ value, class: 'measured' });
  const classic = (id, verdict) => ({ id, status: verdict, attempted: 'ran the whole packet once', observed: `packet result for ${id}`, evidence: 'packet output' });
  write(path.join(ctx.phaseDir, 'boundary-results.json'), JSON.stringify({ phase: ctx.phase, projectId: state.projectId, runId: state.runId,
    contractDigest: disposition(ctx).binding.contractDigest,
    sourceDigests: { 'src-a.txt': hash(fs.readFileSync(path.join(ctx.project, 'src-a.txt'))), 'src-b.txt': hash(fs.readFileSync(path.join(ctx.project, 'src-b.txt'))) },
    budgetConsumption: { source: 'test (self-reported)', values: { timeMinutes: measured(2), toolCalls: measured(3), repairAttempts: measured(0), noProgress: measured(0) } },
    scenarios: [classic(A, 'PASS'), classic(B, 'FAIL')] }));
  const refused = finish(ctx, FULL);
  assert.equal(refused.code, 3, refused.text);
  assert.deepEqual(read(path.join(ctx.phaseDir, 'worklist.json')).open.map(entry => [entry.id, entry.reason]), [[B, 'product-oracle-unmet']]);

  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', B, '--reason', 'B repaired'));
  clear(ctx, FULL, B);
  assert.ok(!scopes(ctx).some(scope => scope.startsWith(`scenario:${A}:`)), 'A was already proven and must not rerun');
  const before = count(ctx, DISPOSITION);
  const closed = finish(ctx, FULL);
  assert.equal(closed.code, 0, closed.text);
  assert.equal(count(ctx, DISPOSITION), before + 1);
  assert.equal(disposition(ctx).disposition, 'CLOSED');
});

test('every scenario command of an item must exit 0 and be cited (WL-14)', async () => {
  const ctx = await setup('two-commands', { twoCommands: true });
  setOracle(ctx, 'A2', 'fail');
  ok(run(ctx, FULL, A));
  const partial = record(ctx, FULL, A);
  assert.equal(partial.code, 2, partial.text);
  assert.match(partial.stdout, /PASS refused: scenario command scn-a2 exited 1/);
  ok(record(ctx, FULL, A, { verdict: 'FAIL' }));

  setOracle(ctx, 'A2', 'pass');
  ok(authorize(ctx, FULL, '--boundary', 'B5', '--item', A, '--reason', 'second command corrected'));
  ok(run(ctx, FULL, A));
  ok(record(ctx, FULL, A));
  assert.match(finish(ctx, FULL).stdout, /open=1 cleared=1/);
});

test('one B5 authorization backs one rerun, and hand-written evidence does not clear an item (review M2/M3)', async () => {
  const ctx = await setup('authority-and-evidence');
  for (const [letter, id] of [['A', A], ['B', B]]) {
    setOracle(ctx, letter, 'fail');
    ok(run(ctx, FULL, id));
    ok(record(ctx, FULL, id, { verdict: 'FAIL' }));
    setOracle(ctx, letter, 'pass');
  }
  // An unscoped authorization names no item; the first rerun spends it.
  ok(authorize(ctx, FULL, '--boundary', 'B5', '--reason', 'both oracles corrected'));
  ok(run(ctx, FULL, A));
  const reused = run(ctx, FULL, B);
  assert.equal(reused.code, 2, reused.text);
  assert.match(reused.stdout, /needs an owner B5 authorization .* that no other rerun has used/);

  // A observation written by hand over edited output is not this attempt's captured evidence.
  const { dir, attempt } = latestAttempt(ctx, A);
  const forged = 'SCENARIO A oracle=pass (edited)\n';
  fs.writeFileSync(path.join(dir, 'stdout-scn-a.txt'), forged);
  const cite = name => ({ path: name, sha256: hash(fs.readFileSync(path.join(dir, name))) });
  write(path.join(dir, 'observation.json'), JSON.stringify({ schema: 'kbd.item-observation/v1', attemptId: attempt.attemptId,
    entry: { id: A, status: 'PASS', attempted: 'ran A', observed: 'A held', evidence: 'edited' },
    evidenceFiles: [cite('stdout-scn-a.txt'), cite('stdout-neg-a.txt')],
    sourceDigests: { 'src-a.txt': hash(fs.readFileSync(path.join(ctx.project, 'src-a.txt'))) } }));
  const listed = finish(ctx, FULL);
  assert.equal(listed.code, 8, listed.text);
  assert.match(listed.stdout, new RegExp(`${A} B5 evidence-mismatch\\(stdout-scn-a.txt\\)`));
  assert.equal(count(ctx, DISPOSITION), 0);
});

test('mini parity is exercised when a mini checkout is supplied (WL-12)', { skip: MINI ? false : 'PROMETHEUS_267_MINI_ROOT is not set' }, () => {
  assert.ok(fs.existsSync(MINI.item[1]) && fs.existsSync(MINI.entry[1]), 'the mini checkout lacks the worklist port');
});
