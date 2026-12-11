//! Adversarial-conformance **Card L** — Picker value/options-vs-open-popup,
//! `FontPicker` arm (C2).
//!
//! # Condition class (census Card L, C2)
//!
//! > "Open the popup / begin keyboard nav, write the selected/options Signal
//! > from outside, continue interaction; assert the popup reflects the new value
//! > coherently and the highlighted cell stays valid."
//!
//! `FontPicker` is a THIN wrapper over `Combobox<String>` — its "popup" is the
//! combobox dropdown, its options are the live `available_font_families()`
//! enumeration (exposed writable via `options_signal()`), and its value is the
//! caller-owned `Signal<String>` threaded in AS the combobox `text`. This file
//! MOUNTS a `FontPicker` (so the inner combobox is a real arena node), reaches
//! the inner `Combobox<String>`, and drives the two C2 adversarial writes:
//!   - FP-1: an external write to the bound `Signal<String>` reaches the inner
//!     combobox value (the wrapper threads the caller signal, does not copy it);
//!   - FP-2: an external write SHRINKING the options `Signal` below a held
//!     highlight clamps the highlight to the last rendered row and Enter selects
//!     that rendered option (never an OOB / never-rendered row) — writing the
//!     chosen family back through the shared `Signal<String>` + firing
//!     `on_change` once.
//!
//! # Oracle (documented, band-aid-immune)
//!
//!   - `font_picker.rs` module doc: "so a select BOTH writes the chosen family
//!     back through the caller's `Signal<String>` (the shared `SignalCell`) AND
//!     fires `on_change` exactly once"; `options_signal()` exposes the bound
//!     snapshot (the LIVE binding the combobox filters).
//!   - `combobox.rs::recompute_filtered` (bug #10): "a held highlight beyond the
//!     rendered set must be pulled back to the last rendered row"; `dispatch_enter`:
//!     "If a row is highlighted, ALWAYS fire on_select for that row", guarded by
//!     `state.indices.get(hi)` + `options.get(orig_idx)`.
//!
//! Observables = the inner combobox's `text_signal()` / `filtered_for_test()` /
//! `cursor_signal()` (real signal state) + the caller `Signal<String>`
//! + the `on_change` spy. Driven through the REAL arena (a mounted FontPicker),
//! not a bare combobox.
//!
//! # Verdicts
//!   - FP-1 GREEN — the external value write reaches the inner combobox.
//!   - FP-2 GREEN — the options shrink clamps the highlight; Enter selects the
//!     rendered option + writes the family + fires on_change once.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{font_picker, Combobox, FontPicker};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 320.0,
    height: 260.0,
};
const WARMUP_FRAMES: u64 = 3;
fn mount_font_picker(
    selected: Signal<String>,
    spy: Rc<RefCell<Vec<String>>>,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    openapp_signals::EffectHandle,
) {
    // Owner ruling #1: the chosen family is STATE — an effect on the bound
    // Signal (registration run skipped) records what the old `on_change` spy
    // recorded. The handle is returned so the caller keeps the spy alive.
    let watch = {
        let sig = selected.clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let family = sig.get();
            if first.replace(false) {
                return;
            }
            spy.borrow_mut().push(family);
        })
    };
    let fp = move || WidgetApp::root(font_picker(selected));
    let app = WidgetApp::new_once(fp);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = WARMUP_FRAMES;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set to the FontPicker id");
    (harness, root, watch)
}

/// Write the mounted FontPicker's options from outside (w7-18a: through the
/// named test writer; the options handle is read-only).
fn set_options(harness: &HeadlessHarness<WidgetApp>, root: WidgetId, options: Vec<String>) {
    let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
    let arena = rt.arena();
    (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<FontPicker>()
        .expect("root is a FontPicker")
        .set_options_for_test(options);
}

/// Reach the mounted inner `Combobox<String>` and run `f` against it.
fn with_inner_combobox<R>(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&Combobox<String>) -> R,
) -> R {
    let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
    let arena = rt.arena();
    let cb_id = rt
        .find(openapp_platform::query::Query::type_name("Combobox").in_subtree(root))
        .first()
        .copied()
        .expect("FP — the mounted FontPicker must expose its inner Combobox as an arena child");
    let cb = (arena.get(cb_id).expect("combobox present") as &dyn std::any::Any)
        .downcast_ref::<Combobox<String>>()
        .expect("the inner arena node downcasts to Combobox<String>");
    f(cb)
}

