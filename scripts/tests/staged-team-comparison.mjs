import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { readFileSync, mkdirSync } from 'node:fs';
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
      {
        id: 'one',
        events: [
          { sequence: 1, status: 'awaiting-proof', confirmed: true },
          { sequence: 2, status: 'complete', confirmed: false },
        ],
      },
      {
        id: 'two',
        events: [
          { sequence: 3, status: 'complete', confirmed: true },
          { sequence: 2, status: 'awaiting-proof', confirmed: true },
        ],
      },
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
    const quotaCeiling = 6;
    const workIds = [], handoffs = [];
    async function invoke(action, request) {
      assert.ok(quota < quotaCeiling, 'Comparison exhausted its common invocation quota');
      quota++;
      const { output } = await runFixture(action, request, ctx);
      workIds.push(...output.workIds);
      handoffs.push(...(output.handoffs ?? []));
      return output;
    }
    async function begin(id) {
      const st = read(),
        task = st.tasks.find(t => t.id === id);
      await call('roster-start', {
        state,
        expectedRevision: st.revision,
        task: { id, owner: roleFor(id), generation: 1, expectedTaskRevision: task.revision },
      });
    }
    async function complete(id, path, sha256) {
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
          evidence: [path, 'sha256:' + sha256],
        },
      });
    }
    async function publishedPacket(id, path) {
      const packet = await call('roster-context', { state, id });
      assert.equal(packet.owner, roleFor(id));
      assert.ok(packet.evidence.includes(path), 'Published file missing from producer evidence');
      const hashRef = packet.evidence.find(value => /^sha256:[0-9a-f]{64}$/.test(value));
      assert.ok(hashRef, 'Producer did not publish an exact digest');
      return { producer: id, taskRevision: packet.taskRevision, path, sha256: hashRef.slice(7) };
    }
    let builderRequest = { sources: inputs, destination: actual };
    if (specialists) {
      const ids = ['research-a', 'research-b'];
      for (const id of ids) await begin(id);
      const findings = ids.map(id => join(dir, id + '.json'));
      const discovery = await Promise.all(
        ids.map((id, i) => invoke('discovery', { source: inputs[i], destination: findings[i] }))
      );
      for (const [i, id] of ids.entries()) await complete(id, findings[i], discovery[i].published);
      const packets = await Promise.all(ids.map((id, i) => publishedPacket(id, findings[i])));
      builderRequest = { packets, destination: actual };
    }
    await begin('builder');
    const build = await invoke('build', builderRequest);
    assert.ok(build.published, 'Builder rejected an input handoff');
    await complete('builder', actual, build.published);
    const packet = await publishedPacket('builder', actual);
    await begin('verification');
    const verified = join(dir, 'verification.json');
    const verification = await invoke('verify', { expected, packet, destination: verified });
    assert.equal(verification.correct, true);
    const verificationSha256 = createHash('sha256').update(readFileSync(verified)).digest('hex');
    await complete('verification', verified, verificationSha256);
    const terminal = read();
    assert.ok(terminal.tasks.every(t => t.status === 'complete'));
    assert.equal(handoffs.length, specialists ? 3 : 1);
    assert.ok(handoffs.every(handoff => handoff.accepted));
    reports.push({
      mode,
      correct: verification.correct,
      acceptedCases: verification.count,
      elapsedMs: Math.round(performance.now() - start),
      quota,
      quotaUnit: 'offline fixture worker invocation',
      budgetCeiling: quotaCeiling,
      costMicros: 0,
      humanInterventions: 0,
      duplicateWork: workIds.length - new Set(workIds).size,
      completedWork: workIds.sort(),
      handoffAttempts: handoffs.length,
      handoffFailures: handoffs.filter(handoff => !handoff.accepted).length,
      handoffs,
      verification: { owner: roleFor('verification'), expectedSha256: verification.expectedSha256, receiptSha256: verificationSha256 },
      outputSha256: createHash('sha256').update(readFileSync(actual)).digest('hex'),
    });
  }
  assert.equal(reports[0].outputSha256, reports[1].outputSha256);
  return {
    runs: reports,
    decision: 'retain-single-builder-default',
    limits:
      'Two frozen receipt histories and one deterministic run per topology. A handoff measures a consumer checking a producer’s admitted output against its published digest. Duplicate work counts repeated receipt-inspection, normalization or verification steps. The verifier runs independently with predeclared expected rows. Elapsed time includes CLI setup and scheduling. Human preference, token usage and model quality were not measured.',
  };
}
