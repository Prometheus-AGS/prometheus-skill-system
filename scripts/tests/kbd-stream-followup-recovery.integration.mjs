#!/usr/bin/env node
// Qualify one signed follow-up build and case after a stream-refusal recovery
// case fails physically. The lineage is genuine: the authority read, stream
// build and stream case are admitted by their own qualified CLIs before the
// candidate CLI admits the follow-up.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { canonical } from './lib/kbd-phase-closure-adapter.mjs';

const { values: { mode } } = parseArgs({ options: { binary: { type: 'string' }, mode: { type: 'string' } } });
const local = name => path.join(os.homedir(), '.local/bin', name);
// The stream lineage pins the CLI that preceded the stream recovery.
process.env.KBD_STREAM_PREDECESSOR ??= local('prometheus.before-stream-refusal.pw65aEHO');
const { runStreamLineage, streamFixture: f } = await import('./kbd-stream-refusal-recovery.integration.mjs');

const streamCliDigest = 'dc21199cb7f1811a2e911e3b3bd0299858e0643c50bbe1ff56797bbe0e6facb8';
const streamReader = fs.realpathSync(process.env.KBD_FOLLOWUP_STREAM_READER ?? local('prometheus'));
assert.equal(f.sha(fs.readFileSync(streamReader)), streamCliDigest);
const uar = fs.realpathSync(process.env.KBD_PROVIDER_FIXTURE_SOURCE ?? path.join(os.homedir(), 'Projects/prometheus/universal-agent-runtime'));
// The reviewed UAR fixture repair: preapprove the MCP tool through administrator configuration.
const runtimeFixture = 'scripts/acceptance/fixtures/dedicated-runtime.mjs';
const venueModule = 'scripts/behaviors/support/runtime-harness-parent-b4-knowledge-venue.mjs';
const listed = [runtimeFixture, venueModule].sort();
const pinnedBefore = Object.fromEntries(listed.map(name => [name, fs.readFileSync(path.join(f.historicalRoot, name))]));
const reviewedAfter = Object.fromEntries(listed.map(name => [name, fs.readFileSync(path.join(uar, name))]));
const message = 'Knowledge fixture POST /v1/chat/completions returned 504';
const failureLine = 'B4 native graph worker failed: ' + message;
const followupSource = f.newSource.replace('println!("visible-{venue}");', 'println!("listed-{venue}");');
assert.notEqual(followupSource, f.newSource);

function historicalFailure() {
  const id = 'bb230508b5f28db764d8ccc5dcd4ee77c9459ce38efe4a4dc840a03f9c1ddc33';
  const item = path.join(uar, '.kbd-orchestrator/phases/runtime-harness-gap-closure/evidence/items/KNOWLEDGE-01/focused-' + id);
  const [command] = f.read(path.join(item, 'attempt.json')).commands;
  assert.deepEqual([command.kind, command.outcome, command.exitCode], ['scenario', 'failed', 1]);
  const stderr = fs.readFileSync(path.join(item, command.stderr.path));
  assert.equal(f.sha(stderr), command.stderr.sha256);
  const lines = stderr.toString().split('\n');
  const guards = lines.filter(line => line.startsWith('{"kind":"uar.b4-guarded-command/v1"')).map(line => JSON.parse(line));
  assert.ok(lines.includes(failureLine));
  assert.deepEqual(guards.map(g => [g.focusGrantId, g.cucumberStarts, g.disposition]), [[id, 1, 'UNRECONCILED_CHILD']]);
  return { grant: id, gate: command.gateId, stderrSha256: command.stderr.sha256 };
}
const historical = historicalFailure();

