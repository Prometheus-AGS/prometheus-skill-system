#!/usr/bin/env node
// Exercise the public writer and its read-only projection against real files,
// checker processes and signed receipts in two disposable native projects.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { surface } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values } = parseArgs({ options: {
  binary: { type: 'string' }, pack: { type: 'string' }, output: { type: 'string' },
  'b5-recovery': { type: 'boolean', default: false },
} });
for (const name of ['binary', 'pack', 'output']) assert.ok(path.isAbsolute(values[name] ?? ''), 'supply absolute --' + name);
const binary = fs.realpathSync(values.binary);
const pack = fs.realpathSync(values.pack);
const root = fileURLToPath(new URL('../..', import.meta.url));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-continuity-')));
const suite = proofSuite({ root, binary, scratch });
const results = [];
const disagreements = [];
const corpus = JSON.parse(fs.readFileSync(path.join(root,'shared/references/conformance/kbd-scenario-admission/v1/cases.json'),'utf8'));
const A = 'A-001', B = 'B-001';
const interpreterName = 'checker-node', scriptName = 'inspect.mjs';
const expectedCases = ['DEP-LOCAL','DEP-SHARED','ENV-SHARED','IMPACT-UNKNOWN','RECEIPT-EXACT',
  'RECEIPT-LINEAGE','RECEIPT-CANDIDATE','RECEIPT-ATTEMPT','REQUIREMENT-AMENDED'];
const json = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const bytes = file => fs.readFileSync(file);
assert.deepEqual(corpus.suites.continuity.map(c=>c.id).sort(),[...expectedCases].sort());
const checker = `import fs from 'node:fs';
const [id, role] = process.argv.slice(2);
const local = JSON.parse(fs.readFileSync(id + '.json'));
const shared = JSON.parse(fs.readFileSync('shared.json'));
const environment = JSON.parse(fs.readFileSync('environment.json'));
const enabled = local.installed && shared.version === 1 && environment.local === true;
fs.appendFileSync('external-starts.jsonl', JSON.stringify({id,role}) + '\\n');
console.log(JSON.stringify({enabled, rejectedUnknown: !(shared.allow ?? []).includes('unknown')}));`;
const jsonFile = (ctx, file, data) => fs.writeFileSync(path.join(ctx.project, file), JSON.stringify(data)+'\n', { mode: 0o600 });
const readies = ctx => ctx.json(['phase','readiness','--id',ctx.phase,'--json']);
const starts = ctx => fs.readFileSync(path.join(ctx.project,'external-starts.jsonl'),'utf8').trim().split('\n').map(JSON.parse);
const refs = (ctx, id, command) => {
  const matches = ctx.audit().filter(e => e.kind.type === 'observed_validation_finished'
    && e.kind.payload.receipt.scope === 'scenario:'+id+':'+command);
  assert.equal(matches.length, 1);
  assert.ok(matches[0].signature && matches[0].integrityHash);
  return matches[0];
};

async function fixture(label) {
  const ctx = suite.make(label);
  ctx.surface = surface('installed', pack, {sourceLayout:false});
  fs.chmodSync(ctx.project, 0o700);
  jsonFile(ctx,'shared.json',{version:1});
  jsonFile(ctx,'environment.json',{local:true});
  const interpreter = path.join(ctx.project,interpreterName);
  fs.copyFileSync(fs.realpathSync(process.execPath), interpreter);
  fs.chmodSync(interpreter,0o500);
  fs.writeFileSync(path.join(ctx.project,scriptName),checker,{mode:0o500});
  const interpreterSha = suite.hash(bytes(interpreter));
  const scenarios=[], commands=[], policies={};
  for (const id of [A,B]) {
    jsonFile(ctx,id+'.json',{installed:true});
    const control = id+'-control';
    scenarios.push(ctx.scenario(id,'C1/T1',control));
    for (const role of ['case','control']) {
      commands.push({id: role==='case'? id:control, kind: role==='case'?'scenario':'negativeControl',
        scenarioIds:[id], argv:[interpreter,scriptName,id,role]});
    }
    policies[id] = {startingCondition:'Inspect this installed record against the shared format and deployment.',
      checker:{commandRef:id,executableSha256:interpreterSha,version:'1',
        harnessKeyId:json(ctx.env.PROMETHEUS_DEVICE_KEY_FILE).keyId,repairUid:65534,runtimeInputs:{[scriptName]:suite.hash(checker)}},
      predicate:{pointer:'/enabled',equals:true},controlCommandRef:control,controlPredicate:{pointer:'/rejectedUnknown',equals:true},
      dependencies:[id+'.json','shared.json'],environmentPath:'environment.json',repairPath:'C1/T1',priority:id===A?2:1};
  }
  const contract=ctx.contract({scenarios,commands,implementationComplete:true});
  contract.scenarioAdmission={version:1,scenarios:policies};
  await ctx.adopt(contract);
  const inventory=ctx.inspect().membershipSha256;
  ctx.json(['validation','freeze','--membership-sha256',inventory,'--reason','Isolate evidence continuity for two existing behaviors.']);
  for(const status of ['in-progress','complete']) ctx.json(['task','transition','--command-id','continuity-'+status,
    '--phase',ctx.phase,'--change','C1','--id','T1','--status',status]);
  suite.success(ctx.command(suite.node,[path.join(pack,'shared/scripts/kbd-boundary-authorize.mjs'),
    '--phase',ctx.phase,'--authorizer',suite.operator,'--boundary','B4']), 'authorize disposable B4');
  return {ctx,contract,commands,inventory};
}

