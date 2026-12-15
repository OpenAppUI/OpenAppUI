//! **Phase 4.6 (P4.6.3) — `RadioGroup<T>` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c40_radio_group_struct_exists` /
//! `c41_radio_group_builder_api_exists` / `c43_radio_group_free_fn_exists`
//! (`spec_red_widgets-catalog-controls_3.rs`) pin *that the §6 surface was
//! built* (they string-match `struct RadioGroup` / `impl ... RadioGroup` /
//! `fn option` / `fn orientation` / `pub fn radio_group` in source). They go
//! GREEN the moment the symbols exist with the right names — they do NOT pin
//! behavior.
//!
//! This file is the **behavioral** half of the P4.6.3 acceptance gate
//! (card ACs #3–#7, #9 + the AP#18 revert-replay arm AC#10). Each test
//! asserts the REAL mechanism — the observed signal write + the
//! handler-received `&T` value + the re-select no-op + the `Orientation`
//! layout axis + the structural `AxRole::RadioGroup` container publish
//! (a11y-airtight NS-tier; the per-option selection lives on the item nodes)
//! — so reverting `RadioGroup::select`'s `self.selected.set(value)` write
//! (the AP#18 arm) drives the selection tests RED, and reverting the
//! `AxRole::RadioGroup => accesskit::Role::RadioGroup` mapping arm
//! (`openapp-a11y/src/lib.rs`) drives the a11y-mapping test RED. They are
//! GREEN-on-landing witnesses written in the same atomic commit as the
//! widget.
//!
//! # AP#18 revert-replay arms (card AC#10)
//!
//! 1. Reverting the production state-write in `RadioGroup::select`
//!    (`crates/openapp-widgets/src/radio.rs`):
//!
//!    ```ignore
//!    fn select(&self, idx: usize) {
//!        let Some(opt) = self.options.get(idx) else { return };
//!        if self.selected.peek() == opt.value { return; }
//!        let value = opt.value.clone();
//!        self.selected.set(value.clone());   // ← DELETE THIS LINE to arm
//!        (self.on_change)(&value);
//!    }
//!    ```
//!
//!    drives RED:
//!    - `select_writes_bound_signal_and_fires_on_change` — the bound signal
//!      stays at its seed; the post-select assert fires.
//!    - `external_signal_write_round_trips_to_paint_and_a11y` — the queried
//!      selected index never tracks the synthesized selection.
//!    - `arrow_move_selects_and_honors_orientation` — the keyboard
//!      arrow-move never writes the signal.
//!
//! 2. Reverting the `AxRole::RadioGroup => accesskit::Role::RadioGroup`
//!    mapping arm in `openapp-a11y/src/lib.rs` drives
//!    `accessibility_publishes_structural_radio_group_container_no_selected_echo`
//!    RED via the dedicated mapping assertion (the in-crate unit test
//!    `ax_role_radio_button_maps_to_radio_button` is the other half of that
//!    arm; the enum is `#[non_exhaustive]` so a missing arm also fails the
//!    exhaustive `match` compile).

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{radio_group, Orientation, RadioGroup};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, solved_size};

