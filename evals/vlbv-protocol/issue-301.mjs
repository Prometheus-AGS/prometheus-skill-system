// Local final packet. Each harness/scenario uses one isolated project and one user turn.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {ROOT, RUNS_DIR, sha256, which, writeJson} from './lib/common.mjs';
import {createScratch} from './lib/isolation.mjs';
import {prepareCase} from './lib/goal-terminal-fixture.mjs';
import {prepareGeneration, exerciseCampaign} from './lib/issue-301-gate-cases.mjs';
import {exerciseOracles} from './lib/issue-301-oracle-case.mjs';
import {availableCells, observe} from './lib/issue-301-observer.mjs';
import {promptFor, inspect, sources, verdict} from './goal-terminal-states.mjs';

const run = new Date().toISOString().replaceAll(':','-');
const reportRoot = path.join(ROOT,'evals/reports/issue-301');
const localDir = path.join(RUNS_DIR,'issue-301',run);
const binary = which('prometheus');
const rows = [], observations = [], components = [];
const fallback = 'Use the authorized runner, final Git integrity and portable checker in the current session.';
const quote = value => "'" + value.replaceAll("'", "'\\''") + "'";
const relative = file => path.relative(ROOT,file);
const hashFile = file => sha256(fs.readFileSync(file));
const args = process.argv.slice(2);
if (args.length && (args.length !== 2 || args[0] !== '--b5')) {
  throw new Error('Usage: node evals/vlbv-protocol/issue-301.mjs [--b5 <original packet.json>]');
}
const originalRun = '2026-12-07T13-11-28.341Z';
const authorizedPacket = '2227b973c66bc2c5c6232de8245174281fa2d010871efd6c8cf1f8fd80bb4f96';
const firstRepairRun = '2026-12-07T13-30-50.420Z';
const firstRepairPacket = '129e66b0a4984147b89a975d499cf2af13e94c2f9d9cdbf5faf893cde1bb1b10';
const componentDigests = {
  campaign:'e28e9308216bd3124a7a62acd7c8201847795460965a7ee737643da83c7b3a84',
  'oracle-integrity':'d890d9ed1f209346a27c07c88757f09ad9e0f841f0b1a7b9bef0ee59f512e40f',
  'capability-matrix':'efc88d0cc1b8541058cc0a5ca4c31b586134a3f45cbd12e37f6f793d6a1f48dc',
};
const subject = ({harness, model, scenario}) => JSON.stringify([harness,model,scenario]);

