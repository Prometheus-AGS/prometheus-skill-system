import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { boundedPath, block, canonical, digest, rows } from './lifecycle-policy.mjs';
import { object, strings, text } from './state-validation.mjs';
import { projectFile } from './project-files.mjs';
import { codexDiscovers } from './skills-discovery.mjs';
function approved(pin, assignment, policy) {
    const matches = rows(policy.skills ?? [], 'approved skills').filter(s => s.id === pin.id && s.digest === pin.digest && s.revision === pin.revision && s.source === pin.source && s.reviewRef === pin.reviewRef);
    if (matches.length !== 1)
        block('skill-denied', 'Review and authorize this exact digest, upstream and revision.');
    const review = matches[0];
    if (review.approved !== true || !strings(review.roles, 'approved roles').includes(String(assignment.owner)) || !strings(review.harnesses, 'compatible harnesses').includes(String(assignment.harness)))
        block('skill-denied', 'Obtain existing project, role and harness approval for this exact artifact.');
    if (!review.license || !review.provenanceRef || !review.namedGap || !review.inventoryRef)
        block('skill-provenance', 'Inspect upstream, license and the first-party inventory.');
    if (!review.formatRef || review.formatPassed !== true)
        block('skill-format', 'Review Agent Skills format, progressive disclosure and file references.');
    if (!review.effectsRef || review.effectsApproved !== true)
        block('skill-effects', 'Review every resource and script against authorized effects.');
    if (!review.dependenciesRef || review.dependenciesPinned !== true)
        block('skill-dependency', 'Pin and inspect the transitive dependency closure.');
    const benefit = object(review.benefit, 'paired receipt');
    if (benefit.route !== assignment.routeRef || benefit.harness !== assignment.harness || benefit.digest !== pin.digest || !benefit.checkRef || !benefit.receipt || benefit.passed !== true || typeof benefit.baselineCorrect !== 'number' || typeof benefit.assistedCorrect !== 'number' || benefit.assistedCorrect <= benefit.baselineCorrect || benefit.regressions !== 0)
        block('skill-no-benefit', 'Record the paired predeclared check for this digest, harness and route.');
    return review;
}
function immutableFiles(review) {
    const files = rows(review.files, 'reviewed files').map(f => ({ path: boundedPath(f.path), sha256: text(f.sha256, 'file digest'), url: text(f.url, 'pinned URL') })).sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
    if (!files.length || files.length > 256 || !files.some(f => f.path === 'SKILL.md') || files.some(f => !/^([a-f0-9]{64})$/.test(f.sha256)) || new Set(files.map(f => f.path.toLowerCase())).size !== files.length)
        block('skill-format', 'Supply a complete unambiguous reviewed file manifest.');
    const identity = files.length === 1 ? files[0].sha256 : digest(canonical(files.map(({ path, sha256 }) => ({ path, sha256 }))));
    if (identity !== review.digest)
        block('skill-digest-mismatch', 'Review the complete immutable file manifest.');
    return files;
}
function inventory(dir, prefix = '') {
    const files = [];
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = prefix + entry.name;
        if (entry.isDirectory())
            files.push(...inventory(join(dir, entry.name), p + '/'));
        else if (entry.isFile())
            files.push(p);
        else
            block('skill-version-conflict', 'Preserve the existing installation and resolve non-regular files.');
    }
    return files.sort();
}
function matches(dir, files) {
    if (!existsSync(dir) || !lstatSync(dir).isDirectory())
        return false;
    const paths = inventory(dir);
    return paths.length === files.length && files.every((f, i) => paths[i] === f.path && digest(readFileSync(join(dir, f.path))) === f.sha256);
}
async function retrieve(file, policy) {
    const cache = typeof policy.cacheDirectory === 'string' ? join(realpathSync(policy.cacheDirectory), file.sha256) : null;
    if (cache && existsSync(cache)) {
        const bytes = readFileSync(cache);
        if (digest(bytes) !== file.sha256)
            block('skill-digest-mismatch', 'Remove the corrupt cache entry and obtain the reviewed digest.');
        return bytes;
    }
    if (policy.offline === true)
        block('skill-cache-miss', 'Supply the approved bytes in the verified cache before dispatch.');
    const url = new URL(file.url);
    const loopback = ['127.0.0.1', '[::1]'].includes(url.hostname);
    if (url.username || url.password || url.search || url.hash || !(url.protocol === 'https:' || loopback && url.protocol === 'http:') || policy.localOnly === true && !loopback)
        block('skill-denied', 'Use an approved upstream allowed by the project data policy.');
    const response = await fetch(url, { redirect: 'error', credentials: 'omit', signal: AbortSignal.timeout(15000) });
    if (!response.ok || !response.body)
        block('skill-cache-miss', 'Restore access to the exact pinned upstream or populate the verified cache.');
    const reader = response.body.getReader(), chunks = [];
    let size = 0;
    for (;;) {
        const part = await reader.read();
        if (part.done)
            break;
        size += part.value.length;
        if (size > 8 * 1024 * 1024) {
            await reader.cancel();
            block('skill-denied', 'Artifact file exceeds the inert staging limit.');
        }
        chunks.push(Buffer.from(part.value));
    }
    const bytes = Buffer.concat(chunks);
    if (digest(bytes) !== file.sha256)
        block('skill-digest-mismatch', 'Quarantine the changed upstream bytes for fresh review.');
    return bytes;
}
export async function resolveSkills(project, assignment, policy) {
    const receipts = [];
    for (const pin of rows(assignment.skills, 'skill pins')) {
        const id = text(pin.id, 'skill id');
        if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(id) || id.length > 64)
            block('skill-format', 'Use an Agent Skills directory name.');
        if (pin.required === false && strings(policy.optionalWithoutSkill ?? [], 'explicit optional skips').includes(id)) {
            receipts.push({ id, reasonCode: 'skill-optional' });
            continue;
        }
        const review = approved(pin, assignment, policy), files = immutableFiles(review);
        if (assignment.harness !== 'codex')
            block('skill-unsupported', 'Select a supported project provisioning and native discovery adapter for this harness.');
        const dest = projectFile(project, '.agents/skills/' + id);
        if (dest !== join(project, '.agents', 'skills', id))
            block('skill-version-conflict', 'Resolve linked installation paths without replacing existing files.');
        const receiptDir = projectFile(project, '.agent-team/provisioning');
        mkdirSync(receiptDir, { recursive: true });
        const lock = join(receiptDir, id + '.lock');
        try {
            mkdirSync(lock);
        }
        catch {
            block('skill-denied', 'Another provisioning request holds the project lock. Inspect its receipt before retrying.');
        }
        let scratch;
        try {
            const receiptPath = join(receiptDir, id + '.json');
            const present = existsSync(dest);
            if (present && !matches(dest, files))
                block('skill-version-conflict', 'Preserve the existing project copy and reconcile its version.');
            if (!present) {
                scratch = mkdtempSync(join(receiptDir, 'stage-'));
                for (const f of files) {
                    const target = join(scratch, f.path);
                    mkdirSync(dirname(target), { recursive: true });
                    writeFileSync(target, await retrieve(f, policy), { flag: 'wx', mode: 0o600 });
                }
                if (!matches(scratch, files))
                    block('skill-digest-mismatch', 'Discard staged content and recheck the reviewed file manifest.');
                // The review receipt covers full YAML, resources and scripts. Verify the pinned manifest is present.
                const manifest = readFileSync(join(scratch, 'SKILL.md'), 'utf8');
                if (!manifest.startsWith('---') || !manifest.includes('\n---') || !manifest.trim())
                    block('skill-format', 'Inspect the complete pinned SKILL.md and directory identity.');
                mkdirSync(dirname(dest), { recursive: true });
                if (existsSync(dest))
                    block('skill-version-conflict', 'Inspect the new project installation before retrying.');
                renameSync(scratch, dest);
                scratch = undefined;
            }
            const manifest = join(dest, 'SKILL.md');
            if (!await codexDiscovers(project, id, manifest) || !matches(dest, files)) {
                if (!present && matches(dest, files))
                    rmSync(dest, { recursive: true });
                block('skill-not-visible', 'Check target project trust and skills/list. Restore fresh native discovery before dispatch.');
            }
            const receipt = { id, digest: pin.digest, source: pin.source, revision: pin.revision, reviewRef: pin.reviewRef, destination: dest, role: assignment.owner, harness: assignment.harness, nativeDiscovery: 'skills/list:repo:enabled', roleIsolation: false, prior: present ? 'matching' : 'missing', reasonCode: present ? 'skill-present' : 'skill-installed' };
            const prior = existsSync(receiptPath) ? object(JSON.parse(readFileSync(receiptPath, 'utf8')), 'prior lock') : null;
            const record = { ...receipt, prior: prior?.digest === pin.digest ? prior.prior : receipt.prior, roles: [...new Set([...(prior?.digest === pin.digest ? strings(prior.roles ?? [], 'locked roles') : []), String(assignment.owner)])], rollback: 'Remove only the recorded project directory when the original state was missing and every digest still matches.' };
            const temp = join(receiptDir, randomUUID() + '.tmp');
            writeFileSync(temp, JSON.stringify(record, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
            renameSync(temp, receiptPath);
            receipts.push(receipt);
        }
        finally {
            if (scratch)
                rmSync(scratch, { recursive: true, force: true });
            rmSync(lock, { recursive: true });
        }
    }
    return receipts;
}
