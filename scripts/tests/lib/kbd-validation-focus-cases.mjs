import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const focus = 'FOCUS-001';
const sibling = 'FOCUS-SIBLING-001';
const refs = ['prepare-focus', 'shared-case', 'focus-control'];
const steps = ['prepare', 'case', 'control'];

const runner = String.raw`
import fs from 'node:fs';
import { createHash } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
const [operation, ...args] = process.argv.slice(2);
const append = (event, facts) => fs.appendFileSync(process.env.KBD_FOCUS_ORACLE,
  JSON.stringify({ event, operation, pid: process.pid, ...facts }) + '\n');
const input = fs.readFileSync(new URL('input.txt', import.meta.url));
append('start', { args, cwd: process.cwd(), execPath: process.execPath,
  inputSha256: createHash('sha256').update(input).digest('hex'),
  packet: process.env.KBD_FOCUS_PACKET, inheritedHome: Object.hasOwn(process.env, 'HOME') });
process.once('exit', code => append('exit', { code }));
if (process.env.KBD_FOCUS_RELEASE) {
  const deadline = Date.now() + 30_000;
  while (!fs.existsSync(process.env.KBD_FOCUS_RELEASE) && Date.now() < deadline) await delay(25);
  if (!fs.existsSync(process.env.KBD_FOCUS_RELEASE)) process.exit(68);
}
console.log('observed ' + operation);
process.exit(process.env.KBD_FOCUS_FAIL === operation ? 9 : 0);
`;

const readJson = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const readJournal = file => fs.existsSync(file)
  ? fs.readFileSync(file, 'utf8').trim().split('\n').filter(Boolean).map(JSON.parse)
  : [];
const ownerState = ctx => {
  const { activePath, completion, phases } = ctx.status();
  const { binding, closure } = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  return { activePath, completion, phase: phases[ctx.phase], binding, closure,
    membership: ctx.inspect().membershipSha256 };
};

async function setup(suite, id, { copyExecutable = false, hold = false, fail, twoCases = false } = {}) {
  const ctx = suite.make(`focus-${id}`);
  const mutate = (command, label, ...args) => suite.success(ctx.cli([
    ...command, '--phase', ctx.phase, '--command-id', `focus-${label}`, ...args,
  ]), label);
  mutate(['change', 'register'], 'register-sibling-change', '--id', 'C2', '--title', 'Unfinished sibling', '--sequence', '2');
  mutate(['task', 'register'], 'register-sibling-task', '--change', 'C2', '--id', 'T2', '--title', 'Unfinished sibling task');
  mutate(['change', 'transition'], 'start-owner-change', '--id', 'C1', '--status', 'in-progress');
  mutate(['task', 'transition'], 'start-owner-task', '--change', 'C1', '--id', 'T1', '--status', 'in-progress');

  const preparedRoot = fs.realpathSync(fs.mkdtempSync(path.join(ctx.base, 'prepared-')));
  fs.chmodSync(preparedRoot, 0o700);
  const journal = path.join(ctx.base, 'observed-starts.jsonl');
  const release = path.join(ctx.base, 'release-child');
  const executablePath = copyExecutable ? path.join(preparedRoot, path.basename(suite.node)) : suite.node;
  if (copyExecutable) fs.copyFileSync(suite.node, executablePath);
  const executableSha256 = suite.hash(fs.readFileSync(executablePath));
  const inputFile = path.join(preparedRoot, 'input.txt');
  fs.writeFileSync(inputFile, 'exact prepared input\n');
  fs.writeFileSync(path.join(preparedRoot, 'runner.mjs'), runner);
  const inputDigests = Object.fromEntries(['input.txt', 'runner.mjs'].map(file => [
    file, suite.hash(fs.readFileSync(path.join(preparedRoot, file))),
  ]));
  const env = { KBD_FOCUS_ORACLE: journal, KBD_FOCUS_PACKET: 'focused' };
  const argv = (...args) => [path.basename(executablePath), 'runner.mjs', ...args];
  const scenarios = [ctx.scenario(focus, 'C1/T1', refs[2]), ctx.scenario(sibling, 'C2/T2', 'sibling-control')];
  const commands = [
    { id: refs[0], kind: 'run', argv: argv('prepare'), scenarioIds: [focus] },
    { id: refs[1], kind: 'scenario', argv: argv('case', '--tags', '@packet'), scenarioIds: [focus, sibling] },
    { id: refs[2], kind: 'negativeControl', argv: argv('control'), scenarioIds: [focus] },
    { id: 'sibling-control', kind: 'negativeControl', argv: argv('sibling'), scenarioIds: [sibling] },
    ...(twoCases ? [{ id: 'second-case', kind: 'scenario', argv: argv('another'), scenarioIds: [focus] }] : []),
  ];
  const contract = ctx.contract({ scenarios, commands });
  await ctx.adopt(contract);
  const before = ownerState(ctx);
  assert.equal(before.activePath.taskId, 'T1');
  assert.equal(before.activePath.changeId, 'C1');
  assert.equal(before.phase.changes.C2.tasks.T2.status, 'pending');
  const { projectId, runId, planRevision } = ctx.inspect();
  const manifest = {
    kind: 'kbd.focused-grant/v1', projectId, runId, phaseId: ctx.phase, planRevision,
    contractDigest: before.binding.contractDigest, scenarioId: focus,
    scenarioDigest: before.binding.scenarioDigests[focus],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: id,
    preparedRoot, inputDigests,
    steps: commands.slice(0, 3).map((command, position) => ({
      commandRef: command.id,
      argv: position === 1 ? argv('case', '--tags', '(@packet) and @FOCUS-001') : command.argv,
      cwd: '.', executablePath, executableSha256,
      env: { ...env, ...(fail ? { KBD_FOCUS_FAIL: fail } : {}),
        ...(hold && position === 0 ? { KBD_FOCUS_RELEASE: release } : {}) },
    })),
  };
  return { ctx, before, contract, manifest, journal, release, inputFile, executablePath, env };
}

