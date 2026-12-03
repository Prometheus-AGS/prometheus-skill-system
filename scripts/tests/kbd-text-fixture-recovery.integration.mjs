#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const {
  values: { binary, mode },
} = parseArgs({ options: { binary: { type: 'string' }, mode: { type: 'string' } } });
assert.ok(binary && ['accepted', 'denied'].includes(mode), 'requires --binary PATH --mode accepted|denied');
const current = fs.realpathSync(binary);
const previous = fs.realpathSync(
  process.env.KBD_TEXT_FIXTURE_PREDECESSOR ??
    path.join(os.homedir(), '.local/bin/prometheus.before-text-fixture-51a63849'),
);
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-text-fixture-')));
const bin = path.join(scratch, 'bin');
const cli = path.join(bin, 'prometheus');
const suite = proofSuite({ root, scratch, binary: cli });
const scenario = 'TEXT-FIXTURE-01';
const fixture = 'target/packets/fixture-set.json';
const launcher = 'scripts/packet.launch.mjs';
const support = 'scripts/support/packet-venue-inputs.mjs';
const reader = 'scripts/support/packet-reader.mjs';
const text = 'Launch day is 2026-10-01.';
const fixtureId = 'K01/doc/1';
const message = 'Independent vector row disagrees with the indexed upload';
const summary = { mode, operation: 'setup', refusals: [], receipts: [], starts: [] };
const sha = (file) => suite.hash(fs.readFileSync(file));
const load = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
const flags = (signed) => ['--authorization', signed.authorization, '--signature', signed.signature];
const digests = (files) =>
  Object.fromEntries(Object.entries(files).map(([key, value]) => [key, suite.hash(value)]));
const receipt = (state, id, index) => state.latestGateReceipts['integration:focused:' + id + ':' + index];

// These are disposable workers of the real native validation service. Their
// physical start counts and process output establish KBD behavior only.
const initial = `import assert from 'node:assert/strict';
export async function prepare(api, text) {
  const created = await api('/api/knowledge', 'POST', { name: 'fixture',
    config: { chunk_strategy: 'fixed', chunk_size: 512, retrieval_top_k: 2 } });
  return { config: created.config, upload: new Blob([text], { type: 'text/plain' }) };
}
export function verify(searchResult, { fixtureId, text, job }) {
  assert.ok(searchResult.content === text && searchResult.metadata.ingestion_generation === job.generation
    && searchResult.metadata.index === 0, '${message}');
}
`;
const diagnosed = initial.replace(
  "'" + message + "'",
  '`' +
    message +
    "; ${fixtureId}: ${searchResult.content !== text ? 'content' : searchResult.metadata.ingestion_generation !== job.generation ? 'ingestion_generation' : searchResult.metadata.index !== 0 ? 'index' : ''}`",
);
const corrected = diagnosed.replace(
  'config: { chunk_strategy:',
  "config: { file_processor: 'local', chunk_strategy:",
);
const readerSource = (digest) => `import { strictEqual as equal } from 'node:assert';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
export function inspect(executable, project) {
  equal(hash(readFileSync(executable)), '${digest}', 'The qualified verifier changed');
  return JSON.parse(execFileSync(executable, ['kbd', '--path', project, 'validation', 'inspect'], { encoding: 'utf8' }));
}
`;
const worker = String.raw`import assert from 'node:assert/strict';
import fs from 'node:fs';
import { prepare, verify } from './support/packet-venue-inputs.mjs';
import { inspect } from './support/packet-reader.mjs';
const step = process.argv[2];
fs.appendFileSync(process.env.STARTS, JSON.stringify({ step, cwd: process.cwd(), pid: process.pid }) + '\n');
const config = JSON.parse(fs.readFileSync(process.env.FIXTURE_SET));
const state = inspect(process.env.READER, process.env.PROJECT);
assert.equal(state.membershipSha256, config.membershipSha256);
const [active] = Object.values(state.activeGates);
assert.ok(active?.scope.endsWith(step === 'case' ? ':0' : ':1'));
const api = async (route, method, request) => {
  assert.deepEqual([route, method], ['/api/knowledge', 'POST']);
  fs.writeFileSync('reports/kb-config.json', JSON.stringify(request), { flag: 'wx' });
  return JSON.parse(fs.readFileSync('reports/kb-config.json'));
};
try {
  if (step === 'case') {
    const { config: kb, upload } = await prepare(api, config.source.text);
    const raw = await upload.text();
    const row = { content: kb.file_processor === 'local' ? raw : raw + '\n',
      metadata: { ingestion_generation: 7, index: config.index } };
    fs.writeFileSync('reports/search.json', JSON.stringify(row), { flag: 'wx' });
    verify(JSON.parse(fs.readFileSync('reports/search.json')), config.source);
    console.log('Corrected case preserved the text');
  } else {
    assert.equal(step, 'control');
    const caseScope = active.scope.slice(0, -1) + '0';
    assert.equal(state.latestGateReceipts['integration:' + caseScope].outcome, 'passed');
    const row = JSON.parse(fs.readFileSync('reports/search.json'));
    verify(row, config.source);
    assert.throws(() => verify({ ...row, content: row.content + '\n' }, config.source),
      error => error.message.endsWith(config.source.fixtureId + ': content'));
    console.log('Dependent control consumed the passing case and rejected altered text');
  }
} catch (error) {
  console.error('Error: ' + error.message);
  process.exitCode = 1;
}
`;