function runGate(f,id,role) {
  const command=f.commands.find(row=>row.id===(role==='case'?id:id+'-control'));
  suite.success(f.ctx.cli(['gate','run','--kind','integration','--scope','scenario:'+id+':'+command.id,'--',...command.argv]),'execute '+command.id);
  return refs(f.ctx,id,command.id);
}
function admitArgs(ctx,id,gateId) {
  return ['evidence','admit','--phase',ctx.phase,'--scenario',id,'--receipt',gateId,'--expected-revision',String(readies(ctx).revision)];
}
function checkView(view,expected,accepted) {
  assert.deepEqual([...view.unresolvedIds].sort(),Object.keys(expected).sort());
  assert.deepEqual(Object.fromEntries(view.blockers.map(b=>[b.scenarioId,b.reasonCode])),expected);
  assert.deepEqual(view.acceptedReceipts,accepted);
}
function changeWhile(ctx,file,edit,check) {
  const target=path.join(ctx.project,file), original=bytes(target);
  try {
    if(edit===null) fs.unlinkSync(target);
    else jsonFile(ctx,file,edit);
    check(readies(ctx));
  } finally {fs.writeFileSync(target,original,{mode:0o600});}
}
function refused(ctx,id,gateId,reason) {
  const res=ctx.cli(admitArgs(ctx,id,gateId));
  assert.equal(res.status,7,res.stderr+' '+res.stdout);
  const body=JSON.parse(res.stdout);
  assert.equal(body.reasonCode,reason);
  return body.readiness;
}
const observation=(id,view,extra={})=>results.push({id,revision:view.revision,reasons:view.blockers.map(b=>[b.scenarioId,b.reasonCode]),
  acceptedReceipts:view.acceptedReceipts,...extra});