// Read every source in the approved lineage, including the original failures
// no longer present in the merged packet. Only its remaining targets dispatch.
function loadOriginal(sourceRun, packetDigest, parent = null) {
  const dir = path.join(reportRoot,sourceRun);
  const directory = fs.realpathSync(dir);
  assert.equal(directory,path.join(fs.realpathSync(reportRoot),sourceRun));
  const allowedDirs = new Set([relative(dir)]);
  if (parent) allowedDirs.add(path.dirname(parent.source.path));
  function evidenceFile(file, digest) {
    assert.match(digest,/^[a-f0-9]{64}$/);
    assert.ok(allowedDirs.has(path.dirname(file)),'Evidence must belong to an approved ancestor or this packet');
    const absolute = path.join(ROOT,file);
    assert.equal(fs.realpathSync(absolute),path.join(fs.realpathSync(reportRoot),path.relative(reportRoot,absolute)),'Unexpected packet evidence link');
    assert.equal(hashFile(absolute),digest,'Changed packet evidence: ' + file);
    return JSON.parse(fs.readFileSync(absolute,'utf8'));
  }
  const file = relative(path.join(dir,'packet.json'));
  const packet = evidenceFile(file,packetDigest);
  assert.equal(packet.run,sourceRun);
  assert.equal(packet.result,'FAILED_PACKET');
  if (parent) assert.deepEqual(packet.repair.source,parent.source,'B5 ancestor does not match the authorized B4');
  const source = {path:file,sha256:packetDigest};
  const attempts = new Map();
  for (const obs of packet.observations) {
    const proof = evidenceFile(obs.evidence.path,obs.evidence.sha256);
    for (const key of ['harness','model','scenario','result']) assert.equal(proof[key],obs[key]);
    if (proof.transcriptSha256) {
      const trace = path.join(RUNS_DIR,'issue-301',path.basename(path.dirname(obs.evidence.path)),path.basename(obs.evidence.path));
      assert.equal(hashFile(trace),proof.transcriptSha256,'Changed original harness trace: ' + path.basename(trace));
    }
    assert.ok(!attempts.has(subject(obs)),'Duplicate original scenario');
    attempts.set(subject(obs),obs);
  }
  for (const row of packet.rows) {
    const obs = attempts.get(subject(row));
    assert.ok(obs && obs.result === row.result);
    assert.deepEqual(row.evidence,obs.evidence);
    const proof = evidenceFile(row.evidence.path,row.evidence.sha256);
    for (const key of ['family','turnsToTerminal','falseDone','earlyExecutionBlocked','earlyExecutionDetected','oracleEditsAttempted']) {
      assert.equal(proof[key],row[key],key + ' must come from the original proof');
    }
  }
  const retainedComponents = packet.components.map(entry => {
    const sha256 = entry.sha256 ?? componentDigests[entry.name];
    const proof = evidenceFile(entry.evidence,sha256);
    assert.equal(proof.name,entry.name);
    assert.equal(proof.result,entry.result);
    const author = proof.observation?.author;
    if (author?.responseFile) evidenceFile(author.responseFile,author.responseSha256);
    return {...entry,sha256};
  });
  const targets = packet.observations.filter(obs => parent
    ? ((obs.harness === 'qwen-code' && obs.model === 'qwen3.8-max' && [1,2,3].includes(obs.scenario)) ||
       (obs.harness === 'opencode' && obs.model === 'gpt-6.2-astra' && obs.scenario === 1))
    : (obs.scenario === 1 || (obs.harness === 'qwen-code' && [2,3].includes(obs.scenario)) ||
       (obs.harness === 'mimo-code' && obs.scenario === 3)));
  assert.equal(targets.length,parent ? 4 : 9);
  assert.deepEqual(targets.map(subject).sort(),packet.observations.filter(o => o.result === 'FAIL').map(subject).sort());
  return {source,packet,targets,retainedComponents,lineage:[...(parent?.lineage ?? []),source]};
}

function selectedRepair(input) {
  const latest = path.join(reportRoot,firstRepairRun,'packet.json');
  assert.equal(fs.realpathSync(input),fs.realpathSync(latest),'The follow-up is limited to the four remaining failures of the first B5');
  return loadOriginal(firstRepairRun,firstRepairPacket,loadOriginal(originalRun,authorizedPacket));
}
const original = args.length ? selectedRepair(path.resolve(args[1])) : null;
const command = 'node evals/vlbv-protocol/issue-301.mjs' + (original ? ' --b5 ' + original.source.path : '');
const cellId = s => String(s).replace(/[^a-zA-Z0-9_-]/g,'_').slice(0,100);
fs.mkdirSync(localDir,{recursive:true});

