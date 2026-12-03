#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { runTextFixtureLineage } from './kbd-text-fixture-recovery.integration.mjs';

const { values: { mode } } = parseArgs({ options: { binary: { type: 'string' }, mode: { type: 'string' } } });
const standalone = fileURLToPath(import.meta.url) === fs.realpathSync(process.argv[1]);
const textReader = fs.realpathSync(process.env.KBD_PROVIDER_FIXTURE_PREDECESSOR ?? path.join(os.homedir(), '.local/bin',
  standalone ? 'prometheus' : 'prometheus.before-provider-fixture-e0707346'));
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const previousDigest = 'e0707346876f7d8eb48437ceea08d059788940209ef6b5c98484fd1bff4b68fe';
assert.equal(hash(fs.readFileSync(textReader)), previousDigest);
const source = process.env.KBD_PROVIDER_FIXTURE_SOURCE ?? path.join(os.homedir(), 'Projects/prometheus/universal-agent-runtime');
assert.ok(source && path.isAbsolute(source), 'KBD_PROVIDER_FIXTURE_SOURCE must name the bound UAR checkout');
const liveId = '47d616581a737130cf8027ece28d519d6f1bb1a9994e564b2fddd3a2174292f8';
const item = path.join(source, '.kbd-orchestrator/phases/runtime-harness-gap-closure/evidence/items/KNOWLEDGE-01');
const directory = path.join(item, 'focused-' + liveId);
const load = p => JSON.parse(fs.readFileSync(p, 'utf8'));
const failure = 'Knowledge fixture POST /v1/chat/completions returned 422';
const productionFiles = [
  'attempt.json', 'observation.json', 'stdout-b4-case-knowledge-01.txt', 'stderr-b4-case-knowledge-01.txt',
  'provider-verification-review.json', 'provider-verification-setup.patch', 'provider-recovery-resource-settlement.json',
];
const model = 'gpt-4o-mini';
const route = 'openai/' + model;
const prefix = 'scripts/behaviors/support/runtime-harness-parent-b4-';
const verifiedModule = prefix + 'knowledge-venue.mjs';
const peerModule = prefix + 'knowledge-peer.mjs';
const errorModule = prefix + 'knowledge-venue-inputs.mjs';
const oracle = prefix + 'packet-oracle.mjs';
const stages = path.join(source, 'target/runtime-harness-gap-closure/preflight');
const staged = (root, file) => fs.readFileSync(path.join(stages, root, file), 'utf8');
const predecessor = 'knowledge-01-verbatim-text', correctedRoot = 'knowledge-01-provider-verification';
const files = Object.fromEntries([peerModule, verifiedModule, errorModule].map(k => [k, staged(predecessor, k)]));
const correctedFiles = Object.fromEntries(Object.keys(files).map(k => [k, staged(correctedRoot, k)]));
const observedReview = load(path.join(directory, 'provider-verification-review.json'));
for (const file of Object.keys(files)) {
  assert.deepEqual(observedReview.changes[file], { beforeSha256: hash(files[file]), afterSha256: hash(correctedFiles[file]) });
}
// The KBD integration uses its own local document rows and chat endpoint. Its own
// process reads the staged input helpers. It never loads a UAR product binary.
const worker = (beforeBehavior = '') => String.raw`import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { embeddingSpace, knowledgeRequests, prepareSources } from './support/runtime-harness-parent-b4-knowledge-venue-inputs.mjs';
import { inspect } from './support/runtime-harness-parent-b4-reader.mjs';
import { readDecision } from './support/runtime-harness-parent-b4-packet-oracle.mjs';
const step = process.argv[2];
fs.appendFileSync(process.env.STARTS, JSON.stringify({ step, cwd: process.cwd(), pid: process.pid }) + '\n');
const config = JSON.parse(fs.readFileSync(process.env.FIXTURE_SET));
const state = inspect(process.env.READER, process.env.PROJECT);
${beforeBehavior}
assert.equal(state.membershipSha256, config.membershipSha256);
const [active] = Object.values(state.activeGates);
assert.ok(active?.scope.endsWith(step === 'case' ? ':0' : ':1'));
let server;
try {
  if (step === 'case') {
    const kb = randomUUID(), doc = randomUUID(), generation = randomUUID(), owner = 'disposable-owner';
    const document = { id: doc, kb_id: kb, status: 'indexed', chunk_count: 1 };
    let text, local;
    const api = async (route, method, payload) => {
      const base = '/api/knowledge/' + kb;
      if (route === '/api/knowledge' && method === 'POST') { local = payload.config.file_processor === 'local'; return { body: { id: kb } }; }
      if (route === base + '/documents' && method === 'POST') { text = await payload.get('file').text(); return { body: { id: doc } }; }
      if (route === base + '/documents/' + doc) return { body: document };
      if (route === base + '/documents/' + doc + '/ingestion') return { body: {
        kb_id: kb, document_id: doc, state: 'indexed', generation, owner_id: owner } };
      if (route === base) return { body: {config: { indexed_embedding: embeddingSpace } } };
      if (route === base + '/documents') return { body: [document] };
      assert.equal(route, base + '/search');
      return { body: { results: [{ document_id: doc, content: local ? text : text + '\n',
        metadata: { ingestion_generation: generation, index: 0 } }] } };
    };
    const signal = AbortSignal.timeout(10000);
    const row = { question: 'When is launch?', documents: [{ tenant: 'A', revision: 1,
      fixtureId: config.source.fixtureId, text: config.source.text }] };
    const {sources} = await prepareSources({ api, tenant: 'A', identity: {ownerKey: owner}, row, signal });
    assert.equal(sources[0].searchResult.content, config.source.text);
    console.log('Corrected case preserved the text');
    const matched = Object.entries(config.approvedSources).every(([file, pin]) =>
      createHash('sha256').update(fs.readFileSync(file)).digest('hex') === pin);
    server = createServer((req, res) => {
      assert.equal(req.method, 'POST'); assert.equal(req.url, '/v1/chat/completions');
      const { status, body } = readDecision(matched, config.reject);
      res.writeHead(status, { 'Content-Type': 'text/plain' }); res.end(body);
    });
    const listening = once(server, 'listening'); server.listen(0, '127.0.0.1'); await listening;
    const request = knowledgeRequests({ base: 'http://127.0.0.1:' + server.address().port }, randomUUID(), signal);
    const response = await request('/v1/chat/completions', 'POST', { model: config.providerModel });
    assert.equal(response.body, 'Grounded answer');
    fs.writeFileSync('reports/provider.json', JSON.stringify({model: config.providerModel, body: response.body}), {flag: 'wx'});
  } else {
    assert.equal(step, 'control');
    assert.equal(state.latestGateReceipts['integration:' + active.scope.slice(0, -1) + '0'].outcome, 'passed');
    assert.deepEqual(JSON.parse(fs.readFileSync('reports/provider.json')), {model: config.providerModel, body: 'Grounded answer'});
    assert.deepEqual(readDecision(false, false), {status:422, body:'model_not_verified'});
  }
} catch (error) { console.error('Error: ' + error.message); process.exitCode = 1; }
finally { if (server) { const closed = once(server, 'close'); server.close(); server.closeAllConnections(); await closed; } }
`;
const oracleFile = `export function readDecision(approved, reject) {
  return approved && !reject ? { status: 200, body: 'Grounded answer' } : { status: 422, body: 'model_not_verified' };
}
`;

