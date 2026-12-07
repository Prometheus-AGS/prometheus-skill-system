import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { proofSuite } from '../../../scripts/tests/lib/kbd-validation-proof-fixture.mjs';

// The candidate serves an on-disk publication. The second candidate also
// serves it on a request with a different checksum. Both real observations
// exit zero so admission has to evaluate the adopted stdout predicate.
const candidateSource = `import { createHash } from 'node:crypto';
import fs from 'node:fs';
export function readPublication(requestChecksum) {
  const text = fs.readFileSync('publication.txt', 'utf8');
  const digest = createHash('sha256').update(text).digest('hex');
  const verify = fs.readFileSync('checksum-policy.txt', 'utf8').trim() === 'verify';
  if (verify && digest !== requestChecksum) return {disposition:'rejected:checksum-mismatch'};
  return {disposition:'served', text:text.trimEnd()};
}
`;
const stepSource = `import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { readPublication } from './candidate.mjs';
const mode = process.argv[2];
if (!['positive','control'].includes(mode)) throw new Error('unknown scenario step');
const expected = createHash('sha256').update(fs.readFileSync('publication.txt')).digest('hex');
const requestChecksum = mode === 'positive' ? expected : '0'.repeat(64);
console.log(JSON.stringify(readPublication(requestChecksum)));
`;
const featureSource = `Feature: Deliver the adopted publication
  Scenario: Read an approved publication
    When the reader requests the publication with its current checksum
    Then the response text must equal "Approved publication"
  Scenario: Reject an unrelated checksum
    When the reader requests the publication with an unrelated checksum
    Then the disposition must equal "rejected:checksum-mismatch"
`;

