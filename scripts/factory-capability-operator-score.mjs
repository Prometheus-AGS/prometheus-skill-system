#!/usr/bin/env node

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const CORPORA = ["liveagents", "larger-corpus"];
const MODES = ["incumbent", "candidate"];
const OPERATOR_COUNT = 5;
const RUNS_PER_OPERATOR = 4;
const EXPECTED_RUNS = OPERATOR_COUNT * RUNS_PER_OPERATOR;
const EXPECTATIONS_SHA256 = "3992c49ccca687f1843721ef899c551b53dc80290a5e72b3a0398cd5fc2e8782";
const CONTRACT_VERSION = "factory-capability-planning-expectations/v1.1";
const RUN_SCHEMA = "factory-capability-operator-run/v1";
const REVIEW_SCHEMA = "factory-capability-planning-operator-review/v1";
const SCORE_SCHEMA = "factory-capability-planning-operator-score/v1";
const SELECTION_REDUCTION_MIN = 0.20;
const ACCEPTANCE_REGRESSION_MAX = 0.10;
const CORRECTNESS_STATUSES = ["correct", "incorrect", "censored", "not-evaluated"];
const BEHAVIORAL_STATUSES = ["accepted", "rejected", "censored", "not-evaluated"];
const GATE_STATUSES = ["passed", "failed", "not-evaluated"];
const INCUMBENT_REVISION = "1fd964e47409971a21297b4ba44c0c5af0714d18";
const PINNED_MANIFEST_SHA256 = "e09ac6dfa04aa4993bfd8439683093eaff5e1dc3d673ec3eec793919f4224ded";
const INPUT_PIN_SCHEMA = "factory-capability-planning-operator-input-pin/v1";
const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULT_INPUT_PIN = "evals/factory-capability-planning/operator-input-pin.json";
const APPROVED_ARTIFACT_PATHS = {
  liveagents: {
    incumbent: [
      "evals/factory-capability-planning/sources/liveagents-phase-1-native-dispatch.md",
      "evals/factory-capability-planning/fixtures/liveagents.json",
      "evals/factory-capability-planning/sources/incumbent-kbd-plan-SKILL.md",
      "evals/factory-capability-planning/sources/incumbent-task-model-assignments.md"
    ],
    candidate: ["evals/reports/factory-capability-planning/raw/liveagents-compact.txt"]
  },
  "larger-corpus": {
    incumbent: [
      "evals/factory-capability-planning/sources/kbd-phase-consistency-spec.md",
      "evals/factory-capability-planning/fixtures/larger-corpus.json",
      "evals/factory-capability-planning/sources/incumbent-kbd-plan-SKILL.md",
      "evals/factory-capability-planning/sources/incumbent-task-model-assignments.md"
    ],
    candidate: ["evals/reports/factory-capability-planning/raw/larger-compact.txt"]
  }
};

const USAGE = `Usage (wizard handoff; supply five real operator files and a new output path):
  node scripts/factory-capability-operator-score.mjs \\
    --operator evals/reports/factory-capability-planning/operator-runs/operator-1-PSEUDONYM.jsonl \\
    --operator evals/reports/factory-capability-planning/operator-runs/operator-2-PSEUDONYM.jsonl \\
    --operator evals/reports/factory-capability-planning/operator-runs/operator-3-PSEUDONYM.jsonl \\
    --operator evals/reports/factory-capability-planning/operator-runs/operator-4-PSEUDONYM.jsonl \\
    --operator evals/reports/factory-capability-planning/operator-runs/operator-5-PSEUDONYM.jsonl \\
    --review evals/factory-capability-planning/operator-review.json \\
    --input-pin evals/factory-capability-planning/operator-input-pin.json \\
    --output evals/reports/factory-capability-planning/operator-score.json

--input-pin is optional and defaults to evals/factory-capability-planning/operator-input-pin.json.
Reviewer input schema: evals/factory-capability-planning/operator-review.schema.json
The scorer verifies pinned input bytes and never edits operator JSONL. Mini parity defaults to not-evaluated, which retains the baseline.`;

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function checkKeys(value, allowed, required, label) {
  assert(isObject(value), `${label} must be an object`);
  for (const key of required) assert(Object.hasOwn(value, key), `${label}.${key} is required`);
  for (const key of Object.keys(value)) assert(allowed.includes(key), `${label}.${key} is not allowed`);
}

function nonNegativeNumber(value, label) {
  assert(typeof value === "number" && Number.isFinite(value) && value >= 0, `${label} must be a finite number >= 0`);
}

function nonNegativeInteger(value, label) {
  assert(Number.isInteger(value) && value >= 0, `${label} must be an integer >= 0`);
}

function sha256(text) {
  return crypto.createHash("sha256").update(text).digest("hex");
}

function median(values) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

function sum(values) {
  return values.reduce((total, value) => total + value, 0);
}

function ratio(numerator, denominator) {
  return denominator > 0 ? numerator / denominator : null;
}

function reductionRatio(incumbentMedian, candidateMedian) {
  if (incumbentMedian === null || candidateMedian === null) return null;
  if (incumbentMedian === 0) return candidateMedian === 0 ? 0 : null;
  return (incumbentMedian - candidateMedian) / incumbentMedian;
}

function regressionRatio(incumbentMedian, candidateMedian) {
  if (incumbentMedian === null || candidateMedian === null) return null;
  if (incumbentMedian === 0) return candidateMedian === 0 ? 0 : null;
  return (candidateMedian - incumbentMedian) / incumbentMedian;
}

