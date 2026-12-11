//! **Phase 4.6 (P4.6.7) — `Button::loading` / `:loading` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c25_button_loading_builder_present`
//! + `c30_button_loading_style_hook_present`
//!   (`spec_red_widgets-catalog-controls_2.rs`) pin *that the v0.1 `:loading`
//!   surface was built* (they string-match `fn loading` / `is_loading` in
//!   `src/button.rs`). They go GREEN the moment the symbols exist — they do
//!   NOT pin behavior.
//!
//! This file is the **behavioral** half of the P4.6.7 acceptance gate
//! (card ACs #3–#5 + the AP#18 revert-replay arm). Each test asserts the
//! REAL mechanism — the observed click gate (loading differential), the
//! reactive flip, and the spinner-vs-label paint differential — so
//! reverting `Button::handle`'s `if self.is_loading.get() { return
//! Ignored; }` short-circuit (the AP#18 arm) drives the differential test
//! RED.
//!
//! # AP#18 revert-replay arm (card AC#8)
//!
//! Reverting the production loading gate in `Button::handle`
//! (`crates/openapp-widgets/src/button.rs`):
//!
//! ```ignore
//! fn handle(&self, ctx: &mut EventCtx<'_>, e: &UiEvent) -> EventResult {
//!     if self.is_disabled.get() { return EventResult::Ignored; }
//!     if self.is_loading.get() { return EventResult::Ignored; }  // ← DELETE to arm
//!     // ...
//! }
//! ```
//!
//! drives `loading_true_click_fires_no_on_click` RED: the `.loading(true)`
//! click would reach the MouseUp arm and fire `on_click`, so the
//! `assert_eq!(fired, 0)` half fires.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::Paint;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{button, Button};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

// A modest surface that comfortably fits a single-label button.
const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 40.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// cache into the never-disposed thread-local DEFAULT scope before
/// painting, mirroring `progress_behavior.rs`'s `with_primed_prefs`.
///
/// The `:loading` paint draws a `ProgressSpinner`, whose paint body reads
/// `signal().get()`. That signal caches its handle on first
/// construction, binding it to whatever scope is active then. Every test
/// funnels onto the single `on_main` worker thread, so the cache is SHARED
/// across tests; a prior test that first constructed it inside a per-test
/// `SignalScope` (disposed when that test ends) leaves the cache pointing
/// at a dropped scope — and the next spinner paint panics
/// (`signal.rs` "owning scope was already dropped"). Resetting + priming
/// outside any active scope homes it into the never-disposed default scope.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
    f()
}

/// Mount a single `Button` as the runtime root, laid out to the standard
/// surface. Returns the runtime + the centroid click point.
fn mount(rt_seed: u64, btn: Button) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let centroid = openapp_geo::space::Point::new(SURFACE_W / 2.0, SURFACE_H / 2.0);
    (runtime, centroid)
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3 — Click is disabled while loading (the loading DIFFERENTIAL): a
//        `.loading(true)` click fires NO on_click; a `.loading(false)`
//        click DOES. (AP#18 revert-replay arm.)
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Button::handle :loading gate (button.rs:1380) short-circuits the click so a loading button fires no on_click — observed handler-spy stays empty; AP#18: delete the gate → on_click fires → RED
#[test]
fn loading_true_click_fires_no_on_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let sink = fired.clone();
            let btn = button("Save").loading(true);
            let _sub_btn_clicked = btn.clicked().subscribe(move |_| sink.set(sink.get() + 1));

            let (mut runtime, centroid) = mount(9701, btn);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            assert_eq!(
                fired.get(),
                0,
                "P4.6.7 AC#3 — a click on a `.loading(true)` button must fire \
                 NO on_click (the `:loading` hook disables click, WIDGETS.md \
                 §2 L151). If 1, the `is_loading.get()` short-circuit in \
                 Button::handle was reverted (AP#18)."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=a not-loading Button falls through the :loading gate and fires on_click normally — observed handler-spy fires (the differential control for the loading gate); AP#18 n/a (this is the green-control arm)
#[test]
fn loading_false_click_fires_on_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let sink = fired.clone();
            // The differential control: SAME button, loading(false).
            let btn = button("Save").loading(false);
            let _sub_btn_clicked = btn.clicked().subscribe(move |_| sink.set(sink.get() + 1));

            let (mut runtime, centroid) = mount(9702, btn);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                fired.get(),
                1,
                "P4.6.7 AC#3 — a click on a `.loading(false)` button MUST \
                 fire on_click exactly once (the loading gate only fires \
                 when loading is true — it must not regress the normal \
                 click path)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 — `loading` is reactive: an external write to a bound `Signal<bool>`
//        flips the click gate (loading → no click; not-loading → click).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=an external write to the bound is_loading Signal<bool> flips the click gate live (loading→idle re-enables on_click) — observed handler-spy toggles with the signal; AP#18: peek instead of get → gate stale → RED
#[test]
fn loading_signal_write_flips_click_gate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let loading = Signal::<bool>::new(true);
            let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let sink = fired.clone();
            let btn = button("Save").loading(loading.clone());
            let _sub_btn_clicked = btn.clicked().subscribe(move |_| sink.set(sink.get() + 1));

            let (mut runtime, centroid) = mount(9703, btn);

            // While loading == true, the click is gated.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                fired.get(),
                0,
                "P4.6.7 AC#5 — with the bound signal true, the click is gated"
            );

            // Flip the bound signal false: the button becomes actionable.
            loading.set(false);
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                fired.get(),
                1,
                "P4.6.7 AC#5 — after writing the bound `Signal<bool>` to \
                 false, the click reaches on_click (the gate reads \
                 `is_loading.get()` live, reactively — same path as \
                 `is_disabled`)."
            );

            // Flip back to true: gated again (symmetric).
            loading.set(true);
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                fired.get(),
                1,
                "P4.6.7 AC#5 — writing the bound signal back to true gates \
                 the click again (the read is live, not snapshotted at \
                 construction)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 — The spinner draws while loading: the loading-state presentation