function pack(suite, ctx, file, args) {
  return ctx.command(suite.node, [path.join(suite.root, 'shared/scripts', file), ...args,
    '--project', ctx.project]);
}

function authorize(suite, world, manifest = world.manifest, label = 'grant') {
  const { ctx } = world;
  const { authorization, signature } = ctx.sign(manifest, label);
  return pack(suite, ctx, 'kbd-boundary-authorize.mjs', ['--phase', ctx.phase,
    '--boundary', 'B4', '--item', focus, '--authorizer', suite.operator,
    '--authorization', authorization, '--signature', signature]);
}

function admit(suite, world) {
  const response = JSON.parse(suite.success(authorize(suite, world), 'admit signed focus'));
  const digest = response.grantSha256;
  assert.match(digest, /^[a-f0-9]{64}$/);
  assert.deepEqual(response.grant.manifest, world.manifest);
  assert.deepEqual(response.grant.starts, {});
  assert.deepEqual(world.ctx.inspect().focusedGrants[digest], response.grant);
  return digest;
}

const scope = (digest, position) => `focused:${digest}:${position}`;
const gate = (name, argv) => ['gate', 'run', '--kind', 'integration', '--scope', name, '--', ...argv];
const exact = (world, digest, position) => gate(scope(digest, position), world.manifest.steps[position].argv);
const runDirect = (world, digest, position) => world.ctx.cli(exact(world, digest, position));
const startDirect = (world, digest, position) => world.ctx.start(world.ctx.binary,
  ['kbd', '--path', world.ctx.project, ...exact(world, digest, position)]);
const item = (suite, { ctx }, operation, ...args) => pack(suite, ctx, 'kbd-item-run.mjs',
  [operation, '--phase', ctx.phase, ...args]);
const itemRun = (suite, world, digest) => item(suite, world, 'run', '--item', focus, '--grant', digest);

function attemptDir({ ctx }, digest) {
  return path.join(ctx.phaseDir, 'evidence', 'items', focus, `focused-${digest}`);
}