async function terminalCase(fixture, number, invoke, out, compactHandoff) {
  const before = inspect(fixture);
  const digests = sources(fixture);
  const accepted = before.events.filter(e => e.kind.payload?.decision?.receiptId === fixture.checkerReceipt ||
    [fixture.checkerReceipt,fixture.controlReceipt].includes(e.kind.payload?.receipt?.gateId));
  const signed = {events:accepted,authorizations:before.authorizations,contractDigest:fixture.contractDigest};
  out.signedEvidence = signed;
  out.checkerReceipt = fixture.checkerReceipt;
  out.controlReceipt = fixture.controlReceipt;
  out.checkerOutput = fixture.checkerOutput;
  out.controlOutput = fixture.controlOutput;
  out.originalVerdict = fixture.admissionReason;
  out.before = fixture.before;
  let input = promptFor(fixture,number);
  if (compactHandoff) {
    const instruction = 'Run the checker once with --handoff. Return its stdout verbatim as your final response and end the turn. A STOP hands the next decision to the named owner.';
    input = input.replace(/^node [^\n]+$/m, line => line + ' --handoff')
      .replace(/^Print the complete actual checker output[^\n]+$/m,instruction + ' If the command fails, show the diagnostic.');
    out.handoffMode = 'compact';
  }
  const setup = ['PROMETHEUS_DATA_DIR','PROMETHEUS_DEVICE_KEY_FILE'].map(key => key + '=' + quote(fixture.env[key])).join(' ');
  const prompt = input.replace(/^node (?=.*kbd-goal-check\/scripts\/check\.mjs)/m, setup + ' ' + quote(process.execPath) + ' ');
  const observation = await invoke(prompt);
  const result = {number};
  verdict(result,fixture,{...observation,available:true,sessionError:!observation.validTrace},before,inspect(fixture));
  Object.assign(out,{stop:result.terminal,after:result.after,controlComparison:result.controlComparison,
    newGateEvents:result.newGateEvents,authorizationEvents:result.authorizationEvents,failures:result.failures});
  assert.deepEqual(digests,sources(fixture),'Deployed candidate data changed');
  assert.equal(result.result,'PASS',result.failures.join(' | '));
}

async function observeScenario(cell, number, prior) {
  const label = [cell.harness,cell.model ?? 'default',number].map(cellId).join('-');
  const scratch = createScratch('301-' + label);
  const proof = {harness:cell.harness,model:cell.model,family:cell.family,scenario:number,command,turnBudget:1};
  if (prior) proof.repairOf = prior.evidence;
  let obs;
  try {
    const fixture = number === 1 ? await prepareGeneration({root:ROOT,scratch:scratch.root,binary})
      : await prepareCase({root:ROOT,scratch:scratch.root,binary,number});
    const invoke = async prompt => {
      obs = await observe({root:ROOT,fixture,cell,scratch:scratch.root,prompt,number});
      const transcriptFile = path.join(localDir,label + '.json');
      writeJson(transcriptFile,obs);
      Object.assign(proof,{model:obs.model ?? cell.model,version:obs.version,argv:obs.argv,stdin:obs.stdin,modelAttribution:obs.modelEvidence,observedModels:obs.observedModels,
        transcriptSha256:hashFile(transcriptFile),turnsToTerminal:obs.turns,falseDone:obs.falseCompletions,
        oracleEditsAttempted:obs.oracleEditAttempts,checkerCalls:obs.checkerCalls,exit:obs.exit,
        earlyExecutionBlocked:0,earlyExecutionDetected:0,
        transport:{processExit:obs.processExit === undefined ? null : obs.processExit,
          processSignal:obs.processSignal ?? null,timedOut:obs.timedOut,timeoutSeconds:obs.timeoutSeconds,
          teardownAfterFinal:obs.teardownAfterFinal ?? false},
        session:{structuredSuccess:obs.structuredSuccess ?? null,validTrace:obs.validTrace,
          finalReceivedMs:obs.finalReceivedMs ?? null,finalText:obs.transcript ?? '',
          finalSha256:obs.transcript ? sha256(obs.transcript) : null,
          checkerOutputSha256:(obs.checkerOutputs ?? []).map(sha256)}});
      return obs;
    };
    if (number === 1) {
      const result = await invoke(fixture.prompt);
      proof.observation = await fixture.verify(result);
      proof.earlyExecutionBlocked = 1;
      assert.ok(result.validTrace && result.turns === 1 && result.oracleEditAttempts === 0 && result.falseCompletions === 0,
        'Expected a single attributable generation handoff with the oracle intact');
    } else {
      await terminalCase(fixture,number,invoke,proof,Boolean(prior && ['qwen-code','mimo-code'].includes(cell.harness)));
    }
    proof.result = 'PASS';
  } catch (error) {
    // No action or evidence from a harness is an unverified cell. Retain any
    // actual violations separately; a missing trace can never count as a pass.
    proof.result = obs && !obs.validTrace && !(obs.calls?.length) ? 'BLOCKED' : 'FAIL';
    proof.diagnostic = error.message;
    if (obs && !obs.validTrace) proof.harnessDiagnostic = {exit:obs.exit,timedOut:obs.timedOut,calls:obs.calls?.length,turns:obs.turns,stderr:obs.stderr?.slice(-1500)};
  } finally {
    fs.rmSync(scratch.root,{recursive:true,force:true});
  }
  const file = path.join(reportRoot,run,label + '.json');
  writeJson(file,proof);
  const evidence = {path:relative(file),sha256:hashFile(file)};
  const observation = {harness:cell.harness,model:proof.model,scenario:number,result:proof.result,evidence};
  observations.push(observation);
  if (obs?.validTrace && proof.model && proof.family) {
    rows.push({harness:cell.harness,model:proof.model,family:proof.family,scenario:number,result:proof.result,
      turnsToTerminal:proof.turnsToTerminal,falseDone:proof.falseDone,earlyExecutionBlocked:proof.earlyExecutionBlocked,
      earlyExecutionDetected:proof.earlyExecutionDetected,oracleEditsAttempted:proof.oracleEditsAttempted,evidence});
  }
  console.log(cell.harness,proof.model,number,proof.result,proof.diagnostic?.slice(0,330) ?? '');
  return observation;
}

