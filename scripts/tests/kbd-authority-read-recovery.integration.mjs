#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {parseArgs} from 'node:util';
import {fileURLToPath} from 'node:url';
import {canonical} from './lib/kbd-phase-closure-adapter.mjs';
import {runProviderFixtureLineage} from './kbd-provider-fixture-recovery.integration.mjs';

const {values:{binary,mode}} = parseArgs({options:{binary:{type:'string'},mode:{type:'string'}}});
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const read = file => JSON.parse(fs.readFileSync(file,'utf8'));
const source = fs.realpathSync(process.env.KBD_PROVIDER_FIXTURE_SOURCE ?? path.join(os.homedir(),'Projects/prometheus/universal-agent-runtime'));
const phase = 'runtime-harness-gap-closure', scenario = 'KNOWLEDGE-01';
const projectDir = path.join(source,'.kbd-orchestrator');
const phaseDir = path.join(projectDir,'phases',phase);
const liveId = '643e9dd7a1316140bf5aa26327fa33bd9b385ababa1d0e21b8c314a3969960c3';
const item = path.join(phaseDir,'evidence/items',scenario,'focused-' + liveId);
const expected = read(path.join(item,'scoped-authority-native-readback.json'));
const authority = read(path.join(phaseDir,'amendments/knowledge-01-provider-verification-recovery.json'));
assert.equal(sha(canonical(authority)),liveId);
const predecessor = authority.correctedGrant;
const stamps = read(path.join(item,'authority-readback-diagnostic.json'));
const scopeRoot = name => path.join(source,'target',phase,'preflight',name);
const stage = scopeRoot('knowledge-01-scoped-authority');
const sourceReader = 'scripts/behaviors/support/runtime-harness-parent-b4-admission.mjs';
const standalone = fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url);
const historicalReader = path.join(os.homedir(),'.local/bin/prometheus.before-scoped-authority-001eecdb');
const baseReader = fs.realpathSync(process.env.KBD_AUTHORITY_READ_PREDECESSOR ??
  (fs.existsSync(historicalReader) ? historicalReader : path.join(os.homedir(),'.local/bin/prometheus')));
const baseDigest = '001eecdbfeff4a5989e0d551647d5bed479a39a7f1655604f232f5945c2961ac';
assert.equal(sha(fs.readFileSync(baseReader)),baseDigest);
const signedFunc = 'export function focusedKnowledgeSource(';
const functionOf = root => {
  const full = fs.readFileSync(path.join(root,sourceReader),'utf8');
  assert.equal(full.split(signedFunc).length,2);
  return full.slice(full.indexOf(signedFunc)).replace("const owner = 'harness-knowledge-evidence';","const owner = 'C1';")
    .replace("const scenario = 'KNOWLEDGE-01';","const scenario = 'TEXT-FIXTURE-01';");
};
const oldBody = functionOf(predecessor.preparedRoot), newBody = functionOf(stage);
const failure = 'Cannot verify canonical knowledge execution authority';
const guard = {kind:'uar.b4-guarded-command/v1',commandId:'case',disposition:'BLOCKED',cucumberStarts:0,reason:failure};

