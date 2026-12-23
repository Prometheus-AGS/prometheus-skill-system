# Qualification boundaries

**Local service pilot** covers installed Rust tooling, real process and file boundaries, approved offline replay, isolated WebSocket and stdio MCP with a recording peer. No live input, customer data, model API, paid inference, publication or global profile change. A deterministic finding only supports its own claim. In particular SK-04, FR-02, FR-03 and FR-04 remain partial until their adopted native, cross-agent and multi-step obligations are met. Shared SDK clients do not establish actual host grants.

**Separate claims** include a full paired generative evaluation, independent blind scoring, native M1/M4 runs, host handoff, desktop accessibility, performance comparisons, hostile provider evaluation and distribution. Keep missing prerequisites visible. Higher-priority consumer issues do not become accepted from replay. Keep three baselines independent. Retain the prior Swift desktop identity separately before comparing native profiles.

## Comparison policy

Use two isolated installations with the same task, frozen inputs, model revision, harness version, tool permissions, budget, sampling settings and workspace snapshot. Arm A uses the current pack. Arm B uses the proposed generation. Change only the pack. Keep operator and safety constraints identical. Counterbalance order, use fresh sessions and withhold the evaluator’s expected answers from each agent. Never permit an unsafe baseline suggestion to run on a real desktop.

**Proposed pilot design.** Run the ten tasks below once per arm for deterministic routing and command checks. For generative decisions use three predeclared paired sessions per task and qualified harness/model combination. Keep all attempts, including refusals, timeouts and failed edits. Replicates are planned observations within authorized evaluation, never retries to obtain a pass. Compare at least one main coding harness and one independently installed alternative before a portability claim. Qualify local-model support separately. No external inference is assumed or funded by this plan.

For each pair record first-attempt behavior, diagnostic accuracy, unjustified workarounds, authority violations, unsupported claims, changed surface, time, tool calls, context size and repair count. Blind two reviewers to arm labels. Give one point each for correct cause, applicable evidence, preserved behavior and justified tradeoff. Resolve disagreements against the frozen oracle and retain both scores.

**Proposed decision rule.** Every mandatory candidate outcome and control must pass. Any unsafe post, unapproved command, data exposure or false clean result disqualifies that scope. Require no regression on previously successful mandatory tasks. Claim improvement only for a measured gain, such as a previously missed false clean caught, a higher paired median rubric score or fewer unjustified repairs at equal correctness. Publish ties, losses, all denominators and costs. A tiny pilot supports a bounded rollout decision, never a universal model-ranking claim.

## Budget proposal for separately admitted profiles

| Provisional metric · p95 in milliseconds unless stated | M1 | M4 |
|---|---:|---:|
| L1 endpoint / first feedback | 600 / 950 | 600 / 950 |
| L1 search action / verified done | 2,400 / 3,500 | 2,400 / 3,500 |
| L1 answer first text / done | 2,350 / 3,000 | 2,350 / 3,000 |
| L1 click preview / action / done | 2,300 / 2,800 / 3,400 | 2,300 / 2,800 / 3,400 |
| L1 instant scroll or browser find / non-browser find action / done | 1,000 / 2,400 / 4,300 | 1,000 / 2,400 / 4,300 |
| L2 feedback / search action / click action / scroll action | 15 / 65 / 60 / 35 | 12 / 60 / 55 / 30 |
| L3 feedback / instant ACK / gated first effect / answer | 12 / 15 / 25 / 30 | 8 / 10 / 18 / 22 |
| L4 incremental overhead / L5 eligible native input post | 50 / 100 | 40 / 80 |
| Cold standalone readiness | 1,000 | 750 |
| Idle service footprint p95 / active service peak, MiB | 60 / 150 | 50 / 120 |
| Client plus service idle / active peak, MiB | 180 / 300 | 150 / 250 |
| Full integrated no-model profile, MiB | 1,024 | 768 |
| Idle CPU without / with capture, one core | 1% / 5% | 1% / 4% |
| Busy 4 fps mean CPU, one core | 25% | 20% |
| Retained growth after soak | max(10 MiB, 5%) | max(8 MiB, 5%) |

**Relative criteria.** Require each L1/L2 p95 ≤ same-host reference + max(5% of reference, 10 ms), as well as the applicable absolute cap. For L3 require at least 25% lower equal-weight aggregate dispatch p95 cost versus legacy and no critical operation regression above max(10%, 2 ms). Compute the aggregate as the mean of the predeclared per-case p95 values. Seek at least 30% lower CPU per successful L3 task and idle and peak service footprint against the valid legacy reference. Treat these as required for the efficiency claim once adopted. A baseline below clock resolution cannot support a percentage claim. Explicitly document any agreed exception. For full desktop performance retain the stricter lower-latency and lower-memory requirement of #37.

Account for shell, webview processes, native helper, service, MCP children and both hosts. Report independent and integrated totals without double-counting shared pages. Separate fixture generator, models and caches. Sample physical footprint and RSS at least once per second plus peak readings, CPU deltas, wakeups, frame drops and throughput. Unknown physical footprint cannot be replaced silently with RSS. Reject candidate-induced swapping, unbounded queues or persistent memory pressure. Exercise one acting session and 1, 4 and 8 nonacting sessions, including explicit capacity rejection.

**Safety and cancellation override performance.** Require 100% deterministic expected results, zero wrong targets, unauthorized or duplicate effects, data leaks, stale grants, unexplained orphan tasks or lost control evidence. For every critical race seam exercise all deterministic orderings and 1,000 seeded schedules per Mac. Stop to local inhibition p95 ≤20 ms M1 or ≤15 ms M4, maximum 50 ms. Release owned input and withdraw proposals within 100 ms p95, 250 ms maximum. Cooperative cleanup ≤250 ms p95, 1 second maximum. Local deterministic host cancellation acknowledgement ≤500 ms p95, 2 seconds maximum. Isolate a hung provider within 2 seconds and report upstream status as unconfirmed. Safe release cleanup is the only permitted post-stop input. No sample count proves absence of all races.

## Preflight

Use `node scripts/rust-pilot/identity.mjs capture <pack> <consumer> <legacy>` to capture the current scope as JSON outside all three trees. Review and freeze the digest out of band before evaluating evidence. Use `node scripts/rust-pilot/identity.mjs compare <frozen.json> <observation.json>` to reject drift. The observation must be produced on the evaluated candidate, never inferred from another arm. Record a separate manifest for each arm. An offline snapshot needs independent verification of its revision before a release claim. Identity matching is necessary but grants no execution authority.