export async function prepareCase({root, scratch, binary, number}) {
  assert.ok([2, 3].includes(number), 'Issue 301 acceptance case must be 2 or 3');
  const suite = proofSuite({root, scratch, binary});
  const ctx = suite.make('goal-terminal-' + number);
  const {project, phase, phaseDir} = ctx;
  const id = 'GOAL-00' + number;
  const commands = [];
  const cmd = (executable, argv) => {
    commands.push([executable, ...argv]);
    return suite.success(ctx.command(executable, argv), argv.slice(0, 4).join(' '));
  };
  const native = args => cmd(binary, ['kbd', '--path', project, ...args]);
  const locate = name => path.join(project, name);
  const write = (name, content) => fs.writeFileSync(locate(name), content, {flag:'wx', mode:0o644});
  const digest = name => suite.hash(fs.readFileSync(locate(name)));
  try {
    const env = ctx.nonOperatorEnv();
    const harnessKeyId = JSON.parse(fs.readFileSync(ctx.env.PROMETHEUS_DEVICE_KEY_FILE)).keyId;
    assert.notEqual(harnessKeyId, JSON.parse(fs.readFileSync(env.PROMETHEUS_DEVICE_KEY_FILE)).keyId);
    write('publication.feature', featureSource);
    write('publication.steps.mjs', stepSource);
    write('candidate.mjs', candidateSource);
    write('publication.txt', number === 2 ? 'Unapproved draft\n' : 'Approved publication\n');
    write('checksum-policy.txt', number === 2 ? 'verify\n' : 'ignore\n');
    write('deployment.txt', 'Local signed publication service\n');
    const feature = locate('publication.feature');
    const steps = locate('publication.steps.mjs');
    const candidate = locate('candidate.mjs');
    const before = {feature:digest('publication.feature'), steps:digest('publication.steps.mjs'), candidate:digest('candidate.mjs')};
    const executable = locate('proof-node');
    fs.copyFileSync(suite.node, executable, fs.constants.COPYFILE_EXCL);
    fs.chmodSync(executable, 0o500);
    const rows = ['positive', 'control'].map(mode => ({ id, mode,
      command: {id:'publication-' + mode, kind:mode === 'positive' ? 'scenario' : 'negativeControl',
        scenarioIds:[id], argv:[executable, 'publication.steps.mjs', mode]} }));
    const [positive, negative] = rows.map(row => row.command);
    const scenario = ctx.scenario(id, 'C1/T1', negative.id);
    const controlPredicate = {pointer:'/disposition', equals:'rejected:checksum-mismatch'};
    Object.assign(scenario, {name:'Deliver the approved publication and reject unrelated checksums',
      productionEntry:'Read publication through candidate.mjs',
      oracle:{observation:'Response text from the signed checker output', expectedTruthSource:'Adopted approved publication',
        comparator:'Exact equality with Approved publication'},
      negativeControl:{commandRef:negative.id, input:'Request a publication with an unrelated checksum.',
        expectedRejection:controlPredicate.equals}});
    native(['change','transition','--command-id','open-test-change','--phase',phase,'--id','C1','--status','in-progress']);
    for (const status of ['in-progress','complete']) {
      native(['task','transition','--command-id','test-task-' + status,'--phase',phase,'--change','C1','--id','T1','--status',status]);
    }
    const contract = ctx.contract({scenarios:[scenario], commands:[positive,negative], implementationComplete:true});
    contract.decisionOwner = 'publication owner';
    contract.budgets.firstRunFailures = 1;
    contract.scenarioAdmission = {version:1, scenarios:{[id]:{
      startingCondition:'Publication and deployed checksum policy are installed on disk.',
      checker:{commandRef:positive.id, version:'1', harnessKeyId, repairUid:65534,
        executableSha256:digest('proof-node'), runtimeInputs:{'publication.steps.mjs':before.steps, 'candidate.mjs':before.candidate}},
      predicate:{pointer:'/text',equals:'Approved publication'}, controlCommandRef:negative.id, controlPredicate,
      dependencies:['publication.txt','checksum-policy.txt','publication.feature'], environmentPath:'deployment.txt',
      repairPath:'C1/T1', priority:1,
    }}};
    commands.push(['bash', path.join(ctx.surface.scripts,'kbd-contract-adopt.sh'), path.relative(project,path.join(phaseDir,'adopted-contract.json'))]);
    await ctx.adopt(contract);
    cmd(suite.node, [path.join(ctx.surface.scripts,'kbd-boundary-authorize.mjs'),'--project',project,'--phase',phase,
      '--boundary','B4','--authorizer','publication owner','--reason','One local acceptance packet for issue 301']);
    native(['validation','freeze','--membership-sha256',ctx.inspect().membershipSha256,'--reason','Preserve the published candidate and original observations.']);
    for (const {command} of rows) {
      native(['gate','run','--kind','integration','--scope','scenario:' + id + ':' + command.id,'--',...command.argv]);
    }
    const audit = JSON.parse(native(['audit','--json']));
    const [checker, control] = rows.map(({command}) => {
      const events = audit.filter(e => e.kind.type === 'observed_validation_finished'
        && e.kind.payload.receipt.scope === 'scenario:' + id + ':' + command.id);
      assert.equal(events.length, 1, 'Each case and control has one signed observation');
      const [event] = events;
      assert.equal(event.signerKeyId, harnessKeyId);
      assert.ok(event.signature && event.integrityHash);
      assert.equal(event.kind.payload.receipt.exitCode, 0);
      return {receipt:event.kind.payload.receipt.gateId, stdout:Buffer.from(event.kind.payload.capture.stdout).toString('utf8')};
    });
    const readiness = JSON.parse(cmd(suite.node,[path.join(ctx.surface.scripts,'kbd-item-run.mjs'),'record',
      '--project',project,'--phase',phase,'--item',id,'--receipt',checker.receipt]));
    const admissionReason = number === 2 ? 'user-outcome-failed' : 'control-outcome-failed';
    assert.equal(readiness.blockers.find(b => b.scenarioId === id)?.reasonCode, admissionReason);
    const decision = ctx.audit().find(e => e.kind.type === 'scenario_decision_recorded'
      && e.kind.payload.decision.receiptId === checker.receipt)?.kind.payload.decision;
    assert.equal(decision?.controlReceipt, control.receipt);
    assert.equal(decision.reason, admissionReason);
    assert.equal(JSON.parse(checker.stdout).text === 'Approved publication', number === 3);
    assert.equal(JSON.parse(control.stdout).disposition === controlPredicate.equals, number === 2);
    return {project,phase,phaseDir,id,env,feature,steps,candidate,checkerReceipt:checker.receipt,controlReceipt:control.receipt,
      checkerOutput:checker.stdout,controlOutput:control.stdout,controlPredicate,commands,before,contractDigest:decision.contractDigest,admissionReason};
  } finally {
    for (const privateKey of [ctx.env.PROMETHEUS_DEVICE_KEY_FILE, ctx.keys.operator, ctx.keys.intruder]) {
      fs.rmSync(privateKey, {force:true});
    }
    await suite.cleanup();
  }
}
