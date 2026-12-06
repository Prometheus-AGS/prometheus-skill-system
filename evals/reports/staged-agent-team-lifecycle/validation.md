# Full 1.25.0 local qualification

Full #298 was qualified against upstream `b82bc2861d13ebd5dc6337d26774168b54a87c52` (1.24.0) on `codex/staged-agent-team-lifecycle-298`. The verified production commit is `b333ac1cd9b1c848d6f080ff57173fe00f8a0b52`. Both packs use OpenSpec 2.3.0. Mini PR 117 identifies `40d43b795fa7f20dfba7c18d30d22501cff10d8e` as the six-file shared baseline. The first two end-to-end proofs were published at `835c1b791696c73bc685c2b64685db33ee3a7ca2`.

## Acceptance evidence

| OpenSpec requirement | Local production evidence |
| --- | --- |
| Provisional discovery | Goal-only, optional story, draft, stale and missing story, bounded questions and native permission limits. A new CLI process retrieves findings, assumptions, origin and open questions. |
| Reconcile against the plan | The existing writer applies the diff, records reasons/revisions, retains prior work, prevents overlapping managed or unresolved legacy writers, and preserves disjoint workers. |
| Authorized live revision | A live child publishes once, loses acknowledgement and exits. The host reads its exact effect ID from the real destination. A second child continues across transfer. Stale generations, competing intents and unresolved effects are refused. Same-intent replay survives restart. Split, keep and merge preserve scoped evidence, unfinished work and allocated quota. |
| Assignment route selection | Configured routes are checked against task model policy, data locality, deployment/override support, evidence and resource bounds. Rebinding an alias requires an explicit change. The 1.24 capability planner regression passed. |
| Review the pinned skill | Inert bytes and their upstream identity, reference files, dependencies, role, harness and paired receipt are checked. The first-party fixture's single mapping raises one predeclared correct output from zero to one. |
| Provision before dependent dispatch | The packaged CLI fetches a pinned fixture over loopback, installs in a temp project, asks the native Codex app-server for fresh discovery, then admits the exact generation. Wrong version, denied review, cache miss and failed readback block dispatch. Hard termination immediately before and after state commit verifies rollback versus replay. |
| Evidence-based rollout | Two receipt histories, identical expected rows and a fresh verifying process. Both topologies meet both cases and produce the same SHA-256. Solo uses two of six allowed invocations, specialists use four. The measured handoffs are one and three with zero failures. Both incur zero paid cost. Retain the single-builder default. |

The recorded report includes the exact CLI digest, all 41 portable decisions, paired outputs, elapsed times, quota and independent verification receipts. The checks used isolated projects and native read-only discovery. The sample measures deterministic fixture work. Production model quality, token consumption and human preference are unmeasured. Other native harnesses require a configured read-only inventory adapter. Role isolation is a host capability. [Independent Codex report](independent-codex.json)

Three independent Codex reviewers examined writer lifetime/route policy, provisioning/discovery, and lifecycle scope. Review found and resolved interrupted installation recovery, legacy ownership/glob conflicts, same-generation redispatch, terminal effect readback, task-specific model policy and quota conservation through split/keep/merge. The reviewers approved the identified build. The provisioning reviewer independently executed the packaged npm command on that commit. All 164 creator files compared byte-for-byte with each generated package.

## Reproduce locally

Run these commands from the isolated Full root with locked root, runtime and site dependencies installed. Each listed gate exited zero. Native Codex discovery used an isolated trusted fixture project. The project-local installer fixture used a first-party inert artifact, a loopback upstream and a temporary home.

```bash
npm --prefix skills/process/agent-team-creator/runtime run build
npm run generate:harness-adapters
npm run generate:skills-index
npm run docs:sync
npm run build
STAGED_TEAM_REPORT=/private/tmp/full298-source-proof.json npm run test:staged-agent-team
STAGED_TEAM_CLI="$PWD/dist/plugins/claude/prometheus-skill-pack/skills/agent-team-creator/scripts/cli.mjs" STAGED_TEAM_REPORT=/private/tmp/full298-claude-proof.json npm run test:staged-agent-team
STAGED_TEAM_CLI="$PWD/dist/plugins/codex/prometheus-skill-pack/skills/agent-team-creator/scripts/cli.mjs" STAGED_TEAM_REPORT=/private/tmp/full298-codex-proof.json npm run test:staged-agent-team
STAGED_TEAM_CLI="$PWD/dist/plugins/codex/prometheus-skill-pack/skills/agent-team-creator/scripts/cli.mjs" STAGED_TEAM_REPORT=/private/tmp/full298-final-independent.json npm run test:staged-agent-team
node --test skills/process/agent-team-creator/tests/state.integration.mjs
npm run test:factory-capability-planning
npm run docs:sync:check
npm run docs:check
for name in agent-team-creator agent-team-manage agent-team-handoff agent-team-models kbd-process-orchestrator; do npm run validate:strict -- skills/process/"$name" || exit; done
npm run validate:plugins
npm run validate:codex
npm run validate:harness-adapters
npm run check:release-version
(cd evals/staged-agent-team-lifecycle/v1 && shasum -a 256 -c SHA256SUMS)
openspec validate staged-agent-team-lifecycle --type change --strict --no-interactive
node scripts/verify-protected-tests.mjs --base b82bc2861d13ebd5dc6337d26774168b54a87c52 --candidate HEAD
git diff --check origin/main...HEAD
gitleaks protect --staged --redact --config .gitleaks.toml
gitleaks git --log-opts=origin/main..HEAD --redact --config .gitleaks.toml
```

The state integration suite passed six cases. The capability planner suite passed 21 requirements and 44 scenarios. Generated packages contain 218 skills. The strict skill validator emitted authoring suggestions and exited zero. Protected-test comparison reported zero changes. Secret scanning reported zero leaks.

## Release and installation

The pack version is 1.25.0, the process plugin is 1.16.0 and the native CLI remains 1.19.0. The scoped hosted macOS exec pins use the prior verified build input fingerprint `589a55186ceb4afac4eeb2cf5bc041d77bf6996a907d458e8543c26d851195a3`. The normal binary release process publishes the versioned artifacts. The global Full install requires both merged releases, exact artifacts and Loci's confirmation. Final Mini runtime parity is owned by Mini #116.
