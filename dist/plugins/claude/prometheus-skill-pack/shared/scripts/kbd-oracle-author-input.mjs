#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { boundOracleContract } from './lib/kbd-oracle-contract.mjs';

try {
  const {values} = parseArgs({options:{project:{type:'string',default:'.'},phase:{type:'string'},item:{type:'string'}}});
  const {phase,item} = values;
  if (!phase || !item) throw new Error('Supply --phase PHASE --item SCENARIO');
  const root = realpathSync(values.project);
  const status = () => JSON.parse(execFileSync('prometheus', ['kbd','--path',root,'status','--json'],
    {cwd:root,encoding:'utf8',maxBuffer:256 * 1024 * 1024,timeout:60000}));
  const start = status();
  const {snapshot,binding} = boundOracleContract(root, phase);
  const changes = Object.values(start.phases?.[phase]?.changes ?? {});
  if (!snapshot.status?.implementationComplete || !changes.length || changes.some(c => c.implementationStatus !== 'complete')) {
    throw new Error('Canonical production completion is required before authoring an oracle');
  }
  const scenario = snapshot.scenarioMatrix.find(s => s.id === item);
  if (!scenario || !Object.hasOwn(binding.scenarioDigests, item)) throw new Error('Scenario is outside the bound contract');
  const policy = snapshot.scenarioAdmission?.scenarios[item];
  const latest = status();
  if (latest.revision !== start.revision || latest.projectId !== start.projectId || latest.runId !== start.runId) {
    throw new Error('Phase changed while reading the author brief');
  }
  console.log(JSON.stringify({schema:'kbd.oracle-author-brief/v1',projectId:start.projectId,runId:start.runId,
    phase,contractDigest:binding.contractDigest,scenarioDigest:binding.scenarioDigests[item],scenario,
    ...(policy ? {predicate:policy.predicate,controlPredicate:policy.controlPredicate} : {})}, null, 2));
} catch (error) {
  console.error('kbd-oracle-author-input: ' + error.message);
  process.exitCode = 2;
}