// The stream case reproduces the UAR failure shape; the follow-up runs the rebuilt binaries.
const worker = String.raw`
if (selected.manifest.nonce === 'stream') {
  const focusGrantId=Object.keys(state.focusedGrants).find(id=>state.focusedGrants[id]===selected);
  const guard={kind:'uar.b4-guarded-command/v1',commandId:step,disposition:'UNRECONCILED_CHILD',cucumberStarts:1,
    focusGrantId,contractDigest:selected.manifest.contractDigest,candidateSourceSha256:config.candidateSourceSha256};
  const message='${message}';
  console.error('B4 native graph worker failed: '+message);
  console.error(JSON.stringify(guard));
  console.error('Error: '+message);
  process.exit(1);
}
if (selected.manifest.nonce === 'followup') {
  const {spawnSync}=await import('node:child_process');
  for (const venue of ['linux','macos']) {
    const pin=config.knowledge.venues[venue].runtime;
    assert.equal(createHash('sha256').update(fs.readFileSync(pin.path)).digest('hex'),pin.sha256);
    const r=spawnSync('./'+pin.path,step==='control'?['revoked']:[],{encoding:'utf8'});
    assert.ifError(r.error); assert.equal(r.status,0,r.stderr);
    assert.equal(r.stdout.trim(),step==='control'?'denied':'listed-'+venue);
  }
  // The provider oracle pins the venue module; the signed reviewed follow-up edit is its approved setup.
  assert.ok(Object.hasOwn(config.approvedSources,'${venueModule}'));
  config.approvedSources['${venueModule}']='${f.sha(reviewedAfter[venueModule])}';
}
`;

