import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { canonical } from './kbd-phase-closure-adapter.mjs';

const focus = 'RECOVERY-001';
const sibling = 'SIBLING-001';
const verifier = 'reviewer@kbd.test';
const namespace = 'prometheus-kbd-focused-recovery-attestation';
const tool = `import fs from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
const operation = process.argv[2];
fs.appendFileSync(process.env.ORACLE, JSON.stringify({operation, pid:process.pid})+'\\n');
if (operation === 'prepare' && process.env.RELEASE) {
  const end = Date.now() + 30000;
  while (!fs.existsSync(process.env.RELEASE) && Date.now() < end) await delay(25);
  if (!fs.existsSync(process.env.RELEASE)) process.exit(68);
}
console.log('physical work: '+operation);
process.exit(operation === 'case' && process.env.FAIL_CASE === '1' ? 9 : 0);
`;
const controller = `import fs from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
const operation = process.argv[2];
const current = createHash('sha256').update(fs.readFileSync('tool.mjs')).digest('hex');
const expected = fs.readFileSync('tool.sha256','utf8').trim();
if (current !== expected) {
  console.log('SETUP_CHECKSUM_MISMATCH '+expected+' '+current);
  process.exit(23);
}
const result = spawnSync(process.execPath, ['tool.mjs',operation], {stdio:'inherit'});
process.exit(result.status ?? 70);
`;

const read = file => fs.readFileSync(file, 'utf8');
const json = file => JSON.parse(read(file));
function patch(value, change) {
  const copy = structuredClone(value);
  if (typeof change === 'function') return change(copy) ?? copy;
  return Object.assign(copy, change);
}