//        differs from the idle state. The idle button draws its label
//        paragraph (`draw_paragraph_cached`); the loading button draws NO
//        paragraph and instead strokes the spinner's arc paths (track +
//        rotating head — the 2026-07-18 arc redesign).
//        (Gated on ProgressSpinner — landed in P4.6.6.)
// ─────────────────────────────────────────────────────────────────────────

/// Count the `draw_paragraph_cached` calls the paint body recorded — the
/// label-glyph witness. The idle button draws its label; the loading
/// button replaces it with a spinner, so this count is 0 while loading.
fn paragraph_draw_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
        .count()
}

/// Count the stroked paths the paint body recorded — the spinner-arc
/// witness (2026-07-18 arc redesign: the spinner is a track circle + a
/// rotating head arc, both `stroke_path` records). The idle button strokes
/// no path; the loading button records the spinner's two arcs.
fn stroke_path_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::StrokePath { .. }))
        .count()
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Button::paint :loading branch (button.rs:1276) replaces the label paragraph with a ProgressSpinner — observed paragraph-draw count drops to 0 while loading (MockPainter); AP#18: drop the is_loading branch → label paints → RED
#[test]
fn loading_paint_shows_spinner_not_label() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                // Idle: the label paragraph is drawn; just the background rrect.
                let idle = button("Save").loading(false);
                let mock_idle = paint_into_mock(&idle, bounds);

                // Loading: the spinner replaces the label.
                let busy = button("Save").loading(true);
                let mock_busy = paint_into_mock(&busy, bounds);

                // (a) Idle draws the label glyph paragraph; loading draws none
                //     (the spinner replaces the label).
                assert!(
                    paragraph_draw_count(&mock_idle) >= 1,
                    "P4.6.7 AC#4 — the idle button must draw its label paragraph"
                );
                assert_eq!(
                    paragraph_draw_count(&mock_busy),
                    0,
                    "P4.6.7 AC#4 — a `.loading(true)` button must NOT draw the \
                     label paragraph: the `:loading` hook replaces the label \
                     with a ProgressSpinner (WIDGETS.md §2 L151 / §9)."
                );

                // (b) The loading button strokes the spinner's arc paths (the
                //     track circle + the rotating head) on top of the shared
                //     background fill; the idle button strokes none. This is
                //     the spinner-present witness (the loading presentation
                //     DIFFERS).
                assert!(
                    stroke_path_count(&mock_busy) > stroke_path_count(&mock_idle),
                    "P4.6.7 AC#4 — the loading presentation must differ from idle: \
                     the ProgressSpinner emits stroked arc paths (track + head) \
                     on top of the button background, so the loading paint \
                     records strictly more stroke_path calls than the idle \
                     paint. idle={}, loading={}",
                    stroke_path_count(&mock_idle),
                    stroke_path_count(&mock_busy),
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Smoke — the spinner background fill is theme-derived, not transparent
//         (the controls-foundation "paint reads ctx.theme" contract): the
//         loading paint records at least one solid background fill.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Button::paint still fills the button background rrect while loading (the loading branch returns AFTER the bg fill, button.rs:1264) — observed rrect-fill count ≥ 1 (MockPainter); AP#18: move the loading return before the bg fill → no fill → RED
#[test]
fn loading_paint_fills_background() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };
                let busy = button("Save").loading(true);
                let mock = paint_into_mock(&busy, bounds);
                let has_solid_fill = mock
                    .calls
                    .iter()
                    .any(|c| matches!(c.fill_paint(), Some(Paint::Solid(_))));
                assert!(
                    has_solid_fill,
                    "P4.6.7 — the loading button must still paint a solid \
                     (theme-derived) background fill"
                );
            });
        });
    });
}
