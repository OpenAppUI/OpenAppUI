//! Adversarial-conformance Card **C** — Filtering-popup highlight-index
//! safety (Combobox TOP-UP arm).
//!
//! # Why a top-up
//!
//! `command_palette_widget_behavior.rs` and the shipped combobox bug-#10
//! witnesses already pin the ArrowDown clamp + the `recompute_filtered`
//! re-clamp. This file extends past those to the specific adversarial axis
//! the census flags as only PARTIALLY covered: the OPTIONS `Signal`
//! shrinking BELOW a held highlight while the dropdown is open, and the
//! documented behavior of Enter across that shrink (`on_select` of a
//! rendered item, never a never-rendered / OOB row).
//!
//! # Oracle (documented, band-aid-immune)
//!
//! `combobox.rs::recompute_filtered` — "Clamp highlight into the new
//! range. Use the VISIBLE window (`len.min(max_results)`) … a held
//! highlight beyond the rendered set must be pulled back to the last
//! rendered row (bug #10)". `dispatch_enter` — "If a row is highlighted,
//! ALWAYS fire on_select for that row", guarded by `state.indices.get(hi)`
//! + `options.get(orig_idx)`.
//!
//! So after an options shrink + a frame (`recompute_filtered`):
//!   1. `highlighted_index` (a POOL index since card `w6-05b1`, F8) follows
//!      its candidate, or clears when the candidate left the visible set;
//!   2. Enter fires `on_select` only for the highlighted, rendered candidate;
//!   3. no OOB (the guarded `.get()` funnel).
//!
//! Observables: `cursor_signal().peek()` + the captured
//! `on_select` payload. `filtered_for_test()` runs the SAME
//! `recompute_filtered` the live `ComboboxBody::layout` runs each frame
//! (both subscribe `options`), so driving it models "a frame rendered".

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::Signal;
use openapp_widgets::combobox;

// ─────────────────────────────────────────────────────────────────────────
// CELL 1 — options shrink under the highlight, faithful pipeline.
// Card `w6-05b1` CONTRACT CHANGE (ruling F8, named in the card report): the
// highlight names its candidate by POOL index and FOLLOWS it — a surviving
// candidate keeps the highlight (Enter fires it), a vanished one clears it
// (Enter fires nothing).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn combobox_options_shrink_follows_or_clears_the_highlight_and_enter_selects_only_it() {
    common::on_main(|| {
        // (a) The highlighted candidate VANISHES: the highlight clears.
        let text: Signal<String> = Signal::new(String::new()); // empty -> identity filter
        let options: Signal<Vec<String>> = Signal::new((0..6).map(|n| format!("o{n}")).collect());
        let captured: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        // A real label: the default (`|_| String::new()`) makes the empty
        // query an exact match for the first option.
        let combo = combobox::<String>(text)
            .options(options.clone())
            .option_label(|s: &String| s.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |opt: &String| *cap.borrow_mut() = Some(opt.clone()));
        assert_eq!(combo.filtered_for_test().len(), 6);
        combo.set_highlighted_index_for_test(Some(5)); // o5's pool index
        options.set(vec!["o0".into(), "o1".into()]);
        assert_eq!(
            combo.filtered_for_test().len(),
            2,
            "options shrank to 2 rows"
        );
        assert_eq!(
            combo.cursor_signal().peek(),
            None,
            "ORACLE (F8): the highlighted candidate o5 left the visible set — the \
             highlight clears, never retargeted onto a row the user never highlighted"
        );
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            captured.borrow().as_deref(),
            None,
            "Enter with the highlight cleared fires no on_select (allow_freeform=false)"
        );

        // (b) A new pool revision retires even a surviving positional candidate.
        // Fresh navigation in the revised pool is required before Enter.
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new((0..6).map(|n| format!("o{n}")).collect());
        let captured: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        let combo = combobox::<String>(text)
            .options(options.clone())
            .option_label(|s: &String| s.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |opt: &String| *cap.borrow_mut() = Some(opt.clone()));
        assert_eq!(combo.filtered_for_test().len(), 6);
        combo.set_highlighted_index_for_test(Some(1)); // o1's pool index
        options.set(vec!["o0".into(), "o1".into()]);
        assert_eq!(
            combo.filtered_for_test().len(),
            2,
            "options shrank to 2 rows"
        );
        assert_eq!(
            combo.cursor_signal().peek(),
            None,
            "a new pool revision retires the old positional highlight even if its label survives"
        );
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            captured.borrow().as_deref(),
            None,
            "a retired cursor cannot select from the revised pool"
        );
        // A fresh navigation choice in the revised rendered pool may select o1.
        combo.set_highlighted_index_for_test(Some(1));
        assert_eq!(combo.cursor_signal().peek(), Some(1));
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            captured.borrow().as_deref(),
            Some("o1"),
            "Enter fires on_select for the highlighted, rendered candidate (o1)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL 2 — options shrink to EMPTY under a highlight, faithful pipeline.
// Oracle: recompute clamps the highlight to None; Enter is a guarded no-op
// (no highlighted row, empty exact-match), no OOB, no on_select fire.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn combobox_options_shrink_to_empty_clears_highlight_no_fire() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new((0..6).map(|n| format!("o{n}")).collect());
        let captured: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        // allow_freeform=false so the empty-set Enter is a clean no-op (never
        // an on_submit-of-empty-text surprise) — isolates the on_select oracle.
        let combo = combobox::<String>(text)
            .options(options.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |opt: &String| *cap.borrow_mut() = Some(opt.clone()));

        combo.filtered_for_test();
        combo.set_highlighted_index_for_test(Some(5));

        // ── ADVERSITY: shrink to EMPTY. ──
        options.set(Vec::new());
        assert_eq!(combo.filtered_for_test().len(), 0, "options emptied");
        assert_eq!(
            combo.cursor_signal().peek(),
            None,
            "ORACLE: emptying the options clears the highlight to None \
             (recompute_filtered: `if visible == 0 {{ set(None) }}`)"
        );

        combo.__dispatch_enter_for_test();
        assert!(
            captured.borrow().is_none(),
            "Enter on an emptied dropdown fires NOTHING (no highlighted row, \
             no exact match, allow_freeform=false): guarded no-op, no OOB."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL 3 — adversarial NO-FRAME arm: options shrink then Enter with no
// intervening recompute (no clamp). Oracle: the dispatch path rebuilds its
// filter indices to the CURRENT options length on every fire, and guards
// `state.indices.get(hi)` — so a stale-high highlight fires NO on_select
// for a phantom row and never OOBs, even before the clamp runs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn combobox_options_shrink_no_frame_enter_is_guarded() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new((0..6).map(|n| format!("o{n}")).collect());
        let captured: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        let combo = combobox::<String>(text)
            .options(options.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |opt: &String| *cap.borrow_mut() = Some(opt.clone()));

        combo.filtered_for_test();
        combo.set_highlighted_index_for_test(Some(5));

        // ── ADVERSITY: shrink, then fire Enter with NO recompute between. ──
        options.set(vec!["o0".into(), "o1".into()]);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            combo.__dispatch_enter_for_test();
        }));
        assert!(
            r.is_ok(),
            "no-frame Enter after a shrink must NOT panic — the dispatch path's \
             fresh filter indices are current-length and every index is \
             `.get()`-guarded (`state.indices.get(hi)`, `options.get(orig)`)."
        );
        assert!(
            captured.borrow().is_none(),
            "a stale-high highlight (5) fires NO on_select for a phantom row: \
             `state.indices.get(5)` on the current 2-row index set is None. \
             (Live, a frame clamps the highlight first — see CELL 1.)"
        );
    });
}
