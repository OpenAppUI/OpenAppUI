//! **hunt712 C1 — Combobox / Dropdown / Breadcrumb popups must DISMISS on an
//! inside selection.**
//!
//! ## The bug family this pins
//!
//! All three widgets' popup builders (`Combobox::build_dropdown_popup`,
//! `Dropdown::build_dropdown_popup`, `Breadcrumb::build_ellipsis_popup`) omit
//! the `.dismiss_when_open(open_flag)` binding that the reference-correct
//! siblings carry (`date_picker.rs:277`, `color_picker.rs:992`,
//! `menu_button.rs:333`). The runtime's ONLY flag->teardown route is
//! `Runtime::reconcile_self_managed_popups` (`runtime.rs:3283`), which filters
//! on `e.dismiss_when_open.is_some_and(|open| !open.peek())` — an entry with NO
//! binding is never reconciled. So selecting a row flips `is_open.set(false)`
//! (the widget-side write DOES happen) but the popup stays MOUNTED and keeps
//! painting.
//!
//! Breadcrumb has a SECOND defect: `EllipsisSegmentList::handle` fires
//! `on_click` and returns `Handled` but never flips `popup_visible` false
//! (the module doc at `breadcrumb.rs:24` promises "clicking any popup item
//! dispatches `on_click(...)` and dismisses the popup") — so even WITH the
//! `dismiss_when_open` binding the flag would still read `true`.
//!
//! ## Why this witness is band-aid-immune
//!
//! Every arm drives the REAL runtime harness (`HeadlessHarness<WidgetApp>` —
//! real `EventCtx::mount_popup` queue, real popup-stack dispatch, real
//! per-frame reconcile) and asserts the user-observable popup lifecycle via
//! the popup-introspection API (`open_popup_count`, landed 331ba1a8d):
//!
//!  1. open (count 0 -> 1) — non-vacuity: the popup REALLY mounts;
//!  2. INSIDE selection (row click / elided-segment click) — the selection
//!     takes effect through the bound signal + user callback;
//!  3. count -> 0 — the popup is torn down (the RED assertion pre-fix);
//!  4. reopen mounts exactly ONE popup (a stale mounted popup would make
//!     this 2 — the leak-shape edge arm).
//!
//! A control arm (`control_outside_click_dismiss_still_works`) proves the
//! harness + mount path are sound at pre-fix HEAD (outside-click dismissal is
//! runtime-driven and does not depend on the missing binding), so the RED is
//! for the right reason.
//!
//! NOTE: deliberately NOT the mock-ctx combobox fixture whose `mount_popup`
//! is a no-op — that fixture cannot observe the mounted-popup leak at all.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --test behav_hunt712_popup_dismiss_family
//! ```

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, combobox, dropdown, Breadcrumb};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 400.0,
};

/// Combobox `INPUT_HEIGHT` / Dropdown `TRIGGER_HEIGHT` (both 28.0) — the
/// closed control occupies `y ∈ [0, 28)`; its `PopupAnchor::below()` popup's
/// top edge sits at 28.
const CONTROL_H: f32 = 28.0;
/// Combobox/Dropdown popup row height (`ROW_HEIGHT`).
const ROW_H: f32 = 24.0;
/// Popup body top inset (rows start at `bounds.y + 4.0`).
const BODY_PAD: f32 = 4.0;