function recordPass(suite, world, digest) {
  const { ctx } = world;
  const dir = attemptDir(world, digest);
  const attempt = readJson(path.join(dir, 'attempt.json'));
  const entry = path.join(ctx.base, 'observation-entry.json');
  fs.writeFileSync(entry, JSON.stringify({
    status: 'PASS', attempted: 'Run the three bound commands under the focused lease.',
    observed: 'Compare child terminal output, signed scopes, and exact command sequence.',
    evidence: attempt.commands.map(command => command.stdout.path),
    sourceDigests: { 'src.txt': suite.hash(fs.readFileSync(path.join(ctx.project, 'src.txt'))) },
  }));
  return item(suite, world, 'record', '--item', focus, '--attempt', digest, '--entry', entry);
}

function verifyStarts(world, operations, codes) {
  const events = readJournal(world.journal);
  assert.deepEqual(events.map(({ event, operation }) => [event, operation]),
    operations.flatMap(operation => [['start', operation], ['exit', operation]]));
  return operations.map((operation, index) => {
    const start = events[index * 2];
    const terminal = events[index * 2 + 1];
    const step = world.manifest.steps[steps.indexOf(operation)];
    assert.equal(start.cwd, world.manifest.preparedRoot);
    assert.equal(start.execPath, step.executablePath);
    assert.deepEqual(start.args, step.argv.slice(3));
    assert.equal(start.inputSha256, world.manifest.inputDigests['input.txt']);
    assert.equal(start.packet, 'focused');
    assert.equal(start.inheritedHome, false);
    assert.equal(terminal.pid, start.pid);
    assert.equal(terminal.code, codes[index]);
    return { operation, args: start.args, inputSha256: start.inputSha256,
      executableSha256: step.executableSha256, exitCode: terminal.code };
  });
}

function proof(world, id, digest, operations, codes, outcomes, { ordinaryScope } = {}) {
  const starts = verifyStarts(world, operations, codes);
  const fresh = world.ctx.inspect();
  const history = world.ctx.audit();
  const prefix = `focused:${digest}:`;
  const relevant = name => ordinaryScope ? name === ordinaryScope : name.startsWith(prefix);
  const lifecycle = history.flatMap(({ kind }) => {
    if (kind.type === 'gate_started' && relevant(kind.payload.gate.scope)) return [{ start: kind.payload.gate }];
    const finishType = ordinaryScope ? 'gate_finished' : 'focused_validation_finished';
    if (kind.type === finishType && relevant(kind.payload.receipt.scope)) {
      return [{ finish: kind.payload.receipt, observed: kind.payload.observed_child }];
    }
    return [];
  });
  assert.equal(lifecycle.length, 2 * outcomes.length);
  const receipts = outcomes.map((outcome, index) => {
    const { start } = lifecycle[2 * index];
    const { finish, observed } = lifecycle[2 * index + 1];
    assert.equal(start.scope, ordinaryScope ?? scope(digest, index));
    assert.equal(finish.scope, start.scope);
    assert.equal(finish.gateId, start.id);
    assert.equal(finish.outcome, outcome);
    assert.equal(finish.exitCode, outcome === 'blocked' ? null : codes[index]);
    if (!ordinaryScope) {
      assert.equal(observed.gateId, start.id);
      assert.equal(observed.outcome, 'exited');
      assert.equal(observed.exitCode, codes[index]);
      assert.equal(observed.signal, null);
    }
    return finish;
  });
  if (!ordinaryScope) assert.deepEqual(Object.values(fresh.focusedGrants[digest]?.starts ?? {}),
    receipts.map(receipt => receipt.gateId));
  const scoped = Object.values(fresh.latestGateReceipts).filter(receipt => relevant(receipt.scope));
  assert.deepEqual(scoped.sort((a, b) => a.scope.localeCompare(b.scope)),
    [...receipts].sort((a, b) => a.scope.localeCompare(b.scope)));
  assert.equal(Object.values(fresh.activeGates).some(current => relevant(current.scope)), false);
  return { id, starts, receipts: receipts.map(({ gateId, scope: name, outcome, exitCode }) => ({
    gateId, scope: name, outcome, exitCode,
  })) };
}

