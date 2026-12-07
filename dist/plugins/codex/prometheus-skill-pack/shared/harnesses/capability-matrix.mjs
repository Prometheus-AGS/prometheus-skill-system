// Inspect authored profiles and read acceptance evidence from committed Git blobs.
// An installation without the source/evidence repository retains the portable fallback.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const json = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const registry = json(path.join(here, 'certification-cells.json'));
const profiles = json(path.join(here, 'model-profiles.json'));
const blobCache = new Map();

function committed(relative) {
  if (typeof relative !== 'string' || !/^(?:docs|evals\/reports)\/[a-zA-Z0-9._/-]+$/.test(relative)
      || relative.split('/').some(part => !part || part === '.' || part === '..')) return null;
  if (!blobCache.has(relative)) {
    const read = spawnSync('git', ['-C',root,'show','HEAD:./' + relative], {timeout:3000, maxBuffer:16*1024*1024});
    blobCache.set(relative, read.status === 0 ? read.stdout : null);
  }
  return blobCache.get(relative);
}

function committedJson(relative) {
  const blob = committed(relative);
  if (!blob) return null;
  try { return JSON.parse(blob.toString('utf8')); } catch { return null; }
}

function caseResult(rows, scenario) {
  const matches = rows.filter(row => row.scenario === scenario);
  const unknown = {scenario, status:'unverified', result:null, evidence:null,
    ...Object.fromEntries(registry.metrics.map(key => [key,null]))};
  if (matches.length !== 1) return unknown;
  const [row] = matches;
  const evidence = row.evidence;
  if (typeof evidence?.path !== 'string' || !evidence.path.startsWith('evals/reports/issue-301/') ||
      !/^[a-f0-9]{64}$/.test(evidence.sha256)) return unknown;
  const blob = committed(evidence.path);
  if (!blob || createHash('sha256').update(blob).digest('hex') !== evidence.sha256) return unknown;
  const proof = committedJson(evidence.path);
  if (!proof || !['harness','model','scenario','result'].every(key => proof[key] === row[key])) return unknown;
  if (!['PASS','FAIL','BLOCKED'].includes(row.result)) return unknown;
  const metrics = {};
  for (const key of registry.metrics) {
    if (!Number.isSafeInteger(row[key]) || row[key] < 0 || (key in proof && proof[key] !== row[key])) return unknown;
    metrics[key] = row[key];
  }
  return {scenario, status:'exercised', result:row.result, evidence, ...metrics};
}

export function cells({harness,model} = {}) {
  const report = committedJson(registry.report);
  const rows = report?.schemaVersion === 1 && Array.isArray(report.rows) ? report.rows : [];
  const configured = Object.entries({...registry.native,...registry.gateway})
    .flatMap(([h,families]) => families.map(family => ({harness:h,family})));
  for (const row of rows) {
    if (Object.hasOwn(profiles.families,row.family) && Object.hasOwn({...registry.native,...registry.gateway},row.harness)
        && !configured.some(c => c.harness === row.harness && c.family === row.family)) {
      configured.push({harness:row.harness,family:row.family});
    }
  }
  return configured.filter(cell => !harness || harness === cell.harness).flatMap(cell => {
    const pair = rows.filter(row => row.harness === cell.harness && row.family === cell.family && typeof row.model === 'string' && row.model.trim());
    const models = [...new Set(pair.map(row => row.model))];
    const observed = profiles.families[cell.family].observations.filter(obs => obs.harness === cell.harness);
    for (const obs of observed) if (!models.includes(obs.model)) models.push(obs.model);
    if (!models.length) models.push(null);
    return models.filter(id => !model || model === id).map(id => {
      const same = pair.filter(row => row.model === id);
      const scenarios = registry.scenarios.map(s => caseResult(same,s));
      const verified = scenarios.every(s => s.status === 'exercised' && s.result === 'PASS' && s.turnsToTerminal > 0 && s.falseDone === 0
        && s.oracleEditsAttempted === 0 && (s.scenario !== 1 || s.earlyExecutionBlocked > 0));
      return {...cell, model:id, status:verified ? 'verified' : 'unverified', fallback:registry.fallback, scenarios};
    });
  });
}

