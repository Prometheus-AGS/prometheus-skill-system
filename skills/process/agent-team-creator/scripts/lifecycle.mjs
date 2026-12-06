import { readFileSync, realpathSync } from 'node:fs';
import { projectFile } from './project-files.mjs';
import { relative } from 'node:path';
import { integer, object, owner, strings, text } from './state-validation.mjs';
import { authority, block, boundedPath, canonical, checkBudget, covers, digest, lifecycleVersion, named, routeDecision, rows } from './lifecycle-policy.mjs';
import { resolveSkills } from './assigned-skills.mjs';
import { recordEvent, taskAction } from './state-tasks.mjs';
function bindings(state) { return rows(state.lifecycle?.assignments ?? [], 'assignments'); }
function observedTask(policy, task) {
    const observation = rows(policy.workers ?? [], 'worker observations').find(w => w.task === task.id && w.owner === task.owner && w.taskRevision === task.revision && w.harness === task.harness);
    if (!observation || observation.fenced !== true || !observation.receipt || observation.effectsComplete !== true)
        block('worker-active', 'Quiesce the old native worker, establish that it can no longer write and read its complete effect inventory.');
    if (observation.pid !== undefined) {
        const pid = integer(observation.pid, 'observed worker PID');
        if (pid <= 1)
            block('worker-active', 'Read the native worker process identity again.');
        try {
            process.kill(pid, 0);
            block('worker-active', 'Wait for the fenced worker to exit.');
        }
        catch (error) {
            if (error.code !== 'ESRCH')
                block('worker-active', 'Wait for native quiescence or request a verifiable authority revocation.');
        }
    }
    const observations = rows(observation.effects, 'observed effects');
    if (observations.some(e => !['applied', 'definitively-absent'].includes(String(e.outcome)) || !e.id || !e.receipt) || new Set(observations.map(e => e.id)).size !== observations.length)
        block('effect-uncertain', 'Read back each outstanding effect at its authoritative destination. Keep its effect ID and do not redispatch.');
    for (const effect of observations) {
        if (effect.readbackFile) {
            let bytes;
            try {
                bytes = readFileSync(text(effect.readbackFile, 'effect receipt path'));
            }
            catch {
                block('effect-uncertain', 'Inspect the recorded destination for the original effect ID.');
            }
            if (digest(bytes) !== effect.readbackSha256)
                block('effect-uncertain', 'Reconcile the changed destination receipt before transferring ownership.');
            const actual = object(JSON.parse(bytes.toString('utf8')), 'effect observation');
            if (actual.id !== effect.id || actual.outcome !== effect.outcome)
                block('effect-uncertain', 'Read back the same effect identity and outcome.');
        }
    }
    return observation;
}
function briefFor(state, requested, policy, project, checkpoint) {
    const id = text(requested.id, 'assignment id'), who = owner(state, requested.owner);
    const permit = named(policy.assignments, id, 'assignment');
    const rolePermit = named(permit.roles, who, 'role');
    const brief = object(rolePermit.brief, 'approved role brief');
    if (brief.id !== id || brief.owner !== who || !strings(rolePermit.checkpoints, 'authorized checkpoints').includes(checkpoint))
        block('amendment-required', 'Reconcile this assignment with its approved role and phase.');
    for (const key of ['question', 'objective', 'stopCondition', 'harness'])
        text(brief[key], key);
    for (const key of ['inputs', 'outputs', 'scope', 'evidence', 'allowedTools', 'allowedEffects', 'dependsOn'])
        strings(brief[key], key);
    if (!Array.isArray(brief.skills))
        throw Error('Expected pinned skills');
    checkBudget(brief.budget, permit.ceiling);
    const paths = strings(brief.writeBoundaries, 'write boundaries').map(boundedPath);
    for (const p of paths)
        if (relative(project, projectFile(project, p)).split('\\').join('/') !== p)
            block('writer-conflict', 'Resolve aliased write boundaries to a single canonical resource.');
    if (checkpoint === 'discovery' && (strings(brief.allowedEffects, 'effects').some(e => e !== 'own-findings') || paths.some(p => p !== permit.findingsPath) || rolePermit.discoveryReadOnly !== true))
        block('amendment-required', 'Limit discovery to read-only tools and the assigned findings artifact.');
    const route = routeDecision(brief, policy);
    if (!route.selected)
        block(String(route.reasonCode), 'Select an eligible authorized route or revise the assignment within the existing policy.');
    const selected = object(route.selected, 'selected route');
    const selectedId = requested.routeRef ?? selected.id;
    if (!strings(route.eligible, 'eligible routes').includes(text(selectedId, 'route id')))
        block('route-policy', 'Reassess the requested route and its remaining budget.');
    const assignment = { id, owner: who, generation: 0, routeRef: selectedId, writeBoundaries: paths };
    for (const key of ['harness', 'objective', 'question', 'inputs', 'outputs', 'evidence', 'dependsOn', 'scope', 'allowedTools', 'allowedEffects', 'stopCondition', 'budget', 'skills'])
        assignment[key] = structuredClone(brief[key]);
    return assignment;
}
function checkConflicts(assignments) {
    const owners = [];
    const byId = new Map(assignments.map(a => [text(a.id, 'assignment'), a]));
    const visited = new Set();
    function visit(id, prior) {
        if (visited.has(id))
            return;
        const row = byId.get(id);
        if (!row || prior.has(id))
            block('amendment-required', 'Resolve missing or cyclic dependencies in the plan.');
        const chain = new Set(prior).add(id);
        for (const dep of strings(row.dependsOn, 'dependencies'))
            visit(dep, chain);
        visited.add(id);
    }
    for (const a of assignments) {
        visit(text(a.id, 'assignment'), new Set());
        for (const p of strings(a.writeBoundaries, 'boundaries')) {
            if (owners.some(other => other.id !== a.id && (covers(other.path.toLowerCase(), p.toLowerCase()) || covers(p.toLowerCase(), other.path.toLowerCase()))))
                block('writer-conflict', 'Assign overlapping paths or resources to one active writer.');
            owners.push({ id: a.id, path: p });
        }
    }
}
export function lifecycleDecision(state, checkpoint, decision, reasonCode, recovery = null) {
    const result = { schemaVersion: lifecycleVersion, teamId: state.team.id, revision: integer(state.lifecycle?.revision ?? 0, 'roster revision'), checkpoint, decision, reasonCode, recovery, evidence: [], assignments: bindings(state) };
    if (state.lifecycle?.origin)
        result.origin = state.lifecycle.origin;
    result.evidence = strings(state.lifecycle?.findings ?? [], 'findings');
    return result;
}
async function provision(state, assignment) {
    const project = text(state.lifecycle.project, 'project'), policy = authority(project, state.team.id);
    const checked = briefFor(state, assignment, policy, project, text(state.lifecycle.checkpoint, 'checkpoint'));
    checked.generation = assignment.generation;
    if (canonical(checked) !== canonical(assignment))
        block('amendment-required', 'Review the changed assignment and apply an explicit roster intent.');
    const receipts = await resolveSkills(project, assignment, policy);
    if (receipts.length)
        recordEvent(state, 'roster.skills-observed', { taskId: assignment.id, receipts });
}
export async function provisionChanged(before, state) {
    for (const a of bindings(state)) {
        const old = bindings(before).find(b => b.id === a.id);
        if (!old || canonical(old) !== canonical(a) || before.lifecycle?.checkpoint !== state.lifecycle?.checkpoint)
            await provision(state, a);
    }
}
export async function admitTask(state, input) {
    const task = object(input.task, 'task');
    const assignment = named(state.lifecycle?.assignments, text(task.id, 'task ID'), 'assignment');
    if (assignment.owner !== task.owner || assignment.generation !== task.generation)
        block('stale-result', 'Submit a read-only note or obtain the current handoff.');
    const active = state.tasks.find(t => t.id === task.id);
    if (!active || active.revision !== task.expectedTaskRevision)
        block('stale-result', 'Re-read this assignment before dispatch.');
    // Validate the ordinary start transition before project installation.
    taskAction(state, { ...task, action: 'start' });
    await provision(state, assignment);
    recordEvent(state, 'roster.admitted', { taskId: task.id, generation: assignment.generation, owner: assignment.owner, routeRef: assignment.routeRef });
}
export function assess(state) {
    const reasons = state.tasks.filter(t => t.status === 'blocked').map(t => ({ id: t.id, remaining: t.remaining, evidence: t.evidence }));
    return { decision: lifecycleDecision(state, 'execute', 'suggested', 'review-suggested'), blockers: reasons, roster: state.lifecycle ?? null };
}
export function applyRoster(state, request) {
    const checkpoint = text(request.checkpoint, 'checkpoint');
    if (!['discovery', 'plan', 'execute'].includes(checkpoint))
        throw Error('Unknown checkpoint');
    if (checkpoint === 'discovery' && state.lifecycle?.checkpoint && state.lifecycle.checkpoint !== 'discovery')
        block('revision-conflict', 'Use an execution reassessment for an existing plan.');
    const project = realpathSync(text(request.project, 'project'));
    const policy = authority(project, state.team.id);
    if (state.lifecycle && state.lifecycle.project !== project)
        block('amendment-required', 'Use the original project binding.');
    const edits = rows(request.changes, 'roster changes');
    const current = bindings(state), byId = new Map(current.map(a => [a.id, a]));
    if (request.expectedRosterRevision !== integer(state.lifecycle?.revision ?? 0, 'roster revision'))
        block('revision-conflict', 'Re-read the current roster revision before applying this intent.');
    const touched = new Set(), receipts = [];
    for (const edit of edits) {
        const id = text(edit.id, 'assignment'), action = text(edit.action, 'action');
        if (touched.has(id))
            throw Error('Multiple edits for the same assignment');
        touched.add(id);
        if (!['keep', 'add', 'remove', 'reassign', 'split', 'merge', 'change-route', 'scale-down'].includes(action))
            throw Error('Unsupported roster action');
        text(edit.reason, 'decision reason');
        const old = byId.get(id);
        const task = state.tasks.find(t => t.id === id);
        const retiring = action === 'remove' || action === 'scale-down' && edit.retire === true || (action === 'merge' || action === 'split') && edit.retire === true;
        if (retiring && !old)
            throw Error('Cannot retire an unknown assignment');
        const next = retiring ? null : briefFor(state, edit, policy, project, checkpoint);
        if (action === 'add' && old || action === 'keep' && !old)
            throw Error('Action does not match current roster');
        if (old && next)
            next.generation = old.generation;
        if (old && next && canonical(old) === canonical(next))
            continue;
        if (action === 'keep')
            block('amendment-required', 'Preview the changed brief, route, budget or skill as an explicit revision.');
        if (task) {
            if (['complete', 'cancelled'].includes(task.status)) {
                if (!retiring)
                    block('revision-conflict', 'Preserve terminal evidence and create a separate assignment for follow-up work.');
            }
            else {
                // Every active transfer includes host observations, even if the ledger says blocked.
                if (old || task.status !== 'pending') {
                    const obs = observedTask(policy, task);
                    receipts.push({ task: id, workerReceipt: obs.receipt, effects: obs.effects });
                }
                if (next) {
                    if (old) {
                        const remaining = object(old.budget, 'remaining budget'), proposed = object(next.budget, 'revised budget');
                        checkBudget(proposed, remaining);
                    }
                    task.owner = owner(state, next.owner);
                    task.harness = next.harness;
                    task.dependsOn = strings(next.dependsOn, 'dependencies');
                    if (task.status === 'running')
                        task.status = 'blocked';
                }
                else
                    task.status = 'cancelled';
                task.revision++;
            }
        }
        else if (next) {
            state.tasks.push({ id, title: text(next.objective, 'objective'), owner: owner(state, next.owner), harness: next.harness, status: 'pending', revision: 0, dependsOn: strings(next.dependsOn, 'dependencies'), remaining: [], evidence: [] });
        }
        if (next) {
            next.generation = integer(old?.generation ?? 0, 'generation') + 1;
            byId.set(id, next);
        }
        else
            byId.delete(id);
    }
    const assignments = [...byId.values()];
    checkConflicts(assignments);
    if (!assignments.length)
        block('amendment-required', 'Retain a lead or use the existing no-team path.');
    const origin = request.origin === undefined ? state.lifecycle?.origin : request.origin;
    if (origin) {
        const story = object(origin, 'origin');
        text(story.storyId, 'story id');
        text(story.revision, 'story revision');
        if (!['draft', 'reviewed'].includes(String(story.status)) || typeof story.stale !== 'boolean')
            throw Error('Invalid story reference');
    }
    const revision = integer(state.lifecycle?.revision ?? 0, 'roster revision') + 1;
    state.lifecycle = { revision, project, checkpoint, assignments, goal: text(request.goal ?? state.lifecycle?.goal, 'operator goal'), findings: strings(request.findings ?? state.lifecycle?.findings ?? [], 'findings'), assumptions: strings(request.assumptions ?? state.lifecycle?.assumptions ?? [], 'assumptions'), openQuestions: strings(request.openQuestions ?? state.lifecycle?.openQuestions ?? [], 'open questions'), ...(origin ? { origin } : {}) };
    const why = checkpoint === 'discovery' ? (origin && object(origin, 'story').stale === true ? 'story-stale' : origin && object(origin, 'story').status === 'draft' ? 'story-draft' : assignments.length === 1 ? 'single-agent' : 'discovery-authorized') : checkpoint === 'plan' ? 'plan-reconciled' : 'transfer-applied';
    const disposition = checkpoint === 'discovery' ? (['story-draft', 'story-stale'].includes(why) ? 'suggested' : 'ready') : 'applied';
    const result = lifecycleDecision(state, checkpoint, disposition, why);
    recordEvent(state, 'roster.applied', { id: text(request.intentId, 'intent id'), requestDigest: digest(canonical(request)), changes: edits, observations: receipts, result });
    return result;
}