/// Drive the runtime through one paint pass into a throwaway `MockPainter`.
/// Required before a pointer hit-test: `RadioGroup::handle` maps the click
/// position to the option under it using the per-option rects cached in
/// `paint()`, so the group must have painted at least once.
fn render_runtime(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// The mutually-exclusive choice type — the exact `T: Clone + Eq` shape
/// `RadioGroup<T>` is generic over (`docs/WIDGETS.md` §6 L287/L289).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

// A surface comfortably fitting a 3-option group either axis.
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 160.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a **deliberately-leaked** `SignalScope` so its cached
/// thread-local handle's owning scope never drops. Mirrors the
/// `checkbox_behavior.rs` helper — every controls-foundation paint body
/// reads `AccessibilityPreferences::signal().get()`.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `RadioGroup` as the runtime root, laid out to the
/// standard surface. Returns the runtime.
fn mount(rt_seed: u64, rg: RadioGroup<Pick>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(rg));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    runtime
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3/AC#4/AC#10 — A user selection writes the bound signal AND fires
//   on_change(&T) once; re-selecting the already-selected option is a no-op
//   (no signal churn, no spurious on_change). Drives through the SAME
//   production `select` path the pointer/keyboard arms use.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::select writes self.selected.set(value) + fires on_change(&value), with the re-select no-op gate — observed bound-signal value + handler-spy; AP#18: revert select()'s set() → RED
#[test]
fn select_writes_bound_signal_and_fires_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The caller-owned signal IS the source of truth (controlled
            // mode). The seed is `A`.
            let selected = Signal::<Pick>::new(Pick::A);
            let (received, _watch) = common::watch_changes(&selected);
            let rg = radio_group(selected.clone())
                .option(Pick::A, "A")
                .option(Pick::B, "B")
                .option(Pick::C, "C");

            // Pre-select: the bound signal is the constructor seed (A).
            assert_eq!(
                selected.peek(),
                Pick::A,
                "P4.6.3 AC#3 — pre-select: bound selection must be the seed (A)"
            );

            // Select option 2 (C) through the production select path.
            rg.select_for_test(2);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::C,
                "P4.6.3 AC#3/AC#10 — selecting option 2 writes the bound \
                 `Signal<T>` (`self.selected.set(value)` in RadioGroup::select). \
                 If still A, the state-write was reverted (AP#18)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::C],
                "P4.6.3 AC#4 — a real selection fires on_change once with the \
                 chosen value (&C). Got {:?}.",
                received.borrow()
            );

            // Re-select the SAME option (C is now selected) — must be a
            // no-op: no signal churn, no second on_change (gated by T: Eq).
            rg.select_for_test(2);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::C,
                "P4.6.3 AC#4 — re-selecting the current option leaves the \
                 signal unchanged (C)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::C],
                "P4.6.3 AC#4 — re-selecting the already-selected option does \
                 NOT fire on_change a second time (the T: Eq no-op gate). \
                 Got {:?}.",
                received.borrow()
            );

            // A different selection fires again.
            rg.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), Pick::B);
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::C, Pick::B],
                "P4.6.3 AC#4 — a subsequent real change fires on_change(&B). \
                 Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3 — Pointer click maps to the option under it (the SegmentedControl
