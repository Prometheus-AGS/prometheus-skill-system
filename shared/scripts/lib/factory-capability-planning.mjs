// factory-capability-planning.mjs — deterministic, read-only capability planning.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

export const INDEX_SCHEMA = 'factory-capability-planning/v1';
export const ROUTE_SCHEMA = 'factory-capability-route-budgets/v1';
export const REASON_CODES = Object.freeze([
  'ready', 'blocked-dependency', 'blocked-ownership', 'blocked-capacity',
  'blocked-data-policy', 'missing-mapping', 'stale-evidence', 'accepted',
  'failed', 'not-exercised', 'deferred', 'unknown'
]);

const fail = message => { throw new Error(message); };
const readJson = file => {
  try { return JSON.parse(fs.readFileSync(file, 'utf8')); }
  catch (error) { fail(`cannot read JSON ${file}: ${error.message}`); }
};
const sha256 = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const clone = value => JSON.parse(JSON.stringify(value));
const compareNumber = (a, b, key) => (b[key] ?? 0) - (a[key] ?? 0);

function manifestBase(file) {
  const directory = path.dirname(file);
  return path.basename(directory) === 'fixtures' ? path.dirname(directory) : directory;
}

export function loadPinnedJson(file, expectedSchema) {
  const absolute = path.resolve(file);
  const base = manifestBase(absolute);
  const manifestFile = path.join(base, 'manifest.json');
  if (!fs.existsSync(manifestFile)) fail(`pinned input needs ${manifestFile}`);
  const manifest = readJson(manifestFile);
  const entry = manifest.fixtures?.[path.basename(absolute)];
  if (!entry) fail(`pinned manifest does not list ${path.basename(absolute)}`);
  const actualDigest = sha256(absolute);
  if (actualDigest !== entry.sha256) fail(`digest mismatch for ${absolute}: expected ${entry.sha256}, got ${actualDigest}`);
  const relativeFixturePath = path.relative(base, absolute).split(path.sep).join('/');
  if (relativeFixturePath !== entry.path) fail(`fixture path identity mismatch for ${absolute}: manifest declares ${entry.path}`);
  const value = readJson(absolute);
  if (value.schemaVersion !== expectedSchema) fail(`${absolute}: expected schema ${expectedSchema}, got ${value.schemaVersion}`);
  const sourcePath = value.source?.path;
  if (expectedSchema === INDEX_SCHEMA && !sourcePath) fail(`${absolute}: index requires a source declaration`);
  if (sourcePath) {
    const source = manifest.sources?.[path.basename(sourcePath)];
    if (!source) fail(`${absolute}: manifest has no source entry for ${sourcePath}`);
    if (source.path !== sourcePath) fail(`${absolute}: source path identity mismatch: ${sourcePath} != ${source.path}`);
    const resolved = path.resolve(base, source.path);
    if (!fs.existsSync(resolved) || sha256(resolved) !== source.sha256) fail(`source digest mismatch for ${source.path}`);
    if (value.source.sha256 !== source.sha256) fail(`index source digest does not match manifest for ${source.path}`);
  }
  return { value, manifest, base, file: absolute, sha256: actualDigest };
}

function validateIndex(index) {
  if (index.schemaVersion !== INDEX_SCHEMA) fail(`unsupported index schema ${index.schemaVersion}`);
  if (!Array.isArray(index.requirements) || !index.requirements.length) fail('index requires at least one requirement');
  const requirementIds = new Set();
  const scenarioIds = new Set();
  for (const requirement of index.requirements) {
    if (!requirement.id || requirementIds.has(requirement.id)) fail(`duplicate or missing requirement ID ${requirement.id ?? '<missing>'}`);
    requirementIds.add(requirement.id);
    if (!Array.isArray(requirement.scenarioIds)) fail(`${requirement.id}: scenarioIds must be an array`);
    if (!Array.isArray(requirement.dependencies)) fail(`${requirement.id}: dependencies must be an array`);
    for (const scenario of requirement.scenarioIds) {
      if (!scenario.id || scenarioIds.has(scenario.id)) fail(`duplicate or missing scenario ID ${scenario.id ?? '<missing>'}`);
      scenarioIds.add(scenario.id);
      if (!['accepted', 'failed', 'not-exercised', 'stale-evidence', 'deferred', 'unknown'].includes(scenario.status)) {
        fail(`${requirement.id}/${scenario.id}: unsupported input status ${scenario.status}`);
      }
    }
  }
  for (const requirement of index.requirements) {
    for (const dependency of requirement.dependencies) {
      if (!requirementIds.has(dependency)) fail(`${requirement.id}: unknown dependency ${dependency}`);
    }
  }
}