function write(base, name, bytes) {
  const file = path.join(base, name);
  fs.mkdirSync(path.dirname(file), { mode: 0o700, recursive: true });
  fs.writeFileSync(file, bytes, { flag: 'wx', mode: 0o600 });
}

function inventory(directory) {
  const entries = fs.readdirSync(directory, { withFileTypes: true });
  return Object.fromEntries(
    entries.map((entry) => {
      assert.ok(entry.isFile(), 'Unexpected evidence entry: ' + entry.name);
      return [entry.name, sha(path.join(directory, entry.name))];
    }),
  );
}

function bindLink(link, target) {
  if (fs.lstatSync(link, { throwIfNoEntry: false })) fs.unlinkSync(link);
  fs.symlinkSync(target, link);
}

function retainFailure(ctx, directory, id, gate, start, expected) {
  const pin = (name) => ({
    path: path.relative(ctx.project, path.join(directory, name)),
    sha256: sha(path.join(directory, name)),
  });
  const retain = (name, value) => {
    write(directory, name, JSON.stringify(value) + '\n');
    return pin(name);
  };
  const attempt = pin('attempt.json');
  const body = load(path.join(directory, 'attempt.json'));
  assert.equal(body.commands.length, 1);
  const [record] = body.commands;
  assert.deepEqual([record.gateId, record.exitCode, record.outcome], [gate.gateId, 1, 'failed']);
  for (const capture of [record.stdout, record.stderr]) assert.equal(pin(capture.path).sha256, capture.sha256);
  const stderr = fs.readFileSync(path.join(directory, record.stderr.path), 'utf8');
  assert.ok(
    stderr.split('\n').some((line) => line === 'Error: ' + expected),
    stderr,
  );
  assert.equal(start.step, 'case');
  assert.throws(() => process.kill(start.pid, 0), { code: 'ESRCH' });
  const resourceId = 'process-' + start.pid;
  const resources = [
    {
      resourceId,
      observed: 'retired',
      evidence: retain('host-observation.json', {
        resourceId,
        pid: start.pid,
        probe: 'ESRCH',
        observed: 'retired',
      }),
    },
  ];
  const lineage = { originalGrantSha256: id, failedGateId: gate.gateId, predecessorAttemptSha256: attempt.sha256 };
  const independentReview = retain('inventory.json', {
    kind: 'kbd.independent-resource-inventory/v1',
    ...lineage,
    resources,
  });
  const disposition = retain('disposition.json', {
    kind: 'kbd.resource-disposition/v1',
    ...lineage,
    resources: [{ resourceId, decision: 'retired' }],
  });
  const settlement = retain('settlement.json', {
    kind: 'kbd.independent-resource-settlement/v1',
    ...lineage,
    resources,
    independentReview,
    disposition,
  });
  return { attempt, settlement };
}

