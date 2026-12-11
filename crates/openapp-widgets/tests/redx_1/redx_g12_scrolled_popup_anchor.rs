//! **G12 event-space re-contract — POPUP witnesses (W6 RED + G2 GREEN guard).**
//!
//! Single source of truth: `DESIGN_EVENT_SPACE.md` §"Witness plan". This file
//! carries the two POPUP-anchor witnesses of the campaign:
//!
//!   • **W6 (RED at HEAD)** — a picker's popup anchored to a trigger that sits
//!     inside a vertically-scrolled [`openapp_widgets::ScrollArea`] must resolve
//!     its rect at the trigger's ON-SCREEN position (the committed content-space
//!     bounds mapped through the enclosing scroll offset), NOT the offset-free
//!     committed bounds. At HEAD the popup overlay pass reads RAW committed
//!     bounds (`crates/openapp-widget/src/runtime.rs:11456-11462`,
//!     `self.bounds.get(tid)`) and never maps them through
//!     `Runtime::map_content_rect_to_window` (`runtime.rs:4887`), so the resolved
//!     rect is wrong by EXACTLY the accumulated scroll offset. This witness lands
//!     un-`#[ignore]`'d RED; the popup-anchor card (Card 2) greens it by mapping
//!     `target_bounds` through `map_content_rect_to_window` before
//!     `resolve_anchor`.
//!
//!   • **G2 (GREEN guard — must PASS at HEAD and STAY green)** — a right-click on
//!     a `TextField` inside a SCROLLED ScrollArea mounts its context-menu popup
//!     AT THE CLICKED WINDOW POINT: the menu's `PopupAnchor::AtPoint` resolves to
//!     the clicked *screen* point, NOT the content-space point (screen + scroll
//!     offset). This is GREEN at HEAD because the dispatched pointer `pos` is
//!     still window-space today (`dispatch::dispatch` hands `Widget::handle` an
//!     UNTRANSLATED window-space pos), so `handle_right_click` mints
//!     `AtPoint(window_pos)`. It is the anti-regression pin for the Card-1
//!     escape-hatch sweep: the event-space re-contract (Card 1) rewrites the
//!     delivered pos into recipient-local content space; WITHOUT the `to_window`
//!     escape-hatch sweep of the `AtPoint`-minting sites the context menu would
//!     mount at the offset-shifted content point → this guard flips RED. The
//!     sweep restores it (`ctx.to_window(pos)`).
//!
//!     NOTE (per DESIGN §"House rules"): G2 going transiently RED is expected
//!     ONLY inside the Card-1 maker's own edit loop (re-contract landed, sweep
//!     not yet applied). It must be GREEN at every COMMIT boundary — an
//!     unswept re-contract at a commit boundary is a bug, not an acceptable
//!     intermediate state.
//!
//! # Why W6 mounts an explicit `anchor_target` popup (not a live `Dropdown`)
//!
//! The overlay-pass bug lives in the DIRECTIONAL-anchor path
//! (`runtime.rs:11456`): it reads the `anchor_target` widget's raw committed
//! bounds. The shipped `Dropdown`/`Combobox` popups (`dropdown.rs:641`,
//! `combobox.rs:938`) build `Popup::new(body).anchor(PopupAnchor::below())`
//! WITHOUT binding an `anchor_target`, so their popups fall back to the viewport
//! origin and never exercise the buggy read. To pin the overlay-pass mapping bug
//! precisely — and greenably by Card 2 alone — this witness reproduces the picker
//! scene faithfully (a real trigger leaf inside a real scrolled ScrollArea) and
//! mounts a `Popup` with an explicit `.anchor_target(trigger_id)` — the exact
//! directional-anchor shape the overlay pass resolves. (Binding the pickers'
//! popups to their triggers is a separate ergonomics gap, out of scope here.)
//!
//! # Reading the resolved popup rect
//!
//! The overlay paint pass writes each popup's resolved rect into the runtime's
//! `WidgetBounds` sidecar keyed by the popup widget id (`runtime.rs:11511`,
//! `self.bounds.insert(widget_id, bar_rect)`). We read it back through the
//! `#[cfg(feature = "__test-support")]` accessor
//! `Runtime::bounds_for_test_support().get(popup_id.widget_id())` — the same
//! surface the popup-anchor + dropdown-open tests use
//! (`crates/openapp-widget/tests/misc_6/popup_anchor_and_dismiss.rs`,
//! `crates/openapp-widgets/tests/behav_p62_dropdown_behavioral.rs`).
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=<worktree-local> \
//!   cargo nextest run -p openapp-widgets --features __test-support \
//!   --test redx_g12_scrolled_popup_anchor
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Sizable, Widget, WidgetId,
};
use openapp_widgets::{
    column, container, scroll_area, text_field_bound, Container, Dimension, ScrollController,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Shared scene geometry ──────────────────────────────────────────────────
// The ScrollArea is the runtime root, so it fills the window == viewport.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};

// Content column (gap 0): FILLER_TOP (200×100) / <picker trigger> / FILLER_BOT
// (200×400). Total content height comfortably exceeds the 300-tall viewport, so
// the fixture is genuinely scrollable.
const FILLER_TOP_H: f32 = 100.0;
const FILLER_BOT_H: f32 = 400.0;

// Known vertical scroll offset applied through the REAL controller. Chosen so
// the trigger stays fully on-screen after scrolling AND the popup fits below the
// trigger in BOTH the (buggy) offset-blind and the (correct) on-screen positions
// — no viewport flip/clamp on either path, so the RED gap is EXACTLY the offset.
const SCROLL_Y: f32 = 60.0;

// ── W6 trigger box (distinctive size so we can recover its arena id) ────────
// A plain fixed-size Container with a distinctive 123×31 footprint (neither
// filler is 123 wide) so `bounds_snapshot_for_test()` uniquely resolves its id.
const TRIGGER_W: f32 = 123.0;
const TRIGGER_H: f32 = 31.0;

// The popup body's own size (returned by its Renderable::layout). Short enough
// to fit below the trigger within the viewport in both positions.
const POPUP_W: f32 = 123.0;
const POPUP_H: f32 = 60.0;

/// A fixed-size solid Container used for the fillers + the picker trigger.
fn box_of(w: f32, h: f32, color: Color) -> Container {
    container()
        .width(Dimension::Px(w))
        .height(Dimension::Px(h))
        .background(Paint::Solid(color))
}

/// A minimal popup body leaf reporting a fixed size — the overlay pass measures
/// it via `Renderable::layout` and resolves its anchor against the trigger.
struct PopupLeaf {
    w: f32,
    h: f32,
}
impl Renderable for PopupLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PopupLeaf"
    }
}

