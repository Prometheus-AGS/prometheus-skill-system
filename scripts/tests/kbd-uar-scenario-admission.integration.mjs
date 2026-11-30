#!/usr/bin/env node
// Qualify KBD scenario admission by observing archived UAR behavior records
// in a fresh signed project. All KBD writes target a disposable HOME and root.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { canonical, surface } from './lib/kbd-phase-closure-adapter.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const { values } = parseArgs({ options: Object.fromEntries(
  ['pack', 'binary', 'inputs', 'output', 'repair-proposer'].map(k => [k, { type: 'string' }])) });
for (const key of ['pack', 'binary', 'inputs', 'output', 'repair-proposer']) {
  assert.ok(path.isAbsolute(values[key] ?? ''), 'supply absolute --' + key);
}
const sha = data => createHash('sha256').update(data).digest('hex');
const fileSha = file => sha(fs.readFileSync(file));
const json = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const write = (file, data) => fs.writeFileSync(file, JSON.stringify(data) + '\n', { mode: 0o600 });
const binary = fs.realpathSync(values.binary);
const installedSha = fileSha(binary);
const pack = fs.realpathSync(values.pack);
const inputs = fs.realpathSync(values.inputs);
const source = fileURLToPath(new URL('../..', import.meta.url));
const manifestFile = path.join(path.dirname(inputs), 'fixture-manifest.json');
const repairProposer = fs.realpathSync(values['repair-proposer']);
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-uar-admission-')));
const suite = proofSuite({ root: source, binary, scratch });
const startTime = Date.now();
const verify = 'VERIFY-001', chat = 'CHAT-001';
const offline = 'historical/.kbd-orchestrator/phases/uar-rc7-groq-model-verification';
const repairUid = 65534;
const scripts = path.join(pack, 'shared/scripts');

function copyInputs(ctx) {
  const historical = path.join(ctx.project, 'historical');
  fs.mkdirSync(historical, { mode: 0o700 });
  assert.equal(fileSha(manifestFile), '6fe76b51d27c3f9c30962f245ca3139e4e033dfa1d8d30f58262ffd46965642a');
  const manifest = json(manifestFile);
  assert.equal(manifest.kind, 'offline-fixture-inspection');
  assert.equal(manifest.uarCandidate, '506fb5c29b85c046d26bdffdf8a24457927fbc70');
  assert.deepEqual(manifest.scenarioIds, [verify, chat]);
  assert.deepEqual(manifest.currentAdmissionReceipts, []);
  for (const [name, digest] of Object.entries(manifest.fixtureSha256)) {
    assert.ok(name.split('/').every(part => part && part !== '..' && part !== '.'));
    const original = path.join(inputs, name), destination = path.join(historical, name);
    assert.equal(fs.realpathSync(original), original);
    assert.match(digest, /^[0-9a-f]{64}$/);
    assert.equal(fileSha(original), digest, name);
    fs.mkdirSync(path.dirname(destination), { recursive: true, mode: 0o700 });
    fs.copyFileSync(original, destination, fs.constants.COPYFILE_EXCL);
    assert.equal(fileSha(destination), digest, 'copied ' + name);
  }
  fs.copyFileSync(manifestFile, path.join(historical, 'fixture-manifest.json'));
  fs.cpSync(path.join(historical, 'openspec'), path.join(ctx.project, 'openspec'), { recursive: true, errorOnExist: true, force: false });
  const checker = path.join(ctx.project, 'checker.mjs');
  fs.copyFileSync(fileURLToPath(new URL('./lib/kbd-uar-offline-checker.mjs', import.meta.url)), checker);
  const interpreter = path.join(ctx.project, 'checker-node');
  fs.copyFileSync(fs.realpathSync(process.execPath), interpreter);
  fs.chmodSync(interpreter, 0o500);
  write(path.join(ctx.project, 'environment.json'), {
    platform: process.platform, arch: process.arch, nodeVersion: process.version,
    installedSha, interpreterSha: fileSha(interpreter), fixtureManifestSha: fileSha(manifestFile),
  });
  return { manifest, checker, interpreter };
}

