#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { recoveryWorld } from './lib/kbd-focused-recovery-fixture.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

async function failedCorrectedPrerequisite(suite) {
  // The physical tool exits 68 when its release file stays absent for 30 seconds.
  const w = await recoveryWorld(suite,'failed-corrected-prerequisite',{hold:true});
  const original = w.originalGrantSha256;
  const prior = w.ctx.inspect().focusedGrants[original];
  const priorAttempt = w.attempt(original);
  const priorObservation = w.observation(original);
  assert.deepEqual(w.oracle(),[]);
  assert.equal(priorObservation.entry.status,'NOT_EXERCISED');
  assert.equal(w.receipt.exitCode,23);

  const signed = w.prepare();
  const {grantSha256: corrected} = JSON.parse(suite.success(w.recover(signed),'admit corrected packet'));
  suite.success(w.runItem(corrected),'dispatch physically failing corrected prerequisite');
  const correctedAttempt = w.attempt(corrected);
  assert.deepEqual(correctedAttempt.commands.map(c => [c.commandId,c.outcome,c.exitCode]),[['prepare','failed',68]]);
  const gateId = correctedAttempt.commands[0].gateId;
  const observed = w.oracle();
  assert.deepEqual(observed.map(e => e.operation),['prepare']);
  assert.ok(Number.isInteger(observed[0].pid) && observed[0].pid > 0);
  const afterFailure = w.ctx.inspect();
  const receiptKey = digest => 'integration:focused:'+digest+':0';
  const correctedReceipt = afterFailure.latestGateReceipts[receiptKey(corrected)];
  assert.equal(correctedReceipt.gateId,gateId);
  assert.equal(correctedReceipt.exitCode,68);
  assert.equal(correctedReceipt.outcome,'failed');

  suite.refuse(w.runPosition(corrected,1),/predecessor/i,'case after failed prerequisite');
  suite.refuse(w.runPosition(corrected,2),/predecessor/i,'control after failed prerequisite');
  suite.refuse(w.runPosition(corrected,0),/already spent/i,'replay corrected position zero');
  suite.refuse(w.runItem(corrected),/has a recorded start/,'replay corrected item');
  suite.refuse(w.recover(signed),/only once/,'second recovery of original grant');
  const lineage = {originalGrantSha256:corrected,failedGateId:gateId};
  const chained = w.prepare({...lineage,terminalReceiptSha256:suite.hash(canonical(correctedReceipt))}, request => {
    Object.assign(request,lineage);
    request.correctedGrant.nonce += '-again';
  });
  suite.refuse(w.recover(chained),/only once/,'recovery of a recovered grant');

  const replay = w.ctx.inspect();
  assert.deepEqual(w.oracle(),observed);
  assert.deepEqual(w.attempt(original),priorAttempt);
  assert.deepEqual(w.observation(original),priorObservation);
  assert.deepEqual(w.attempt(corrected),correctedAttempt);
  assert.deepEqual(replay.focusedGrants,afterFailure.focusedGrants);
  assert.deepEqual(Object.keys(replay.focusedGrants).sort(),[original,corrected].sort());
  assert.deepEqual(replay.focusedGrants[original],prior);
  assert.deepEqual(prior.starts,{'0':w.failedGateId});
  assert.deepEqual(replay.focusedGrants[corrected].starts,{'0':gateId});
  assert.equal(replay.focusedGrants[corrected].recoveredFrom,original);
  assert.deepEqual(replay.latestGateReceipts[receiptKey(original)],w.receipt);
  assert.deepEqual(replay.latestGateReceipts[receiptKey(corrected)],correctedReceipt);
  assert.deepEqual(replay.activeGates,{});
  assert.equal(replay.membershipSha256,w.membershipSha256);
  assert.deepEqual(w.disposition().binding,w.binding);
  const history = w.ctx.audit().map(e => e.kind);
  assert.equal(history.filter(e => e.type === 'focused_validation_recovered').length,1);
  const starts = history.filter(e => e.type === 'gate_started').map(e => e.payload.gate)
    .filter(g => g.scope.startsWith('focused:')).map(g => g.id);
  const finished = history.filter(e => e.type === 'focused_validation_finished').map(e => e.payload.receipt.gateId);
  assert.deepEqual(starts,[w.failedGateId,gateId]);
  assert.deepEqual(finished,starts);
  return {original,corrected,originalGateId:w.failedGateId,correctedGateId:gateId,
    originalObservation:priorObservation.entry.status,originalExitCode:23,correctedExitCode:68,
    physicalDispatches:observed,downstreamStarts:0,additionalPhysicalStarts:0,recoveryEvents:1};
}

const {values:{binary:supplied}} = parseArgs({options:{binary:{type:'string'}}});
assert.ok(supplied,'requires --binary PATH');
const binary = fs.realpathSync(supplied);
assert.equal(path.basename(binary),'prometheus','adapters must discover the qualified binary through PATH');
const root = fileURLToPath(new URL('../..',import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'kbd-recovery-predecessor-')));
const suite = proofSuite({root,binary,scratch});
try {
  const result = await failedCorrectedPrerequisite(suite);
  console.log(JSON.stringify({schema:'kbd.focused-recovery-predecessor-proof/v1',candidateSha256:suite.hash(fs.readFileSync(binary)),
    ...result,status:'PASS'}));
} finally {
  await suite.cleanup();
  fs.rmSync(scratch,{recursive:true});
}
