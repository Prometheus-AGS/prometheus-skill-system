#!/usr/bin/env node
// Check and record only. The caller owns continuation and must honor STOP before dispatch.
import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { parseArgs } from 'node:util';
import { goalContext, kbd } from './lib/kbd-goal-context.mjs';
import { eligibleRepair } from './lib/kbd-owner-decision.mjs';
import { goalDecision } from './lib/kbd-goal-decision.mjs';
import { isSafeId, readJson, sha256 } from './lib/kbd-worklist.mjs';

function options() {
  const single = ['project', 'goal', 'phase', 'stage', 'turn-id', 'review', 'job', 'wait-until', 'wait-decision', 'budget-exhausted'];
  const spec = Object.fromEntries(single.map(name => [name, {type: 'string'}]));
  spec.handoff = {type:'boolean', default:false};
  for (const name of ['survivor', 'gap']) spec[name] = {type: 'string', multiple: true, default: []};
  const {values: args} = parseArgs({options: spec});
  for (const name of ['goal', 'phase', 'job', 'turn-id', 'wait-decision']) {
    if (args[name] !== undefined && !isSafeId(args[name])) throw new Error('Invalid --' + name);
  }
  if (args['wait-until'] && (!args.job || !/^\d{4}-\d\d-\d\dT.*(Z|[+-]\d\d:\d\d)$/.test(args['wait-until']) || !Number.isFinite(Date.parse(args['wait-until'])))) {
    throw new Error('--wait-until needs a canonical --job and an owner-declared timestamp with timezone');
  }
  if (args['wait-decision'] && !args['wait-until']) throw new Error('--wait-decision requires a job and deadline');
  if (args.review && !['pass','fail'].includes(args.review)) throw new Error('--review must be pass or fail');
  if ((args.review || args.survivor.length || args.gap.length) && !args['turn-id']) throw new Error('A phase observation needs --turn-id');
  if (args.review === 'fail' && !args.gap.length) throw new Error('A failed review must identify its outstanding --gap');
  if (args['budget-exhausted'] && !['tokens','turns','time','tool-calls'].includes(args['budget-exhausted'])) throw new Error('Unknown exhausted budget');
  return args;
}

function project(directory) {
  let root = fs.realpathSync(directory || '.');
  while (!fs.existsSync(path.join(root, '.kbd-orchestrator'))) {
    const parent = path.dirname(root);
    if (parent === root) throw new Error('No KBD project above the working directory');
    root = parent;
  }
  return root;
}