export async function recoveryWorld(suite, id, {
  healthy = false, hold = false, failCase = false, setupInputs = {}, controllerSource = controller,
  behaviorEntry = 'runner.mjs', stepEnv = {}, toolSource = tool,
} = {}) {
  const ctx = suite.make(id);
  function mutate(command, label, ...args) {
    suite.success(ctx.cli([...command, '--phase', ctx.phase, '--command-id', label, ...args]), label);
  }
  mutate(['change','register'], 'register-sibling', '--id','C2','--title','Sibling','--sequence','2');
  mutate(['task','register'], 'register-sibling-task', '--change','C2','--id','T2','--title','Sibling task');
  mutate(['change','transition'], 'start-change','--id','C1','--status','in-progress');
  mutate(['task','transition'], 'start-task','--change','C1','--id','T1','--status','in-progress');
  const root = fs.realpathSync(fs.mkdtempSync(path.join(ctx.base,'prepared-')));
  const oracleFile = path.join(ctx.base,'physical.jsonl');
  const release = path.join(ctx.base,'release');
  function oracle() {
    return fs.existsSync(oracleFile) ? read(oracleFile).trim().split('\n').map(JSON.parse) : [];
  }
  const current = suite.hash(toolSource);
  const old = healthy ? current : suite.hash('obsolete tool');
  const corrected = current + '\n';
  const scenarios = [ctx.scenario(focus,'C1/T1','control'),ctx.scenario(sibling,'C2/T2','sibling-control')];
  const commands = [['prepare','run',focus],['case','scenario',focus],['control','negativeControl',focus],
    ['sibling-case','scenario',sibling],['sibling-control','negativeControl',sibling]].map(([name,kind,target]) =>
    ({id:name,kind,argv:[path.basename(suite.node),name === 'prepare' ? 'runner.mjs' : behaviorEntry,name],scenarioIds:[target]}));
  const contract = ctx.contract({scenarios,commands});
  await ctx.adopt(contract);
  const disposition = () => ctx.json(['phase','disposition','--id',ctx.phase,'--json']);
  const {binding} = disposition();
  const materialized = typeof setupInputs === 'function' ? setupInputs(binding) : setupInputs;
  const inputs = {...materialized, 'runner.mjs':controllerSource, 'tool.mjs':toolSource, 'tool.sha256':old};
  for (const [name, bytes] of Object.entries(inputs)) fs.writeFileSync(path.join(root,name),bytes);
  const {projectId,runId,planRevision,membershipSha256} = ctx.inspect();
  const executableSha256 = suite.hash(fs.readFileSync(suite.node));
  const manifest = {kind:'kbd.focused-grant/v1', projectId,runId,phaseId:ctx.phase,planRevision,
    contractDigest:binding.contractDigest,scenarioId:focus,scenarioDigest:binding.scenarioDigests[focus],
    ownerChange:'C1',ownerTask:'T1',approver:suite.operator,nonce:id,preparedRoot:root,
    inputDigests:Object.fromEntries(Object.entries(inputs).map(([name,bytes]) => [name,suite.hash(bytes)])),
    steps:commands.slice(0,3).map(c => ({commandRef:c.id,argv:c.argv,cwd:'.',executablePath:suite.node,
      executableSha256,env:{...stepEnv,ORACLE:oracleFile,...(hold ? {RELEASE:release} : {}),...(failCase ? {FAIL_CASE:'1'} : {})}}))};
  const flags = signed => ['--authorization',signed.authorization,'--signature',signed.signature];
  const originalGrantSha256 = ctx.json(['validation','authorize-focus',...flags(ctx.sign(manifest,'original'))]).grantSha256;
  const adapter = (op,...args) => ctx.command(suite.node,[path.join(suite.root,'shared/scripts/kbd-item-run.mjs'),
    op,'--phase',ctx.phase,'--project',ctx.project,'--item',focus,...args]);
  const runItem = digest => adapter('run','--grant',digest);
  const dir = digest => path.join(ctx.phaseDir,'evidence/items',focus,'focused-'+digest);
  const attempt = digest => json(path.join(dir(digest),'attempt.json'));
  const observation = digest => json(path.join(dir(digest),'observation.json'));
  function record(digest,status,observed) {
    const entry = path.join(ctx.base,'entry-'+digest+'.json');
    fs.writeFileSync(entry,JSON.stringify({status,attempted:'Execute the three signed commands in order.',observed,
      evidence:attempt(digest).commands.map(c => c.stdout.path),sourceDigests:{'src.txt':suite.hash(read(path.join(ctx.project,'src.txt')))}}));
    suite.success(adapter('record','--attempt',digest,'--entry',entry),'record '+status);
  }
  const positionArgs = (digest,position) => ['gate','run','--kind','integration','--scope',
    'focused:'+digest+':'+position,'--',...manifest.steps[position].argv];
  const runPosition = (digest,p) => ctx.cli(positionArgs(digest,p));
  const correctedGrant = structuredClone(manifest);
  correctedGrant.nonce += '-corrected';
  correctedGrant.inputDigests['tool.sha256'] = suite.hash(corrected);
  let failedGateId = '0'.repeat(64), receipt = null, tracePath = 'unobserved.txt', traceSha256 = '0'.repeat(64);
  if (!healthy) {
    suite.success(runItem(originalGrantSha256),'dispatch original');
    const first = attempt(originalGrantSha256);
    assert.equal(first.commands.length,1);
    const [prerequisite] = first.commands;
    assert.equal(prerequisite.exitCode,23);
    assert.equal(prerequisite.outcome,'failed');
    failedGateId = prerequisite.gateId;
    const traceFile = path.join(dir(originalGrantSha256),prerequisite.stdout.path);
    assert.ok(read(traceFile).includes('SETUP_CHECKSUM_MISMATCH '+old+' '+current));
    tracePath = path.relative(ctx.project,traceFile);
    traceSha256 = suite.hash(read(traceFile));
    const state = ctx.inspect();
    receipt = state.latestGateReceipts['integration:focused:'+originalGrantSha256+':0'];
    assert.equal(receipt.gateId,failedGateId);
    assert.deepEqual(state.activeGates,{});
    assert.deepEqual(oracle(),[]);
    record(originalGrantSha256,'NOT_EXERCISED','Tool checksum mismatch before the case or control started.');
    fs.writeFileSync(path.join(root,'tool.sha256'),corrected);
  }
  const reviewPath = 'controller-review.txt';
  const review = 'runner.mjs exits 23 on tool digest mismatch before its only spawnSync call. tool.mjs records each physical invocation.\n';
  fs.writeFileSync(path.join(ctx.project,reviewPath),review);
  const statement = {kind:'kbd.focused-recovery-attestation/v1',verifier,originalGrantSha256,failedGateId,
    terminalReceiptSha256:suite.hash(canonical(receipt)),tracePath,traceSha256,traceProvenance:'Original item runner captured prerequisite stdout',
    controllerPath:'runner.mjs',controllerSha256:suite.hash(controllerSource),controllerInput:'runner.mjs',controllerInputSha256:suite.hash(controllerSource),
    failurePoint:'Checksum comparison prior to spawnSync',reviewPath,reviewSha256:suite.hash(review),
    launchRoutes:['spawnSync(process.execPath, tool.mjs)'],allRoutesAfterFailure:true,physicalStarts:0,runnerSettled:true,
    corrections:{'tool.sha256':{beforeSha256:manifest.inputDigests['tool.sha256'],afterSha256:correctedGrant.inputDigests['tool.sha256']}}};
  const policy = path.join(ctx.env.XDG_CONFIG_HOME,'prometheus/kbd-recovery-allowed-verifiers');
  fs.writeFileSync(policy,verifier+' namespaces="'+namespace+'" '+read(ctx.keys.intruder+'.pub').trim()+'\n',{mode:0o600});
  let serial = 0;
  function prepare(statementPatch={},requestPatch={}) {
    serial++;
    const manifestRaw = canonical(patch(statement,statementPatch));
    const witnessFile = path.join(ctx.base,'witness-'+serial+'.json');
    fs.writeFileSync(witnessFile,manifestRaw+'\n');
    suite.success(ctx.command('ssh-keygen',['-q','-Y','sign','-f',ctx.keys.intruder,'-n',namespace,witnessFile]),'sign verifier statement');
    const packet = {kind:'kbd.focused-recovery/v1',originalGrantSha256,failedGateId,failedPosition:0,bindingRevision:binding.bindingRevision,
      correctedGrant,attestationSha256:suite.hash(manifestRaw),attestation:{manifestRaw,signature:read(witnessFile+'.sig')}};
    return ctx.sign(patch(packet,requestPatch),'recovery-'+serial);
  }
  const recoverArgs = signed => ['validation','recover-focus',...flags(signed)];
  const recover = signed => ctx.cli(recoverArgs(signed));
  const startRecover = signed => ctx.start(ctx.binary,['kbd','--path',ctx.project,...recoverArgs(signed)]);
  return {ctx,contract,binding,manifest,correctedGrant,originalGrantSha256,failedGateId,receipt,statement,oracle,release,attempt,
    record,observation,prepare,recover,startRecover,runItem,runPosition,positionArgs,membershipSha256,disposition};
}
