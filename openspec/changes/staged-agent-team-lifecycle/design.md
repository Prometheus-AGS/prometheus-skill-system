# Design

## Context

Full #295 already projects capability slices and admits route budgets. The creator's TypeScript runtime compiles to standalone Node payloads. Team state uses a file lock, a global compare-and-swap revision and atomic rename. Tasks have their own owner and revision. Handoff acceptance already recognizes an original retry. Ordinary reassignment currently changes an owner directly and resets running work to pending.

## Decisions

1. Extend the state writer. Version the portable decision format separately from the existing team manifest. Preserve old manifests, roles referenced by history, task evidence and events. Carry a roster revision through the existing Plan and handoff references. A separate controller would duplicate the writer.
2. Treat intent identity and task generation as separate checks. Persist the canonical request digest and original result with the mutation. Read the replay receipt before checking the old expected revision. Refuse changed bytes under an old intent ID. Quiescence requires observation of the affected worker stopping or revocation of its write capability. If a host cannot demonstrate either, leave the transfer pending. An acknowledged cancellation request alone cannot release ownership.
3. Read outstanding effects from the durable assignment ledger. Reconcile each against its authoritative observer by stable effect ID before granting the successor rights. A missing or ambiguous observation preserves the old owner and instructs the operator to read back. Never repeat a write to discover whether it happened. Compare scope as path segments and resource identities within the same workspace, including ancestor/descendant conflicts. Scope-independent readers retain their work.
4. Project the assignment profile into existing model discovery and route admission. Enrich with sourced registry facts, prefer observed deployment ceilings, filter by authority and policy first, and retain task-specific evidence and confidence. Registry/listing success cannot confer entitlement. Recompute on brief, route, skill, harness or budget changes.
5. Resolve skills by reviewed identity and immutable upstream bytes. Keep staging outside harness search paths, reject unsafe file types and dependencies, validate referenced content, and require a paired benefit receipt. Use an exclusive per-project installation transaction, fresh native harness readback and digest-bound rollback. A role binding in a manifest describes intent. Document any host that exposes project skills to all roles. Global paths supply no project installation evidence.
6. Use a sandbox project, an inert first-party fixture artifact, loopback upstream and isolated harness configuration for the two first proofs. Refuse live inference, external project writes and real third-party execution in qualification. Share fixture inputs, decision vocabulary and expectations as plain versioned data for Mini.

## Migration and release

Keep the existing single-builder path available. Reconcile only touched assignments. Publish a comparison with unknown measurements explicitly marked. Use the repository's established minor packaging, local qualification and review process. Handle global installation separately after both releases and artifact identities are confirmed by Loci.
