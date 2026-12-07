import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { ownerDecision, readApproval, verifyApproval, withDecisionLock } from '../shared/scripts/lib/kbd-owner-decision.mjs';
import { isSafeId, readJson, sha256, stableJson, writeAtomic } from '../shared/scripts/lib/kbd-worklist.mjs';

const [goal, task, ...args] = process.argv.slice(2);
const opt = name => args.includes(name) ? args[args.indexOf(name) + 1] : undefined;
const utf8 = { encoding: 'utf8' };

function promote(locked = false) {
  if (!isSafeId(goal) || !isSafeId(task)) throw new Error('a safe goal slug and task ID are required');
  let root = fs.realpathSync(opt('--project') ?? process.cwd());
  while (!fs.existsSync(path.join(root, '.kbd-orchestrator'))) {
    if (path.dirname(root) === root) throw new Error('no KBD project found');
    root = path.dirname(root);
  }
  const base = path.join(root, '.kbd-orchestrator');
  const dir = path.join(base, 'goals', goal);
  if (fs.realpathSync(dir) !== dir) throw new Error('goal must be inside this project');
  const taskFile = path.join(dir, 'TASKS.md');
  const stateFile = path.join(dir, 'STATE.md');
  const goalFile = path.join(dir, 'goal.json');
  const goalState = readJson(goalFile);
  if (goalState.slug !== goal || !goalState.created) throw new Error('goal identity mismatch');
  const checklist = fs.readFileSync(taskFile, 'utf8');
  const lines = checklist.split('\n');
  const exactId = new RegExp('(?:^|[^a-zA-Z0-9._-])' + task.replaceAll('.', '\\.') + '(?:$|[^a-zA-Z0-9._-])');
  const matches = lines.filter(line => /^\s*(?:- )?\[[ /~]\] /.test(line) && exactId.test(line));
  if (matches.length !== 1) throw new Error('expected exactly one open or previously promoted task with this ID');
  const line = matches[0];
  const child = `goal-${goal}-${task}`;
  const suffix = ` (promoted to: ${child})`;
  const text = line.replace(/^\s*(?:- )?\[[ /~]\] /, '').replace(/\r$/, '');
  const description = line.includes('[~]') && text.endsWith(suffix) ? text.slice(0, -suffix.length) : text;
  const spec = path.join(dir, 'SPEC.md');
  const criteria = fs.existsSync(spec) ? fs.readFileSync(spec) : Buffer.alloc(0);
  const waypointFile = path.join(base, 'current-waypoint.json');
  const waypoint = fs.existsSync(waypointFile) ? readJson(waypointFile) : {};
  const native = waypoint.generatedBy === 'kbd-runtime';
  const kbd = argv => execFileSync('prometheus', ['kbd', '--path', root, ...argv], utf8);
  const state = native ? JSON.parse(kbd(['status', '--json'])) : waypoint;
  const parent = native ? state.activePath?.phaseId : state.activePhaseId ?? state.activePhase ?? null;
  if (native && (!parent || !state.runId || !state.projectId)) throw new Error('canonical parent identity is unavailable');
  const childId = native ? `${parent}::${child}` : child;
  const print = args.includes('--print-authorization');
  const proof = print ? null : readApproval(opt('--authorization'), opt('--signature'));
  const approver = print ? opt('--authorizer') : JSON.parse(proof.manifest).approver;
  const decision = ownerDecision('promote-task', approver, {
    projectRoot: root, projectId: state.projectId ?? null, runId: state.runId ?? null, parentPhaseId: parent,
    goal, goalCreated: goalState.created, task, childId, description, specSha256: sha256(criteria),
  });
  if (print) return process.stdout.write(JSON.stringify(decision) + '\n');
  const digest = verifyApproval(proof, decision);
  // On acquiring the per-goal lock, reread all input (including the signed
  // task and specification) before modifying the child or parent.
  if (!locked) return withDecisionLock(path.join(dir, '.promotion.lock'), () => promote(true));
  const promotion = goalState.promotions?.find(entry => entry.task === task);
  if (promotion && promotion.approvalSha256 !== digest) throw new Error('task already promoted under a different decision');

  let childDir = path.join(base, 'phases', child);
  if (native) {
    const existing = state.phases?.[childId];
    if (existing && (existing.parentPhaseId !== parent || existing.slug !== child)) throw new Error('canonical child identity mismatch');
    const resolver = fileURLToPath(new URL('../shared/scripts/lib/kbd-phase-directory.mjs', import.meta.url));
    const parentDir = execFileSync(process.execPath, [resolver, root, parent], { ...utf8, input: JSON.stringify(state) }).trimEnd();
    childDir = path.join(parentDir, 'children', child);
  }
  const evidence = path.join(childDir, 'promotion-approval.json');
  if (native && state.phases?.[childId] && !fs.existsSync(evidence)) throw new Error('canonical child already exists without this promotion approval');
  if (fs.existsSync(childDir) && (!fs.existsSync(evidence) || readJson(evidence).manifest !== proof.manifest)) {
    throw new Error('child directory belongs to another decision');
  }
  if (!fs.existsSync(childDir)) {
    fs.mkdirSync(path.dirname(childDir), { recursive: true });
    const staging = fs.mkdtempSync(path.join(path.dirname(childDir), '.promotion-'));
    try {
      writeAtomic(path.join(staging, 'promotion-approval.json'), stableJson(proof));
      writeAtomic(path.join(staging, 'goals.md'), `# Goals — ${child}\n\nComplete the owner-approved task ${description}.\n\nParent specification: ${spec}\nApproval: ${digest} (${approver})\n`);
      writeAtomic(path.join(staging, 'handoff-in.md'), `# Handoff — ${child}\n\nParent: ${goal}, task ${task}\n\n${description}\n\nConsult the original failures in ${stateFile} and scope in ${spec}.\n\nSeparate scope decision: ${digest} (${approver}). The parent failure remains recorded.\n`);
      if (!native) writeAtomic(path.join(staging, 'progress.json'), stableJson({ phase: child, stage: 'assessment_ready',
        changes_total: 0, changes_completed: 0, active_change: null, next_pending_change: null,
        started: new Date().toISOString().slice(0, 10), updated: new Date().toISOString(), parent_goal: goal, parent_task: task }));
      fs.renameSync(staging, childDir);
    } finally { fs.rmSync(staging, { recursive: true, force: true }); }
  }
  if (native) kbd(['phase', 'create', '--command-id', `phase-create:${childId}`, '--id', childId, '--slug', child, '--title', child, '--parent', parent]);
  // Each parent update is independently replayable after an interrupted promotion.
  if (!line.includes('[~]')) {
    lines[lines.indexOf(line)] = line.replace(/\[[ /]\]/, '[~]').trimEnd() + suffix;
    writeAtomic(taskFile, lines.join('\n'));
  }
  const marker = `Owner approval: ${digest}`;
  if (!fs.readFileSync(stateFile, 'utf8').includes(marker)) {
    fs.appendFileSync(stateFile, `\n## Promotion — ${child}\n\n- Task: ${task}\n- Child phase: ${childId}\n- ${marker} (${approver})\n`);
  }
  if (!promotion) {
    const latest = readJson(goalFile);
    latest.promotions ??= [];
    latest.promotions.push({ task, child_phase: childId, promoted: new Date().toISOString(), approvalSha256: digest, approver });
    writeAtomic(goalFile, stableJson(latest));
  }
  process.stdout.write(`PROMOTED task=${task} child=${childId} approver=${approver} approval=${digest}\n`);
}

try { promote(); } catch (error) {
  process.stderr.write(`kbd-goal-promote: ${error.message}\n`);
  process.exitCode = 2;
}
