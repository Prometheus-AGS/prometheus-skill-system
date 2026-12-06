import { redistribute } from './roster-lineage.mjs';
import { readFileSync, realpathSync } from 'node:fs';
import { projectFile } from './project-files.mjs';
import { relative } from 'node:path';
import { checkLegacyClaims, integer, object, owner, strings, text } from './state-validation.mjs';
import { authority, block, boundedPath, canonical, checkBudget, covers, digest, lifecycleVersion, named, routeDecision, deploymentIdentity, rows, } from './lifecycle-policy.mjs';
import { validateTeam } from './validation.mjs';
import { resolveSkills } from './assigned-skills.mjs';
import { recordEvent, taskAction } from './state-tasks.mjs';
function bindings(state) {
    return rows(state.lifecycle?.assignments ?? [], 'assignments');
}
export function reserveEffect(state, input) {
    const assignment = named(state.lifecycle?.assignments, text(input.taskId, 'task ID'), 'assignment');
    const task = state.tasks.find(t => t.id === assignment.id);
    if (!task ||
        task.owner !== input.owner ||
        assignment.generation !== input.generation ||
        task.revision !== input.expectedTaskRevision ||
        task.status !== 'running')
        block('stale-result', 'Read the current owner, generation and running task before recording an effect.');
    const effectId = text(input.effectId, 'stable effect ID');
    const effect = text(input.effect, 'authorized effect');
    if (!strings(assignment.allowedEffects, 'effects').includes(effect))
        block('amendment-required', 'Resolve the effect under the existing permission policy.');
    if (state.events.some(e => e.kind === 'roster.effect-reserved' && e.detail.effectId === effectId))
        block('effect-uncertain', 'Read back the originally reserved effect. A duplicate reservation cannot authorize redispatch.');
    recordEvent(state, 'roster.effect-reserved', {
        effectId,
        effect,
        taskId: task.id,
        owner: task.owner,
        generation: assignment.generation,
    });
}
function observedTask(policy, task, state) {
    const observation = rows(policy.workers ?? [], 'worker observations').find(w => w.task === task.id &&
        w.owner === task.owner &&
        w.taskRevision === task.revision &&
        w.harness === task.harness);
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
    if (observations.some(e => !['applied', 'definitively-absent'].includes(String(e.outcome)) || !e.id || !e.receipt) ||
        new Set(observations.map(e => e.id)).size !== observations.length)
        block('effect-uncertain', 'Read back each outstanding effect at its authoritative destination. Keep its effect ID and do not redispatch.');
    const generation = bindings(state).find(b => b.id === task.id)?.generation;
    const outstanding = state.events.filter(e => e.kind === 'roster.effect-reserved' && e.detail.taskId === task.id && e.detail.generation === generation);
    if (outstanding.some(e => !observations.some(o => o.id === e.detail.effectId)))
        block('effect-uncertain', 'Read back every reserved effect ID for the affected assignment.');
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
    if (brief.id !== id ||
        brief.owner !== who ||
        !strings(rolePermit.checkpoints, 'authorized checkpoints').includes(checkpoint))
        block('amendment-required', 'Reconcile this assignment with its approved role and phase.');
    for (const key of ['question', 'objective', 'stopCondition', 'harness'])
        text(brief[key], key);
    for (const key of ['inputs', 'outputs', 'scope', 'evidence', 'allowedTools', 'allowedEffects', 'dependsOn'])
        strings(brief[key], key);
    for (const pin of rows(brief.skills, 'skill pins')) {
        for (const key of ['id', 'source', 'revision', 'reviewRef'])
            text(pin[key], key);
        if (!/^[a-f0-9]{64}$/.test(String(pin.digest)) || typeof pin.required !== 'boolean')
            block('skill-digest-mismatch', 'Bind every required or optional skill to its exact reviewed digest.');
    }
    checkBudget(brief.budget, permit.ceiling);
    const paths = strings(brief.writeBoundaries, 'write boundaries').map(boundedPath);
    for (const p of paths)
        if (relative(project, projectFile(project, p)).split('\\').join('/') !== p)
            block('writer-conflict', 'Resolve aliased write boundaries to a single canonical resource.');
    if (checkpoint === 'discovery' &&
        (strings(brief.allowedEffects, 'effects').some(e => e !== 'own-findings') ||
            paths.some(p => p !== permit.findingsPath) ||
            rolePermit.discoveryReadOnly !== true))
        block('amendment-required', 'Limit discovery to read-only tools and the assigned findings artifact.');
    const route = routeDecision(brief, policy, state);
    if (!route.selected)
        block(String(route.reasonCode), 'Select an eligible authorized route or revise the assignment within the existing policy.');
    const selected = object(route.selected, 'selected route');
    const selectedId = requested.routeRef ?? selected.id;
    if (!strings(route.eligible, 'eligible routes').includes(text(selectedId, 'route id')))
        block('route-policy', 'Reassess the requested route and its remaining budget.');
    const assignment = { id, owner: who, generation: 0, routeRef: selectedId, writeBoundaries: paths };
    for (const key of [
        'harness',
        'objective',
        'question',
        'inputs',
        'outputs',
        'evidence',
        'dependsOn',
        'scope',
        'allowedTools',
        'allowedEffects',
        'stopCondition',
        'budget',
        'skills',
    ])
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
            if (owners.some(other => other.id !== a.id &&
                (covers(other.path.toLowerCase(), p.toLowerCase()) ||
                    covers(p.toLowerCase(), other.path.toLowerCase()))))
                block('writer-conflict', 'Assign overlapping paths or resources to one active writer.');
            owners.push({ id: a.id, path: p });
        }
    }
}
export function lifecycleDecision(state, checkpoint, decision, reasonCode, recovery = null) {
    const result = {
        schemaVersion: lifecycleVersion,
        teamId: state.team.id,
        revision: integer(state.lifecycle?.revision ?? 0, 'roster revision'),
        checkpoint,
        decision,
        reasonCode,
        recovery,
        evidence: [],
        assignments: bindings(state),
    };
    if (state.lifecycle?.origin)
        result.origin = state.lifecycle.origin;
    result.evidence = strings(state.lifecycle?.findings ?? [], 'findings');
    return result;
}
async function provision(state, assignment, transaction) {
    const project = text(state.lifecycle.project, 'project'), policy = authority(project, state.team.id);
    const identity = deploymentIdentity(policy, text(assignment.routeRef, 'route ID'));
    const accepted = rows(state.lifecycle.deployments ?? [], 'accepted deployments').find(r => r.id === assignment.id);
    if (!accepted || canonical(identity) !== canonical(accepted.identity))
        block('route-binding', 'The alias or deployment changed. Preview an explicit change-route intent and recheck affected skill evidence.');
    const checked = briefFor(state, assignment, policy, project, text(state.lifecycle.checkpoint, 'checkpoint'));
    checked.generation = assignment.generation;
    const limits = object(checked.budget, 'current authorized limits'), remaining = object(assignment.budget, 'remaining budget');
    checkBudget(remaining, limits);
    checked.budget = remaining;
    const permit = named(policy.assignments, String(assignment.id), 'assignment');
    const role = named(permit.roles, String(assignment.owner), 'role');
    const effective = routeDecision({ ...object(role.brief, 'brief'), budget: remaining }, policy, state);
    if (!strings(effective.eligible, 'eligible routes').includes(String(assignment.routeRef))) {
        const rejected = rows(effective.rejected, 'rejected routes').find(r => r.id === assignment.routeRef);
        block(String(rejected?.reasonCode ?? 'route-budget'), 'Refit the assignment and remaining budget before dispatch.');
    }
    if (canonical(checked) !== canonical(assignment))
        block('amendment-required', 'Review the changed assignment and apply an explicit roster intent.');
    recordEvent(state, 'roster.route-observed', {
        taskId: assignment.id,
        generation: assignment.generation,
        selection: effective,
    });
    const receipts = await resolveSkills(project, assignment, policy, transaction);
    if (receipts.length)
        recordEvent(state, 'roster.skills-observed', { taskId: assignment.id, generation: assignment.generation, receipts });
}
export async function provisionChanged(before, state, transaction) {
    for (const a of bindings(state)) {
        const old = bindings(before).find(b => b.id === a.id);
        if (!old ||
            canonical(old) !== canonical(a) ||
            (state.lifecycle?.checkpoint === 'plan' && before.lifecycle?.checkpoint !== 'plan'))
            await provision(state, a, transaction);
    }
}
export async function admitTask(state, input, transaction) {
    const task = object(input.task, 'task');
    const assignment = named(state.lifecycle?.assignments, text(task.id, 'task ID'), 'assignment');
    if (assignment.owner !== task.owner || assignment.generation !== task.generation)
        block('stale-result', 'Submit a read-only note or obtain the current handoff.');
    const active = state.tasks.find(t => t.id === task.id);
    if (!active || active.revision !== task.expectedTaskRevision)
        block('stale-result', 'Re-read this assignment before dispatch.');
    const previousAdmission = active.status === 'blocked' && state.events.some(e => e.kind === 'roster.admitted' && e.detail.taskId === active.id && e.detail.generation === assignment.generation);
    if (previousAdmission) {
        const policy = authority(text(state.lifecycle.project, 'project'), state.team.id);
        const obs = observedTask(policy, active, state);
        recordEvent(state, 'roster.redispatch-reconciled', {
            taskId: active.id, generation: assignment.generation, workerReceipt: obs.receipt, effects: obs.effects,
        });
    }
    // Validate the ordinary start transition before project installation.
    taskAction(state, { ...task, action: 'start' });
    const admitted = named(state.lifecycle.assignments, active.id, 'assignment');
    if (previousAdmission)
        admitted.generation = integer(admitted.generation, 'generation') + 1;
    await provision(state, admitted, transaction);
    recordEvent(state, 'roster.admitted', {
        taskId: task.id,
        generation: admitted.generation,
        owner: assignment.owner,
        routeRef: assignment.routeRef,
    });
}
export function assess(state, input) {
    const suggestions = [];
    for (const task of state.tasks) {
        if (task.status === 'blocked')
            suggestions.push({
                task: task.id,
                trigger: 'blocker',
                actions: ['keep', 'reassign', 'split'],
                evidence: task.evidence,
                remaining: task.remaining,
            });
        const assignment = bindings(state).find(a => a.id === task.id);
        if (assignment && !['complete', 'cancelled'].includes(task.status)) {
            const budget = object(assignment.budget, 'remaining budget');
            if (budget.seconds === 0 || (budget.quota === 0 && budget.costMicros !== 0))
                suggestions.push({
                    task: task.id,
                    trigger: 'exhausted-budget',
                    actions: ['keep', 'change-route', 'scale-down'],
                    evidence: task.evidence,
                });
        }
    }
    const actions = {
        'duplicate-work': ['merge', 'remove'],
        'unowned-work': ['add', 'reassign'],
        'conflicting-work': ['reassign', 'split'],
        'persistent-disagreement': ['add', 'change-route'],
        'exhausted-budget': ['change-route', 'scale-down'],
        'dependency-changed': ['keep', 'split', 'merge'],
    };
    for (const signal of rows(input.signals ?? [], 'review signals')) {
        const reason = text(signal.trigger, 'suggestion trigger');
        if (!Object.hasOwn(actions, reason))
            throw Error('Unsupported review trigger');
        const evidence = strings(signal.evidence, 'suggestion evidence');
        if (!evidence.length)
            throw Error('Supply observable evidence for an operator suggestion');
        suggestions.push({ task: text(signal.task, 'task'), trigger: reason, evidence, actions: actions[reason] });
    }
    return {
        decision: lifecycleDecision(state, 'execute', 'suggested', 'review-suggested'),
        suggestions,
        rosterRevision: state.lifecycle?.revision ?? 0,
    };
}
const spendFields = ['seconds', 'quota', 'costMicros', 'retries'];
export function accountUsage(state, input) {
    const project = text(state.lifecycle?.project, 'project');
    const policy = authority(project, state.team.id), receipt = named(policy.usage ?? [], text(input.receiptId, 'usage receipt'), 'host usage receipt');
    const previous = state.events.find(e => e.kind === 'roster.usage' && e.detail.receiptId === receipt.id);
    const receiptHash = digest(canonical(receipt));
    if (previous) {
        if (previous.detail.digest !== receiptHash)
            block('intent-conflict', 'Resolve the changed usage receipt with the host.');
        return;
    }
    const assignment = named(state.lifecycle.assignments, text(receipt.taskId, 'task id'), 'assignment');
    if (assignment.generation !== receipt.generation || assignment.routeRef !== receipt.routeRef)
        block('stale-result', 'Reconcile late usage with the original assignment and effect inventory.');
    const budget = object(assignment.budget, 'remaining budget'), used = object(receipt.used, 'observed usage');
    for (const field of spendFields)
        budget[field] = Math.max(0, integer(budget[field], field) - integer(used[field], field));
    recordEvent(state, 'roster.usage', {
        taskId: assignment.id,
        receiptId: receipt.id,
        digest: receiptHash,
        generation: assignment.generation,
        used,
        remaining: { ...budget },
    });
}
export function contextFor(state, id) {
    const assignment = named(state.lifecycle?.assignments, id, 'assignment');
    const task = state.tasks.find(t => t.id === id);
    const accepted = state.events
        .slice()
        .reverse()
        .find(e => e.kind === 'roster.applied');
    const decision = state.events
        .slice()
        .reverse()
        .find(e => e.kind === 'roster.route-observed' && e.detail.taskId === id);
    const install = state.events
        .slice()
        .reverse()
        .find(e => e.kind === 'roster.skills-observed' && e.detail.taskId === id && e.detail.generation === assignment.generation);
    return {
        teamId: state.team.id,
        rosterRevision: state.lifecycle.revision,
        intentId: accepted?.detail.id ?? null,
        routeDecision: decision?.detail.selection ?? null,
        assignment,
        scope: assignment.scope,
        workspace: state.lifecycle.project,
        owner: task.owner,
        taskRevision: task.revision,
        evidence: task.evidence,
        remaining: task.remaining,
        remainingBudget: assignment.budget,
        usageReceipts: state.events
            .filter(e => e.kind === 'roster.usage' && e.detail.taskId === id)
            .map(e => e.detail),
        skillReceipts: install?.detail.receipts ?? [],
        sources: state.lifecycle.sources ?? [],
        findings: state.lifecycle.findings ?? [],
        origin: state.lifecycle.origin ?? null,
        assumptions: state.lifecycle.assumptions ?? [],
        openQuestions: state.lifecycle.openQuestions ?? [],
    };
}
// Compare the next accepted capability assignments against the existing roster without launching work.
export function discoveryDraft(state, input) {
    const project = realpathSync(text(input.project, 'project')), policy = authority(project, state.team.id);
    const lead = text(input.leadAssignment, 'lead assignment');
    const questions = new Set(), changes = [];
    for (const p of rows(policy.assignments, 'allowed assignments')) {
        const role = rows(p.roles, 'authorized seats').find(r => r.discoveryReadOnly === true && strings(r.checkpoints, 'checkpoints').includes('discovery'));
        if (!role)
            continue;
        const brief = object(role.brief, 'discovery brief');
        if (p.id !== lead &&
            (role.independentlyUseful !== true || !brief.question || questions.has(String(brief.question))))
            continue;
        questions.add(text(brief.question, 'discovery question'));
        changes.push({
            id: p.id,
            owner: role.id,
            action: 'add',
            reason: p.id === lead
                ? 'Lead owns the goal and findings handoff.'
                : 'Independently answerable question: ' + String(brief.question),
        });
    }
    if (!changes.some(c => c.id === lead))
        block('amendment-required', 'Identify an authorized lead discovery brief.');
    return {
        project,
        checkpoint: 'discovery',
        expectedRevision: state.revision,
        expectedRosterRevision: state.lifecycle?.revision ?? 0,
        goal: text(input.goal ?? state.team.outcome, 'operator goal'),
        origin: input.origin ?? null,
        changes,
        sources: strings(input.sources ?? [], 'goal or story references'),
    };
}
export function planDiff(state, input) {
    const prior = bindings(state), desired = rows(input.desired, 'adopted capability assignments');
    const changes = desired.map(row => {
        const id = text(row.id, 'slice'), previous = prior.find(a => a.id === id);
        const change = previous
            ? previous.owner !== row.owner
                ? 'reassign'
                : row.routeRef && row.routeRef !== previous.routeRef
                    ? 'change-route'
                    : row.revised === true
                        ? 'reassign'
                        : 'keep'
            : 'add';
        return {
            id,
            owner: text(row.owner, 'role'),
            action: change,
            reason: text(row.reason, 'evidence for decision'),
            ...(row.routeRef ? { routeRef: row.routeRef } : {}),
        };
    });
    for (const a of prior.filter(a => !desired.some(d => d.id === a.id))) {
        const retired = named(input.retired ?? [], String(a.id), 'retirement reason');
        changes.push({ id: a.id, action: 'remove', reason: text(retired.reason, 'retirement evidence') });
    }
    return {
        project: input.project,
        expectedRevision: state.revision,
        expectedRosterRevision: state.lifecycle?.revision ?? 0,
        checkpoint: 'plan',
        goal: input.goal ?? state.lifecycle?.goal ?? state.team.outcome,
        sources: strings(input.sources, 'adopted story, findings and plan references'),
        changes,
    };
}
export function applyRoster(state, request) {
    const checkpoint = text(request.checkpoint, 'checkpoint');
    if (!['discovery', 'plan', 'execute'].includes(checkpoint))
        throw Error('Unknown checkpoint');
    if (checkpoint === 'discovery' && state.lifecycle?.checkpoint && state.lifecycle.checkpoint !== 'discovery')
        block('revision-conflict', 'Use an execution reassessment for an existing plan.');
    if (state.lifecycle?.checkpoint === 'execute' && checkpoint === 'plan')
        block('revision-conflict', 'Apply live changes at the execution checkpoint.');
    const liveRevision = state.lifecycle?.checkpoint === 'plan' || state.lifecycle?.checkpoint === 'execute';
    const project = realpathSync(text(request.project, 'project'));
    const policy = authority(project, state.team.id);
    if (state.lifecycle && state.lifecycle.project !== project)
        block('amendment-required', 'Use the original project binding.');
    if (state.lifecycle?.goal &&
        request.goal !== undefined &&
        request.goal !== state.lifecycle.goal &&
        request.goal !== policy.amendedGoal)
        block('amendment-required', 'Bind the changed promise to the existing approved amendment before applying it.');
    for (const id of strings(request.addRoles ?? [], 'new roster roles')) {
        if (state.team.roles.some(r => r.id === id))
            continue;
        const definition = named(policy.roleDefinitions ?? [], id, 'approved role definition');
        state.team = validateTeam({ ...state.team, roles: [...state.team.roles, definition] });
    }
    const deployments = new Map(rows(state.lifecycle?.deployments ?? [], 'accepted deployments').map(r => [r.id, r]));
    const briefCeilings = new Map(rows(state.lifecycle?.briefCeilings ?? [], 'accepted host ceilings').map(entry => [String(entry.id), object(entry.budget, 'host ceiling')]));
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
        const retiring = action === 'remove' ||
            (action === 'scale-down' && edit.retire === true) ||
            ((action === 'merge' || action === 'split') && edit.retire === true);
        if (retiring && !old)
            throw Error('Cannot retire an unknown assignment');
        const next = retiring ? null : briefFor(state, edit, policy, project, checkpoint);
        let amendment;
        if (edit.supersedes) {
            const grants = Array.isArray(policy.approvedAmendments) ? policy.approvedAmendments : [];
            const assignmentDigest = digest(canonical(next));
            const matching = grants.filter((g) => !!g && typeof g === 'object' && !Array.isArray(g) && g.id === edit.supersedes &&
                g.assignmentId === id && g.rosterRevision === request.expectedRosterRevision &&
                g.action === action && g.owner === (next?.owner ?? old?.owner) &&
                g.assignmentDigest === assignmentDigest);
            if (matching.length !== 1)
                block('amendment-required', 'Bind the approved amendment to this roster revision, assignment, action, owner and proposed assignment digest ' + assignmentDigest + '.');
            amendment = matching[0];
        }
        if ((action === 'add' && old) || (action === 'keep' && !old))
            throw Error('Action does not match current roster');
        const previousHostCeiling = briefCeilings.get(id);
        if (next)
            briefCeilings.set(id, structuredClone(object(next.budget, 'authorized host ceiling')));
        else
            briefCeilings.delete(id);
        if (old && next) {
            next.generation = old.generation;
            if (!amendment) {
                if (liveRevision || checkpoint === 'execute') {
                    const addedEffects = strings(next.allowedEffects, 'effects').filter(e => !strings(old.allowedEffects, 'granted effects').includes(e));
                    const addedTools = strings(next.allowedTools, 'tools').filter(t => !strings(old.allowedTools, 'granted tools').includes(t));
                    const widerScope = strings(next.writeBoundaries, 'boundaries').some(path => !strings(old.writeBoundaries, 'granted boundaries').some(prior => covers(prior, path)));
                    if (addedEffects.length || addedTools.length || widerScope)
                        block('amendment-required', 'Bind the approved permission or scope amendment before changing this live assignment.');
                }
            }
            // Preserve observed consumption across both ordinary revisions and explicit ceiling amendments.
            const budget = object(next.budget, 'proposed budget');
            const prior = object(old.budget, 'remaining budget');
            const usage = state.events.filter(e => e.kind === 'roster.usage' && e.detail.taskId === id);
            for (const field of spendFields) {
                const consumed = usage.reduce((n, e) => n + integer(object(e.detail.used, 'observed usage')[field], field), 0);
                const proposedCeiling = integer(budget[field], field);
                const previousRemaining = integer(prior[field], field);
                const approvedCeiling = previousHostCeiling ? integer(previousHostCeiling[field], field) : previousRemaining + consumed;
                if (!amendment && proposedCeiling > approvedCeiling)
                    block('amendment-required', 'Bind the authorized amendment for the increased resource ceiling.');
                const unspent = Math.max(0, proposedCeiling - consumed);
                budget[field] = amendment?.remainingBudget ? unspent : Math.min(previousRemaining, unspent);
            }
            for (const field of ['contextTokens', 'outputTokens', 'reasoningTokens']) {
                const proposed = integer(budget[field], field);
                const approved = integer((previousHostCeiling ?? prior)[field], field);
                if (!amendment && proposed > approved)
                    block('amendment-required', 'Bind the amendment for the larger token limit.');
                if (!amendment)
                    budget[field] = Math.min(proposed, integer(prior[field], field));
            }
            if (amendment?.remainingBudget !== undefined)
                next.budget = { ...checkBudget(amendment.remainingBudget, budget) };
        }
        const identity = next ? deploymentIdentity(policy, text(next.routeRef, 'selected route')) : null;
        const deployed = deployments.get(id);
        const changedDeployment = old && next && (!deployed || canonical(deployed.identity) !== canonical(identity));
        if (changedDeployment && action !== 'change-route' && old?.routeRef === next?.routeRef)
            block('route-binding', 'Review the remapped deployment through an explicit change-route intent.');
        if (old && next && canonical(old) === canonical(next) && !changedDeployment)
            continue;
        if (identity)
            deployments.set(id, { id, identity });
        else
            deployments.delete(id);
        if (action === 'keep')
            block('amendment-required', 'Preview the changed brief, route, budget or skill as an explicit revision.');
        if (task) {
            if (['complete', 'cancelled'].includes(task.status)) {
                if (old && retiring && state.events.some(e => e.detail.taskId === id &&
                    e.detail.generation === old.generation && ['roster.admitted', 'roster.effect-reserved'].includes(e.kind))) {
                    const obs = observedTask(policy, task, state);
                    receipts.push({ task: id, workerReceipt: obs.receipt, effects: obs.effects });
                }
                if (!retiring)
                    block('revision-conflict', 'Preserve terminal evidence and create a separate assignment for follow-up work.');
            }
            else {
                // Every active transfer includes host observations, even if the ledger says blocked.
                if (old || task.status !== 'pending') {
                    const obs = observedTask(policy, task, state);
                    receipts.push({ task: id, workerReceipt: obs.receipt, effects: obs.effects });
                }
                if (next) {
                    if (old) {
                        const remaining = object(old.budget, 'remaining budget'), proposed = object(next.budget, 'revised budget');
                        if (!amendment)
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
            state.tasks.push({
                id,
                title: text(next.objective, 'objective'),
                owner: owner(state, next.owner),
                harness: next.harness,
                status: 'pending',
                revision: 0,
                dependsOn: strings(next.dependsOn, 'dependencies'),
                remaining: [],
                evidence: [],
            });
        }
        if (next) {
            next.generation = integer(old?.generation ?? 0, 'generation') + 1;
            byId.set(id, next);
        }
        else
            byId.delete(id);
    }
    const assignments = [...byId.values()];
    redistribute(state, current, assignments, edits, request);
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
    state.lifecycle = {
        revision,
        project,
        checkpoint,
        assignments,
        deployments: [...deployments.values()],
        briefCeilings: [...briefCeilings].map(([id, budget]) => ({ id, budget })),
        sources: strings(request.sources ?? state.lifecycle?.sources ?? [], 'source references'),
        goal: text(request.goal ?? state.lifecycle?.goal, 'operator goal'),
        findings: strings(request.findings ?? state.lifecycle?.findings ?? [], 'findings'),
        assumptions: strings(request.assumptions ?? state.lifecycle?.assumptions ?? [], 'assumptions'),
        openQuestions: strings(request.openQuestions ?? state.lifecycle?.openQuestions ?? [], 'open questions'),
        ...(origin ? { origin } : {}),
    };
    checkLegacyClaims(state);
    const why = checkpoint === 'discovery'
        ? origin && object(origin, 'story').stale === true
            ? 'story-stale'
            : origin && object(origin, 'story').status === 'draft'
                ? 'story-draft'
                : assignments.length === 1
                    ? 'single-agent'
                    : 'discovery-authorized'
        : checkpoint === 'plan'
            ? 'plan-reconciled'
            : 'transfer-applied';
    const disposition = checkpoint === 'discovery'
        ? ['story-draft', 'story-stale'].includes(why)
            ? 'suggested'
            : 'ready'
        : 'applied';
    const result = lifecycleDecision(state, checkpoint, disposition, why);
    recordEvent(state, 'roster.applied', {
        id: text(request.intentId, 'intent id'),
        requestDigest: digest(canonical(request)),
        changes: edits,
        observations: receipts,
        redistributions: request.redistributions ?? [],
        result,
    });
    return result;
}
