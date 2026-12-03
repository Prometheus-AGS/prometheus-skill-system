#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values: { binary: supplied, mode } } = parseArgs({
  options: { binary: { type: 'string' }, mode: { type: 'string' } },
});
assert.ok(supplied && ['accepted', 'denied'].includes(mode), 'requires --mode accepted|denied --binary PATH');
const binary = fs.realpathSync(supplied);
const source = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-partial-case-')));
const suite = proofSuite({ root: source, binary, scratch });
const scenario = 'PARTIAL-CASE-001';
const priorOutput = 'target/mac-pass.json';
const carriedOutput = 'retained/mac-pass.json';
const settledOutput = 'target/first-continuation-settled.json';
const retainedSettlement = 'retained/first-continuation-settled.json';
const settlement = '{"fixture":"retired"}\n';
const launch = 'runner.mjs';
const fixture = 'partial-case-001-fixture.json';
const support = ['support/runner-transport.mjs', 'support/runner-case.mjs'];
const unrelated = 'support/other-product.mjs';
const originalSupport = 'export const recovered = false;\n';
const correctedSupport = 'export const recovered = true;\n';
const originalWorker = `import fs from 'node:fs';
if (process.argv[2] !== 'case') process.exit(40);
fs.appendFileSync(process.env.EFFECTS, 'mac\\n');
fs.mkdirSync('target');
fs.writeFileSync('${priorOutput}', fs.readFileSync('product.json'));
process.exit(23);
`;
const firstContinuationWorker = `import assert from 'node:assert/strict';
import fs from 'node:fs';
import { recovered } from './${support[0]}';
assert.ok(recovered);
assert.equal(process.argv[2], 'case');
assert.equal(fs.readFileSync('${carriedOutput}', 'utf8'), fs.readFileSync('product.json', 'utf8'));
fs.appendFileSync(process.env.EFFECTS, 'first-continuation\\n');
fs.mkdirSync('target');
fs.writeFileSync('${settledOutput}', ${JSON.stringify(settlement)});
process.exit(24);
`;
const continuedWorker = `import assert from 'node:assert/strict';
import fs from 'node:fs';
import { recovered as transport } from './${support[0]}';
import { recovered as coordinator } from './${support[1]}';
assert.ok(transport && coordinator);
const setup = JSON.parse(fs.readFileSync('${fixture}', 'utf8'));
assert.equal(setup.candidate, 'fixture-product');
assert.match(setup.continuation.priorCaseGateId, /^[a-f0-9]{64}$/);
assert.equal(fs.readFileSync('${retainedSettlement}', 'utf8'), ${JSON.stringify(settlement)});
const retained = fs.readFileSync('${carriedOutput}', 'utf8');
const product = fs.readFileSync('product.json', 'utf8');
const compare = observed => assert.equal(retained, observed);
compare(product);
if (process.argv[2] === 'case') {
  fs.appendFileSync(process.env.EFFECTS, 'linux\\n');
  fs.writeFileSync('linux-pass.json', product, { flag: 'wx' });
} else {
  assert.equal(process.argv[2], 'control');
  compare(fs.readFileSync('linux-pass.json', 'utf8'));
  assert.throws(() => compare('wrong owner'), { code: 'ERR_ASSERTION' });
  fs.appendFileSync(process.env.EFFECTS, 'control\\n');
}
`;
const fixtureData = { candidate: 'fixture-product', kbd: {
  executable: binary, sha256: suite.hash(fs.readFileSync(binary)),
} };
const originalFixture = JSON.stringify(fixtureData);
const product = '{"owner":"retained"}\n';
const write = (root, name, bytes) => {
  const file = path.join(root, name);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, bytes, { mode: 0o600, flag: 'wx' });
};
const flags = signed => ['--authorization', signed.authorization, '--signature', signed.signature];
const scope = (grant, position) => `focused:${grant}:${position}`;