async function qualify(extension) {
  const textReader = extension?.textReader ?? current;
  const makeReader = extension?.readerSource ?? readerSource;
  const boundSupport = extension?.support ?? support;
  const boundLauncher = extension?.launcher ?? launcher;
  const boundReader = extension?.reader ?? reader;
  assert.equal(sha(previous), '51a6384981d78671949c3b6a90360f036f085da3277d3f92082514ee84b0d268');
  fs.mkdirSync(bin, { mode: 0o700 });
  fs.symlinkSync(suite.node, path.join(bin, 'node'));
  bindLink(cli, previous);
  const safePath = [bin, '/usr/bin', '/bin', '/usr/sbin', '/sbin'].join(path.delimiter);
  process.env.PATH = safePath;
  const ctx = suite.make(mode);
  ctx.env.PATH = safePath;
  const commands = [
    ['case', 'scenario'],
    ['control', 'negativeControl'],
  ].map(([id, kind]) => ({
    id,
    kind,
    scenarioIds: [scenario],
    argv: [
      suite.node,
      boundLauncher,
      id,
      '--format',
      'json:reports/' + id + '.json',
      '--format',
      'message:reports/' + id + '.ndjson',
    ],
  }));
  for (const [resource, args] of [
    ['change', ['--id', 'C1']],
    ['task', ['--change', 'C1', '--id', 'T1']],
  ]) {
    suite.success(
      ctx.cli([
        resource,
        'transition',
        '--phase',
        ctx.phase,
        '--command-id',
        'start-' + resource,
        ...args,
        '--status',
        'in-progress',
      ]),
      'start ' + resource,
    );
  }
  const contract = ctx.contract({ scenarios: [ctx.scenario(scenario, 'C1/T1', 'control')], commands: [...commands, ...(extension?.buildCommands ?? [])] });
  const contractFile = path.join(ctx.phaseDir, 'adopted-contract.json');
  fs.writeFileSync(contractFile, JSON.stringify(contract, null, 2) + '\n');
  suite.success(
    await ctx.start('/bin/bash', [
      path.join(ctx.surface.scripts, 'kbd-contract-adopt.sh'),
      path.relative(ctx.project, contractFile),
    ]).result,
    'adopt disposable contract',
  );
  summary.operation = 'inspect disposable binding';
  const { binding } = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  suite.success(
    ctx.cli([
      'validation',
      'freeze',
      '--membership-sha256',
      membershipSha256,
      '--reason',
      'Qualify one bounded three-grant lineage on unchanged signed work.',
    ]),
    'freeze',
  );
  const ledger = (id) => path.join(ctx.phaseDir, 'evidence/items', scenario, 'focused-' + id);
  const startsPath = path.join(ctx.base, 'starts.ndjson');
  const launches = () =>
    fs.existsSync(startsPath)
      ? fs
          .readFileSync(startsPath, 'utf8')
          .trim()
          .split('\n')
          .map((line) => JSON.parse(line))
      : [];
  const dispatch = (action, id, extra = []) =>
    ctx.command(suite.node, [
      path.join(root, 'shared/scripts/kbd-item-run.mjs'),
      action,
      '--phase',
      ctx.phase,
      '--item',
      scenario,
      '--project',
      ctx.project,
      ...(action === 'run' ? ['--grant', id] : ['--attempt', id]),
      ...extra,
    ]);
  const forward = '#!/bin/sh\nexec "$ORIGINAL_READER" "$@"\n';
  write(ctx.base, 'original-reader', forward);
  fs.chmodSync(path.join(ctx.base, 'original-reader'), 0o700);
  const workerReader = path.join(ctx.base, 'active-reader');
  bindLink(workerReader, path.join(ctx.base, 'original-reader'));
  const env = {
    ...ctx.env,
    PROJECT: ctx.project,
    FIXTURE_SET: fixture,
    STARTS: startsPath,
    READER: workerReader,
    ORIGINAL_READER: previous,
  };
  const extra = extension?.prepare?.({ctx, binding, membershipSha256, commands}) ?? {};
  const baseFiles = {
    ...extra.files,
    ...extension?.files,
    [boundLauncher]: extension?.worker ?? worker,
    [fixture]: JSON.stringify({
      membershipSha256,
      source: { fixtureId, text, job: { generation: 7 } },
      index: extension || mode === 'accepted' ? 0 : 1,
      ...extension?.fixture,
      ...extra.fixture,
    }),
    [boundSupport]: extension?.initial ?? initial,
    [boundReader]: makeReader(suite.hash(forward)),
  };
  function stage(name, files) {
    const preparedRoot = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, name + '-')));
    for (const [file, bytes] of Object.entries(files)) write(preparedRoot, file, bytes);
    if (name !== 'diagnostic') fs.mkdirSync(path.join(preparedRoot, 'reports'), { mode: 0o700 });
    return { preparedRoot, nonce: name, inputDigests: digests(files) };
  }
  const grant = {
    kind: 'kbd.focused-grant/v1',
    projectId,
    runId,
    phaseId: ctx.phase,
    planRevision,
    contractDigest: binding.contractDigest,
    scenarioId: scenario,
    scenarioDigest: binding.scenarioDigests[scenario],
    ownerChange: 'C1',
    ownerTask: 'T1',
    approver: suite.operator,
    ...stage('original', baseFiles),
    steps: commands.map(({ id, argv }) => ({
      commandRef: id,
      argv,
      cwd: '.',
      executablePath: suite.node,
      executableSha256: sha(suite.node),
      env,
    })),
  };
  const recover = (payload, name) => ctx.cli(['validation', 'recover-focus', ...flags(ctx.sign(payload, name))]);
  const edit = (from, to, file) => ({
    path: file,
    beforeSha256: from.inputDigests[file],
    afterSha256: to.inputDigests[file],
  });
  function spend(id, physical, expected) {
    summary.operation = 'capture failure ' + physical;
    suite.success(dispatch('run', id, physical === 2 ? ['--resume-zero-start'] : []), 'record native failure');
    const state = ctx.inspect(),
      gate = receipt(state, id, 0);
    assert.equal(gate?.outcome, 'failed');
    assert.equal(state.focusedGrants[id].starts[0], gate.gateId);
    assert.deepEqual(
      [gate.kind, gate.scope, gate.phaseId, gate.exitCode],
      ['integration', 'focused:' + id + ':0', ctx.phase, 1],
    );
    assert.equal(receipt(state, id, 1), undefined);
    const starts = launches();
    assert.equal(starts.length, physical);
    assert.equal(starts.at(-1).cwd, state.focusedGrants[id].manifest.preparedRoot);
    summary.receipts.push(gate);
    summary.starts = starts.map(({ step, pid }) => ({ step, pid }));
    return { gate, ...retainFailure(ctx, ledger(id), id, gate, starts.at(-1), expected) };
  }
  const originalId = ctx.json(['validation', 'authorize-focus', ...flags(ctx.sign(grant, 'original'))]).grantSha256;
  const first = spend(originalId, 1, message);
  const diagFiles = { ...baseFiles, [boundSupport]: extension?.diagnosed ?? diagnosed, [boundReader]: makeReader(sha(previous)) };
  const diag = { ...grant, ...stage('diagnostic', diagFiles) };
  const fromFailed = (parentId, evidence, next, prior) => ({
    originalGrantSha256: parentId,
    failedGateId: evidence.gate.gateId,
    failedReceiptSha256: suite.hash(canonical(evidence.gate)),
    membershipSha256,
    bindingRevision: binding.bindingRevision,
    fixtureEnv: 'FIXTURE_SET',
    diagnostic: { ...edit(prior, next, boundSupport), fixtureIdIdentifier: 'fixtureId' },
    predecessorAttempt: evidence.attempt,
    settlement: evidence.settlement,
    correctedGrant: next,
  });
  const diagnosticator = {
    kind: 'kbd.focused-pinned-fixture-continuation/v1',
    ...fromFailed(originalId, first, diag, grant),
    reader: {
      ...edit(grant, diag, boundReader),
      previousCliSha256: suite.hash(forward),
      qualifiedCliSha256: sha(previous),
    },
  };
  bindLink(workerReader, previous);
  summary.operation = 'admit diagnostic';
  const diagId = JSON.parse(suite.success(recover(diagnosticator, 'diagnostic'), 'admit diagnostic')).grantSha256;

  // As on the release host, the diagnostic's first invocation misses the signed
  // report parent, produces zero starts and is archived before its physical failure.
  summary.operation = 'record zero-start diagnostic';
  suite.success(dispatch('run', diagId), 'record missing report parent');
  assert.deepEqual(ctx.inspect().focusedGrants[diagId].starts, {});
  assert.equal(launches().length, 1);
  const dir = ledger(diagId),
    reportProof = path.join(dir, 'report-directory-preflight.json');
  assert.equal(fs.existsSync(path.join(diag.preparedRoot, 'reports')), false);
  fs.mkdirSync(path.join(diag.preparedRoot, 'reports'), { mode: 0o700 });
  write(
    dir,
    'report-directory-preflight.json',
    JSON.stringify({
      absentBefore: true,
      preparedRoot: diag.preparedRoot,
      createdDirectory: 'reports',
      permissions: '0o700',
      reportFilesAbsent: commands.flatMap((cmd) =>
        cmd.argv.filter((_, i) => cmd.argv[i - 1] === '--format').map((arg) => arg.slice(arg.indexOf(':') + 1)),
      ),
      productStarts: 0,
    }) + '\n',
  );
  const firstInvocation = load(path.join(dir, 'attempt.json'));
  const sources = [path.join(dir, 'attempt.json'), reportProof, path.join(diag.preparedRoot, boundLauncher)];
  const entryPath = path.join(ctx.base, 'blocked.json');
  write(
    ctx.base,
    'blocked.json',
    JSON.stringify({
      status: 'BLOCKED',
      attempted: 'The production item runner requested the diagnostic.',
      observed: 'The signed report parent was missing before any native reservation and has been restored.',
      evidence: firstInvocation.commands.flatMap((cmd) => [cmd.stdout.path, cmd.stderr.path]),
      sourceDigests: Object.fromEntries(sources.map((file) => [path.relative(ctx.project, file), sha(file)])),
    }),
  );
  suite.success(dispatch('record', diagId, ['--entry', entryPath]), 'record blocked preflight');
  const originalFiles = inventory(dir);
  for (const name of [
    'attempt.json',
    'observation.json',
    'stdout-case.txt',
    'stderr-case.txt',
    'report-directory-preflight.json',
  ]) {
    assert.ok(Object.hasOwn(originalFiles, name), 'Missing pre-resume evidence: ' + name);
  }
  const beforeResume = ctx.inspect();
  const expectedClaim = {
    directory: 'zero-start-original',
    files: originalFiles,
    grantSha256: diagId,
    journalRevision: beforeResume.revision,
    membershipSha256,
  };
  function checkArchive() {
    assert.deepEqual(load(path.join(dir, '.zero-start-resume-claim')), expectedClaim);
    assert.deepEqual(inventory(path.join(dir, 'zero-start-original')), originalFiles);
  }
  summary.operation = 'resume diagnostic';
  const second = spend(diagId, 2, message + '; ' + fixtureId + ': content');
  checkArchive();
  const before = ctx.inspect();
  const finalFiles = { ...diagFiles, [boundSupport]: extension?.corrected ?? corrected, [boundReader]: makeReader(sha(textReader)) };
  const fixed = { ...diag, ...stage('corrected', finalFiles) };
  const recovery = {
    kind: 'kbd.focused-text-fixture-recovery/v1',
    rootGrantSha256: originalId,
    diagnosedFixtureId: fixtureId,
    ...fromFailed(diagId, second, fixed, diag),
    reader: { ...edit(diag, fixed, boundReader), previousCliSha256: sha(previous), qualifiedCliSha256: sha(textReader) },
  };
  bindLink(cli, textReader);
  bindLink(workerReader, textReader);
  assert.deepEqual(ctx.inspect().latestGateReceipts, before.latestGateReceipts);
  const deny = (name, result, pattern) => {
    summary.operation = name;
    suite.refuse(result, pattern, name);
    summary.refusals.push(name);
  };
  if (extension) {
    const id = JSON.parse(suite.success(recover(recovery, 'text-recovery'), 'admit text recovery')).grantSha256;
    const third = spend(id, 3, extension.failure);
    return extension.continue({
      mode, ctx, suite, current, textReader, fixed, finalFiles, originalId, diagId, textId: id,
      first, second, third, membershipSha256, binding, support: boundSupport, reader: boundReader, fixture, sha, stage,
      edit, spend, ledger, dispatch, deny, recover, launches, checkArchive, summary,
      selectCandidate: (binary = current) => { bindLink(cli, binary); bindLink(workerReader, binary); },
      readerSource: makeReader, retain: write,
    });
  }
  if (mode === 'denied') {
    const reject = (label, mutate, pattern) => {
      const changed = structuredClone(recovery);
      mutate(changed);
      deny(label, recover(changed, label), pattern);
    };
    reject(
      'wrong-root',
      (r) => {
        r.rootGrantSha256 = '0'.repeat(64);
      },
      /predecessor|lineage|original/i,
    );
    reject(
      'other-document',
      (r) => {
        r.diagnosedFixtureId = 'K01/doc/2';
      },
      /diagnostic|content comparison/i,
    );
    reject(
      'changed-executable',
      (r) => {
        r.correctedGrant.steps[0].executableSha256 = 'a'.repeat(64);
      },
      /immutable|executable/i,
    );
    reject(
      'missing-settlement',
      (r) => {
        delete r.settlement;
      },
      /invalid.*manifest/i,
    );
    for (const [file, key, bad, pattern] of [
      [
        support,
        'diagnostic',
        corrected.replace('metadata.index === 0', 'metadata.index >= 0'),
        /only select|correction/i,
      ],
      [reader, 'reader', finalFiles[reader] + '\nexport const altered = true;\n', /only the checked verifier/i],
    ]) {
      const dest = path.join(fixed.preparedRoot, file);
      fs.writeFileSync(dest, bad);
      try {
        reject(
          'changed-' + key,
          (r) => {
            r.correctedGrant.inputDigests[file] = r[key].afterSha256 = suite.hash(bad);
          },
          pattern,
        );
      } finally {
        fs.writeFileSync(dest, finalFiles[file]);
      }
    }
    assert.equal(launches().length, 2);
    assert.deepEqual(ctx.inspect().focusedGrants, before.focusedGrants);
  }
  summary.operation = 'admit corrected setup';
  const signed = ctx.sign(recovery, 'final');
  const admission = () => ctx.cli(['validation', 'recover-focus', ...flags(signed)]);
  const id = JSON.parse(suite.success(admission(), 'admit corrected fixture')).grantSha256;
  const gate = (index) =>
    ctx.cli([
      'gate',
      'run',
      '--kind',
      'integration',
      '--scope',
      'focused:' + id + ':' + index,
      '--',
      ...fixed.steps[index].argv,
    ]);
  deny('early-control', gate(1), /predecessor/);
  deny('repeated-admission', admission(), /spent|incompatible/);
  assert.equal(launches().length, 2);
  summary.operation = 'run corrected packet';
  suite.success(dispatch('run', id), 'record corrected packet');
  const after = ctx.inspect(),
    last = receipt(after, id, 0),
    control = receipt(after, id, 1);
  assert.equal(id, suite.hash(canonical(recovery)));
  assert.equal(after.focusedGrants[id].recoveredFrom, diagId);
  assert.equal(after.focusedGrants[id].starts[0], last.gateId);
  assert.deepEqual(
    [last.kind, last.scope, last.phaseId, last.exitCode],
    ['integration', 'focused:' + id + ':0', ctx.phase, mode === 'accepted' ? 0 : 1],
  );
  assert.deepEqual(after.validationFreeze, before.validationFreeze);
  assert.equal(after.membershipSha256, membershipSha256);
  assert.deepEqual(after.activeGates, {});
  for (const parent of [originalId, diagId]) {
    assert.deepEqual(after.focusedGrants[parent], before.focusedGrants[parent]);
    assert.deepEqual(receipt(after, parent, 0), receipt(before, parent, 0));
    assert.equal(receipt(after, parent, 1), undefined);
  }
  for (const pin of [first.attempt, first.settlement, second.attempt, second.settlement])
    assert.equal(sha(path.join(ctx.project, pin.path)), pin.sha256);
  checkArchive();
  const records = load(path.join(ledger(id), 'attempt.json')).commands;
  if (mode === 'accepted') {
    assert.deepEqual([last.outcome, control.outcome], ['passed', 'passed']);
    assert.equal(after.focusedGrants[id].starts[1], control.gateId);
    assert.deepEqual(
      [control.kind, control.scope, control.phaseId, control.exitCode],
      ['integration', 'focused:' + id + ':1', ctx.phase, 0],
    );
    assert.ok(last.sourceRevision < control.sourceRevision);
    assert.deepEqual(
      records.map((r) => r.gateId),
      [last.gateId, control.gateId],
    );
    assert.match(
      fs.readFileSync(path.join(ledger(id), records[1].stdout.path), 'utf8'),
      /consumed the passing case/,
    );
    deny('spent-control', gate(1), /spent/);
  } else {
    assert.equal(last.outcome, 'failed');
    assert.equal(control, undefined);
    assert.deepEqual(Object.keys(after.focusedGrants[id].starts), ['0']);
    assert.equal(records.length, 1);
    assert.ok(
      fs
        .readFileSync(path.join(ledger(id), records[0].stderr.path), 'utf8')
        .includes(message + '; ' + fixtureId + ': index'),
    );
    deny('control-after-failed-case', gate(1), /predecessor/);
  }
  deny('spent-case', gate(0), /spent/);
  const ended = launches();
  assert.deepEqual(
    ended.map((e) => [e.step, e.cwd]),
    [
      ['case', grant.preparedRoot],
      ['case', diag.preparedRoot],
      ['case', fixed.preparedRoot],
      ...(mode === 'accepted' ? [['control', fixed.preparedRoot]] : []),
    ],
  );
  for (const e of ended) assert.throws(() => process.kill(e.pid, 0), { code: 'ESRCH' });
  summary.starts = ended.map(({ step, pid }) => ({ step, pid }));
  summary.receipts.push(last, ...(control ? [control] : []));
  summary.operation = 'complete';
  console.log(
    JSON.stringify({
      ...summary,
      verdict: 'PASS',
      baselineSha256: sha(previous),
      qualifiedCliSha256: sha(current),
      originalId,
      diagId,
      id,
      membershipSha256,
      preserved: [first.attempt, first.settlement, second.attempt, second.settlement],
      archivedFiles: Object.keys(originalFiles).length,
    }),
  );
}

