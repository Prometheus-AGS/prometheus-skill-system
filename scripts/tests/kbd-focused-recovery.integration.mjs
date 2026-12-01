#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { recoveryWorld } from './lib/kbd-focused-recovery-fixture.mjs';
import { deniedCases } from './lib/kbd-focused-recovery-denied.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

async function accepted(suite, failCase) {
  const w = await recoveryWorld(suite,failCase ? 'failed-successor' : 'corrected',{failCase});
  const original = w.originalGrantSha256;
  const prior = w.ctx.inspect().focusedGrants[original];
  const priorAttempt = w.attempt(original);
  const priorObservation = w.observation(original);
  assert.equal(priorObservation.entry.status,'NOT_EXERCISED');
  const result = JSON.parse(suite.success(w.recover(w.prepare()),'admit corrected packet'));
  const corrected = result.grantSha256;
  assert.notEqual(original,corrected);
  assert.equal(result.grant.recoveredFrom,original);
  assert.deepEqual(result.grant.manifest,w.correctedGrant);
  assert.deepEqual(w.oracle(),[]);
  suite.refuse(w.runPosition(corrected,1),/predecessor|order|previous|position/i,'skip corrected prerequisite');
  suite.success(w.runItem(corrected),'dispatch corrected packet');
  const operations = failCase ? ['prepare','case'] : ['prepare','case','control'];
  const codes = failCase ? [0,9] : [0,0,0];
  const observed = w.oracle();
  assert.deepEqual(observed.map(row => row.operation),operations);
  const successor = w.attempt(corrected);
  assert.deepEqual(successor.commands.map(c => c.commandId),operations);
  assert.deepEqual(successor.commands.map(c => c.exitCode),codes);
  if (failCase) {
    suite.refuse(w.runPosition(corrected,2),/predecessor|order|passed|prior|previous/i,'start control after failing case');
  } else {
    w.record(corrected,'PASS','The corrected checksum permitted exactly one physical invocation for each bound step.');
    assert.equal(w.observation(corrected).entry.status,'PASS');
  }
  const replayRefusal = failCase ? /has a recorded start/ : /RECOVERY-001 is not an open item of phase/;
  suite.refuse(w.runItem(corrected),replayRefusal,'rerun corrected item');
  const replay = w.ctx.inspect();
  assert.deepEqual(replay.focusedGrants[original],prior);
  assert.deepEqual(replay.latestGateReceipts['integration:focused:'+original+':0'],w.receipt);
  assert.deepEqual(w.attempt(original),priorAttempt);
  assert.deepEqual(w.observation(original),priorObservation);
  assert.deepEqual(w.oracle(),observed);
  assert.deepEqual(replay.activeGates,{});
  const starts = replay.focusedGrants[corrected].starts;
  assert.deepEqual(Object.values(starts),successor.commands.map(c => c.gateId));
  for (const [i,command] of successor.commands.entries()) {
    const receipt = replay.latestGateReceipts['integration:focused:'+corrected+':'+i];
    assert.equal(receipt.gateId,command.gateId);
    assert.equal(receipt.exitCode,codes[i]);
    assert.equal(receipt.outcome,codes[i] ? 'failed' : 'passed');
  }
  const history = w.ctx.audit();
  assert.equal(history.filter(row => row.kind.type === 'focused_validation_recovered').length,1);
  const gateIds = [w.failedGateId,...Object.values(starts)];
  for (const gateId of gateIds) {
    assert.equal(history.filter(({kind}) => kind.type === 'gate_started' && kind.payload.gate.id === gateId).length,1);
    assert.equal(history.filter(({kind}) => kind.type === 'focused_validation_finished' &&
      kind.payload.receipt.gateId === gateId).length,1);
  }
  const status = w.ctx.status();
  assert.equal(status.phases[w.ctx.phase].changes.C2.tasks.T2.status,'pending');
  assert.equal(replay.membershipSha256,w.membershipSha256);
  assert.deepEqual(w.disposition().binding,w.binding);
  return {original,corrected,originalObservation:priorObservation.entry.status,gateIds,physicalDispatches:operations,
    exitCodes:codes,originalPhysicalStarts:0,membershipSha256:replay.membershipSha256};
}

const {values:{binary: supplied,mode}} = parseArgs({options:{binary:{type:'string'},mode:{type:'string'}}});
assert.ok(supplied && ['accepted','denied'].includes(mode),'requires --mode accepted|denied --binary PATH');
const root = fileURLToPath(new URL('../..',import.meta.url));
const binary = fs.realpathSync(supplied);
assert.equal(path.basename(binary),'prometheus','adapters must discover the same binary through PATH');
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'kbd-focused-recovery-')));
const suite = proofSuite({root,binary,scratch});
try {
  const cases = mode === 'accepted' ? [await accepted(suite,false),await accepted(suite,true)] : await deniedCases(suite);
  console.log(JSON.stringify({schema:'kbd.focused-recovery-proof/v1',mode,candidateSha256:suite.hash(fs.readFileSync(binary)),cases,status:'PASS'}));
} finally {
  await suite.cleanup();
  fs.rmSync(scratch,{recursive:true});
}