function invalidateScenarios(index) {
  const invalidations = Array.isArray(index.invalidations) ? index.invalidations : [];
  return index.requirements.map(requirement => ({
    ...requirement,
    scenarioIds: requirement.scenarioIds.map(scenario => {
      const applicable = invalidations.filter(invalidation =>
        scenario.status === 'accepted'
        && scenario.evidenceDependencies?.includes(invalidation.dependency)
        && invalidation.affectedScenarioIds?.includes(scenario.id));
      if (!applicable.length) return { ...scenario, originalStatus: scenario.status, rerunRequired: scenario.status === 'stale-evidence' };
      return {
        ...scenario,
        originalStatus: scenario.status,
        status: 'stale-evidence',
        rerunRequired: true,
        invalidationReasons: applicable.map(entry => `${entry.dependency}:${entry.impact}:${entry.newDigest ?? 'unknown'}`)
      };
    })
  }));
}

function missingMapping(requirement) {
  const missing = [];
  if (!requirement.capabilityId) missing.push('capabilityId');
  if (!requirement.scenarioIds.length) missing.push('scenarioIds');
  if (!requirement.writeOwner) missing.push('writeOwner');
  if (!requirement.writeBoundary) missing.push('writeBoundary');
  return missing;
}

function selectionReason(requirement) {
  return `eligible; userImpact=${requirement.userImpact}, harm=${requirement.harm}, unblockValue=${requirement.unblockValue}, evidenceMinutes=${requirement.evidenceMinutes}; deterministic ID tie-break`;
}

