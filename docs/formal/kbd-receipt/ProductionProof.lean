import ReceiptKernel
import KbdReceipt

/-! Proof of the two Rust definitions extracted directly from receipt_kernel.rs.
    Native journal replay, signer policy, and source freshness have separate
    assumptions and remain part of shipped-CLI behavioral verification. -/
namespace ReceiptProductionProof

theorem scope_gate (samePhase sameItem latestAttempt : Bool) :
    ReceiptKernel.receipt_names_current_item samePhase sameItem latestAttempt =
      .ok (samePhase && sameItem && latestAttempt) := by
  cases samePhase <;> cases sameItem <;> cases latestAttempt <;> rfl

theorem close_gate (phaseOpen itemsResolved otherGates : Bool) :
    ReceiptKernel.evidence_allows_close phaseOpen itemsResolved otherGates =
      .ok (phaseOpen && itemsResolved && otherGates) := by
  cases phaseOpen <;> cases itemsResolved <;> cases otherGates <;> rfl

theorem no_close_with_open_item (s : KbdReceipt.FrozenState) (i : KbdReceipt.Item)
    (pending : i ∈ s.pending) (phaseOpen otherGates : Bool) :
    ReceiptKernel.evidence_allows_close phaseOpen s.pending.isEmpty otherGates = .ok false := by
  have empty : s.pending.isEmpty = false := by
    cases hs : s.pending with
    | nil => simp [hs] at pending
    | cons _ _ => rfl
  simp [close_gate, empty]

#print axioms scope_gate
#print axioms close_gate
#print axioms no_close_with_open_item

end ReceiptProductionProof
