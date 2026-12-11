//! RED witness — the §5.4 cursor-icon resolution walk ignores `scroll_offset`,
//! so a region-dependent `Widget::cursor_icon(local_pos)` (a Splitter /
//! SplitView resize seam, a custom canvas hot-zone) resolves the WRONG cursor
//! for content scrolled inside a generic `ScrollArea`.
//!
//! **House RED-witness idiom (AP#15).** This file lands UN-`#[ignore]`'d and
//! FAILS on current `main`. It greens only when the cursor walk accumulates
//! each enclosing scroll-viewport's `scroll_offset()` into the pointer as it
//! descends the hit-test path — mirroring `hit_test.rs:357-363`'s `+off`. It
//! touches NO production code; it proves the bug, nothing more.
//!
//! # The bug
//!
//! The §5.4 cursor walk (`crates/openapp-widget/src/runtime.rs`, the
//! `for &id in &path { ... }` loop) computes the per-node local pointer as
//!
//!   `local_pos = pos − bounds.origin`
//!
//! using the RAW window pointer and the OFFSET-FREE committed origin, with NO
//! scroll-offset accumulation. But the `hit_test` that BUILT `path` added
//! `+off` as it descended through each scroll viewport
//! (`hit_test.rs:357-363`), and the scroll-content children are committed
//! OFFSET-FREE at the viewport top-left (`shadow.rs::absolute_rects`) while
//! their ink lands at `bounds − off` (paint `translate(−off)`).
//!
//! NET: for a scroll-content descendant the `local_pos` handed to
//! `Widget::cursor_icon(local_pos)` is off by EXACTLY the accumulated
//! scroll offset. A widget that returns a resize cursor only over a thin seam
//! band (the Splitter/SplitView resize convention) therefore shows the wrong
//! cursor — or the right cursor over the wrong screen band — once its content
//! is scrolled.
//!
//! # What this witness drives (behavioral, through the production path)
//!
//! 1. A `SeamCursorWidget` 600px tall inside a `column` inside a generic
//!    `scroll_area`, in a 200px viewport (content overflows → real scroll). Its
//!    `cursor_icon(local_pos)` returns `Some(NsResize)` ONLY when `local_pos.y`
//!    is inside a thin seam band `[SEAM_TOP, SEAM_TOP + SEAM_H)` at CONTENT-
//!    local y, well below the fold; `None` everywhere else.
//! 2. `WidgetApp::draw` lays out + paints (commits the child's offset-free
//!    bounds + the scroll-content root).
//! 3. Dispatch `UiEvent::Scroll` so the seam band is painted UP into the
//!    visible viewport. ASSERT `offset.y > 0` FIRST so a later RED is the
//!    cursor walk, not a dead scroll. Re-`draw`.
//! 4. Install a recording cursor sink (`WidgetApp::set_cursor_icon_request`)
//!    and dispatch `UiEvent::MouseMove` at the SCREEN point where the seam is
//!    now VISUALLY painted (inside the viewport, inside the seam's painted
//!    band). The SAME raw screen point maps to a content-local y OUTSIDE the
//!    seam band (it is above it by exactly the scroll offset) — that overlap is
//!    the precise condition under which the offset-blind cursor walk
//!    mis-resolves.
//! 5. ASSERT the resolved cursor is `NsResize` (the widget VISUALLY there). At
//!    HEAD it is `Default` — the cursor walk fed the seam widget a `local_pos`
//!    short by `offset.y`, landing above the seam band, so `cursor_icon`
//!    returned `None`.
//!
//! GREENS when the cursor walk adds the accumulated enclosing scroll-viewport
//! offset to the pointer before computing each node's `local_pos`.

#![forbid(unsafe_code)]
#![allow(clippy::cast_precision_loss)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{App, CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, scroll_area};

// ── Singleton-worker harness ────────────────────────────────────────
//
// The `openapp_signals` per-process runtime is thread-affinity-bound;
// routing every test body through one dedicated worker thread prevents
// `assert_main_thread` from firing when `cargo test` parallelizes. Mirrors
// `seam_input_scroll_then_click_resolves_to_visible_child.rs`.

use openapp_widgets_testkit::on_main;

// ── Widgets ─────────────────────────────────────────────────────────
//
// `Spacer` is a tall plain child that occupies the top of the scroll content
// so the seam child below it sits well past the fold. `SeamCursorWidget` is
// the second (lower) child: a tall interactive leaf whose
// `cursor_icon(local_pos)` returns the resize cursor ONLY over a thin
// horizontal seam band — the exact Splitter / SplitView resize-handle
// convention named by the bug report. The band is defined as a fraction of
// the widget's OWN height so the witness self-calibrates to whatever height
// the layout commits (no hard-coded assumption about the constraint). Both
// capture their `WidgetId` at insert time via `widget_id_sink()`.