/// One paint pass into a throwaway `MockPainter` (commits scroll offset into the
/// arena accounting AND, for a popup on the stack, runs the overlay anchor
/// resolution — `runtime.rs:11360+`).
fn paint(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

// ─────────────────────────────────────────────────────────────────────────
// W6 — RED at HEAD. A directional-anchor popup bound to a trigger inside a
//   vertically-scrolled ScrollArea must resolve its rect at the trigger's
//   ON-SCREEN position (committed bounds mapped through the scroll offset),
//   not the offset-free committed bounds. At HEAD the overlay pass reads raw
//   committed bounds → the resolved rect is wrong by exactly SCROLL_Y.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=RED-witness(popup-anchor card);
//   mechanism=Runtime paint overlay pass (runtime.rs:11456-11462) resolves a
//   directional PopupAnchor from the anchor_target's committed bounds. RED at
//   HEAD because it reads RAW content-space bounds instead of mapping through
//   map_content_rect_to_window (runtime.rs:4887). Card 2 greens it.
#[test]
fn scrolled_dropdown_popup_anchors_at_onscreen_trigger_position() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // phase7.3 session-only construction (ADR §3.1): built under a
            // pending-mode detached session (the tree is inserted into the
            // test's own runtime arena below).
            let root = openapp_widget::build_arena::paint_build(|| {
                let content = column()
                    .gap(0.0)
                    .child(box_of(
                        VIEWPORT.width,
                        FILLER_TOP_H,
                        Color::rgba(0x20, 0x80, 0x30, 0xFF),
                    ))
                    .child(box_of(
                        TRIGGER_W,
                        TRIGGER_H,
                        Color::rgba(0x30, 0x50, 0xE0, 0xFF),
                    ))
                    .child(box_of(
                        VIEWPORT.width,
                        FILLER_BOT_H,
                        Color::rgba(0xE0, 0x50, 0x30, 0xFF),
                    ));
                scroll_area(content).with_controller(controller)
            });

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6120006).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Warmup: layout + paint commit the viewport/content sizes (so the
            // controller's clamp is live) AND the trigger's committed bounds.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            // Recover the trigger's arena id + its committed (content-space)
            // bounds via the unique 123×31 footprint.
            let trigger_id: WidgetId = runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(_, r)| {
                    (r.size.width - TRIGGER_W).abs() < 0.5
                        && (r.size.height - TRIGGER_H).abs() < 0.5
                })
                .map(|(id, _)| id)
                .expect(
                    "W6 fixture: the 123×31 trigger box must have committed bounds \
                     in the sidecar after the warmup paint",
                );
            let trigger_bounds = runtime
                .bounds_for_test_support()
                .get(trigger_id)
                .expect("W6 fixture: trigger committed bounds present");

            // The trigger's committed bounds are OFFSET-FREE content space
            // (scroll children commit content-space rects, `shadow.rs`), so
            // the trigger sits at content y == FILLER_TOP_H regardless of scroll.
            assert!(
                (trigger_bounds.origin.y - FILLER_TOP_H).abs() < 0.5,
                "W6 fixture: the trigger's committed bounds are offset-free \
                 content space (content y ≈ {FILLER_TOP_H}); got {:?}",
                trigger_bounds,
            );

            // Advance the offset through the REAL public controller.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL_Y),
            );

            // Vacuity: the fixture is genuinely scrollable and the write landed.
            let cs = observer.content_size_signal().get();
            let vp = observer.viewport_size_signal().get();
            let max_y = (cs.height - vp.height).max(0.0);
            assert!(
                cs.height > vp.height + 1.0 && max_y >= SCROLL_Y - 0.5,
                "W6 vacuity: content must exceed viewport and admit SCROLL_Y={SCROLL_Y}; \
                 content {cs:?}, vp {vp:?}, max_y {max_y}",
            );
            let landed = observer.offset_signal().get();
            assert!(
                (landed.y - SCROLL_Y).abs() < 0.5,
                "W6 vacuity: scroll_to(y={SCROLL_Y}) must land offset.y≈{SCROLL_Y}; got {landed:?}",
            );

            // Commit the scrolled offset into the arena's scroll accounting so
            // the (post-fix) content→window map reads a live SCROLL_Y.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            // Mount a directional (Below) popup bound to the trigger — the exact
            // anchor shape the overlay pass resolves. No `finalize()` — the LIVE
            // runtime popup stack.
            let popup = Popup::new(PopupLeaf {
                w: POPUP_W,
                h: POPUP_H,
            })
            .anchor(PopupAnchor::below())
            .anchor_target(trigger_id);
            let popup_id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "W6 fixture: the anchor_target'd popup must be on the live stack",
            );

            // Paint so the overlay pass resolves the anchor against the current
            // committed bounds + scroll offset.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            // Read the resolved popup rect the overlay pass committed.
            let resolved = runtime
                .bounds_for_test_support()
                .get(popup_id.widget_id())
                .expect("W6: the overlay pass must commit the popup's resolved rect");

            // The CORRECT (post-fix) anchor: below the trigger's ON-SCREEN
            // position — committed bottom mapped through the scroll offset.
            let onscreen_bottom = trigger_bounds.origin.y + trigger_bounds.size.height - landed.y;
            // The offset-BLIND value the HEAD overlay pass produces (raw
            // committed bottom, no offset map).
            let offset_blind_bottom = trigger_bounds.origin.y + trigger_bounds.size.height;

            assert!(
                (resolved.origin.y - onscreen_bottom).abs() < 1.0,
                "W6 (popup-anchor card, RED at HEAD): a Below-anchored popup on a \
                 trigger inside a ScrollArea scrolled by {SCROLL_Y} must resolve at \
                 the trigger's ON-SCREEN bottom (content bottom − offset ≈ \
                 {onscreen_bottom}); got resolved.origin.y = {}. At HEAD the overlay \
                 pass (runtime.rs:11456-11462) reads RAW committed bounds and never \
                 maps them through map_content_rect_to_window (runtime.rs:4887), so \
                 it resolves at the offset-BLIND content bottom ({offset_blind_bottom}) \
                 — wrong by exactly the scroll offset {SCROLL_Y}. Card 2 greens this.",
                resolved.origin.y,
            );

            // Non-vacuity: the two candidate positions are genuinely distinct
            // (SCROLL_Y apart), so passing requires the on-screen mapping, not a
            // coincidence.
            assert!(
                (onscreen_bottom - offset_blind_bottom).abs() > SCROLL_Y - 0.5,
                "W6 non-vacuity: the on-screen anchor ({onscreen_bottom}) and the \
                 offset-blind anchor ({offset_blind_bottom}) must differ by ≈{SCROLL_Y} \
                 — otherwise the assertion could pass without the offset map",
            );

            // Horizontal axis is unaffected by the vertical scroll (off.x == 0),
            // so the popup's x must match the trigger's committed x on BOTH paths
            // — a correctness sanity that stays green either way.
            assert!(
                (resolved.origin.x - trigger_bounds.origin.x).abs() < 1.0,
                "W6: Below anchors keep x == target.x; got resolved.x = {} vs \
                 trigger.x = {}",
                resolved.origin.x,
                trigger_bounds.origin.x,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G2 — GREEN guard (must PASS at HEAD, STAY green through the campaign). A
//   right-click on a TextField inside a SCROLLED ScrollArea mounts its
//   context-menu popup AT THE CLICKED WINDOW POINT (PopupAnchor::AtPoint ==
//   the clicked screen point). GREEN at HEAD because the delivered pos is
//   window-space today; the Card-1 re-contract WITHOUT the escape-hatch sweep
//   would mount it at the offset-shifted content point → RED; the sweep
//   (ctx.to_window(pos)) restores it. Anti-regression pin for the escape hatch.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=GREEN-guard(escape-hatch anti-regression);
//   mechanism=TextField::handle_right_click → correction_menu::build_and_mount →
//   ContextMenuWidget::open_at mounts Popup<Menu> with PopupAnchor::AtPoint(pos)
//   (menu_widget.rs:1291). At HEAD pos is window-space (dispatch delivers
//   untranslated), so the resolved menu rect anchors at the clicked WINDOW y —
//   NOT the content y (window + scroll offset). An unswept Card-1 re-contract
//   flips this RED.
#[test]
fn scrolled_textfield_context_menu_mounts_at_clicked_window_point() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // TextField construction registers its model against the text-model
            // registry; install the real factory (else the Noop registry PANICS
            // in caret.rs). Mirrors the fb1 text-field tests.
            openapp_text::caret::install_default_text_model_registry_factory();

            // CM-5: under the default `PlatformNative` policy the right-click
            // ENQUEUES a native-NSMenu pop for the `WidgetApp::on_event`
            // driver — which this fixture (driving `Runtime` directly) never
            // runs, so nothing would reach the popup stack this test asserts
            // on. Pin the deterministic in-canvas route (the §23 harness
            // idiom, behav_s23_context_menu_builder_and_wrapper.rs).
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::context_menu::policy"])
                    .expect("reset after fixture teardown")
            };
            openapp_platform_services::set_context_menu_policy(
                openapp_platform::ContextMenuPolicy::InCanvas,
            )
            .expect("set InCanvas policy");

            let controller = ScrollController::new();
            let observer = controller.clone();

            // A real editable TextField (default context menu installed) between
            // two fillers, so it lands at content y == FILLER_TOP_H.
            let value = Signal::<String>::new("hello".to_string());

            // phase7.3 session-only construction (ADR §3.1): built under a
            // pending-mode detached session (inserted into the test's own
            // runtime arena below).
            let root = openapp_widget::build_arena::paint_build(|| {
                let field = text_field_bound(value).build();
                let content = column()
                    .gap(0.0)
                    .child(box_of(
                        VIEWPORT.width,
                        FILLER_TOP_H,
                        Color::rgba(0x20, 0x80, 0x30, 0xFF),
                    ))
                    .child(field)
                    .child(box_of(
                        VIEWPORT.width,
                        FILLER_BOT_H,
                        Color::rgba(0xE0, 0x50, 0x30, 0xFF),
                    ));
                scroll_area(content).with_controller(controller)
            });

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6120062).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Warmup: commit viewport/content sizes + the field's committed bounds.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            // Scroll down so the field's ON-SCREEN position differs from its
            // content-space position by the offset — the discriminator.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL_Y),
            );
            let landed = observer.offset_signal().get();
            assert!(
                (landed.y - SCROLL_Y).abs() < 0.5,
                "G2 vacuity: scroll_to(y={SCROLL_Y}) must land; got {landed:?}",
            );
            // Commit the offset into the hit-test / scroll accounting.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            // Right-click at an ON-SCREEN point squarely over the field. The
            // field is at content y {FILLER_TOP_H}..~; scrolled by {SCROLL_Y} its
            // top is at screen y {FILLER_TOP_H - SCROLL_Y} (= 40). Click 10px in
            // (screen y 50 → content y 110), x well inside the field.
            let click = Point::new(40.0, FILLER_TOP_H - SCROLL_Y + 10.0);
            let rclick = openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Right,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build();
            let _ = runtime.dispatch_event(&rclick);

            // The context menu must have mounted on the live stack (proves the
            // right-click routed through the scroll offset to the field and
            // reached `open_at` → `EventCtx::mount_popup`).
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "G2 fixture: the right-click must mount the TextField's context \
                 menu on the live popup stack (hit-test folds +off to route the \
                 window click to the scrolled field). Got depth {}.",
                runtime.popup_stack_depth(),
            );
            let menu_id = runtime
                .popup_stack_topmost_id()
                .expect("G2 fixture: topmost popup id present");

            // Paint so the overlay pass resolves the AtPoint anchor into the
            // sidecar rect.
            runtime.layout(VIEWPORT);
            paint(&mut runtime);

            let resolved = runtime
                .bounds_for_test_support()
                .get(menu_id.widget_id())
                .expect("G2: the overlay pass must commit the menu's resolved rect");

            // The scroll axis (y) is the discriminator: the clicked WINDOW y vs
            // the content y (window + offset). At HEAD the delivered pos is
            // window-space, so AtPoint == the clicked window point and the menu
            // resolves at the clicked window y.
            let content_y = click.y + landed.y;
            assert!(
                (resolved.origin.y - click.y).abs() < 1.0,
                "G2 (escape-hatch anti-regression, GREEN at HEAD): the context menu \
                 must mount at the CLICKED WINDOW point (AtPoint == window pos) — \
                 resolved.origin.y must be the clicked window y ({}), got {}. If it \
                 equals the CONTENT y ({content_y} = window + scroll offset), the \
                 Card-1 re-contract landed WITHOUT the ctx.to_window(pos) escape-hatch \
                 sweep of the AtPoint-minting site (correction_menu → open_at). The \
                 sweep restores window-space for AtPoint artifacts.",
                click.y,
                resolved.origin.y,
            );
            // Non-vacuity: the two candidate y values are SCROLL_Y apart, so the
            // guard genuinely discriminates window-space from content-space.
            assert!(
                (content_y - click.y).abs() > SCROLL_Y - 0.5,
                "G2 non-vacuity: the window y ({}) and content y ({content_y}) must \
                 differ by ≈{SCROLL_Y}",
                click.y,
            );
        });
    });
}
