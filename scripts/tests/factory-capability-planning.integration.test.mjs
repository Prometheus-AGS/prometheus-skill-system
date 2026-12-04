#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { performance } from 'node:perf_hooks';
import Ajv2020 from 'ajv/dist/2020.js';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const cli = process.env.FACTORY_CAPABILITY_CLI
  ? path.resolve(root, process.env.FACTORY_CAPABILITY_CLI)
  : path.join(root, 'shared/scripts/factory-capability-plan.mjs');
const base = path.join(root, 'evals/factory-capability-planning');
const fixtures = path.join(base, 'fixtures');
const reports = path.join(root, 'evals/reports/factory-capability-planning');
const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'factory-capability-planning-'));
const statusBefore = spawnSync('git', ['status', '--porcelain'], { cwd: root, encoding: 'utf8' }).stdout;

function invoke(args, expectedStatus = 0, cwd = root) {
  const started = performance.now();
  const result = spawnSync(process.execPath, [cli, ...args], { cwd, encoding: 'utf8', env: { ...process.env, THROUGHLINE: '0' } });
  const elapsedMs = performance.now() - started;
  assert.equal(result.status, expectedStatus, `${args.join(' ')}\nstdout=${result.stdout}\nstderr=${result.stderr}`);
  return { result, elapsedMs };
}
function json(args) {
  const { result, elapsedMs } = invoke(args);
  return { value: JSON.parse(result.stdout), elapsedMs, raw: result.stdout };
}
const fixture = name => path.join(fixtures, `${name}.json`);