const CHILD_H: f32 = 300.0;
// Seam band, expressed in WIDGET-LOCAL coordinates as a fraction of the
// seam widget's own committed height (the `cursor_icon` arg is widget-local).
const SEAM_FRAC_TOP: f32 = 0.30; // band starts 30% down the seam widget
const SEAM_FRAC_BOT: f32 = 0.40; // band ends 40% down

struct Spacer {
    id: openapp_widget::IdPublication,
}

impl Renderable for Spacer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Spacer {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 400.0,
            height: CHILD_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }
}

struct SeamCursorWidget {
    id: openapp_widget::IdPublication,
    /// Shared with the test: the seam widget's OWN committed height, written
    /// back so `cursor_icon` can compute its band from real layout. `0.0`
    /// until the warmup paint commits it.
    height: Rc<Cell<f32>>,
}

impl Renderable for SeamCursorWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SeamCursorWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 400.0,
            height: CHILD_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }

    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        // Region-dependent: a vertical-resize cursor ONLY over the seam band,
        // expressed as a fraction of the widget's own committed height. This
        // is the contract the cursor walk must feed a SCROLL-AWARE `local_pos`
        // for — `local_pos.y` must be content-local, not raw.
        let h = self.height.get();
        if h <= 0.0 {
            return None;
        }
        let top = h * SEAM_FRAC_TOP;
        let bot = h * SEAM_FRAC_BOT;
        if local_pos.y >= top && local_pos.y < bot {
            Some(CursorIcon::NsResize)
        } else {
            None
        }
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }
}

// ── Null painter (drives layout-bounds commit; no pixels inspected) ──

