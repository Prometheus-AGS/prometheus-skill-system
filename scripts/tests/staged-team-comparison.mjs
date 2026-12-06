import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { randomUUID, createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const exec = promisify(execFile);
const worker = fileURLToPath(new URL('./staged-team-qualification-worker.mjs', import.meta.url));
export async function runFixture(mode, input, ctx) {
  const file = join(ctx.host, randomUUID() + '.json');
  ctx.json(file, input);
  const start = performance.now();
  const { stdout } = await exec(process.execPath, [worker, mode, file], { cwd: ctx.project, env: ctx.env });
  return {
    output: JSON.parse(stdout),
    elapsedMs: Math.round(performance.now() - start),
    quota: 1,
    contextBytes: Buffer.byteLength(JSON.stringify(input)) + (input.skill ? readFileSync(input.skill).length : 0),
  };
}
export async function pairedBenefit(skill, ctx) {
  const expected = { id: 'r1', status: 'pending' };
  const input = { id: 'r1', status: 'awaiting-proof' };
  const baseline = await runFixture('skill-pair', input, ctx);
  const assisted = await runFixture('skill-pair', { ...input, skill }, ctx);
  assert.notDeepEqual(baseline.output, expected);
  assert.deepEqual(assisted.output, expected);
  return {
    route: 'fixture-local',
    deployment: {
      routeId: 'fixture-local',
      alias: 'fixture-local',
      provider: null,
      model: 'fixture-local',
      revision: 'fixture-v1',
      accountClass: null,
      harness: 'codex',
    },
    harness: 'codex',
    digest: createHash('sha256').update(readFileSync(skill)).digest('hex'),
    checkRef: 'receipt-label/r1/pending',
    receipt: 'paired/receipt-label-v1',
    passed: true,
    baselineCorrect: Number(JSON.stringify(baseline.output) === JSON.stringify(expected)),
    assistedCorrect: 1,
    regressions: 0,
    baseline,
    assisted,
    operatorInterventions: 0,
    limitations:
      'Deterministic local adapter reads one mapping; no model inference or general skill uplift is measured.',
  };
}
export async function compareTopologies(ctx) {
  const { host, project, policyPath, defaults, call, team, json } = ctx;
  const reports = [];
  for (const specialists of [false, true]) {
    const mode = specialists ? 'bounded-specialists' : 'single-builder';
    const dir = join(project, mode);
    mkdirSync(dir, { recursive: true });
    const inputs = [
      { id: 'one', status: 'awaiting-proof' },
      { id: 'two', status: 'complete' },
    ].map((r, i) => {
      const p = join(dir, 'input-' + i + '.json');
      json(p, r);
      return p;
    });
    const expected = join(dir, 'expected.json'),
      actual = join(dir, 'actual.json');
    json(expected, [
      { id: 'one', status: 'pending' },
      { id: 'two', status: 'complete' },
    ]);
    const state = join(host, mode + '.json');
    const read = () => JSON.parse(readFileSync(state));
    const policy = structuredClone(defaults);
    policy.assignments = [];
    const slices = [...(specialists ? ['research-a', 'research-b'] : []), 'builder', 'verification'];
    const roleFor = id =>
      id === 'research-a'
        ? 'research-a'
        : id === 'research-b'
          ? 'research-b'
          : id === 'verification'
            ? 'writer-c'
            : 'writer-a';
    const roster = {
      ...team,
      roles: [...team.roles, ...['research-a', 'research-b'].map(id => ({ ...team.roles[0], id }))],
    };
    for (const id of slices) {
      const role = roleFor(id),
        p = structuredClone(defaults.assignments[0]);
      p.id = id;
      const entry = structuredClone(p.roles[0]);
      entry.id = role;
      entry.brief.id = id;
      entry.brief.owner = role;
      entry.brief.writeBoundaries = [mode + '/' + (id === 'builder' ? 'actual.json' : id + '.json')];
      entry.brief.dependsOn =
        id === 'builder' && specialists ? ['research-a', 'research-b'] : id === 'verification' ? ['builder'] : [];
      p.roles = [entry];
      policy.assignments.push(p);
    }
    json(policyPath, policy);
    await call('init', { team: roster, state });
    const start = performance.now();
    const changes = slices.map(id => ({
      id,
      owner: roleFor(id),
      action: 'add',
      reason: 'frozen receipt-normalization capability',
    }));
    const decision = await call('roster-apply', {
      state,
      project,
      expectedRevision: 0,
      expectedRosterRevision: 0,
      intentId: mode,
      changes,
      checkpoint: 'plan',
      goal: team.outcome,
    });
    assert.equal(decision.reasonCode, 'plan-reconciled');
    let quota = 0;
    async function begin(id) {
      const st = read(),
        task = st.tasks.find(t => t.id === id);
      await call('roster-start', {
        state,
        expectedRevision: st.revision,
        task: { id, owner: roleFor(id), generation: 1, expectedTaskRevision: task.revision },
      });
    }
    async function complete(id, evidence) {
      const st = read(),
        t = st.tasks.find(t => t.id === id);
      await call('task', {
        state,
        expectedRevision: st.revision,
        task: {
          id,
          owner: roleFor(id),
          generation: 1,
          expectedTaskRevision: t.revision,
          action: 'complete',
          evidence: [evidence],
        },
      });
    }
    let builderInputs = inputs;
    if (specialists) {
      const ids = ['research-a', 'research-b'];
      for (const id of ids) await begin(id);
      builderInputs = ids.map(id => join(dir, id + '.json'));
      const discovery = await Promise.all(
        ids.map((id, i) => runFixture('discovery', { source: inputs[i], destination: builderInputs[i] }, ctx))
      );
      for (const [i, id] of ids.entries()) {
        quota += discovery[i].quota;
        await complete(id, builderInputs[i]);
      }
    }
    await begin('builder');
    quota += (await runFixture('build', { inputs: builderInputs, destination: actual }, ctx)).quota;
    await complete('builder', actual);
    await begin('verification');
    const verification = await runFixture('verify', { expected, actual }, ctx);
    quota += verification.quota;
    assert.equal(verification.output.correct, true);
    const verified = join(dir, 'verification.json');
    json(verified, verification.output);
    await complete('verification', verified);
    const terminal = read();
    assert.ok(terminal.tasks.every(t => t.status === 'complete'));
    const admissions = terminal.events.filter(e => e.kind === 'roster.admitted');
    reports.push({
      mode,
      correct: verification.output.correct,
      acceptedCases: verification.output.count,
      elapsedMs: Math.round(performance.now() - start),
      quota,
      quotaUnit: 'offline fixture worker invocation',
      budgetCeiling: 6,
      costMicros: 0,
      humanInterventions: 0,
      duplicateWork: admissions.length - new Set(admissions.map(e => e.detail.taskId)).size,
      handoffFailures: terminal.tasks.filter(t => t.status === 'blocked').length,
      outputSha256: createHash('sha256').update(readFileSync(actual)).digest('hex'),
    });
    assert.ok(quota <= 6);
  }
  assert.equal(reports[0].outputSha256, reports[1].outputSha256);
  return {
    runs: reports,
    decision: 'retain-single-builder-default',
    limits:
      'Local deterministic fixture, two receipt cases and one run per topology. Elapsed time includes CLI setup and scheduling. Human preference, token usage and model quality were not measured.',
  };
}
