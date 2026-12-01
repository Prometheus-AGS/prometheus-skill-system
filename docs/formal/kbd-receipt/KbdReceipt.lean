import Lean

/-! Proposed pure KBD pending-set transition, not the existing Rust reducer.
    The caller authenticates receipts and checks freshness, artifacts and
    scenario requirements. A scope identifies one frozen acceptance contract,
    not the journal's serial revision, which can advance after each decision.
-/
namespace KbdReceipt

abbrev Item := String

structure Scope where
  project : String
  run : String
  phase : String
  contract : String
  planRevision : Nat
  deriving DecidableEq

structure FrozenState where
  scope : Scope
  pending : List Item

structure Decision where
  scope : Scope
  item : Item
  downstreamVerifiedPass : Bool

def validFor (s : FrozenState) (d : Decision) : Prop :=
  d.scope = s.scope ∧ d.downstreamVerifiedPass = true

instance (s : FrozenState) (d : Decision) : Decidable (validFor s d) :=
  inferInstanceAs (Decidable (d.scope = s.scope ∧ d.downstreamVerifiedPass = true))

def remove (item : Item) (pending : List Item) : List Item :=
  pending.filter (fun i => decide (i ≠ item))

/-- Accepting a receipt does not evaluate phase-wide readiness. -/
def accept (s : FrozenState) (d : Decision) : FrozenState :=
  if validFor s d then { s with pending := remove d.item s.pending } else s

/-- Called independently at the closure boundary. The other gates include
    operator authorization, live evidence freshness, and journal consistency. -/
def canClose (s : FrozenState) (otherGates : Bool) : Bool :=
  otherGates && s.pending.isEmpty

theorem reject_mismatched_scope (s : FrozenState) (d : Decision)
    (h : d.scope ≠ s.scope) : accept s d = s := by
  simp [accept, validFor, h]

theorem reject_unverified (s : FrozenState) (d : Decision)
    (h : d.downstreamVerifiedPass = false) : accept s d = s := by
  simp [accept, validFor, h]

theorem scope_unchanged (s : FrozenState) (d : Decision) :
    (accept s d).scope = s.scope := by
  unfold accept
  split <;> rfl

theorem pending_after_verified (s : FrozenState) (d : Decision)
    (ok : validFor s d) (i : Item) :
    i ∈ (accept s d).pending ↔ i ∈ s.pending ∧ i ≠ d.item := by
  simp [accept, ok, remove, List.mem_filter]

theorem addressed_item_resolved (s : FrozenState) (d : Decision)
    (ok : validFor s d) : d.item ∉ (accept s d).pending := by
  simp [pending_after_verified s d ok]

theorem unrelated_item_unchanged (s : FrozenState) (d : Decision) (i : Item)
    (other : i ≠ d.item) : i ∈ (accept s d).pending ↔ i ∈ s.pending := by
  by_cases ok : validFor s d
  · simp [pending_after_verified s d ok, other]
  · simp [accept, ok]

theorem no_new_pending (s : FrozenState) (d : Decision) (i : Item) :
    i ∈ (accept s d).pending → i ∈ s.pending := by
  by_cases ok : validFor s d
  · intro h
    exact ((pending_after_verified s d ok i).mp h).1
  · simp [accept, ok]

theorem remove_absent (item : Item) (pending : List Item)
    (h : item ∉ pending) : remove item pending = pending := by
  induction pending with
  | nil => rfl
  | cons a as ih =>
    have ha : a ≠ item := by
      intro eq
      apply h
      simp [eq]
    have hs : item ∉ as := by
      intro hm
      exact h (List.mem_cons_of_mem a hm)
    have tailEq := ih hs
    unfold remove at tailEq ⊢
    rw [List.filter_cons, ite_eq_left (decide_eq_true ha), tailEq]

theorem accept_absent_noop (s : FrozenState) (d : Decision)
    (h : d.item ∉ s.pending) : accept s d = s := by
  cases s with
  | mk scope pending =>
    unfold accept
    split
    · rw [remove_absent d.item pending h]
    · rfl

theorem replay_noop (s : FrozenState) (d : Decision) :
    accept (accept s d) d = accept s d := by
  by_cases ok : validFor s d
  · exact accept_absent_noop _ _ (addressed_item_resolved s d ok)
  · simp [accept, ok]

