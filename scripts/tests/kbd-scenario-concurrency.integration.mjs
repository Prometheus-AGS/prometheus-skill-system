#!/usr/bin/env node
// Observe native admission and close through independent installed CLI processes.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { surface } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
const { values } = parseArgs({ options: { binary:{type:'string'}, pack:{type:'string'}, output:{type:'string'} } });
for (const key of ['binary','pack','output']) assert.ok(path.isAbsolute(values[key] ?? ''), 'absolute --' + key);
assert.ok(!fs.existsSync(values.output));
const binary = fs.realpathSync(values.binary), pack = fs.realpathSync(values.pack);
const corpus = JSON.parse(fs.readFileSync(path.join(root,'shared/references/conformance/kbd-scenario-admission/v1/cases.json')));
const vectors = Object.fromEntries(corpus.suites.concurrency.map(c => [c.id,c.expect]));
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'kbd-concurrency-')));
const suite = proofSuite({root,binary,scratch});
const results = {};
const check = (id, observations) => {
  for (const [key,value] of Object.entries(vectors[id])) assert.deepEqual(observations[key],value,id+' '+key);
  results[id]=observations;
};
const shaFile = f => suite.hash(fs.readFileSync(f));

// Lose the response at the caller boundary. Both real close clients execute
// normally, but neither reply reaches the observer that must recover at restart.
function closeWithoutResponse(ctx, args) {
  return new Promise((resolve,reject) => {
    const child = spawn(binary,['kbd','--path',ctx.project,...args],{
      cwd:ctx.project,env:ctx.env,stdio:['ignore','ignore','pipe'],timeout:60000,
    });
    let error = '';
    child.stderr.setEncoding('utf8').on('data', chunk=>{error+=chunk;});
    child.once('error',reject);
    child.once('close',code => code === 0 ? resolve(child.pid) : reject(new Error('close '+code+' '+error)));
  });
}

