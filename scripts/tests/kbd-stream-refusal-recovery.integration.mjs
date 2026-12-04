#!/usr/bin/env node
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';
import { runAuthorityReadLineage } from './kbd-authority-read-recovery.integration.mjs';

const standalone = fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url);
const { values: { mode } } = parseArgs({ options: { binary: { type: 'string' }, mode: { type: 'string' } } });
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const read = file => JSON.parse(fs.readFileSync(file));
const encode = value => JSON.stringify(value) + '\n';
const authorityReader = fs.realpathSync(process.env.KBD_STREAM_PREDECESSOR ?? path.join(os.homedir(), '.local/bin/prometheus'));
const ancestorDigest = '3313620801907aeaefcbf4f30e64d35360d2e28b5a66cd619888529ee1738a04';
assert.equal(sha(fs.readFileSync(authorityReader)), ancestorDigest);
const uar = fs.realpathSync(process.env.KBD_PROVIDER_FIXTURE_SOURCE ?? path.join(os.homedir(), 'Projects/prometheus/universal-agent-runtime'));
const stageParent = path.join(uar, 'target/runtime-harness-gap-closure/preflight');
const historicalRoot = path.join(stageParent, 'knowledge-01-scoped-authority');
const diagnosticsRoot = path.join(stageParent, 'knowledge-01-stream-refusal');
const prefix = 'scripts/behaviors/support/runtime-harness-parent-b4-knowledge-venue-';
const cases = prefix + 'cases.mjs', store = prefix + 'store.mjs';
const fixturePath = 'target/packets/fixture-set.json', planPath = 'target/packets/knowledge-plan.json';
const venues = ['linux', 'macos'];
const rustc = fs.realpathSync(process.env.KBD_STREAM_QUALIFICATION_RUSTC ??
  path.join(os.homedir(), '.rustup/toolchains/stable-' + (process.arch === 'arm64' ? 'aarch64' : 'x86_64') + '-apple-darwin/bin/rustc'));
const nativePath = name => 'artifacts/' + name + '/uar';
const buildDir = 'target/runtime-harness-gap-closure/b4-build';
const outputName = v => buildDir + '/' + v + '/server-full/debug/universal-agent-runtime';
const recipes = Object.fromEntries(venues.map(v => [v, [rustc, 'src/main.rs', '--cfg', v + '_fixture', '-o', outputName(v)]]));
const commandId = v => v === 'macos' ? 'macos-build-server-full' : 'build-server-full';
const buildCommands = venues.map(v => ({ id: commandId(v), kind: 'build', cwd: '.', argv: recipes[v] }));
const failure = 'The candidate did not admit the independent event stream';
const oldSource = 'fn main() { println!("refused"); }\n';
const newSource = [
  'fn main() {',
  '    let venue = if cfg!(linux_fixture) { "linux" } else { "macos" };',
  '    if std::env::args().nth(1).as_deref() == Some("revoked") {',
  '        println!("denied");',
  '    } else {',
  '        println!("visible-{venue}");',
  '    }',
  '}',
  '',
].join('\n');
const inventory = source => encode({ kind:'uar.graph06-source-file-inventory/v1',
  regular:{ 'src/main.rs':{execBits:0,sha256:sha(source)} },links:{},runtimeStarts:0 });
const firstSourceDigest = sha(inventory(oldSource));
const oldRuntimes = {};
const witnessSourceFiles = Object.fromEntries([cases, store].map(name => [name, fs.readFileSync(path.join(historicalRoot, name))]));

