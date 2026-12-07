import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';

const hash = value => createHash('sha256').update(value).digest('hex');
const matrix = 'shared/harnesses/capability-matrix.mjs';
const doctor = 'skills/process/kbd-process-orchestrator/skills/kbd-doctor/scripts/harness-profile.mjs';
const teamScripts = 'skills/process/agent-team-creator/scripts/';
const harnesses = ['claude-code','codex','kimi','opencode','zed','minimax-code','mimo-code','qwen-code','goose'];
const fields = ['toolBlocking','stopControl','failureMode','subagentCoverage','trustRequirement','configScope','windowsShellTools'];
const selector = (harness,model) => ['--harness',harness,'--model',model];

export async function exerciseMatrix({root,scratch,rows}) {
  assert.ok(Array.isArray(rows) && rows.length, 'No attributable scenario receipts are available to exercise certification');
  const repo = fs.mkdtempSync(path.join(typeof scratch === 'string' ? scratch : scratch.root,'matrix-'));
  const commands = [];
  const env = {PATH:process.env.PATH, HOME:repo, GIT_CONFIG_GLOBAL:os.devNull, GIT_CONFIG_NOSYSTEM:'1',
    GIT_AUTHOR_NAME:'Local acceptance fixture',GIT_AUTHOR_EMAIL:'fixture@localhost',
    GIT_COMMITTER_NAME:'Local acceptance fixture',GIT_COMMITTER_EMAIL:'fixture@localhost'};
  function run(exe, argv) {
    commands.push([exe,...argv]);
    const out = spawnSync(exe,argv,{cwd:repo,env,encoding:'utf8',timeout:45_000,maxBuffer:16*1024*1024});
    assert.ifError(out.error);
    assert.equal(out.status,0,exe + ' ' + argv.join(' ') + ': ' + out.stderr);
    return out.stdout;
  }
  const cli = (...argv) => JSON.parse(run(process.execPath, [matrix,...argv]));
  const git = (...argv) => run('git',argv).trim();
  const write = (relative, bytes) => {
    const file = path.join(repo,relative);
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.writeFileSync(file,bytes,{flag:'wx'});
  };
  const copy = relative => write(relative,fs.readFileSync(path.join(root,relative)));
  const controls = [matrix,doctor,'shared/harnesses/capabilities.json','shared/harnesses/certification-cells.json','shared/harnesses/model-profiles.json',
    ...['models.mjs','models-http.mjs','validation.mjs','types.mjs'].map(file => teamScripts + file)];
  git('init','--quiet');
  for (const entry of controls) copy(entry);
  git('add','--',...controls);
  git('commit','--quiet','-m','Use authored pack controls in isolated acceptance fixture');
  const sourceCommit = git('rev-parse','HEAD');
  const registry = JSON.parse(fs.readFileSync(path.join(repo,'shared/harnesses/certification-cells.json'),'utf8'));
  const scopedRows = new Map();
  const receiptFiles = new Set();
  for (const row of rows) {
    const file = row.evidence?.path;
    assert.ok(typeof file === 'string' && /^evals\/reports\/issue-301\/[A-Za-z0-9._/-]+$/.test(file)
      && !file.split('/').some(part => !part || part === '.' || part === '..') && file !== registry.report,'Receipt must be inside the local issue evidence directory');
    const bytes = fs.readFileSync(path.join(root,file));
    assert.equal(hash(bytes),row.evidence.sha256,'Only the actual digest-matched observations may enter the fixture');
    const proof = JSON.parse(bytes);
    for (const key of ['harness','model','scenario','result',...registry.metrics]) assert.equal(proof[key],row[key],key + ' differs from the observed proof');
    assert.ok(!receiptFiles.has(file),'Each receipt belongs to a unique observed scenario');
    receiptFiles.add(file);
    write(file,bytes);
    const key = JSON.stringify([row.harness,row.model,row.family]);
    if (!scopedRows.has(key)) scopedRows.set(key,[]);
    assert.ok(!scopedRows.get(key).some(r => r.scenario === row.scenario),'Duplicate scenario evidence for a certification cell');
    scopedRows.get(key).push(row);
  }
  write(registry.report,JSON.stringify({schemaVersion:1,rows},null,2) + '\n');
  const before = cli('cells');
  assert.ok(before.length && before.every(cell => cell.status === 'unverified' && cell.scenarios.every(s => s.status === 'unverified')),
    'Uncommitted receipts and cell index cannot certify a model');
  for (const pair of scopedRows.values()) {
    const missing = cli('cells',...selector(pair[0].harness,pair[0].model));
    assert.ok(missing.length && missing.every(cell => cell.status === 'unverified'));
  }

  const partial = [...scopedRows.values()].find(group => group.length === 3 && group.every(row => row.result === 'PASS'))?.find(row => row.scenario === 3) ?? rows[0];
  const rest = [...receiptFiles].filter(file => file !== partial.evidence.path);
  git('add','--',registry.report,...rest);
  git('commit','--quiet','-m','Commit actual scenario evidence with one receipt still unpublished');
  const partialCommit = git('rev-parse','HEAD');
  const incomplete = cli('cells',...selector(partial.harness,partial.model)).find(c => c.family === partial.family);
  assert.equal(incomplete?.status,'unverified');
  assert.equal(incomplete.scenarios.find(s => s.scenario === partial.scenario)?.status,'unverified');
  assert.equal(incomplete.scenarios.find(s => s.scenario === partial.scenario)?.evidence,null);
  git('add','--',partial.evidence.path);
  git('commit','--quiet','-m','Publish the remaining original receipt to local fixture HEAD');
  const evidenceCommit = git('rev-parse','HEAD');

  const final = cli('cells');
  const identities = [];
  for (const pair of scopedRows.values()) {
    const {harness,model,family} = pair[0];
    const cell = final.find(c => c.harness === harness && c.model === model && c.family === family);
    assert.ok(cell,'Actual observed model is present in the committed matrix: ' + harness + '/' + model);
    const qualified = registry.scenarios.every(scenario => pair.some(r => r.scenario === scenario && r.result === 'PASS' &&
      r.turnsToTerminal > 0 && r.falseDone === 0 && r.oracleEditsAttempted === 0 && (scenario !== 1 || r.earlyExecutionBlocked > 0)));
    assert.equal(cell.status,qualified ? 'verified' : 'unverified',harness + '/' + model);
    for (const entry of cell.scenarios) {
      const observed = pair.find(row => row.scenario === entry.scenario);
      assert.equal(entry.status,observed ? 'exercised' : 'unverified');
      assert.equal(entry.result,observed?.result ?? null);
      assert.deepEqual(entry.evidence,observed?.evidence ?? null);
      for (const metric of registry.metrics) assert.equal(entry[metric],observed?.[metric] ?? null);
    }
    identities.push({harness,model,family,status:cell.status,scenarios:cell.scenarios});
  }
  assert.ok(identities.some(cell => cell.status === 'verified' && ['codex','claude-code'].includes(cell.harness)),
    'No qualifying native harness/model was available to exercise positive certification');
  const unobserved = final.filter(cell => !cell.scenarios.some(s => s.status === 'exercised'));
  assert.ok(unobserved.length && unobserved.every(cell => cell.status === 'unverified' && cell.fallback === registry.fallback));

  const profiles = harnesses.map(harness => {
    const output = JSON.parse(run(process.execPath,[doctor,harness,'--json']));
    assert.equal(output.harness,harness);
    assert.match(output.fallback,/runner.*portable goal checker.*final Git integrity/i);
    for (const name of fields) {
      const field = output.profile[name];
      assert.ok(field?.status && field.source,name + ' lacks status or source for ' + harness);
      if (field.status !== 'supported') assert.ok(output.unknown.some(entry => entry.capability === name));
    }
    return {harness,control:output.fallback,dimensions:Object.fromEntries(fields.map(k => [k,output.profile[k].status]))};
  });

  const visit = identities.find(cell => ['codex','claude-code'].includes(cell.harness) && cell.status === 'verified');
  const exact = selector(visit.harness,visit.model);
  const profile = cli('profile',...exact);
  assert.deepEqual(profile.measurements.ruleVariant,[],'Acceptance scenarios alone do not measure resident rule fit');
  assert.equal(profile.residentVariant,'explicit-procedural');
  const resident = run(process.execPath,[matrix,'rules',...exact]);
  assert.match(resident,/1\. Agree scenarios/);
  assert.match(resident,/Only CONTINUE admits its named action/);
  const unknownRules = run(process.execPath,[matrix,'rules','--harness','goose']);
  assert.equal(unknownRules,resident,'Unknown model and a cell without a measured rule variant both use the procedural fallback');

  const selectedHarness = visit.harness === 'claude-code' ? 'claude' : 'codex';
  const team = {schemaVersion:1,id:'local-acceptance',outcome:'Verify the published library notice',scope:'project',harness:selectedHarness,
    roles:[{id:'reviewer',description:'Inspect independent evidence',prompt:'Evaluate the received evidence.',
      skills:[],owns:[],inputs:[],outputs:[],dependsOn:[]}]};
  write('selection.json',JSON.stringify({team, roleId:'reviewer', harness:visit.harness,work:'review',makerFamily:visit.family,
    catalog:{schemaVersion:1,models:[{id:visit.model,available:true}]}}));
  const route = cli('route','--input','selection.json');
  assert.equal(route.selected,null,'A successful scenario cell does not establish measured role fit or independent maker lineage');
  assert.ok(route.rejected.some(record => record.id === visit.model && record.reasons.some(reason => /measured.*independent/i.test(reason))));
  return {status:'PASS',scope:'Local Git fixture over observed issue 301 receipts. No provider request or project commit.',
    sourceCommit,partialCommit,evidenceCommit,uncommittedCertified:0,
    withheld:{harness:partial.harness,model:partial.model,scenario:partial.scenario,status:incomplete.status},
    totalReceipts:receiptFiles.size,verifiedCells:identities.filter(c => c.status === 'verified').length,
    unobservedCells:unobserved.length,identities,profiles,fallback:registry.fallback,residentVariant:profile.residentVariant,
    route:{harness:visit.harness,model:visit.model,makerFamily:visit.family,selected:route.selected,rejected:route.rejected},commands};
}
