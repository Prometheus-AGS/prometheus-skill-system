//! Pure admission and closure predicates. See docs/formal/kbd-receipt.
//! Keep this source standalone so extraction uses the exact production file.

pub(crate) fn receipt_names_current_item(
    phase_matches: bool,
    item_matches: bool,
    latest_attempt_matches: bool,
) -> bool {
    phase_matches && item_matches && latest_attempt_matches
}

pub(crate) fn evidence_allows_close(
    phase_open: bool,
    all_required_items_resolved: bool,
    other_hard_gates_satisfied: bool,
) -> bool {
    phase_open && all_required_items_resolved && other_hard_gates_satisfied
}
