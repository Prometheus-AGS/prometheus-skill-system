## 1. Implementation

- [x] 1.1 Ship `rust-context-builder` and `rust-diagnostic-reasoning` under `skills/rust/` with shared, versioned context and decision schemas.
- [x] 1.2 Document supported scope, failure handling and rollback.

## 2. VLBV acceptance

- [ ] 2.1 **SK-02** Given a multi-crate workspace, when a target, feature or signature changes, then refresh affected evidence and cite current symbols and omissions. Reject traversal, external symlinks, stale records and a premature compiler probe without uploading source.
- [ ] 2.2 **SK-03** Given a recorded borrow or non-Send diagnostic and a new task owner, when proposing a repair, then identify the conflict, compare viable alternatives and preserve public behavior. Reject a blanket lock or clone that still admits a stale callback.
- [ ] 2.3 **SK-04** Given an outstanding acknowledgement, when explaining cancellation, then distinguish approval, dispatch, acknowledgement and observed effect. Reject an explanation that treats a stopped task as proof of zero posts. Record the worked decision and revalidation triggers.
- [ ] 2.4 Retain evidence and independent review before closure.
