import assert from 'node:assert/strict';
import { qualifyCases } from './staged-team-case-matrix.mjs';
import { compareTopologies, pairedBenefit } from './staged-team-comparison.mjs';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync, rmSync, realpathSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { execFile } from 'node:child_process';

const exec = promisify(execFile);
const root = fileURLToPath(new URL('../../', import.meta.url));
const corpus = join(root, 'evals/staged-agent-team-lifecycle/v1');
const transfer = JSON.parse(readFileSync(join(corpus, 'writer-transfer.json')));
const missing = JSON.parse(readFileSync(join(corpus, 'missing-skill.json')));
const cli = process.env.STAGED_TEAM_CLI ?? join(root, 'skills/process/agent-team-creator/scripts/cli.mjs');
const cases = JSON.parse(readFileSync(join(corpus, 'decisions.json'))).cases;
const observed = new Map();
function check(id, actual) {
  const expected = cases.find(c => c.id === id).expected;
  const result = { decision: actual.decision, reasonCode: actual.reasonCode };
  assert.deepEqual(result, expected, id);
  observed.set(id, result);
}
const sandbox = realpathSync(mkdtempSync(join(tmpdir(), 'staged-agent-team-')));
const project = join(sandbox, 'project'),
  home = join(sandbox, 'home'),
  host = join(sandbox, 'host');
for (const dir of [project, home, host, join(home, '.codex')]) mkdirSync(dir, { recursive: true });
const state = join(host, 'team.json'),
  policyPath = join(host, 'policy.json');