function historicalFailure() {
  const id = 'c6383ae11ea016228b8ab7243d79e088061a40e3f6ef58e5a403a04d668a771c';
  const item = path.join(uar,'.kbd-orchestrator/phases/runtime-harness-gap-closure/evidence/items/KNOWLEDGE-01/focused-' + id);
  const attempt = read(path.join(item, 'attempt.json'));
  assert.equal(attempt.attemptId,id);
  const [command] = attempt.commands;
  assert.deepEqual([attempt.commands.length,command.kind,command.outcome,command.exitCode],[1,'scenario','failed',1]);
  const stderr = fs.readFileSync(path.join(item,command.stderr.path));
  assert.equal(sha(stderr),command.stderr.sha256);
  assert.ok(stderr.toString().split('\n').includes('403 !== 200'));
  const guard = read(path.join(item,'case-guard.json'));
  const venue = read(path.join(item,'passive-scoped-authority-provider-venue.json'));
  assert.deepEqual([guard.focusGrantId,guard.cucumberStarts,venue.macos.stream.caseRowIdentifiedInStderr,
    venue.control.dispatchRecorded],[id,1,false,false]);
  return {grant:id,gate:command.gateId,stderrSha256:command.stderr.sha256,row:null};
}
const historical = historicalFailure();

// The disposable service reproduces the *public refusal shape*. It neither executes UAR nor attributes the historical row.
const worker = String.raw`
if (selected.manifest.nonce === 'authority') {
  const refusal = createServer((req,res) => { assert.equal(req.url,'/stream'); res.writeHead(403); res.end('denied'); });
  const listening = once(refusal,'listening'); refusal.listen(0,'127.0.0.1'); await listening;
  let status;
  try {
    const response = await fetch('http://127.0.0.1:'+refusal.address().port+'/stream',{signal:AbortSignal.timeout(5000)});
    status = response.status; await response.text();
  } finally {
    const closed=once(refusal,'close'); refusal.close(); refusal.closeAllConnections(); await closed;
  }
  assert.equal(status,403);
  const focusGrantId=Object.keys(state.focusedGrants).find(id=>state.focusedGrants[id]===selected);
  const refusalGuard={kind:'uar.b4-guarded-command/v1',commandId:step,disposition:'UNRECONCILED_CHILD',
    cucumberStarts:1,focusGrantId,contractDigest:selected.manifest.contractDigest,candidateSourceSha256:config.candidateSourceSha256};
  const message='The candidate did not admit the independent event stream';
  console.error('B4 native graph worker failed: '+message);
  console.error(status+' !== 200');
  console.error(JSON.stringify(refusalGuard));
  console.error('Error: '+message);
  process.exit(1);
}
if (selected.manifest.nonce === 'stream') {
  const {spawnSync}=await import('node:child_process');
  for (const venue of ['linux','macos']) {
    const pin=config.knowledge.venues[venue].runtime;
    assert.equal(createHash('sha256').update(fs.readFileSync(pin.path)).digest('hex'),pin.sha256);
    const r=spawnSync('./'+pin.path,step==='control'?['revoked']:[],{encoding:'utf8'});
    assert.ifError(r.error); assert.equal(r.status,0,r.stderr);
    assert.equal(r.stdout.trim(),step==='control'?'denied':'visible-'+venue);
  }
}
`;