async function exercise() {
  const ctx = suite.make('writers');
  ctx.surface = surface('installed',pack,{sourceLayout:false});
  fs.chmodSync(ctx.project,0o700);
  const file = name=>path.join(ctx.project,name);
  const item = (op,...args)=>ctx.command(suite.node,[path.join(ctx.surface.scripts,'kbd-item-run.mjs'),
    op,'--phase',ctx.phase,'--project',ctx.project,...args]);
  const ready = ()=>ctx.json(['phase','readiness','--id',ctx.phase,'--json']);
  const cli = (...args)=>ctx.json(args);
  const audit = ()=>ctx.audit();
  const journal = type=>audit().filter(e=>e.kind.type===type);
  const starts = ()=>fs.existsSync(file('starts.jsonl')) ? fs.readFileSync(file('starts.jsonl'),'utf8').trim().split('\n').map(row=>JSON.parse(row)) : [];
  const [A,B] = ['A-001','B-001'];
  const runner=file('checker-node'), script=file('observe.mjs');
  fs.copyFileSync(suite.node,runner);
  fs.chmodSync(runner,0o500);
  fs.writeFileSync(script,`import fs from 'node:fs';
const [id,kind] = process.argv.slice(2);
const actual = fs.readFileSync(id+'.input','utf8');
const wanted = kind === 'control' ? 'different' : id;
fs.appendFileSync('starts.jsonl',JSON.stringify({id,kind,pid:process.pid})+'\\n');
console.log(JSON.stringify({id,actual,matches:actual===wanted}));`);
  fs.writeFileSync(file('environment'),'isolated concurrency fixture');
  const scenarios=[], commands=[], policies={};
  for (const id of [B,A]) {
    fs.writeFileSync(file(id+'.input'),id);
    const checker='measure-'+id, control='control-'+id;
    scenarios.push(ctx.scenario(id,'C1/T1',control));
    commands.push({id:checker,kind:'scenario',scenarioIds:[id],argv:[runner,'observe.mjs',id,'positive']},
      {id:control,kind:'negativeControl',scenarioIds:[id],argv:[runner,'observe.mjs',id,'control']});
    policies[id]={startingCondition:'Read the adopted per-scenario value.',priority:1,
      checker:{commandRef:checker,executableSha256:shaFile(runner),version:'1',repairUid:65534,
        harnessKeyId:JSON.parse(fs.readFileSync(ctx.env.PROMETHEUS_DEVICE_KEY_FILE)).keyId,
        runtimeInputs:{'observe.mjs':shaFile(script)}},
      predicate:{pointer:'/matches',equals:true},controlCommandRef:control,
      controlPredicate:{pointer:'/matches',equals:false},dependencies:[id+'.input'],environmentPath:'environment',repairPath:'C1/T1'};
  }
  const contract=ctx.contract({scenarios,commands});
  contract.scenarioAdmission={version:1,scenarios:policies};
  await ctx.adopt(contract);
  const frozen=ctx.inspect().membershipSha256;
  cli('validation','freeze','--membership-sha256',frozen,'--reason','Keep race membership immutable.');
  const handoff=ready(), pre=audit();
  assert.equal(handoff.nextAction,'resolve_scope');
  assert.equal(handoff.blockers[0].owner,'operator');
  const reasons=[];
  for(let pass=0; pass<2; pass++) {
    const r=item('run','--item',A);
    assert.equal(r.status,2,r.stderr);
    assert.deepEqual(JSON.parse(r.stdout),handoff);
    reasons.push(handoff.blockers[0].reasonCode);
    assert.deepEqual(ready(),handoff);
  }
  assert.deepEqual(audit(),pre);
  assert.equal(starts().length,vectors['handoff-refusal'].startsAdded);
  check('handoff-refusal',{startsAdded:starts().length,eventsAdded:audit().length-pre.length,reasons,owner:handoff.blockers[0].owner});
  const transition=(kind,id,status,extra=[])=>cli(kind,'transition','--command-id',kind+id+status,'--phase',ctx.phase,'--id',id,'--status',status,...extra);
  transition('change','C1','in-progress');
  transition('task','T1','in-progress',['--change','C1']);
  transition('task','T1','complete',['--change','C1']);
  contract.status.implementationComplete = contract.closure.implementationComplete = true;
  await ctx.amend(contract);
  suite.success(ctx.command(suite.node,[path.join(ctx.surface.scripts,'kbd-boundary-authorize.mjs'),
    '--project',ctx.project,'--phase',ctx.phase,'--authorizer',suite.operator,'--boundary','B4']),'authorize completed fixture');
  const beforePriority=audit().length;
  const ordered=ready();
  assert.equal(ordered.selectedId,vectors['priority-tie'].selectedId);
  assert.deepEqual(ordered.unresolvedIds,[A,B]);
  check('priority-tie',{selectedId:ordered.selectedId,eventsAdded:audit().length-beforePriority,order:ordered.unresolvedIds});
  const admit=(id,gate,revision)=>['evidence','admit','--phase',ctx.phase,'--scenario',id,'--receipt',gate,'--expected-revision',String(revision)];
  function runCase(id) {
    suite.success(item('run','--item',id),'run '+id);
    const matches=journal('observed_validation_finished').filter(e=>e.kind.payload.receipt.scope==='scenario:'+id+':measure-'+id);
    assert.equal(matches.length,1);
    return matches[0].kind.payload.receipt.gateId;
  }
  const aGate=runCase(A), ar=ready().revision;
  const call=()=>ctx.start(binary,['kbd','--path',ctx.project,...admit(A,aGate,ar)]).result;
  const beforeDecisions=journal('scenario_decision_recorded').length;
  const writers=await Promise.all([call(),call()]);
  const views=writers.map(out=>JSON.parse(suite.success(out,'competing admission')));
  assert.deepEqual(views.map(v=>v.duplicate).sort(),[false,true]);
  assert.ok(views.every(v=>v.acceptedReceipts[A]===aGate));
  const added=journal('scenario_decision_recorded').length-beforeDecisions;
  assert.equal(added,vectors['competing-admissions'].admissionEventsAdded);
  check('competing-admissions',{admissionEventsAdded:added,duplicateResponses:views.filter(v=>v.duplicate).length,acceptedReceiptUnchanged:views.every(v=>v.acceptedReceipts[A]===aGate),receipt:aGate,duplicate:views.map(v=>v.duplicate)});
  const bGate=runCase(B), preConflict=audit();
  const typed=(out)=>{assert.equal(out.status,7,out.stderr);return JSON.parse(out.stdout);};
  const stale=typed(ctx.cli(admit(A,bGate,ar)));
  assert.equal(stale.readiness.acceptedReceipts[A],aGate);
  assert.deepEqual(audit(),preConflict);
  const conflictEventsAdded=audit().length-preConflict.length;
  const afterB=cli(...admit(B,bGate,ready().revision));
  assert.equal(afterB.nextAction,'close');
  check('stale-conflicting-admission',{refused:true,eventsAdded:conflictEventsAdded,reasonCode:stale.reasonCode,acceptedReceiptUnchanged:stale.readiness.acceptedReceipts[A]===aGate});
  const budgets={noProgress:0,repairAttempts:0,timeMinutes:1,toolCalls:10};
  const close=(revision,meters=budgets)=>['phase','close','--id',ctx.phase,'--disposition','pass','--expected-revision',String(revision),
    ...Object.entries(meters).flatMap(([name,v])=>['--budget',name+'='+v])];
  cli('blocker','record','--id','pending-operator','--command-id','pending-operator','--summary','Operator is holding the terminal transition.');
  const old=typed(ctx.cli(close(afterB.revision)));
  assert.equal(old.reasonCode,'stale-readiness');
  assert.ok(old.readiness.gateReasons.includes('open-run-blocker'));
  assert.equal(journal('phase_disposition_recorded').length,0);
  cli('blocker','clear','--id','pending-operator','--command-id','clear-pending-operator','--resolution','Operator cleared the hold.');
  const current=ready();
  fs.writeFileSync(file(B+'.input'),'changed');
  try {
    const ref=typed(ctx.cli(close(current.revision)));
    assert.deepEqual(ref.readiness.unresolvedIds,[B]);
    assert.equal(ref.readiness.blockers[0].reasonCode,'dependency-changed');
    assert.equal(ref.readiness.acceptedReceipts[A],aGate);
    check('read-close-race',{refused:true,affectedIdsReturned:ref.readiness.unresolvedIds.includes(B),reasonCode:ref.readiness.blockers[0].reasonCode,affectedIds:ref.readiness.unresolvedIds,gateReasons:old.readiness.gateReasons,terminalEvents:journal('phase_disposition_recorded').length});
  } finally {fs.writeFileSync(file(B+'.input'),B);}
  const revived=ready();
  assert.equal(revived.nextAction,'close');
  const pids=await Promise.all([closeWithoutResponse(ctx,close(revived.revision)),closeWithoutResponse(ctx,close(revived.revision))]);
  assert.equal(new Set(pids).size,2);
  const closed=ready(), history=audit(), terminal=journal('phase_disposition_recorded');
  assert.equal(terminal.length,vectors['competing-closes'].terminalEvents);
  assert.equal(closed.terminal.disposition,'pass');
  check('competing-closes',{terminalEvents:terminal.length,pids,eventId:terminal[0].eventId});
  const recovered=JSON.parse(suite.success(item('close-admitted'),'recover committed close with fresh wrapper'));
  assert.equal(recovered.duplicate,true);
  assert.equal(recovered.terminal.closureKey,closed.terminal.closureKey);
  assert.deepEqual(audit(),history);
  check('ambiguous-response',{sameClosureKey:recovered.terminal.closureKey===closed.terminal.closureKey,acceptedReceiptUnchanged:recovered.acceptedReceipts[A]===aGate && recovered.acceptedReceipts[B]===bGate,terminalEvents:terminal.length,discardedResponses:pids.length,closureKey:closed.terminal.closureKey});
  const contrary=typed(ctx.cli(close(closed.revision,{...budgets,toolCalls:11})));
  assert.equal(contrary.reasonCode,'conflicting-close-replay');
  assert.deepEqual(audit(),history);
  check('conflicting-close-replay',{terminalEvents:journal('phase_disposition_recorded').length,refused:true,reasonCode:contrary.reasonCode,eventsAdded:audit().length-history.length});
  const startsBeforeRestart=starts().length;
  assert.deepEqual(ready(),closed);
  assert.deepEqual(ctx.inspect().membershipSha256,frozen);
  const eventReceipts=Object.fromEntries(history.filter(e=>e.kind.type==='scenario_decision_recorded')
    .map(e=>[e.kind.payload.decision.scenarioId,e.kind.payload.decision.receiptId]));
  assert.deepEqual(eventReceipts,closed.acceptedReceipts);
  assert.deepEqual(starts().map(s=>[s.id,s.kind]),[[A,'positive'],[A,'control'],[B,'positive'],[B,'control']]);
  assert.deepEqual(audit(),history);
  check('restart-read-only',{eventsAdded:audit().length-history.length,startsAdded:starts().length-startsBeforeRestart,sameNormalizedState:true,acceptedReceipts:eventReceipts,terminalEventId:terminal[0].eventId});
  assert.deepEqual(Object.keys(results).sort(),Object.keys(vectors).sort());
  return {candidateSha256:shaFile(binary),membershipSha256:frozen,starts:starts(),cases:results};
}

try {
  const observed=await exercise();
  fs.writeFileSync(values.output,JSON.stringify({status:'PASS',scratch,...observed},null,2),{mode:0o600,flag:'wx'});
} catch(error) {
  fs.writeFileSync(values.output,JSON.stringify({status:'FAIL',scratch,cases:results,error:error.message},null,2),{mode:0o600,flag:'wx'});
  throw error;
} finally { await suite.cleanup(); }
