## 1. Implementation

- [x] 1.1 Deliver `rust-behavioral-porting`, a fixture manifest, behavior inventory, comparison rules and auditable divergence report for PRS-P01.
- [x] 1.2 Document supported scope, failure handling and rollback.

## 2. VLBV acceptance

- [ ] 2.1 **SK-06** Given a known legacy failure and a valid command, when comparing final outcomes, then preserve valid behavior and flag the defect. A terminal success flag without the intended fixture change must fail.
- [ ] 2.2 **FR-01** Given pinned parser and gate fixtures, when the production path handles complete, split, malformed and Unicode input, then match canonical arguments, order and refusal reasons. Report corpus counts and pending exceptions. Detect a deliberately weakened verdict.
- [ ] 2.3 **FR-02** Given scripted streams, when duplicates, interruptions or target changes arrive, then compare ordered effects, clarification, terminal state and independent fixture state. Verify planner-free scrolling and target-restricted shortcuts where supported. Reject a duplicate effect or false success. Mark unexercised voice and planner paths explicitly.
- [ ] 2.4 Retain evidence and independent review before closure.