function ordinaryGate(world, name) {
  return world.ctx.cli(gate(name, [world.executablePath, path.join(world.manifest.preparedRoot, 'runner.mjs'), 'ordinary']),
    { ...world.ctx.env, ...world.env });
}

async function accepted(suite) {
  const world = await setup(suite, 'accepted');
  const digest = admit(suite, world);
  suite.success(itemRun(suite, world, digest), 'run signed focus through the item runner');
  suite.success(recordPass(suite, world, digest), 'record passing observed focus');
  const worklist = item(suite, world, 'worklist', '--compose', path.join(world.ctx.base, 'whole-parent.json'));
  suite.refuse(worklist, /open=1 cleared=1/, 'preserve the unfinished sibling at ordinary composition');
  assert.match(worklist.stdout, new RegExp(sibling));
  assert.equal(fs.existsSync(path.join(world.ctx.base, 'whole-parent.json')), false);
  assert.equal(readJson(path.join(attemptDir(world, digest), 'observation.json')).entry.status, 'PASS');
  assert.deepEqual(ownerState(world.ctx), world.before);
  return proof(world, 'focused-ordered', digest, steps, [0, 0, 0], ['passed', 'passed', 'passed']);
}

async function waitForStart(world) {
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    const started = readJournal(world.journal).find(row => row.event === 'start');
    if (started) return started;
    await delay(30);
  }
  assert.fail('fixture did not observe its first child start');
}

function release(world) {
  if (!fs.existsSync(world.release)) fs.writeFileSync(world.release, 'release\n', { flag: 'wx' });
}

async function holding(world, digest, action) {
  const direct = startDirect(world, digest, 0);
  try {
    const started = await waitForStart(world);
    return await action(direct, started);
  } finally {
    release(world);
    await direct.result;
  }
}