use openapp_paint::test_support::mock::MockPainter;
/// **RED witness.** After scrolling so the resize seam band is painted up into
/// the visible viewport, a `MouseMove` over the seam's PAINTED band must
/// resolve `NsResize` (the widget visually there). At HEAD it resolves
/// `Default` — the §5.4 cursor walk feeds `cursor_icon` a `local_pos` short by
/// `scroll_offset.y`, landing ABOVE the seam band.
#[test]
fn seam_input_scroll_cursor_icon_is_scroll_aware() {
    on_main(|| {
        let spacer_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();
        let seam_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();
        // The seam widget's OWN committed height, shared so `cursor_icon` can
        // compute its band from REAL layout (self-calibrating).
        let seam_h: Rc<Cell<f32>> = Rc::new(Cell::new(0.0));

        let spacer = Spacer {
            id: spacer_id.clone(),
        };
        let seam = SeamCursorWidget {
            id: seam_id.clone(),
            height: Rc::clone(&seam_h),
        };

        // Generic ScrollArea over a two-child column: a tall spacer on top and
        // the seam widget below it (content overflows the short viewport so
        // scroll is real). Mirrors the proven layout of
        // `seam_input_scroll_then_click_resolves_to_visible_child.rs`.
        let area = openapp_widget::build_arena::paint_build(|| {
            let content = column().child(spacer).child(seam);
            scroll_area(content)
        });
        let controller = area.controller().clone();

        let body = || WidgetApp::root(area);
        let mut app = WidgetApp::new_once(body);

        // Record what the runtime pushes to the platform cursor sink.
        let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
        {
            let rec = Rc::clone(&recorder);
            app.runtime_mut(WindowId::MAIN)
                .expect("registered window")
                .bind_window_sink(std::rc::Rc::new(
                    openapp_widgets_testkit::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                            Rc::new(move |icon: CursorIcon| {
                                rec.set(Some(icon));
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
        }

        // Short viewport so the content overflows and scroll is real.
        let viewport = Size {
            width: 400.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "PRE: offset is 0.0 before any scroll events"
        );

        // Warmup paint — lays out + paints; commits each child's offset-free
        // bounds + the scroll-content root.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let spacer_widget_id = spacer_id
            .read_only()
            .peek()
            .expect("spacer must have a WidgetId after insert");
        let seam_widget_id = seam_id
            .read_only()
            .peek()
            .expect("seam widget must have a WidgetId after insert");

        // Read the OFFSET-FREE committed bounds (the rects the cursor walk's
        // `bounds.get(id).origin` consults).
        let (spacer_rect, seam_rect) = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let bounds = runtime.bounds_for_test_support();
            let spacer_rect = bounds
                .get(spacer_widget_id)
                .expect("spacer must have committed bounds after warmup paint");
            let seam_rect = bounds
                .get(seam_widget_id)
                .expect("seam widget must have committed bounds after warmup paint");
            (spacer_rect, seam_rect)
        };

        // Publish the seam widget's REAL committed height so its `cursor_icon`
        // computes the band from actual layout.
        seam_h.set(seam_rect.size.height);

        // Geometry sanity: the seam widget sits BELOW the spacer (offset-free),
        // past the fold, and is tall enough to host the seam band.
        assert!(
            seam_rect.origin.y > spacer_rect.origin.y
                && seam_rect.origin.y >= viewport.height
                && seam_rect.size.height > 0.0,
            "GEOMETRY: the seam widget (y={seam_y}) must sit below the spacer \
             (y={spacer_y}) AND past the fold (>= viewport {vh}), with positive \
             height. Got spacer={spacer_rect:?}, seam={seam_rect:?}.",
            seam_y = seam_rect.origin.y,
            spacer_y = spacer_rect.origin.y,
            vh = viewport.height,
        );

        // The seam band in CONTENT (window) space, from real committed bounds.
        let band_top_content = seam_rect.origin.y + seam_rect.size.height * SEAM_FRAC_TOP;
        let band_bot_content = seam_rect.origin.y + seam_rect.size.height * SEAM_FRAC_BOT;

        // ── Scroll down so the seam band is painted UP into the viewport.
        //    Choose the offset so the band's painted top lands ~mid-viewport.
        //    Positive delta_y = offset goes up (scroll.rs). ──
        let target_painted_top = viewport.height * 0.4; // ~80px into the viewport
        let scroll_delta = band_top_content - target_painted_top;
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(200.0, 100.0),
                delta_x: 0.0,
                delta_y: scroll_delta,
                modifiers: Modifiers::NONE,
            },
        );

        // FIRST assert the scroll advanced — so a later RED is unambiguously
        // the cursor walk, never "the scroll didn't move".
        let off_y = controller.offset_signal().get().y;
        assert!(
            off_y > 0.0,
            "PRE-MOVE: the Scroll event must advance the offset before we test \
             the cursor (otherwise a RED could be blamed on a dead scroll, not \
             the cursor walk). Got offset.y = {off_y}."
        );

        // Re-draw so the post-scroll paint state is committed.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── Screen geometry after scrolling ──
        //
        // The band paints at screen_y = (band_*_content − off_y). Pick a move
        // point inside the band's PAINTED span, centred in it.
        let band_painted_top = band_top_content - off_y;
        let band_painted_bot = band_bot_content - off_y;
        let move_y = (band_painted_top + band_painted_bot) * 0.5;
        let move_pos = Point::new(seam_rect.origin.x + seam_rect.size.width * 0.5, move_y);

        // VALIDITY GUARD #1 — the move point is on-screen inside the viewport
        // AND inside the seam band's PAINTED span. If not, a RED would be a bad
        // point, not the bug.
        assert!(
            move_y >= 0.0 && move_y < viewport.height,
            "VALIDITY: move_y={move_y} must be on-screen within the \
             {viewport_h}px viewport. band_painted=[{band_painted_top}, \
             {band_painted_bot}), off_y={off_y}.",
            viewport_h = viewport.height,
        );
        assert!(
            move_y >= band_painted_top && move_y < band_painted_bot,
            "VALIDITY: move_y={move_y} must land inside the seam band's PAINTED \
             span [{band_painted_top}, {band_painted_bot}) (the seam is VISUALLY \
             under the cursor after the scroll)."
        );

        // VALIDITY GUARD #2 — the AMBIGUITY that makes this a real bug: the
        // SAME raw screen point maps to a WIDGET-local y OUTSIDE the seam band
        // (above it by exactly the scroll offset). That is precisely why the
        // offset-blind cursor walk mis-resolves.
        let raw_local_y = move_pos.y - seam_rect.origin.y;
        let band_top_local = seam_rect.size.height * SEAM_FRAC_TOP;
        let band_bot_local = seam_rect.size.height * SEAM_FRAC_BOT;
        assert!(
            raw_local_y < band_top_local || raw_local_y >= band_bot_local,
            "VALIDITY: the RAW widget-local y ({raw_local_y}) the offset-blind \
             cursor walk computes (pos.y − origin.y) must fall OUTSIDE the seam \
             band [{band_top_local}, {band_bot_local}) — that mismatch is the \
             precise condition under which the cursor walk mis-resolves. If this \
             fails the geometry is wrong, not the cursor walk.",
        );

        // ── Dispatch the MouseMove through the real production path. ──
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseMove {
                pos: move_pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // ── The teeth: the resolved cursor must be NsResize (the seam, which
        //    is VISUALLY under the cursor). At HEAD it is Default. ──
        let resolved = recorder.get();
        assert_eq!(
            resolved,
            Some(CursorIcon::NsResize),
            "POST-SCROLL CURSOR MIS-RESOLUTION (THE BUG): a MouseMove at screen \
             {move_pos:?} — visually inside the resize seam's painted band \
             [{band_painted_top}, {band_painted_bot}) after scrolling by \
             offset.y={off_y} — must resolve `NsResize` (the seam visually \
             there). Instead the runtime resolved {resolved:?}: the §5.4 cursor \
             walk fed `cursor_icon` a `local_pos` of (pos − origin) = raw \
             widget-local y {raw_local_y} (short by offset.y={off_y}), landing \
             OUTSIDE the seam band [{band_top_local}, {band_bot_local}), so the \
             widget returned None. The hit_test that built the path added +off \
             down the scroll descent (hit_test.rs:357-363); the cursor walk \
             does not. GREENS when the cursor walk accumulates each enclosing \
             scroll-viewport's scroll_offset into the pointer.",
        );
    });
}