export async function runTextFixtureLineage(extension) {
  try {
    await qualify(extension);
  } catch (error) {
    const marks = path.join(scratch, mode, 'starts.ndjson');
    if (fs.existsSync(marks)) {
      summary.starts = fs
        .readFileSync(marks, 'utf8')
        .trim()
        .split('\n')
        .filter(Boolean)
        .flatMap((line) => {
          try {
            const { step, pid } = JSON.parse(line);
            return [{ step, pid }];
          } catch {
            return [];
          }
        });
    }
    const bounded = String(error.message)
      .split('\n')
      .filter((line) => line.startsWith('Error:') || line.startsWith('REFUSED') || line.startsWith('AssertionError'))
      .slice(0, 4)
      .map((line) => line.slice(0, 240));
    const first = String(error.message).split('\n')[0].slice(0, 300);
    console.error(
      JSON.stringify({
        ...summary,
        verdict: 'FAIL',
        message: first,
        details: bounded,
        location: error.stack
          ?.split('\n')
          .find((line) => line.includes('at ') && line.includes('kbd-text-fixture-recovery.integration.mjs'))
          ?.trim(),
      }),
    );
    process.exitCode = 1;
  } finally {
    await suite.cleanup();
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

if (fileURLToPath(import.meta.url) === fs.realpathSync(process.argv[1])) await runTextFixtureLineage();