function parseArgs(argv) {
  if (argv.includes("--help") || argv.includes("-h")) return { help: true };
  const parsed = { operators: [], review: null, inputPin: null, output: null };
  for (let index = 0; index < argv.length; index += 1) {
    const flag = argv[index];
    assert(["--operator", "--review", "--input-pin", "--output"].includes(flag), `Unknown argument: ${flag}`);
    const value = argv[index + 1];
    assert(value && !value.startsWith("--"), `${flag} requires a path`);
    index += 1;
    if (flag === "--operator") parsed.operators.push(value);
    if (flag === "--review") {
      assert(parsed.review === null, "--review may be supplied only once");
      parsed.review = value;
    }
    if (flag === "--input-pin") {
      assert(parsed.inputPin === null, "--input-pin may be supplied only once");
      parsed.inputPin = value;
    }
    if (flag === "--output") {
      assert(parsed.output === null, "--output may be supplied only once");
      parsed.output = value;
    }
  }
  assert(parsed.operators.length === OPERATOR_COUNT, `Exactly five --operator files are required; received ${parsed.operators.length}`);
  assert(parsed.review, "--review is required");
  assert(parsed.output, "--output is required");
  parsed.inputPin ??= DEFAULT_INPUT_PIN;
  return parsed;
}

function runKey(record) {
  return JSON.stringify([record.operatorIndex, record.operatorId, record.corpus, record.mode]);
}

function runRef(run) {
  return {
    operatorIndex: run.record.operatorIndex,
    operatorId: run.record.operatorId,
    corpus: run.record.corpus,
    mode: run.record.mode,
    pairOrder: run.record.pairOrder,
    sourceFile: run.sourceFile,
    sourceLine: run.sourceLine
  };
}

function validateRawRecord(record, sourceFile, sourceLine) {
  const label = `${sourceFile}:${sourceLine}`;
  assert(isObject(record), `${label} must contain a JSON object`);
  assert(record.schemaVersion === RUN_SCHEMA, `${label}.schemaVersion must be ${RUN_SCHEMA}`);
  assert(typeof record.operatorId === "string" && record.operatorId.length > 0, `${label}.operatorId must be nonempty`);
  assert(Number.isInteger(record.operatorIndex) && record.operatorIndex >= 1 && record.operatorIndex <= 5, `${label}.operatorIndex must be 1..5`);
  assert(CORPORA.includes(record.corpus), `${label}.corpus is invalid`);
  assert(MODES.includes(record.mode), `${label}.mode is invalid`);
  assert(record.runKey === `${record.corpus}:${record.mode}`, `${label}.runKey does not match corpus/mode`);
  assert(record.pairOrder === 1 || record.pairOrder === 2, `${label}.pairOrder must be 1 or 2`);
  assert(typeof record.startedAt === "string" && record.startedAt.length > 0, `${label}.startedAt is required`);
  for (const field of ["startedEpochMs", "selectionEpochMs", "submissionEpochMs", "selectionElapsedMs", "submissionElapsedMs"]) {
    nonNegativeNumber(record[field], `${label}.${field}`);
  }
  assert(record.startedEpochMs <= record.selectionEpochMs, `${label} selection precedes start`);
  assert(record.selectionEpochMs <= record.submissionEpochMs, `${label} submission precedes selection`);
  assert(record.selectionElapsedMs === record.selectionEpochMs - record.startedEpochMs, `${label}.selectionElapsedMs is inconsistent`);
  assert(record.submissionElapsedMs === record.submissionEpochMs - record.startedEpochMs, `${label}.submissionElapsedMs is inconsistent`);
  assert(typeof record.selectedTaskId === "string" && record.selectedTaskId.length > 0, `${label}.selectedTaskId must be nonempty`);
  assert(typeof record.blockedReasonSummary === "string" && record.blockedReasonSummary.length > 0, `${label}.blockedReasonSummary must be nonempty`);
  nonNegativeInteger(record.interventions, `${label}.interventions`);
  assert(record.expectedAnswerVisible === false, `${label}.expectedAnswerVisible must be false`);
  assert(typeof record.incumbentRevision === "string" && record.incumbentRevision.length > 0, `${label}.incumbentRevision is required`);
  assert(typeof record.inputManifestSha256 === "string" && /^[0-9a-f]{64}$/.test(record.inputManifestSha256), `${label}.inputManifestSha256 is invalid`);
  assert(Array.isArray(record.artifacts), `${label}.artifacts must be an array`);
  for (const [artifactIndex, artifact] of record.artifacts.entries()) {
    assert(isObject(artifact), `${label}.artifacts[${artifactIndex}] must be an object`);
    assert(typeof artifact.path === "string" && artifact.path.length > 0, `${label}.artifacts[${artifactIndex}].path is required`);
    assert(typeof artifact.sha256 === "string" && /^[0-9a-f]{64}$/.test(artifact.sha256), `${label}.artifacts[${artifactIndex}].sha256 is invalid`);
  }
}

function expectedPairOrder(operatorIndex, corpus, mode) {
  const odd = operatorIndex % 2 === 1;
  const firstMode = corpus === "liveagents"
    ? (odd ? "incumbent" : "candidate")
    : (odd ? "candidate" : "incumbent");
  return mode === firstMode ? 1 : 2;
}

function normalizeArtifactSet(artifacts, label) {
  assert(Array.isArray(artifacts), `${label} artifacts must be an array`);
  const normalized = artifacts.map((artifact, index) => {
    checkKeys(artifact, ["path", "sha256"], ["path", "sha256"], `${label}.artifacts[${index}]`);
    assert(typeof artifact.path === "string" && artifact.path.length > 0, `${label}.artifacts[${index}].path is required`);
    assert(typeof artifact.sha256 === "string" && /^[0-9a-f]{64}$/.test(artifact.sha256), `${label}.artifacts[${index}].sha256 is invalid`);
    return { path: artifact.path, sha256: artifact.sha256 };
  });
  assert(new Set(normalized.map(artifact => artifact.path)).size === normalized.length, `${label} contains duplicate artifact paths`);
  return normalized.sort((a, b) => a.path.localeCompare(b.path));
}

function assertPinnedArtifactSet(actual, expected, label) {
  const actualNormalized = normalizeArtifactSet(actual, label);
  const expectedNormalized = normalizeArtifactSet(expected, `${label} pin`);
  assert(JSON.stringify(actualNormalized) === JSON.stringify(expectedNormalized), `${label} artifact paths or SHA-256 values drift from the approved pin`);
}

