//! **scroll-cleanup / ScrollbarMode — the per-mode scrollbar visibility GATE.**
//!
//! `ScrollArea::show_scrollbar(ScrollbarMode)` configures whether the 12px
//! right-edge auto-hide overlay is painted:
//!   - **`Auto`** (the DEFAULT — back-compat) = today's transient
//!     auto-hide-on-scroll-activity overlay: visible for ~2s after the last
//!     scroll (and while a thumb drag is active), then hidden by the autohide
//!     wake timer. A no-`.show_scrollbar()` build is BYTE-IDENTICAL to this.
//!   - **`Always`** = the overlay paints whenever the per-axis overflow gate
//!     passes, IGNORING the autohide window (it stays painted even after the
//!     autohide deadline has fired / `scrollbar_visible_until == None`).
//!   - **`Never`** = the overlay is NEVER painted, even immediately after build
//!     (when `Auto` WOULD paint, because build seeds a `now+2s` window).
//!
//! ## Why this witness is band-aid-immune
//!
//! It asserts on the REAL paint op-stream recorded through a `Painter` trait
//! object via the REAL overlay entry `Widget::paint_over_children` (the method
//! the arena's `paint_subtree` recursion calls — NOT `Renderable::paint`, which
//! draws nothing under the arena model). It does not read a getter / return-value
//! proxy. It locates the RIGHT-EDGE vertical strip geometry (a `fill_rrect` of
//! width ≈ `SCROLLBAR_WIDTH` at x ≈ `bounds.width - SCROLLBAR_WIDTH`), so an inert
//! `mode()` getter, a stored-but-unread field, or a "return-the-flag" stub cannot
//! satisfy the predicates — only the live gate in `paint_scrollbar_axis` does.
//!
//! The autohide-hidden state (`scrollbar_visible_until == None`) is driven
//! DETERMINISTICALLY through the PRODUCTION hide path (the autohide interval the
//! scroll arms, fired by `Runtime::advance_intervals_at` past its deadline — the
//! same path fix61's W-2 proves), NOT via a test-only setter. This exercises the
//! real production state machine and needs no new test hook.
//!
//! ## Arms
//!
//!   - **NEVER-at-build** — `.show_scrollbar(Never)`: ZERO right-edge strips even
//!     right after build (where `Auto` paints the seeded `now+2s` window).
//!   - **NEVER-after-scroll** — `.show_scrollbar(Never)`: still ZERO after a
//!     real scroll re-arms the `Auto` window (Never ignores the re-arm).
//!   - **NEVER-non-interactive** — `.show_scrollbar(Never)`: a left MouseDown in
//!     the right-edge 12px track column returns `Ignored`, does NOT enter the
//!     dragging state, and leaves the offset UNCHANGED — no phantom thumb grab.
//!     The hit-test is geometric (paint-independent), so a paint-only `Never`
//!     would false-green the visibility arms while still grabbing here; this arm
//!     pins the `handle`-side gate. A parallel `Auto` area driven through the
//!     IDENTICAL press IS Handled + moves the offset (the NEGATIVE CONTROL
//!     proving the press is inside the live track, so Never's no-op is the gate).
//!   - **ALWAYS-survives-expiry** — `.show_scrollbar(Always)`: after a scroll +
//!     a past-deadline `advance_intervals_at` FIRES the autohide
//!     (`visible_until == None`), the strip STILL paints. The distinguishing
//!     NEGATIVE CONTROL: a parallel `Auto` area driven through the IDENTICAL fire
//!     sequence paints ZERO — proving `Always != Auto`, not "≥1 because the
//!     window happened to be open".
//!   - **AUTO-default-back-compat** — `.show_scrollbar(Auto)` AND a no-call
//!     default build behave IDENTICALLY: visible right after build / after a
//!     scroll re-arm, hidden after the autohide fires. This is the no-regression
//!     leg — a fix that broke `Auto` REDs here.
//!   - **VACUITY guard** — every arm asserts the overflow precondition
//!     (content.height > viewport.height) so a 0-strip result is never a vacuous
//!     pass.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the PAINT gate in `paint_scrollbar_axis` (back to the bare
//! `is_dragging || deadline>now`, deleting the `match self.scrollbar_mode` arm):
//! the NEVER-at-build/after-scroll visibility arms re-RED (the build-seed window
//! now paints despite Never), ALWAYS re-REDs (after the timer fires
//! `visible_until=None` so the un-gated logic hides it → 0 strips, failing the
//! "Always still paints" assert; the Auto negative control then equals Always,
//! collapsing the distinguishing clause).
//!
//! Reverting the HANDLE gate (deleting the `interactive = scrollbar_mode != Never`
//! guard on the two thumb-drag-start blocks): the NEVER-non-interactive arm
//! re-REDs — the un-gated `handle` Handles the right-edge press, enters dragging,
//! and snaps the offset off 0, failing the `Ignored` + `is_dragging=false` +
//! unchanged-offset asserts. The negative control stays GREEN (Auto is always
//! interactive). This arm is INDEPENDENT of the paint gate, so a fix that
//! suppressed only paint cannot satisfy it.
//!
//! The AUTO arms STAY GREEN under either revert (Auto == the un-gated behavior on
//! both paths) — that is correct, it is the no-regression leg. Deleting
//! `fn show_scrollbar` / `enum ScrollbarMode` makes the witness fail to COMPILE
//! (a valid revert signal). Do NOT weaken, ignore, invert, or delete any arm to
//! pass.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{MouseButton, WindowId};
use openapp_widget::{EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{scroll_area, ScrollController, ScrollbarMode};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const AUTOHIDE: Duration = Duration::from_secs(2);
// Mirror of the private `scroll.rs` const — the right-edge vertical strip's
// thickness. The witness isolates the strip by this width + its x position.
const SCROLLBAR_WIDTH: f32 = 12.0;

// ─── Recording painter — captures each fill_rrect rect ──────────────────────

struct RectRecorder {
    rrects: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
}
impl RectRecorder {
    fn new() -> Self {
        Self { rrects: Vec::new() }
    }
}
impl openapp_paint::PainterSealForTest for RectRecorder {}
impl Painter for RectRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rrects.push(rect);
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// Content 1000 > viewport 100 ⇒ vertical overflow ⇒ the right-edge overlay
// shows (when the mode + autohide gate permit).
struct TallChild;
impl Renderable for TallChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}
impl Widget for TallChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 1000.0,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TallChild"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};
const BOUNDS: Rect = Rect {
    origin: Point::new(0.0, 0.0),
    size: VIEWPORT,
};

