import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { recoveryWorld } from './kbd-focused-recovery-fixture.mjs';

const verifierNamespace = 'prometheus-kbd-focused-recovery-attestation';

function state(world) {
  const { focusedGrants, membershipSha256 } = world.ctx.inspect();
  return { focusedGrants, membershipSha256, observations: world.oracle() };
}

export async function deniedCases(suite) {
  const results = [];
  const world = await recoveryWorld(suite, 'refusals');
  const deny = (w, signed, diagnostic, label) => {
    const before = state(w);
    suite.refuse(w.recover(signed), diagnostic, label);
    assert.deepEqual(state(w), before, label + ' changed grants, membership or observed dispatch');
    results.push(label);
  };
  const wrong = suite.hash('an unrelated identity');
  for (const [patch, diagnostic, label] of [
    [{ traceProvenance: '' }, /missing|ambiguous/, 'absent trace provenance'],
    [{ launchRoutes: ['same', 'same'] }, /missing|ambiguous/, 'ambiguous launch route inventory'],
    [{ allRoutesAfterFailure: false }, /missing|ambiguous/, 'physical route may precede failure'],
    [{ physicalStarts: 1 }, /adverse|physical-start/, 'verifier reports a physical start'],
    [{ runnerSettled: false }, /settlement|adverse/, 'verifier cannot establish settlement'],
    [{ tracePath: 'missing-trace' }, /evidence file missing|no such file/i, 'absent terminal trace'],
    [{ reviewSha256: wrong }, /changed evidence artifact/, 'changed review artifact'],
    [{ terminalReceiptSha256: wrong }, /settled attempt/, 'stale terminal receipt identity'],
  ]) deny(world, world.prepare(patch), diagnostic, label);

  for (const [patch, diagnostic, label] of [
    [{ bindingRevision: 999999 }, /parent binding/, 'stale parent binding revision'],
    [{ failedGateId: wrong }, /consumed first prerequisite/, 'unrelated failed gate'],
    [{ originalGrantSha256: wrong }, /unknown original grant/, 'unrelated original grant'],
    [{ correctedGrant: { ...world.correctedGrant, ownerTask: 'T2' } }, /owner/, 'mismatched owner'],
    [{ correctedGrant: { ...world.correctedGrant, contractDigest: wrong } }, /binding/, 'mismatched parent contract'],
    [{ correctedGrant: { ...world.correctedGrant, scenarioDigest: wrong } }, /binding/, 'mismatched scenario identity'],
    [{ correctedGrant: { ...world.correctedGrant, runId: 'other-run' } }, /binding/, 'mismatched run identity'],
    [{ correctedGrant: { ...world.correctedGrant, projectId: 'other-project' } }, /binding/, 'mismatched project identity'],
  ]) deny(world, world.prepare({}, patch), diagnostic, label);

  const unsigned = world.prepare();
  fs.writeFileSync(unsigned.signature, '');
  deny(world, unsigned, /signature/i, 'unsigned operator');
  const canonical = world.prepare();
  const req = JSON.parse(fs.readFileSync(canonical.authorization, 'utf8'));
  deny(world, world.prepare({}, { attestation: { ...req.attestation, signature: '' } }),
    /signature/i, 'unsigned verifier');

  const { ctx } = world;
  const policy = path.join(ctx.env.XDG_CONFIG_HOME, 'prometheus/kbd-recovery-allowed-verifiers');
  const previous = fs.readFileSync(policy);
  const key = fs.readFileSync(ctx.keys.operator + '.pub', 'utf8').trim();
  const attestationFile = path.join(ctx.base, 'alias-attestation.json');
  fs.writeFileSync(attestationFile, req.attestation.manifestRaw + '\n', { flag: 'wx' });
  suite.success(ctx.command('ssh-keygen', ['-q', '-Y', 'sign', '-f', ctx.keys.operator,
    '-n', verifierNamespace, attestationFile]), 'sign evidence with aliased key');
  const verifier = JSON.parse(req.attestation.manifestRaw).verifier;
  try {
    fs.writeFileSync(policy, verifier + ' namespaces="' + verifierNamespace + '" ' + key + '\n');
    deny(world, world.prepare({}, { attestation: { ...req.attestation,
      signature: fs.readFileSync(attestationFile + '.sig', 'utf8') } }),
    /independent principals and signing keys/, 'same signing key under two trusted principals');
  } finally {
    fs.writeFileSync(policy, previous);
  }

  const race = world.prepare();
  const beforeRace = state(world);
  const resultsPair = await Promise.all([world.startRecover(race).result, world.startRecover(race).result]);
  const winners = resultsPair.filter(result => result.status === 0);
  assert.equal(winners.length, 1, JSON.stringify(resultsPair));
  suite.refuse(resultsPair.find(result => result.status !== 0), /only once|already|conflict|revision|frontier|stale/i,
    'concurrent second recovery');
  const afterRace = state(world);
  assert.equal(Object.keys(afterRace.focusedGrants).length, 2);
  assert.deepEqual(afterRace.focusedGrants[world.originalGrantSha256], beforeRace.focusedGrants[world.originalGrantSha256]);
  assert.deepEqual(afterRace.observations, beforeRace.observations);
  assert.equal(afterRace.membershipSha256, beforeRace.membershipSha256);
  results.push('concurrent second recovery');
  deny(world, race, /only once/, 'duplicate recovery');

  const downstream = await recoveryWorld(suite, 'downstream', { healthy: true });
  const digest = downstream.originalGrantSha256;
  suite.success(downstream.runPosition(digest, 0), 'complete original prerequisite');
  suite.success(downstream.runPosition(digest, 1), 'record original downstream start');
  const starts = downstream.ctx.inspect().focusedGrants[digest].starts;
  assert.deepEqual(Object.keys(starts), ['0', '1']);
  deny(downstream, downstream.prepare({ failedGateId: starts[0] }, { failedGateId: starts[0] }),
    /without downstream starts/, 'recorded downstream start');

  const held = await recoveryWorld(suite, 'held', { healthy: true, hold: true });
  const original = held.originalGrantSha256;
  const step = held.manifest.steps[0];
  const direct = held.ctx.start(held.ctx.binary, ['kbd', '--path', held.ctx.project, 'gate', 'run',
    '--kind', 'integration', '--scope', 'focused:' + original + ':0', '--', ...step.argv]);
  try {
    const deadline = Date.now() + 30_000;
    while (!held.oracle().length && Date.now() < deadline) await delay(25);
    assert.equal(held.oracle().length, 1, 'expected a single held invocation');
    const active = held.ctx.inspect();
    const gateId = active.focusedGrants[original].starts[0];
    assert.equal(active.activeGates[gateId].scope, 'focused:' + original + ':0');
    const signed = held.prepare({ failedGateId: gateId }, { failedGateId: gateId });
    deny(held, signed, /missing terminal prerequisite receipt|settled child exit/, 'active prerequisite');
    const wrapperExit = new Promise(resolve => direct.child.once('exit', (_, signal) => resolve(signal)));
    assert.equal(direct.child.kill('SIGKILL'), true);
    assert.equal(await wrapperExit, 'SIGKILL');
    assert.ok(held.ctx.inspect().activeGates[gateId]);
    deny(held, signed, /missing terminal prerequisite receipt|settled child exit/, 'unsettled prerequisite after wrapper loss');
  } finally {
    fs.writeFileSync(held.release, 'release\n');
    const stopped = await direct.result;
    assert.ifError(stopped.error);
  }
  return results;
}
