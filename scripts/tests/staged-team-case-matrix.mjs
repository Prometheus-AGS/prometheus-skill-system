import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdirSync, writeFileSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { join } from 'node:path';

const sha = bytes => createHash('sha256').update(bytes).digest('hex');
export async function qualifyCases(ctx) {
  const { cases, check, call, host, project, home, team, baseline, source, bytes, review, pin, json, policyPath } =
    ctx;
  const defaults = structuredClone(baseline);
  const empty = root => JSON.parse(readFileSync(root));
  async function setup(label, manifest = team) {
    const state = join(host, label + '-' + randomUUID() + '.json');
    const policy = structuredClone(defaults);
    json(policyPath, policy);
    await call('init', { team: manifest, state });
    const run = (cmd, input = {}) => call(cmd, { state, project, ...input });
    const apply = async (checkpoint, changes, extra = {}) => {
      const st = empty(state);
      json(policyPath, policy);
      return run('roster-apply', {
        checkpoint,
        changes,
        goal: team.outcome,
        intentId: randomUUID(),
        expectedRevision: st.revision,
        expectedRosterRevision: st.lifecycle?.revision ?? 0,
        ...extra,
      });
    };
    return { state, policy, run, apply };
  }
  const change = (id, owner, action = 'add') => ({ id, owner, action, reason: 'bounded qualification case' });
  function discovery(p, i) {
    p.findingsPath = 'findings/' + p.id + '.md';
    for (const r of p.roles) {
      r.checkpoints.push('discovery');
      r.discoveryReadOnly = true;
      r.independentlyUseful = i > 0;
      r.brief.writeBoundaries = [p.findingsPath];
      r.brief.allowedEffects = ['own-findings'];
      r.brief.allowedTools = ['read'];
      r.brief.question = 'Inspect ' + p.id;
      r.brief.outputs = [p.findingsPath];
    }
  }
  // Exercise reservations and transitions through the same operator CLI that dispatches workers.
  for (const terminal of [false, true]) {
    const { state, policy, run, apply } = await setup('previous-admission');
    await apply('plan', [change('index', 'writer-a'), change('labels', 'writer-b')]);
    const task = () => {
      const current = empty(state);
      const a = current.lifecycle.assignments.find(a => a.id === 'index');
      return { id: 'index', owner: a.owner, generation: a.generation,
        expectedTaskRevision: current.tasks.find(t => t.id === a.id).revision };
    };
    const start = () => run('roster-start', { expectedRevision: empty(state).revision, task: task() });
    await start();
    await run('roster-effect', { expectedRevision: empty(state).revision, ...task(), taskId: 'index',
      effect: 'local-output', effectId: 'original-write' });
    await run('task', { expectedRevision: empty(state).revision, task: { ...task(),
      action: terminal ? 'complete' : 'block', reason: 'lost receipt', evidence: ['receipt/observed'] } });
    const old = empty(state);
    const attempt = () => terminal ? apply('execute', [change('index', 'writer-a', 'remove')]) : start();
    assert.equal((await attempt()).reasonCode, 'worker-active');
    const observation = { task: 'index', owner: 'writer-a', taskRevision: task().expectedTaskRevision,
      harness: 'codex', effectsComplete: true, fenced: true, receipt: 'host/revoked', effects: [] };
    policy.workers = [observation];
    json(policyPath, policy);
    assert.equal((await attempt()).reasonCode, 'effect-uncertain');
    assert.deepEqual(empty(state), old);
    observation.effects.push({ id: 'original-write', outcome: 'applied', receipt: 'verified/receipt' });
    json(policyPath, policy);
    await attempt();
    const after = empty(state);
    if (terminal) {
      assert.deepEqual(after.tasks.find(t => t.id === 'index'), old.tasks.find(t => t.id === 'index'));
      assert(!after.lifecycle.assignments.some(a => a.id === 'index'));
    } else {
      assert.equal(task().generation, 2);
      assert.equal(after.tasks.find(t => t.id === 'index').status, 'running');
      await assert.rejects(run('task', { expectedRevision: after.revision, task: {
        ...task(), generation: 1, action: 'complete', evidence: ['late'], remaining: [] } }), /stale-result/);
    }
  }
  {
    const { state, policy, apply } = await setup('checkpoint-amendment');
    const edits = [change('index', 'writer-a')];
    await apply('plan', edits);
    const prior = empty(state);
    policy.assignments[0].roles[0].brief.allowedTools.push('new-tool');
    const wider = change('index', 'writer-a', 'reassign');
    assert.equal((await apply('plan', [wider])).reasonCode, 'amendment-required');
    policy.approvedAmendments = ['unrelated-approval'];
    assert.equal((await apply('execute', [{ ...wider, supersedes: 'unrelated-approval' }])).reasonCode,
      'amendment-required');
    assert.deepEqual(empty(state), prior);
    policy.assignments[0].roles[0].brief.allowedTools.pop();
    await apply('execute', [change('index', 'writer-a', 'keep')]);
    assert.equal((await apply('plan', [change('index', 'writer-a', 'keep')])).reasonCode, 'revision-conflict');
  }
  {
    const { state, policy, run, apply } = await setup('spent-budget');
    await apply('plan', [change('index', 'writer-a')]);
    policy.usage = [{ id: 'quota-used', taskId: 'index', generation: 1, routeRef: 'fixture-local',
      used: {quota: 2, seconds: 0, costMicros: 0, retries: 0} }];
    json(policyPath, policy);
    await run('roster-account', {receiptId: 'quota-used', expectedRevision: empty(state).revision});
    policy.assignments[0].roles[0].brief.budget.quota = 5;
    policy.workers = [{task: 'index', owner: 'writer-a', taskRevision: 0, harness: 'codex',
      fenced: true, effectsComplete: true, receipt: 'host/no-active-worker', effects: []}];
    assert.equal((await apply('execute', [change('index', 'writer-a', 'reassign')])).reasonCode, 'transfer-applied');
    assert.equal(empty(state).lifecycle.assignments[0].budget.quota, 3);
  }
  {
    const manifest = structuredClone(team);
    manifest.roles.find(r=>r.id==='writer-c').owns = ['./out/report-*.json'];
    const {state,policy,run,apply}=await setup('legacy-paths',manifest);
    await run('task',{expectedRevision:0,task:{action:'add',id:'legacy-report',title:'publish report',owner:'writer-c'}});
    await run('task',{expectedRevision:1,task:{action:'start',id:'legacy-report',owner:'writer-c',expectedTaskRevision:0}});
    policy.assignments[0].roles[0].brief.writeBoundaries=['out/report-2026.json'];
    const prior=empty(state);
    assert.equal((await apply('plan',[change('index','writer-a')])).reasonCode,'writer-conflict');
    assert.deepEqual(empty(state),prior);
    policy.assignments[0].roles[0].brief.writeBoundaries=['other/report.json'];
    assert.equal((await apply('plan',[change('index','writer-a')])).reasonCode,'plan-reconciled');
  }
  {
    const { state, policy, run, apply } = await setup('legacy-task-model');
    await run('task', { expectedRevision: 0, task: { action: 'add', id: 'index', title: 'bounded legacy task',
      owner: 'writer-a', modelPolicy: { model: 'required-model' } } });
    const result = await run('models-select', { assignmentId: 'index', roleId: 'writer-a' });
    assert.equal(result.selected, null);
    const prior = empty(state);
    assert.equal((await apply('plan', [change('index', 'writer-a')])).reasonCode, 'route-capability');
    assert.deepEqual(empty(state), prior);
    policy.routes[0].alias = 'required-model';
    policy.assignments[0].roles[0].brief.requirements.localOnly = false;
    policy.routes[0].local = false;
    assert.equal((await apply('plan', [change('index', 'writer-a')])).reasonCode, 'route-policy');
    policy.routes[0].local = true;
    policy.routeAdmissions = {schemaVersion: 'factory-capability-route-admission/v1', sliceId: 'index',
      admissions: [{role: 'writer-a', routeId: 'fixture-local', status: 'blocked', reasonCode: 'blocked-data-policy'}]};
    assert.equal((await apply('plan', [change('index', 'writer-a')])).reasonCode, 'route-policy');
    policy.routeAdmissions.admissions[0].status = 'ready';
    assert.equal((await apply('plan', [change('index', 'writer-a')])).reasonCode, 'plan-reconciled');
  }
  {
    const { state, policy, run, apply } = await setup('redistribution');
    const template = policy.assignments[0];
    policy.assignments = ['bundle', 'left', 'right', 'combined'].map(id => {
      const permit = structuredClone(template);
      permit.id = id;
      for (const role of permit.roles) {
        role.brief.id = id;
        role.brief.writeBoundaries = id === 'left' || id === 'right' ? ['out/' + id] : ['out/left', 'out/right'];
      }
      return permit;
    });
    await apply('plan', [change('bundle', 'writer-a')]);
    await run('roster-start', { expectedRevision: empty(state).revision, task: { id: 'bundle', owner: 'writer-a', generation: 1, expectedTaskRevision: 0 } });
    policy.usage = [{id: 'bundle-first', taskId: 'bundle', generation: 1, routeRef: 'fixture-local', used: {seconds: 2, costMicros: 0, quota: 1, retries: 0}}];
    json(policyPath, policy);
    await run('roster-account', {expectedRevision: empty(state).revision, receiptId: 'bundle-first'});
    await run('task', {expectedRevision: empty(state).revision, task: {id:'bundle', owner:'writer-a', expectedTaskRevision:1, generation:1,
      action:'block', reason:'pending input', remaining:['check left'], evidence:['checked/header']}});
    const retired = empty(state).tasks.find(t => t.id === 'bundle');
    const observed = task => ({ task: task.id, owner: task.owner, taskRevision: task.revision, harness: task.harness,
      fenced:true, effectsComplete:true, receipt:'fixture/quiesced/' + task.id, effects:[] });
    policy.workers = [observed(retired)];
    const budget = empty(state).lifecycle.assignments[0].budget;
    const retire = (id, action) => ({id, action, retire:true, reason:'move unfinished work'});
    const split = [retire('bundle','split'), change('left','writer-a','split'), change('right','writer-b','split')];
    const left = { id:'left', evidence:['checked/header'], remaining:['check left'], budget:{...budget, seconds:14, quota:4, retries:0} };
    const right = { id:'right', evidence:[], remaining:['pending input'], budget:{...budget, seconds:14, quota:4, retries:1} };
    const allocations = { redistributions:[{from:['bundle'], to:[left, right]}] };
    right.budget.quota++;
    const prior = empty(state);
    assert.equal((await apply('execute', split, allocations)).reasonCode, 'amendment-required');
    assert.deepEqual(empty(state), prior);
    right.budget.quota--;
    assert.equal((await apply('execute', split, allocations)).reasonCode, 'transfer-applied');
    assert.equal((await apply('execute',[change('left','writer-a','keep')])).reasonCode,'transfer-applied');
    const after = empty(state);
    const leftPacket = await run('roster-context',{id:'left'});
    assert.deepEqual(leftPacket.evidence, left.evidence);
    assert.deepEqual(leftPacket.remainingBudget, left.budget);
    policy.workers = after.tasks.filter(t=>t.id === 'left' || t.id === 'right').map(observed);
    const merge = [retire('left','merge'), retire('right','merge'), change('combined','writer-c','merge')];
    const combined = { id:'combined', evidence:left.evidence, remaining:[...left.remaining,...right.remaining], budget };
    assert.equal((await apply('execute', merge, {redistributions:[{from:['left','right'],to:[combined]}]})).reasonCode,'transfer-applied');
    const packet = await run('roster-context',{id:'combined'});
    assert.deepEqual(packet.remainingBudget,budget);
    assert.deepEqual(packet.remaining,combined.remaining);
    assert.deepEqual(packet.evidence,left.evidence);
    assert.deepEqual(empty(state).events.find(e=>e.kind==='roster.usage'),prior.events.find(e=>e.kind==='roster.usage'));
  }
  for (const c of cases.filter(c => c.checkpoint === 'discovery')) {
    const { state, policy, run } = await setup(c.id);
    policy.assignments = policy.assignments.slice(0, 1 + (c.input.independentQuestions ?? 0));
    policy.assignments.forEach(discovery);
    json(policyPath, policy);
    const origin = c.input.storyStatus
      ? { storyId: 'fixture-story', revision: 'r1', status: c.input.storyStatus, stale: c.input.stale ?? false }
      : null;
    const draft = await run('guide', {
      checkpoint: 'discovery',
      leadAssignment: 'index',
      goal: team.outcome,
      origin,
    });
    assert.equal(draft.changes.length, policy.assignments.length);
    const result = await run('roster-apply', {
      ...draft,
      intentId: c.id,
      findings: ['findings/index.md'],
      assumptions: ['The input uses fixture labels.'],
      openQuestions: ['Which labels remain unknown?'],
    });
    check(c.id, result);
    const recovered = await run('roster-context', { id: 'index' });
    assert.deepEqual(recovered.findings, ['findings/index.md']);
    assert.deepEqual(recovered.origin, origin);
    assert.deepEqual(recovered.assumptions, ['The input uses fixture labels.']);
    assert.deepEqual(recovered.openQuestions, ['Which labels remain unknown?']);
    const st = empty(state);
    assert.ok(st.lifecycle.assignments.every(a => a.allowedEffects.every(e => e === 'own-findings')));
    assert.equal(st.lifecycle.openQuestions.length, 1);
    policy.assignments[0].roles[0].brief.allowedEffects = ['implementation'];
    json(policyPath, policy);
    const denied = await run('roster-start', {
      expectedRevision: st.revision,
      task: { id: 'index', owner: 'writer-a', generation: 1, expectedTaskRevision: 0 },
    });
    assert.equal(denied.reasonCode, 'amendment-required');
    assert.equal(empty(state).tasks[0].status, 'pending');
  }
  {
    const c = cases.find(c => c.id === 'plan-diff');
    const { state, policy, run, apply } = await setup(c.id);
    const template = policy.assignments[0];
    policy.assignments = ['lead', 'research', 'architecture', 'verifier'].map((id, i) => {
      const p = structuredClone(template);
      p.id = id;
      for (const r of p.roles) {
        r.brief.id = id;
        r.brief.writeBoundaries = ['findings/' + id + '.md'];
      }
      discovery(p, i);
      return p;
    });
    const prior = c.input.prior.map((id, i) => change(id, team.roles[i].id));
    await apply('discovery', prior);
    policy.workers = prior.map(a => ({
      task: a.id,
      owner: a.owner,
      taskRevision: 0,
      harness: 'codex',
      fenced: true,
      effectsComplete: true,
      receipt: 'fixture/no-native-dispatch',
      effects: [],
    }));
    json(policyPath, policy);
    const desired = c.input.next.map(id => ({
      id,
      owner: id === 'lead' ? 'writer-a' : 'writer-b',
      reason: 'accepted findings and slice',
    }));
    const diff = await run('roster-diff', {
      desired,
      retired: [{ id: 'research', reason: 'question answered' }],
      sources: ['assessment@r1', 'spec@r2'],
    });
    assert.deepEqual(diff.changes.map(a => a.action).sort(), [...c.input.actions].sort());
    const result = await run('roster-apply', { ...diff, intentId: c.id });
    check(c.id, result);
    assert.equal(empty(state).tasks.find(t => t.id === 'research').status, 'cancelled');
    const handoff = await run('roster-context', { id: 'architecture' });
    assert.deepEqual(handoff.sources, ['assessment@r1', 'spec@r2']);
    assert.equal(handoff.owner, 'writer-b');
  }
  {
    const { policy, apply } = await setup('overlap');
    const c = cases.find(c => c.id === 'overlap');
    policy.assignments[0].roles[0].brief.writeBoundaries = [c.input.writer];
    policy.assignments[1].roles[1].brief.writeBoundaries = [c.input.newBoundary];
    check(c.id, await apply('execute', [change('index', 'writer-a'), change('labels', 'writer-b')]));
  }
  {
    const { policy, apply, state, run } = await setup('ceiling');
    const c = cases.find(c => c.id === 'higher-ceiling');
    const p = policy.assignments[0];
    p.ceiling.quota = c.input.previousQuota;
    p.roles[0].brief.budget.quota = c.input.previousQuota;
    await apply('plan', [change('index', 'writer-a')]);
    const prior = empty(state);
    p.roles[0].brief.budget.quota = c.input.newQuota;
    check(c.id, await apply('execute', [change('index', 'writer-a', 'reassign')]));
    assert.deepEqual(empty(state), prior);
    const signal = cases.find(c => c.id === 'resume-blocker');
    const report = await run('roster-assess', {
      signals: [{ task: 'index', trigger: signal.input.blocker, evidence: ['receipt/duplicate'] }],
    });
    check(signal.id, report.decision);
    assert.ok(report.suggestions[0].actions.includes('merge'));
    assert.deepEqual(empty(state), prior);
  }
  for (const c of cases.filter(c => c.checkpoint === 'plan' && c.id !== 'plan-diff')) {
    const { policy, run } = await setup(c.id);
    const route = policy.routes[0],
      brief = policy.assignments[0].roles[0].brief;
    const v = c.input;
    if (v.alias) {
      route.alias = v.alias;
      route.metadata = [
        { source: 'models.dev fixture', observedAt: '2026-12-01T00:00:00Z', contextWindow: v.registryContext },
      ];
      route.deploymentContext = v.deploymentContext;
      brief.budget.contextTokens = v.requiredContext;
    }
    if (v.entitled !== undefined) route.entitled = v.entitled;
    if (v.publicRank) {
      route.publicRank = v.publicRank;
      route.local = v.local;
      brief.requirements.localOnly = v.localOnly;
    }
    if (v.requiresOverride) {
      brief.requirements.override = true;
      route.override = v.supportsOverride;
    }
    if (v.requiredQuota) {
      brief.budget.quota = v.quota;
      route.worstCaseQuota = v.requiredQuota;
    }
    if (v.requiredTool) {
      brief.requirements.capabilities = [v.requiredTool];
      route.capabilities = v.tools;
    }
    if (v.requiresIndependence) {
      brief.requirements.independentOf = 'writer-context';
      route.contextId = 'writer-context';
    }
    json(policyPath, policy);
    const result = await run('models-select', { assignmentId: 'index', roleId: 'writer-a' });
    assert.equal(result.selected, null);
    check(c.id, { decision: 'blocked', reasonCode: result.rejected[0].reasonCode });
  }
  const actualDir = join(project, '.agents', 'skills', pin.id),
    cache = join(host, 'cache');
  mkdirSync(cache, { recursive: true });
  for (const c of cases.filter(
    c =>
      c.expected.reasonCode.startsWith('skill-') &&
      !['global-only', 'live-required', 'duplicate-install'].includes(c.id)
  )) {
    rmSync(actualDir, { recursive: true, force: true });
    rmSync(join(project, '.agent-team', 'provisioning'), { recursive: true, force: true });
    const { state, policy, apply, run } = await setup(c.id);
    const v = c.input;
    const skill = structuredClone(pin),
      approved = structuredClone(review);
    const brief = policy.assignments[0].roles[0].brief;
    approved.roles = ['writer-a'];
    brief.skills = [skill];
    if (v.project === 'match' || v.project === 'other') {
      mkdirSync(actualDir, { recursive: true });
      writeFileSync(join(actualDir, 'SKILL.md'), v.project === 'match' ? bytes : 'user-owned local skill');
    }
    if (v.offline || v.nameMatches === false || v.digestMatches === false) {
      policy.offline = true;
      policy.cacheDirectory = cache;
      const data =
        v.nameMatches === false
          ? Buffer.from(bytes.toString().replace('name: receipt-label', 'name: another-skill'))
          : bytes;
      if (v.nameMatches === false) {
        skill.digest = sha(data);
        approved.digest = skill.digest;
        approved.files[0].sha256 = skill.digest;
        approved.benefit.digest = skill.digest;
      }
      const path = join(cache, skill.digest);
      rmSync(path, { force: true });
      if (v.cache !== 'missing')
        writeFileSync(path, v.digestMatches === false ? 'changed upstream content' : data);
    }
    if (v.approved === false) approved.approved = false;
    if (v.licenseReviewed === false) approved.license = null;
    if (v.effects) {
      approved.files[0].effects = v.effects;
    }
    if (v.dependencyPinned === false)
      approved.files[0].dependencies = [{ source: 'fixture-transitive', sha256: null, closureReviewed: false }];
    if (v.overheadIncreased) {
      approved.benefit.baselineCorrect = v.baselineCorrect;
      approved.benefit.assistedCorrect = v.assistedCorrect;
    }
    if (v.supportsProjectSkills === false) {
      brief.harness = 'kimi';
      policy.routes[0].harness = 'kimi';
      approved.harnesses = ['kimi'];
      approved.benefit.harness = 'kimi';
      approved.benefit.deployment.harness = 'kimi';
    }
    if (v.required === false) {
      skill.required = false;
      policy.optionalWithoutSkill = [skill.id];
    }
    const configPath = join(home, '.codex', 'config.toml'),
      original = readFileSync(configPath, 'utf8');
    if (v.visible === false)
      writeFileSync(
        configPath,
        original +
          '\n[[skills.config]]\npath = ' +
          JSON.stringify(join(actualDir, 'SKILL.md')) +
          '\nenabled = false\n'
      );
    policy.skills = [approved];
    json(policyPath, policy);
    const before = empty(state);
    const result = await apply('execute', [change('index', 'writer-a')]);
    writeFileSync(configPath, original);
    if (result.decision === 'blocked') {
      check(c.id, result);
      assert.deepEqual(empty(state), before);
      if (v.project === 'other')
        assert.equal(readFileSync(join(actualDir, 'SKILL.md'), 'utf8'), 'user-owned local skill');
      if (!v.project) assert.equal(existsSync(actualDir), false);
    } else {
      const packet = await run('roster-context', { id: 'index' });
      const receipt = packet.skillReceipts.at(-1);
      check(c.id, { decision: 'ready', reasonCode: receipt.reasonCode });
    }
  }
}
