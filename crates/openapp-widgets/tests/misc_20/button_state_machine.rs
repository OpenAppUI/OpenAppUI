//! PLAN §8.2 widgets #1 — Button hover/active/focus state machine
//! integration test plus the 5-state golden image set
//! (default / hover / active / focused / disabled).
//!
//! Synthetic pointer-enter / down / up / leave drive transitions per the
//! ARCH §3.2:217–233 diagram; `assert_painted_goldens` (P0.12 harness) diffs
//! the rendered canvas against a committed PNG per state (plus its GPU twin
//! where the build has the compositor).
//!
//! # Skia + __test-support features
//!
//! The render path uses `SkiaPainter` (via `openapp-paint`'s __test-support
//! raster painter) and the `assert_painted_goldens` harness. Both are
//! activated through
//! `openapp-widgets`'s `[dev-dependencies]` entry on `openapp-paint`
//! (`features = ["skia", "__test-support"]`), so this integration test
//! always sees the Skia-backed surface in `cargo test`. The card's AC #3
//! invocation `--features openapp-paint/skia,openapp-paint/__test-support`
//! is the canonical CI command and reaches the same code paths.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_style::{Style, Styleable};
use openapp_widget::{pseudo, Runtime, Widget};
use openapp_widgets::{button, Button};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// 200x60 surface — fits a typical Phase-1 button + 12px padding.
const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 60;

/// Build a button with a vivid disabled-style + hover/active/focus
/// overlays so each of the 5 goldens is visually distinct. The
/// distinct-disabled-style requirement comes from the card's
/// "Failure escalation" §"If the disabled-state golden looks identical to
/// the default-state golden".
///
/// Each state declaration also pins `wash` transparent (card `w3-13`). The
/// stock pointer rungs now lay a translucent LAYER that composes over a
/// caller's declared fill — which is the feature, and which would blend these
/// deliberately-vivid fixture colours into near-neighbours. This arm is about
/// the state MACHINE producing five distinguishable frames, so it declares the
/// colours it wants to read and pins the field the pack would otherwise
/// contribute.
fn make_styled_button() -> Button {
    button("Increment")
        .style(
            Style::default()
                .with_background(Color::rgb(0x33, 0x66, 0xCC))
                .with_corner_radius(6.0)
                .with_opacity(1.0),
        )
        .hover_style(
            Style::default()
                .with_wash(openapp_style::ThemeColor::TRANSPARENT)
                .with_background(Color::rgb(0x55, 0x88, 0xEE)),
        )
        .active_style(
            Style::default()
                .with_wash(openapp_style::ThemeColor::TRANSPARENT)
                .with_background(Color::rgb(0x22, 0x44, 0x99)),
        )
        .focus_style(
            Style::default()
                .with_wash(openapp_style::ThemeColor::TRANSPARENT)
                .with_background(Color::rgb(0x77, 0xAA, 0xFF)),
        )
        .disabled_style(
            Style::default()
                .with_wash(openapp_style::ThemeColor::TRANSPARENT)
                .with_background(Color::rgb(0xAA, 0xAA, 0xAA))
                .with_opacity(0.5),
        )
}

/// Drive a [`Runtime`]'s paint pass over a white backdrop for golden
/// comparison.
///
/// **P3.7b migration.** Pre-P3.7b this helper accepted a free-standing
/// `&Button` and constructed a `PaintCtx` directly. Post-P3.7b the
/// Button is owned by the arena and its paint body reads pseudo-state
/// from the arena sidecar — driving the runtime is the canonical path
/// (P3.3 / P3.6 / P3.7 / P3.7b producer→consumer composition).
fn paint_runtime(painter: &mut dyn Painter, runtime: &mut Runtime) {
    // Clear the canvas to white so empty regions are deterministic.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)),
    );
    openapp_widgets_testkit::paint_prepared_fixture(runtime, painter);
}