function loadInputPin(pinPath) {
  const resolvedPath = path.isAbsolute(pinPath) ? pinPath : path.resolve(REPO_ROOT, pinPath);
  const raw = fs.readFileSync(resolvedPath, "utf8");
  let pin;
  try {
    pin = JSON.parse(raw);
  } catch (error) {
    throw new Error(`${resolvedPath} is invalid JSON: ${error.message}`);
  }
  checkKeys(pin, ["schemaVersion", "incumbentRevision", "manifest", "artifacts"], ["schemaVersion", "incumbentRevision", "manifest", "artifacts"], "inputPin");
  assert(pin.schemaVersion === INPUT_PIN_SCHEMA, `inputPin.schemaVersion must be ${INPUT_PIN_SCHEMA}`);
  assert(pin.incumbentRevision === INCUMBENT_REVISION, `inputPin.incumbentRevision must be ${INCUMBENT_REVISION}`);
  checkKeys(pin.manifest, ["path", "sha256"], ["path", "sha256"], "inputPin.manifest");
  assert(pin.manifest.path === "evals/factory-capability-planning/manifest.json", "inputPin.manifest.path is not the protocol manifest");
  assert(pin.manifest.sha256 === PINNED_MANIFEST_SHA256, "inputPin.manifest.sha256 is not the protocol-pinned digest");
  const manifestPath = path.resolve(REPO_ROOT, pin.manifest.path);
  assert(sha256(fs.readFileSync(manifestPath)) === pin.manifest.sha256, "Current manifest bytes drift from the approved pin");
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  assert(manifest.incumbent?.revision === INCUMBENT_REVISION, "Current manifest incumbent revision drifts from the approved pin");

  checkKeys(pin.artifacts, CORPORA, CORPORA, "inputPin.artifacts");
  let verifiedArtifactEntries = 0;
  for (const corpus of CORPORA) {
    checkKeys(pin.artifacts[corpus], MODES, MODES, `inputPin.artifacts.${corpus}`);
    for (const mode of MODES) {
      const label = `inputPin.artifacts.${corpus}.${mode}`;
      const artifacts = normalizeArtifactSet(pin.artifacts[corpus][mode], label);
      const expectedPaths = [...APPROVED_ARTIFACT_PATHS[corpus][mode]].sort();
      assert(JSON.stringify(artifacts.map(artifact => artifact.path)) === JSON.stringify(expectedPaths), `${label} must contain exactly the approved artifact relative-path set`);
      for (const artifact of artifacts) {
        const artifactPath = path.resolve(REPO_ROOT, artifact.path);
        assert(sha256(fs.readFileSync(artifactPath)) === artifact.sha256, `${label} current bytes drift for ${artifact.path}`);
        verifiedArtifactEntries += 1;
      }
    }
  }
  return {
    path: resolvedPath,
    sha256: sha256(raw),
    pin,
    verifiedArtifactEntries,
    currentManifestAndArtifactDigestsVerified: true
  };
}

function assertRecordMatchesPin(record, inputPin, label) {
  assert(record.incumbentRevision === inputPin.pin.incumbentRevision, `${label}.incumbentRevision must be exactly ${INCUMBENT_REVISION}`);
  assert(record.inputManifestSha256 === inputPin.pin.manifest.sha256, `${label}.inputManifestSha256 must equal the protocol-pinned manifest digest`);
  assertPinnedArtifactSet(record.artifacts, inputPin.pin.artifacts[record.corpus][record.mode], label);
}

function loadOperators(operatorPaths, inputPin) {
  const resolvedPaths = operatorPaths.map(operatorPath => path.resolve(operatorPath));
  assert(new Set(resolvedPaths).size === OPERATOR_COUNT, "Operator input paths must be distinct");
  const files = [];
  const allRuns = [];

  for (const sourceFile of resolvedPaths) {
    const rawJsonl = fs.readFileSync(sourceFile, "utf8");
    const lines = rawJsonl.split("\n");
    if (lines.at(-1) === "") lines.pop();
    assert(lines.length > 0, `${sourceFile} is empty`);
    const fileRuns = [];
    lines.forEach((rawLine, lineIndex) => {
      const sourceLine = lineIndex + 1;
      assert(rawLine.trim().length > 0, `${sourceFile}:${sourceLine} is a blank JSONL record`);
      let record;
      try {
        record = JSON.parse(rawLine);
      } catch (error) {
        throw new Error(`${sourceFile}:${sourceLine} is invalid JSON: ${error.message}`);
      }
      validateRawRecord(record, sourceFile, sourceLine);
      assertRecordMatchesPin(record, inputPin, `${sourceFile}:${sourceLine}`);
      const run = { sourceFile, sourceLine, rawLine, record };
      fileRuns.push(run);
      allRuns.push(run);
    });

    assert(fileRuns.length === RUNS_PER_OPERATOR, `${sourceFile} must contain exactly four runs; found ${fileRuns.length}`);
    const operatorIds = new Set(fileRuns.map(run => run.record.operatorId));
    const operatorIndices = new Set(fileRuns.map(run => run.record.operatorIndex));
    assert(operatorIds.size === 1 && operatorIndices.size === 1, `${sourceFile} must contain one operator identity`);
    const runKeys = new Set(fileRuns.map(run => run.record.runKey));
    assert(runKeys.size === RUNS_PER_OPERATOR, `${sourceFile} contains duplicate or missing run keys`);
    for (const corpus of CORPORA) {
      for (const mode of MODES) {
        const matches = fileRuns.filter(run => run.record.corpus === corpus && run.record.mode === mode);
        assert(matches.length === 1, `${sourceFile} must contain one ${corpus}/${mode} run`);
        const record = matches[0].record;
        assert(record.pairOrder === expectedPairOrder(record.operatorIndex, corpus, mode), `${sourceFile} violates counterbalanced pairOrder for ${corpus}/${mode}`);
      }
      const orderedRuns = fileRuns
        .filter(run => run.record.corpus === corpus)
        .sort((a, b) => a.record.pairOrder - b.record.pairOrder);
      assert(orderedRuns.length === 2 && orderedRuns[0].record.pairOrder === 1 && orderedRuns[1].record.pairOrder === 2, `${sourceFile} must contain pairOrder 1 and 2 for ${corpus}`);
      assert(orderedRuns[0].record.submissionEpochMs <= orderedRuns[1].record.startedEpochMs, `${sourceFile} actual execution order violates ${corpus}: pairOrder=1 submissionEpochMs must be <= pairOrder=2 startedEpochMs`);
    }
    files.push({
      path: sourceFile,
      sha256: sha256(rawJsonl),
      rawJsonl,
      operatorId: fileRuns[0].record.operatorId,
      operatorIndex: fileRuns[0].record.operatorIndex
    });
  }

  assert(allRuns.length === EXPECTED_RUNS, `Expected ${EXPECTED_RUNS} raw runs; found ${allRuns.length}`);
  const indices = files.map(file => file.operatorIndex).sort((a, b) => a - b);
  assert(JSON.stringify(indices) === JSON.stringify([1, 2, 3, 4, 5]), "Operator indices must be exactly 1, 2, 3, 4, 5");
  assert(new Set(files.map(file => file.operatorId)).size === OPERATOR_COUNT, "Operator pseudonyms must be distinct");
  const manifests = new Set(allRuns.map(run => run.record.inputManifestSha256));
  assert(manifests.size === 1 && manifests.has(inputPin.pin.manifest.sha256), "All five operators must use the exact protocol-pinned manifest digest");

  files.sort((a, b) => a.operatorIndex - b.operatorIndex);
  allRuns.sort((a, b) =>
    a.record.operatorIndex - b.record.operatorIndex ||
    CORPORA.indexOf(a.record.corpus) - CORPORA.indexOf(b.record.corpus) ||
    a.record.pairOrder - b.record.pairOrder
  );
  return {
    files,
    runs: allRuns,
    inputManifestSha256: [...manifests][0],
    inputPin,
    exactApprovedArtifactBytesAcrossOperators: true,
    actualExecutionOrderValidated: true
  };
}