/// Breadcrumb `SEGMENT_HEIGHT`.
const SEG_H: f32 = 24.0;
/// Breadcrumb inter-chip advance: `SEGMENT_GAP + CHEVRON_WIDTH + SEGMENT_GAP`.
const SEP_ADVANCE: f32 = 4.0 + 8.0 + 4.0;
/// Breadcrumb `ELLIPSIS_WIDTH`.
const ELLIPSIS_W: f32 = 24.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked scope (the `behav_headless_popup_introspection`
/// idiom) so widget paint bodies reading the prefs signal have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Center of the closed control (input field / trigger) — first child of a
/// column at the window origin.
fn control_center() -> Point {
    Point::new(60.0, CONTROL_H / 2.0)
}

/// Center of dropdown/combobox popup row `row`: the `below()` popup's top edge
/// sits at the control bottom; rows start after the 4px body inset.
fn popup_row_center(row: usize) -> Point {
    Point::new(60.0, CONTROL_H + BODY_PAD + (row as f32 + 0.5) * ROW_H)
}

/// Replicates `breadcrumb.rs::chip_width` (pure estimate:
/// `len * SEGMENT_FONT_SIZE * 0.55 + 2 * SEGMENT_HORIZ_PAD`, floored at
/// `SEGMENT_HEIGHT`) so the ellipsis-chip hit point tracks the paint layout.
fn chip_w(label: &str) -> f32 {
    (label.chars().count() as f32 * 13.0 * 0.55 + 16.0).max(24.0)
}

// ─────────────────────────────────────────────────────────────────────────
// Combobox
// ─────────────────────────────────────────────────────────────────────────

fn combobox_harness(
    text: Signal<String>,
    options: Signal<Vec<String>>,
    picked: Rc<RefCell<Vec<String>>>,
) -> HeadlessHarness<WidgetApp> {
    let root = move || {
        let picked = picked.clone();
        WidgetApp::root(column().child({
            let combo = combobox::<String>(text)
                .options(options)
                .option_label(|s: &String| s.clone());
            combo
                .selected()
                .listen(move |s: &String| picked.borrow_mut().push(s.clone()));
            combo
        }))
    };
    let app = WidgetApp::new_once(root);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Warm up: register + lay out + paint so `input_bounds` is recorded for
    // the MouseDown hit-test.
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

/// MAIN (Combobox): a row click inside the open dropdown must select the row
/// AND tear the popup down (count 1 -> 0); a reopen then mounts exactly ONE.
#[test]
fn combobox_row_click_selects_and_dismisses_popup() {
    on_main(|| {
        // Card CB-combobox-embed-textfield: the combobox dropdown now embeds a
        // real search `TextField` that allocates its live `Caret` from the
        // text-model registry at `insert_dyn` when the dropdown mounts.
        openapp_text::caret::install_default_text_model_registry_factory();
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let text = Signal::new(String::new());
                let options = Signal::new(vec![
                    "Alpha".to_string(),
                    "Bravo".to_string(),
                    "Charlie".to_string(),
                ]);
                let picked: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
                let mut harness = combobox_harness(text.clone(), options, picked.clone());

                assert_eq!(harness.open_popup_count(), 0, "no popup before the click");

                // Open: MouseDown on the input mounts the dropdown popup.
                let _ = harness.click_at(control_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "clicking the combobox input must mount its dropdown popup \
                     (0 -> 1) — non-vacuity precondition"
                );

                // INSIDE selection: click row 1 ("Bravo") in the popup body.
                let _ = harness.click_at(popup_row_center(1));
                harness.tick();

                assert_eq!(
                    picked.borrow().as_slice(),
                    ["Bravo".to_string()],
                    "the row click must fire on_select exactly once with the \
                     clicked option (proves the click reached the mounted body)"
                );
                assert_eq!(
                    text.peek(),
                    "Bravo",
                    "the row click must write the picked label into the bound text"
                );
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "selecting a row flips is_open=false, so the runtime's \
                     self-managed reconcile must TEAR THE POPUP DOWN (1 -> 0). \
                     A popup that stays mounted after selection is the C1 bug: \
                     Combobox::build_dropdown_popup omits \
                     .dismiss_when_open(is_open)"
                );

                // EDGE: reopening after the select must mount exactly ONE popup
                // (a stale still-mounted dropdown would make this 2).
                let _ = harness.click_at(control_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "reopening after a select must yield exactly ONE mounted \
                     popup — a count of 2 means the previous dropdown leaked on \
                     the popup stack"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Dropdown
// ─────────────────────────────────────────────────────────────────────────

fn dropdown_harness(
    selected: Signal<String>,
    changed: Rc<RefCell<Vec<String>>>,
) -> (HeadlessHarness<WidgetApp>, openapp_signals::EffectHandle) {
    // Owner ruling #1: the selection is STATE — observe the bound Signal with
    // an effect (registration run skipped) exactly where the old `on_change`
    // spy recorded values. The handle is returned so the caller keeps it alive.
    let watch = {
        let sig = selected.clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let v = sig.get();
            if first.replace(false) {
                return;
            }
            changed.borrow_mut().push(v);
        })
    };
    let root = move || {
        WidgetApp::root(
            column().child(
                dropdown::<String>(selected)
                    .option("a".to_string(), "Alpha")
                    .option("b".to_string(), "Bravo")
                    .option("c".to_string(), "Charlie"),
            ),
        )
    };
    let app = WidgetApp::new_once(root);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    (harness, watch)
}

/// MAIN (Dropdown): a row click inside the open option list must commit the
/// selection AND tear the popup down (count 1 -> 0); a reopen mounts exactly
/// ONE. The module doc (`dropdown.rs:33-36`) promises "closes the popup".
#[test]
fn dropdown_row_click_selects_and_dismisses_popup() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::new("a".to_string());
                let changed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
                let (mut harness, _watch) = dropdown_harness(selected.clone(), changed.clone());

                assert_eq!(harness.open_popup_count(), 0, "no popup before the click");

                let _ = harness.click_at(control_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "clicking the dropdown trigger must mount its option-list \
                     popup (0 -> 1) — non-vacuity precondition"
                );

                // INSIDE selection: click row 1 ("Bravo" / value "b").
                let _ = harness.click_at(popup_row_center(1));
                harness.tick();

                assert_eq!(
                    selected.peek(),
                    "b",
                    "the row click must write the picked value into the bound \
                     selection signal"
                );
                assert_eq!(
                    changed.borrow().as_slice(),
                    ["b".to_string()],
                    "the row click must fire on_change exactly once"
                );
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "DropdownBody::select flips is_open=false, so the runtime's \
                     self-managed reconcile must TEAR THE POPUP DOWN (1 -> 0). \
                     A popup that stays mounted after selection is the C1 bug: \
                     Dropdown::build_dropdown_popup omits \
                     .dismiss_when_open(is_open) — the dropdown.rs:33 module \
                     doc promises 'closes the popup'"
                );

                // EDGE: reopen mounts exactly ONE popup.
                let _ = harness.click_at(control_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "reopening after a select must yield exactly ONE mounted \
                     popup — a count of 2 means the previous option list leaked \
                     on the popup stack"
                );
            });
        });
    });
}