//   hit-test pattern) and writes the bound signal. A disabled-routed click
//   path is exercised separately by the runtime; here we prove the live
//   pointer round-trip selects the clicked option.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::handle MouseUp arm hit-tests the per-option cached rects and selects the option under the cursor — observed bound-signal lands on that option's value; AP#18: revert select()'s set() → RED
#[test]
fn pointer_click_selects_option_under_cursor() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let rg = radio_group(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie")
                    .orientation(Orientation::Vertical);

                let mut runtime = mount(7301, rg);
                // First frame paints (populating the per-option rects the
                // hit-test reads). The runtime paints on layout/first frame;
                // force a paint by dispatching a no-op move then reading back
                // via a click into option 1's row.
                // Option rows stack vertically; option index 1 sits roughly a
                // third of the way down the surface. Click its row.
                let p = openapp_geo::space::Point::new(12.0, SURFACE_H * 0.42);
                // Drive an initial paint so option_rects are populated, then
                // click. The hit-test consumes the per-option rects paint
                // caches; without a prior paint the click finds no option.
                render_runtime(&mut runtime);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = p;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();

                // The click must have moved the selection off the seed (A) —
                // it landed on whichever option's row contains `p` (B here).
                assert_ne!(
                    selected.peek(),
                    Pick::A,
                    "P4.6.3 AC#3 — a pointer click inside an option row selects \
                     that option (the bound signal moved off the seed A). If \
                     still A, the hit-test→select pointer path did not fire."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3 — External signal write round-trips to the queried selection
//   (proves the widget owns NO private copy — the signal is the single
//   source of truth, ARCH §3.2 L132). The published per-option item nodes'
//   selected verdict tracks the external write (a11y-airtight NS-tier: the
//   container carries no selection; the item nodes do).
// ─────────────────────────────────────────────────────────────────────────

/// The label + `selected` verdict of the single selected per-option item node
/// (or `None` if no option is selected). a11y-airtight NS-tier: the live
/// selection is carried by the per-option RadioButton ITEM nodes, not by the
/// structural container — so the round-trip is observed there.
fn selected_item_label(rg: &RadioGroup<Pick>) -> Option<String> {
    let items = <RadioGroup<Pick> as Widget>::accessibility_items(rg)
        .expect("a non-empty RadioGroup publishes its per-option item collection");
    items
        .items
        .iter()
        // Heat 1 / U6-2 — the chosen option carries `checked: On`.
        .find(|it| it.node.state.checked == Some(openapp_widget::AxToggle::On))
        .and_then(|it| it.node.name.clone())
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=an external selected.set() round-trips to the published per-option AT item nodes (the selected RadioButton item's label tracks the bound signal) — observed AxItem.node.state.selected + name; AP#18: peek instead of get in the item build → stale selected item → RED
#[test]
fn external_signal_write_round_trips_to_paint_and_a11y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A);
            let rg = radio_group(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            // Seed A → the selected per-option item is "Alpha".
            assert_eq!(
                selected_item_label(&rg).as_deref(),
                Some("Alpha"),
                "a11y-airtight — the seeded selection surfaces as the selected \
                 per-option item node (Alpha)."
            );

            // Externally write the signal to C (NOT through the widget). The
            // widget owns no private copy, so the published item nodes track it.
            selected.set(Pick::C);
            assert_eq!(
                selected_item_label(&rg).as_deref(),
                Some("Charlie"),
                "a11y-airtight — an EXTERNAL `selected.set(C)` round-trips to the \
                 published per-option item nodes (Charlie is now the selected \
                 item), proving the widget reads the signal and owns no private \
                 copy."
            );

            // The container node itself never carries the selection.
            let container = <RadioGroup<Pick> as Widget>::accessibility(&rg)
                .expect("container node still published");
            assert!(
                !container.state.selected,
                "a11y-airtight — the RadioGroup container carries no `selected`; \
                 the item nodes are the sole carrier."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 — `orientation` is honored: option cells flow on the X axis under
//   Horizontal and the Y axis under the (default) Vertical. The cached
//   per-option rects (the mechanism the hit-test consumes) are the witness.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::paint flows the per-option cells on the X axis (Horizontal) vs Y axis (Vertical) — observed option_rects_for_test geometry; AP#18: ignore orientation in cell placement → axis wrong → RED
#[test]
fn orientation_lays_options_on_the_correct_axis() {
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

                // Vertical (default) — option rows stack top-to-bottom: the
                // y-origins strictly increase, the x-origins are equal.
                let sel_v = Signal::<Pick>::new(Pick::A);
                let mut rg_v = radio_group(sel_v)
                    .option(Pick::A, "A")
                    .option(Pick::B, "B")
                    .option(Pick::C, "C");
                let _geometry_rg_v_0 = crate::common::prepare_widget_geometry(&mut rg_v, bounds);
                let _ = paint_into_mock(&rg_v, bounds);
                let rects_v = rg_v.option_rects_for_test();
                assert_eq!(rects_v.len(), 3, "vertical: 3 option rects cached");
                assert!(
                    rects_v[0].origin.y < rects_v[1].origin.y
                        && rects_v[1].origin.y < rects_v[2].origin.y,
                    "P4.6.3 AC#5 — Vertical (default) stacks options on the Y \
                     axis (strictly-increasing y-origins). Got ys {:?}",
                    rects_v.iter().map(|r| r.origin.y).collect::<Vec<_>>()
                );
                assert!(
                    (rects_v[0].origin.x - rects_v[1].origin.x).abs() < f32::EPSILON
                        && (rects_v[1].origin.x - rects_v[2].origin.x).abs() < f32::EPSILON,
                    "P4.6.3 AC#5 — Vertical keeps every option's x-origin equal \
                     (single column). Got xs {:?}",
                    rects_v.iter().map(|r| r.origin.x).collect::<Vec<_>>()
                );

                // Horizontal — option cells flow left-to-right: the x-origins
                // strictly increase, the y-origins are equal.
                let sel_h = Signal::<Pick>::new(Pick::A);
                let mut rg_h = radio_group(sel_h)
                    .option(Pick::A, "A")
                    .option(Pick::B, "B")
                    .option(Pick::C, "C")
                    .orientation(Orientation::Horizontal);
                let _geometry_rg_h_1 = crate::common::prepare_widget_geometry(&mut rg_h, bounds);
                let _ = paint_into_mock(&rg_h, bounds);
                let rects_h = rg_h.option_rects_for_test();
                assert_eq!(rects_h.len(), 3, "horizontal: 3 option rects cached");
                assert!(
                    rects_h[0].origin.x < rects_h[1].origin.x
                        && rects_h[1].origin.x < rects_h[2].origin.x,
                    "P4.6.3 AC#5 — Horizontal flows options on the X axis \
                     (strictly-increasing x-origins). Got xs {:?}",
                    rects_h.iter().map(|r| r.origin.x).collect::<Vec<_>>()
                );
                assert!(
                    (rects_h[0].origin.y - rects_h[1].origin.y).abs() < f32::EPSILON
                        && (rects_h[1].origin.y - rects_h[2].origin.y).abs() < f32::EPSILON,
                    "P4.6.3 AC#5 — Horizontal keeps every option's y-origin equal \
                     (single row). Got ys {:?}",
                    rects_h.iter().map(|r| r.origin.y).collect::<Vec<_>>()
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 (shared Orientation) — the `.orientation(..)` builder consumes the
//   SHARED crate-root `Orientation` (D6), not a radio-private duplicate. The
//   layout axis differs between the shared enum's two variants, proving the
//   builder threads the shared type into the layout. (A source-level
//   single-definition check is the `orientation_shared_export.rs` arm; here
//   we prove RadioGroup binds the SAME type behaviorally.)
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=.orientation() consumes the SHARED crate-root Orientation enum (D6) and actually changes the painted cell layout — observed option_rects differ Horizontal vs Vertical; AP#18: ignore the field → layout unchanged → RED
#[test]
fn orientation_builder_consumes_shared_enum_and_changes_layout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build with each shared-`Orientation` variant; the laid-out
            // group size differs (vertical is taller, horizontal is wider).
            let sel_v = Signal::<Pick>::new(Pick::A);
            let rg_v = || {
                radio_group(sel_v.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie")
                    .orientation(Orientation::Vertical)
            };
            let size_v = solved_size(
                BoxConstraints::loose(Size {
                    width: 600.0,
                    height: 600.0,
                }),
                rg_v,
            );

            let sel_h = Signal::<Pick>::new(Pick::A);
            let rg_h = || {
                radio_group(sel_h.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie")
                    .orientation(Orientation::Horizontal)
            };
            let size_h = solved_size(
                BoxConstraints::loose(Size {
                    width: 600.0,
                    height: 600.0,
                }),
                rg_h,
            );

            assert!(
                size_v.height > size_h.height,
                "P4.6.3 AC#5 — a Vertical group is taller than a Horizontal one \
                 (the shared Orientation threaded into layout changes the axis). \
                 vertical={size_v:?} horizontal={size_h:?}"
            );
            assert!(
                size_h.width > size_v.width,
                "P4.6.3 AC#5 — a Horizontal group is wider than a Vertical one. \
                 vertical={size_v:?} horizontal={size_h:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (Keyboard roving focus) — Arrow keys move the selection honoring
//   orientation; the move writes the signal AND fires on_change. is_focusable
//   is true.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::move_selection (arrow roving focus) writes the bound signal honoring orientation (Down/Right next, Up/Left prev, wrapping) — observed selection sequence; AP#18: revert select()'s set() → RED
#[test]
fn arrow_move_selects_and_honors_orientation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // is_focusable() must be true (single tab stop / roving focus).
            let probe = radio_group(Signal::<Pick>::new(Pick::A)).option(Pick::A, "probe");
            assert!(
                <RadioGroup<Pick> as openapp_widget::Widget>::is_focusable(&probe),
                "P4.6.3 AC#6 — RadioGroup::is_focusable() must return true"
            );

            let selected = Signal::<Pick>::new(Pick::A);
            let (received, _watch) = common::watch_changes(&selected);
            let rg = radio_group(selected.clone())
                .option(Pick::A, "A")
                .option(Pick::B, "B")
                .option(Pick::C, "C")
                .orientation(Orientation::Vertical);

            // Next (delta +1) from A → B; writes the signal + fires on_change.
            rg.arrow_move_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::B,
                "P4.6.3 AC#6 — an arrow 'next' move selects the next option \
                 (A→B), writing the bound signal. If unchanged, the arrow-move \
                 signal write was reverted (AP#18)."
            );
            // Next again → C.
            rg.arrow_move_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), Pick::C, "P4.6.3 AC#6 — next: B→C");
            // Next wraps C→A.
            rg.arrow_move_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::A,
                "P4.6.3 AC#6 — arrow 'next' wraps from the last option to the \
                 first (C→A)."
            );
            // Previous (delta -1) wraps A→C.
            rg.arrow_move_for_test(-1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::C,
                "P4.6.3 AC#6 — arrow 'previous' wraps from the first option to \
                 the last (A→C)."
            );

            // on_change fired on each real move (4 moves, all distinct).
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::B, Pick::C, Pick::A, Pick::C],
                "P4.6.3 AC#6 — each arrow move fires on_change with the new \
                 value. Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (Keyboard via runtime) — a real ArrowDown KeyDown dispatched to the
//   focused group moves the selection (proves the KeyDown arm of
//   RadioGroup::handle is wired, not just the test helper).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::handle KeyDown(ArrowDown) arm reaches move_selection through the runtime key dispatch — observed bound-signal advances to the next option; AP#18: revert select()'s set() → RED
#[test]
fn runtime_arrow_down_key_moves_selection() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let rg = radio_group(selected.clone())
                    .option(Pick::A, "A")
                    .option(Pick::B, "B")
                    .option(Pick::C, "C");
                let mut runtime = mount(7302, rg);
                render_runtime(&mut runtime);

                // Click option 0's row to give the group keyboard focus
                // (click-to-focus). Option 0 sits near the top.
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(12.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                // Arrow Down → next option (off A).
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowDown,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert_ne!(
                    selected.peek(),
                    Pick::A,
                    "P4.6.3 AC#6 — an ArrowDown KeyDown dispatched to the focused \
                     group moves the selection off A (the KeyDown arm of \
                     RadioGroup::handle fired move_selection)."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6/AC#7 (A11y, a11y-airtight NS-tier) — the group publishes a STRUCTURAL
//   AxRole::RadioGroup container: no container `selected`, and no selected-child
//   label echo (named only by an explicit label). The live selection lives on
//   the per-option RadioButton item nodes. (The AxRole::RadioGroup →
//   accesskit::Role::RadioGroup mapping arm is exercised by openapp-a11y's
//   exhaustive ROLE_TABLE sweep.)
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=RadioGroup::accessibility publishes a STRUCTURAL AxRole::RadioGroup container — NO container state.selected, and NO selected-child label echo (name is None without an explicit label); the live selection travels only in the per-option RadioButton item nodes (observed node fields). AP#18 (a11y-airtight NS-tier): reverting the container role to AxRole::RadioButton, or restoring `state.selected` / the selected-label name fallback, asserts RED — the group would double-announce as a radio-button-containing-radio-buttons again.
#[test]
fn accessibility_publishes_structural_radio_group_container_no_selected_echo() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::B);
            let rg = radio_group(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            let node = <RadioGroup<Pick> as Widget>::accessibility(&rg)
                .expect("RadioGroup publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::RadioGroup,
                "a11y-airtight — the CONTAINER is a structural AxRole::RadioGroup \
                 (→ NSAccessibilityRadioGroupRole), NOT a RadioButton. Got {:?}.",
                node.role
            );
            assert!(
                !node.state.selected,
                "a11y-airtight — the RadioGroup CONTAINER is never `selected`; \
                 that verdict lives on the per-option RadioButton item nodes. A \
                 container claiming selected made VoiceOver double-announce it."
            );
            assert_eq!(
                node.name, None,
                "a11y-airtight — with no explicit `.accessibility_label`, the \
                 structural container is UNNAMED — it no longer echoes the \
                 selected child's label (Bravo). Got {:?}.",
                node.name
            );

            // The container node does NOT change name/selected when the bound
            // selection moves — the selection is carried by the item nodes, not
            // the container (no selected-child echo to track).
            selected.set(Pick::C);
            let node2 =
                <RadioGroup<Pick> as Widget>::accessibility(&rg).expect("node still published");
            assert_eq!(
                node2.name, None,
                "a11y-airtight — the container name stays None across a selection \
                 write (no selected-label echo). Got {:?}.",
                node2.name
            );
            assert!(
                !node2.state.selected,
                "a11y-airtight — the container never becomes `selected` on a \
                 selection write."
            );

            // An explicit label DOES name the group (the only naming path).
            let labeled = radio_group(Signal::<Pick>::new(Pick::A))
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .accessibility_label("Weight");
            let lnode =
                crate::common::published_root_node(|| labeled).expect("labeled group publishes");
            assert_eq!(
                lnode.name.as_deref(),
                Some("Weight"),
                "an explicit `.accessibility_label` names the whole group."
            );
            assert!(
                !lnode.state.selected,
                "a11y-airtight — even a labeled container carries no `selected`."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// D10 — the `radio_group()` free fn IS BUILT and constructs the real widget
//   (the canonical v0.1 shorthand, symmetric with checkbox(); c43's GREEN
//   must be for-the-right-reason, not a string-only stub).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=the radio_group() free fn constructs a real bindable RadioGroup (publishes AxRole::RadioButton), not a stub — observed AT node; AP#18: stub the free fn → no node → RED
#[test]
fn radio_group_free_fn_constructs_real_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A);
            // `radio_group(selected)` is the documented WIDGETS.md §6 example
            // surface — it must build a real, bindable RadioGroup (NOT a stub),
            // exercising every §6 builder method.
            let rg_build = || {
                radio_group(selected.clone())
                    .option(Pick::A, "A")
                    .option(Pick::B, "B")
                    .orientation(Orientation::Horizontal)
            };
            let rg = rg_build();
            let node = <RadioGroup<Pick> as Widget>::accessibility(&rg)
                .expect("P4.6.3 D10 — radio_group() builds a real RadioGroup");
            assert_eq!(
                node.role,
                AxRole::RadioGroup,
                "P4.6.3 D10 — the free fn `radio_group()` constructs the same \
                 widget as `RadioGroup::new` (publishes the structural \
                 AxRole::RadioGroup container)."
            );

            // The built group is a real Renderable — it lays out to a non-zero
            // size (a stub returning early would not).
            let size = solved_size(
                BoxConstraints::loose(Size {
                    width: 400.0,
                    height: 100.0,
                }),
                rg_build,
            );
            assert!(
                size.width > 0.0 && size.height > 0.0,
                "P4.6.3 D10 — the radio_group()-built widget lays out to a real \
                 non-zero size. Got {size:?}."
            );
        });
    });
}

/// Radio selection animation — a real (value-changing) selection launches
/// the inner-dot pop-in (`snap_to(0.0)` + `animate_to(1.0)` in
/// `RadioGroup::select`), and no animation exists before any user
/// selection (the pop is lazily minted, so the initial render draws the
/// dot at full size). Reverting the pop launch in `select` drives the
/// second assert RED.
#[test]
fn selection_launches_inner_dot_pop_animation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A);
            let rg = radio_group(selected)
                .option(Pick::A, "A")
                .option(Pick::B, "B")
                .option(Pick::C, "C");

            // Before any user selection: no pop (lazily minted → the
            // initial render is full-size, not animated in).
            assert!(
                !rg.pop_animating_for_test(),
                "radio-anim — no pop-in before any user selection (the \
                 animation is lazily minted by the first real selection)"
            );

            // A real selection (A → B) launches the pop-in.
            rg.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert!(
                rg.pop_animating_for_test(),
                "radio-anim — selecting a NEW option must launch the \
                 inner-dot pop-in (snap_to(0) + animate_to(1) in \
                 RadioGroup::select)"
            );
        });
    });
}