function copyObservedInputs(project) {
  const dst = path.join(project, 'retained-uar-observations');
  fs.mkdirSync(dst, { mode: 0o700 });
  for (const name of productionFiles) fs.copyFileSync(path.join(directory, name), path.join(dst, name), fs.constants.COPYFILE_EXCL);
  fs.copyFileSync(path.join(item, 'provider-verification-preflight.json'), path.join(dst, 'preflight.json'), fs.constants.COPYFILE_EXCL);
  const seen = name => path.join(dst, name);
  const digest = name => hash(fs.readFileSync(seen(name)));
  const attempt = load(seen('attempt.json')), observation = load(seen('observation.json'));
  const review = load(seen('provider-verification-review.json')), settlement = load(seen('provider-recovery-resource-settlement.json'));
  const preflight = load(seen('preflight.json'));
  assert.equal(attempt.attemptId, liveId);
  assert.equal(attempt.commands.length, 1);
  const [command] = attempt.commands;
  assert.deepEqual([command.kind, command.exitCode, command.outcome], ['scenario', 1, 'failed']);
  assert.deepEqual([review.originalGrantSha256, review.failedGateId, review.providerId, review.modelId],
    [liveId, command.gateId, 'openai', model]);
  assert.equal(review.observationSha256, digest('observation.json'));
  assert.equal(review.patchSha256, digest('provider-verification-setup.patch'));
  assert.equal(settlement.predecessorAttemptSha256, digest('attempt.json'));
  assert.equal(settlement.failedGateId, command.gateId);
  assert.deepEqual([observation.attemptId, observation.entry.status], [liveId, 'BLOCKED']);
  const expectedPreflight = Object.fromEntries(Object.entries(review.changes).map(([file, pins]) =>
    [file, { before: pins.beforeSha256, after: pins.afterSha256 }]));
  assert.deepEqual(preflight.changedInputs, expectedPreflight);
  for (const entry of [command.stdout, command.stderr, ...observation.evidenceFiles]) {
    assert.ok(productionFiles.includes(entry.path));
    assert.equal(entry.sha256, digest(entry.path));
  }
  assert.equal(fs.readFileSync(seen(command.stderr.path), 'utf8').split('\n')[0], 'B4 native graph worker failed: ' + failure);
  return Object.fromEntries(fs.readdirSync(dst).map(name => [path.relative(project, seen(name)), digest(name)]));
}