function makeContract(ctx, prepared) {
  const dep = (boundary, name) => offline + '/' + boundary + '/attempt-001/' + name + '.json';
  const common = ['historical/fixture-manifest.json'];
  const ids = [
    [verify, 'verify', 'C1/T1', 100, [...common, ...['wire','settings','control-wire'].map(f => dep('b4', f))]],
    [chat, 'chat', 'C2/T2', 50, [...common, dep('b4','live'), dep('b4','control-live'), dep('b5','control-client-turn')]],
  ];
  const commands = [], scenarios = [], policies = {};
  for (const [id, op, owner, priority, dependencies] of ids) {
    const control = op + '-control';
    const scenario = ctx.scenario(id, owner, control);
    scenario.sourceRequirement = 'openspec:openspec/changes/archive/2026-11-29-preserve-provider-verification-model-id/specs/provider-model-settings-certification/spec.md';
    scenario.oracle.observation = id === verify ? 'The exact model and 65,536 cap are accepted and saved in verified Settings.' : 'The saved client turn completed on the configured Groq route with no tools.';
    scenario.negativeControl.expectedRejection = id === verify ? 'The same peer rejects the shortened model ID.' : 'The same saved conversation rejects a different client turn.';
    scenarios.push(scenario);
    for (const kind of ['scenario', 'negativeControl']) {
      const ref = kind === 'scenario' ? op : control;
      const argv = [prepared.interpreter, 'checker.mjs', ref];
      if (ref === 'chat-control') argv.push('b4');
      commands.push({ id: ref, argv, kind, scenarioIds: [id] });
    }
    policies[id] = {
      startingCondition: 'Compare immutable records of UAR ' + id + ' from the qualified historical revision.',
      checker: { commandRef: op, executableSha256: fileSha(prepared.interpreter), version: '1',
        harnessKeyId: json(ctx.env.PROMETHEUS_DEVICE_KEY_FILE).keyId, repairUid,
        runtimeInputs: { 'checker.mjs': fileSha(prepared.checker) } },
      predicate: { pointer: '/ok', equals: true }, controlCommandRef: control,
      controlPredicate: { pointer: id === chat ? '/negativeRejected' : '/ok', equals: true },
      dependencies, environmentPath: 'environment.json', repairPath: owner, priority,
    };
  }
  const contract = ctx.contract({ scenarios, commands });
  contract.scenarioAdmission = { version: 1, scenarios: policies };
  return contract;
}

function terminalEvents(ctx) {
  return ctx.audit().filter(e => e.kind.type === 'phase_disposition_recorded' &&
    e.kind.payload.phase_id === ctx.phase && e.kind.payload.closure?.disposition === 'pass');
}

function starts(ctx) {
  const log = path.join(ctx.project, 'process-starts.jsonl');
  return fs.readFileSync(log, 'utf8').trim().split('\n').map(line => JSON.parse(line));
}

function signedReceipt(ctx, gateId) {
  const rows = ctx.audit().filter(e => e.kind.type === 'observed_validation_finished' &&
    e.kind.payload.receipt?.gateId === gateId);
  assert.equal(rows.length, 1, 'one immutable signed settlement for ' + gateId);
  const [row] = rows;
  assert.ok(row.signature && row.signerKeyId && row.integrityHash && row.eventId);
  return { gateId, signedEvent: row, eventId: row.eventId, signerKeyId: row.signerKeyId,
    signedEventIntegritySha256: row.integrityHash, signedEventSha256: sha(canonical(row)),
    receiptSha256: sha(canonical(row.kind.payload.receipt)),
    observationSha256: sha(Buffer.from(row.kind.payload.capture.stdout)),
    observation: JSON.parse(Buffer.from(row.kind.payload.capture.stdout).toString('utf8')) };
}