theorem remove_progress (item : Item) (pending : List Item)
    (h : item ∈ pending) : (remove item pending).length < pending.length := by
  induction pending with
  | nil => simp at h
  | cons a as ih =>
    by_cases heq : a = item
    · have bound := List.length_filter_le (p := fun i => decide (i ≠ item)) as
      unfold remove
      rw [List.filter_cons, ite_eq_right (fun ht => (of_decide_eq_true ht) heq)]
      exact Nat.lt_succ_of_le bound
    · have hn : item ≠ a := Ne.symm heq
      have ht : item ∈ as := by simpa [List.mem_cons, hn] using h
      have step := ih ht
      unfold remove at step ⊢
      rw [List.filter_cons, ite_eq_left (decide_eq_true heq)]
      exact Nat.succ_lt_succ step

theorem one_step_progress (s : FrozenState) (d : Decision)
    (ok : validFor s d) (h : d.item ∈ s.pending) :
    (accept s d).pending.length < s.pending.length := by
  simpa [accept, ok] using remove_progress d.item s.pending h

theorem close_iff (s : FrozenState) (gates : Bool) :
    canClose s gates = true ↔ gates = true ∧ s.pending = [] := by
  cases s with
  | mk scope pending =>
    cases gates <;> cases pending <;> simp [canClose]

theorem no_premature_close (s : FrozenState) (gates : Bool) (i : Item)
    (h : i ∈ s.pending) : canClose s gates = false := by
  cases hc : canClose s gates
  · rfl
  · have empty := ((close_iff s gates).mp hc).2
    simp [empty] at h

def applyAll (s : FrozenState) (ds : List Decision) : FrozenState :=
  ds.foldl accept s

theorem pending_through_batch (s : FrozenState) (ds : List Decision) (i : Item) :
    i ∈ (applyAll s ds).pending → i ∈ s.pending := by
  induction ds generalizing s with
  | nil => exact id
  | cons d ds ih =>
    intro h
    exact no_new_pending s d i (ih (accept s d) h)

theorem batch_clears_item (s : FrozenState) (ds : List Decision)
    (d : Decision) (h : d ∈ ds) (ok : validFor s d) :
    d.item ∉ (applyAll s ds).pending := by
  induction ds generalizing s with
  | nil => simp at h
  | cons head tail ih =>
    rcases List.mem_cons.mp h with eq | ht
    · subst head
      intro hm
      exact addressed_item_resolved s d ok (pending_through_batch (accept s d) tail d.item hm)
    · have stable : validFor (accept s head) d := by
        simpa [validFor, scope_unchanged] using ok
      exact ih (accept s head) ht stable

theorem complete_batch_can_close (s : FrozenState) (ds : List Decision)
    (coverage : ∀ i ∈ s.pending, ∃ d ∈ ds, validFor s d ∧ d.item = i) :
    canClose (applyAll s ds) true = true := by
  apply (close_iff _ _).mpr
  refine ⟨rfl, ?_⟩
  cases he : (applyAll s ds).pending with
  | nil => rfl
  | cons i rest =>
    exfalso
    have hf : i ∈ (applyAll s ds).pending := by simp [he]
    obtain ⟨d, hd, ok, eq⟩ := coverage i (pending_through_batch s ds i hf)
    exact batch_clears_item s ds d hd ok (eq ▸ hf)

-- Worked example: fixing A doesn't require B to have passed.
def exampleScope : Scope := ⟨"project", "run", "phase", "contract", 7⟩
def exampleState : FrozenState := ⟨exampleScope, ["A", "B"]⟩
def receiptA : Decision := ⟨exampleScope, "A", true⟩
def receiptB : Decision := ⟨exampleScope, "B", true⟩

example : (accept exampleState receiptA).pending = ["B"] := by decide
example : canClose (accept exampleState receiptA) true = false := by decide
example : canClose (applyAll exampleState [receiptA, receiptA, receiptB]) true = true := by decide
example : canClose (applyAll exampleState [receiptA, receiptB]) false = false := by decide

#print axioms reject_mismatched_scope
#print axioms unrelated_item_unchanged
#print axioms replay_noop
#print axioms one_step_progress
#print axioms no_premature_close
#print axioms complete_batch_can_close
end KbdReceipt