function load(root, args) {
  let context = {root, phase: args.phase};
  const goalDir = args.goal && path.join(root, '.kbd-orchestrator', 'goals', args.goal);
  let goal = {};
  try {
    if (goalDir) goal = readJson(path.join(goalDir, 'goal.json'));
    const stage = goal.active_phase || args.stage || 'creation';
    context = goalContext(root, args.phase, {review: ['spec','ideation'].includes(stage)});
    if (args.stage && goal.active_phase && args.stage !== goal.active_phase) throw new Error('Requested stage differs from the active goal stage');
    context.stage = goal.active_phase || args.stage || 'creation';
    context.phaseGoal = goal.phases?.find(p => p.name === context.stage);
    if (goalDir && stage === 'creation' && fs.existsSync(path.join(goalDir, 'STATE.md'))) {
      const state = fs.readFileSync(path.join(goalDir, 'STATE.md'), 'utf8');
      const table = state.match(/^## Tasks\s*$([\s\S]*?)(?=^## |(?![\s\S]))/m)?.[1] ?? '';
      for (const line of table.split('\n')) {
        const cells = line.trim().split('|').map(cell => cell.trim());
        if (cells.length === 5 && isSafeId(cells[1]) && !['complete','promoted'].includes(cells[2])
            && /^\d+$/.test(cells[3]) && Number(cells[3]) >= 3) {
          context.elicitation = 'Approve a separately scoped child for ' + cells[1] + ' or leave the failed parent task unresolved.';
          break;
        }
      }
    }
    const elicitationDir = goalDir && path.join(goalDir, 'elicitations');
    if (elicitationDir && fs.existsSync(elicitationDir)) {
      for (const entry of fs.readdirSync(elicitationDir, {withFileTypes:true})) {
        if (!entry.isDirectory()) continue;
        const dir = path.join(elicitationDir, entry.name);
        const prompt = path.join(dir, 'request-prompt.txt');
        if (fs.existsSync(prompt) && !fs.existsSync(path.join(dir, 'result.json'))) {
          context.elicitation = fs.readFileSync(prompt, 'utf8').trim() || 'Resolve elicitation ' + entry.name;
          break;
        }
      }
    }
  } catch (error) {
    context.error = error.message;
  }
  return {...context, goal, stage: context.stage || 'creation'};
}

function historyDirectory(context, args) {
  const base = context.phaseDir ? path.join(context.phaseDir, 'evidence', 'goal-sessions')
    : path.join(context.root, '.kbd-orchestrator', 'goal-handoffs');
  const stream = sha256(JSON.stringify([context.status?.runId, context.phase, args.goal, context.stage]));
  return path.join(base, stream);
}

function history(dir) {
  fs.mkdirSync(dir, {recursive:true});
  const last = fs.readdirSync(dir).filter(name => /^\d{9}\.json$/.test(name)).sort().at(-1);
  return {seq: last ? Number(last.slice(0, 9)) : 0, prior: last && readJson(path.join(dir, last))};
}

function track(args, context, prior) {
  const tracking = structuredClone(prior?.tracking ?? {turns:[], deadlines:{}});
  // A terminal review round cannot manufacture more progress by being presented again.
  if (args['turn-id'] && ['ideation','spec'].includes(context.stage) && prior?.result !== 'STOP') {
    const id = args['turn-id'];
    const turn = {id, survivors:[...new Set(args.survivor)].sort(), gaps:[...new Set(args.gap)].sort(), review:args.review || null};
    const existing = tracking.turns.find(t => t.id === id);
    if (existing && JSON.stringify(existing) !== JSON.stringify(turn)) throw new Error('Conflicting observations for completed turn ' + id);
    if (!existing) tracking.turns.push(turn);
  }
  if (args.job && args['wait-until'] && Object.hasOwn(context.status?.activeGates ?? {}, args.job)) {
    // An adapter cannot renew a previously recorded deadline by polling.
    const deadline = new Date(args['wait-until']).toISOString();
    const previous = tracking.deadlines[args.job];
    if (!previous) tracking.deadlines[args.job] = deadline;
    else if (args['wait-decision'] && previous !== deadline) {
      const decision = context.status.decisions?.[args['wait-decision']];
      const summary = 'Extend wait for ' + args.job + ' from ' + previous + ' until ' + deadline;
      if (decision?.summary !== summary || Date.parse(deadline) <= Date.parse(previous)) {
        throw new Error('Extension requires a recorded owner decision matching the job and both deadlines');
      }
      tracking.deadlines[args.job] = deadline;
      (tracking.waitDecisions ??= []).push(decision.id);
    }
  }
  return tracking;
}

function publish(dir, file, record) {
  // A link claims this sequence only after the complete record is on disk. No stale lock on interruption.
  const temp = path.join(dir, '.' + randomUUID());
  fs.writeFileSync(temp, JSON.stringify(record, null, 2) + '\n', {flag:'wx', mode:0o600});
  try {
    fs.linkSync(temp, file);
    return true;
  } catch (error) {
    if (error.code === 'EEXIST') return false;
    throw error;
  } finally {
    fs.unlinkSync(temp);
  }
}

function evaluate(root, args) {
  for (let retry = 0; retry < 5; retry++) {
    const ctx = load(root, args);
    const dir = historyDirectory(ctx, args);
    const {seq, prior} = history(dir);
    let tracking = prior?.tracking ?? {turns:[], deadlines:{}};
    try {
      tracking = track(args, ctx, prior);
    } catch (error) {
      ctx.error = error.message;
    }
    const inventory = ctx.inventory;
    if (inventory) {
      const failures = new Map([...(prior?.firstRunFailures ?? []), ...inventory.firstRunFailures].map(f => [f.id, f]));
      inventory.firstRunFailures = [...failures.values()];
      inventory.firstRunFailureCount = failures.size;
    }
    // An independently granted repair follows a recorded handoff for this exact failure.
    // A checker observing B4 for the first time must hand back even if a grant already exists.
    if (ctx.stage === 'creation' && ctx.binding && prior?.contractDigest === ctx.binding.contractDigest) {
      const failure = prior.result === 'STOP' && ['FAIL','BLOCKED'].includes(prior.reason)
        ? prior.recordedAt : prior.repairHandoff;
      if (failure) {
        for (const row of inventory?.scenarios ?? []) {
          if (!['FAIL','BLOCKED'].includes(row.verdict)) continue;
          const proof = eligibleRepair(ctx, row.id, ctx.readiness);
          if (proof.event && Date.parse(proof.event.authorizedAt) > Date.parse(failure)) {
            ctx.repair = {item: row.id, handoff: failure};
            break;
          }
        }
      }
    }
    const result = goalDecision(ctx, {job:args.job, budgetExhausted:args['budget-exhausted']}, tracking);
    if (ctx.status) {
      try {
        if (kbd(root, ['status', '--json']).revision !== ctx.status.revision) continue;
      } catch (error) {
        ctx.error = error.message;
        Object.assign(result, goalDecision(ctx, {}, tracking));
        delete result.nextAction;
      }
    }
    const next = {schema:'kbd.goal-decision/v1', goal:args.goal ?? null, stage:ctx.stage, phase:ctx.phase ?? null,
      projectId:ctx.status?.projectId ?? null, runId:ctx.status?.runId ?? null, revision:ctx.status?.revision ?? null,
      contractDigest:ctx.binding?.contractDigest ?? null, readiness:ctx.readiness ?? null,
      scenarios:inventory?.scenarios ?? [], firstRunFailures:inventory?.firstRunFailures ?? [],
      firstRunFailureCount:inventory?.firstRunFailureCount ?? null, firstRunFailureCeiling:inventory?.firstRunFailureCeiling ?? null,
      tracking, ...result};
    // Retain a host exhaustion signal if a resume drops the transient flag.
    if (prior?.result === 'STOP' && prior.reason === 'BUDGET' && prior.budgetExhausted
        && prior.revision === next.revision && !args['budget-exhausted'] && next.result === 'CONTINUE') return {record:prior};
    if (args['budget-exhausted']) next.budgetExhausted = args['budget-exhausted'];
    if (ctx.repair && next.result === 'CONTINUE') next.repairHandoff = ctx.repair.handoff;
    const fingerprint = sha256(JSON.stringify(next));
    if (prior?.fingerprint === fingerprint) return {record:prior, comparisons:inventory?.comparisons};
    const file = path.join(dir, String(seq + 1).padStart(9, '0') + '.json');
    const record = {...next, fingerprint, recordedAt:new Date().toISOString(), record:path.relative(root, file)};
    if (publish(dir, file, record)) return {record, comparisons:inventory?.comparisons};
  }
  const dir = path.join(root, '.kbd-orchestrator', 'goal-handoffs');
  fs.mkdirSync(dir, {recursive: true});
  const file = path.join(dir, randomUUID() + '.json');
  const record = {schema:'kbd.goal-decision/v1', goal:args.goal ?? null, phase:args.phase ?? null,
    result:'STOP', reason:'BLOCKED', owner:'project owner', recordedAt:new Date().toISOString(),
    decision:'Reconcile concurrent canonical state changes before resuming this session.', record:path.relative(root, file)};
  publish(dir, file, record);
  return {record};
}

function printHandoff(record, comparisons) {
  for (const row of record.scenarios ?? []) {
    console.log(row.id + ' ' + row.verdict + ' (' + row.reason + ')');
    if (row.evidence?.length) console.log('Evidence: ' + row.evidence.join(', '));
    const comparison = comparisons?.get(row.id);
    if (comparison) {
      const observed = Object.hasOwn(comparison,'observed') ? JSON.stringify(comparison.observed) : 'unavailable in the signed capture';
      console.log(comparison.kind + ' ' + JSON.stringify(comparison.predicate.pointer) + ': adopted ' +
        JSON.stringify(comparison.predicate.equals) + ', observed ' + observed + ' (receipt ' + comparison.receipt + ').');
    } else if (row.reason === 'control-outcome-failed' || row.reason === 'user-outcome-failed') {
      console.log('The signed comparison details are unavailable for this handoff.');
    }
  }
  if (record.result === 'STOP') console.log('Decision for ' + record.owner + ': ' + record.decision);
  if (record.result === 'CONTINUE') console.log('Authorized action: ' + record.nextAction);
  if (record.result === 'PASS' && record.evidence) console.log('Goal evidence: ' + JSON.stringify(record.evidence));
  console.log('Recorded handoff: ' + record.record);
  if (record.readiness) console.log(JSON.stringify(record.readiness));
  if (record.result === 'STOP') console.log('Session ended. The next decision belongs to ' + record.owner + '.');
}

try {
  const args = options();
  const {record, comparisons} = evaluate(project(args.project), args);
  console.log(record.result + (record.reason ? ' ' + record.reason : ''));
  if (args.handoff) printHandoff(record, comparisons);
  else {
    console.log(JSON.stringify(record));
    if (record.readiness) console.log(JSON.stringify(record.readiness));
  }
} catch (error) {
  console.error('kbd-goal-check: ' + error.message);
  process.exitCode = 2;
}
