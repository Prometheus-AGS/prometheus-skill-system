# LiveAgents Phase 1: LiveKit Worker Dispatch in Rust

Architecture decision and behavioral verification plan | December 2026

## Origin story

A KnowMeet host should be able to invite a named assistant and trust that exactly one authorized agent joins. The first milestone is native dispatch, not a full rewrite of the upstream framework. The phase changes the worker-launch architecture described in the prior KnowMeet paper. The four user journeys below define what the operator can rely on after verification.


## December 2026 decision: native Rust worker dispatch

This is a design revision, not a release or a claim of full framework parity. The earlier broker-launched worker path is historical. KnowMeet authenticates the operator, binds the room, agent purpose and consent policy, and requests **explicit dispatch** through the LiveKit API. LiveKit assigns a job to a named Rust worker. The worker owns the protocol lifecycle; UAR owns authorizing and executing the agent run; LAMPAS owns inference reservations and routing. The reference Python worker is test-only and is not a shipping dependency. Token dispatch is a separate route, applied on room creation; do not treat it as equivalent for existing rooms. [LiveKit dispatch](https://docs.livekit.io/agents/server/agent-dispatch/) · [Worker protocol](https://github.com/livekit/protocol/blob/main/protobufs/livekit_agent.proto)

**Protocol boundary.** Pin the server tag/digest, Python Agents SDK reference, Rust dependency lock and protocol revision. Capture registration, offer/disposition, assignment, room join, status/load, keepalive, shutdown/drain, and control-channel reconnect on isolated self-hosted LiveKit. Compare decoded messages and causal transitions. Map ephemeral identifiers consistently and normalize harmless timing variation, but preserve ordering dependencies, room/job correlation, load threshold meanings, outcomes and any authorization-sensitive fields. Reference capture precedes the port. Job migration, simulated jobs, prewarmed process pools and LiveKit Cloud worker registration remain out of scope.

**Admission and reconciliation.** Persist a unique intent keyed by tenant, room/session epoch and intended agent role before requesting dispatch. Serialize claims; after a lost acknowledgment reconcile keyed dispatch intent against authoritative observations before retrying. A list followed by create alone is not idempotency. Never treat unknown as absent. Observe one admitted participant/run/reservation per intended role; carry identifiers across the broker, worker, UAR and LAMPAS receipts. A worker decline may allow reassignment. Only confirmed exhaustion of eligible capacity or an explicitly bounded admission deadline becomes the user-facing busy outcome. Test reservation release on termination and abandoned assignment. Keep job signaling, media connection and process failure distinct.

| User outcome | Evidence needed before Phase 1 exit |
| --- | --- |
| One agent for one authorized role | Concurrent and retried request, including lost acknowledgment; prove one participant, one UAR run and one reservation, not merely one successful HTTP response. |
| Honest busy state | Exercise unavailable capacity, check visible bounded message, no leaked reservation, and distinguish successful reassignment from pool exhaustion. |
| Clean end | Last human leaves or operator ends the session; verify media track teardown, terminal run and reusable capacity. Check drain/termination without introducing new work during shutdown. |
| Control-channel reconnect | Interrupt only the worker signaling connection mid-session. Verify the original room/agent continuity through a meaningful next turn, re-registration, same run/reservation and no duplicate effect. A successful registration alone is not continuity. Full process crash and media outage are separate claims. |

Use separate disposable rooms, fixtures and scripted model events; do not duplicate media participants, external tool calls or spending in customer rooms. Retain passing scenarios and rerun only the failed journey unless its evidence is invalidated by a relevant change. Publish verification as a separate report only after observing these behaviors on the exact candidate.

### Organize the work

Assign four capability lanes: registration/dispatch, admission/capacity, lifecycle/cleanup, and continuity/reconnect. Link repeated mismatch fingerprints to one suspected cause, prove it before merging tasks, and grant one implementation owner for shared state. Work the earliest material divergence and highest user impact first. Keep raw observations separate from the operator's prioritized queue.


See the factory Cucumber Rust cutover plan before replacing the incumbent acceptance runner.