/// A ScrollArea (over `TallChild`, content 1000 > viewport 100, so the per-axis
/// overflow gate passes) with the given mode, MOUNTED — scoped, so its declared
/// bar's autohide interval lives in this runtime's timer registry — as the
/// root of its own runtime, laid out at `VIEWPORT` and painted once. `None` =
/// no `.show_scrollbar()` call (the DEFAULT build — must equal `Auto`).
///
/// w5-14c — the bar is the declared viewport's (the runtime paints it, owns its
/// visibility, and the thumb press reads its geometry), and a declaration
/// exists only for a mounted node, so the fixture mounts the area.
struct Mounted {
    rt: Runtime,
    controller: ScrollController,
}

fn area_with_mode(mode: Option<ScrollbarMode>) -> Mounted {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(9200);
    let raw = NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).expect("non-zero");
    let mut rt = Runtime::new(WindowId::from_raw(raw));
    let controller = ScrollController::new();
    let area = rt.scope_run(|| {
        let area = scroll_area(TallChild).with_controller(controller.clone());
        match mode {
            Some(m) => area.show_scrollbar(m),
            None => area,
        }
    });
    let (id, _) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    rt.layout(VIEWPORT);
    let mut painter = RectRecorder::new();
    rt.paint(&mut painter);
    Mounted { rt, controller }
}

/// Count the RIGHT-EDGE vertical scrollbar strips in the runtime's WHOLE
/// frame: `fill_rrect`s of width ≈ SCROLLBAR_WIDTH positioned at x ≈
/// `bounds.width - SCROLLBAR_WIDTH`. This isolates the Y-axis track + thumb
/// from any incidental fill and is robust to the thumb-vs-track distinction
/// (both are 12px-wide and share the right edge).
fn right_edge_strips(m: &mut Mounted) -> usize {
    let mut painter = RectRecorder::new();
    m.rt.mark_window_paint_dirty_for_test();
    m.rt.paint(&mut painter);
    let expected_x = BOUNDS.size.width - SCROLLBAR_WIDTH; // 188.0
    painter
        .rrects
        .iter()
        .filter(|r| {
            (r.size.width - SCROLLBAR_WIDTH).abs() < 0.5 && (r.origin.x - expected_x).abs() < 0.5
        })
        .count()
}