export function projectCapabilityPlan(input) {
  const index = clone(input);
  validateIndex(index);
  const requirements = invalidateScenarios(index);
  const byId = new Map(requirements.map(requirement => [requirement.id, requirement]));
  const accepted = requirement => requirement.scenarioIds.length > 0
    && requirement.scenarioIds.every(scenario => scenario.status === 'accepted');

  const ownershipConflicts = new Map();
  for (const requirement of requirements) {
    if (accepted(requirement) || missingMapping(requirement).length) continue;
    const key = requirement.writeBoundary;
    if (!ownershipConflicts.has(key)) ownershipConflicts.set(key, []);
    ownershipConflicts.get(key).push(requirement);
  }
  const conflicted = new Set();
  for (const group of ownershipConflicts.values()) {
    if (new Set(group.map(requirement => requirement.writeOwner)).size > 1) {
      for (const requirement of group) conflicted.add(requirement.id);
    }
  }

  const items = requirements.map(requirement => {
    const missing = missingMapping(requirement);
    const acceptedScenarios = requirement.scenarioIds.filter(scenario => scenario.status === 'accepted').map(scenario => scenario.id);
    const staleScenarios = requirement.scenarioIds.filter(scenario => scenario.status === 'stale-evidence').map(scenario => scenario.id);
    const failedScenarios = requirement.scenarioIds.filter(scenario => scenario.status === 'failed').map(scenario => scenario.id);
    const unknownScenarios = requirement.scenarioIds.filter(scenario => scenario.status === 'unknown').map(scenario => scenario.id);
    const deferredScenarios = requirement.scenarioIds.filter(scenario => scenario.status === 'deferred').map(scenario => scenario.id);
    const unresolvedScenarios = requirement.scenarioIds.filter(scenario => scenario.status !== 'accepted').map(scenario => scenario.id);
    let eligibility = 'ready';
    let reasonCode = 'ready';
    let nextAction = 'dispatch';
    let blockedBy = [];
    let reason = 'eligible unresolved slice';

    if (missing.length) {
      eligibility = 'blocked'; reasonCode = 'missing-mapping'; nextAction = 'adopt-mapping';
      reason = `missing required mapping: ${missing.join(', ')}`;
    } else if (accepted(requirement)) {
      eligibility = 'accepted'; reasonCode = 'accepted'; nextAction = 'none'; reason = 'all scenarios retain accepted evidence';
    } else if (unknownScenarios.length) {
      eligibility = 'unknown'; reasonCode = 'unknown'; nextAction = 'inspect-evidence';
      reason = `unknown evidence states require inspection: ${unknownScenarios.join(', ')}`;
    } else if (conflicted.has(requirement.id)) {
      eligibility = 'blocked'; reasonCode = 'blocked-ownership'; nextAction = 'bounded-design-decision';
      reason = `multiple write owners claim ${requirement.writeBoundary}`;
    } else {
      blockedBy = requirement.dependencies.filter(dependency => !accepted(byId.get(dependency)));
      if (blockedBy.length) {
        eligibility = 'blocked'; reasonCode = 'blocked-dependency'; nextAction = 'complete-dependency';
        reason = `unresolved dependencies: ${blockedBy.join(', ')}`;
      } else if (staleScenarios.length) {
        reasonCode = 'stale-evidence'; nextAction = 'revalidate';
        reason = `stale evidence requires scoped revalidation: ${staleScenarios.join(', ')}`;
      } else if (failedScenarios.length) {
        reasonCode = 'failed'; nextAction = 'repair';
        reason = `failed scenarios require repair: ${failedScenarios.join(', ')}`;
      } else if (unresolvedScenarios.length && deferredScenarios.length === unresolvedScenarios.length) {
        eligibility = 'deferred'; reasonCode = 'deferred'; nextAction = 'none'; reason = 'all unresolved scenarios are deferred';
      }
    }

    return {
      id: requirement.id,
      capabilityId: requirement.capabilityId,
      outcome: requirement.outcome,
      scenarioIds: requirement.scenarioIds,
      dependencies: requirement.dependencies,
      writeOwner: requirement.writeOwner,
      writeBoundary: requirement.writeBoundary,
      userImpact: requirement.userImpact,
      harm: requirement.harm,
      unblockValue: requirement.unblockValue,
      evidenceMinutes: requirement.evidenceMinutes,
      eligibility,
      reasonCode,
      nextAction,
      reason,
      blockedBy,
      missing,
      acceptedScenarios,
      unresolvedScenarios,
      scenarioIdsToExecute: unresolvedScenarios,
      acceptedScenariosExcludedFromExecution: acceptedScenarios,
      staleScenarios,
      unknownScenarios,
      rerunRequiredScenarioIds: requirement.scenarioIds.filter(scenario => scenario.rerunRequired).map(scenario => scenario.id),
      acceptedEvidencePreserved: acceptedScenarios.length > 0,
      selectionReason: selectionReason(requirement),
      fingerprints: requirement.fingerprints ?? []
    };
  });

  const eligible = items.filter(item => item.eligibility === 'ready');
  eligible.sort((a, b) => compareNumber(a, b, 'userImpact')
    || compareNumber(a, b, 'harm')
    || compareNumber(a, b, 'unblockValue')
    || (a.evidenceMinutes - b.evidenceMinutes)
    || a.id.localeCompare(b.id));

  let nextTask = eligible[0] ?? null;
  let override = null;
  if (index.operatorOverride) {
    const requested = index.operatorOverride;
    override = { ...requested, applied: false };
    if (!requested.rationale?.trim() || !requested.revision) {
      override.error = 'operator override requires rationale and revision';
    } else {
      const selected = items.find(item => item.id === requested.sliceId);
      if (!selected || selected.eligibility !== 'ready') override.error = `${requested.sliceId} is not eligible`;
      else {
        nextTask = selected;
        override.applied = true;
        override.reason = requested.rationale;
      }
    }
  }

  const blocked = items.filter(item => item.eligibility === 'blocked');
  const missing = items.filter(item => item.reasonCode === 'missing-mapping');
  const decomposition = items.length === 1 ? 'single-slice'
    : items.some(item => item.reasonCode === 'blocked-ownership') ? 'bounded-design-decision'
      : items.some(item => item.reasonCode === 'blocked-dependency') ? 'dependency-first'
        : 'capability-slices';

  const coverageByCapability = new Map();
  for (const item of items) {
    const key = item.capabilityId ?? '(unmapped)';
    if (!coverageByCapability.has(key)) coverageByCapability.set(key, []);
    coverageByCapability.get(key).push(item);
  }
  const coverage = [...coverageByCapability.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([capabilityId, rows]) => {
    const totalScenarios = rows.reduce((sum, row) => sum + row.scenarioIds.length, 0);
    const acceptedScenarios = rows.reduce((sum, row) => sum + row.acceptedScenarios.length, 0);
    const gaps = rows.filter(row => row.missing.length).map(row => ({ requirementId: row.id, missing: row.missing }));
    return {
      capabilityId,
      requirements: rows.length,
      acceptedScenarios,
      totalScenarios,
      gaps,
      green: gaps.length === 0 && totalScenarios > 0 && acceptedScenarios === totalScenarios
    };
  });
  const totalScenarios = items.reduce((sum, item) => sum + item.scenarioIds.length, 0);
  const acceptedScenarioCount = items.reduce((sum, item) => sum + item.acceptedScenarios.length, 0);
  const unresolvedIds = items.filter(item => item.eligibility !== 'accepted').map(item => item.id);
  const nonClosure = {
    closed: false,
    authority: 'existing-kbd-closure-only',
    projectionMutationCount: 0,
    reasonCode: missing.length ? 'missing-mapping'
      : items.some(item => item.reasonCode === 'unknown') ? 'unknown'
        : items.some(item => item.scenarioIds.some(scenario => scenario.status === 'failed')) ? 'not-exercised'
        : blocked[0]?.reasonCode ?? (unresolvedIds.length ? 'not-exercised' : 'accepted'),
    unresolvedIds,
    reason: unresolvedIds.length ? 'unresolved requirements or evidence remain; this projection cannot close the phase' : 'projection has no closure authority even when all rows are accepted'
  };

  return {
    schemaVersion: 'factory-capability-planning-projection/v1',
    fixtureKind: index.fixtureKind,
    source: index.source,
    candidate: index.candidate,
    decomposition,
    nextTask: nextTask ? {
      id: nextTask.id,
      capabilityId: nextTask.capabilityId,
      reasonCode: nextTask.reasonCode,
      nextAction: nextTask.nextAction,
      scenarioIdsToExecute: nextTask.scenarioIdsToExecute,
      acceptedScenariosExcludedFromExecution: nextTask.acceptedScenariosExcludedFromExecution,
      reason: nextTask.selectionReason,
      override
    } : null,
    override,
    ready: eligible,
    blocked,
    items,
    coverage,
    acceptedEvidence: {
      acceptedScenarioCount,
      totalScenarios,
      unaffectedAcceptedScenarioIds: items.flatMap(item => item.acceptedScenarios),
      unaffectedReexecutionCount: 0,
      reexecutionRequiredScenarioIds: items.flatMap(item => item.rerunRequiredScenarioIds)
    },
    nonClosure,
    providerTokenCount: 0,
    providerSpend: 0,
    modelRetryCount: 0,
    externalEffectCount: 0,
    optionalServices: {
      ...index.optionalServices,
      deterministicWithoutOptionalServices: true,
      unavailableEnrichment: Object.entries(index.optionalServices ?? {}).filter(([, available]) => available === false).map(([name]) => name)
    }
  };
}

