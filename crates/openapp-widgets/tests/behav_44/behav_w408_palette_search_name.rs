//! The palette's internal search editor has a task name, independent of
//! its placeholder, query, external layout parent and open generation.
// Shared real-controller lifecycle fixture; both public witnesses retain their identities.
#[path = "../support/palette_search_lifecycle.rs"]
mod palette_search_lifecycle;

use palette_search_lifecycle::check;

#[test]
fn unwrapped_palette_search_has_a_meaningful_name_across_reopen() {
    check(false);
}
#[test]
fn labeled_palette_search_keeps_its_own_task_name_across_reopen() {
    check(true);
}