/// CONTROL (right-reason guard, GREEN pre- and post-fix): the runtime-driven
/// OUTSIDE-click dismissal does not depend on the missing binding — it must
/// return the count to 0 at pre-fix HEAD too. Proves the harness + mount +
/// introspection path are sound, so the main arms' RED is the missing
/// inside-selection teardown, not a broken fixture.
#[test]
fn control_outside_click_dismiss_still_works() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::new("a".to_string());
                let changed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
                let (mut harness, _watch) = dropdown_harness(selected, changed.clone());

                let _ = harness.click_at(control_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "trigger click opens (0 -> 1)"
                );

                // Click far outside the popup (bottom-right corner region).
                let _ = harness.click_at(Point::new(300.0, 380.0));
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "outside-click must dismiss the popup (1 -> 0) — the \
                     runtime-owned dismiss route that works regardless of the \
                     dismiss_when_open binding"
                );
                assert!(
                    changed.borrow().is_empty(),
                    "an outside click must not commit any selection"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Breadcrumb
// ─────────────────────────────────────────────────────────────────────────

/// 5-segment path — collapses under the default threshold (4) to
/// `[root, …, gamma, leaf]` with elided `[alpha (idx 1), beta (idx 2)]`.
fn breadcrumb_path() -> Vec<String> {
    vec![
        "root".to_string(),
        "alpha".to_string(),
        "beta".to_string(),
        "gamma".to_string(),
        "leaf".to_string(),
    ]
}

fn breadcrumb_harness(
    path: Signal<Vec<String>>,
    clicked: Rc<RefCell<Vec<(usize, String)>>>,
) -> HeadlessHarness<WidgetApp> {
    let root = move || {
        let clicked = clicked.clone();
        WidgetApp::root(column().child({
            let bc = Breadcrumb::new(path, |s: &String| s.clone());
            bc.clicked()
                .listen(move |(i, s): &(usize, String)| clicked.borrow_mut().push((*i, s.clone())));
            bc
        }))
    };
    let app = WidgetApp::new_once(root);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

/// Center of the ellipsis chip: chips render `[root][…][gamma][leaf]` from the
/// window origin, separated by `SEP_ADVANCE`.
fn ellipsis_center() -> Point {
    Point::new(chip_w("root") + SEP_ADVANCE + ELLIPSIS_W / 2.0, SEG_H / 2.0)
}

/// Center of elided popup row `row`: the `below()` popup's top edge sits at
/// the breadcrumb bottom (SEG_H); rows start after the 4px body inset. The
/// popup drops from the ellipsis chip that opened it (card `w3-37`), so its
/// left edge is that chip's.
fn elided_row_center(row: usize) -> Point {
    Point::new(
        chip_w("root") + SEP_ADVANCE + 20.0,
        SEG_H + BODY_PAD + (row as f32 + 0.5) * SEG_H,
    )
}

/// MAIN (Breadcrumb): clicking an elided segment inside the ellipsis popup
/// must dispatch `on_click(orig_idx, &segment)` AND dismiss the popup (the
/// `breadcrumb.rs:24` doc contract) — this pins BOTH C1 defects: the missing
/// `dismiss_when_open(popup_visible)` binding AND `EllipsisSegmentList::handle`
/// never flipping `popup_visible` false. A reopen then mounts exactly ONE.
#[test]
fn breadcrumb_elided_segment_click_dismisses_popup() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let path = Signal::new(breadcrumb_path());
                let clicked: Rc<RefCell<Vec<(usize, String)>>> = Rc::new(RefCell::new(Vec::new()));
                let mut harness = breadcrumb_harness(path, clicked.clone());

                assert_eq!(harness.open_popup_count(), 0, "no popup before the click");

                // Open: click the ellipsis chip.
                let _ = harness.click_at(ellipsis_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "clicking the ellipsis chip must mount the elided-segment \
                     popup (0 -> 1) — non-vacuity precondition"
                );

                // INSIDE selection: click elided row 0 ("alpha", orig idx 1).
                let _ = harness.click_at(elided_row_center(0));
                harness.tick();

                assert_eq!(
                    clicked.borrow().as_slice(),
                    [(1usize, "alpha".to_string())],
                    "clicking the first elided row must dispatch \
                     on_click(1, \"alpha\") exactly once (proves the click \
                     reached the mounted popup body)"
                );
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "clicking an elided segment must DISMISS the ellipsis popup \
                     (1 -> 0) per the breadcrumb.rs:24 doc contract. A popup \
                     that stays mounted is the C1 bug pair: \
                     EllipsisSegmentList::handle never flips popup_visible \
                     false AND build_ellipsis_popup omits \
                     .dismiss_when_open(popup_visible)"
                );

                // EDGE: reopen mounts exactly ONE popup.
                let _ = harness.click_at(ellipsis_center());
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "reopening the ellipsis popup after an elided-segment click \
                     must yield exactly ONE mounted popup — a count of 2 means \
                     the previous popup leaked on the popup stack"
                );
            });
        });
    });
}