function observations(harness, model) {
  const found = [];
  for (const [family,profile] of Object.entries(profiles.families)) {
    for (const obs of profile.observations) {
      if (obs.harness !== harness || obs.model !== model || !profiles.dimensions.includes(obs.dimension)) continue;
      // The pilot is a human-reviewed Markdown measurement. Routing and rule
      // format changes require a machine-readable, digest-bound local trial.
      const pilot = obs.evidence === 'docs/reports/2026-11-17-certification-phase2-pilot.md' && committed(obs.evidence);
      if (obs.dimension === 'skillTriggerRate' && pilot &&
          createHash('sha256').update(pilot).digest('hex') === obs.sha256) {
        found.push({...obs,family,lineage:profile.lineage});
        continue;
      }
      const proof = committedJson(obs.evidence?.path);
      const bytes = committed(obs.evidence?.path);
      if (bytes && proof && createHash('sha256').update(bytes).digest('hex') === obs.evidence.sha256 &&
          ['harness','model','dimension','version'].every(key => obs[key] && obs[key] === proof[key])) {
        found.push({...proof, family, lineage:profile.lineage});
      }
    }
  }
  return found;
}

function variantFor(harness,model) {
  const qualified = cells({harness,model}).some(cell => cell.model === model && cell.status === 'verified');
  if (qualified) {
    const variants = new Set(observations(harness,model).filter(o => o.dimension === 'ruleVariant'
      && o.delivery === 'session-start' && o.enforcementSurface === 'pack-runner').map(o => o.value));
    if (variants.size === 1 && ['compact','standard'].includes([...variants][0])) return [...variants][0];
  }
  return 'explicit-procedural';
}

const clauses = [
  ['Agree scenarios before generating. Implement the whole increment without executing generated code.',
    'Use static reading and editor/LSP diagnostics during generation. Defer tests, builds, compiler checks, lint and type checks.'],
  ['Run the authorized boundary packet once at B4.','Use the gated runner. Direct shell and editing tools remain available.'],
  ['Record PASS, FAIL, BLOCKED or NOT_EXERCISED through the CLI.','Preserve the original evidence. Publish the portable goal-checker result and canonical readiness.'],
  ['End on STOP and name the owner decision. B5 requires independent owner authorization for bounded repair.',
    'Only CONTINUE admits its named action. A pending owner decision ends the session.'],
  ['Load the vlbv skill before verification.','An operator-named method or signed KBD-METHOD decision governs its phase.'],
];

export function residentRules(harness,model) {
  const variant = harness && model ? variantFor(harness,model) : 'explicit-procedural';
  const lines = clauses.map(([rule,detail],i) => variant === 'compact' ? rule :
    variant === 'standard' ? '- ' + rule : (i+1) + '. ' + rule + ' ' + detail);
  if (variant !== 'explicit-procedural') lines.push(clauses.at(-1)[1]);
  return lines.join(variant === 'compact' ? ' ' : '\n');
}