await runStreamLineage({
  streamReader, worker, failure: message, files: pinnedBefore,
  async continue(ctx0) {
    const { ctx, suite, current, originalId, membershipSha256, binding, reader, readerSource, sha: hashFile, stage, edit,
      ledger, dispatch, deny, recover, launches, checkArchive, selectCandidate, retain, summary, imported, ancestors,
      signAndAdmit, gate, worklistItem, git, commit, preserved, stream } = ctx0;
    const { fixed: failedGrant, files, repaired: failedId, failed, source: previous, buildGrant: streamBuildGrant } = stream;
    const leaf = ledger(failedId);
    const pin = (root, file) => ({ path: path.relative(root, file), sha256: hashFile(file) });
    const keep = (name, content) => { retain(leaf, name, content); return pin(ctx.project, path.join(leaf, name)); };
    const attempt = f.read(path.join(leaf, 'attempt.json'));
    const [cmd] = attempt.commands;
    const lines = fs.readFileSync(path.join(leaf, cmd.stderr.path), 'utf8').split('\n');
    assert.ok(lines.includes(failureLine));
    const guards = lines.filter(l => l.startsWith('{"kind":"uar.b4-guarded-command/v1"')).map(l => JSON.parse(l));
    assert.equal(guards.length, 1);
    assert.equal(guards[0].candidateSourceSha256, previous.afterSha256);
    const guard = keep('case-guard.json', f.encode(guards[0]));
    retain(ctx.base, 'followup-blocked.json', f.encode({ status: 'BLOCKED', attempted: 'Disposable repaired stream case.',
      observed: 'One worker started and failed with a fixture 504. No control start.',
      evidence: [cmd.stdout.path, cmd.stderr.path], sourceDigests: { [guard.path]: guard.sha256 } }));
    suite.success(dispatch('record', failedId, ['--entry', path.join(ctx.base, 'followup-blocked.json')]), 'record failed stream case');
    const observation = pin(ctx.project, path.join(leaf, 'observation.json'));

    // The follow-up repair is a new commit on the original base; its patch applies to the previous build's tree.
    const newCommit = commit(followupSource, 'Follow-up owner-stream repair');
    const source = { beforeSha256: previous.afterSha256, afterSha256: f.sha(f.inventory(followupSource)),
      priorCommit: previous.commit, commit: newCommit, tree: git('rev-parse', 'HEAD^{tree}') };
    assert.notEqual(source.tree, previous.tree);
    const patchBytes = suite.success(ctx.command('/usr/bin/git', ['diff', '--no-color', '--no-ext-diff', '--no-textconv',
      '--no-renames', '--abbrev=8', '--src-prefix=a/', '--dst-prefix=b/', previous.tree, source.tree, '--']), 'diff follow-up Rust repair');
    const productPatch = keep('followup-product.patch', patchBytes);
    const sourceReview = keep('followup-product-review.json', f.encode({ kind: 'kbd.stream-product-review/v1', outcome: 'approved',
      source, originalGrantSha256: failedId, failedGateId: cmd.gateId, patchSha256: productPatch.sha256 }));
    const common = { rootGrantSha256: originalId, originalGrantSha256: failedId, failedGateId: failed.gate.gateId,
      failedReceiptSha256: f.sha(canonical(failed.gate)), membershipSha256, bindingRevision: binding.bindingRevision,
      fixtureEnv: 'FIXTURE_SET', predecessorAttempt: failed.attempt, settlement: failed.settlement, observation, failureLine };
    const ctl = 'stream-build.mjs', cfg = 'stream-build.json', resultPath = 'reports/build-result.json', inventoryFile = 'source-inventory.json';
    const buildConfig = { ...f.read(path.join(streamBuildGrant.preparedRoot, cfg)), source, gitCommit: source.commit,
      gitTree: source.tree, candidateSourceSha256: source.afterSha256, cli: current };
    const inputs = { [ctl]: f.controller, [cfg]: f.encode(buildConfig), [inventoryFile]: f.inventory(followupSource),
      'original-source-inventory.json': f.inventory(f.newSource), 'stage/src/main.rs': followupSource };
    const caseStep = failedGrant.steps[0];
    const buildGrant = { ...failedGrant, ...stage('followup-build', inputs), steps: [{ ...caseStep, commandRef: 'build-server-full',
      argv: [caseStep.argv[0], ctl], env: { PATH: caseStep.env.PATH, UAR_STREAM_BUILD_CONFIG: cfg } }] };
    const anchor = name => ({ path: name, sha256: buildGrant.inputDigests[name] });
    const controllerReview = keep('followup-controller-review.json', f.encode({ kind: 'kbd.stream-build-controller-review/v1',
      originalGrantSha256: failedId, failedGateId: cmd.gateId, outcome: 'approved', reviewer: 'disposable-build-reviewer', source,
      controller: anchor(ctl), config: anchor(cfg), recipes: f.recipes, inputMapSha256: f.sha(canonical(buildGrant.inputDigests)) }));
    const build = { kind: 'kbd.focused-stream-followup-build/v1', ...common, correctedGrant: buildGrant,
      streamBuild: { source, sourceReview, productPatch, controllerReview, sourceInventory: anchor(inventoryFile), controller: anchor(ctl),
        config: anchor(cfg), resultPath, recipes: f.recipes } };
    selectCandidate(current);
    const before = ctx.inspect();
    const lineage = [...ancestors, failedId];
    assert.deepEqual(Object.keys(before.focusedGrants).sort(), [...lineage].sort());
    assert.deepEqual(launches().map(r => r.step), Array(6).fill('case'));
    const reject = (label, object, mutate, pattern) => {
      const modified = structuredClone(object); mutate(modified);
      deny(label, recover(modified, label), pattern);
    };
    if (mode === 'denied') {
      reject('mismatched-failure-line', build, p => { p.failureLine = 'B4 native graph worker failed: another failure'; }, /stream|failure|control/i);
      // A settlement beside the failed attempt whose first resource still differs from the independent inventory.
      const settled = f.read(path.join(ctx.project, failed.settlement.path));
      const unsettled = keep('unsettled-settlement.json', f.encode({ ...settled,
        resources: settled.resources.map((r, i) => (i ? r : { ...r, observed: 'still-running' })) }));
      reject('unsettled-followup-resources', build, p => { p.settlement = unsettled; }, /settlement/i);
      reject('first-repair-base', build, p => { p.streamBuild.source = { ...source, priorCommit: newCommit }; }, /stream|identity|chain|frozen/i);
      // Same source commit as a first build, so only the parent-kind rule can refuse the old kind.
      reject('stream-kind-from-failed-stream', build, p => { p.kind = 'kbd.focused-stream-refusal-build/v1'; delete p.failureLine;
        p.streamBuild.source = { ...p.streamBuild.source, priorCommit: p.streamBuild.source.commit }; }, /exact failed authority-read leaf/);
      assert.deepEqual(ctx.inspect().focusedGrants, before.focusedGrants);
    }
    summary.operation = 'admit follow-up build';
    const { grantId: buildId, admit: replayBuild } = signAndAdmit(build, 'followup-build-once');
    deny('replayed-followup-build', replayBuild(), /spent|already|incompatible|lineage/i);
    assert.equal(ctx.inspect().focusedGrants[buildId].recoveredFrom, failedId);
    suite.success(gate(buildId, buildGrant, 0), 'run follow-up native build');
    const built = f.receipt(ctx.inspect(), buildId, 0);
    assert.deepEqual([built.outcome, built.exitCode], ['passed', 0]);
    deny('spent-followup-build', gate(buildId, buildGrant, 0), /spent/);
    const buildEvidence = pin(buildGrant.preparedRoot, path.join(buildGrant.preparedRoot, resultPath));

    const nextFiles = { ...files, [reader]: readerSource(hashFile(current), true), ...reviewedAfter };
    const oldPlan = JSON.parse(files[f.planPath]), oldFixture = JSON.parse(files[f.fixturePath]);
    nextFiles[f.planPath] = f.encode({ ...oldPlan, candidateSourceSha256: source.afterSha256 });
    oldFixture.candidateSourceSha256 = source.afterSha256;
    for (const venue of f.venues) {
      const bytes = fs.readFileSync(path.join(buildGrant.preparedRoot, 'stage', f.outputName(venue)));
      nextFiles[f.nativePath(venue)] = bytes;
      oldFixture.knowledge.venues[venue].runtime.sha256 = f.sha(bytes);
      oldFixture.commands.case.variants[0].inputs[venue].sha256 = f.sha(bytes);
    }
    nextFiles[f.fixturePath] = f.encode(oldFixture);
    // One reviewed case manifest per edit list: every listed edit is staged, patched and reviewed together.
    const caseManifest = (label, names, extra = {}) => {
      const corrected = { ...failedGrant, ...stage(label, { ...nextFiles, ...extra }) };
      for (const v of f.venues) fs.chmodSync(path.join(corrected.preparedRoot, f.nativePath(v)), 0o700);
      const patch = keep(label + '-fixture.patch', names.map(name => f.diff(path.join(failedGrant.preparedRoot, name),
        path.join(corrected.preparedRoot, name), name)).join(''));
      const review = keep(label + '-fixture-review.json', f.encode({ kind: 'kbd.stream-fixture-review/v1', originalGrantSha256: failedId,
        failedGateId: cmd.gateId, observationSha256: observation.sha256, patchSha256: patch.sha256, outcome: 'approved' }));
      const manifest = { kind: 'kbd.focused-stream-followup-recovery/v1', ...common, correctedGrant: corrected,
        reader: { ...edit(failedGrant, corrected, reader), previousCliSha256: streamCliDigest, qualifiedCliSha256: hashFile(current) },
        streamRepair: { source, buildGrantSha256: buildId, buildGateId: built.gateId, buildReceiptSha256: f.sha(canonical(built)), buildEvidence,
          edits: names.map(name => edit(failedGrant, corrected, name)), planPath: f.planPath, review, patch } };
      return { corrected, patch, review, manifest };
    };
    const launcher = failedGrant.steps[0].argv[1];
    const original = name => fs.readFileSync(path.join(failedGrant.preparedRoot, name), 'utf8');
    const { corrected, patch, review, manifest: final } = caseManifest('followup', listed);
    if (mode === 'denied') {
      reject('no-followup-build', final, p => { p.streamRepair.buildGrantSha256 = stream.buildId; }, /build|authority/i);
      reject('wrong-followup-receipt', final, p => { p.streamRepair.buildReceiptSha256 = failed.attempt.sha256; }, /build|receipt/i);
      reject('unlisted-edit', final, p => { p.streamRepair.edits = p.streamRepair.edits.slice(0, 1); }, /stream|input|original|case|scope/i);
      reject('mispinned-edit', final, p => { p.streamRepair.edits[0].beforeSha256 = 'f'.repeat(64); }, /stream|input|original|case/i);
      // A listed edit beside the reader that the reviewed patch does not cover.
      const sibling = path.posix.join(path.posix.dirname(venueModule), 'runtime-harness-parent-b4-knowledge-venue-cases.mjs');
      assert.ok(failedGrant.inputDigests[sibling] && !listed.includes(sibling));
      const unreviewed = caseManifest('unreviewed', [...listed, sibling].sort(), { [sibling]: original(sibling) + '\n// unreviewed\n' }).manifest;
      reject('unreviewed-listed-edit', unreviewed, p => { p.streamRepair.patch = patch; p.streamRepair.review = review; },
        /patch scope differs/);
      // A fully reviewed listed edit beside the reader that deletes one of the scenario's assertions.
      const assertion = original(venueModule).split('\n').find(line => /^\s*assert\.[a-zA-Z]+\(.*\);\s*$/.test(line));
      const weakenedVenue = reviewedAfter[venueModule].toString().replace(assertion + '\n', '');
      assert.ok(assertion && weakenedVenue !== reviewedAfter[venueModule].toString());
      const weakened = caseManifest('weakened', listed, { [venueModule]: weakenedVenue }).manifest;
      reject('removed-assertion', weakened, () => {}, /exact original assertions/);
      // A fully reviewed edit to the scenario oracle: only the oracle rule can refuse it.
      assert.ok(launcher.endsWith('.mjs') && failedGrant.inputDigests[launcher]);
      const oracle = caseManifest('oracle', [...listed, launcher].sort(), { [launcher]: original(launcher) + '\n// oracle rewrite\n' }).manifest;
      reject('changed-original-oracle', oracle, () => {}, /frozen case/);
      reject('swapped-followup-binary', final, p => { p.correctedGrant.inputDigests[f.nativePath('macos')] = failedGrant.inputDigests[f.nativePath('macos')]; },
        /stream|input|original|receipt|binary|case|setup/i);
      reject('fixed-pair-on-followup', final, p => { const [a, b] = p.streamRepair.edits; delete p.streamRepair.edits;
        p.streamRepair.cases = a; p.streamRepair.store = b; }, /stream|identity|evidence/i);
      assert.deepEqual(ctx.inspect().activeGates, {});
      assert.equal(launches().length, 6);
    }
    summary.operation = 'admit follow-up case';
    const { grantId: followup, admit: replayFollowup } = signAndAdmit(final, 'followup-reviewed');
    const zero = ctx.inspect();
    assert.deepEqual(zero.focusedGrants[followup].starts, {});
    assert.equal(zero.focusedGrants[followup].recoveredFrom, buildId);
    assert.equal(worklistItem().nextAction, 'kbd-item-run.mjs run --phase ' + ctx.phase + ' --item ' + failedGrant.scenarioId + ' --grant ' + followup);
    deny('early-followup-control', gate(followup, corrected, 1), /predecessor/);
    deny('replayed-followup-authority', replayFollowup(), /spent|already|lineage|incompatible/i);
    retain(corrected.preparedRoot, 'reports/signed-expected.json', f.encode({ id: followup, manifestSha256: f.sha(canonical(corrected)) }));
    suite.success(dispatch('run', followup), 'run exact follow-up pair');
    const after = ctx.inspect();
    const last = f.receipt(after, followup, 0), control = f.receipt(after, followup, 1);
    assert.deepEqual([last?.outcome, control?.outcome], ['passed', 'passed']);
    assert.ok(built.sourceRevision < last.sourceRevision && last.sourceRevision < control.sourceRevision);
    assert.deepEqual(after.focusedGrants[followup].starts, { 0: last.gateId, 1: control.gateId });
    deny('repeat-followup-case', gate(followup, corrected, 0), /spent/);
    deny('repeat-followup-control', gate(followup, corrected, 1), /spent/);
    const terminal = ctx.inspect();
    assert.deepEqual(terminal.activeGates, {});
    assert.deepEqual(terminal.validationFreeze, before.validationFreeze);
    assert.equal(terminal.membershipSha256, membershipSha256);
    for (const key of lineage) {
      assert.deepEqual(terminal.focusedGrants[key], before.focusedGrants[key]);
      assert.deepEqual(f.receipt(terminal, key, 0), f.receipt(before, key, 0));
      assert.equal(f.receipt(terminal, key, 1), undefined);
    }
    const retained = [...preserved, failed.attempt, failed.settlement, observation, guard, productPatch, sourceReview, controllerReview, review, patch];
    for (const file of retained) assert.equal(hashFile(path.join(ctx.project, file.path)), file.sha256);
    for (const [file, digest] of Object.entries(imported)) assert.equal(hashFile(path.join(ctx.project, file)), digest);
    checkArchive();
    const ends = launches();
    assert.deepEqual(ends.map(r => r.step), [...Array(6).fill('case'), 'case', 'control']);
    for (const effect of ends) assert.throws(() => process.kill(effect.pid, 0), { code: 'ESRCH' });
    console.log(JSON.stringify({ mode, operation: 'complete', verdict: 'PASS', qualifiedCliSha256: hashFile(current), historical,
      productScope: 'Disposable native compiler invocations on this host only; no UAR product execution.',
      lineage, buildId, followup, receipts: [built, last, control], membershipSha256, refusals: summary.refusals }));
  },
});