async function continuity() {
  const f=await fixture('admission');
  const {ctx}=f;
  const ac=runGate(f,A,'case'), a=ac.kind.payload.receipt.gateId;
  runGate(f,A,'control');
  ctx.json(admitArgs(ctx,A,a));
  const bc=runGate(f,B,'case'), b=bc.kind.payload.receipt.gateId;
  runGate(f,B,'control');
  const accepted=ctx.json(admitArgs(ctx,B,b));
  const both={[A]:a,[B]:b};
  checkView(accepted,{},both);
  const noNewStarts=starts(ctx);
  assert.deepEqual(noNewStarts,[A,B].flatMap(id=>['case','control'].map(role=>({id,role}))));
  const later=ctx.audit().find(e=>e.eventId===bc.eventId);
  assert.ok(later.revision>ac.revision);
  assert.deepEqual(refs(ctx,A,A),ac);
  observation('RECEIPT-EXACT',accepted,{originalEventId:ac.eventId,laterEventId:later.eventId});

  for(const [caseId,file,edit,expected,survives] of [
    ['DEP-LOCAL',B+'.json',{installed:false},{[B]:'dependency-changed'},{[A]:a}],
    ['DEP-SHARED','shared.json',{version:2},{[A]:'dependency-changed',[B]:'dependency-changed'},{}],
    ['ENV-SHARED','environment.json',{local:false},{[A]:'dependency-changed',[B]:'dependency-changed'},{}],
    ['IMPACT-UNKNOWN',B+'.json',null,{[B]:'dependency-impact-unknown'},{[A]:a}],
  ]) {
    changeWhile(ctx,file,edit,view=>{
      assert.equal(view.revision,accepted.revision,'readiness changed the journal');
      checkView(view,expected,survives);
      observation(caseId,view,{changedPath:file});
    });
    checkView(readies(ctx),{},both);
  }
  const wrong=refused(ctx,A,b,'stale-or-wrong-attempt');
  checkView(wrong,{},both);
  observation('RECEIPT-ATTEMPT',wrong,{requestedScenario:A,suppliedReceipt:b});
  const unrelatedScope='unscoped-journal-proof';
  suite.success(ctx.cli(['gate','run','--kind','integration','--scope',unrelatedScope,'--','/usr/bin/true']), 'run unrelated gate');
  const ordinary=ctx.audit().find(e=>e.kind.type==='gate_finished' && e.kind.payload.receipt.scope===unrelatedScope);
  assert.ok(ordinary?.signature,'expected signed but unscoped settlement');
  const unrelated=refused(ctx,B,ordinary.kind.payload.receipt.gateId,'unknown-receipt');
  checkView(unrelated,{},both);
  observation('RECEIPT-LINEAGE',unrelated,{unscopedEventId:ordinary.eventId});

  // Exercise a durable invalidation as well as the read-only projections.
  // Keep collecting the independent requirement/amendment and candidate cases
  // if the writer cannot restore a byte-identical, previously admitted proof.
  let invalidated;
  changeWhile(ctx,B+'.json',{installed:false},()=>{
    invalidated=ctx.json(admitArgs(ctx,B,b));
    checkView(invalidated,{[B]:'dependency-changed'},{[A]:a});
  });
  const restored=ctx.cli(admitArgs(ctx,B,b));
  const restoredBody=JSON.parse(restored.stdout);
  const restoration=results.find(r=>r.id==='DEP-LOCAL');
  restoration.invalidationRevision=invalidated.revision;
  restoration.restoration={exit:restored.status,reason:restoredBody.reasonCode??null,view:restoredBody.readiness??restoredBody};
  if(restored.status===0) {
    checkView(restoredBody,{},both);
    assert.deepEqual(refs(ctx,B,B),bc);
  } else {
    disagreements.push('byte-identical restored candidate did not readmit original receipt: '+(restoredBody.reasonCode??restored.stderr));
  }

  const changed=structuredClone(f.contract);
  changed.scenarioAdmission.scenarios[B].predicate.equals=false;
  await ctx.amend(changed);
  const view=readies(ctx);
  checkView(view,{[B]:'adopted-requirement-changed'},{[A]:a});
  observation('REQUIREMENT-AMENDED',view);
  assert.equal(ctx.inspect().membershipSha256,f.inventory);
  assert.deepEqual(starts(ctx),noNewStarts);
  assert.deepEqual(refs(ctx,A,A),ac);
}

async function mixedCandidate() {
  const f=await fixture('mixed');
  const {ctx}=f;
  const a=runGate(f,A,'case').kind.payload.receipt.gateId;
  runGate(f,A,'control');
  ctx.json(admitArgs(ctx,A,a));
  const before=runGate(f,B,'case');
  jsonFile(ctx,B+'.json',{installed:true,revision:2});
  const after=runGate(f,B,'control');
  const dep=B+'.json';
  assert.notEqual(before.kind.payload.capture.dependencyDigests[dep],after.kind.payload.capture.dependencyDigests[dep]);
  const check=ctx.json(admitArgs(ctx,B,before.kind.payload.receipt.gateId));
  checkView(check,{[B]:'candidate-mismatch'},{[A]:a});
  const decisions=ctx.audit().filter(e=>e.kind.type==='scenario_decision_recorded' && e.kind.payload.decision.scenarioId===B);
  assert.equal(decisions.length,1);
  assert.equal(decisions[0].kind.payload.decision.reason,'candidate-mismatch');
  observation('RECEIPT-CANDIDATE',check,{checkerEventId:before.eventId,controlEventId:after.eventId,decisionEventId:decisions[0].eventId});
}