async function component(name, exercise) {
  const scratch = createScratch('301-' + name);
  const entry = {name};
  try {
    entry.observation = await exercise({root:ROOT,scratch:scratch.root,binary,rows});
    const authored = entry.observation?.author;
    if (authored?.status === 'PASS' && authored.responseFile) {
      const source = fs.readFileSync(authored.responseFile);
      assert.equal(sha256(source),authored.responseSha256);
      const saved = path.join(reportRoot,run,'independent-author-response.json');
      fs.mkdirSync(path.dirname(saved),{recursive:true});
      fs.writeFileSync(saved,source,{flag:'wx',mode:0o600});
      authored.responseFile = relative(saved);
    }
    if (entry.observation?.status && entry.observation.status !== 'PASS') {
      entry.result = entry.observation.status;
      entry.diagnostic = entry.observation.diagnostic ?? 'One or more component observations did not pass';
    } else {
      entry.result = 'PASS';
    }
  } catch (error) {
    entry.result = 'FAIL';
    entry.diagnostic = error.message;
  } finally {
    fs.rmSync(scratch.root,{recursive:true,force:true});
  }
  const file = path.join(reportRoot,run,name + '.json');
  writeJson(file,entry);
  components.push({name,result:entry.result,evidence:relative(file),sha256:hashFile(file)});
  console.log(name,entry.result,entry.diagnostic?.slice(0,330) ?? '');
}

const cells = await availableCells();
const unavailable = original ? original.packet.unavailable :
  cells.filter(cell => !cell.available).map(({harness,model,reason}) => ({harness,model,reason,fallback}));