function reviewedPatch(before, after, names) {
  return [...names].sort().map(name => {
    const result = spawnSync('/usr/bin/diff', ['-U', '3', '-L', 'a/' + name, '-L', 'b/' + name,
      path.join(before, name), path.join(after, name)], { encoding: 'utf8' });
    assert.ifError(result.error);
    assert.equal(result.status, 1, result.stderr);
    return result.stdout;
  }).join('');
}

export async function runProviderFixtureLineage(extension) {
  return runTextFixtureLineage({
  buildCommands: extension?.buildCommands, prepare: extension?.prepare,
  textReader, failure, worker: worker(extension?.beforeBehavior), readerSource: extension?.readerSource, support: errorModule, reader: prefix + 'reader.mjs',
  launcher: 'scripts/behaviors/runtime-harness-parent-b4.launch.mjs',
  initial: staged('knowledge-01-focus', errorModule), diagnosed: staged('knowledge-01-diagnostic-retry', errorModule),
  corrected: files[errorModule], files: { ...extension?.files, [verifiedModule]: files[verifiedModule], [peerModule]: files[peerModule], [oracle]: oracleFile },
  fixture: { ...extension?.fixture, providerModel: route, reject: !extension && mode === 'denied', approvedSources: Object.fromEntries(
    Object.entries(correctedFiles).map(([k, v]) => [k, hash(v)])) },
  async continue({ ctx, suite, current, fixed, finalFiles, originalId, diagId, textId, first, second, third,
    membershipSha256, binding, support, reader, sha, stage, edit, spend, ledger, dispatch, deny, recover, launches,
    checkArchive, selectCandidate, readerSource, retain, summary }) {
    const imported = copyObservedInputs(ctx.project);
    const leafDir = ledger(textId);
    const pin = (dir, name) => ({ path: path.relative(ctx.project, path.join(dir, name)), sha256: sha(path.join(dir, name)) });
    const writeLeaf = (name, content) => { retain(leafDir, name, content); return pin(leafDir, name); };
    const originalAttempt = load(path.join(leafDir, 'attempt.json'));
    const [cmd] = originalAttempt.commands;
    assert.match(fs.readFileSync(path.join(leafDir, cmd.stdout.path), 'utf8'), /preserved the text/);
    retain(ctx.base, 'provider-blocked.json', JSON.stringify({
      status: 'BLOCKED', attempted: 'One disposable text-fixture case reached model admission.',
      observed: 'The uploaded text passed; the private fixture returned HTTP 422 before the answer.',
      evidence: [cmd.stdout.path, cmd.stderr.path],
      sourceDigests: { [path.relative(ctx.project, path.join(fixed.preparedRoot, support))]: fixed.inputDigests[support], ...imported },
    }));
    suite.success(dispatch('record', textId, ['--entry', path.join(ctx.base, 'provider-blocked.json')]), 'record physical 422');
    const observation = pin(leafDir, 'observation.json');
    const providerReader = extension?.providerReader ?? current;
    const nextFiles = { ...finalFiles, ...correctedFiles, [reader]: readerSource(sha(providerReader)) };
    const corrected = { ...fixed, ...stage('provider', nextFiles) };
    const roles = Object.fromEntries(Object.entries({ verification: verifiedModule, peer: peerModule, errorCapture: support })
      .map(([name, file]) => [name, edit(fixed, corrected, file)]));
    const changes = Object.fromEntries(Object.values(roles).map(({ path: file, beforeSha256, afterSha256 }) =>
      [file, { beforeSha256, afterSha256 }]));
    const patch = writeLeaf('provider.patch', fs.readFileSync(path.join(directory, 'provider-verification-setup.patch')));
    const review = writeLeaf('provider-review.json', JSON.stringify({ kind: 'kbd.provider-fixture-review/v1', originalGrantSha256: textId,
      failedGateId: third.gate.gateId, providerId: 'openai', modelId: model, outcome: 'approved', patchSha256: patch.sha256,
      observationSha256: observation.sha256, changes }));
    const payload = { kind: 'kbd.focused-provider-fixture-recovery/v1', rootGrantSha256: originalId, originalGrantSha256: textId,
      failedGateId: third.gate.gateId, failedReceiptSha256: hash(canonical(third.gate)), membershipSha256,
      bindingRevision: binding.bindingRevision, fixtureEnv: 'FIXTURE_SET', predecessorAttempt: third.attempt,
      settlement: third.settlement, correctedGrant: corrected,
      providerSetup: { providerId: 'openai', modelId: model, ...roles, review, patch },
      reader: { ...edit(fixed, corrected, reader), previousCliSha256: sha(textReader), qualifiedCliSha256: sha(providerReader) } };
    selectCandidate(providerReader);
    const before = ctx.inspect();
    assert.deepEqual(Object.keys(before.focusedGrants).sort(), [originalId, diagId, textId].sort());
    assert.equal(launches().length, 3);
    if (!extension && mode === 'denied') {
      function reject(label, modify, pattern) {
        const bad = structuredClone(payload);
        modify(bad);
        deny(label, recover(bad, label), pattern);
      }
      reject('wrong-root', p => { p.rootGrantSha256 = diagId; }, /descend|lineage|root/i);
      reject('wrong-receipt', p => { p.failedReceiptSha256 = first.attempt.sha256; }, /gate|receipt|fail/i);
      reject('unreviewed-peer', p => { p.providerSetup.peer.afterSha256 = p.correctedGrant.inputDigests[peerModule] = 'a'.repeat(64); },
        /review|digest|source|input|pin/i);
      reject('altered-oracle', p => { p.correctedGrant.inputDigests[oracle] = hash('unconditional acceptance'); }, /immutable|input|edit/i);
      // A signed review with consistent hashes must not be able to hide a weakened product assertion
      // in the same helper as the legitimate error-body correction.
      const helper = path.join(corrected.preparedRoot, support), good = fs.readFileSync(helper, 'utf8');
      const weakened = good.replace("assert.equal(matches.length, 1,", "assert.notEqual(matches.length, -1,");
      assert.notEqual(weakened, good);
      fs.writeFileSync(helper, weakened);
      try {
        const badPayload = structuredClone(payload);
        const tampered = hash(weakened);
        badPayload.correctedGrant.inputDigests[support] = badPayload.providerSetup.errorCapture.afterSha256 = tampered;
        const alteredPatch = writeLeaf('altered-provider.patch',
          reviewedPatch(fixed.preparedRoot, corrected.preparedRoot, Object.keys(changes)));
        const alteredReview = load(path.join(ctx.project, review.path));
        alteredReview.changes[support].afterSha256 = tampered;
        alteredReview.patchSha256 = alteredPatch.sha256;
        badPayload.providerSetup.patch = alteredPatch;
        badPayload.providerSetup.review = writeLeaf('altered-review.json', JSON.stringify(alteredReview));
        deny('reviewed-weakened-assertion', recover(badPayload, 'reviewed-weakened-assertion'),
          /provider fixture correction changed bytes outside its approved setup transformation/);
      } finally { fs.writeFileSync(helper, good); }
      const carry = path.join(ctx.project, observation.path), bytes = fs.readFileSync(carry);
      fs.appendFileSync(carry, '\n');
      try { deny('changed-blocked-observation', recover(payload, 'changed-observation'), /digest|hash|changed|pin|match/i); }
      finally { fs.writeFileSync(carry, bytes); }
      assert.deepEqual(ctx.inspect().focusedGrants, before.focusedGrants);
      assert.equal(launches().length, 3);
    }
    summary.operation = 'admit reviewed provider fixture';
    const signed = ctx.sign(payload, 'provider-reviewed');
    const admission = () => ctx.cli(['validation', 'recover-focus', '--authorization', signed.authorization, '--signature', signed.signature]);
    const id = JSON.parse(suite.success(admission(), 'admit reviewed provider repair')).grantSha256;
    assert.equal(id, hash(canonical(payload)));
    if (extension) {
      const fourth = spend(id, 4, extension.failure);
      return extension.continue({ctx, suite, current, providerReader, corrected, correctedFiles: nextFiles, id,
        originalId, diagId, textId, first, second, third, fourth, membershipSha256, binding, reader, sha, stage,
        edit, ledger, dispatch, deny, recover, launches, checkArchive, selectCandidate, retain, spend, summary, imported,
        preserved: [observation, patch, review]});
    }
    const gate = i => ctx.cli(['gate', 'run', '--kind', 'integration', '--scope', 'focused:' + id + ':' + i, '--', ...corrected.steps[i].argv]);
    deny('early-control', gate(1), /predecessor/);
    deny('spent-admission', admission(), /spent|incompatible|lineage|already/i);
    assert.equal(launches().length, 3);
    summary.operation = 'one corrected dispatch';
    suite.success(dispatch('run', id), 'record provider fixture packet');
    const after = ctx.inspect();
    const receipt = (state, grant, i) => state.latestGateReceipts['integration:focused:' + grant + ':' + i];
    const last = receipt(after, id, 0), control = receipt(after, id, 1);
    assert.equal(after.focusedGrants[id].recoveredFrom, textId);
    assert.equal(last.gateId, after.focusedGrants[id].starts[0]);
    const records = load(path.join(ledger(id), 'attempt.json')).commands;
    assert.equal(records[0].gateId, last.gateId);
    if (mode === 'accepted') {
      assert.deepEqual([last.outcome, control.outcome, records.length], ['passed', 'passed', 2]);
      assert.equal(control.gateId, after.focusedGrants[id].starts[1]);
      assert.equal(records[1].gateId, control.gateId);
      assert.ok(last.sourceRevision < control.sourceRevision);
      deny('spent-control', gate(1), /spent/);
    } else {
      assert.deepEqual([last.outcome, control, records.length], ['failed', undefined, 1]);
      assert.deepEqual(Object.keys(after.focusedGrants[id].starts), ['0']);
      const captured = fs.readFileSync(path.join(ledger(id), records[0].stderr.path), 'utf8');
      assert.ok(captured.includes('Knowledge chat HTTP 422 response body: "model_not_verified"'));
      assert.ok(captured.includes('Error: ' + failure));
      deny('control-after-failed-case', gate(1), /predecessor/);
    }
    deny('spent-case', gate(0), /spent/);
    assert.deepEqual(after.validationFreeze, before.validationFreeze);
    assert.equal(after.membershipSha256, membershipSha256);
    assert.deepEqual(after.activeGates, {});
    for (const grant of [originalId, diagId, textId]) {
      assert.deepEqual(after.focusedGrants[grant], before.focusedGrants[grant]);
      assert.deepEqual(receipt(after, grant, 0), receipt(before, grant, 0));
      assert.equal(receipt(after, grant, 1), undefined);
    }
    const preserved = [first, second, third].flatMap(row => [row.attempt, row.settlement]).concat(observation, patch, review);
    for (const { path: file, sha256 } of preserved) assert.equal(sha(path.join(ctx.project, file)), sha256);
    for (const [file, sha256] of Object.entries(imported)) assert.equal(sha(path.join(ctx.project, file)), sha256);
    checkArchive();
    const ended = launches();
    assert.deepEqual(ended.map(row => row.step), ['case', 'case', 'case', 'case', ...(mode === 'accepted' ? ['control'] : [])]);
    for (const row of ended.slice(3)) assert.equal(row.cwd, corrected.preparedRoot);
    for (const row of ended) assert.throws(() => process.kill(row.pid, 0), { code: 'ESRCH' });
    summary.receipts.push(last, ...(control ? [control] : []));
    summary.starts = ended.map(({ step, pid }) => ({ step, pid }));
    summary.operation = 'complete';
    console.log(JSON.stringify({ ...summary, verdict: 'PASS', originalId, diagId, textId, id, membershipSha256,
      baselineSha256: previousDigest, qualifiedCliSha256: sha(current), preserved, sourceObservationSha256: imported[
        path.join('retained-uar-observations', 'observation.json')] }));
  },
});
}

if (standalone) await runProviderFixtureLineage();