function validateRunReview(review, label) {
  const allowed = [
    "operatorIndex", "operatorId", "corpus", "mode",
    "selectionCorrectness", "blockedReasonCorrectness", "behavioralVerdict",
    "activeReviewerTimeMs", "activeTimeToAcceptanceOrRejectionMs", "waitingTimeMs",
    "acceptedScenarioCount", "notes"
  ];
  checkKeys(review, allowed, allowed, label);
  assert(Number.isInteger(review.operatorIndex) && review.operatorIndex >= 1 && review.operatorIndex <= 5, `${label}.operatorIndex must be 1..5`);
  assert(typeof review.operatorId === "string" && review.operatorId.length > 0, `${label}.operatorId must be nonempty`);
  assert(CORPORA.includes(review.corpus), `${label}.corpus is invalid`);
  assert(MODES.includes(review.mode), `${label}.mode is invalid`);
  assert(CORRECTNESS_STATUSES.includes(review.selectionCorrectness), `${label}.selectionCorrectness is invalid`);
  assert(CORRECTNESS_STATUSES.includes(review.blockedReasonCorrectness), `${label}.blockedReasonCorrectness is invalid`);
  assert(BEHAVIORAL_STATUSES.includes(review.behavioralVerdict), `${label}.behavioralVerdict is invalid`);
  nonNegativeNumber(review.activeReviewerTimeMs, `${label}.activeReviewerTimeMs`);
  nonNegativeNumber(review.waitingTimeMs, `${label}.waitingTimeMs`);
  nonNegativeInteger(review.acceptedScenarioCount, `${label}.acceptedScenarioCount`);
  assert(typeof review.notes === "string", `${label}.notes must be a string`);
  const activeVerdictTime = review.activeTimeToAcceptanceOrRejectionMs;
  if (["accepted", "rejected"].includes(review.behavioralVerdict)) {
    nonNegativeNumber(activeVerdictTime, `${label}.activeTimeToAcceptanceOrRejectionMs`);
    assert(activeVerdictTime <= review.activeReviewerTimeMs, `${label} verdict time cannot exceed total active reviewer time`);
  } else {
    assert(activeVerdictTime === null, `${label}.activeTimeToAcceptanceOrRejectionMs must be null for censored/not-evaluated`);
  }
  if (review.behavioralVerdict === "accepted") {
    assert(review.acceptedScenarioCount >= 1, `${label}.acceptedScenarioCount must be >= 1 for accepted behavior`);
  }
}