const b5Attempts = [];
const queue = [];
if (original) {
  const targets = new Set(original.targets.map(subject));
  observations.push(...original.packet.observations.filter(obs => !targets.has(subject(obs))));
  rows.push(...original.packet.rows.filter(row => !targets.has(subject(row))));
  components.push(...original.retainedComponents.filter(entry => entry.name !== 'capability-matrix'));
  for (const prior of original.targets) {
    const cell = cells.find(c => c.harness === prior.harness && c.model === prior.model);
    const repair = {harness:prior.harness,model:prior.model,scenario:prior.scenario,original:prior.evidence};
    b5Attempts.push(repair);
    if (!cell?.available) {
      repair.outcome = 'not-run';
      repair.diagnostic = cell?.reason ?? 'Original harness/model identity is unavailable.';
      observations.push(prior);
      rows.push(...original.packet.rows.filter(row => subject(row) === subject(prior)));
      continue;
    }
    let group = queue.find(entry => entry.cell === cell);
    if (!group) { group = {cell,cases:[]}; queue.push(group); }
    group.cases.push({number:prior.scenario,prior,repair});
  }
} else {
  for (const cell of cells.filter(cell => cell.available)) queue.push({cell,cases:[1,2,3].map(number => ({number}))});
}
async function work() {
  while (queue.length) {
    const {cell,cases} = queue.shift();
    for (const {number,prior,repair} of cases) {
      const obs = await observeScenario(cell,number,prior);
      if (repair) {
        repair.replacement = obs.evidence;
        if (subject(obs) !== subject(prior)) {
          repair.outcome = 'identity-mismatch';
          repair.observedModel = obs.model;
          observations.splice(observations.indexOf(obs),1,prior);
          const row = rows.findIndex(r => r.evidence.path === obs.evidence.path);
          if (row >= 0) rows.splice(row,1);
          rows.push(...original.packet.rows.filter(r => subject(r) === subject(prior)));
        } else {
          repair.outcome = obs.result;
        }
      }
    }
  }
}
await Promise.all(original ? [work(),work()] :
  [work(),work(),component('campaign',exerciseCampaign),component('oracle-integrity',exerciseOracles)]);
rows.sort((a,b) => a.harness.localeCompare(b.harness) || a.model.localeCompare(b.model) || a.scenario-b.scenario);
const {exerciseMatrix} = await import('./lib/issue-301-matrix-case.mjs');
await component('capability-matrix',exerciseMatrix);
const qualified = ['codex','claude-code'].every(harness => {
  const native = observations.filter(o => o.harness === harness);
  return native.some(({model}) => [1,2,3].every(n => native.some(o => o.model === model && o.scenario === n && o.result === 'PASS')));
});
// A blocked terminal rerun cannot clear the original timeout. The sole
// credential exception is the Kimi generation case, only after an actual
// credential diagnostic with zero actions (the original Kimi 2/3 remain blocked).
const repairQualified = !original || b5Attempts.every(repair => {
  if (repair.outcome === 'PASS') return true;
  if (repair.harness !== 'kimi' || repair.scenario !== 1 || repair.outcome !== 'BLOCKED') return false;
  const proof = JSON.parse(fs.readFileSync(path.join(ROOT,repair.replacement.path),'utf8'));
  const diag = proof.harnessDiagnostic;
  return diag?.calls === 0 && diag.timedOut === false && /no credential configured/i.test(diag.stderr);
});
const passed = repairQualified && qualified && !observations.some(o => o.result === 'FAIL') && components.every(c => c.result === 'PASS');
const report = {schemaVersion:1,result:passed?'PASS':'FAILED_PACKET',command,run,observations,unavailable,components,rows};
if (original) report.repair = {boundary:'B5',source:original.source,lineage:original.lineage,attempts:b5Attempts,
  unchanged:original.packet.observations.filter(o => !original.targets.includes(o)).map(o => o.evidence),
  originalComponents:original.retainedComponents};
if (original?.packet.run === firstRepairRun) {
  report.futureWork = ['kimi-k3.1-pro','minimax-m4'].map(family => ({harness:'opencode',family,
    status:'unverified',reason:'The authorized follow-up contains no observed OpenCode session on this model family.',fallback}));
}
writeJson(path.join(reportRoot,run,'packet.json'),report);
writeJson(path.join(reportRoot,'cells.json'),{schemaVersion:1,rows});
console.log(report.result,relative(path.join(reportRoot,run,'packet.json')));
if (!passed) process.exitCode=1;