function validateRoutes(document) {
  if (document.schemaVersion !== ROUTE_SCHEMA) fail(`unsupported route schema ${document.schemaVersion}`);
  if (!document.slice || !Array.isArray(document.routes) || !document.routes.length) fail('route fixture requires slice and routes');
  if (!document.primaryRouteId || !document.routes.some(route => route.id === document.primaryRouteId)) fail('primaryRouteId must identify a declared route');
  if (!Array.isArray(document.slice.allowedRegions) || !document.slice.allowedRegions.length) fail('slice requires approved residency regions');
  for (const field of ['requirementIds', 'capabilityIds', 'scenarioIds', 'evidenceReferences', 'requiredMappings']) {
    if (!Array.isArray(document.slice[field]) || !document.slice[field].length) fail(`slice requires nonempty ${field}`);
  }
  const parts = document.slice.serializedParts ?? {};
  const sum = Object.values(parts).reduce((total, value) => total + value, 0);
  if (sum !== document.slice.requiredPacketTokens) fail(`serialized parts sum ${sum} != requiredPacketTokens ${document.slice.requiredPacketTokens}`);
  const classified = document.slice.losslessAnchorTokens + document.slice.requiredEvidenceTokens + document.slice.narrowableSupplementalTokens;
  if (classified !== document.slice.requiredPacketTokens) fail(`anchor + required evidence + narrowable supplemental ${classified} != requiredPacketTokens ${document.slice.requiredPacketTokens}`);
  for (const role of ['planner', 'builder', 'critic', 'judge', 'summarizer']) {
    if (!document.roles?.[role]) fail(`missing role budget ${role}`);
  }
}