// Each controlled worker executes the actual CLI against its own signed disposable project. The
// inherited fixture namespace is required for disposable keys; real-project reads below use the
// exact stripped environment of the signed UAR launcher, with no fixture overrides.
const imports = `import assert from 'node:assert/strict'; import fs from 'node:fs';
import {spawnSync} from 'node:child_process'; import {createHash} from 'node:crypto'; import path from 'node:path';
`;
const workerReader = String.raw`
export function inspect(executable, project) {
  const bytes = fs.readFileSync(new URL(import.meta.url),'utf8');
  const match = bytes.match(/equal\(hash\(readFileSync\(executable\)\), '([0-9a-f]{64})',/);
  assert.equal(createHash('sha256').update(fs.readFileSync(executable)).digest('hex'), match[1]);
  const scoped = bytes.includes(["const state = inspect(['validation'", "'inspect-focus'"].join(', '));
  const position = process.argv[2] === 'control' ? 1 : 0;
  const args = scoped ? ['validation','inspect-focus','--phase','closure-phase','--scenario','TEXT-FIXTURE-01',
    '--prepared-root',process.cwd(),'--position',String(position)] : ['validation','inspect'];
  const result = spawnSync(executable,['kbd','--path',project,...args],{encoding:'utf8',timeout:90000,maxBuffer:8*1024*1024});
  assert.equal(result.status,0,result.stderr?.slice(0,512));
  const state = JSON.parse(result.stdout);
  if (scoped) {
    const entries = Object.entries(state.focusedGrants);
    assert.equal(entries.length,1);
    const [[id,record]] = entries;
    const ordered = value => value === null || typeof value !== 'object' ? JSON.stringify(value) :
      Array.isArray(value) ? '[' + value.map(ordered).join(',') + ']' :
      '{' + Object.keys(value).sort().map(k => JSON.stringify(k)+':'+ordered(value[k])).join(',') + '}';
    const manifestDigest = createHash('sha256').update(ordered(record.manifest)).digest('hex');
    const expected = JSON.parse(fs.readFileSync('reports/signed-expected.json'));
    assert.deepEqual([id,manifestDigest],[expected.id,expected.manifestSha256]);
    assert.equal(record.manifest.preparedRoot,process.cwd());
    assert.deepEqual(record.manifest.steps[position].argv,[process.execPath,path.relative(process.cwd(),process.argv[1]),...process.argv.slice(2)]);
    for(const [name, digest] of Object.entries(record.manifest.inputDigests))
      assert.equal(createHash('sha256').update(fs.readFileSync(name)).digest('hex'),digest);
    assert.equal(state.binding.planRevision,state.planRevision);
    assert.equal(state.binding.contractDigest,record.manifest.contractDigest);
    assert.equal(state.binding.scenarioDigests['TEXT-FIXTURE-01'],record.manifest.scenarioDigest);
    const gates=Object.values(state.activeGates);
    assert.equal(gates.length,1);
    assert.equal(gates[0].scope,'focused:'+id+':'+position);
    assert.equal(record.starts[position],gates[0].id??gates[0].gateId);
    if(position===1)assert.equal(state.latestGateReceipts['integration:focused:'+id+':0'].outcome,'passed');
    fs.writeFileSync('reports/scoped-'+position+'.json',JSON.stringify({id,position,gateId:record.starts[position],
      revision:state.revision,bytes:Buffer.byteLength(result.stdout)}),{flag:'wx'});
  }
  return state;
}
`;
function readerSource(digest, scoped=false) {
  const original = scoped ? newBody : oldBody;
  // After deployment the staged adapter pins the published reader instead of the build-time baseline.
  const pin = original.match(/equal\(hash\(readFileSync\(executable\)\), '([a-f0-9]{64})',/)?.[1];
  assert.ok(pin === baseDigest || (scoped && pin === '3313620801907aeaefcbf4f30e64d35360d2e28b5a66cd619888529ee1738a04'));
  assert.equal(original.split(pin).length,2);
  return imports + original.replace(pin,digest) + workerReader;
}
const hook = String.raw`
const selected = Object.values(state.focusedGrants).find(row => row.manifest.preparedRoot === process.cwd());
assert.ok(selected);
if (selected.manifest.nonce === 'provider') {
  // Provoke an actual buffered subprocess refusal before entering the disposable behavior.
  // The byte count is calibrated from the retained UAR failure, not a UAR product start.
  const {spawnSync} = await import('node:child_process');
  const operation = ['-e','process.stdout.write(Buffer.alloc(Number(process.argv[1]), 32))',String(config.authorityBytes)];
  const opts = {encoding:'buffer',timeout:60000,maxBuffer:32*1024*1024};
  const began=performance.now();
  const limited=spawnSync(process.execPath,operation,opts);
  const elapsedMs=Math.ceil(performance.now()-began);
  assert.equal(limited.error?.code,'ENOBUFS'); assert.ok(limited.stdout.length >= opts.maxBuffer);
  const complete=spawnSync(process.execPath,operation,{...opts,maxBuffer:config.authorityBytes+65536});
  assert.equal(complete.status,0); assert.equal(complete.stdout.length,config.authorityBytes);
  const diagnostic={reader:{status:limited.status,signal:limited.signal,code:limited.error.code,bytes:limited.stdout.length,elapsedMs,stderr:limited.stderr.toString()},
    completeRead:{exit:complete.status,signal:complete.signal,bytes:complete.stdout.length,
      sha256:createHash('sha256').update(complete.stdout).digest('hex'),stderr:complete.stderr.toString()}};
  fs.writeFileSync('reports/authority-diagnostic.json',JSON.stringify(diagnostic),{flag:'wx'});
  console.error(JSON.stringify(config.authorityGuard));
  console.error('Error: '+config.authorityGuard.reason);
  process.exit(1);
}
fs.appendFileSync('reports/behavior-starts.ndjson',JSON.stringify({step,pid:process.pid})+'\n');
`;

function journalHashes() {
  const dir = path.join(os.homedir(),'Library/Application Support/prometheus/kbd/projects',predecessor.projectId,'replicas');
  const replicas=fs.readdirSync(dir).filter(entry=>fs.existsSync(path.join(dir,entry,'events.jsonl'))).sort();
  assert.ok(replicas.length > 0);
  return Object.fromEntries(replicas.map(entry=>[entry,sha(fs.readFileSync(path.join(dir,entry,'events.jsonl')))]));
}
function fullLedgerProbes() {
  const frozen = read(path.join(projectDir,'validation-scope-177.json'));
  assert.equal(frozen.changeCount,177);
  const before = journalHashes(), probes = [];
  const waypoint = () => read(path.join(projectDir,'current-waypoint.json'));
  assert.equal(waypoint().revision,expected.revision);
  for(let i=0;i<2;i++) {
    const started=performance.now();
    const result=spawnSync(binary,['kbd','--path',source,'validation','inspect-focus','--phase',phase,'--scenario',scenario,
      '--prepared-root',predecessor.preparedRoot,'--position',String(i)],{encoding:'utf8',timeout:90000,
      maxBuffer:8*1024*1024,env:{PATH:'/usr/bin:/bin',PROMETHEUS_KBD_CONTROL_PLANE:'0'}});
    const elapsedMs=Math.ceil(performance.now()-started), bytes=Buffer.byteLength(result.stdout??'');
    assert.ok(result.status===0 && !result.signal && !result.error && elapsedMs<=90000 && bytes>0 && bytes<=8*1024*1024,
      JSON.stringify({position:i,elapsedMs,bytes,status:result.status,signal:result.signal,error:result.error?.code,stderr:result.stderr?.slice(0,200)}));
    const value=JSON.parse(result.stdout);
    assert.deepEqual([value.projectId,value.runId,value.planRevision,value.revision,value.membershipSha256,value.validationFreeze.membershipSha256],
      [predecessor.projectId,predecessor.runId,predecessor.planRevision,expected.revision,expected.membershipSha256,expected.membershipSha256]);
    assert.deepEqual([value.activePath.phaseId,value.activePath.changeId,value.activePath.taskId],[phase,predecessor.ownerChange,predecessor.ownerTask]);
    assert.deepEqual(Object.keys(value.focusedGrants),[liveId]);
    const record=value.focusedGrants[liveId];
    assert.equal(sha(canonical(record.manifest)),sha(canonical(predecessor)));
    assert.deepEqual(record.starts,expected.starts);
    assert.deepEqual(value.activeGates,{});
    assert.deepEqual(value.binding.scenarioDigests,{[scenario]:predecessor.scenarioDigest});
    assert.deepEqual([value.binding.planRevision,value.binding.contractDigest],[predecessor.planRevision,predecessor.contractDigest]);
    assert.deepEqual(Object.values(value.latestGateReceipts),expected.receipts);
    const probe = {position:i,revision:value.revision,elapsedMs,bytes,withinFormerDeadline:elapsedMs<=60000,grant:liveId,gate:expected.starts[0]};
    probes.push(probe);
    console.log(JSON.stringify({kind:'kbd.qualification-authority-latency/v1',...probe}));
  }
  assert.equal(waypoint().revision,expected.revision);
  assert.deepEqual(journalHashes(),before);
  const result = {total:177,probes,journals:before};
  console.log(JSON.stringify({kind:'kbd.qualification-full-journal-read/v1',...result}));
  return result;
}
export async function runAuthorityReadLineage(extension) {
const liveRead = !extension && mode==='accepted' ? fullLedgerProbes() : null;
return runProviderFixtureLineage({
  files: extension?.files, prepare: extension?.prepare, buildCommands: extension?.buildCommands,
  providerReader:baseReader,readerSource,beforeBehavior:hook + (extension?.worker ?? ''),failure,
  fixture:{...extension?.fixture,authorityBytes:stamps.completeRead.bytes,authorityGuard:guard},
  async continue({ctx,suite,current,corrected,correctedFiles,id:providerId,originalId,diagId,textId,first,second,third,fourth,
    membershipSha256,binding,reader,sha:hashFile,stage:prepare,edit,ledger,dispatch,deny,recover,launches,checkArchive,selectCandidate,retain,spend,summary,preserved,imported}) {
    const leaf=ledger(providerId);
    const pin=file=>({path:path.relative(ctx.project,file),sha256:hashFile(file)});
    const keep=(name,content)=>{retain(leaf,name,content);return pin(path.join(leaf,name));};
    const attempt=read(path.join(leaf,'attempt.json'));
    const [cmd]=attempt.commands;
    assert.equal(cmd.gateId,fourth.gate.gateId);
    const failedStreams=fs.readFileSync(path.join(leaf,cmd.stderr.path),'utf8').trim().split('\n');
    assert.ok(failedStreams.includes(JSON.stringify(guard)));
    assert.ok(!fs.existsSync(path.join(corrected.preparedRoot,'reports/behavior-starts.ndjson')));
    const diagnosis=keep('authority-readback-diagnostic.json',fs.readFileSync(path.join(corrected.preparedRoot,'reports/authority-diagnostic.json')));
    const terminal=keep('disposable-resource-terminal.json',JSON.stringify({kind:'kbd.authority-read-resource-terminal/v1',grant:providerId,
      gateId:cmd.gateId,gateExitCode:cmd.exitCode,guard,stderrSha256:cmd.stderr.sha256,focusedFixtureContainerCreateCountDuringCaseWindow:0}));
    retain(ctx.base,'authority-observation.json',JSON.stringify({status:'BLOCKED',attempted:'A disposable native gate started its launcher.',
      observed:'An actual bounded subprocess read exceeded its output cap before the disposable behavior entered.',
      evidence:[cmd.stdout.path,cmd.stderr.path],sourceDigests:{[diagnosis.path]:diagnosis.sha256,[terminal.path]:terminal.sha256}}));
    suite.success(dispatch('record',providerId,['--entry',path.join(ctx.base,'authority-observation.json')]),'record bounded read refusal');
    const observation=pin(path.join(leaf,'observation.json'));
    const authorityReader = extension?.authorityReader ?? current;
    const files={...correctedFiles,[reader]:readerSource(hashFile(authorityReader),true)};
    const fixed={...corrected,...prepare('authority',files)};
    const payload={kind:'kbd.focused-authority-read-recovery/v1',rootGrantSha256:originalId,originalGrantSha256:providerId,
      failedGateId:fourth.gate.gateId,failedReceiptSha256:sha(canonical(fourth.gate)),membershipSha256,bindingRevision:binding.bindingRevision,
      fixtureEnv:'FIXTURE_SET',predecessorAttempt:fourth.attempt,settlement:fourth.settlement,authorityReadback:diagnosis,observation,
      correctedGrant:fixed,reader:{...edit(corrected,fixed,reader),previousCliSha256:baseDigest,qualifiedCliSha256:hashFile(authorityReader)}};
    selectCandidate(authorityReader);
    const before=ctx.inspect();
    const receipt=(state,id,index)=>state.latestGateReceipts['integration:focused:'+id+':'+index];
    assert.equal(launches().length,4);
    if(!extension && mode==='denied'){
      const reject=(label,modify,pattern)=>{const bad=structuredClone(payload);modify(bad);deny(label,recover(bad,label),pattern);};
      reject('unrelated-frozen-input',p=>{p.correctedGrant.inputDigests['target/packets/fixture-set.json']='f'.repeat(64);},/immutable|input/);
      reject('stale-predecessor-receipt',p=>{p.failedReceiptSha256=fourth.attempt.sha256;},/settled failure|receipt/);
      const altered=path.join(ctx.project,terminal.path),original=fs.readFileSync(altered);
      const obsFile=path.join(ctx.project,observation.path),obsBytes=fs.readFileSync(obsFile);
      try {
        const adverse={...JSON.parse(original),focusedFixtureContainerCreateCountDuringCaseWindow:1};
        fs.writeFileSync(altered,JSON.stringify(adverse));
        const changed=JSON.parse(obsBytes);changed.sourceDigests[terminal.path]=hashFile(altered);
        fs.writeFileSync(obsFile,JSON.stringify(changed));
        reject('contradictory-product-start',p=>{p.observation=pin(obsFile);},/zero|terminal|resource|start/i);
      }finally{fs.writeFileSync(altered,original);fs.writeFileSync(obsFile,obsBytes);}
      assert.deepEqual(ctx.inspect().focusedGrants,before.focusedGrants);
      assert.equal(launches().length,4);
    }
    const signed=ctx.sign(payload,'authority-reviewed');
    const admit=()=>ctx.cli(['validation','recover-focus','--authorization',signed.authorization,'--signature',signed.signature]);
    summary.operation='admit scoped authority reader';
    const id=JSON.parse(suite.success(admit(),'admit exact reader recovery')).grantSha256;
    assert.equal(id,sha(canonical(payload)));
    retain(fixed.preparedRoot,'reports/signed-expected.json',JSON.stringify({id,manifestSha256:sha(canonical(payload.correctedGrant))}));
    if(!extension && mode==='denied'){
      const args=['validation','inspect-focus','--phase',ctx.phase,'--scenario',fixed.scenarioId,'--prepared-root'];
      deny('wrong-prepared-root',ctx.cli([...args,ctx.project,'--position','0']),/no focused grant matches/i);
      deny('wrong-position',ctx.cli([...args,fixed.preparedRoot,'--position','8']),/position/i);
    }
    if (extension) {
      const fifth = spend(id,5,extension.failure);
      return extension.continue({ctx,suite,current,fixed,files,originalId,diagId,textId,providerId,id,first,second,third,fourth,fifth,
        membershipSha256,binding,reader,readerSource,sha:hashFile,stage:prepare,edit,ledger,dispatch,deny,recover,launches,
        checkArchive,selectCandidate,retain,spend,summary,imported,preserved:[...preserved,observation,diagnosis,terminal]});
    }
    const gate=i=>ctx.cli(['gate','run','--kind','integration','--scope','focused:'+id+':'+i,'--',...fixed.steps[i].argv]);
    deny('early-control',gate(1),/predecessor/);
    deny('replay-recovery',admit(),/spent|incompatible|already/);
    const zero=ctx.json(['validation','inspect-focus','--phase',ctx.phase,'--scenario',fixed.scenarioId,'--prepared-root',fixed.preparedRoot,'--position','0']);
    assert.deepEqual(zero.focusedGrants[id].starts,{});
    assert.deepEqual(zero.activeGates,{});
    summary.operation='dispatch scoped disposable pair';
    suite.success(dispatch('run',id),'dispatch scoped pair');
    const after=ctx.inspect(),last=receipt(after,id,0),control=receipt(after,id,1);
    assert.deepEqual([last?.outcome,control?.outcome],['passed','passed']);
    assert.deepEqual(after.focusedGrants[id].starts,{'0':last.gateId,'1':control.gateId});
    assert.equal(after.focusedGrants[id].recoveredFrom,providerId);
    assert.ok(last.sourceRevision<control.sourceRevision);
    const scoped=[0,1].map(i=>read(path.join(fixed.preparedRoot,'reports/scoped-'+i+'.json')));
    for(const row of scoped)assert.deepEqual([row.id,row.gateId],[id,[last,control][row.position].gateId]);
    deny('spent-case',gate(0),/spent/);deny('spent-control',gate(1),/spent/);
    assert.deepEqual(after.activeGates,{});
    assert.deepEqual(after.validationFreeze,before.validationFreeze);
    assert.equal(after.membershipSha256,membershipSha256);
    for(const prior of [originalId,diagId,textId,providerId]){
      assert.deepEqual(after.focusedGrants[prior],before.focusedGrants[prior]);
      assert.deepEqual(receipt(before,prior,0),receipt(after,prior,0));
      assert.equal(receipt(after,prior,1),undefined);
    }
    for(const hold of [...preserved,...[first,second,third,fourth].flatMap(row=>[row.attempt,row.settlement]),observation,diagnosis,terminal])
      assert.equal(hashFile(path.join(ctx.project,hold.path)),hold.sha256);
    for(const [file,digest] of Object.entries(imported))assert.equal(hashFile(path.join(ctx.project,file)),digest);
    checkArchive();
    const ended=launches();
    assert.deepEqual(ended.map(row=>row.step),['case','case','case','case','case','control']);
    assert.deepEqual(ended.slice(4).map(row=>row.cwd),[fixed.preparedRoot,fixed.preparedRoot]);
    assert.deepEqual(fs.readFileSync(path.join(fixed.preparedRoot,'reports/behavior-starts.ndjson'),'utf8').trim()
      .split('\n').map(line=>JSON.parse(line).step),['case','control']);
    for(const row of ended)assert.throws(()=>process.kill(row.pid,0),{code:'ESRCH'});
    summary.receipts.push(last,control);
    console.log(JSON.stringify({...summary,mode,operation:'complete',verdict:'PASS',baselineSha256:baseDigest,
      qualifiedCliSha256:hashFile(current),id,membershipSha256,liveRead,activeReads:scoped,
      starts:ended.map(({step,pid})=>({step,pid})),priorZeroBehavior:providerId}));
  },
});
}

if (standalone) await runAuthorityReadLineage();
