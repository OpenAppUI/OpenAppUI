//! **Picker popup anchor-target witnesses — Dropdown + Combobox.**
//!
//! The runtime's popup overlay pass resolves DIRECTIONAL anchors
//! (`PopupAnchor::Below`/`Above`/…) against the popup's `anchor_target`
//! widget's committed bounds; with NO target it falls back to a zero-size
//! rect at the VIEWPORT ORIGIN (`crates/openapp-widget/src/runtime.rs`,
//! overlay pass anchor resolution — "Falls back to the viewport origin if
//! no target is set / resolvable"). Rather than make each trigger widget
//! cache its own id and bind `popup.anchor_target(id)` (a forgettable trio
//! that shipped BROKEN on ColorWell / DatePicker / Breadcrumb),
//! `EventCtx::mount_popup` DEFAULTS a directional popup's `anchor_target` to
//! the widget currently in `handle` (this dispatch's recipient —
//! `dispatch::invoke_handle` sets `EventCtx::recipient_id`). So a picker's
//! dropdown drops below its own trigger with ZERO per-widget plumbing:
//! `Dropdown::build_dropdown_popup` / `Combobox::build_dropdown_popup` (and
//! `DatePicker::build_calendar_popup` / `ColorWell::build_picker_popup`) all
//! build `Popup::new(body).anchor(PopupAnchor::below())` and never touch
//! `anchor_target`. (The core-mechanism witness for the auto-anchor + the
//! `AtPoint`-not-overridden guard lives in
//! `behav_popup_auto_anchor_to_mounter.rs`; ColorWell's pixel+rect placement
//! gate lives in `behav_color_well_popup_anchor_placement.rs`. DatePicker uses
//! the identical mount path and is fixed by the same default, but its calendar
//! body's ICU locale-data dependency makes a dedicated pixel gate flaky in the
//! headless harness, so it is covered by construction here.)
//!
//! Each test mounts the picker inside a column BELOW a 100-tall filler —
//! the realistic form shape, giving the trigger a NON-origin committed
//! rect — opens the popup through the REAL production path (a primary
//! click dispatched through `Runtime::dispatch_event` into the widget's
//! own MouseDown arm → `ctx.mount_popup`), paints so the overlay pass
//! resolves the anchor, and asserts the popup's resolved rect (the
//! `WidgetBounds` sidecar entry the overlay pass commits, read via the
//! `__test-support` accessor — the `redx_g12_scrolled_popup_anchor.rs`
//! idiom) sits BELOW the trigger's committed bottom, not at the viewport
//! origin.
//!
//! # AP#18 revert-replay arm
//!
//! Neutralizing the auto-anchor default in `EventCtx::mount_popup` (skip
//! `popup.anchor_target_id() = Some(recipient_id)`) drives BOTH witnesses RED —
//! each overlay pass falls back to the viewport origin and the resolved rect's
//! y collapses from trigger-bottom (128) to 0.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_picker_popup_anchor_target
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, combobox, container, dropdown, Container, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Shared scene geometry ──────────────────────────────────────────────────
// Root column fills the window; a 100-tall filler sits ABOVE the picker so
// the trigger's committed rect is genuinely non-origin (y == FILLER_H) — the
// discriminator between "anchored below the trigger" and the viewport-origin
// fallback.
const VIEWPORT: Size = Size {
    width: 320.0,
    height: 400.0,
};
const FILLER_H: f32 = 100.0;
// Both pickers' closed chrome is 28 tall (`dropdown.rs` TRIGGER_HEIGHT /
// `combobox.rs` INPUT_HEIGHT), so the correct Below-anchored popup top is
// FILLER_H + 28 == 128 on both paths.
const TRIGGER_H: f32 = 28.0;

