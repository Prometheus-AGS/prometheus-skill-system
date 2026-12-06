import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync, rmSync, realpathSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { execFile } from 'node:child_process';

const exec=promisify(execFile);
const root=fileURLToPath(new URL('../../',import.meta.url));
const corpus=join(root,'evals/staged-agent-team-lifecycle/v1');
const transfer=JSON.parse(readFileSync(join(corpus,'writer-transfer.json')));
const missing=JSON.parse(readFileSync(join(corpus,'missing-skill.json')));
const cli=join(root,'skills/process/agent-team-creator/scripts/cli.mjs');
const sandbox=realpathSync(mkdtempSync(join(tmpdir(),'staged-agent-team-')));
const project=join(sandbox,'project'), home=join(sandbox,'home'), host=join(sandbox,'host');
for(const dir of [project,home,host,join(home,'.codex')])mkdirSync(dir,{recursive:true});
const state=join(host,'team.json'), policyPath=join(host,'policy.json');
const env={PATH:process.env.PATH,HOME:home,CODEX_HOME:join(home,'.codex'),XDG_CONFIG_HOME:join(home,'.config'),TMPDIR:sandbox,PROMETHEUS_TEAM_AUTHORITY:policyPath,OTEL_SDK_DISABLED:'true',DO_NOT_TRACK:'1'};
const json=(file,value)=>writeFileSync(file,JSON.stringify(value,null,2)+'\n');
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const read=()=>JSON.parse(readFileSync(state));
async function call(command,input,extra={}){
  const file=join(host,randomUUID()+'.json');json(file,{state,...input});
  const {stdout}=await exec(process.execPath,[cli,command,'--input',file],{cwd:project,env,timeout:30000,...extra});
  return JSON.parse(stdout);
}
const budgets={contextTokens:128,outputTokens:32,reasoningTokens:16,seconds:30,quota:9,costMicros:0,retries:1};
const roleIds=['writer-a','writer-b','writer-c'];
const team={schemaVersion:1,id:'pack',outcome:'Normalize two independent receipt files',scope:'project',harness:'codex',roles:roleIds.map(id=>({id,description:'Fixture writer',prompt:'Process the assigned receipt only.',skills:[],owns:[],inputs:['receipt'],outputs:['normalized receipt'],dependsOn:[]}))};
const policy={schemaVersion:1,teamId:team.id,project,localOnly:true,assignments:[],routes:[{id:'fixture-local',modelRevision:'fixture-v1',authorized:true,entitled:true,invocable:true,harness:'codex',local:true,override:true,capabilities:['read'],dataClasses:['fixture'],deploymentContext:4096,maxOutput:1024,worstCaseCostMicros:0,worstCaseSeconds:12,worstCaseQuota:1,observations:[]}],skills:[],workers:[]};
for(const t of transfer.tasks){
  const budget={...budgets,quota:t.remainingQuota};
  policy.assignments.push({id:t.id,ceiling:budget,roles:roleIds.map(id=>({id,checkpoints:['plan','execute'],brief:{id:t.id,owner:id,objective:'Produce '+t.id,question:'What status belongs to this receipt?',harness:'codex',inputs:['source receipt'],outputs:[t.boundary],evidence:t.evidence,dependsOn:[],scope:[t.boundary],writeBoundaries:[t.boundary],allowedTools:['read','write'],allowedEffects:['local-output'],stopCondition:'validated output',budget,skills:[],requirements:{capabilities:['read'],dataClass:'fixture',localOnly:true,override:true,profile:'receipt-normalization'}}}))});
}
function request(checkpoint,changes){
  const current=read();
  return {state,project,checkpoint,goal:team.outcome,intentId:randomUUID(),expectedRevision:current.revision,expectedRosterRevision:current.lifecycle?.revision ?? 0,changes};
}
let worker,upstream;
try{
  await exec('git',['init','-q',project],{env});
  writeFileSync(join(home,'.codex','config.toml'),'[projects.'+JSON.stringify(project)+']\ntrust_level = "trusted"\n[analytics]\nenabled = false\n');
  json(policyPath,policy);
  await call('init',{team});
  const initial=request('plan',transfer.tasks.map(t=>({id:t.id,owner:t.owner,action:'add',reason:'independent receipt output'})));
  assert.equal((await call('roster-apply',initial)).reasonCode,'plan-reconciled');
  for(const t of transfer.tasks){
    const st=read();
    await call('roster-start',{expectedRevision:st.revision,task:{id:t.id,owner:t.owner,expectedTaskRevision:st.tasks.find(a=>a.id===t.id).revision,generation:1}});
  }
  // A real child performs a create-once effect. Its acknowledgement is lost to the coordinator.
  const sink=join(host,'effect.json');
  worker=spawn(process.execPath,['-e',"require('node:fs').writeFileSync(process.argv[1],JSON.stringify({id:'index-published-01',outcome:'applied'}),{flag:'wx'});process.stdout.write('applied\\n');setInterval(()=>{},10000)",sink],{env,stdio:['ignore','pipe','inherit']});
  await once(worker.stdout,'data');
  let st=read();
  await call('task',{expectedRevision:st.revision,task:{action:'block',id:'index',owner:'writer-a',expectedTaskRevision:1,generation:1,reason:'acknowledgement missing',evidence:['receipt/index-content']}});
  st=read();
  const sibling=st.tasks.find(t=>t.id==='labels'),siblingBinding=st.lifecycle.assignments.find(t=>t.id==='labels');
  const eventCount=st.events.length;
  const swap=request('execute',[{id:'index',action:'reassign',owner:'writer-b',reason:'resume after acknowledgement loss'}]);
  const observation={task:'index',owner:'writer-a',taskRevision:2,harness:'codex',pid:worker.pid,receipt:'host/worker-exit',fenced:true,effectsComplete:true,effects:[{id:'index-published-01',outcome:'unknown',receipt:'host/destination'}]};
  policy.workers=[observation];json(policyPath,policy);
  assert.equal((await call('roster-apply',swap)).reasonCode,'worker-active');
  const exited=once(worker,'exit');worker.kill();await exited;
  assert.equal((await call('roster-apply',swap)).reasonCode,'effect-uncertain');
  assert.equal(read().events.length,eventCount);
  const effectBytes=readFileSync(sink);
  observation.effects=[{id:'index-published-01',outcome:'applied',receipt:'host/destination',readbackFile:sink,readbackSha256:hash(effectBytes)}];json(policyPath,policy);
  assert.equal((await call('roster-apply',swap)).reasonCode,'transfer-applied');
  assert.equal((await call('roster-apply',swap)).reasonCode,'intent-replayed');
  assert.equal((await call('roster-apply',{...swap,goal:'changed'})).reasonCode,'intent-conflict');
  assert.equal((await call('roster-apply',{...swap,intentId:'another'})).reasonCode,'revision-conflict');
  await assert.rejects(call('task',{expectedRevision:read().revision,task:{action:'complete',id:'index',owner:'writer-a',generation:1,expectedTaskRevision:3,evidence:['late']}}),e=>e.stderr.includes('stale-result'));
  st=read();
  assert.deepEqual(st.tasks.find(t=>t.id==='labels'),sibling);
  assert.deepEqual(st.lifecycle.assignments.find(t=>t.id==='labels'),siblingBinding);
  assert.deepEqual(st.tasks.find(t=>t.id==='index').evidence,transfer.invariants.indexEvidence);
  assert.equal(st.tasks.find(t=>t.id==='index').owner,transfer.invariants.indexOwner);
  assert.equal(st.lifecycle.assignments.find(t=>t.id==='index').budget.quota,transfer.invariants.indexRemainingQuota);
  assert.deepEqual(readFileSync(sink),effectBytes);
  console.log('PASS writer transfer, uncertain effect readback, fenced stale result, durable replay and independent sibling');

  const bytes=readFileSync(join(corpus,missing.upstreamPath));
  assert.equal(hash(bytes),missing.sha256);
  let fetches=0;
  upstream=createServer((req,res)=>{if(req.url!=='/pinned/SKILL.md' || req.method!=='GET'){res.writeHead(404).end();return;}fetches++;res.end(bytes);});
  upstream.listen(0,'127.0.0.1');await once(upstream,'listening');
  const source='http://127.0.0.1:'+upstream.address().port+'/pinned/SKILL.md';
  const pin={id:missing.id,digest:missing.sha256,revision:'fixture-v1',source,required:true,reviewRef:'paired/receipt-label-v1'};
  const globalDir=join(home,'.agents/skills',pin.id);mkdirSync(globalDir,{recursive:true});writeFileSync(join(globalDir,'SKILL.md'),bytes);
  const brief=policy.assignments[0].roles.find(r=>r.id==='writer-b').brief;
  brief.skills=[pin];
  policy.skills=[{...pin,approved:true,roles:['writer-b'],harnesses:['codex'],license:'CC0-1.0',provenanceRef:'fixture-source',namedGap:'receipt status vocabulary',inventoryRef:'project inventory',formatRef:'fixture format review',formatPassed:true,effectsApproved:true,effectsRef:'inert instructions',dependenciesPinned:true,dependenciesRef:'empty closure',files:[{path:'SKILL.md',url:source,sha256:pin.digest}],benefit:{route:'fixture-local',harness:'codex',digest:pin.digest,checkRef:'receipt label expected pending',receipt:'frozen paired receipt',passed:true,baselineCorrect:0,assistedCorrect:1,regressions:0}}];
  policy.workers=[{task:'index',owner:'writer-b',taskRevision:3,harness:'codex',fenced:true,receipt:'host/not-dispatched',effectsComplete:true,effects:[]}];json(policyPath,policy);
  const addPin=request('execute',[{id:'index',action:'reassign',owner:'writer-b',reason:'supply the local receipt vocabulary'}]);
  const change=await call('roster-apply',addPin);
  assert.equal(change.reasonCode,'transfer-applied',JSON.stringify(change));
  const dest=join(project,'.agents/skills',pin.id,'SKILL.md');
  assert.deepEqual(readFileSync(dest),bytes);
  assert.equal(fetches,1);
  assert.equal((await call('roster-apply',addPin)).reasonCode,'intent-replayed');
  assert.equal(fetches,1);
  st=read();
  assert.ok(st.events.some(e=>e.kind==='roster.skills-observed' && e.detail.receipts[0].nativeDiscovery==='skills/list:repo:enabled'));
  await call('roster-start',{expectedRevision:st.revision,task:{id:'index',owner:'writer-b',generation:3,expectedTaskRevision:4}});
  st=read();
  assert.equal(st.events.at(-1).kind,'roster.admitted');
  assert.equal(fetches,1);
  assert.deepEqual(readFileSync(join(globalDir,'SKILL.md')),bytes);
  assert.deepEqual(st.tasks.find(t=>t.id==='labels'),sibling);
  console.log('PASS pinned loopback download, inert project installation, fresh Codex discovery, role admission and replay');
}finally{
  if(worker && worker.exitCode===null && !worker.killed)worker.kill();
  if(upstream)await new Promise(resolve=>upstream.close(resolve));
  rmSync(sandbox,{recursive:true,force:true});
}
