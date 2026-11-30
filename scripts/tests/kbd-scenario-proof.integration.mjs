#!/usr/bin/env node
// Task 3.4. Exercise the installed public writer with real enrolled keys,
// child processes and signed gate receipts in a disposable project.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';
import { surface } from './lib/kbd-phase-closure-adapter.mjs';

const { values } = parseArgs({ options: {
  binary: { type: 'string' }, pack: { type: 'string' }, output: { type: 'string' },
} });
for (const key of ['binary', 'pack', 'output']) assert.ok(path.isAbsolute(values[key] || ''), 'supply --' + key);
assert.ok(!fs.existsSync(values.output), 'use a fresh proof result path');
const source = fileURLToPath(new URL('../..', import.meta.url));
const binary = fs.realpathSync(values.binary);
const pack = fs.realpathSync(values.pack);
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-scenario-proof-')));
const suite = proofSuite({ root: source, binary, scratch });
const result = { schema: 'kbd.scenario-proof/v1', binarySha256: suite.hash(fs.readFileSync(binary)), cases: {} };
const corpus = JSON.parse(fs.readFileSync(path.join(source, 'shared/references/conformance/kbd-scenario-admission/v1/cases.json')));
const definitions = new Map(corpus.suites.proof.map(row => [row.id, row]));
const check = (name, facts) => {
  const row = definitions.get(name);
  assert.ok(row, 'case missing from the shared corpus: ' + name);
  if (row.expect.reasonCode && facts.reasonCode) assert.equal(facts.reasonCode, row.expect.reasonCode);
  assert.equal(result.cases[name], undefined, 'duplicate probe ' + name);
  result.cases[name] = facts;
};
const ids = { missing: 'PROOF-001', empty: 'PROOF-002', control: 'PROOF-003',
  reviewer: 'PROOF-004', wrong: 'PROOF-005', interrupted: 'PROOF-006' };
const modeById = Object.fromEntries(Object.entries(ids).map(([mode, id]) => [id, mode]));
const workerSource = `
import fs from 'node:fs';
const [mode, role] = process.argv.slice(2);
fs.appendFileSync('external-starts.jsonl', JSON.stringify({ mode, role, pid: process.pid })+'\\n');
const delivery = fs.readFileSync('delivery.txt', 'utf8').trim();
if (role === 'control') {
  const reference = mode === 'control' ? delivery : 'different saved delivery';
  console.log(JSON.stringify({ rejected: delivery !== reference }));
} else if (mode === 'interrupted') {
  fs.writeFileSync('waiting.pid', String(process.pid));
  setInterval(() => {}, 60_000);
} else if (mode !== 'empty') {
  const facts = mode === 'missing' ? { source: 'delivery.txt' } : { delivered: delivery };
  const line = JSON.stringify(facts);
  fs.writeFileSync(mode + '.mirror', line);
  console.log(line);
}
`;