const controller = String.raw`import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
const cfg=JSON.parse(fs.readFileSync(process.env.UAR_STREAM_BUILD_CONFIG));
const digest=file=>createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const pin=file=>({path:file,sha256:digest(file)});
const write=(file,body)=>fs.writeFileSync(file,JSON.stringify(body)+'\n',{flag:'wx',mode:0o600});
const r=spawnSync(cfg.cli,['kbd','--path',cfg.project,'validation','inspect-focus','--phase',cfg.phase,
  '--scenario',cfg.scenario,'--prepared-root',process.cwd(),'--position','0'],{encoding:'utf8',env:cfg.fixtureEnv});
assert.ifError(r.error); assert.equal(r.status,0,r.stderr);
const state=JSON.parse(r.stdout);
assert.equal(Object.keys(state.focusedGrants).length,1);
const [[id,record]]=Object.entries(state.focusedGrants);
const [gate]=Object.keys(state.activeGates);
assert.equal(record.starts[0],gate); assert.equal(state.activeGates[gate].scope,'focused:'+id+':0');
const builds=[];
for(const [venue,cmd] of [['linux',cfg.build.commands[0]],['macos',cfg.build.commands[1]]]) {
  const physicalStart=venue+'/'+cmd.id, artifactPath=cmd.argv.at(-1);
  const logPath=cfg.buildDir+'/receipts/graph-build-'+venue+'-'+cmd.id+'.log';
  fs.mkdirSync(path.dirname('stage/'+artifactPath),{recursive:true});
  fs.mkdirSync(path.dirname('stage/'+logPath),{recursive:true});
  const result=spawnSync(cmd.argv[0],cmd.argv.slice(1),{encoding:'utf8',cwd:'stage',env:{PATH:'/usr/bin:/bin'},timeout:20000});
  assert.ifError(result.error); assert.equal(result.status,0,result.stderr); assert.equal(result.signal,null);
  fs.writeFileSync('stage/'+logPath,result.stdout+result.stderr,{flag:'wx',mode:0o600});
  const receipt='stage/'+logPath.replace(/\.log$/,'.json');
  write(receipt,{kind:'uar.b4-native-build-observation/v1',lineage:{venue,contractDigest:record.manifest.contractDigest,
    candidateSourceSha256:cfg.candidateSourceSha256},observation:{physicalStart,cwd:'.',argv:cmd.argv,exitCode:result.status,signal:result.signal,
    childSettled:true,logPath,logSha256:digest('stage/'+logPath),artifactPath,artifactSha256:digest('stage/'+artifactPath)}});
  builds.push({venue,receipt:pin(receipt),log:pin('stage/'+logPath)});
}
write(cfg.resultPath,{kind:'kbd.stream-build-result/v1',grantSha256:id,gateId:gate,source:cfg.source,builds});
`;
function diff(before,after,name) {
  const result=spawnSync('/usr/bin/diff',['-U','3','-L','a/'+name,'-L','b/'+name,before,after],{encoding:'utf8'});
  assert.ifError(result.error); assert.equal(result.status,1,result.stderr); return result.stdout;
}
function receipt(state,id,index) { return state.latestGateReceipts['integration:focused:'+id+':'+index]; }

// A follow-up qualification extends this lineage after its stream case fails.
export const streamFixture = Object.freeze({ inventory, recipes, controller, buildCommands, outputName, nativePath, venues,
  planPath, fixturePath, buildDir, diff, receipt, encode, read, sha, newSource, historicalRoot });

