//! **P3.7.10 — FindBar × Reactivity Matrix-1 closure (T2).**
//!
//! Audit Matrix-1 cell `FindBar × Reactivity` was `✗` pre-Phase-3.7.
//! The P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 6) lifts it to `✓` via this witness.
//!
//! The FindBar's "reactivity" surface in v0.1 is not a `Signal<T>`
//! field on the bar itself — the bar's query lives in a
//! `RefCell<String>` updated via the `FindBarOverlay::set_search_query`
//! trait method called by the dispatcher's TextInput intercept arm at
//! `Runtime::dispatch_event` (per P3.5.9 BINDING). The reactivity
//! property this test pins is the load-bearing chain:
//!
//!   set_search_query(q) → query.borrow() == q
//!                       → match_counter_label() reflects the new query
//!                       → accessibility().value reflects the new query
//!
//! All three observables are downstream of the single `RefCell` write
//! — pinning the chain makes a regression that decouples them flip RED.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `set_search_query`'s `*self.query.borrow_mut() = query.to_string();`
//! → all three observables stale → both assertions flip RED.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_widget::{FindBarOverlay, Widget};
use openapp_widgets::{find_bar, Accessible, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// p5i18n-15: `FindBar::match_counter_label()` resolves "No matches" through
/// `tr!`; install an en-US `FluentTranslator` over this crate's `i18n/` catalog
/// so the counter resolves to its English source string.
fn install_en_us_widgets_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=FindBarOverlay::set_search_query updates the RefCell<String> backing the FindBar's query field; observable downstream via match_counter_label() + accessibility().value
#[test]
fn find_bar_query_write_propagates_to_counter_label() {
    // `find_bar().build()` touches the FindBar's Signals; run on the
    // singleton worker thread so the process-global signal runtime's
    // thread-affinity (ARCH §4.3) is satisfied across sibling tests.
    on_main(|| {
        install_en_us_widgets_translator();
        let mut bar: FindBar = find_bar().query("").build();
        // Pre-write: empty query → empty counter label (per
        // FindBarOverlay::match_counter_label rustdoc).
        assert!(
            bar.match_counter_label().is_empty(),
            "P3.7.10 — pre-write match_counter_label must be empty for an \
             empty query. Got {:?}",
            bar.match_counter_label(),
        );

        // Write a non-empty query — drives the recompute (no target ⇒ 0
        // matches; counter label flips from "" to the compact "0/0" counter
        // per the empty-result branch of match_counter_label).
        bar.set_search_query_for_test("nonexistent");
        // phase6.7 (11c5d9a61): the wide "No matches" string was replaced by
        // the compact "0/0" counter (routed through the same
        // `find-bar-match-counter` Fluent key). Derive the expected label
        // through that key (resolves to "\u{2068}0\u{2069}/\u{2068}0\u{2069}"
        // under en-US) so the "write propagates" chain still pins a REAL,
        // non-empty label distinct from the empty-query precondition.
        let expected_zero =
            openapp_i18n::tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned();
        assert_eq!(
            bar.match_counter_label(),
            expected_zero,
            "P3.7.10 — set_search_query write must propagate to \
             match_counter_label. Without a target, recompute_matches \
             produces zero matches and the label flips to the compact \
             '0/0' counter. Got {:?}.",
            bar.match_counter_label(),
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=FindBarOverlay::set_search_query write surfaces through Widget::accessibility().value — the same RefCell drives both observables
#[test]
fn find_bar_query_write_propagates_to_accessibility_value() {
    // Same thread-affinity requirement as the sibling above.
    on_main(|| {
        let mut bar: FindBar = find_bar()
            .query("initial")
            .build()
            .accessibility_role(AxRole::Generic);

        // Initial value.
        let initial = <FindBar as Widget>::accessibility(&bar).expect("opted-in → Some(node)");
        assert_eq!(
            initial.value.as_deref(),
            Some("initial"),
            "P3.7.10 — pre-write FindBar AT value must match the \
             builder-supplied query. Got {:?}.",
            initial.value,
        );

        // Write through the FindBarOverlay trait — the canonical
        // reactivity path per P3.5.9.
        bar.set_search_query_for_test("changed");

        let after = <FindBar as Widget>::accessibility(&bar).expect("opted-in → Some(node)");
        assert_eq!(
            after.value.as_deref(),
            Some("changed"),
            "P3.7.10 — set_search_query write must surface through the \
             accessibility-node value field on the next access. Both \
             observables (counter label + AT value) read the same \
             RefCell<String> — decoupling them would flip this RED. Got \
             {:?}.",
            after.value,
        );
    });
}