/// **w5-14a — one user wheel over the area.** The wheel is the runtime's
/// declared-viewport step: it moves the controller and bumps its
/// `user_scroll` generation (`conf_w514a` pins that step on the real
/// dispatcher); the declared bar's user-scroll watch re-arms it. Taken inside
/// the area's runtime scope, then flushed so the watch runs.
fn user_wheel_in_scope(m: &Mounted) {
    m.rt.scope_run(|| {
        m.controller
            .scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 40.0));
        m.controller.note_user_scroll();
    });
    openapp_signals::SignalRuntime::flush();
}

/// Fire the autohide timers of every area's runtime at `at`: `(any fired, _)`.
fn fire_at(areas: &[&Mounted], at: Instant) -> (bool, Option<Instant>) {
    let mut any = false;
    for m in areas {
        any |= m.rt.advance_intervals_at(at).0;
    }
    (any, None)
}

/// Shared vacuity guard: the fixture MUST overflow so a 0-strip result can never
/// be a vacuous pass (it is a real "the gate hid it", not "nothing to paint").
fn assert_overflows(ctrl: &ScrollController) {
    let content = ctrl.content_size_signal().get();
    assert!(
        content.height > VIEWPORT.height,
        "fixture precondition: content.height ({}) must exceed viewport.height \
         ({}) so the per-axis overflow gate passes — otherwise a 0-strip result \
         would be a VACUOUS pass.",
        content.height,
        VIEWPORT.height
    );
}

// ===========================================================================
// NEVER — no strip even right after build (where Auto WOULD paint the
// build-seeded now+2s window), and no strip after a scroll re-arm.
//
// RED at an un-gated HEAD / Always-default: the build-seed window paints ≥1
// right-edge strip despite Never. GREEN ⟺ the Never gate short-circuits paint.
// ===========================================================================
#[test]
fn never_paints_no_strip_even_when_auto_would() {
    on_main(|| {
        openapp_signals::SignalRuntime::flush();

        let mut area = area_with_mode(Some(ScrollbarMode::Never));
        let ctrl = area.controller.clone();
        assert_overflows(&ctrl);

        // Cross-check: an Auto control built identically DOES paint right now
        // (the build seeds visible_until = Some(now+2s)). This proves the t=0
        // window is genuinely "open" — so Never's 0 is the gate, not timing.
        let mut auto_ctl = area_with_mode(Some(ScrollbarMode::Auto));
        let _ca = auto_ctl.controller.clone();
        assert!(
            right_edge_strips(&mut auto_ctl) >= 1,
            "[NEVER] cross-check: an Auto-built control must paint the overlay \
             right after build (the now+2s window is open) — otherwise the \
             Never=0 assertion below would be vacuous."
        );

        // Never: ZERO strips right after build.
        let at_build = right_edge_strips(&mut area);
        assert_eq!(
            at_build,
            0,
            "[NEVER] .show_scrollbar(Never) must paint NO right-edge scrollbar \
             strip even immediately after build, where Auto paints {} strip(s). \
             Saw {at_build}.",
            right_edge_strips(&mut auto_ctl)
        );

        // Never: still ZERO after a real scroll re-arms the Auto window.
        user_wheel_in_scope(&area);
        openapp_signals::SignalRuntime::flush();
        let after_scroll = right_edge_strips(&mut area);
        assert_eq!(
            after_scroll, 0,
            "[NEVER] .show_scrollbar(Never) must STILL paint no strip after a \
             scroll re-arms the autohide window (Never ignores the re-arm). \
             Saw {after_scroll}."
        );
    });
}