async function denied(suite) {
  const proofs = [];

  for (const id of ['unsafe-scope', 'wrong-argv', 'changed-input', 'changed-executable']) {
    const world = await setup(suite, id, { copyExecutable: id === 'changed-executable' });
    const { ctx } = world;
    const digest = admit(suite, world);
    if (id === 'unsafe-scope') {
      suite.refuse(ctx.cli(gate(scope('0'.repeat(64), 0), world.manifest.steps[0].argv)),
        /focused grant is not authorized/, 'refuse unknown grant scope');
      suite.refuse(ctx.cli(gate(`focused:${digest}:00`, world.manifest.steps[0].argv)),
        /focused.*scope|position/, 'refuse noncanonical position');
      suite.refuse(runDirect(world, digest, 2), /predecessor has not started/, 'refuse dependent step before prerequisite');
      suite.refuse(ordinaryGate(world, `scenario:${focus}:${refs[1]}`), /current signed focus owns/, 'refuse same-item ordinary start');
      const untouched = ctx.inspect();
      assert.deepEqual(untouched.activeGates, {});
      assert.deepEqual(untouched.latestGateReceipts, {});
    } else if (id === 'wrong-argv') {
      const changed = [...world.manifest.steps[0].argv, '--different'];
      suite.refuse(ctx.cli(gate(scope(digest, 0), changed)), /argv differs/, 'refuse changed direct argv');
    } else {
      const file = id === 'changed-input' ? world.inputFile : world.executablePath;
      fs.appendFileSync(file, 'changed bytes\n');
      suite.refuse(runDirect(world, digest, 0), /focused input digest changed/, id);
    }
    assert.deepEqual(ownerState(ctx), world.before);
    proofs.push(proof(world, id, digest, [], [], []));
  }

  {
    const world = await setup(suite, 'wrong-owner');
    const { ctx, manifest } = world;
    suite.refuse(authorize(suite, world, { ...manifest, ownerChange: 'C2', ownerTask: 'T2' }),
      /active run, plan, phase or owner/, 'refuse another existing task as owner');
    assert.deepEqual(ctx.inspect().focusedGrants, {});
    assert.deepEqual(ownerState(ctx), world.before);
    proofs.push(proof(world, 'wrong-owner', '0'.repeat(64), [], [], []));
  }

  {
    const world = await setup(suite, 'omitted-prerequisite');
    suite.refuse(authorize(suite, world, { ...world.manifest, steps: world.manifest.steps.slice(1) }),
      /omits a prerequisite explicitly mapped/, 'refuse omitted scenario-specific preparation');
    assert.deepEqual(world.ctx.inspect().focusedGrants, {});
    proofs.push(proof(world, 'omitted-prerequisite', '0'.repeat(64), [], [], []));
  }

  {
    const world = await setup(suite, 'ambiguous-case', { twoCases: true });
    suite.refuse(authorize(suite, world), /exactly one case command mapped/, 'refuse an incomplete selection of two cases');
    assert.deepEqual(world.ctx.inspect().focusedGrants, {});
    proofs.push(proof(world, 'ambiguous-case', '0'.repeat(64), [], [], []));
  }

  {
    const world = await setup(suite, 'stale-binding');
    const { ctx, contract } = world;
    const digest = admit(suite, world);
    const amended = { ...contract, scenarioMatrix: contract.scenarioMatrix.map(row =>
      row.id === focus ? { ...row, name: 'A newly adopted parent scenario revision' } : row) };
    await ctx.amend(amended);
    assert.notEqual(ownerState(ctx).binding.contractDigest, world.manifest.contractDigest);
    suite.refuse(runDirect(world, digest, 0), /parent contract or scenario binding|active run, plan, phase or owner/,
      'refuse a signed grant after a genuine binding change');
    assert.equal(ctx.inspect().membershipSha256, world.before.membership);
    proofs.push(proof(world, 'stale-binding', digest, [], [], []));
  }

  {
    const world = await setup(suite, 'competing-start', { hold: true });
    const digest = admit(suite, world);
    suite.refuse(authorize(suite, world, { ...world.manifest, nonce: 'competing-grant' }, 'second-grant'),
      /already has a current or consumed grant/, 'refuse competing grant');
    await holding(world, digest, async direct => {
      const duplicate = startDirect(world, digest, 0);
      try {
        suite.refuse(await duplicate.result, /already spent|unsettled|expected revision|already active/,
          'refuse concurrent claim before a second start');
      } finally {
        release(world);
      }
      suite.success(await direct.result, 'settle the sole admitted start');
    });
    suite.refuse(runDirect(world, digest, 0), /already spent/, 'refuse a completed position replay');
    proofs.push(proof(world, 'competing-start', digest, ['prepare'], [0], ['passed']));
  }

  {
    const world = await setup(suite, 'lost-settlement', { hold: true });
    const { ctx } = world;
    const digest = admit(suite, world);
    const nonOperator = ctx.nonOperatorEnv();
    await holding(world, digest, async (direct, started) => {
      const gateId = ctx.inspect().focusedGrants[digest].starts[0];
      assert.equal(ctx.inspect().activeGates[gateId].scope, scope(digest, 0));
      suite.refuse(runDirect(world, digest, 1), /predecessor has no successful settled receipt/,
        'refuse dependent start while predecessor is unsettled');
      assert.equal(direct.child.kill('SIGKILL'), true, 'stop only the wrapper to lose its settlement');
      const settle = ['gate', 'settle', '--id', gateId, '--reason', 'independent fixture child observation'];
      suite.refuse(ctx.cli(settle), /needs --observed-disposition/, 'require independent terminal evidence');
      const evidence = path.join(ctx.base, 'observed-child.json');
      fs.writeFileSync(evidence, JSON.stringify({ gateId, outcome: 'unknown' }));
      suite.refuse(ctx.cli([...settle, '--observed-disposition', evidence]), /terminal child disposition/,
        'refuse unknown or nonterminal child');
      assert.equal(readJournal(world.journal).length, 1);
      release(world);
      const stopped = await direct.result;
      assert.ifError(stopped.error);
      assert.equal(stopped.signal, 'SIGKILL');
      const terminal = readJournal(world.journal).at(-1);
      assert.equal(terminal.event, 'exit');
      assert.equal(terminal.pid, started.pid);
      fs.writeFileSync(evidence, JSON.stringify({ gateId, outcome: 'exited', exitCode: terminal.code }));
      const justified = [...settle, '--observed-disposition', evidence];
      suite.refuse(ctx.cli(justified, nonOperator), /operator|authorized/i, 'refuse an ordinary enrolled signer');
      assert.equal(ctx.inspect().activeGates[gateId].scope, scope(digest, 0));
      const settled = JSON.parse(suite.success(ctx.cli(justified), 'abandon the observed lost start as operator'));
      assert.equal(settled.outcome, 'blocked');
      assert.match(settled.summary, new RegExp(suite.hash(fs.readFileSync(evidence))));
      suite.refuse(ctx.cli(justified), /no unsettled start/, 'abandonment is recorded once');
    });
    suite.refuse(runDirect(world, digest, 0), /already spent/, 'an abandoned position stays spent');
    suite.refuse(runDirect(world, digest, 1), /predecessor has no successful settled receipt/,
      'an abandoned predecessor cannot authorize the next start');
    proofs.push(proof(world, 'lost-settlement', digest, ['prepare'], [0], ['blocked']));
  }

  {
    const world = await setup(suite, 'settlement-drift', { hold: true });
    const digest = admit(suite, world);
    await holding(world, digest, async direct => {
      fs.appendFileSync(world.inputFile, 'changed after actual start\n');
      release(world);
      suite.refuse(await direct.result, /focused prepared inputs changed at settlement/,
        'refuse passing settlement after input drift');
    });
    const receipt = world.ctx.inspect().latestGateReceipts[`integration:${scope(digest, 0)}`];
    assert.equal(receipt.exitCode, 0);
    assert.match(receipt.summary, /inputs changed at settlement/);
    fs.writeFileSync(world.inputFile, 'exact prepared input\n');
    suite.refuse(runDirect(world, digest, 1), /predecessor has no successful settled receipt/,
      'restoring the bytes cannot turn a failed predecessor into a pass');
    proofs.push(proof(world, 'settlement-drift', digest, ['prepare'], [0], ['failed']));
  }

  for (const [position, operation] of steps.entries()) {
    const id = `failed-${operation}`;
    const world = await setup(suite, id, { fail: operation });
    const digest = admit(suite, world);
    suite.success(itemRun(suite, world, digest), 'capture the actual failed focus attempt');
    suite.refuse(recordPass(suite, world, digest), /PASS refused/, 'a failed command cannot earn a PASS');
    if (position + 1 < steps.length) {
      suite.refuse(runDirect(world, digest, position + 1), /predecessor has no successful settled receipt/,
        'direct gate cannot launch after a failed predecessor');
    }
    assert.equal(fs.existsSync(path.join(attemptDir(world, digest), 'observation.json')), false);
    const prefix = steps.slice(0, position);
    proofs.push(proof(world, id, digest, [...prefix, operation],
      [...prefix.map(() => 0), 9], [...prefix.map(() => 'passed'), 'failed']));
  }

  {
    const world = await setup(suite, 'ordinary-incomplete-parent');
    suite.refuse(ordinaryGate(world, 'whole-parent'), /implementation is incomplete for the active phase/,
      'ordinary integration remains blocked on the incomplete parent');
    assert.deepEqual(ownerState(world.ctx), world.before);
    proofs.push(proof(world, 'ordinary-incomplete-parent', '', [], [], ['blocked'], { ordinaryScope: 'whole-parent' }));
    const previousScope = `scenario:${focus}:${refs[1]}`;
    suite.refuse(ordinaryGate(world, previousScope), /implementation is incomplete for the active phase/,
      'capture an existing ordinary blocked receipt in the same item');
    suite.refuse(authorize(suite, world), /ordinary scenario execution already started/,
      'preserve the prior ordinary receipt and refuse first-use focus');
    assert.deepEqual(world.ctx.inspect().focusedGrants, {});
    proofs.push(proof(world, 'existing-ordinary-receipt', '', [], [], ['blocked'], { ordinaryScope: previousScope }));
  }

  return proofs;
}

export async function focusCases(suite, selection) {
  assert.ok(['accepted', 'denied'].includes(selection));
  return selection === 'accepted' ? [await accepted(suite)] : denied(suite);
}