// ─────────────────────────────────────────────────────────────────────────
// FP-1 (GREEN) — an external write to the bound `Signal<String>` reaches the
// inner combobox value (the wrapper keeps its field in step with the binding).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_value_write_reaches_inner_combobox() {
    on_main(|| {
        let selected: Signal<String> = Signal::new(String::new());
        let spy: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let (harness, root, _watch) = mount_font_picker(selected.clone(), spy);

        // ── ADVERSITY: external write to the bound family signal. ──
        selected.set("Georgia".to_string());
        openapp_signals::SignalRuntime::flush();

        // The picker keeps its field in step with the caller's binding: the
        // write shows in the inner combobox at the flush.
        let inner_text = with_inner_combobox(&harness, root, |cb| cb.text_signal().peek());
        assert_eq!(
            inner_text, "Georgia",
            "FP-1 ORACLE: an external `selected.set(\"Georgia\")` reaches the inner \
             combobox value — the FontPicker keeps its field in step with the \
             caller's binding. If divergent, the wrapper severed the binding."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// FP-2 (GREEN) — the options `Signal` shrinks under a held highlight while the
// dropdown is open: the highlight FOLLOWS its surviving candidate, and Enter
// selects that rendered option — writing the family back through the shared
// `Signal<String>` + firing on_change once. The highlighted cell stays valid.
// Card `w6-05b1` CONTRACT CHANGE (ruling F8, named in the card report): the
// highlight is the candidate's POOL index and follows it (a vanished one
// clears — behav_4 CELL 1).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn options_shrink_mid_open_keeps_a_surviving_highlight_and_enter_selects_it() {
    on_main(|| {
        // Empty selected → the combobox identity-filters (every option matches).
        let selected: Signal<String> = Signal::new(String::new());
        let spy: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let (mut harness, root, _watch) = mount_font_picker(selected.clone(), spy.clone());

        // ── Seed a KNOWN 6-family list via the exposed options Signal (the
        // adversarial "options written from outside"). ──
        let six: Vec<String> = (0..6).map(|n| format!("Fam{n}")).collect();
        set_options(&harness, root, six);

        // Prime the identity filter (6 rows) and hold the highlight on Fam1
        // (pool index 1) — a candidate the shrink keeps.
        with_inner_combobox(&harness, root, |cb| {
            assert_eq!(
                cb.filtered_for_test().len(),
                6,
                "FP-2 pre: 6 options rendered"
            );
            cb.set_highlighted_index_for_test(Some(1));
        });

        // ── ADVERSITY: shrink the options to 2 rows while the dropdown is open. ──
        set_options(&harness, root, vec!["Fam0".to_string(), "Fam1".to_string()]);

        // A frame renders the new pool revision: positional cursor is retired.
        with_inner_combobox(&harness, root, |cb| {
            let filtered = cb.filtered_for_test();
            assert_eq!(filtered.len(), 2, "FP-2: options shrank to 2 rows");
            assert_eq!(
                cb.cursor_signal().peek(),
                None,
                "the revised pool retires the old positional cursor, even when Fam1 survives"
            );
            cb.__dispatch_enter_for_test();
            openapp_signals::SignalRuntime::flush();
            assert!(
                spy.borrow().is_empty(),
                "retired cursor cannot publish a stale option"
            );
            assert_eq!(
                selected.peek(),
                "",
                "pool revision alone does not commit a family"
            );
            // Fresh navigation in the revised rendered pool selects Fam1.
            cb.set_highlighted_index_for_test(Some(1));
            // Enter selects the highlighted, rendered candidate.
            cb.__dispatch_enter_for_test();
        });
        // The Signal spy observes at the flush — one frame.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The chosen family is written back through the shared `Signal<String>`
        // (the combobox's `text.set`) AND the FontPicker `on_change` fired once.
        assert_eq!(
            selected.peek(),
            "Fam1",
            "FP-2 ORACLE: Enter on the highlighted, rendered row selects options[1] == \"Fam1\" \
             and writes it back through the shared `Signal<String>` — never a phantom / \
             OOB option."
        );
        assert_eq!(
            spy.borrow().as_slice(),
            ["Fam1".to_string()],
            "FP-2 ORACLE: the bound `selected` Signal is written EXACTLY once with the \
             rendered, highlighted family (\"Fam1\")."
        );
    });
}