async function qualify() {
  const ctx = suite.make('qualify');
  ctx.surface = surface('installed', pack, { sourceLayout: false });
  fs.chmodSync(ctx.project, 0o700);
  const prepared = copyInputs(ctx);
  const call = (command, args) => suite.success(ctx.command(command, args), path.basename(command) + ' ' + args.join(' '));
  const packNode = (script, args) => call(suite.node, [path.join(scripts, script), '--project', ctx.project, ...args]);
  const item = (op, id, ...args) => call(suite.node, [path.join(scripts, 'kbd-item-run.mjs'),
    op, '--project', ctx.project, '--phase', ctx.phase, '--item', id, ...args]);
  const auth = args => packNode('kbd-boundary-authorize.mjs', ['--phase', ctx.phase, '--authorizer', suite.operator, ...args]);
  const ready = () => ctx.json(['phase', 'readiness', '--id', ctx.phase, '--json']);
  const binding = () => ctx.json(['phase', 'disposition', '--id', ctx.phase, '--json']).binding;
  const transition = (kind, id, status, change) => ctx.json([kind, 'transition', '--command-id',
    kind + '-' + id + '-' + status, '--phase', ctx.phase, '--id', id, '--status', status,
    ...(change ? ['--change', change] : [])]);
  const closeArgs = revision => ['phase','close','--id',ctx.phase,'--disposition','pass',
    '--expected-revision',String(revision), ...Object.entries(meters).flatMap(([k,v]) => ['--budget',k+'='+v])];
  const meters = { noProgress: 0, timeMinutes: 1, toolCalls: 10, repairAttempts: 1 };
  assert.equal(path.basename(binary), 'prometheus', 'the installed PATH must select the candidate');
  ctx.json(['change', 'register', '--command-id','second-change','--phase',ctx.phase,'--id','C2','--title','Chat comparison','--sequence','2']);
  ctx.json(['task','register','--command-id','second-task','--phase',ctx.phase,'--change','C2','--id','T2','--title','Check chat turn']);
  transition('change','C1','in-progress');
  transition('task','T1','in-progress','C1');
  const contract = makeContract(ctx, prepared);
  await ctx.adopt(contract);
  const inspect = ctx.inspect();
  ctx.json(['validation','freeze','--membership-sha256',inspect.membershipSha256,'--reason','Keep the two adopted offline comparisons fixed.']);
  const inventory = () => Object.values(ctx.status().phases).flatMap(p =>
    Object.values(p.changes).flatMap(c => Object.keys(c.tasks).map(id => [p.id,c.id,id]))).sort();
  const beforeInventory = inventory();
  assert.equal(ctx.status().phases[ctx.phase].changes.C2.tasks.T2.status, 'pending');
  const bound = binding();
  assert.equal(bound.scenarioAdmission.version, 1);
  const rule = contract.scenarioAdmission.scenarios[verify];
  const pins = Object.fromEntries([...rule.dependencies, rule.environmentPath, 'checker.mjs'].map(
    name => [name, fileSha(path.join(ctx.project, name))]));
  const grant = {kind:'kbd.focused-grant/v1', projectId:inspect.projectId, runId:inspect.runId,
    phaseId:ctx.phase, planRevision:inspect.planRevision, scenarioId:verify, contractDigest:bound.contractDigest,
    scenarioDigest:bound.scenarioDigests[verify], ownerChange:'C1',ownerTask:'T1',approver:suite.operator,
    nonce:'uar-verify-first', preparedRoot:ctx.project,inputDigests:pins,
    steps:contract.boundaryPacket.commands.filter(c=>c.scenarioIds.includes(verify)).map(c=>({
      commandRef:c.id,argv:c.argv,cwd:'.',executablePath:prepared.interpreter,
      executableSha256:fileSha(prepared.interpreter),env:{}}))};
  const signed = ctx.sign(grant, 'verify-first');
  const grantSha = JSON.parse(auth(['--boundary','B4','--item',verify,'--authorization',signed.authorization,
    '--signature',signed.signature])).grantSha256;
  assert.equal(ready().selectedId, verify);
  item('run',verify,'--grant',grantSha);
  const aGate = ctx.inspect().focusedGrants[grantSha].starts['0'];
  const aOriginal = signedReceipt(ctx, aGate);
  assert.equal(aOriginal.observation.ok,true);
  const expected = prepared.manifest.expected;
  assert.equal(aOriginal.observation.wireModel, expected.acceptedModel);
  assert.equal(aOriginal.observation.wireCap, expected.maxTokens);
  assert.equal(aOriginal.observation.wireAccepted, true);
  assert.equal(aOriginal.observation.verifiedSettingsModel, expected.acceptedModel);
  const verifyControl = signedReceipt(ctx, ctx.inspect().focusedGrants[grantSha].starts['1']);
  assert.equal(verifyControl.observation.httpStatus, 404);
  assert.equal(verifyControl.observation.shortenedModel, expected.rejectShortenedModel);
  assert.equal(verifyControl.observation.samePeer, true);
  const aReadiness = JSON.parse(item('record',verify,'--receipt',aGate));
  assert.equal(aReadiness.acceptedReceipts[verify],aGate);

  transition('task','T1','complete','C1');
  transition('change','C2','in-progress');
  transition('task','T2','in-progress','C2');
  transition('task','T2','complete','C2');
  const complete = structuredClone(contract);
  complete.status.implementationComplete = complete.closure.implementationComplete = true;
  await ctx.amend(complete);
  auth(['--boundary','B4']);
  assert.equal(ready().selectedId,chat);
  item('run',chat);
  const auditB4 = ctx.audit();
  const finished = scope => auditB4.find(e=>e.kind.type==='observed_validation_finished' &&
    e.kind.payload.receipt.scope === 'scenario:'+chat+':'+scope)?.kind.payload.receipt.gateId;
  const bGate = finished('chat'), badGate = finished('chat-control');
  const chatOriginal = signedReceipt(ctx,bGate);
  const failedControl = signedReceipt(ctx,badGate);
  assert.equal(chatOriginal.observation.ok,true);
  assert.equal(failedControl.observation.ok,false);
  assert.equal(chatOriginal.observation.runId,expected.runId);
  assert.equal(chatOriginal.observation.threadId,expected.sameSavedConversation);
  assert.equal(chatOriginal.observation.clientTurnId,expected.acceptedTurn);
  assert.deepEqual(chatOriginal.observation.route,['groq/'+expected.acceptedModel]);
  assert.equal(chatOriginal.observation.reply,'Hello');
  assert.equal(chatOriginal.observation.noTools,true);
  assert.equal(failedControl.observation.negativeRejected,false);
  const startsBefore = starts(ctx);
  assert.deepEqual(startsBefore.map(x=>x.operation),['verify','verify-control','chat','chat-control']);
  const historicalResult = json(path.join(ctx.project,offline,'b4/attempt-001/boundary-results.json'))
    .scenarios.find(row=>row.id===chat);
  assert.equal(historicalResult.status,'PASS');
  const historicalSummary = historicalResult.status + ': ' + historicalResult.observed;
  const b4View = JSON.parse(item('record',chat,'--receipt',bGate,'--summary',historicalSummary));
  const conflictingProse = JSON.parse(item('record',chat,'--receipt',bGate,'--summary','reviewed and approved'));
  const direct = ctx.json(['evidence','admit','--phase',ctx.phase,'--scenario',chat,'--receipt',bGate,
    '--expected-revision',String(b4View.revision),'--summary','All behaviors are done.']);
  const normalized = v=>({blockers:v.blockers,selectedId:v.selectedId,gateReasons:v.gateReasons,next:v.nextAction,accepted:v.acceptedReceipts,ids:v.unresolvedIds});
  assert.deepEqual(normalized(conflictingProse),normalized(b4View));
  assert.deepEqual(normalized(direct),normalized(b4View));
  assert.deepEqual(b4View.unresolvedIds,[chat]);
  assert.equal(b4View.blockers[0].checkerReceipt,bGate);
  assert.equal(b4View.blockers[0].reasonCode,'control-failed');
  assert.match(b4View.blockers[0].requiredEvidence,/negativeRejected/);
  assert.deepEqual(starts(ctx),startsBefore);
  const refused=ctx.cli(closeArgs(ready().revision));
  assert.equal(refused.status,7,refused.stderr);
  assert.deepEqual(JSON.parse(refused.stdout).readiness.unresolvedIds,[chat]);
  const b4TerminalEvents=terminalEvents(ctx).length;
  assert.equal(b4TerminalEvents,0);

  const proposal = spawnSync(repairProposer,[],{input:JSON.stringify({scenarioId:chat,
    failedControlGateId:badGate,previousSelector:'b4',proposedSelector:'b5',expectedRepairUid:repairUid}),
    encoding:'utf8',timeout:60000});
  const patch=JSON.parse(suite.success(proposal,'isolated repair selector proposal'));
  assert.equal(patch.scenarioId,chat);
  assert.equal(patch.failedControlGateId,badGate);
  assert.equal(patch.repairUid,repairUid);
  assert.equal(patch.selector,'b5');
  const amended=structuredClone(complete);
  amended.boundaryPacket.commands.find(c=>c.id==='chat-control').argv.splice(-1,1,patch.selector);
  const prior=binding(), repairFile=path.join(ctx.phaseDir,'control-repair.json');
  write(repairFile,amended);
  const reason='Validation repair '+chat+' after gate '+badGate;
  const draft=JSON.parse(call('bash',[path.join(scripts,'kbd-scope-authority-template.sh'),'amend-contract',
    '--phase',ctx.phase,'--contract',path.relative(ctx.project,repairFile),'--reason',reason,'--approver',suite.operator]));
  const amendment=ctx.sign(draft,'chat-control-repair');
  call('bash',[path.join(scripts,'kbd-contract-adopt.sh'),repairFile,'--supersedes',prior.adoptionDecisionId,
    '--amendment',amendment.authorization,'--signature',amendment.signature]);
  auth(['--boundary','B5','--item',chat,'--reason',reason]);
  const budgetFile=path.join(ctx.phaseDir,'qualify-budget.json');
  write(budgetFile,{phase:ctx.phase,runId:inspect.runId,projectId:inspect.projectId,contractDigest:binding().contractDigest,
    budgetConsumption:{source:'Disposable qualification packet accounting',values:Object.fromEntries(
      Object.entries(meters).map(([k,value])=>[k,{class:'estimate',value}]))}});
  const beforeRepair=ready();
  assert.equal(beforeRepair.selectedId,chat);
  item('run',chat,'--budget-file',budgetFile);
  const terminal=ready();
  assert.equal(terminal.terminal?.disposition,'pass');
  assert.equal(terminal.nextAction,'terminal');
  assert.deepEqual(terminal.unresolvedIds,[]);
  assert.equal(terminal.acceptedReceipts[verify],aGate);
  assert.equal(terminal.acceptedReceipts[chat],bGate);
  assert.deepEqual(signedReceipt(ctx,aGate),aOriginal);
  assert.deepEqual(signedReceipt(ctx,bGate),chatOriginal);
  const afterInventory=inventory();
  assert.deepEqual(afterInventory,beforeInventory);
  assert.equal(ctx.inspect().membershipSha256,inspect.membershipSha256);
  const operations=starts(ctx);
  assert.deepEqual(operations.map(o=>o.operation),['verify','verify-control','chat','chat-control','chat-control']);
  assert.deepEqual(operations.slice(3).map(o=>o.boundary),['b4','b5']);
  const after=ctx.audit();
  const repairGate=after.find(e=>e.kind.type==='frozen_repair_gate_started' &&
    e.kind.payload.gate.scope==='scenario:'+chat+':chat-control')?.kind.payload.gate.id;
  const correctedControl=signedReceipt(ctx,repairGate);
  assert.equal(correctedControl.observation.ok,true);
  assert.equal(correctedControl.observation.sameConversation,true);
  assert.equal(correctedControl.observation.rejectedClientTurnId,expected.rejectedTurn);
  assert.equal(correctedControl.observation.observedClientTurnId,expected.acceptedTurn);
  assert.equal(correctedControl.observation.negativeRejected,true);
  assert.notEqual(badGate,repairGate);
  const signedStarts = [aOriginal, verifyControl, chatOriginal, failedControl, correctedControl];
  assert.deepEqual(signedStarts.map(receipt=>receipt.observation.operation),operations.map(start=>start.operation));
  assert.equal(new Set(signedStarts.map(receipt=>receipt.gateId)).size, operations.length);
  const replays=await Promise.all([0,1].map(()=>ctx.start(binary,['kbd','--path',ctx.project,...closeArgs(terminal.revision)]).result));
  for(const replay of replays) assert.equal(JSON.parse(suite.success(replay,'competing exact close')).duplicate,true);
  assert.deepEqual(ctx.audit(),after);
  const events=terminalEvents(ctx);
  assert.equal(events.length,1);
  assert.equal(fileSha(binary),installedSha);
  return {schema:'kbd.uar-offline-admission/v1',status:'PASS',fixtureCandidate:prepared.manifest.uarCandidate,
    candidateSha256:installedSha,fixtureManifestSha256:fileSha(manifestFile),newPhase:ctx.phase,projectId:inspect.projectId,
    advisoryInputs:[historicalSummary,'reviewed and approved'],signedVerifyReceipt:aOriginal,verifyControl,signedChatPositiveReceipt:chatOriginal,failedControl,correctedControl,
    afterB4:normalized(b4View),beforeRepair:normalized(beforeRepair),afterB5:normalized(terminal),
    externalStarts:operations,actualVerifyDispatches:operations.filter(o=>o.operation==='verify').length,
    verifyRedispatches:operations.filter(o=>o.operation==='verify').length-1,actualChatPositiveDispatches:operations.filter(o=>o.operation==='chat').length,
    b5Commands:operations.slice(startsBefore.length),frozenInventory:beforeInventory,
    membershipSha256:inspect.membershipSha256,inventoryAdditions:afterInventory.length-beforeInventory.length,b4TerminalEvents,
    terminalEventCount:events.length,signedTerminalEvent:events[0],terminalEventId:events[0].eventId,closureKey:terminal.terminal.closureKey,
    repeatedRefusals:[conflictingProse.blockers[0].reasonCode,direct.blockers[0].reasonCode],
    elapsedMilliseconds:Date.now()-startTime};
}

assert.ok(!fs.existsSync(values.output),'refusing to overwrite an existing qualification report');
let complete = false;
try {
  const report=await qualify();
  fs.writeFileSync(values.output, JSON.stringify(report,null,2)+'\n',{flag:'wx',mode:0o600});
  console.log(JSON.stringify(report));
  complete = true;
} catch (error) {
  const failure = { schema: 'kbd.uar-offline-admission/v1', status: 'FAIL', candidateSha256: installedSha,
    error: error.message, retainedScratch: scratch, elapsedMilliseconds: Date.now()-startTime };
  fs.writeFileSync(values.output, JSON.stringify(failure,null,2)+'\n',{flag:'wx',mode:0o600});
  console.error('Private signed qualification retained at ' + scratch);
  throw error;
} finally {
  await suite.cleanup();
  if (complete) fs.rmSync(scratch,{recursive:true,force:false});
}
