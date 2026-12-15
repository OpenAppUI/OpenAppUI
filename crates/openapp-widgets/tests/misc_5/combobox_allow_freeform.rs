//! P4.15 PLAN §8.5 #35 — Combobox allow_freeform × text-match Enter
//! semantics ship-gate.
//!
//! Per `docs/build/phase4/p4-15-breadcrumb-disclosure-combobox.md`
//! § Sub-deliverable D, test #35:
//!
//! > matrix: `allow_freeform={true,false}` × `text_match={known,
//! > unknown}` × Enter → asserts on_select / on_submit / no-op
//! > counters per the table above
//!
//! The mechanism witnesses captured here are:
//!
//! 1. **D4 BINDING structural witness** — `Combobox::new` constructs
//!    a `Popup<ComboboxBody<T>>` with `dismiss_on_escape=true` +
//!    `dismiss_on_outside_click=true`. Witnessed via `popup()`.
//!
//! 2. **Enter matrix — allow_freeform=true × text_match=known →
//!    on_select fires; on_submit does NOT.**
//! 3. **Enter matrix — allow_freeform=true × text_match=unknown →
//!    on_submit fires; on_select does NOT.**
//! 4. **Enter matrix — allow_freeform=false × text_match=known →
//!    on_select fires; on_submit does NOT.**
//! 5. **Enter matrix — allow_freeform=false × text_match=unknown →
//!    NEITHER fires (no-op; popup stays open).**
//!
//! 6. **Typing narrows the filtered set** via
//!    `recompute_filtered`'s case-insensitive substring matcher.
//!
//! 7. **Deterministic-filter contract.** The `filtered_for_test()`
//!    snapshot is byte-stable for the same `(options, query)` —
//!    no HashMap on the hot path.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::Key;
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::Combobox;
use std::cell::RefCell;
use std::rc::Rc;

fn opts_pri() -> Signal<Vec<String>> {
    Signal::new(vec![
        String::from("Priority Low"),
        String::from("Priority Medium"),
        String::from("Priority High"),
    ])
}

/// Drive a real `Widget::handle` call against the widget with a
/// freshly-constructed `EventCtx` — the PRODUCTION event-dispatch path
/// (mirrors `sa23_keyboard_shortcuts.rs::dispatch`, what
/// `Runtime::dispatch_event` synthesizes). The legacy 4-arg
/// `EventCtx::new` has no popup-mount queue, so `mount_popup` silently
/// drops the popup (per its rustdoc) — the signal mutations the arms
/// perform still happen, which is what we assert on.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Combobox builds Popup<ComboboxBody<T>> via build_dropdown_popup() with dismiss_on_escape=true + dismiss_on_outside_click=true per D4 BINDING — structural witness
#[test]
fn combobox_wraps_in_popup_with_dismiss_policies() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts_pri();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let mut probe = common::runtime_probe::RuntimeProbe::mount_placed(
            combo,
            openapp_geo::Rect::new(20.0, 20.0, 200.0, 32.0),
            openapp_geo::Size {
                width: 800.0,
                height: 600.0,
            },
            openapp_style::Theme::light(),
        );
        probe.harness_mut().press_key(Key::Tab);
        probe.harness_mut().press_key(Key::ArrowDown);
        probe.frames(3);
        assert_eq!(
            probe
                .harness_mut()
                .find(openapp_platform::query::Query::type_name("ComboboxBody"))
                .len(),
            1,
            "actual receiving-runtime list body"
        );
        assert_eq!(probe.harness_mut().open_popup_count(), 1);
        probe.harness_mut().press_key(Key::Escape);
        probe.frames(3);
        assert_eq!(
            probe.harness_mut().open_popup_count(),
            0,
            "real Escape policy dismisses"
        );
        probe.harness_mut().press_key(Key::ArrowDown);
        probe.frames(3);
        assert_eq!(probe.harness_mut().open_popup_count(), 1);
        probe
            .harness_mut()
            .mouse_down(openapp_geo::Point::new(780.0, 580.0));
        probe
            .harness_mut()
            .mouse_up(openapp_geo::Point::new(780.0, 580.0));
        probe.frames(3);
        assert_eq!(
            probe.harness_mut().open_popup_count(),
            0,
            "real outside-click policy dismisses"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=ComboboxBody::recompute_filtered narrows results via default_substring_matcher when text signal carries query
#[test]
fn typing_narrows_filtered_set() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts_pri();
        let combo = Combobox::new(text.clone())
            .options(options)
            .option_label(|s: &String| s.clone());
        // Initial — all 3 options pass.
        let initial = combo.filtered_for_test();
        assert_eq!(initial.len(), 3);
        // Type "high" → only Priority High matches.
        text.set(String::from("high"));
        let f = combo.filtered_for_test();
        assert_eq!(f.len(), 1);
        // "High" is index 2 in the options vec.
        assert_eq!(f[0], 2);
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=ComboboxBody::dispatch_enter with allow_freeform=true + exact-match text fires on_select then closes popup (Enter contract row 1)
#[test]
fn enter_freeform_true_known_text_fires_on_select() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("Priority High"));
        let options = opts_pri();
        let select_count = Rc::new(RefCell::new(0u32));
        let submit_count = Rc::new(RefCell::new(0u32));
        let sc = select_count.clone();
        let sub = submit_count.clone();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .allow_freeform(true);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |_opt: &String| *sc.borrow_mut() += 1);
        let _sub_combo_submitted = combo
            .submitted()
            .subscribe(move |_raw| *sub.borrow_mut() += 1);
        // Prime the filter.
        let _ = combo.filtered_for_test();
        // Dispatch Enter — text matches "Priority High" exactly so
        // on_select fires.
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *select_count.borrow(),
            1,
            "on_select fires once on known-text Enter"
        );
        assert_eq!(
            *submit_count.borrow(),
            0,
            "on_submit does NOT fire on known-text Enter"
        );
        // The dropdown closes after dispatch.
        assert!(
            !combo.is_open_for_test(),
            "dropdown closes after known-text Enter"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=ComboboxBody::dispatch_enter with allow_freeform=true + non-matching text fires on_submit (Enter contract row 2)
#[test]
fn enter_freeform_true_unknown_text_fires_on_submit() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("Custom Tag"));
        let options = opts_pri();
        let select_count = Rc::new(RefCell::new(0u32));
        let submit_count = Rc::new(RefCell::new(0u32));
        let sc = select_count.clone();
        let sub = submit_count.clone();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .allow_freeform(true);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |_opt: &String| *sc.borrow_mut() += 1);
        let _sub_combo_submitted = combo
            .submitted()
            .subscribe(move |_raw| *sub.borrow_mut() += 1);
        let _ = combo.filtered_for_test();
        combo.__dispatch_enter_for_test();
        assert_eq!(
            *select_count.borrow(),
            0,
            "on_select does NOT fire on unknown-text Enter with freeform=true"
        );
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *submit_count.borrow(),
            1,
            "on_submit fires once on unknown-text Enter with freeform=true"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=ComboboxBody::dispatch_enter with allow_freeform=false + matching text fires on_select (Enter contract row 3)