// ===========================================================================
// NEVER is NON-INTERACTIVE — a left press in the right-edge 12px scrollbar
// track column must NOT begin a phantom thumb drag. The hit-test is geometric
// (paint-independent), so a paint-only `Never` would still grab here.
//
// RED at an un-gated `handle`: the press at {x:195,y:80} satisfies
// `content.height > bounds.height` && `track.contains(pos)`, sets
// is_dragging=true, snaps the offset (page-style click-to-scroll), and returns
// Handled — consuming a click the user expected to do nothing and scroll-jumping
// the content with no visible cause. GREEN ⟺ `handle` gates the drag-start on
// `scrollbar_mode != Never` → Ignored + unchanged offset.
//
// NEGATIVE CONTROL: an IDENTICAL press on a parallel `Auto` area (where the
// thumb IS interactive) DOES Handle + move the offset — proving the press
// geometry is genuinely inside the live track, so Never's no-op is the GATE,
// not a missed track.
// ===========================================================================
#[test]
fn never_is_non_interactive_no_phantom_thumb_grab() {
    on_main(|| {
        openapp_signals::SignalRuntime::flush();

        // --- Never: a right-edge press is a no-op. ---
        let mut never = area_with_mode(Some(ScrollbarMode::Never));
        let ctrl_n = never.controller.clone();
        assert_overflows(&ctrl_n);
        // b46801d00 moved ScrollArea's interaction bounds from the paint-stamped
        // `last_bounds` cell to the runtime-published `geometry_bounds` signal
        // (scroll.rs:1372 — `handle` reads `self.geometry_bounds.peek()`); a
        // detached fixture that only paints never binds it, so the right-edge
        // track hit-test compared the press against an empty (default) rect and
        // bubbled. Bind + prepare geometry the sanctioned way
        // (docs/geometry-implementation-report.md) so `handle` reads a real
        // committed rect. Assertions unchanged.
        // Seed last_bounds/viewport via the real paint body so `handle`'s
        // `self.last_bounds.get()` returns BOUNDS (200×100) and the right-edge
        // track geometry is live.
        assert_eq!(
            ctrl_n.offset_signal().get().y,
            0.0,
            "[NEVER-INERT] precondition: offset starts at 0."
        );

        let result = {
            let __w606_input_0 = &mut never;
            let __w606_input_1 = {
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(195.0, 80.0),
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                }
                .build()
            };
            let m: &mut Mounted = __w606_input_0;
            let event: UiEvent = __w606_input_1;

            m.rt.dispatch_event(&event)
        };
        assert!(
            matches!(result, EventResult::Ignored),
            "[NEVER-INERT] .show_scrollbar(Never) must IGNORE a left MouseDown in \
             the right-edge 12px track column (no thumb to grab) — got {result:?}. \
             A paint-only Never false-greens this because the drag hit-test is \
             geometric, not paint-driven."
        );
        assert!(
            !never.rt.thumb_dragging_for_test(),
            "[NEVER-INERT] a Never area must NOT enter the dragging state on a \
             right-edge press."
        );
        let after = ctrl_n.offset_signal().get().y;
        assert_eq!(
            after, 0.0,
            "[NEVER-INERT] the offset must stay 0 after a right-edge press under \
             Never — no phantom page-style scroll-jump. Saw {after}."
        );

        // --- Negative control: Auto Handles the IDENTICAL press + moves. ---
        let mut auto = area_with_mode(Some(ScrollbarMode::Auto));
        let ctrl_a = auto.controller.clone();
        assert_overflows(&ctrl_a);
        let auto_result = {
            let __w606_input_0 = &mut auto;
            let __w606_input_1 = {
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(195.0, 80.0),
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                    click_count: 1,
                }
                .build()
            };
            let m: &mut Mounted = __w606_input_0;
            let event: UiEvent = __w606_input_1;

            m.rt.dispatch_event(&event)
        };
        assert!(
            matches!(auto_result, EventResult::Handled),
            "[NEVER-INERT] negative control: the IDENTICAL press on an Auto area \
             (interactive thumb) must be Handled — got {auto_result:?}. This proves \
             {{x:195,y:80}} is genuinely inside the live track, so Never's Ignored \
             is the GATE, not a missed track."
        );
        let auto_after = ctrl_a.offset_signal().get().y;
        assert!(
            auto_after > 0.0,
            "[NEVER-INERT] negative control: the Auto area must page-scroll on the \
             off-thumb track press (offset > 0). Saw {auto_after}. If this is 0 the \
             press geometry missed the track and the Never assertion would be \
             vacuous."
        );
    });
}