export async function runStreamLineage(extension) {
return runAuthorityReadLineage({
  authorityReader, worker: (extension?.worker ?? '') + worker, failure, buildCommands,
  files: { ...witnessSourceFiles, ...extension?.files },
  prepare({ctx,binding}) {
    // Both slots are disposable local builds on the Intel qualification host.
    assert.equal(process.arch,'x64');
    for (const [venue,program] of [['linux','/usr/bin/false'],['macos','/usr/bin/true']]) {
      const out=path.join(ctx.base,'baseline-'+venue);
      const slice=ctx.command('/usr/bin/lipo',['-thin','x86_64',program,'-output',out]);
      assert.ifError(slice.error); assert.equal(slice.status,0,slice.stderr);
      oldRuntimes[nativePath(venue)]=fs.readFileSync(out);
    }
    const pins = Object.fromEntries(venues.map(v=>[v,{path:nativePath(v),sha256:sha(oldRuntimes[nativePath(v)])}]));
    const bindingFields = { contractDigest:binding.contractDigest,candidateSourceSha256:firstSourceDigest };
    return {files:{...oldRuntimes,[planPath]:encode(bindingFields)},fixture:{...bindingFields,knowledge:{
      venues:Object.fromEntries(venues.map(v=>[v,{runtime:pins[v]}]))},
      commands:{case:{variants:[{inputs:pins}]}}}};
  },
  async continue({ctx,suite,current,fixed,files,originalId,diagId,textId,providerId,id,first,second,third,fourth,fifth,
    membershipSha256,binding,reader,readerSource,sha:hashFile,stage,edit,ledger,dispatch,deny,recover,launches,
    checkArchive,selectCandidate,retain,spend,summary,imported,preserved}) {
    const leaf=ledger(id);
    const pin=(root,file)=>({path:path.relative(root,file),sha256:hashFile(file)});
    const keep=(name,content)=>{retain(leaf,name,content);return pin(ctx.project,path.join(leaf,name));};
    const attempt=read(path.join(leaf,'attempt.json'));
    const [cmd]=attempt.commands;
    const lines=fs.readFileSync(path.join(leaf,cmd.stderr.path),'utf8').split('\n');
    const guarded=lines.filter(l=>l.startsWith('{"kind":"uar.b4-guarded-command/v1"')).map(JSON.parse);
    assert.equal(guarded.length,1);
    const guard=keep('case-guard.json',encode(guarded[0]));
    retain(ctx.base,'stream-blocked.json',encode({status:'BLOCKED',attempted:'Disposable owner stream read.',
      observed:'One worker received HTTP 403. Its row was not retained. No control start.',
      evidence:[cmd.stdout.path,cmd.stderr.path],sourceDigests:{[guard.path]:guard.sha256}}));
    suite.success(dispatch('record',id,['--entry',path.join(ctx.base,'stream-blocked.json')]),'record physically failed stream');
    const observation=pin(ctx.project,path.join(leaf,'observation.json'));
    const sourcePath=path.join(ctx.project,'src/main.rs');
    fs.mkdirSync(path.dirname(sourcePath),{recursive:true});
    const git=(...args)=>suite.success(ctx.command('/usr/bin/git',args),'disposable Git '+args[0]).trim();
    git('init','-q');
    function commit(code,message) {
      fs.writeFileSync(sourcePath,code); git('add','--','src/main.rs');
      git('-c','user.name=Fixture','-c','user.email=fixture@kbd.test','-c','commit.gpgSign=false','commit','-q','-m',message);
      return git('rev-parse','HEAD');
    }
    const priorCommit=commit(oldSource,'Baseline owner-stream fixture');
    const baseTree=git('rev-parse','HEAD^{tree}');
    fs.writeFileSync(sourcePath,newSource); git('add','--','src/main.rs');
    const source={beforeSha256:firstSourceDigest,afterSha256:sha(inventory(newSource)),priorCommit,commit:priorCommit,tree:git('write-tree')};
    assert.notEqual(source.tree,baseTree);
    const patchBytes=suite.success(ctx.command('/usr/bin/git',['diff','--no-color','--no-ext-diff','--no-textconv',
      '--no-renames','--abbrev=8','--src-prefix=a/','--dst-prefix=b/',priorCommit,source.tree,'--']),'diff immutable Rust inputs');
    const productPatch=keep('stream-product.patch',patchBytes);
    const sourceReview=keep('stream-product-review.json',encode({kind:'kbd.stream-product-review/v1',outcome:'approved',
      source,originalGrantSha256:id,failedGateId:cmd.gateId,patchSha256:productPatch.sha256}));
    const common={rootGrantSha256:originalId,originalGrantSha256:id,failedGateId:fifth.gate.gateId,
      failedReceiptSha256:sha(canonical(fifth.gate)),membershipSha256,bindingRevision:binding.bindingRevision,
      fixtureEnv:'FIXTURE_SET',predecessorAttempt:fifth.attempt,settlement:fifth.settlement,observation};
    const ctl='stream-build.mjs', cfg='stream-build.json', resultPath='reports/build-result.json', inventoryFile='source-inventory.json';
    const buildConfig={source,gitCommit:source.commit,gitTree:source.tree,candidateSourceSha256:source.afterSha256,
      build:{commands:buildCommands},cli:current,project:ctx.project,phase:ctx.phase,scenario:fixed.scenarioId,
      fixtureEnv:ctx.env,resultPath,buildDir};
    const inputs={ [ctl]:controller,[cfg]:encode(buildConfig),[inventoryFile]:inventory(newSource),
      'original-source-inventory.json':inventory(oldSource),'stage/src/main.rs':newSource };
    const originalCase=fixed.steps[0];
    const buildGrant={...fixed,...stage('stream-build',inputs),steps:[{...originalCase,commandRef:'build-server-full',
      argv:[originalCase.argv[0],ctl],env:{PATH:originalCase.env.PATH,UAR_STREAM_BUILD_CONFIG:cfg}}]};
    const anchor=name=>({path:name,sha256:buildGrant.inputDigests[name]});
    function reviewController(name, candidate, pins) {
      return keep(name,encode({kind:'kbd.stream-build-controller-review/v1',originalGrantSha256:id,failedGateId:cmd.gateId,
        outcome:'approved',reviewer:'disposable-build-reviewer',source:candidate,controller:anchor(ctl),config:anchor(cfg),
        recipes,inputMapSha256:sha(canonical(pins))}));
    }
    const controllerReview=reviewController('stream-controller-review.json',source,buildGrant.inputDigests);
    const build={kind:'kbd.focused-stream-refusal-build/v1',...common,correctedGrant:buildGrant,
      streamBuild:{source,sourceReview,productPatch,controllerReview,sourceInventory:anchor(inventoryFile),controller:anchor(ctl),
        config:anchor(cfg),resultPath,recipes}};
    const gate=(grantId,manifest,i)=>ctx.cli(['gate','run','--kind','integration','--scope','focused:'+grantId+':'+i,'--',...manifest.steps[i].argv]);
    const streamReader=extension?.streamReader ?? current;
    selectCandidate(streamReader);
    const before=ctx.inspect();
    const ancestors=[originalId,diagId,textId,providerId,id];
    assert.deepEqual(Object.keys(before.focusedGrants).sort(),[...ancestors].sort());
    assert.deepEqual(launches().map(r=>r.step),Array(5).fill('case'));
    const reject=(label,object,mutate,pattern)=>{
      const modified=structuredClone(object);mutate(modified);
      deny(label,recover(modified,label),pattern);
    };
    if(!extension && mode==='denied') {
      reject('wrong-failed-stream-receipt',build,p=>{p.failedReceiptSha256=fourth.attempt.sha256;},/receipt|settled|failure/i);
      const baseSource={...source,tree:baseTree};
      const baseReview=keep('stream-base-tree-review.json',encode({kind:'kbd.stream-product-review/v1',outcome:'approved',
        source:baseSource,originalGrantSha256:id,failedGateId:cmd.gateId,patchSha256:productPatch.sha256}));
      reject('unchanged-base-tree',build,p=>{p.streamBuild.source=baseSource;p.streamBuild.sourceReview=baseReview;
        p.streamBuild.controllerReview=reviewController('base-tree-controller-review.json',baseSource,p.correctedGrant.inputDigests);},/derivative|source|tree|native build setup/i);
      const stagedSource=path.join(buildGrant.preparedRoot,'stage/src/main.rs');
      fs.appendFileSync(stagedSource,'// extra unreviewed source\n');
      try {
        reject('unreviewed-staged-source',build,p=>{p.correctedGrant.inputDigests['stage/src/main.rs']=hashFile(stagedSource);
          p.streamBuild.controllerReview=reviewController('altered-controller-review.json',source,p.correctedGrant.inputDigests);},
          /digest|hash|changed|evidence|artifact|match/i);
      } finally { fs.writeFileSync(stagedSource,newSource); }
      reject('changed-source-review',build,p=>{p.streamBuild.sourceReview.sha256='f'.repeat(64);},/digest|hash|changed|evidence/i);
      reject('unsettled-stream-resources',build,p=>{p.settlement=fourth.settlement;},/settle|attempt|evidence/i);
      reject('unadopted-build-recipe',build,p=>{p.streamBuild.recipes.linux=[rustc,'--version'];},/recipe|contract|build/i);
      assert.deepEqual(ctx.inspect().focusedGrants,before.focusedGrants);
      assert.ok(!fs.existsSync(path.join(buildGrant.preparedRoot,resultPath)));
    }
    const signAndAdmit=(payload,name)=>{
      const s=ctx.sign(payload,name);
      const admit=()=>ctx.cli(['validation','recover-focus','--authorization',s.authorization,'--signature',s.signature]);
      const grantId=JSON.parse(suite.success(admit(),'admit '+name)).grantSha256;
      assert.equal(grantId,sha(canonical(payload)));return {grantId,admit};
    };
    summary.operation='admit separate build';
    const {grantId:buildId,admit:replayBuild}=signAndAdmit(build,'stream-build-once');
    deny('replayed-build-authority',replayBuild(),/spent|already|incompatible|lineage/i);
    function worklistItem() {
      const entry=fileURLToPath(new URL('../../shared/scripts/kbd-item-run.mjs',import.meta.url));
      const out=ctx.command(suite.node,[entry,'worklist','--views-only','--phase',ctx.phase,'--project',ctx.project]);
      suite.success(out,'read canonical disposable worklist');
      const row=read(path.join(ctx.phaseDir,'worklist.json')).open.find(row=>row.id===fixed.scenarioId);
      assert.ok(row); return row;
    }
    assert.ok(!worklistItem().nextAction.includes(buildId));
    const buildState=ctx.inspect();
    assert.deepEqual(buildState.focusedGrants[buildId].starts,{});
    assert.equal(receipt(buildState,buildId,0),undefined);
    summary.operation='build two disposable candidate outputs under one native grant';
    suite.success(gate(buildId,buildGrant,0),'run separately authorized native build');
    const built=receipt(ctx.inspect(),buildId,0);
    assert.deepEqual([built.outcome,built.exitCode],['passed',0]);
    deny('spent-build-position',gate(buildId,buildGrant,0),/spent/);
    const buildEvidence=pin(buildGrant.preparedRoot,path.join(buildGrant.preparedRoot,resultPath));
    const observed=read(path.join(buildGrant.preparedRoot,resultPath));
    assert.deepEqual([observed.grantSha256,observed.gateId],[buildId,built.gateId]);
    const nextFiles={...files,[reader]:readerSource(hashFile(streamReader),true)};
    for (const file of [cases,store]) nextFiles[file]=fs.readFileSync(path.join(diagnosticsRoot,file));
    const oldPlan=JSON.parse(files[planPath]), oldFixture=JSON.parse(files[fixturePath]);
    nextFiles[planPath]=encode({...oldPlan,candidateSourceSha256:source.afterSha256});
    oldFixture.candidateSourceSha256=source.afterSha256;
    for(const venue of venues) {
      const bytes=fs.readFileSync(path.join(buildGrant.preparedRoot,'stage',outputName(venue)));
      const name=nativePath(venue);
      nextFiles[name]=bytes;
      oldFixture.knowledge.venues[venue].runtime.sha256=sha(bytes);
      oldFixture.commands.case.variants[0].inputs[venue].sha256=sha(bytes);
    }
    nextFiles[fixturePath]=encode(oldFixture);
    const corrected={...fixed,...stage('stream',nextFiles)};
    for(const v of venues)fs.chmodSync(path.join(corrected.preparedRoot,nativePath(v)),0o700);
    const patch=keep('stream-fixture.patch',[cases,store].sort().map(name=>diff(path.join(fixed.preparedRoot,name),
      path.join(corrected.preparedRoot,name),name)).join(''));
    const review=keep('stream-fixture-review.json',encode({kind:'kbd.stream-fixture-review/v1',originalGrantSha256:id,
      failedGateId:cmd.gateId,observationSha256:observation.sha256,patchSha256:patch.sha256,outcome:'approved'}));
    const final={kind:'kbd.focused-stream-refusal-recovery/v1',...common,correctedGrant:corrected,
      reader:{...edit(fixed,corrected,reader),previousCliSha256:ancestorDigest,qualifiedCliSha256:hashFile(streamReader)},
      streamRepair:{source,buildGrantSha256:buildId,buildGateId:built.gateId,buildReceiptSha256:sha(canonical(built)),buildEvidence,
        cases:edit(fixed,corrected,cases),store:edit(fixed,corrected,store),planPath,review,patch}};
    if(!extension && mode==='denied') {
      reject('no-native-build-authority',final,p=>{p.streamRepair.buildGrantSha256=id;},/build|authority/i);
      reject('wrong-native-build-receipt',final,p=>{p.streamRepair.buildReceiptSha256=fifth.attempt.sha256;},/build|receipt/i);
      reject('swapped-candidate-binary',final,p=>{p.correctedGrant.inputDigests[nativePath('macos')]=sha(oldRuntimes[nativePath('macos')]);},/stream|input|original|receipt|binary|case|setup/i);
      reject('changed-original-oracle',final,p=>{p.correctedGrant.inputDigests[fixed.steps[0].argv[1]]='f'.repeat(64);},/case|stream|original|input/i);
      assert.deepEqual(ctx.inspect().activeGates,{});
      assert.equal(launches().length,5);
    }
    summary.operation='admit repaired stream';
    const {grantId:repaired,admit:replayRecovery}=signAndAdmit(final,'stream-reviewed');
    const zero=ctx.inspect();
    assert.deepEqual(zero.focusedGrants[repaired].starts,{});
    assert.equal(zero.focusedGrants[repaired].recoveredFrom,buildId);
    assert.equal(worklistItem().nextAction,'kbd-item-run.mjs run --phase '+ctx.phase+' --item '+fixed.scenarioId+' --grant '+repaired);
    deny('early-stream-control',gate(repaired,corrected,1),/predecessor/);
    deny('replayed-stream-authority',replayRecovery(),/spent|already|lineage|incompatible/i);
    retain(corrected.preparedRoot,'reports/signed-expected.json',encode({id:repaired,manifestSha256:sha(canonical(corrected))}));
    if (extension) {
      const failed=spend(repaired,6,extension.failure);
      return extension.continue({ctx,suite,current,streamReader,originalId,id,membershipSha256,binding,reader,readerSource,
        sha:hashFile,stage,edit,ledger,dispatch,deny,recover,launches,checkArchive,selectCandidate,retain,summary,imported,
        ancestors:[...ancestors,buildId],signAndAdmit,gate,worklistItem,git,commit,
        preserved:[...preserved,...[first,second,third,fourth,fifth].flatMap(v=>[v.attempt,v.settlement]),observation,productPatch,
          sourceReview,controllerReview,review,patch,guard],
        stream:{fixed:corrected,files:nextFiles,buildId,repaired,built,failed,source,buildGrant,priorCommit}});
    }
    suite.success(dispatch('run',repaired),'run exact recovered pair');
    const after=ctx.inspect();
    const last=receipt(after,repaired,0), control=receipt(after,repaired,1);
    assert.deepEqual([last?.outcome,control?.outcome],['passed','passed']);
    assert.ok(built.sourceRevision<last.sourceRevision&&last.sourceRevision<control.sourceRevision);
    assert.deepEqual(after.focusedGrants[repaired].starts,{'0':last.gateId,'1':control.gateId});
    assert.deepEqual(after.focusedGrants[buildId].starts,{'0':built.gateId});
    deny('repeat-stream-case',gate(repaired,corrected,0),/spent/);
    deny('repeat-stream-control',gate(repaired,corrected,1),/spent/);
    const terminal=ctx.inspect();
    assert.deepEqual(terminal.activeGates,{});
    assert.deepEqual(terminal.validationFreeze,before.validationFreeze);
    assert.equal(terminal.membershipSha256,membershipSha256);
    for(const key of ancestors) {
      assert.deepEqual(terminal.focusedGrants[key],before.focusedGrants[key]);
      assert.deepEqual(receipt(terminal,key,0),receipt(before,key,0));
      assert.equal(receipt(terminal,key,1),undefined);
    }
    const retained=[...preserved,...[first,second,third,fourth,fifth].flatMap(v=>[v.attempt,v.settlement]),observation,productPatch,sourceReview,controllerReview,review,patch,guard];
    for(const file of retained)assert.equal(hashFile(path.join(ctx.project,file.path)),file.sha256);
    for(const [file,digest] of Object.entries(imported))assert.equal(hashFile(path.join(ctx.project,file)),digest);
    checkArchive();
    const ends=launches();
    assert.deepEqual(ends.map(r=>r.step),[...Array(5).fill('case'),'case','control']);
    for(const effect of ends)assert.throws(()=>process.kill(effect.pid,0),{code:'ESRCH'});
    console.log(JSON.stringify({mode,operation:'complete',verdict:'PASS',qualifiedCliSha256:hashFile(current),historical,
      productScope:'Disposable native compiler invocations on this host only; no UAR product execution.',
      ancestors,buildId,repaired,receipts:[built,last,control],membershipSha256,refusals:summary.refusals}));
  },
});
}

if (standalone) await runStreamLineage();