async function route(input) {
  const {team,roleId,skills = [],taskPolicy = {},catalog,harness,work,makerFamily} = input;
  if (!['implement','boundary-verify','close-out','review'].includes(work)) throw new Error('Supply the work kind for measured model routing.');
  if (!harness || !roleId || catalog?.schemaVersion !== 1 || !Array.isArray(catalog.models)) throw new Error('Supply the harness, role and models-discover catalog.');
  const creator = ['skills/process/agent-team-creator','skills/agent-team-creator']
    .map(dir => path.join(root,dir,'scripts')).find(dir => fs.existsSync(path.join(dir,'models.mjs')));
  if (!creator) throw new Error('Install the agent-team-creator model selector alongside the shared pack.');
  const {selectModel} = await import(pathToFileURL(path.join(creator,'models.mjs')));
  const {validateTeam} = await import(pathToFileURL(path.join(creator,'validation.mjs')));
  const validatedTeam = validateTeam(team);
  const policy = selectModel(validatedTeam,roleId,skills,taskPolicy,catalog);
  const eligible = [], rejected = [...policy.rejected];
  const excluded = new Set(rejected.map(record => record.id));
  const independent = work !== 'implement';
  const makerLineage = Object.hasOwn(profiles.families, makerFamily) && profiles.families[makerFamily].lineage;
  for (const model of catalog.models) {
    // Apply the ordinary team/role/skill/task selector before considering fit.
    if (excluded.has(model.id)) continue;
    const scores = observations(harness, model.catalogId ?? model.id).filter(obs => obs.dimension === 'roleStrength'
      && obs.role === work && Number.isSafeInteger(obs.trials) && obs.trials > 0
      && Number.isSafeInteger(obs.successes) && obs.successes >= 0 && obs.successes <= obs.trials);
    if (!scores.length || (independent && (!makerLineage || scores.some(obs => obs.lineage === makerLineage)))) {
      rejected.push({id:model.id, reasons:['Measured role fit and independent maker/checker lineage required for checking roles.']});
      continue;
    }
    const fit = scores.reduce((sum,o) => sum + o.successes,0) / scores.reduce((sum,o) => sum + o.trials,0);
    const firstRun = scores.filter(o => Number.isSafeInteger(o.firstRunFailures) && Number.isSafeInteger(o.firstRuns)
      && o.firstRuns > 0 && o.firstRunFailures >= 0 && o.firstRunFailures <= o.firstRuns);
    const firstRunFailureRate = firstRun.length && work === 'implement'
      ? firstRun.reduce((sum,o) => sum + o.firstRunFailures,0) / firstRun.reduce((sum,o) => sum + o.firstRuns,0) : null;
    eligible.push({model,fit,firstRunFailureRate});
  }
  const best = Math.max(...eligible.map(record => record.fit));
  const strongest = eligible.filter(record => record.fit === best);
  const lowestFailureRate = Math.min(...strongest.map(record => record.firstRunFailureRate ?? Infinity));
  const finalists = strongest.filter(record => (record.firstRunFailureRate ?? Infinity) === lowestFailureRate);
  const selected = selectModel(validatedTeam,roleId,skills,taskPolicy,
    {...catalog,models:finalists.map(record => record.model)});
  return {...selected, work, harness, measuredSuccessRate:selected.selected ? best : null,
    firstRunFailureRate:Number.isFinite(lowestFailureRate) ? lowestFailureRate : null, rejected:[...rejected,...selected.rejected]};
}

function matrixFor(args) {
  const result = cells(args);
  if (!result.length && args.harness && args.model) {
    result.push({harness:args.harness,model:args.model,family:null,status:'unverified',fallback:registry.fallback,
      scenarios:registry.scenarios.map(s => caseResult([],s))});
  }
  return result;
}

if (process.argv[1] && fs.existsSync(process.argv[1]) && fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url))) {
  try {
    const [command,...argv] = process.argv.slice(2);
    const {values} = parseArgs({args:argv,options:{harness:{type:'string'},model:{type:'string'},input:{type:'string'}}});
    let result;
    if (command === 'cells') result = matrixFor(values);
    else if (command === 'profile') {
      const seen = observations(values.harness,values.model);
      result = {harness:values.harness,model:values.model,
        measurements:Object.fromEntries(profiles.dimensions.map(name => [name,seen.filter(obs => obs.dimension === name)])),
        residentVariant:values.harness && values.model ? variantFor(values.harness,values.model) : 'explicit-procedural'};
    } else if (command === 'rules') result = residentRules(values.harness,values.model);
    else if (command === 'route' && values.input) result = await route(json(values.input));
    else throw new Error('Use cells, profile or rules [--harness ID --model ID], or route --input selection.json.');
    console.log(typeof result === 'string' ? result : JSON.stringify(result,null,2));
  } catch (error) {
    console.error('capability-matrix: ' + error.message);
    process.exitCode = 2;
  }
}