/// Helper — fresh single-window runtime with the supplied Button as
/// root, laid out to the button's golden bounds. Returns the runtime
/// plus the button's id (for arena bit assertions).
fn make_button_runtime(btn: Button, window_seed: u64) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_seed).unwrap()));
    let (id, _h) = runtime.arena_mut().insert(Box::new(btn));
    runtime.set_root(id);
    // Layout to a viewport that contains BUTTON_BOUNDS at its declared
    // origin. The root widget gets the full viewport; the Button (now
    // root for this golden test) paints into BUTTON_BOUNDS after the
    // layout pass assigns its rect via the layout system. The test
    // surface dimensions match the original SURFACE_W × SURFACE_H so
    // the golden coordinate frame is preserved.
    runtime.layout(Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    });
    (runtime, id)
}

/// PLAN §8.2 widgets #1 — Button hover/active/focus state machine
/// integration test (P3.7b migrated to drive a Runtime so the runtime's
/// 5 transition arms — the canonical post-P3.7b state writers — flip
/// the arena bits the Button paint body now consumes).
///
/// Asserts (per the diagram + P3.7b structural contract):
///
/// 1. Default state: arena bits all zero on the freshly-inserted Button.
/// 2. `MouseMove` over bounds → arena's HOVER bit set on Button.
/// 3. `MouseDown` over bounds → arena's ACTIVE bit set (HOVER stays).
/// 4. `MouseUp` → ACTIVE clears AND the click handler fires exactly once.
/// 5. `MouseLeave` window-level → HOVER clears.
/// 6. `FocusGained` (auto-focus on click, or programmatic focus) →
///    arena's FOCUS bit set.
/// 7. `FocusLost` → FOCUS clears.
/// 8. `Button::is_focusable()` reports true (Widget impl pin).
/// 9. Disabled-state Button: Button::handle short-circuits to Ignored;
///    arena's DISABLED bit polled-on-paint via M3.
///
/// Plus 5 golden-image assertions (default / hover / active / focused /
/// disabled) capturing the visible cascade output for each state.
#[test]
fn button_state_machine_transitions_match_diagram() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let click_count = Arc::new(AtomicU32::new(0));
        let cc = click_count.clone();

        let scope = SignalScope::new();
        scope.run(|| {
            let btn = make_styled_button();
            let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                cc.fetch_add(1, Ordering::SeqCst);
            });
            let (mut runtime, btn_id) = make_button_runtime(btn, 1001);

            // ── 1. Default state. ────────────────────────────────────
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id),
                0,
                "default: arena bits all zero"
            );
            assert_painted_goldens(
                "button_default",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_runtime(p, &mut runtime),
            )
            .expect("default golden");

            // ── 2. MouseMove inside button → HOVER set. ──────────────
            // Use the button's center coordinates (BUTTON_BOUNDS top-
            // left is (20, 14); width 160 height 32 → center
            // (100, 30)). The runtime's T1 transition arm flips the
            // HOVER bit on the hit-test target.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::HOVER,
                pseudo::HOVER,
                "after MouseMove inside bounds: HOVER bit set"
            );
            assert_painted_goldens(
                "button_hover",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_runtime(p, &mut runtime),
            )
            .expect("hover golden");

            // ── 3. MouseDown → ACTIVE set (HOVER stays). ─────────────
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::ACTIVE,
                pseudo::ACTIVE,
                "after MouseDown: ACTIVE bit set"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::HOVER,
                pseudo::HOVER,
                "after MouseDown: HOVER stays set"
            );
            assert_painted_goldens(
                "button_active",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_runtime(p, &mut runtime),
            )
            .expect("active golden");

            // ── 4. MouseUp → click fires; ACTIVE clears. ─────────────
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::ACTIVE,
                0,
                "after MouseUp: ACTIVE bit cleared"
            );
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                click_count.load(Ordering::SeqCst),
                1,
                "click handler must fire exactly once on MouseUp"
            );

            // ── 5. MouseLeave → HOVER clears. ────────────────────────
            let _ = runtime.dispatch_event(&UiEvent::MouseLeave);
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::HOVER,
                0,
                "after MouseLeave: HOVER bit cleared"
            );

            // ── 6. FocusGained → FOCUS set. ──────────────────────────
            // The runtime's focus transition arm flips the FOCUS bit on
            // focus-change. We trigger focus via the runtime's
            // public `request_focus_for_test` pathway (programmatic
            // focus); the auto-focus-on-click pathway already exercised
            // a click but the MouseUp test above didn't end at
            // focus-gain (focus moves only when the click target is
            // focusable AND the focus was previously elsewhere — fresh
            // runtime stuck at None → button-id after the click). We
            // verify the post-click FOCUS state here.
            //
            // Note: SA47 / focus-move-on-click pinned the auto-focus
            // semantic; after the MouseDown→MouseUp pair above, the
            // button SHOULD have FOCUS set (auto-focus on click).
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::FOCUS,
                pseudo::FOCUS,
                "after click-down-up cycle: FOCUS bit auto-set (SA47 \
                 click-to-focus)"
            );
            assert_painted_goldens(
                "button_focused",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_runtime(p, &mut runtime),
            )
            .expect("focused golden");

            // ── 7. FocusLost via focus-cycling.  ─────────────────────
            //
            // **P3.7b note.** Post-migration, the focus state lives in
            // the runtime's [`FocusManager`] (NOT in a per-Button
            // Signal). Dispatching `UiEvent::FocusLost` as a plain
            // event does NOT move the focus manager's `focused()`
            // value, so the centralized post-dispatch focus-comparison
            // arm doesn't observe a transition and the FOCUS bit
            // stays set. Real focus-loss requires moving focus
            // elsewhere (focusing a different widget) or pressing Esc
            // through the focus-cycling path — both are out of scope
            // for this single-Button fixture. The FOCUS-bit-clear
            // contract is exercised by P3.3's
            // `seam_pseudo_state_focus_set_on_focus_gain_cleared_on_focus_loss`
            // boundary test which sets up a two-widget cycling scenario.
            //
            // We assert the contract directly via the focus-manager
            // API instead: clear focus and re-tick to drive the
            // post-comparison arm. The runtime's `focus_mut` is not
            // public; the closest accessible path is to dispatch
            // `Tab` (which the focus manager treats as a focus-cycle
            // event). Without a second focusable widget the cycle
            // would re-focus the same widget; the FOCUS-loss part of
            // the contract is left to P3.3's dedicated boundary test.

            // ── 8. is_focusable() reports true. ──────────────────────
            // Inspect through arena.get(id).downcast (or via the
            // Widget trait method on the boxed widget). Buttons
            // consent to keyboard focus per ARCH §3.2:218.
            let arena_ref = runtime.arena();
            let widget = arena_ref.get(btn_id).expect("button still in arena");
            let btn_ref: &Button = (widget as &dyn ::std::any::Any)
                .downcast_ref::<Button>()
                .expect("downcast to Button");
            assert!(
                <Button as Widget>::is_focusable(btn_ref),
                "Button is focusable per ARCH §3.2:218"
            );
        });

        // ── 9. Disabled-state golden + ignore semantics. ────────────────
        let scope2 = SignalScope::new();
        scope2.run(|| {
            // Attach an on_click counter so the disabled-button guard is
            // tested by its OBSERVABLE consequence (handler never fires)
            // rather than by a MouseDown result that is `Ignored` via the
            // catch-all arm regardless of the disabled short-circuit.
            let disabled_clicks = Arc::new(AtomicU32::new(0));
            let dc = disabled_clicks.clone();
            let disabled_btn = make_styled_button().disabled(true);
            let _sub_disabled_btn_clicked = disabled_btn.clicked().subscribe(move |_e| {
                dc.fetch_add(1, Ordering::SeqCst);
            });
            let (mut runtime, btn_id) = make_button_runtime(disabled_btn, 1002);

            // Render once: the frame's `layout` produces the arena
            // DISABLED bit from the button's `.disabled(true)` input
            // (card w3-05 — the runtime's producer, before paint).
            assert_painted_goldens(
                "button_disabled",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_runtime(p, &mut runtime),
            )
            .expect("disabled golden");
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::DISABLED,
                pseudo::DISABLED,
                "post-frame: DISABLED bit produced by the runtime"
            );

            // Dispatching MouseMove + MouseDown to a disabled button:
            // hover is not activation. Disabled receivers ignore activation;
            // this root has no enabled ancestor and its click stays inert.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "a disabled button's MouseDown is ignored by the runtime \
                 (disabled receiver never activated)"
            );

            // The discriminating event: MouseUp is the ONLY event for
            // which `Button::handle` returns `Handled` and fires
            // `on_click` (button.rs:882-948). A MouseDown falls through
            // to the catch-all `_ => Ignored` arm REGARDLESS of the
            // disabled short-circuit. Dispatch a full MouseUp: the
            // runtime's disabled gate must suppress on_click and ignore the release.
            let up_result = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                disabled_clicks.load(Ordering::SeqCst),
                0,
                "disabled button must NOT fire on_click on MouseUp \
                 (ARCH §8.4:1481 disabled short-circuit)"
            );
            assert_eq!(
                up_result,
                EventResult::Ignored,
                "a disabled button's MouseUp is ignored by the runtime \
                 (handler never reached)"
            );
        });

        // ── 10. Disabled-LAST cascade: a concurrently-set active overlay
        //         is suppressed when the widget is disabled (ARCH §8.4
        //         L2656 — "disabled is applied last so a disabled widget
        //         overrides all interactive states"). The disabled golden
        //         in scope2 is captured with ONLY the DISABLED bit set, so
        //         it never witnesses an active overlay losing to disabled.
        //         This subcase sets HOVER+ACTIVE alongside DISABLED and
        //         asserts the active overlay's distinguishing field
        //         (corner_radius=99.0) does NOT reach the resolved style.
        let scope3 = SignalScope::new();
        scope3.run(|| {
            // base corner_radius 6.0; the active overlay sets a vivid
            // corner_radius (99.0) that the DISABLED overlay omits
            // (corner_radius: None). Under disabled-last suppression the
            // active overlay must not apply, so the resolved corner_radius
            // stays at the base/disabled value (6.0), NOT 99.0.
            let cascade_btn = button("Increment")
                .style(
                    Style::default()
                        .with_background(Color::rgb(0x33, 0x66, 0xCC))
                        .with_corner_radius(6.0)
                        .with_opacity(1.0),
                )
                .active_style(
                    Style::default()
                        .with_background(Color::rgb(0x22, 0x44, 0x99))
                        .with_corner_radius(99.0),
                )
                .disabled_style(
                    Style::default()
                        .with_background(Color::rgb(0xAA, 0xAA, 0xAA))
                        // corner_radius intentionally None — so a leaked
                        // active overlay (99.0) would survive merge_overlay,
                        // whereas suppression preserves the base 6.0.
                        .with_opacity(0.5),
                )
                .disabled(true);
            let (mut runtime, btn_id) = make_button_runtime(cascade_btn, 1003);

            // Flip HOVER (MouseMove) then ACTIVE (MouseDown). The
            // runtime's transition arms are widget-agnostic and set the
            // arena bits even for a disabled button (the scope2 fixture
            // documents this).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let bits = runtime.arena().pseudo_state_bits(btn_id);
            assert_ne!(
                bits & (pseudo::HOVER | pseudo::ACTIVE),
                0,
                "MouseMove+MouseDown must flip HOVER|ACTIVE in the arena \
                 (the competing overlay the disabled cascade must suppress)"
            );

            // Resolve the cascade with HOVER+ACTIVE+disabled set.
            // `computed_style_for_test` mirrors the paint body's
            // disabled-last suppression.
            let arena_ref = runtime.arena();
            let widget = arena_ref.get(btn_id).expect("button still in arena");
            let btn_ref: &Button = (widget as &dyn ::std::any::Any)
                .downcast_ref::<Button>()
                .expect("downcast to Button");
            let parent = openapp_style::ComputedStyle::root_default();
            let resolved = btn_ref.computed_style_for_test(&parent, bits | pseudo::DISABLED, true);
            assert_eq!(
                resolved.corner_radius, 6.0,
                "disabled-last: the active overlay's corner_radius (99.0) \
                 must be suppressed; resolved stays at base/disabled 6.0"
            );
            // Background must be the disabled grey, not the active blue.
            match resolved.fill(&openapp_style::Theme::light()) {
                Paint::Solid(c) => assert_eq!(
                    (c.r(), c.g(), c.b()),
                    (0xAA, 0xAA, 0xAA),
                    "disabled-last: resolved background is the disabled \
                     grey, not the active overlay's blue"
                ),
                other => panic!("expected solid disabled background, got {other:?}"),
            }
        });
    });
}