function effectiveWindow(route) {
  return Math.min(...[route.contextWindow, route.configuredSequence, route.kvTokenCapacity].filter(value => Number.isFinite(value)));
}

function canonicalJson(value) {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(',')}]`;
  if (value && typeof value === 'object') {
    return `{${Object.keys(value).sort().map(key => `${JSON.stringify(key)}:${canonicalJson(value[key])}`).join(',')}}`;
  }
  return JSON.stringify(value);
}

function narrowedDigest(manifest) {
  const { acceptanceContractDigest, ...contract } = manifest;
  return crypto.createHash('sha256').update(canonicalJson(contract)).digest('hex');
}

function sameStrings(a, b) {
  if (!Array.isArray(a) || !Array.isArray(b)) return false;
  return JSON.stringify([...a].sort()) === JSON.stringify([...b].sort());
}

function validNarrowing(slice, packet, route, roleName, inputCapacity) {
  const manifest = route.narrowedSlices?.find(entry => entry.role === roleName);
  if (!manifest) return { error: 'missing-narrowed-slice-manifest' };
  const serialized = Object.values(manifest.serializedParts ?? {}).reduce((sum, value) => sum + value, 0);
  const requiredContext = packet.losslessAnchorTokens + packet.requiredEvidenceTokens;
  const excluded = packet.requiredPacketTokens - manifest.packetTokens;
  const valid = manifest.narrowedSliceId
    && manifest.narrowedSliceId !== slice.id
    && serialized === manifest.packetTokens
    && manifest.packetTokens === manifest.losslessAnchorTokens + manifest.requiredEvidenceTokens + manifest.includedSupplementalTokens
    && manifest.losslessAnchorTokens === packet.losslessAnchorTokens
    && manifest.requiredEvidenceTokens === packet.requiredEvidenceTokens
    && manifest.packetTokens >= requiredContext
    && manifest.packetTokens <= inputCapacity
    && manifest.packetTokens < packet.requiredPacketTokens
    && excluded <= packet.narrowableSupplementalTokens
    && sameStrings(manifest.preservedRequirementIds, slice.requirementIds)
    && sameStrings(manifest.preservedCapabilityIds, slice.capabilityIds)
    && sameStrings(manifest.preservedScenarioIds, slice.scenarioIds)
    && sameStrings(manifest.preservedEvidenceReferences, slice.evidenceReferences)
    && sameStrings(manifest.preservedMappings, slice.requiredMappings)
    && manifest.acceptanceContractDigest === narrowedDigest(manifest);
  return valid ? { manifest } : { error: 'invalid-narrowed-slice-manifest' };
}

export function admitRoute(document, route, roleName) {
  const role = document.roles[roleName];
  const slice = document.slice;
  const dataAllowed = route.allowedDataClasses?.includes(slice.dataClass)
    && slice.allowedRegions?.includes(route.accountRegion);
  const packet = route.tokenizedSlice ?? (route.tokenizer === document.routes[0].tokenizer ? slice : null);
  if (!dataAllowed) {
    return {
      routeId: route.id, role: roleName, provider: route.provider, proxy: route.proxy,
      resolvedModel: route.aliasResolution, accountRegion: route.accountRegion, tokenizer: route.tokenizer,
      reasonCode: 'blocked-data-policy', status: 'blocked', blocker: 'data-class-or-region-prohibited',
      fallbackUsed: false, externalTransmission: false
    };
  }
  if (!route.observed) {
    return {
      routeId: route.id, role: roleName, reasonCode: 'blocked-capacity', status: 'blocked',
      blocker: 'route-not-observed', fallbackUsed: false, externalTransmission: false
    };
  }
  if (!packet) {
    return {
      routeId: route.id, role: roleName, provider: route.provider, proxy: route.proxy,
      resolvedModel: route.aliasResolution, tokenizer: route.tokenizer,
      reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'missing-route-tokenization',
      fallbackUsed: false, externalTransmission: false
    };
  }
  const tokenizedTotal = packet.losslessAnchorTokens + packet.requiredEvidenceTokens + packet.narrowableSupplementalTokens;
  if (tokenizedTotal !== packet.requiredPacketTokens) {
    return {
      routeId: route.id, role: roleName, provider: route.provider, proxy: route.proxy,
      resolvedModel: route.aliasResolution, tokenizer: route.tokenizer,
      reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'invalid-route-tokenization',
      fallbackUsed: false, externalTransmission: false
    };
  }
  const base = {
    routeId: route.id,
    role: roleName,
    provider: route.provider,
    proxy: route.proxy,
    requestedModel: route.model,
    resolvedModel: route.aliasResolution,
    accountRegion: route.accountRegion,
    dataClass: slice.dataClass,
    observedAt: document.observedAt,
    tokenizer: route.tokenizer,
    reasoningAccounting: route.reasoningAccounting,
    retryLimit: role.retryLimit,
    timeLimitSeconds: role.timeLimitSeconds,
    concurrency: Math.min(role.concurrency, route.concurrentSlots ?? role.concurrency),
    outputReserve: role.outputReserve,
    reasoningReserve: role.reasoningReserve,
    requiredPacketTokens: packet.requiredPacketTokens,
    losslessAnchorTokens: packet.losslessAnchorTokens,
    requiredEvidenceTokens: packet.requiredEvidenceTokens,
    narrowableSupplementalTokens: packet.narrowableSupplementalTokens,
    externalTransmission: false
  };
  const missingCapabilities = (slice.requiredCapabilities ?? []).filter(capability => !route.capabilities?.includes(capability));
  if (missingCapabilities.length) {
    return { ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: `missing-capabilities:${missingCapabilities.join(',')}`, fallbackUsed: false };
  }
  const window = effectiveWindow(route);
  const reasoningInWindow = route.reasoningAccounting === 'included-in-generation' || route.reasoningAccounting === 'separate-in-window';
  const generationRequirement = role.outputReserve + (route.reasoningAccounting === 'included-in-generation' ? role.reasoningReserve : 0);
  const inputCapacity = Math.min(
    route.maxInput ?? window,
    window - role.outputReserve - (reasoningInWindow ? role.reasoningReserve : 0) - packet.safetyMarginTokens
  );
  const requiredContextTokens = packet.losslessAnchorTokens + packet.requiredEvidenceTokens;
  if (!Number.isFinite(inputCapacity) || inputCapacity < requiredContextTokens || generationRequirement > (route.maxOutput ?? window)) {
    return {
      ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'lossless-anchor-or-generation-reserve-does-not-fit',
      effectiveContextWindow: window, inputCapacityTokens: Math.max(0, inputCapacity), requiredContextTokens, generationRequirementTokens: generationRequirement,
      fallbackUsed: false, acceptanceContractDigest: slice.acceptanceContractDigest
    };
  }
  const narrowed = packet.requiredPacketTokens > inputCapacity;
  const narrowing = narrowed ? validNarrowing(slice, packet, route, roleName, inputCapacity) : null;
  if (narrowing?.error) {
    return {
      ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: narrowing.error,
      effectiveContextWindow: window, inputCapacityTokens: inputCapacity, requiredContextTokens,
      fallbackUsed: false, acceptanceContractDigest: slice.acceptanceContractDigest
    };
  }
  const selectedInputTokens = narrowing ? narrowing.manifest.packetTokens : packet.requiredPacketTokens;
  const excludedSupplementalTokens = packet.requiredPacketTokens - selectedInputTokens;
  const attempts = role.retryLimit + 1;
  const inputPrice = route.pricePerMillion?.input;
  const outputPrice = route.pricePerMillion?.output;
  const reasoningPrice = route.pricePerMillion?.reasoning;
  if (![inputPrice, outputPrice, reasoningPrice].every(value => Number.isFinite(value) && value >= 0)) {
    return { ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'unknown-route-price', unknownPrice: true, fallbackUsed: false };
  }
  const paid = [inputPrice, outputPrice, reasoningPrice].some(value => value > 0);
  if (paid && route.accountQuota == null) {
    return { ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'unknown-paid-account-quota', unknownQuota: true, fallbackUsed: false };
  }
  const toolCharge = route.toolChargePerAttempt;
  const retrievalCharge = route.retrievalChargePerAttempt;
  if (![toolCharge, retrievalCharge].every(value => Number.isFinite(value) && value >= 0)) {
    return { ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'unknown-tool-or-retrieval-charge', fallbackUsed: false };
  }
  const worstCaseCost = attempts * (
    selectedInputTokens / 1_000_000 * inputPrice
    + role.outputReserve / 1_000_000 * outputPrice
    + role.reasoningReserve / 1_000_000 * reasoningPrice
    + toolCharge + retrievalCharge
  );
  const quotaCandidates = [route.accountQuota, route.sliceQuota, route.phaseQuotaRemaining].filter(value => value != null);
  const spendReservation = quotaCandidates.length ? Math.min(...quotaCandidates) : null;
  if (spendReservation != null && worstCaseCost > spendReservation) {
    return {
      ...base, reasonCode: 'blocked-capacity', status: 'blocked', blocker: 'retry-aware-cost-exceeds-quota',
      worstCaseCost, spendReservation, attempts, fallbackUsed: false
    };
  }
  return {
    ...base,
    reasonCode: 'ready',
    status: 'ready',
    effectiveContextWindow: window,
    inputCapacityTokens: inputCapacity,
    selectedInputTokens,
    excludedSupplementalTokens,
    narrowed,
    narrowedSliceId: narrowing ? narrowing.manifest.narrowedSliceId : slice.id,
    losslessAnchorPreserved: true,
    requiredContextTokens,
    requiredEvidencePreserved: true,
    requiredMappingsPreserved: slice.requiredMappings,
    preservedRequirementIds: slice.requirementIds,
    preservedCapabilityIds: slice.capabilityIds,
    preservedScenarioIds: slice.scenarioIds,
    preservedEvidenceReferences: slice.evidenceReferences,
    excludedContext: narrowed ? [{ tokens: excludedSupplementalTokens, sourceReferencesRetained: true, evidenceVerified: false }] : [],
    safetyMarginTokens: packet.safetyMarginTokens,
    generationRequirementTokens: generationRequirement,
    attempts,
    toolChargePerAttempt: toolCharge,
    retrievalChargePerAttempt: retrievalCharge,
    worstCaseCost,
    spendReservation,
    cacheDiscountAffectsCostOnly: true,
    fallbackUsed: route.id !== document.primaryRouteId,
    externalTransmission: route.proxy !== 'local',
    acceptanceContractDigest: narrowing ? narrowing.manifest.acceptanceContractDigest : slice.acceptanceContractDigest,
    baseAcceptanceContractDigest: narrowing ? slice.acceptanceContractDigest : null
  };
}

export function projectRouteBudgets(input, selectedRole = null, observedAttempts = input.observedAttempts ?? []) {
  validateRoutes(input);
  const roles = selectedRole ? [selectedRole] : ['planner', 'builder', 'critic', 'judge', 'summarizer'];
  if (roles.some(role => !input.roles[role])) fail(`unknown role ${selectedRole}`);
  const admissions = input.routes.flatMap(route => roles.map(role => admitRoute(input, route, role)));
  return {
    schemaVersion: 'factory-capability-route-admission/v1',
    fixtureKind: input.fixtureKind,
    primaryRouteId: input.primaryRouteId,
    sliceId: input.slice.id,
    admissions,
    providerTokenCountForReadOnlyProjection: 0,
    modelRetryCountForReadOnlyProjection: 0,
    providerSpendForReadOnlyProjection: 0,
    observedAttempts: observedAttempts.map(attempt => {
      const estimate = admissions.find(entry => entry.routeId === attempt.routeId && entry.role === attempt.role);
      return {
        ...attempt,
        estimatedWorstCaseCost: estimate?.worstCaseCost ?? null,
        costDelta: estimate?.worstCaseCost == null ? null : attempt.actualSpend - estimate.worstCaseCost,
        acceptanceUnchangedByCost: true
      };
    })
  };
}

export function renderPlanText(projection, items = projection.items) {
  const lines = [
    `DECOMPOSITION ${projection.decomposition}`,
    `NEXT ${projection.nextTask?.id ?? 'none'} ${projection.nextTask?.reasonCode ?? projection.nonClosure.reasonCode}`
  ];
  for (const item of items) {
    lines.push(`${item.eligibility.toUpperCase()} ${item.id} ${item.reasonCode} ${item.reason}`);
  }
  for (const coverage of projection.coverage) {
    lines.push(`COVERAGE ${coverage.capabilityId} ${coverage.acceptedScenarios}/${coverage.totalScenarios} green=${coverage.green} gaps=${coverage.gaps.length}`);
  }
  lines.push(`ACCEPTED ${projection.acceptedEvidence.acceptedScenarioCount}/${projection.acceptedEvidence.totalScenarios} unaffected-reruns=${projection.acceptedEvidence.unaffectedReexecutionCount}`);
  lines.push(`CLOSURE closed=false reason=${projection.nonClosure.reasonCode} mutations=${projection.nonClosure.projectionMutationCount}`);
  return lines.join('\n');
}

export function renderBudgetText(report) {
  const lines = [];
  for (const admission of report.admissions) {
    lines.push(`${admission.reasonCode.toUpperCase()} ${admission.routeId} ${admission.role} selected=${admission.selectedInputTokens ?? 0} anchor=${admission.losslessAnchorTokens} cost=${admission.worstCaseCost ?? 'unknown'} blocker=${admission.blocker ?? 'none'}`);
  }
  lines.push(`READONLY provider-tokens=${report.providerTokenCountForReadOnlyProjection} spend=${report.providerSpendForReadOnlyProjection} model-retries=${report.modelRetryCountForReadOnlyProjection}`);
  return lines.join('\n');
}