async function exercise() {
  const ctx = suite.make('proof');
  ctx.surface = surface('installed', pack, { sourceLayout: false });
  const reviewerEnv = ctx.nonOperatorEnv();
  const jsonFile = file => JSON.parse(fs.readFileSync(file));
  const read = name => fs.readFileSync(path.join(ctx.project, name));
  const write = (name, content) => fs.writeFileSync(path.join(ctx.project, name), content, { mode: 0o600 });
  write('checker.mjs', workerSource);
  write('delivery.txt', 'Saved hello\n');
  write('deployment.txt', 'isolated proof venue\n');
  const exe = path.join(ctx.project, 'proof-node');
  fs.copyFileSync(suite.node, exe, fs.constants.COPYFILE_EXCL);
  fs.chmodSync(exe, 0o500);
  const reviewerKeyId = jsonFile(reviewerEnv.PROMETHEUS_DEVICE_KEY_FILE).keyId;
  const harnessKeyId = jsonFile(ctx.env.PROMETHEUS_DEVICE_KEY_FILE).keyId;
  assert.notEqual(reviewerKeyId, harnessKeyId);
  const fileHash = suite.hash(fs.readFileSync(exe));
  const command = (id, role) => ({
    id: modeById[id] + '-' + role, argv: [exe, 'checker.mjs', modeById[id], role],
    scenarioIds: [id], kind: role === 'case' ? 'scenario' : 'negativeControl',
  });
  const rules = {}, scenarios = [], commands = [];
  for (const id of Object.values(ids)) {
    const positive = command(id, 'case'), negative = command(id, 'control');
    commands.push(positive, negative);
    scenarios.push(ctx.scenario(id, 'C1/T1', negative.id));
    rules[id] = { startingCondition: 'Disposable saved delivery and a reference to compare.',
      checker: { commandRef: positive.id, version: '1', executableSha256: fileHash, harnessKeyId,
        repairUid: 65534, runtimeInputs: { 'checker.mjs': suite.hash(read('checker.mjs')) } },
      predicate: { pointer: id === ids.reviewer ? '/review' : '/delivered', equals: id === ids.reviewer ? 'observed' : 'Saved hello' },
      controlCommandRef: negative.id, controlPredicate: { pointer: '/rejected', equals: true },
      dependencies: ['delivery.txt'], environmentPath: 'deployment.txt', repairPath: 'C1/T1', priority: 1,
      ...(id === ids.reviewer ? { reviewerKeyId } : {}) };
  }
  const contract = ctx.contract({ scenarios, commands, implementationComplete: true });
  contract.scenarioAdmission = { version: 1, scenarios: rules };
  ctx.json(['change','transition','--command-id','proof-open-change','--phase',ctx.phase,'--id','C1','--status','in-progress']);
  for (const status of ['in-progress','complete']) {
    ctx.json(['task','transition','--command-id','proof-task-'+status,'--phase',ctx.phase,
      '--change','C1','--id','T1','--status',status]);
  }
  await ctx.adopt(contract);
  ctx.json(['validation','freeze','--membership-sha256',ctx.inspect().membershipSha256,'--reason','Fixed proof integrity cases.']);
  const ready = () => ctx.json(['phase','readiness','--id',ctx.phase,'--json']);
  const bound = () => ctx.json(['phase','disposition','--id',ctx.phase,'--json']).binding;
  const gate = (id, role) => {
    const row = command(id, role);
    return ['gate','run','--kind','integration','--scope','scenario:'+id+':'+row.id,'--',...row.argv];
  };
  const gateId = (id, role) => {
    const scope = 'scenario:'+id+':'+command(id,role).id;
    const events = ctx.audit().filter(e => e.kind.type === 'observed_validation_finished' && e.kind.payload.receipt.scope === scope);
    assert.equal(events.length, 1, scope);
    const [event] = events;
    assert.equal(event.signerKeyId, harnessKeyId);
    assert.ok(event.signature && event.integrityHash);
    assert.equal(event.kind.payload.receipt.exitCode, 0);
    return { gate: event.kind.payload.receipt.gateId, event: event.eventId, capture: Buffer.from(event.kind.payload.capture.stdout) };
  };
  const dispatch = id => {
    for (const role of ['case','control']) suite.success(ctx.cli(gate(id,role)), 'run '+id+' '+role);
    return gateId(id,'case');
  };
  const admit = (id, receipt, args = []) => ctx.json(['evidence','admit','--phase',ctx.phase,'--scenario',id,
    '--receipt',receipt,'--expected-revision',String(ready().revision),...args]);
  const blocker = (view,id,reason) => {
    assert.ok(view.unresolvedIds.includes(id));
    assert.equal(view.acceptedReceipts[id], undefined);
    const block = view.blockers.find(b => b.scenarioId === id);
    assert.equal(block.reasonCode, reason);
    return block;
  };
  const externalStarts = () => fs.readFileSync(path.join(ctx.project,'external-starts.jsonl'),'utf8').trim().split('\n').map(line => JSON.parse(line));
  const adapter = (id, args) => ctx.command(suite.node, [path.join(ctx.surface.scripts,'kbd-item-run.mjs'),
    'record','--project',ctx.project,'--phase',ctx.phase,'--item',id,...args]);
  const missing = dispatch(ids.missing);
  assert.deepEqual(JSON.parse(missing.capture), { source: 'delivery.txt' });
  const parity = definitions.get('narrative-parity');
  const [directSummary, adapterSummary] = parity.input.summaries;
  const incomplete = admit(ids.missing,missing.gate,['--summary',directSummary]);
  blocker(incomplete,ids.missing,'user-outcome-unproven');
  check('missing-predicate',{ receiptId:missing.gate,reasonCode:'user-outcome-unproven',exitCode:0 });
  const editable = path.join(ctx.project,'forged-result.json');
  fs.writeFileSync(editable, JSON.stringify(definitions.get('editable-pass').input.editableReport));
  suite.refuse(adapter(ids.missing,['--entry',editable]), /exact checker gate ID/, 'editable PASS file');
  const before = externalStarts();
  fs.writeFileSync(path.join(ctx.project,'missing.mirror'), JSON.stringify({delivered:'Saved hello'}));
  assert.notEqual(suite.hash(read('missing.mirror')),suite.hash(missing.capture));
  const opposite = JSON.parse(suite.success(adapter(ids.missing,['--receipt',missing.gate,'--summary',adapterSummary]),'record narrative'));
  for (const field of parity.expect.sameFields) assert.deepEqual(opposite[field],incomplete[field],field);
  assert.deepEqual(externalStarts(),before);
  assert.deepEqual(gateId(ids.missing,'case'),missing);
  check('editable-pass',{ reasonCode:'user-outcome-unproven',receiptId:missing.gate });
  check('modified-capture',{ reasonCode:'user-outcome-unproven',signedCaptureSha256:suite.hash(missing.capture),editableSha256:suite.hash(read('missing.mirror')) });
  check('narrative-parity',{ reasonCode:'user-outcome-unproven',receiptId:missing.gate,extraDispatches:0 });
  const empty = dispatch(ids.empty);
  assert.equal(empty.capture.length, 0);
  blocker(admit(ids.empty,empty.gate),ids.empty,'missing-checker-observation');
  check('empty-capture',{ reasonCode:'missing-checker-observation',receiptId:empty.gate,capturedBytes:0 });
  const badControl = dispatch(ids.control);
  assert.equal(JSON.parse(gateId(ids.control,'control').capture).rejected,false);
  blocker(admit(ids.control,badControl.gate),ids.control,'control-outcome-failed');
  check('failed-control',{ reasonCode:'control-outcome-failed',receiptId:badControl.gate,controlExit:0 });
  const subject = dispatch(ids.reviewer);
  const missingReviewer = blocker(admit(ids.reviewer,subject.gate),ids.reviewer,'reviewer-judgment-required');
  assert.equal(missingReviewer.owner,reviewerKeyId);
  check('missing-reviewer',{ reasonCode:missingReviewer.reasonCode,owner:missingReviewer.owner,receiptId:subject.gate });
  assert.equal(JSON.parse(subject.capture).delivered, 'Saved hello');
  write('review.json', JSON.stringify({review:'observed',source:subject.event}));
  const attest = ['evidence','attest','--phase',ctx.phase,'--scenario',ids.reviewer,'--receipt',subject.gate,
    '--observation-file',path.join(ctx.project,'review.json')];
  suite.refuse(ctx.cli(attest), /not the designated reviewer/, 'wrong reviewer');
  check('wrong-reviewer',{refused:true,receiptId:subject.gate});
  const judgment = ctx.json(attest,reviewerEnv);
  assert.equal(judgment.statement.checkerReceipt,subject.gate);
  assert.equal(judgment.statement.controlReceipt,gateId(ids.reviewer,'control').gate);
  assert.equal(judgment.statement.reviewerKeyId,reviewerKeyId);
  assert.equal(judgment.statement.observationSha256,suite.hash(subject.capture));
  const original = path.join(ctx.project,'judgment.json');
  fs.writeFileSync(original, JSON.stringify({...judgment,statement:{...judgment.statement,controlObservationSha256:'0'.repeat(64)}}));
  blocker(admit(ids.reviewer,subject.gate,['--reviewer-judgment',original]),ids.reviewer,'reviewer-judgment-unverified');
  check('tampered-judgment',{ reasonCode:'reviewer-judgment-unverified',receiptId:subject.gate });
  fs.writeFileSync(original,JSON.stringify(judgment));
  const judged = admit(ids.reviewer,subject.gate,['--reviewer-judgment',original]);
  assert.equal(judged.acceptedReceipts[ids.reviewer],subject.gate);
  check('valid-judgment',{accepted:true,receiptId:subject.gate,reviewerKeyId});
  const beforeWrong = externalStarts();
  fs.chmodSync(exe,0o700);
  fs.copyFileSync('/usr/bin/true',exe);
  suite.refuse(ctx.cli(gate(ids.wrong,'case')), /checker executable changed|provenance-unproven/, 'substituted checker executable');
  fs.copyFileSync(suite.node,exe);
  fs.chmodSync(exe,0o500);
  assert.deepEqual(externalStarts(),beforeWrong);
  assert.equal(ready().acceptedReceipts[ids.reviewer],subject.gate);
  check('wrong-checker',{extraDispatches:0,refused:true});
  const adoptedBefore = bound();
  const mutations = definitions.get('unauthorized-amendments').input.mutations;
  for (const changed of mutations) {
    const draft = structuredClone(contract);
    if (changed === 'predicate') draft.scenarioAdmission.scenarios[ids.missing].predicate.equals = 'changed';
    if (changed === 'checker') draft.scenarioAdmission.scenarios[ids.missing].checker.version = '2';
    if (changed === 'inventory') {
      draft.scenarioMatrix = draft.scenarioMatrix.filter(s => s.id !== ids.wrong);
      draft.functionalScope = draft.functionalScope.filter(id => id !== ids.wrong);
      draft.requiredSafetyChecks[0].scenarioIds = draft.functionalScope;
      draft.boundaryPacket.commands = draft.boundaryPacket.commands.filter(row => !row.scenarioIds.includes(ids.wrong));
      delete draft.scenarioAdmission.scenarios[ids.wrong];
    }
    const draftPath = path.join(ctx.phaseDir,'unsigned-'+changed+'.json');
    fs.writeFileSync(draftPath, JSON.stringify(draft));
    suite.refuse(ctx.command('bash',[path.join(ctx.surface.scripts,'kbd-contract-adopt.sh'),draftPath,
      '--supersedes',adoptedBefore.adoptionDecisionId]), /amendment|signature|authority|frozen/i, 'unsigned '+changed);
    assert.equal(bound().contractDigest,adoptedBefore.contractDigest);
  }
  check('unauthorized-amendments',{rejected:mutations,contractDigest:adoptedBefore.contractDigest});
  const hanging = ctx.start(binary,['kbd','--path',ctx.project,...gate(ids.interrupted,'case')]);
  const deadline = Date.now()+30_000;
  while (!fs.existsSync(path.join(ctx.project,'waiting.pid')) && Date.now()<deadline) await delay(100);
  assert.ok(fs.existsSync(path.join(ctx.project,'waiting.pid')),'checker must actually start before interruption');
  process.kill(-hanging.child.pid,'SIGKILL');
  const interrupted = await hanging.result;
  assert.equal(interrupted.signal,'SIGKILL');
  const active = Object.values(ctx.status().activeGates).filter(g => g.scope === 'scenario:'+ids.interrupted+':interrupted-case');
  assert.equal(active.length,1);
  const unresolved = admit(ids.interrupted,active[0].id);
  blocker(unresolved,ids.interrupted,'checker-unsettled');
  assert.ok(unresolved.gateReasons.includes('unsettled-gate'));
  assert.equal(externalStarts().filter(start=>start.mode==='interrupted').length,1);
  assert.equal(ctx.audit().filter(e=>e.kind.payload?.receipt?.gateId===active[0].id).length,0);
  check('interrupted-checker',{ reasonCode:'checker-unsettled',receiptId:active[0].id,settlements:0 });
  assert.deepEqual([...definitions.keys()].sort(),Object.keys(result.cases).sort(),'every proof vector was exercised');
  return {projectId:ctx.status().projectId,phase:ctx.phase,externalStarts:externalStarts(),acceptedReceipts:unresolved.acceptedReceipts};
}

let completed = false;
try {
  Object.assign(result,await exercise(),{status:'PASS'});
  completed = true;
} catch (error) {
  Object.assign(result,{status:'FAIL',error:error.message,retainedScratch:scratch,
    unexercised:[...definitions.keys()].filter(id => !(id in result.cases))});
  throw error;
} finally {
  await suite.cleanup();
  fs.writeFileSync(values.output,JSON.stringify(result,null,2)+'\n',{flag:'wx',mode:0o600});
  if (completed) fs.rmSync(scratch,{recursive:true});
}