#[test]
fn enter_freeform_false_known_text_fires_on_select() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("Priority Low"));
        let options = opts_pri();
        let select_count = Rc::new(RefCell::new(0u32));
        let submit_count = Rc::new(RefCell::new(0u32));
        let sc = select_count.clone();
        let sub = submit_count.clone();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |_opt: &String| *sc.borrow_mut() += 1);
        let _sub_combo_submitted = combo
            .submitted()
            .subscribe(move |_raw| *sub.borrow_mut() += 1);
        let _ = combo.filtered_for_test();
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *select_count.borrow(),
            1,
            "on_select fires once on known-text Enter regardless of freeform bit"
        );
        assert_eq!(
            *submit_count.borrow(),
            0,
            "on_submit does NOT fire on known-text Enter"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=ComboboxBody::dispatch_enter with allow_freeform=false + non-matching text is no-op (Enter contract row 4)
#[test]
fn enter_freeform_false_unknown_text_is_noop() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("ZZZ Nope"));
        let options = opts_pri();
        let select_count = Rc::new(RefCell::new(0u32));
        let submit_count = Rc::new(RefCell::new(0u32));
        let sc = select_count.clone();
        let sub = submit_count.clone();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .allow_freeform(false);
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |_opt: &String| *sc.borrow_mut() += 1);
        let _sub_combo_submitted = combo
            .submitted()
            .subscribe(move |_raw| *sub.borrow_mut() += 1);
        let _ = combo.filtered_for_test();
        combo.__dispatch_enter_for_test();
        assert_eq!(
            *select_count.borrow(),
            0,
            "on_select does NOT fire on unknown text with freeform=false"
        );
        assert_eq!(
            *submit_count.borrow(),
            0,
            "on_submit does NOT fire on unknown text with freeform=false"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=ComboboxBody::recompute_filtered uses no HashMap (Vec<usize> indices + stable sort) — deterministic-filter contract
#[test]
fn filtered_set_is_deterministic_across_repeats() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("p"));
        let options: Signal<Vec<String>> = Signal::new(vec![
            String::from("alpha"),
            String::from("Priority"),
            String::from("apple"),
            String::from("super"),
        ]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let snap1 = combo.filtered_for_test();
        let snap2 = combo.filtered_for_test();
        let snap3 = combo.filtered_for_test();
        assert_eq!(
            snap1, snap2,
            "deterministic filter — snapshots must be byte-identical"
        );
        assert_eq!(
            snap2, snap3,
            "deterministic filter — repeated recompute yields same order"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Combobox::__open_dropdown_for_test flips is_open signal to true — dropdown-open seam witness
#[test]
fn open_dropdown_flips_is_open_signal() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts_pri();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        assert!(!combo.is_open_for_test());
        combo.__open_dropdown_for_test();
        assert!(combo.is_open_for_test());
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=the production Enter KeyDown arm builds a throwaway ComboboxBody via build_fresh_body that SHARES the Combobox's signal handles (text/is_open/highlighted_index, combobox.rs:770-773), and dispatch_enter mutates state THROUGH those shared signals — so the discarded body is never the state carrier and the Combobox's own handles observe the writes (ARCHITECTURE.md §3.2 L137-149 single-source-of-truth)
#[test]
fn keydown_arm_mutates_through_shared_signals() {
    common::on_main(|| {
        // The §3.2 single-source-of-truth contract: per-keystroke
        // handler arms build a THROWAWAY `ComboboxBody` that shares the
        // SAME `SignalCell` handles as the Combobox (build_fresh_body at
        // combobox.rs:767 does `text: self.text.clone()`,
        // `is_open: self.is_open`, `highlighted_index:
        // self.highlighted_index`). The Enter arm
        // (combobox.rs:1026-1037) is the load-bearing one: it routes
        // through `build_enter_dispatch_body()` →
        // `ComboboxBody::dispatch_enter`, which writes
        // `self.is_open.set(false)` / `self.highlighted_index.set(None)`
        // / `self.text.set(label)` THROUGH the shared signals
        // (combobox.rs:204-206). If `build_fresh_body` cloned NEW
        // independent `Signal::new(...)` instead of sharing handles, the
        // Enter dispatch's writes would land on the discarded body and
        // never propagate — the Combobox's OWN handles would stay stale.
        //
        // We read the mutation back through the Combobox's caller-owned
        // signal handles (`is_open_for_test`, `cursor_signal`)
        // — NOT through a body — so the assertions observe the write ONLY
        // if build_fresh_body shared the handles.
        let text: Signal<String> = Signal::new(String::new());
        let options = opts_pri();
        let select_count = Rc::new(RefCell::new(0u32));
        let sc = select_count.clone();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let _sub_combo_selected = combo
            .selected()
            .subscribe(move |_opt: &String| *sc.borrow_mut() += 1);

        // Caller-owned, INDEPENDENT handle clones onto the Combobox's
        // signals. These share the underlying cell with the Combobox,
        // so they observe a write ONLY if the production arms mutate the
        // SAME cell (the single-source-of-truth contract).
        let hi = combo.cursor_signal();

        // Card CB-combobox-embed-textfield: list nav + select now run on the
        // mounted `ComboboxBody` (the runtime pal-4 router delivers nav keys to
        // the dropdown body; the outer trigger's focus goes to the embedded
        // field). The body built by `fresh_body_for_test` SHARES the combobox's
        // `text` / `is_open` / `highlighted_index` / `on_select` signals — so its
        // writes are observed through the combobox's OWN handles (the §3.2
        // single-source-of-truth witness). Open the dropdown first (the shared
        // `is_open` the body's `dispatch_enter` will close — in production a click
        // mounts it; here the test seam flips the shared signal).
        combo.__open_dropdown_for_test();
        assert!(combo.is_open_for_test(), "precondition: dropdown open");
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);

        // ArrowDown: `nav_down` highlights row 0 (self.highlighted_index=Some(0))
        // THROUGH the shared cell.
        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            hi.peek(),
            Some(0),
            "ArrowDown highlights row 0 — observed through the caller-owned \
             highlighted_index handle (the shared cell the body writes)"
        );

        // Enter: routes through the body's `dispatch_enter`. With row 0
        // highlighted, it fires on_select for that row and writes is_open=false +
        // highlighted_index=None THROUGH the SHARED signals. This is the
        // single-source-of-truth witness: a body built with INDEPENDENT signals
        // (the perturbation) would write to its own cells, leaving the Combobox's
        // is_open=true and highlighted_index=Some(0).
        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *select_count.borrow(),
            1,
            "Enter on a highlighted row fires on_select once via the \
             shared-signal dispatch_enter body"
        );
        assert!(
            !combo.is_open_for_test(),
            "[§3.2 single-source-of-truth] Enter's dispatch_enter body must \
             write is_open=false THROUGH the shared signal handle — the \
             Combobox's own is_open handle observes the close. If \
             build_fresh_body used independent signals, is_open would stay \
             true (the write landed on the discarded body)."
        );
        assert_eq!(
            hi.peek(),
            None,
            "[§3.2 single-source-of-truth] Enter's dispatch_enter body must \
             write highlighted_index=None THROUGH the shared handle — the \
             caller-owned handle observes the clear. Under independent-signal \
             build_fresh_body this stays Some(0)."
        );
    });
}

// Keyboard reveal consumes actual popup viewport geometry even without paint.
// Keep one explicit owner for the body for the entire key/model sequence.
// Heat 3 / U5-1 b2: `size` is what the connected solve commits for a twin body
// (`common::solved_size`); was `lay_out_leaf(body, ..)` on this one.
fn prepare_body(body: &mut dyn Widget, size: openapp_geo::Size) -> common::FixtureGeometry {
    let mut geometry = common::FixtureGeometry::default();
    geometry.prepare(
        body,
        openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
    );
    geometry
}