function loadReview(reviewPath, runs) {
  const resolvedPath = path.resolve(reviewPath);
  const raw = fs.readFileSync(resolvedPath, "utf8");
  let review;
  try {
    review = JSON.parse(raw);
  } catch (error) {
    throw new Error(`${resolvedPath} is invalid JSON: ${error.message}`);
  }
  const topAllowed = ["schemaVersion", "reviewer", "contract", "operatorIndependenceAttested", "localGates", "externalGates", "reviews"];
  const topRequired = topAllowed.filter(key => key !== "externalGates");
  checkKeys(review, topAllowed, topRequired, "review");
  assert(review.schemaVersion === REVIEW_SCHEMA, `review.schemaVersion must be ${REVIEW_SCHEMA}`);
  checkKeys(review.reviewer, ["reviewerId", "sessionID", "independent", "notes"], ["reviewerId", "sessionID", "independent", "notes"], "review.reviewer");
  assert(typeof review.reviewer.reviewerId === "string" && review.reviewer.reviewerId.length > 0, "review.reviewer.reviewerId is required");
  assert(typeof review.reviewer.sessionID === "string" && review.reviewer.sessionID.length > 0, "review.reviewer.sessionID is required");
  assert(review.reviewer.independent === true, "review.reviewer.independent must be true");
  assert(typeof review.reviewer.notes === "string", "review.reviewer.notes must be a string");
  assert(review.operatorIndependenceAttested === true, "review.operatorIndependenceAttested must be true");

  checkKeys(review.contract, ["expectationsSha256", "resultingContractVersion", "amendmentApproved"], ["expectationsSha256", "resultingContractVersion", "amendmentApproved"], "review.contract");
  assert(review.contract.expectationsSha256 === EXPECTATIONS_SHA256, "review.contract.expectationsSha256 does not match the frozen expectations");
  assert(review.contract.resultingContractVersion === CONTRACT_VERSION, `review.contract.resultingContractVersion must be ${CONTRACT_VERSION}`);
  assert(review.contract.amendmentApproved === true, "The v1.1 unknown amendment must be approved");

  checkKeys(review.localGates, ["status", "failures", "evidencePath", "notes"], ["status", "failures", "evidencePath", "notes"], "review.localGates");
  assert(GATE_STATUSES.includes(review.localGates.status), "review.localGates.status is invalid");
  assert(Array.isArray(review.localGates.failures) && review.localGates.failures.every(failure => typeof failure === "string"), "review.localGates.failures must be a string array");
  assert(typeof review.localGates.evidencePath === "string" && review.localGates.evidencePath.length > 0, "review.localGates.evidencePath is required");
  assert(typeof review.localGates.notes === "string", "review.localGates.notes must be a string");

  checkKeys(review.externalGates ?? {}, ["miniParity", "other"], [], "review.externalGates");
  const miniParity = review.externalGates?.miniParity ?? {
    status: "not-evaluated",
    notes: "No Mini parity result supplied; default retains the baseline."
  };
  checkKeys(miniParity, ["status", "notes"], ["status"], "review.externalGates.miniParity");
  assert(GATE_STATUSES.includes(miniParity.status), "review.externalGates.miniParity.status is invalid");
  assert(miniParity.notes === undefined || typeof miniParity.notes === "string", "review.externalGates.miniParity.notes must be a string");
  const other = review.externalGates?.other ?? [];
  assert(Array.isArray(other), "review.externalGates.other must be an array");
  other.forEach((gate, index) => {
    checkKeys(gate, ["gateId", "status", "notes"], ["gateId", "status"], `review.externalGates.other[${index}]`);
    assert(typeof gate.gateId === "string" && gate.gateId.length > 0, `review.externalGates.other[${index}].gateId is required`);
    assert(GATE_STATUSES.includes(gate.status), `review.externalGates.other[${index}].status is invalid`);
    assert(gate.notes === undefined || typeof gate.notes === "string", `review.externalGates.other[${index}].notes must be a string`);
  });
  assert(new Set(other.map(gate => gate.gateId)).size === other.length, "External gate IDs must be unique");

  assert(Array.isArray(review.reviews) && review.reviews.length === EXPECTED_RUNS, `review.reviews must contain exactly ${EXPECTED_RUNS} entries`);
  const reviewMap = new Map();
  review.reviews.forEach((runReview, index) => {
    validateRunReview(runReview, `review.reviews[${index}]`);
    const key = runKey(runReview);
    assert(!reviewMap.has(key), `Duplicate reviewer judgment for ${key}`);
    reviewMap.set(key, runReview);
  });

  const joined = runs.map(run => {
    const key = runKey(run.record);
    const judgment = reviewMap.get(key);
    assert(judgment, `Missing reviewer judgment for ${key}`);
    return { ...run, review: judgment };
  });
  assert(reviewMap.size === joined.length, "Reviewer judgments contain extras or duplicates");
  return {
    path: resolvedPath,
    sha256: sha256(raw),
    review,
    joined,
    externalGates: { miniParity, other }
  };
}

function sideView(run) {
  return {
    runRef: runRef(run),
    selectedTaskId: run.record.selectedTaskId,
    blockedReasonSummary: run.record.blockedReasonSummary,
    selectionElapsedMs: run.record.selectionElapsedMs,
    submissionElapsedMs: run.record.submissionElapsedMs,
    interventions: run.record.interventions,
    selectionCorrectness: run.review.selectionCorrectness,
    blockedReasonCorrectness: run.review.blockedReasonCorrectness,
    behavioralVerdict: run.review.behavioralVerdict,
    activeReviewerTimeMs: run.review.activeReviewerTimeMs,
    activeTimeToAcceptanceOrRejectionMs: run.review.activeTimeToAcceptanceOrRejectionMs,
    waitingTimeMs: run.review.waitingTimeMs,
    acceptedScenarioCount: run.review.acceptedScenarioCount,
    reviewerNotes: run.review.notes
  };
}

function buildPairs(joined, corpus) {
  return Array.from({ length: OPERATOR_COUNT }, (_, offset) => {
    const operatorIndex = offset + 1;
    const operatorRuns = joined.filter(run => run.record.operatorIndex === operatorIndex && run.record.corpus === corpus);
    assert(operatorRuns.length === 2, `Expected one matched pair for operator ${operatorIndex}/${corpus}`);
    const incumbent = operatorRuns.find(run => run.record.mode === "incumbent");
    const candidate = operatorRuns.find(run => run.record.mode === "candidate");
    assert(incumbent && candidate, `Missing mode for operator ${operatorIndex}/${corpus}`);
    assert(incumbent.record.operatorId === candidate.record.operatorId, `Mismatched operator identity for ${operatorIndex}/${corpus}`);
    return {
      operatorIndex,
      operatorId: incumbent.record.operatorId,
      corpus,
      incumbent: sideView(incumbent),
      candidate: sideView(candidate)
    };
  });
}