const env = {
  PATH: process.env.PATH,
  HOME: home,
  CODEX_HOME: join(home, '.codex'),
  XDG_CONFIG_HOME: join(home, '.config'),
  TMPDIR: sandbox,
  PROMETHEUS_TEAM_AUTHORITY: policyPath,
  OTEL_SDK_DISABLED: 'true',
  DO_NOT_TRACK: '1',
};
const json = (file, value) => writeFileSync(file, JSON.stringify(value, null, 2) + '\n');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const read = () => JSON.parse(readFileSync(state));
async function call(command, input, extra = {}) {
  const file = join(host, randomUUID() + '.json');
  json(file, { state, ...input });
  try {
    const { stdout } = await exec(process.execPath, [cli, command, '--input', file], {
      cwd: project,
      env,
      timeout: 30000,
      ...extra,
    });
    return JSON.parse(stdout);
  } catch (error) {
    if (error.code === 2 && error.stdout) {
      const result = JSON.parse(error.stdout);
      if (result.decision === 'blocked') return result;
    }
    throw error;
  }
}
const budgets = {
  contextTokens: 128,
  outputTokens: 32,
  reasoningTokens: 16,
  seconds: 30,
  quota: 9,
  costMicros: 0,
  retries: 1,
};
const roleIds = ['writer-a', 'writer-b', 'writer-c'];
const team = {
  schemaVersion: 1,
  id: 'pack',
  outcome: 'Normalize two independent receipt files',
  scope: 'project',
  harness: 'codex',
  roles: roleIds.map(id => ({
    id,
    description: 'Fixture writer',
    prompt: 'Process the assigned receipt only.',
    skills: [],
    owns: [],
    inputs: ['receipt'],
    outputs: ['normalized receipt'],
    dependsOn: [],
  })),
};
const policy = {
  schemaVersion: 1,
  teamId: team.id,
  project,
  localOnly: true,
  assignments: [],
  routes: [
    {
      id: 'fixture-local',
      modelRevision: 'fixture-v1',
      authorized: true,
      entitled: true,
      invocable: true,
      harness: 'codex',
      local: true,
      override: true,
      capabilities: ['read'],
      dataClasses: ['fixture'],
      deploymentContext: 4096,
      maxOutput: 1024,
      worstCaseCostMicros: 0,
      worstCaseSeconds: 12,
      worstCaseQuota: 1,
      observations: [],
    },
  ],
  skills: [],
  workers: [],
};
for (const t of transfer.tasks) {
  const budget = { ...budgets, quota: t.remainingQuota };
  policy.assignments.push({
    id: t.id,
    ceiling: budget,
    roles: roleIds.map(id => ({
      id,
      checkpoints: ['plan', 'execute'],
      brief: {
        id: t.id,
        owner: id,
        objective: 'Produce ' + t.id,
        question: 'What status belongs to this receipt?',
        harness: 'codex',
        inputs: ['source receipt'],
        outputs: [t.boundary],
        evidence: t.evidence,
        dependsOn: [],
        scope: [t.boundary],
        writeBoundaries: [t.boundary],
        allowedTools: ['read', 'write'],
        allowedEffects: ['local-output'],
        stopCondition: 'validated output',
        budget,
        skills: [],
        requirements: {
          capabilities: ['read'],
          dataClass: 'fixture',
          localOnly: true,
          override: true,
          profile: 'receipt-normalization',
        },
      },
    })),
  });
}
function request(checkpoint, changes) {
  const current = read();
  return {
    state,
    project,
    checkpoint,
    goal: team.outcome,
    intentId: randomUUID(),
    expectedRevision: current.revision,
    expectedRosterRevision: current.lifecycle?.revision ?? 0,
    changes,
  };
}
const baseline = structuredClone(policy);
let worker, siblingWorker, upstream;
try {
  await exec('git', ['init', '-q', project], { env });
  writeFileSync(
    join(home, '.codex', 'config.toml'),
    '[projects.' + JSON.stringify(project) + ']\ntrust_level = "trusted"\n[analytics]\nenabled = false\n'
  );
  json(policyPath, policy);
  await call('init', { team });
  const initial = request(
    'plan',
    transfer.tasks.map(t => ({ id: t.id, owner: t.owner, action: 'add', reason: 'independent receipt output' }))
  );
  assert.equal((await call('roster-apply', initial)).reasonCode, 'plan-reconciled');
  for (const t of transfer.tasks) {
    const st = read();
    await call('roster-start', {
      expectedRevision: st.revision,
      task: {
        id: t.id,
        owner: t.owner,
        expectedTaskRevision: st.tasks.find(a => a.id === t.id).revision,
        generation: 1,
      },
    });
  }
  // A real child performs a create-once effect. Its acknowledgement is lost to the coordinator.
  const reservation = {
    taskId: 'index',
    owner: 'writer-a',
    generation: 1,
    expectedTaskRevision: 1,
    effect: 'local-output',
    effectId: 'index-published-01',
  };
  await call('roster-effect', { expectedRevision: read().revision, ...reservation });
  await assert.rejects(call('roster-effect', { expectedRevision: read().revision, ...reservation }), error =>
    error.stderr.includes('effect-uncertain')
  );
  const sink = join(host, 'effect.json');
  worker = spawn(
    process.execPath,
    [
      '-e',
      "require('node:fs').writeFileSync(process.argv[1],JSON.stringify({id:'index-published-01',outcome:'applied'}),{flag:'wx'});process.stdout.write('applied\\n');setInterval(()=>{},10000)",
      sink,
    ],
    { env, stdio: ['ignore', 'pipe', 'inherit'] }
  );
  await once(worker.stdout, 'data');
  let st = read();
  await call('task', {
    expectedRevision: st.revision,
    task: {
      action: 'block',
      id: 'index',
      owner: 'writer-a',
      expectedTaskRevision: 1,
      generation: 1,
      reason: 'acknowledgement missing',
      evidence: ['receipt/index-content'],
    },
  });
  st = read();
  siblingWorker = spawn(process.execPath, ['-e',
    "let sequence=0;process.on('message',()=>process.send({pid:process.pid,sequence:++sequence}));"
  ], {cwd: project, env, stdio:['ignore','ignore','inherit','ipc']});
  const tick = async () => {
    const reply = once(siblingWorker, 'message');
    siblingWorker.send('continue');
    return (await reply)[0];
  };
  assert.deepEqual(await tick(), {pid:siblingWorker.pid, sequence:1});
  const sibling = st.tasks.find(t => t.id === 'labels'),
    siblingBinding = st.lifecycle.assignments.find(t => t.id === 'labels');
  const eventCount = st.events.length;
  const swap = request('execute', [
    { id: 'index', action: 'reassign', owner: 'writer-b', reason: 'resume after acknowledgement loss' },
  ]);
  const observation = {
    task: 'index',
    owner: 'writer-a',
    taskRevision: 2,
    harness: 'codex',
    pid: worker.pid,
    receipt: 'host/worker-exit',
    fenced: true,
    effectsComplete: true,
    effects: [{ id: 'index-published-01', outcome: 'unknown', receipt: 'host/destination' }],
  };
  policy.workers = [observation];
  json(policyPath, policy);
  check('active-writer', await call('roster-apply', swap));
  const exited = once(worker, 'exit');
  worker.kill();
  await exited;
  check('effect-unsettled', await call('roster-apply', swap));
  assert.equal(read().events.length, eventCount);
  observation.effects = [];
  json(policyPath, policy);
  assert.equal((await call('roster-apply', swap)).reasonCode, 'effect-uncertain');
  const effectBytes = readFileSync(sink);
  observation.effects = [
    {
      id: 'index-published-01',
      outcome: 'applied',
      receipt: 'host/destination',
      readbackFile: sink,
      readbackSha256: hash(effectBytes),
    },
  ];
  json(policyPath, policy);
  check('transfer', await call('roster-apply', swap));
  check('restart', await call('roster-apply', swap));
  assert.deepEqual(await tick(), {pid:siblingWorker.pid, sequence:2});
  check('reused-intent', await call('roster-apply', { ...swap, goal: 'changed' }));
  check('stale-revision', await call('roster-apply', { ...swap, intentId: 'another' }));
  await assert.rejects(
    call('task', {
      expectedRevision: read().revision,
      task: {
        action: 'complete',
        id: 'index',
        owner: 'writer-a',
        generation: 1,
        expectedTaskRevision: 3,
        evidence: ['late'],
      },
    }),
    e => {
      check('stale-publication', { decision: 'blocked', ...JSON.parse(e.stderr) });
      return true;
    }
  );
  st = read();
  assert.deepEqual(
    st.tasks.find(t => t.id === 'labels'),
    sibling
  );
  assert.deepEqual(
    st.lifecycle.assignments.find(t => t.id === 'labels'),
    siblingBinding
  );
  assert.deepEqual(st.tasks.find(t => t.id === 'index').evidence, transfer.invariants.indexEvidence);
  assert.equal(st.tasks.find(t => t.id === 'index').owner, transfer.invariants.indexOwner);
  assert.equal(
    st.lifecycle.assignments.find(t => t.id === 'index').budget.quota,
    transfer.invariants.indexRemainingQuota
  );
  assert.deepEqual(readFileSync(sink), effectBytes);
  console.log(
    'PASS writer transfer, uncertain effect readback, fenced stale result, durable replay and independent sibling'
  );

  const bytes = readFileSync(join(corpus, missing.upstreamPath));
  assert.equal(hash(bytes), missing.sha256);
  let fetches = 0;
  upstream = createServer((req, res) => {
    if (req.url !== '/pinned/SKILL.md' || req.method !== 'GET') {
      res.writeHead(404).end();
      return;
    }
    fetches++;
    res.end(bytes);
  });
  upstream.listen(0, '127.0.0.1');
  await once(upstream, 'listening');
  const source = 'http://127.0.0.1:' + upstream.address().port + '/pinned/SKILL.md';
  const pin = {
    id: missing.id,
    digest: missing.sha256,
    revision: 'fixture-v1',
    source,
    required: true,
    reviewRef: 'paired/receipt-label-v1',
  };
  const globalDir = join(home, '.agents/skills', pin.id);
  mkdirSync(globalDir, { recursive: true });
  writeFileSync(join(globalDir, 'SKILL.md'), bytes);
  const brief = policy.assignments[0].roles.find(r => r.id === 'writer-b').brief;
  brief.skills = [pin];
  policy.skills = [
    {
      ...pin,
      approved: true,
      roles: ['writer-b'],
      harnesses: ['codex'],
      license: 'CC0-1.0',
      provenanceRef: 'fixture-source',
      namedGap: 'receipt status vocabulary',
      inventoryRef: 'project inventory',
      formatRef: 'fixture format review',
      formatPassed: true,
      effectsApproved: true,
      effectsRef: 'inert instructions',
      dependenciesPinned: true,
      dependenciesRef: 'empty closure',
      files: [{ path: 'SKILL.md', url: source, sha256: pin.digest }],
      benefit: {
        route: 'fixture-local',
        harness: 'codex',
        digest: pin.digest,
        checkRef: 'receipt label expected pending',
        receipt: 'frozen paired receipt',
        passed: true,
        baselineCorrect: 0,
        assistedCorrect: 1,
        regressions: 0,
      },
    },
  ];
  policy.workers = [
    {
      task: 'index',
      owner: 'writer-b',
      taskRevision: 3,
      harness: 'codex',
      fenced: true,
      receipt: 'host/not-dispatched',
      effectsComplete: true,
      effects: [],
    },
  ];
  json(policyPath, policy);
  const ctx = {
    host,
    project,
    home,
    team,
    policyPath,
    call,
    json,
    env,
    baseline,
    defaults: baseline,
    cases,
    check,
    source,
    pin,
    bytes,
    review: policy.skills[0],
  };
  policy.candidates = [{ ...policy.skills[0], retrieveApproved: true }];
  json(policyPath, policy);
  const staged = await call('skill-stage', { project, id: pin.id });
  assert.equal(staged.activated, false);
  assert.ok(!existsSync(join(project, '.agents/skills', pin.id)));
  const paired = await pairedBenefit(join(staged.staging, 'SKILL.md'), ctx);
  policy.skills[0].benefit = paired;
  json(policyPath, policy);
  assert.equal(fetches, 1);
  fetches = 0;
  const addPin = request('execute', [
    { id: 'index', action: 'reassign', owner: 'writer-b', reason: 'supply the local receipt vocabulary' },
  ]);
  const plan = await call('skill-plan', { project, id: 'index', owner: 'writer-b' });
  assert.equal(plan.resolution[0].status, 'missing');
  const beforeFailedBatch = read();
  brief.skills.push({ ...pin, id: 'missing-review' });
  json(policyPath, policy);
  assert.equal((await call('roster-apply', addPin)).reasonCode, 'skill-denied');
  assert.deepEqual(read(), beforeFailedBatch);
  assert.equal(existsSync(join(project, '.agents/skills', pin.id)), false);
  brief.skills.pop();
  json(policyPath, policy);
  fetches = 0;
  // Observe an actual rename, then terminate only this sandbox CLI. Exercise
  // both sides of the durable state commit without a production crash switch.
  const crashObserver = join(host, 'observe-rename.mjs');
  writeFileSync(crashObserver, [
    "import fs from 'node:fs';",
    "import {syncBuiltinESMExports} from 'node:module';",
    "const rename = fs.renameSync;",
    "fs.renameSync = (from,to) => {rename(from,to); if (to === process.env.OBSERVED_DEST) process.kill(process.pid,'SIGKILL')};",
    "syncBuiltinESMExports();",
  ].join('\n'));
  const receipt = join(project, '.agent-team/provisioning/codex-' + pin.id + '.json');
  const projectSkill = join(project, '.agents/skills', pin.id);
  async function interruptInstall(destination) {
    const input = join(host,'interrupted-roster.json');
    json(input,addPin);
    const child = spawn(process.execPath, ['--import', crashObserver, cli, 'roster-apply','--input',input], {
      env:{...env, OBSERVED_DEST:destination}, cwd:project, stdio:['ignore','ignore','inherit']
    });
    const [, signal] = await once(child,'exit');
    assert.equal(signal,'SIGKILL');
    const held = JSON.parse(readFileSync(state+'.lock','utf8'));
    assert.equal(held.pid,child.pid);
    assert.throws(()=>process.kill(held.pid,0),{code:'ESRCH'});
    // Existing manual recovery procedure, restricted to our exited sandbox PID.
    rmSync(state+'.lock');
    assert.ok(existsSync(state+'.provisioning-pending'));
  }
  await interruptInstall(receipt);
  assert.deepEqual(read(),beforeFailedBatch);
  assert.ok(existsSync(projectSkill));
  const staleRetry = {...addPin, expectedRevision:0, intentId:randomUUID()};
  assert.equal((await call('roster-apply',staleRetry)).reasonCode,'revision-conflict');
  assert.ok(!existsSync(projectSkill) && !existsSync(receipt));
  assert.ok(!existsSync(state+'.provisioning-pending'));
  fetches = 0;
  await interruptInstall(state);
  assert.equal(read().revision,beforeFailedBatch.revision+1);
  assert.ok(existsSync(projectSkill));
  const change = await call('roster-apply', addPin);
  assert.equal(change.reasonCode,'intent-replayed',JSON.stringify(change));
  assert.ok(!existsSync(state+'.provisioning-pending'));
  assert.ok(!existsSync(join(project,'.agent-team/provisioning',pin.id+'.lock')));
  policy.routes[0].modelRevision = 'fixture-v2';
  json(policyPath, policy);
  const beforeRemap = read();
  const changedRoute = await call('roster-start', {
    expectedRevision: beforeRemap.revision,
    task: { id: 'index', owner: 'writer-b', generation: 3, expectedTaskRevision: 4 },
  });
  assert.equal(changedRoute.reasonCode, 'route-binding');
  assert.deepEqual(beforeRemap, read());
  policy.routes[0].modelRevision = 'fixture-v1';
  json(policyPath, policy);
  const dest = join(project, '.agents/skills', pin.id, 'SKILL.md');
  assert.deepEqual(readFileSync(dest), bytes);
  assert.equal(fetches, 1);
  assert.equal((await call('roster-apply', addPin)).reasonCode, 'intent-replayed');
  assert.equal(fetches, 1);
  st = read();
  assert.ok(
    st.events.some(
      e =>
        e.kind === 'roster.skills-observed' && e.detail.receipts[0].nativeDiscovery === 'skills/list:repo:enabled'
    )
  );
  await call('roster-start', {
    expectedRevision: st.revision,
    task: { id: 'index', owner: 'writer-b', generation: 3, expectedTaskRevision: 4 },
  });
  st = read();
  assert.equal(st.events.at(-1).kind, 'roster.admitted');
  assert.equal(fetches, 1);
  const installed = st.events.filter(e => e.kind === 'roster.skills-observed').map(e => e.detail.receipts[0]);
  check('global-only', { decision: 'ready', reasonCode: installed[0].reasonCode });
  check('live-required', { decision: 'ready', reasonCode: installed[0].reasonCode });
  check('duplicate-install', { decision: 'ready', reasonCode: installed.at(-1).reasonCode });
  assert.deepEqual(readFileSync(join(globalDir, 'SKILL.md')), bytes);
  assert.deepEqual(
    st.tasks.find(t => t.id === 'labels'),
    sibling
  );
  console.log(
    'PASS pinned loopback download, inert project installation, fresh Codex discovery, role admission and replay'
  );
  await qualifyCases(ctx);
  assert.deepEqual([...observed.keys()].sort(), cases.map(c => c.id).sort());
  const comparison = await compareTopologies(ctx);
  const report = {
    schemaVersion: 1,
    cliSha256: hash(readFileSync(cli)),
    decisions: Object.fromEntries(observed),
    pairedBenefit: paired,
    comparison,
  };
  if (process.env.STAGED_TEAM_REPORT) json(process.env.STAGED_TEAM_REPORT, report);
  console.log('PASS ' + observed.size + ' shared expectations, paired benefit and both bounded topologies');
} finally {
  if (worker && worker.exitCode === null && !worker.killed) worker.kill();
  if (siblingWorker && siblingWorker.exitCode === null && !siblingWorker.killed) siblingWorker.kill();
  if (upstream) await new Promise(resolve => upstream.close(resolve));
  rmSync(sandbox, { recursive: true, force: true });
}