/// A fixed-size solid Container filler (the `redx_g12` `box_of` idiom).
fn filler() -> Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(FILLER_H))
        .background(Paint::Solid(Color::rgba(0x20, 0x80, 0x30, 0xFF)))
}

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a deliberately-leaked `SignalScope` (the
/// `behav_p62_dropdown_behavioral.rs` helper) so paint bodies reading the
/// prefs signal have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// One layout + paint pass (commits trigger bounds into the sidecar AND,
/// for a popup on the stack, runs the overlay anchor resolution).
fn frame(rt: &mut Runtime) {
    rt.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// Mount `column[ filler, picker ]` and warm one frame. The tree is built
/// INSIDE the runtime's ambient build scope (`rt.scope_run`) per the phase7.3
/// session-only construction contract (ADR §3.1) — a bare `column().child(..)`
/// outside a session panics ("adopted a child OUTSIDE a build session").
fn mount(seed: u64, picker: impl Widget + 'static) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = rt.scope_run(|| column().gap(0.0).child(filler()).child(picker));
    let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);
    // Warmup: commit the trigger's bounds (paint caches the hit-test rect)
    // before the opening click.
    frame(&mut rt);
    rt
}

/// Recover the picker trigger's id and committed rect: the `widget`-typed
/// node, TRIGGER_H tall at y == FILLER_H (the filler is 100 tall at y 0; the
/// column root spans the viewport). Read BEFORE the popup mounts so the
/// overlay pass's popup-rect insert can't alias it.
fn trigger_rect(
    rt: &Runtime,
    widget: &str,
) -> (
    openapp_geo::WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    rt.find(openapp_platform::query::Query::type_name(widget))
        .into_iter()
        .filter_map(|id| Some((id, rt.bounds_for_test_support().get(id)?)))
        .find(|(_, r)| {
            (r.size.height - TRIGGER_H).abs() < 0.5 && (r.origin.y - FILLER_H).abs() < 0.5
        })
        .expect(
            "fixture: the picker trigger's committed rect (28 tall at y == 100) \
             must be in the sidecar after the warmup paint",
        )
}

/// Open the mounted picker via a production click on the trigger, resolve
/// the popup through one overlay paint, and assert the resolved rect sits
/// below the trigger — the shared body of both witnesses. "Below" is past
/// the trigger's armed ink reach (`paint_overflow().bottom`, its focus ring —
/// card `w3-37`: no popup covers its trigger's ring).
fn assert_popup_anchors_below_trigger(rt: &mut Runtime, widget: &str) {
    let (trigger_id, trigger) = trigger_rect(rt, widget);
    let reach = rt
        .arena()
        .get(trigger_id)
        .expect("the trigger is in the arena")
        .paint_overflow()
        .bottom;
    let trigger_bottom = trigger.origin.y + trigger.size.height + reach;

    // Non-vacuity: the trigger is genuinely NON-origin, so below-the-trigger
    // and the viewport-origin fallback are ~128px apart — passing requires
    // the mount-path auto-anchor, not a coincidence.
    assert!(
        trigger_bottom > 1.0 && trigger.origin.y > 1.0,
        "{widget} fixture non-vacuity: the trigger must sit below the filler \
         (committed y ≈ {FILLER_H}); got {trigger:?}",
    );

    {
        let __w606_input_0 = &mut *rt;
        let __w606_input_1 = openapp_geo::space::Point::new(
            trigger.origin.x + 20.0,
            trigger.origin.y + TRIGGER_H / 2.0,
        );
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
        rt.popup_stack_depth(),
        1,
        "{widget} fixture: a primary click on the closed trigger must mount \
         its dropdown popup on the LIVE runtime overlay stack (depth 0 → 1)",
    );
    let popup_id = rt
        .popup_stack_topmost_id()
        .expect("fixture: topmost popup id present at depth 1");

    // Paint so the overlay pass resolves the anchor + commits the rect.
    frame(rt);

    let resolved = rt
        .bounds_for_test_support()
        .get(popup_id.widget_id())
        .expect("the overlay pass must commit the popup's resolved rect");

    assert!(
        (resolved.origin.y - trigger_bottom).abs() < 1.0,
        "{widget} (mount-path auto-anchor): the Below-anchored popup must \
         resolve at the trigger's committed BOTTOM past its ring reach \
         (y ≈ {trigger_bottom}); got \
         resolved.origin.y = {}. The popup factory binds NO `anchor_target`; \
         `EventCtx::mount_popup` must default it to the mounting widget \
         (`EventCtx::recipient_id`). Neutralizing that default re-REDs this — \
         the overlay pass falls back to a zero rect at the VIEWPORT ORIGIN and \
         the popup paints at (0,0) over the window instead of below its trigger.",
        resolved.origin.y,
    );
    assert!(
        (resolved.origin.x - trigger.origin.x).abs() < 1.0,
        "{widget}: a Below anchor keeps x == trigger.x ({}); got {}",
        trigger.origin.x,
        resolved.origin.x,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Dropdown — the §12 picker. GREEN via the mount-path auto-anchor (its
// `build_dropdown_popup` binds no `anchor_target`).
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

#[test]
fn dropdown_popup_anchors_below_offset_trigger() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::new(Pick::A);
                let dd = dropdown(selected)
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Beta")
                    .option(Pick::C, "Gamma");
                let mut rt = mount(0xD0_0D_A0_01, dd);
                assert_popup_anchors_below_trigger(&mut rt, "Dropdown");
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Combobox — the §41 picker. GREEN via the mount-path auto-anchor.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn combobox_popup_anchors_below_offset_input() {
    on_main(|| {
        // Card CB-combobox-embed-textfield: the combobox dropdown now embeds a
        // real search `TextField` that allocates its live `Caret` from the
        // text-model registry at `insert_dyn` when the dropdown mounts.
        openapp_text::caret::install_default_text_model_registry_factory();
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let text = Signal::new(String::new());
                let options: Signal<Vec<String>> = Signal::new(vec![
                    "Alpha".to_string(),
                    "Beta".to_string(),
                    "Gamma".to_string(),
                ]);
                let cb = combobox(text)
                    .options(options)
                    .option_label(|s: &String| s.clone());
                let mut rt = mount(0xD0_0D_A0_02, cb);
                assert_popup_anchors_below_trigger(&mut rt, "Combobox");
            });
        });
    });
}

// DatePicker + Breadcrumb are the other previously-broken directional-popup
// pickers the auto-anchor fixes (both build `Below` popups with no
// `anchor_target`, verified in `date_picker.rs` / `breadcrumb.rs`). DatePicker
// is not exercised here because its calendar body needs ICU locale data the
// headless harness does not deterministically provide (`Missing data for
// identifier … Gregorian`), which breaks the calendar mount before the anchor
// resolves — a pre-existing locale-provisioning issue orthogonal to the
// anchor. Both are covered by construction (the shared mount-path default).