try {
  const ctx = suite.make(mode);
  const bin = path.join(ctx.base, 'bin');
  fs.mkdirSync(bin);
  fs.symlinkSync(suite.node, path.join(bin, 'node'));
  fs.symlinkSync(binary, path.join(bin, 'prometheus'));
  ctx.env.PATH = bin + path.delimiter + ctx.env.PATH;
  const cli = (args, label) => suite.success(ctx.cli(args), label);
  const transition = (resource, args) => cli([resource, 'transition', '--phase', ctx.phase,
    '--command-id', `start-${resource}`, ...args, '--status', 'in-progress'], `start ${resource}`);
  transition('change', ['--id', 'C1']);
  transition('task', ['--change', 'C1', '--id', 'T1']);
  const commands = [['case', 'scenario'], ['control', 'negativeControl']].map(([id, kind]) => ({
    id, kind, argv: [path.basename(suite.node), launch, id], scenarioIds: [scenario],
  }));
  await ctx.adopt(ctx.contract({ scenarios: [ctx.scenario(scenario, 'C1/T1', 'control')], commands }));
  const { binding } = ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']);
  const { projectId, runId, planRevision, membershipSha256 } = ctx.inspect();
  cli(['validation', 'freeze', '--membership-sha256', membershipSha256, '--reason', 'Keep the original owner.'], 'freeze');
  const effects = path.join(ctx.base, 'effects');
  const original = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'prior-')));
  const next = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'next-')));
  const originalModules = Object.fromEntries([...support, unrelated].map(file => [file, originalSupport]));
  const priorFiles = { [launch]: originalWorker, [fixture]: originalFixture, 'product.json': product, ...originalModules };
  for (const [file, bytes] of Object.entries(priorFiles)) write(original, file, bytes);
  const digestInputs = files => Object.fromEntries(Object.entries(files).map(([file, bytes]) => [file, suite.hash(bytes)]));
  const originalGrant = { kind: 'kbd.focused-grant/v1', projectId, runId, phaseId: ctx.phase, planRevision,
    contractDigest: binding.contractDigest, scenarioId: scenario, scenarioDigest: binding.scenarioDigests[scenario],
    ownerChange: 'C1', ownerTask: 'T1', approver: suite.operator, nonce: 'original', preparedRoot: original,
    inputDigests: digestInputs(priorFiles), steps: commands.map(command => ({
      commandRef: command.id, argv: command.argv, cwd: '.', executablePath: suite.node,
      executableSha256: suite.hash(fs.readFileSync(suite.node)), env: { EFFECTS: effects },
    })),
  };
  const { grantSha256: priorId } = ctx.json(['validation', 'authorize-focus', ...flags(ctx.sign(originalGrant, 'prior'))]);
  const gate = (grant, position) => ctx.cli(['gate', 'run', '--kind', 'integration', '--scope',
    scope(grant, position), '--', ...originalGrant.steps[position].argv]);
  const receipt = (state, id, position) => state.latestGateReceipts[`integration:${scope(id, position)}`];
  suite.refuse(gate(priorId, 0), /gate failed/i, 'original case settles with a failed venue');
  const priorState = ctx.inspect();
  const failed = receipt(priorState, priorId, 0);
  assert.equal(failed.outcome, 'failed');
  assert.equal(failed.exitCode, 23);
  assert.equal(fs.readFileSync(effects, 'utf8'), 'mac\n');
  const correctedFixtureData = { ...fixtureData, continuation: { priorGrantId: priorId, priorCaseGateId: failed.gateId } };
  const correctedFixture = JSON.stringify(correctedFixtureData);
  const correctedModules = Object.fromEntries(support.map(file => [file, correctedSupport]));
  const nextFiles = { ...priorFiles, [launch]: firstContinuationWorker, [fixture]: correctedFixture, ...correctedModules };
  for (const [file, bytes] of Object.entries(nextFiles)) write(next, file, bytes);
  const carried = fs.readFileSync(path.join(original, priorOutput));
  write(next, carriedOutput, carried);
  const carryDigest = suite.hash(carried);
  const correctedGrant = { ...originalGrant, nonce: 'continuation', preparedRoot: next,
    inputDigests: { ...digestInputs(nextFiles), [carriedOutput]: carryDigest } };
  const setupChanges = Object.fromEntries([launch, fixture, ...support].map(file => [file, {
    beforeSha256: originalGrant.inputDigests[file], afterSha256: correctedGrant.inputDigests[file],
  }]));
  const continuation = { kind: 'kbd.focused-partial-case-continuation/v1', originalGrantSha256: priorId,
    failedGateId: failed.gateId, failedReceiptSha256: suite.hash(canonical(failed)), membershipSha256,
    bindingRevision: binding.bindingRevision, fixtureInput: fixture, supportInputs: support, setupChanges, correctedGrant,
    carriedInputs: { [carriedOutput]: { sourcePath: priorOutput, sha256: carryDigest } },
  };
  const recover = signed => ctx.cli(['validation', 'recover-focus', ...flags(signed)]);
  const refusals = [];
  const deny = (name, result, pattern) => {
    suite.refuse(result, pattern, name);
    refusals.push(name);
  };
  if (mode === 'denied') {
    const mutate = (name, update, pattern) => {
      const changed = structuredClone(continuation);
      update(changed);
      deny(name, recover(ctx.sign(changed, name)), pattern);
    };
    mutate('substituted-terminal', value => { value.failedReceiptSha256 = '0'.repeat(64); }, /settled failure/i);
    mutate('changed-command', value => { value.correctedGrant.steps.reverse(); }, /ordered commands/i);
    mutate('changed-product', value => { value.correctedGrant.inputDigests['product.json'] = '0'.repeat(64); }, /immutable inputs/i);
    mutate('undeclared-support', value => {
      value.supportInputs.pop();
      delete value.setupChanges[support[1]];
    }, /immutable inputs/i);
    mutate('unrelated-support', value => {
      value.supportInputs[1] = unrelated;
      value.setupChanges[unrelated] = value.setupChanges[support[1]];
      delete value.setupChanges[support[1]];
    }, /distinct launcher support modules/i);
    mutate('wrong-original-support-hash', value => {
      value.setupChanges[support[0]].beforeSha256 = '0'.repeat(64);
    }, /original input/i);
    const supportedFile = path.join(next, support[0]);
    fs.writeFileSync(supportedFile, originalSupport);
    deny('changed-support-bytes', recover(ctx.sign(continuation, 'changed-support-bytes')), /bytes|digest/i);
    fs.writeFileSync(supportedFile, correctedSupport);
    const fixtureFile = path.join(next, fixture);
    for (const [name, bytes, pattern] of [
      ['malformed-fixture', 'invalid JSON', /fixture|evidence JSON/i],
      ['changed-fixture-candidate', JSON.stringify({ ...correctedFixtureData, candidate: 'other' }), /fixture changed fields/i],
    ]) {
      fs.writeFileSync(fixtureFile, bytes);
      mutate(name, value => {
        value.setupChanges[fixture].afterSha256 = suite.hash(bytes);
        value.correctedGrant.inputDigests[fixture] = suite.hash(bytes);
      }, pattern);
    }
    fs.writeFileSync(fixtureFile, correctedFixture);
    const productFile = path.join(next, 'product.json');
    fs.writeFileSync(productFile, correctedFixture);
    fs.writeFileSync(fixtureFile, originalFixture);
    mutate('substituted-fixture', value => {
      value.fixtureInput = 'product.json';
      value.setupChanges['product.json'] = { beforeSha256: suite.hash(product), afterSha256: suite.hash(correctedFixture) };
      delete value.setupChanges[fixture];
      value.correctedGrant.inputDigests['product.json'] = suite.hash(correctedFixture);
      value.correctedGrant.inputDigests[fixture] = suite.hash(originalFixture);
    }, /fixture path must name the original scenario/i);
    fs.writeFileSync(fixtureFile, correctedFixture);
    fs.writeFileSync(productFile, product);
    const priorPath = path.join(original, priorOutput);
    fs.writeFileSync(priorPath, 'altered');
    deny('changed-carried-source', recover(ctx.sign(continuation, 'changed-carried-source')), /bytes/i);
    fs.writeFileSync(priorPath, carried);
    assert.deepEqual(ctx.inspect().focusedGrants, priorState.focusedGrants);
  }
  const signed = ctx.sign(continuation, 'continuation');
  const admitted = JSON.parse(suite.success(recover(signed), 'admit exact partial case continuation'));
  const id = admitted.grantSha256;
  assert.equal(id, suite.hash(canonical(continuation)));
  assert.equal(ctx.inspect().focusedGrants[id].recoveredFrom, priorId);
  if (mode === 'denied') {
    deny('duplicate-continuation', recover(signed), /spent/i);
    deny('original-case-remains-spent', gate(priorId, 0), /position.*spent/i);
    deny('original-control-stays-blocked', gate(priorId, 1), /predecessor/i);
    deny('control-before-case', gate(id, 1), /predecessor/i);
  }
  suite.refuse(gate(id, 0), /gate failed/i, 'first continuation case settles');
  const firstFailed = receipt(ctx.inspect(), id, 0);
  assert.equal(firstFailed.outcome, 'failed');
  assert.equal(firstFailed.exitCode, 24);
  assert.equal(fs.readFileSync(path.join(next, settledOutput), 'utf8'), settlement);

  const retryRoot = fs.realpathSync(fs.mkdtempSync(path.join(ctx.project, 'retry-')));
  const retryFixture = JSON.stringify({ ...fixtureData, continuation: { priorGrantId: id, priorCaseGateId: firstFailed.gateId } });
  const retryFiles = { ...nextFiles, [launch]: continuedWorker, [fixture]: retryFixture,
    [support[1]]: correctedSupport + '// Keep the durable witness outside owner reads.\n',
    [carriedOutput]: carried, [retainedSettlement]: settlement };
  for (const [file, bytes] of Object.entries(retryFiles)) write(retryRoot, file, bytes);
  const retryGrant = { ...correctedGrant, nonce: 'second-continuation', preparedRoot: retryRoot,
    inputDigests: digestInputs(retryFiles) };
  const retry = { ...continuation, originalGrantSha256: id, rootGrantSha256: priorId, failedGateId: firstFailed.gateId,
    failedReceiptSha256: suite.hash(canonical(firstFailed)), correctedGrant: retryGrant, supportInputs: [support[1]],
    setupChanges: Object.fromEntries([launch, fixture, support[1]].map(file => [file, {
      beforeSha256: correctedGrant.inputDigests[file], afterSha256: retryGrant.inputDigests[file],
    }])),
    carriedInputs: { [retainedSettlement]: { sourcePath: settledOutput, sha256: suite.hash(settlement) } },
  };
  if (mode === 'denied') {
    deny('wrong-root', recover(ctx.sign({ ...retry, rootGrantSha256: '0'.repeat(64) }, 'wrong-root')), /incompatible/i);
    deny('wrong-first-receipt', recover(ctx.sign({ ...retry, failedReceiptSha256: '0'.repeat(64) }, 'wrong-first-receipt')), /settled failure/i);
    const withoutRoot = { ...retry };
    delete withoutRoot.rootGrantSha256;
    deny('retry-without-root', recover(ctx.sign(withoutRoot, 'retry-without-root')), /incompatible/i);
  }
  const signedRetry = ctx.sign(retry, 'second-continuation');
  const { grantSha256: retryId } = JSON.parse(suite.success(recover(signedRetry), 'admit one exact second continuation'));
  assert.equal(ctx.inspect().focusedGrants[retryId].recoveredFrom, id);
  if (mode === 'accepted') {
    suite.success(gate(retryId, 0), 'run the corrected case');
    suite.success(gate(retryId, 1), 'run the dependent control');
  } else {
    deny('duplicate-second-continuation', recover(signedRetry), /spent/i);
    deny('first-control-stays-blocked', gate(id, 1), /predecessor/i);
    deny('retry-control-before-case', gate(retryId, 1), /predecessor/i);
    fs.writeFileSync(path.join(retryRoot, retainedSettlement), 'altered');
    deny('changed-retry-carry', gate(retryId, 0), /bytes|digest/i);
  }
  const state = ctx.inspect();
  assert.deepEqual(receipt(state, priorId, 0), failed);
  assert.deepEqual(state.focusedGrants[priorId].starts, priorState.focusedGrants[priorId].starts);
  assert.equal(receipt(state, priorId, 1), undefined);
  assert.deepEqual(receipt(state, id, 0), firstFailed);
  assert.equal(receipt(state, id, 1), undefined);
  assert.deepEqual(state.validationFreeze, priorState.validationFreeze);
  assert.deepEqual(state.activeGates, {});
  const continued = [receipt(state, retryId, 0), receipt(state, retryId, 1)];
  const launches = fs.readFileSync(effects, 'utf8').trim().split('\n');
  assert.deepEqual(launches, mode === 'accepted' ? ['mac', 'first-continuation', 'linux', 'control'] : ['mac', 'first-continuation']);
  if (mode === 'accepted') {
    assert.deepEqual(continued.map(row => row.outcome), ['passed', 'passed']);
    assert.ok(continued[0].sourceRevision < continued[1].sourceRevision);
  } else {
    assert.deepEqual(continued, [undefined, undefined]);
    assert.deepEqual(state.focusedGrants[retryId].starts, {});
  }
  console.log(JSON.stringify({ mode, verdict: 'PASS', originalGrant: priorId, originalFailure: failed.gateId,
    firstContinuation: id, firstFailure: firstFailed.gateId,
    successorGrant: retryId, continued, launches, refusals, membershipSha256 }, null, 2));
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true, force: true });
}