// ===========================================================================
// ALWAYS — the strip survives autohide expiry. After a scroll + a past-deadline
// fire (visible_until = None, where Auto hides), the strip STILL paints.
// The distinguishing NEGATIVE CONTROL: a parallel Auto area driven through the
// IDENTICAL fire sequence paints ZERO ⇒ Always != Auto.
//
// RED at an un-gated HEAD: after the timer fires, the bare `deadline>now` logic
// hides the overlay → Always paints 0 → fails. GREEN ⟺ the Always gate ignores
// the deadline.
// ===========================================================================
#[test]
fn always_survives_autohide_expiry_unlike_auto() {
    on_main(|| {
        openapp_signals::SignalRuntime::flush();

        let mut always = area_with_mode(Some(ScrollbarMode::Always));
        let ctrl_a = always.controller.clone();
        let mut auto = area_with_mode(Some(ScrollbarMode::Auto));
        let ctrl_b = auto.controller.clone();
        assert_overflows(&ctrl_a);
        assert_overflows(&ctrl_b);

        // Precondition: BOTH paint within the open window right after build.
        assert!(
            right_edge_strips(&mut always) >= 1,
            "[ALWAYS] precondition: Always must paint within the open window."
        );
        assert!(
            right_edge_strips(&mut auto) >= 1,
            "[ALWAYS] precondition: the Auto control must paint within the open \
             window (so its later 0 is the autohide, not a missing fixture)."
        );

        // Re-arm BOTH areas' autohide (real scroll), then FIRE past the deadline
        // so visible_until -> None for both. Identical fire sequence.
        let t0 = Instant::now();
        user_wheel_in_scope(&always);
        user_wheel_in_scope(&auto);
        let past = t0 + AUTOHIDE + Duration::from_millis(500);
        let fired = fire_at(&[&always, &auto], past);
        openapp_signals::SignalRuntime::flush();
        assert!(
            matches!(fired, (true, _)),
            "[ALWAYS] the armed autohide must FIRE past its deadline → (true, _); \
             got {fired:?}. Without a fire the expiry leg below is meaningless."
        );

        // Always: the strip STILL paints despite visible_until == None.
        let always_after = right_edge_strips(&mut always);
        assert!(
            always_after >= 1,
            "[ALWAYS] .show_scrollbar(Always) must KEEP painting the overlay \
             after the autohide window has fired (visible_until=None) — it \
             ignores the deadline. Saw {always_after} strips (expected ≥1)."
        );

        // Negative control: Auto HIDES through the identical sequence.
        let auto_after = right_edge_strips(&mut auto);
        assert_eq!(
            auto_after, 0,
            "[ALWAYS] negative control: the Auto area driven through the \
             IDENTICAL fire sequence must HIDE (0 strips) — this proves Always's \
             survival is the gate ignoring the deadline, NOT the window happening \
             to be open. Saw {auto_after}."
        );
    });
}

// ===========================================================================
// AUTO (default + back-compat) — an explicit Auto build and a no-call DEFAULT
// build behave IDENTICALLY: visible after build / scroll re-arm, hidden after
// the autohide fires. This is the no-regression leg; it STAYS GREEN under the
// gate-revert (Auto == the un-gated behavior).
// ===========================================================================
#[test]
fn auto_and_default_match_todays_autohide_behavior() {
    on_main(|| {
        openapp_signals::SignalRuntime::flush();

        let mut explicit = area_with_mode(Some(ScrollbarMode::Auto));
        let ctrl_e = explicit.controller.clone();
        let mut default = area_with_mode(None);
        let ctrl_d = default.controller.clone(); // no .show_scrollbar() call
        assert_overflows(&ctrl_e);
        assert_overflows(&ctrl_d);

        // (a) Right after build: both visible (the seeded now+2s window).
        let e0 = right_edge_strips(&mut explicit);
        let d0 = right_edge_strips(&mut default);
        assert!(
            e0 >= 1 && d0 >= 1,
            "[AUTO] right after build both the explicit-Auto ({e0}) and the \
             default ({d0}) area must paint the overlay (the seeded now+2s \
             window is open)."
        );
        assert_eq!(
            e0, d0,
            "[AUTO] back-compat: an explicit .show_scrollbar(Auto) build ({e0}) \
             and a no-call DEFAULT build ({d0}) must paint IDENTICALLY at t=0."
        );

        // (b) After a scroll re-arm: both still visible.
        user_wheel_in_scope(&explicit);
        user_wheel_in_scope(&default);
        openapp_signals::SignalRuntime::flush();
        assert!(
            right_edge_strips(&mut explicit) >= 1 && right_edge_strips(&mut default) >= 1,
            "[AUTO] after a scroll re-arm both Auto and default must still paint."
        );

        // (c) After the autohide fires: both hidden (today's behavior verbatim).
        let t0 = Instant::now();
        // Re-arm at a known t0 so the fire is deterministically past-deadline.
        user_wheel_in_scope(&explicit);
        user_wheel_in_scope(&default);
        let fired = fire_at(
            &[&explicit, &default],
            t0 + AUTOHIDE + Duration::from_millis(500),
        );
        openapp_signals::SignalRuntime::flush();
        assert!(
            matches!(fired, (true, _)),
            "[AUTO] the autohide must fire past the deadline; got {fired:?}."
        );
        let e_after = right_edge_strips(&mut explicit);
        let d_after = right_edge_strips(&mut default);
        assert_eq!(
            e_after, 0,
            "[AUTO] after the autohide fires the explicit-Auto overlay must hide \
             (0 strips) — today's behavior verbatim. Saw {e_after}."
        );
        assert_eq!(
            d_after, 0,
            "[AUTO] after the autohide fires the DEFAULT (no-call) overlay must \
             hide (0 strips) — back-compat with today. Saw {d_after}."
        );
    });
}