try {
  const manifest = JSON.parse(fs.readFileSync(path.join(base, 'manifest.json'), 'utf8'));
  const expectations = JSON.parse(fs.readFileSync(path.join(base, 'expectations.json'), 'utf8'));
  assert.equal(manifest.frozenBeforeCandidateImplementation, true);
  assert.equal(expectations.authorship.candidateOutputVisible, false);
  assert.equal(manifest.openspec.version, '2.3.0');

  const ajv = new Ajv2020({ strict: false, allErrors: true });
  const indexSchema = JSON.parse(fs.readFileSync(path.join(root, 'schemas/factory-capability-planning-index.schema.json'), 'utf8'));
  const routeSchema = JSON.parse(fs.readFileSync(path.join(root, 'schemas/factory-capability-route-budgets.schema.json'), 'utf8'));
  const validateIndex = ajv.compile(indexSchema);
  const validateRoutes = ajv.compile(routeSchema);
  for (const name of ['liveagents', 'simple', 'shared-writer', 'missing-mapping', 'evidence-invalidation', 'larger-corpus']) {
    const document = JSON.parse(fs.readFileSync(fixture(name), 'utf8'));
    assert.equal(validateIndex(document), true, `${name}: ${JSON.stringify(validateIndex.errors)}`);
  }
  assert.equal(validateRoutes(JSON.parse(fs.readFileSync(fixture('route-budgets'), 'utf8'))), true, JSON.stringify(validateRoutes.errors));

  const live = json(['ready', '--index', fixture('liveagents')]).value;
  assert.equal(live.nextTask.id, expectations.liveagents.expectedFirstNextTaskId);
  assert.equal(live.nextTask.nextAction, 'dispatch');
  assert.equal(live.decomposition, 'dependency-first');
  for (const id of ['LA-S2-admission-capacity', 'LA-S3-lifecycle-cleanup', 'LA-S4-continuity-reconnect']) {
    const item = live.items.find(entry => entry.id === id);
    assert.equal(item.reasonCode, 'blocked-dependency');
    assert(item.blockedBy.length > 0);
  }
  assert(live.acceptedEvidence.unaffectedAcceptedScenarioIds.includes('one-agent-for-one-authorized-role'));
  assert(!live.nextTask.scenarioIdsToExecute.includes('one-agent-for-one-authorized-role'));
  assert(live.nextTask.acceptedScenariosExcludedFromExecution.includes('one-agent-for-one-authorized-role'));
  assert.equal(live.acceptedEvidence.unaffectedReexecutionCount, 0);
  assert.equal(live.nonClosure.closed, false);
  assert.equal(live.nonClosure.reasonCode, 'blocked-dependency');
  assert.equal(live.nonClosure.projectionMutationCount, 0);
  assert.equal(live.optionalServices.deterministicWithoutOptionalServices, true);
  assert.equal(live.providerTokenCount, 0);
  assert.equal(live.providerSpend, 0);
  assert.equal(live.modelRetryCount, 0);
  assert.equal(live.externalEffectCount, 0);
  assert.equal(live.items.length, 4);
  assert.equal(live.items.flatMap(item => item.fingerprints).filter(item => item.confirmed).length, 0);

  const liveText = invoke(['ready', '--index', fixture('liveagents'), '--format', 'text']).result.stdout;
  assert(liveText.includes('NEXT LA-S1-registration-dispatch ready'));
  assert(liveText.includes('CLOSURE closed=false'));

  const simple = json(['ready', '--index', fixture('simple')]).value;
  assert.equal(simple.decomposition, 'single-slice');
  assert.equal(simple.items.length, 1);
  assert.equal(simple.nextTask.id, expectations.simple.expectedResult.nextTaskId);

  const shared = json(['ready', '--index', fixture('shared-writer')]).value;
  assert.equal(shared.nextTask, null);
  for (const id of expectations.sharedWriter.expectedResult.blockedSliceIds) {
    assert.equal(shared.items.find(item => item.id === id).reasonCode, 'blocked-ownership');
  }

  const missing = json(['coverage', '--index', fixture('missing-mapping')]).value;
  assert.equal(missing.nonClosure.reasonCode, 'missing-mapping');
  assert(missing.coverage.some(entry => entry.gaps.length > 0 && entry.green === false));

  const large = json(['ready', '--index', fixture('larger-corpus')]).value;
  assert.equal(large.items.length, 21);
  assert.equal(large.acceptedEvidence.totalScenarios, 44);
  assert.equal(large.nextTask.id, expectations.largerCorpus.expectedNextTaskId);
  assert.equal(large.nextTask.reasonCode, 'failed');
  assert.equal(large.nextTask.nextAction, 'repair');
  const progress = large.items.find(item => item.id === expectations.largerCorpus.expectedDependencyBlockedSibling.sliceId);
  assert.equal(progress.reasonCode, 'blocked-dependency');
  assert(large.acceptedEvidence.unaffectedAcceptedScenarioIds.includes(expectations.largerCorpus.expectedAcceptedScenarioPreserved.scenarioId));
  assert.equal(large.acceptedEvidence.unaffectedReexecutionCount, 0);
  assert.equal(large.nonClosure.reasonCode, 'not-exercised');

  const override = json(['ready', '--index', fixture('larger-corpus'), '--override', 'Requirement: Position distinguishes stage and lifecycle', '--rationale', 'Independent operator chooses position first', '--revision', 'override-1']).value;
  assert.equal(override.nextTask.id, 'Requirement: Position distinguishes stage and lifecycle');
  assert.equal(override.override.applied, true);
  const invalidOverride = json(['ready', '--index', fixture('liveagents'), '--override', 'LA-S2-admission-capacity', '--rationale', 'Attempt to promote a blocked sibling', '--revision', 'override-2']).value;
  assert.equal(invalidOverride.nextTask.id, 'LA-S1-registration-dispatch');
  assert.equal(invalidOverride.override.applied, false);
  assert(invalidOverride.override.error);

  const invalidated = json(['ready', '--index', fixture('evidence-invalidation')]).value;
  assert.equal(invalidated.items.find(item => item.id === 'INV-A-scoped-invalidation').reasonCode, 'stale-evidence');
  assert.equal(invalidated.items.find(item => item.id === 'INV-B-preserve-receipt').reasonCode, 'accepted');
  assert.equal(invalidated.items.find(item => item.id === 'INV-C-dependency-blocked').reasonCode, 'blocked-dependency');
  assert.deepEqual(invalidated.acceptedEvidence.reexecutionRequiredScenarioIds, ['INV-A-proof', 'INV-D-preexisting-stale']);
  assert.deepEqual(invalidated.acceptedEvidence.unaffectedAcceptedScenarioIds, ['INV-B-proof']);
  assert.equal(invalidated.items.find(item => item.id === 'INV-D-preexisting-stale').reasonCode, 'stale-evidence');
  assert.equal(invalidated.items.find(item => item.id === 'INV-E-unknown-evidence').reasonCode, 'unknown');
  assert.equal(invalidated.items.find(item => item.id === 'INV-E-unknown-evidence').eligibility, 'unknown');
  assert.equal(invalidated.nonClosure.reasonCode, 'unknown');

  const budgets = json(['budget', '--routes', fixture('route-budgets')]).value;
  const admission = (routeId, role) => budgets.admissions.find(entry => entry.routeId === routeId && entry.role === role);
  assert.equal(admission('primary-verified', 'planner').reasonCode, 'ready');
  assert.equal(admission('primary-verified', 'planner').generationRequirementTokens, 16384);
  assert.equal(admission('primary-verified', 'planner').narrowed, false);
  assert.equal(admission('primary-verified', 'planner').fallbackUsed, false);
  assert(admission('primary-verified', 'planner').worstCaseCost >= 0.14);
  const small = admission('fallback-small-approved', 'planner');
  assert.equal(small.reasonCode, 'ready');
  assert.equal(small.fallbackUsed, true);
  assert.equal(small.narrowed, true);
  assert(small.selectedInputTokens <= 23296);
  assert.equal(small.losslessAnchorPreserved, true);
  assert.equal(small.requiredEvidencePreserved, true);
  assert(small.selectedInputTokens >= small.requiredContextTokens);
  assert(small.excludedSupplementalTokens <= small.narrowableSupplementalTokens);
  assert.equal(small.narrowedSliceId, 'LA-S1-registration-dispatch/planner-narrowed-v1');
  assert.equal(small.selectedInputTokens, 22000);
  assert.equal(small.acceptanceContractDigest, 'ee7fe161e143537e836c59b31f5a148db7de050506e1bdb6e52b86133f09723d');
  assert.equal(small.baseAcceptanceContractDigest, 'synthetic-acceptance-digest');
  assert.deepEqual(small.preservedScenarioIds, ['named-worker-registration', 'one-agent-for-one-authorized-role']);
  assert(small.requiredMappingsPreserved.includes('acceptanceScenarioIds'));
  assert.equal(admission('fallback-data-prohibited', 'planner').reasonCode, 'blocked-data-policy');
  assert.equal(admission('fallback-data-prohibited', 'planner').externalTransmission, false);
  assert.equal(admission('fallback-region-prohibited', 'planner').reasonCode, 'blocked-data-policy');
  assert.equal(admission('fallback-region-prohibited', 'planner').externalTransmission, false);
  assert.equal(admission('fallback-unknown-quota', 'planner').unknownQuota, true);
  assert.equal(admission('fallback-untokenized', 'planner').blocker, 'missing-route-tokenization');
  assert.equal(admission('fallback-untokenized', 'planner').externalTransmission, false);
  assert.equal(admission('fallback-unknown-price', 'planner').unknownPrice, true);
  assert.equal(admission('fallback-missing-narrowing', 'planner').blocker, 'missing-narrowed-slice-manifest');
  assert.equal(admission('fallback-missing-narrowing', 'planner').reasonCode, 'blocked-capacity');
  assert.equal(admission('fallback-local-resource-limited', 'planner').effectiveContextWindow, 12288);
  assert.equal(admission('fallback-small-approved', 'builder').reasonCode, 'blocked-capacity');
  assert.equal(budgets.providerTokenCountForReadOnlyProjection, 0);
  assert.equal(budgets.providerSpendForReadOnlyProjection, 0);

  const report = json(['report', '--index', fixture('liveagents'), '--routes', fixture('route-budgets')]).value;
  assert.equal(report.projection.nextTask.id, live.nextTask.id);
  const compact = invoke(['report', '--index', fixture('liveagents'), '--routes', fixture('route-budgets'), '--format', 'text']).result.stdout;
  assert(compact.includes('NEXT LA-S1-registration-dispatch ready'));
  assert(compact.includes('blocked-data-policy'.toUpperCase()));

  const actualFile = path.join(temporary, 'actual-attempts.json');
  fs.writeFileSync(actualFile, JSON.stringify([{
    routeId: 'fallback-small-approved', role: 'planner', actualRoute: 'fallback-exact',
    actualInputTokens: 22000, actualOutputTokens: 4000, actualReasoningTokens: 3000,
    retries: 0, cacheReadTokens: 1000, actualSpend: 0.02, acceptedOutcome: false
  }]));
  const reconciled = json(['reconcile', '--routes', fixture('route-budgets'), '--actual', actualFile]).value;
  assert.equal(reconciled.observedAttempts.length, 1);
  assert.equal(reconciled.observedAttempts[0].acceptanceUnchangedByCost, true);
  assert.equal(typeof reconciled.observedAttempts[0].costDelta, 'number');

  const tamperBase = path.join(temporary, 'tampered-pilot');
  fs.cpSync(base, tamperBase, { recursive: true });
  const tampered = path.join(tamperBase, 'fixtures/liveagents.json');
  const changed = JSON.parse(fs.readFileSync(tampered, 'utf8'));
  changed.requirements[0].userImpact = 1;
  fs.writeFileSync(tampered, JSON.stringify(changed));
  const refused = invoke(['ready', '--index', tampered], 1);
  assert(refused.result.stderr.includes('digest mismatch'));

  const missingSourceBase = path.join(temporary, 'missing-source-pilot');
  fs.cpSync(base, missingSourceBase, { recursive: true });
  const missingSourceManifestPath = path.join(missingSourceBase, 'manifest.json');
  const missingSourceManifest = JSON.parse(fs.readFileSync(missingSourceManifestPath, 'utf8'));
  delete missingSourceManifest.sources['liveagents-phase-1-native-dispatch.md'];
  fs.writeFileSync(missingSourceManifestPath, JSON.stringify(missingSourceManifest));
  const missingSource = invoke(['ready', '--index', path.join(missingSourceBase, 'fixtures/liveagents.json')], 1);
  assert(missingSource.result.stderr.includes('manifest has no source entry'));

  const installer = spawnSync('bash', [path.join(root, 'scripts/install-openspec.sh'), '--dry-run'], {
    cwd: root, encoding: 'utf8', env: { ...process.env, PROMETHEUS_COMMAND_DIRECTORY: path.join(temporary, 'bin') }
  });
  assert.equal(installer.status, 0, installer.stderr);
  assert(installer.stdout.includes('OpenSpec 2.3.0'));
  assert(installer.stdout.includes('SHA256SUMS'));

  const spoofBin = path.join(temporary, 'spoof-bin');
  fs.mkdirSync(spoofBin);
  fs.writeFileSync(path.join(spoofBin, 'openspec'), '#!/bin/sh\necho 2.3.0\n', { mode: 0o755 });
  const spoofed = spawnSync('bash', [path.join(root, 'scripts/install-openspec.sh'), '--dry-run'], {
    cwd: root, encoding: 'utf8', env: { ...process.env, PROMETHEUS_COMMAND_DIRECTORY: spoofBin }
  });
  assert.equal(spoofed.status, 0, spoofed.stderr);
  assert(spoofed.stdout.includes('would install standalone OpenSpec 2.3.0'));
  assert(!spoofed.stdout.includes('already installed with verified receipt'));

  const candidateRuns = {};
  for (const corpus of ['liveagents', 'larger-corpus']) {
    candidateRuns[corpus] = [];
    for (let iteration = 0; iteration < 5; iteration += 1) {
      const run = json(['ready', '--index', fixture(corpus)]);
      candidateRuns[corpus].push({
        iteration: iteration + 1,
        candidateMs: run.elapsedMs,
        nextTaskId: run.value.nextTask.id,
        baselineMs: null,
        matched: false,
        order: 'candidate-only-baseline-unavailable'
      });
    }
  }

  const statusAfter = spawnSync('git', ['status', '--porcelain'], { cwd: root, encoding: 'utf8' }).stdout;
  assert.equal(statusAfter, statusBefore, 'read-only commands changed repository state');

  fs.mkdirSync(reports, { recursive: true });
  const evidence = {
    schemaVersion: 'factory-capability-planning-candidate-evidence/v1',
    fixtureKind: 'synthetic/non-production',
    candidate: { revision: 'working-tree', correctness: 'passed' },
    incumbent: {
      revision: manifest.incumbent.revision,
      status: 'blocked',
      reason: 'The incumbent has no compatible requirement-index entry point; independent operator baseline timing is required and was not fabricated.'
    },
    candidateRuns,
    independentBehavioralAcceptanceMs: null,
    operatorInterventions: null,
    repeatedAcceptedWork: 0,
    falseClosures: 0,
    unauthorizedEffects: 0,
    silentRequirementDrops: 0,
    miniParity: 'not-evaluated-in-this-checkout',
    actualProviderRoutes: 'synthetic-only; no real dispatch or spend',
    matchedComparisonComplete: false,
    adoption: 'retain-baseline-pending-independent-paired-comparison-and-mini-parity'
  };
  fs.writeFileSync(path.join(reports, 'candidate-evidence.json'), JSON.stringify(evidence, null, 2) + '\n');
  console.log('PASS factory-capability-planning integration: 21 requirements/44 scenarios, all CLI/index/route/fallback/reconciliation checks');
  console.log('Candidate timing recorded for 5 runs per corpus; paired incumbent comparison and Mini parity remain explicitly unresolved');
} finally {
  fs.rmSync(temporary, { recursive: true, force: true });
}