function selectionAggregate(pairs) {
  const correctPairs = pairs.filter(pair => MODES.every(mode => pair[mode].selectionCorrectness === "correct"));
  const modes = {};
  for (const mode of MODES) {
    const allSides = pairs.map(pair => pair[mode]);
    const eligibleSides = correctPairs.map(pair => pair[mode]);
    const correctMatchedTimesMs = eligibleSides.map(side => side.selectionElapsedMs);
    modes[mode] = {
      denominator: allSides.length,
      correctRunCount: allSides.filter(side => side.selectionCorrectness === "correct").length,
      rawValues: allSides.map(side => ({
        runRef: side.runRef,
        selectedTaskId: side.selectedTaskId,
        selectionElapsedMs: side.selectionElapsedMs,
        selectionCorrectness: side.selectionCorrectness
      })),
      correctMatchedTimesMs,
      medianTimeToCorrectSelectionMs: median(correctMatchedTimesMs)
    };
  }
  const reduction = reductionRatio(
    modes.incumbent.medianTimeToCorrectSelectionMs,
    modes.candidate.medianTimeToCorrectSelectionMs
  );
  return {
    matchedPairs: pairs.length,
    correctMatchedPairs: correctPairs.length,
    incorrectOrCensoredPairsRetained: pairs.length - correctPairs.length,
    modes,
    medianReductionRatio: reduction,
    medianReductionPercent: reduction === null ? null : reduction * 100,
    minimumReductionRatio: SELECTION_REDUCTION_MIN,
    passed: pairs.length === OPERATOR_COUNT && correctPairs.length === OPERATOR_COUNT && reduction !== null && reduction >= SELECTION_REDUCTION_MIN
  };
}

function acceptanceAggregate(pairs) {
  const acceptedPairs = pairs.filter(pair => MODES.every(mode => pair[mode].behavioralVerdict === "accepted"));
  const modes = {};
  for (const mode of MODES) {
    const allSides = pairs.map(pair => pair[mode]);
    const eligibleSides = acceptedPairs.map(pair => pair[mode]);
    const acceptedMatchedActiveTimesMs = eligibleSides.map(side => side.activeTimeToAcceptanceOrRejectionMs);
    const activeReviewerTimesMs = allSides.map(side => side.activeReviewerTimeMs);
    const waitingTimesMs = allSides.map(side => side.waitingTimeMs);
    modes[mode] = {
      denominator: allSides.length,
      acceptedRunCount: allSides.filter(side => side.behavioralVerdict === "accepted").length,
      rawValues: allSides.map(side => ({
        runRef: side.runRef,
        behavioralVerdict: side.behavioralVerdict,
        activeReviewerTimeMs: side.activeReviewerTimeMs,
        activeTimeToAcceptanceOrRejectionMs: side.activeTimeToAcceptanceOrRejectionMs,
        waitingTimeMs: side.waitingTimeMs,
        acceptedScenarioCount: side.acceptedScenarioCount
      })),
      acceptedMatchedActiveTimesMs,
      medianActiveTimeToIndependentAcceptanceMs: median(acceptedMatchedActiveTimesMs),
      medianTotalActiveReviewerTimeMs: median(activeReviewerTimesMs),
      totalActiveReviewerTimeMs: sum(activeReviewerTimesMs),
      waitingTimeKeptSeparate: {
        rawWaitingTimesMs: waitingTimesMs,
        medianWaitingTimeMs: median(waitingTimesMs),
        totalWaitingTimeMs: sum(waitingTimesMs),
        includedInActiveAcceptanceMetric: false
      }
    };
  }
  const regression = regressionRatio(
    modes.incumbent.medianActiveTimeToIndependentAcceptanceMs,
    modes.candidate.medianActiveTimeToIndependentAcceptanceMs
  );
  return {
    matchedPairs: pairs.length,
    acceptedMatchedPairs: acceptedPairs.length,
    rejectedCensoredOrUnevaluatedPairsRetained: pairs.length - acceptedPairs.length,
    modes,
    medianActiveAcceptanceRegressionRatio: regression,
    medianActiveAcceptanceRegressionPercent: regression === null ? null : regression * 100,
    maximumRegressionRatio: ACCEPTANCE_REGRESSION_MAX,
    passed: acceptedPairs.length === pairs.length && regression !== null && regression <= ACCEPTANCE_REGRESSION_MAX
  };
}

function interventionAggregate(pairs) {
  const result = { matchedPairs: pairs.length, modes: {} };
  for (const mode of MODES) {
    const sides = pairs.map(pair => pair[mode]);
    const interventions = sum(sides.map(side => side.interventions));
    const acceptedScenarios = sum(sides.map(side => side.acceptedScenarioCount));
    result.modes[mode] = {
      runDenominator: sides.length,
      interventions,
      acceptedScenarioDenominator: acceptedScenarios,
      interventionsPerAcceptedScenario: ratio(interventions, acceptedScenarios),
      rawValues: sides.map(side => ({
        runRef: side.runRef,
        interventions: side.interventions,
        acceptedScenarioCount: side.acceptedScenarioCount,
        behavioralVerdict: side.behavioralVerdict
      }))
    };
  }
  const incumbentRate = result.modes.incumbent.interventionsPerAcceptedScenario;
  const candidateRate = result.modes.candidate.interventionsPerAcceptedScenario;
  result.candidateMinusIncumbentInterventionsPerAcceptedScenario = incumbentRate === null || candidateRate === null ? null : candidateRate - incumbentRate;
  result.noIncrease = incumbentRate === null || candidateRate === null ? null : candidateRate <= incumbentRate;
  return result;
}

function statusCounts(joined, field, statuses) {
  const counts = Object.fromEntries(statuses.map(status => [status, 0]));
  const runRefs = Object.fromEntries(statuses.map(status => [status, []]));
  for (const run of joined) {
    const status = run.review[field];
    counts[status] += 1;
    runRefs[status].push(runRef(run));
  }
  return { counts, runRefs };
}

