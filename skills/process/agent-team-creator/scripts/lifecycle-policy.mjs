import { createHash } from 'node:crypto';
import { readFileSync, realpathSync, statSync } from 'node:fs';
import { sep } from 'node:path';
import { integer, object, strings, text } from './state-validation.mjs';
export const lifecycleVersion = 'staged-agent-team-lifecycle/v1';
export class LifecycleBlock extends Error {
    reasonCode;
    recovery;
    constructor(reasonCode, recovery) {
        super(reasonCode + ': ' + recovery);
        this.reasonCode = reasonCode;
        this.recovery = recovery;
    }
}
export function block(code, recovery) { throw new LifecycleBlock(code, recovery); }
export function digest(bytes) { return createHash('sha256').update(bytes).digest('hex'); }
export function canonical(value) {
    if (Array.isArray(value))
        return '[' + value.map(canonical).join(',') + ']';
    if (value !== null && typeof value === 'object')
        return '{' + Object.keys(value).sort().map(key => JSON.stringify(key) + ':' + canonical(value[key])).join(',') + '}';
    return JSON.stringify(value);
}
export function rows(value, label) {
    if (!Array.isArray(value))
        throw Error(label + ' must be an array');
    return value.map(item => object(item, label));
}
export function named(value, id, label) {
    const matches = rows(value, label).filter(row => row.id === id);
    if (matches.length !== 1)
        block('amendment-required', 'Resolve the exact authorized ' + label + ' entry for ' + id);
    return matches[0];
}
// Injected by the operator/harness. A portable request can never choose its authority file.
export function authority(project, teamId) {
    const authorityFile = process.env.PROMETHEUS_TEAM_AUTHORITY;
    if (!authorityFile)
        block('amendment-required', 'Bind the existing operator policy and host observations before applying this roster.');
    const root = realpathSync(project);
    const file = realpathSync(authorityFile);
    if (file === root || file.startsWith(root + sep) || !statSync(file).isFile())
        block('amendment-required', 'Use an operator-controlled authority file outside the assignment workspace.');
    const value = object(JSON.parse(readFileSync(file, 'utf8')), 'operator authority');
    if (value.schemaVersion !== 1 || value.teamId !== teamId || realpathSync(text(value.project, 'authority.project')) !== root)
        block('amendment-required', 'Bind authority for this exact project and team.');
    return value;
}
export function boundedPath(value) {
    const path = text(value, 'write boundary');
    if (path.includes('\\') || path.includes(':') || path.split('/').some(p => !p || p === '.' || p === '..'))
        throw Error('Expected a canonical project-relative path or namespaced resource');
    return path;
}
export function covers(parent, child) {
    return parent === child || child.startsWith(parent + '/');
}
export function checkBudget(value, ceiling) {
    const budget = object(value, 'assignment budget'), max = object(ceiling, 'authorized budget');
    for (const field of ['contextTokens', 'reasoningTokens', 'outputTokens', 'seconds', 'costMicros', 'quota', 'retries']) {
        if (integer(budget[field], field) > integer(max[field], field))
            block('amendment-required', 'Use the existing amendment procedure for a larger ' + field + ' ceiling.');
    }
    return budget;
}
export function routeDecision(brief, policy) {
    const req = object(brief.requirements, 'role requirements');
    const budget = object(brief.budget, 'budget');
    const failures = [], eligible = [];
    const required = strings(req.capabilities, 'required capabilities');
    for (const row of rows(policy.routes, 'configured routes')) {
        const id = text(row.id, 'route id');
        const caps = strings(row.capabilities, 'route capabilities');
        const data = strings(row.dataClasses, 'allowed data classes');
        let reason = '';
        if (row.authorized !== true || row.entitled !== true || row.invocable !== true)
            reason = 'route-unauthorized';
        else if (!data.includes(text(req.dataClass, 'data class')) || (req.localOnly === true && row.local !== true))
            reason = 'route-policy';
        else if (row.harness !== brief.harness || (req.override === true && row.override !== true))
            reason = 'route-binding';
        else if (required.some(cap => !caps.includes(cap)))
            reason = 'route-capability';
        else if (req.independentOf && (!row.contextId || row.contextId === req.independentOf))
            reason = 'route-independence';
        else if (integer(budget.contextTokens, 'input') + integer(budget.outputTokens, 'output') + integer(budget.reasoningTokens, 'reasoning') > integer(row.deploymentContext, 'deployment context') || Number(budget.outputTokens) > integer(row.maxOutput, 'max output'))
            reason = 'route-context';
        else if (integer(row.worstCaseCostMicros, 'cost estimate') > integer(budget.costMicros, 'cost ceiling') || integer(row.worstCaseQuota, 'quota estimate') > integer(budget.quota, 'quota ceiling') || integer(row.worstCaseSeconds, 'time estimate') > integer(budget.seconds, 'time ceiling'))
            reason = 'route-budget';
        if (reason)
            failures.push({ id, reasonCode: reason });
        else
            eligible.push(row);
    }
    // Only paired observations on this workload and actual harness count for ranking.
    const score = (row) => {
        const results = rows(row.observations ?? [], 'observations').filter(r => r.profile === req.profile && r.harness === brief.harness && r.routeId === row.id && r.modelRevision === row.modelRevision && typeof r.observedAt === 'string' && Number.isFinite(Date.parse(r.observedAt)));
        return results.length ? results.filter(r => r.correct === true).length / results.length : -1;
    };
    eligible.sort((a, b) => score(b) - score(a) || Number(a.worstCaseCostMicros) - Number(b.worstCaseCostMicros) || Number(a.worstCaseSeconds) - Number(b.worstCaseSeconds) || String(a.id).localeCompare(String(b.id)));
    return { selected: eligible[0] ?? null, fallback: eligible[1] ?? null, eligible: eligible.map(r => r.id), rejected: failures, confidence: eligible.length && score(eligible[0]) >= 0 ? 'observed' : 'provisional', reasonCode: eligible.length ? 'route-selected' : failures[0]?.reasonCode ?? 'route-unauthorized' };
}