async function restoredReceiptAndCheckerRename() {
  const f = await fixture('restoration');
  const { ctx } = f;
  const receipts = {};
  for (const id of [A, B]) {
    receipts[id] = runGate(f, id, 'case').kind.payload.receipt.gateId;
    runGate(f, id, 'control');
    ctx.json(admitArgs(ctx, id, receipts[id]));
  }
  const accepted = readies(ctx);
  checkView(accepted, {}, receipts);
  const original = refs(ctx, A, A);
  const admittedEvents = () => ctx.audit().filter(e => e.kind.type === 'scenario_decision_recorded');
  const startCount = starts(ctx);
  let invalidated;
  changeWhile(ctx, B + '.json', { installed: false }, () => {
    invalidated = ctx.json(admitArgs(ctx, B, receipts[B]));
    checkView(invalidated, { [B]: 'dependency-changed' }, { [A]: receipts[A] });
    assert.equal(invalidated.revision, accepted.revision + 1);
  });
  const args = admitArgs(ctx, B, receipts[B]);
  const restored = ctx.json(args);
  checkView(restored, {}, receipts);
  assert.equal(restored.revision, invalidated.revision + 1);
  assert.equal(restored.committedRevision, restored.revision);
  assert.equal(restored.duplicate, false);
  const afterRecovery = admittedEvents();
  const scoped = afterRecovery.filter(e => e.kind.payload.decision.scenarioId === B);
  assert.deepEqual(scoped.map(e => e.kind.payload.decision.reason), ['accepted', 'dependency-changed', 'accepted']);
  assert.ok(scoped.every(e => e.signature && e.kind.payload.decision.receiptId === receipts[B]));
  for (const retry of [args, admitArgs(ctx, B, receipts[B])]) {
    const replay = ctx.json(retry);
    assert.equal(replay.duplicate, true);
    assert.equal(replay.committedRevision, restored.committedRevision);
    assert.equal(replay.revision, restored.revision);
    checkView(replay, {}, receipts);
  }
  changeWhile(ctx, B + '.json', { installed: false }, () => {
    const staleArgs = admitArgs(ctx, B, receipts[B]);
    staleArgs[staleArgs.length - 1] = '0';
    const stale = ctx.cli(staleArgs);
    assert.equal(stale.status, 7);
    const body = JSON.parse(stale.stdout);
    assert.equal(body.reasonCode, 'stale-readiness');
    checkView(body.readiness, { [B]: 'dependency-changed' }, { [A]: receipts[A] });
  });
  const conflicting = refused(ctx, B, receipts[A], 'stale-or-wrong-attempt');
  checkView(conflicting, {}, receipts);
  assert.deepEqual(admittedEvents(), afterRecovery);
  observation('RESTORED-RECEIPT-REPLAY', restored, {
    decisionRevisions: scoped.map(e => e.revision), addedReplayEvents: 0,
    refusedRetries: ['stale-readiness', 'stale-or-wrong-attempt'],
  });

  const contract = structuredClone(f.contract);
  const replacement = B + '-renamed';
  contract.boundaryPacket.commands.find(row => row.id === B).id = replacement;
  contract.scenarioAdmission.scenarios[B].checker.commandRef = replacement;
  await ctx.amend(contract);
  const amended = readies(ctx);
  checkView(amended, { [B]: 'adopted-requirement-changed' }, { [A]: receipts[A] });
  assert.equal(ctx.inspect().membershipSha256, f.inventory);
  assert.deepEqual(refs(ctx, A, A), original);
  assert.deepEqual(starts(ctx), startCount);
  observation('SIGNED-CHECKER-RENAMED', amended, { retainedReceipt: receipts[A], replacement, dispatches: startCount });
}

let completed=false;
try {
  if (values['b5-recovery']) {
    await restoredReceiptAndCheckerRename();
  } else {
    await continuity();
    await mixedCandidate();
    assert.deepEqual(results.map(r=>r.id).sort(),[...expectedCases].sort());
  }
  assert.deepEqual(disagreements,[], 'all observed admission transitions must satisfy the contract');
  completed=true;
} finally {
  await suite.cleanup();
  const report={schema:'kbd.scenario-continuity-proof/v1',status:completed?'PASS':'INCOMPLETE',candidateSha256:suite.hash(bytes(binary)),
    cases:results,disagreements,...(completed?{}:{retainedScratch:scratch})};
  fs.writeFileSync(values.output,JSON.stringify(report,null,2)+'\n',{mode:0o600,flag:'wx'});
  if(completed) fs.rmSync(scratch,{recursive:true,force:false});
}