function buildReport(operatorData, reviewData) {
  const { joined, review, externalGates } = reviewData;
  const pairsByCorpus = Object.fromEntries(CORPORA.map(corpus => [corpus, buildPairs(joined, corpus)]));
  const selectionByCorpus = Object.fromEntries(CORPORA.map(corpus => [corpus, selectionAggregate(pairsByCorpus[corpus])]));
  const acceptanceByCorpus = Object.fromEntries(CORPORA.map(corpus => [corpus, acceptanceAggregate(pairsByCorpus[corpus])]));
  const interventionsByCorpus = Object.fromEntries(CORPORA.map(corpus => [corpus, interventionAggregate(pairsByCorpus[corpus])]));
  const allPairs = CORPORA.flatMap(corpus => pairsByCorpus[corpus]);
  const acceptanceOverall = acceptanceAggregate(allPairs);
  const interventionsOverall = interventionAggregate(allPairs);

  const selectionStatuses = statusCounts(joined, "selectionCorrectness", CORRECTNESS_STATUSES);
  const blockedReasonStatuses = statusCounts(joined, "blockedReasonCorrectness", CORRECTNESS_STATUSES);
  const behavioralStatuses = statusCounts(joined, "behavioralVerdict", BEHAVIORAL_STATUSES);
  const retainedFailures = joined.filter(run =>
    run.review.selectionCorrectness !== "correct" ||
    run.review.blockedReasonCorrectness !== "correct" ||
    run.review.behavioralVerdict !== "accepted"
  ).map(run => ({
    runRef: runRef(run),
    selectionCorrectness: run.review.selectionCorrectness,
    blockedReasonCorrectness: run.review.blockedReasonCorrectness,
    behavioralVerdict: run.review.behavioralVerdict,
    reviewerNotes: run.review.notes,
    operatorRecordPreserved: true
  }));

  const localPassed = review.localGates.status === "passed" && review.localGates.failures.length === 0;
  const operatorCorrectnessPassed = retainedFailures.length === 0;
  const selectionEfficiencyPassed = CORPORA.every(corpus => selectionByCorpus[corpus].passed);
  const behavioralAcceptancePassed = acceptanceOverall.passed;
  const interventionsPassed = interventionsOverall.noIncrease === true;
  const externalPassed = externalGates.miniParity.status === "passed" && externalGates.other.every(gate => gate.status === "passed");
  const gates = {
    localCorrectness: localPassed,
    operatorRunCorrectness: operatorCorrectnessPassed,
    medianCorrectSelectionEfficiency: selectionEfficiencyPassed,
    medianIndependentBehavioralAcceptance: behavioralAcceptancePassed,
    interventionsPerAcceptedScenario: interventionsPassed,
    externalGates: externalPassed
  };
  const blockers = [];
  const block = (code, message, details = undefined) => blockers.push({ code, message, ...(details === undefined ? {} : { details }) });

  if (review.localGates.status !== "passed") block("local-correctness-not-passed", `Local correctness gate is ${review.localGates.status}.`, { status: review.localGates.status, evidencePath: review.localGates.evidencePath });
  if (review.localGates.failures.length > 0) block("local-correctness-failures", "Reviewer supplied local correctness failures.", { failures: review.localGates.failures });
  if (selectionStatuses.counts.correct !== EXPECTED_RUNS) block("operator-selection-correctness", "Not every operator run has reviewer-judged correct next-task selection.", selectionStatuses.counts);
  if (blockedReasonStatuses.counts.correct !== EXPECTED_RUNS) block("operator-blocked-reason-correctness", "Not every free-text blocked-reason summary is reviewer-judged correct.", blockedReasonStatuses.counts);
  if (behavioralStatuses.counts.accepted !== EXPECTED_RUNS) block("operator-behavioral-acceptance", "Not every run has independent reviewer behavioral acceptance.", behavioralStatuses.counts);

  for (const corpus of CORPORA) {
    const selection = selectionByCorpus[corpus];
    if (selection.matchedPairs !== OPERATOR_COUNT || selection.correctMatchedPairs !== OPERATOR_COUNT) {
      block(`selection-${corpus}-five-correct-pairs-required`, `${corpus} requires five matched pairs with correct selection in both modes.`, {
        matchedPairs: selection.matchedPairs,
        correctMatchedPairs: selection.correctMatchedPairs,
        incorrectOrCensoredPairsRetained: selection.incorrectOrCensoredPairsRetained
      });
    } else if (selection.medianReductionRatio === null) {
      block(`selection-${corpus}-reduction-undefined`, `${corpus} median reduction is undefined, including a zero incumbent median with nonzero candidate median.`);
    } else if (selection.medianReductionRatio < SELECTION_REDUCTION_MIN) {
      block(`selection-${corpus}-below-20-percent`, `${corpus} does not achieve the frozen >=20% median reduction.`, {
        incumbentMedianMs: selection.modes.incumbent.medianTimeToCorrectSelectionMs,
        candidateMedianMs: selection.modes.candidate.medianTimeToCorrectSelectionMs,
        reductionRatio: selection.medianReductionRatio,
        minimumReductionRatio: SELECTION_REDUCTION_MIN
      });
    }
  }

  if (acceptanceOverall.acceptedMatchedPairs !== allPairs.length) {
    block("behavioral-acceptance-pairs-incomplete", "Median independent behavioral acceptance requires accepted verdicts and active verdict times for both modes in all ten pairs.", {
      matchedPairs: acceptanceOverall.matchedPairs,
      acceptedMatchedPairs: acceptanceOverall.acceptedMatchedPairs,
      rejectedCensoredOrUnevaluatedPairsRetained: acceptanceOverall.rejectedCensoredOrUnevaluatedPairsRetained
    });
  } else if (acceptanceOverall.medianActiveAcceptanceRegressionRatio === null) {
    block("behavioral-acceptance-regression-undefined", "Independent acceptance regression is undefined, including a zero incumbent median with nonzero candidate median.");
  } else if (acceptanceOverall.medianActiveAcceptanceRegressionRatio > ACCEPTANCE_REGRESSION_MAX) {
    block("behavioral-acceptance-regression-over-10-percent", "Candidate median active time to independent behavioral acceptance regresses by more than the frozen 10% limit.", {
      incumbentMedianMs: acceptanceOverall.modes.incumbent.medianActiveTimeToIndependentAcceptanceMs,
      candidateMedianMs: acceptanceOverall.modes.candidate.medianActiveTimeToIndependentAcceptanceMs,
      regressionRatio: acceptanceOverall.medianActiveAcceptanceRegressionRatio,
      maximumRegressionRatio: ACCEPTANCE_REGRESSION_MAX
    });
  }

  if (interventionsOverall.noIncrease === null) {
    block("interventions-denominator-missing", "Interventions per accepted scenario requires positive accepted-scenario denominators in both modes.", {
      incumbentAcceptedScenarios: interventionsOverall.modes.incumbent.acceptedScenarioDenominator,
      candidateAcceptedScenarios: interventionsOverall.modes.candidate.acceptedScenarioDenominator
    });
  } else if (!interventionsOverall.noIncrease) {
    block("interventions-per-accepted-scenario-increased", "Candidate interventions per accepted scenario exceed incumbent interventions per accepted scenario.", {
      incumbentRate: interventionsOverall.modes.incumbent.interventionsPerAcceptedScenario,
      candidateRate: interventionsOverall.modes.candidate.interventionsPerAcceptedScenario
    });
  }

  if (externalGates.miniParity.status !== "passed") {
    block(`mini-parity-${externalGates.miniParity.status}`, "Mini parity is an external gate and has not passed.", externalGates.miniParity);
  }
  for (const gate of externalGates.other) {
    if (gate.status !== "passed") block(`external-${gate.gateId}-${gate.status}`, `External gate ${gate.gateId} has not passed.`, gate);
  }

  const allGatesSatisfied = Object.values(gates).every(Boolean) && blockers.length === 0;
  return {
    schemaVersion: SCORE_SCHEMA,
    contract: {
      originalExpectationsVersion: "factory-capability-planning-expectations/v1",
      originalExpectationsSha256: EXPECTATIONS_SHA256,
      resultingContractVersion: CONTRACT_VERSION,
      additiveUnknownReasonCode: "unknown",
      unknownRemainsNonReadyNonClosing: true,
      thresholdsUnchanged: true,
      selectedTaskIdRole: "supporting-signal-only; reviewer judgment determines correctness",
      freeTextBlockedReasonAuthority: "independent reviewer only",
      behavioralAcceptanceAuthority: "independent reviewer only",
      requiredIndependentOperators: OPERATOR_COUNT,
      requiredMatchedPairsPerCorpus: OPERATOR_COUNT,
      minimumMedianCorrectSelectionReductionRatio: SELECTION_REDUCTION_MIN,
      maximumMedianActiveBehavioralAcceptanceRegressionRatio: ACCEPTANCE_REGRESSION_MAX,
      interventionsRule: "candidate interventions per accepted scenario must be <= incumbent"
    },
    reviewer: review.reviewer,
    operatorIndependenceAttested: review.operatorIndependenceAttested,
    inputManifestSha256: operatorData.inputManifestSha256,
    incumbentRevision: INCUMBENT_REVISION,
    inputValidation: {
      exactApprovedArtifactBytesAcrossOperators: operatorData.exactApprovedArtifactBytesAcrossOperators,
      actualExecutionOrderValidated: operatorData.actualExecutionOrderValidated,
      currentManifestAndArtifactDigestsVerified: operatorData.inputPin.currentManifestAndArtifactDigestsVerified,
      verifiedArtifactEntries: operatorData.inputPin.verifiedArtifactEntries
    },
    inputs: {
      inputPin: {
        path: operatorData.inputPin.path,
        sha256: operatorData.inputPin.sha256,
        manifest: operatorData.inputPin.pin.manifest,
        incumbentRevision: operatorData.inputPin.pin.incumbentRevision
      },
      operatorFiles: operatorData.files.map(file => ({ path: file.path, sha256: file.sha256, operatorIndex: file.operatorIndex, operatorId: file.operatorId })),
      reviewerJudgment: { path: reviewData.path, sha256: reviewData.sha256 }
    },
    rawOperatorFilesReadOnly: operatorData.files.map(file => ({ path: file.path, sha256: file.sha256, rawJsonl: file.rawJsonl })),
    rawRunsPreserved: operatorData.runs.map(run => ({ runRef: runRef(run), rawLine: run.rawLine, operatorRecord: run.record })),
    matchedPairs: pairsByCorpus,
    correctness: {
      totalRuns: joined.length,
      selection: selectionStatuses,
      blockedReasons: blockedReasonStatuses,
      behavioralAcceptance: behavioralStatuses,
      retainedFailures,
      allFailuresRetained: true
    },
    aggregates: {
      selectionByCorpus,
      activeBehavioralAcceptanceByCorpus: acceptanceByCorpus,
      activeBehavioralAcceptanceOverall: acceptanceOverall,
      interventionsByCorpus,
      interventionsOverall,
      waitingTimePolicy: "Waiting time is reported separately and is never added to active reviewer or active acceptance time."
    },
    localGates: review.localGates,
    externalGates,
    gates,
    decision: allGatesSatisfied ? "adopt" : "retain-baseline",
    blockers,
    reviewerNotes: review.reviewer.notes
  };
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    console.log(USAGE);
    return;
  }
  const outputPath = path.resolve(args.output);
  const inputPinPath = path.isAbsolute(args.inputPin) ? args.inputPin : path.resolve(REPO_ROOT, args.inputPin);
  const inputPaths = [...args.operators, args.review].map(input => path.resolve(input)).concat(inputPinPath);
  assert(!inputPaths.includes(outputPath), "Output path must not overwrite an operator JSONL, reviewer judgment, or input pin file");
  const inputPin = loadInputPin(inputPinPath);
  const operatorData = loadOperators(args.operators, inputPin);
  const reviewData = loadReview(args.review, operatorData.runs);
  const report = buildReport(operatorData, reviewData);
  fs.writeFileSync(outputPath, `${JSON.stringify(report, null, 2)}\n`, { encoding: "utf8", mode: 0o600, flag: "wx" });
  console.log(`Wrote ${outputPath}`);
  console.log(`Decision: ${report.decision}`);
  if (report.blockers.length > 0) console.log(`Blockers: ${report.blockers.map(blocker => blocker.code).join(", ")}`);
  console.log(USAGE);
}

try {
  main();
} catch (error) {
  console.error(`Error: ${error.message}`);
  console.error(USAGE);
  process.exitCode = 1;
}