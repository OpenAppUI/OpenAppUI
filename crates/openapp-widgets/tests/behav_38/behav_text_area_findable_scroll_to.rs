//! **A4-11 — `Findable::scroll_to` scrolls a `.max_rows`-capped `TextArea` so
//! an off-screen match's line is brought into the viewport.**
//!
//! Before this fix `TextArea::scroll_to` had an empty body (`_m` ignored) while
//! `CodeArea` / `RichDocArea` scrolled the match into view. So ⌘F for a line
//! below a `.max_rows(3)` cap highlighted a match the user could never see, and
//! Enter-to-cycle gave no visual feedback.
//!
//! # The band-aid-immune observable
//!
//! A FOCUSED `text_area(..).max_rows(3)` over 20 numbered lines is laid out +
//! painted into a `MockPainter` (the same harness the scroll-to-caret arms use).
//! The caret stays at the DOCUMENT START (byte 0, line 0). We `find` + `scroll_to`
//! a match on line 15 — far below the 3-row viewport — then read what the painter
//! recorded:
//!
//! * `vscroll_offset_for_test() > 0` — the content actually scrolled;
//! * the match line's ON-SCREEN band (`paragraph_origin_y + 15*ROW_H`) intersects
//!   the viewport `[0, VIEWPORT_H]`;
//! * the edit caret did NOT move (still at USV 0) — find navigation must not
//!   disturb the edit position.
//!
//! A contrast arm proves the reveal is `scroll_to`-driven, not a side effect of
//! `find` / `highlight_match`: with the caret at 0 and NO `scroll_to`, the area
//! stays pinned at offset 0 (the caret-chase keeps line 0 in view).
//!
//! # AP#18 revert-replay
//!
//! Restore `TextArea::scroll_to`'s empty body (drop the
//! `scroll_match_into_view_for_findable` call) — or make that method a no-op —
//! and `scroll_to_reveals_an_off_screen_match_line` flips RED: the offset stays
//! 0 and line 15 parks ~294px below the 58.8px viewport. The contrast arm stays
//! GREEN either way.

#![forbid(unsafe_code)]

use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_signals::SignalScope;
use openapp_text::{EditHistory, FindOptions, Findable};
use openapp_widgets::{text_area, TextArea};

use common::on_main;

/// Default-theme resolved line box (`14 * 1.4`).
const ROW_H: f32 = 14.0 * 1.4; // 19.6
const MAX_ROWS: usize = 3;
const VIEWPORT_H: f32 = ROW_H * MAX_ROWS as f32; // 58.8
const WIDTH: f32 = 240.0;
/// The line the match lives on — well below the 3-row cap.
const MATCH_LINE: usize = 15;

/// 20 short ASCII lines (`line0`..`line19`), one visual line each. ASCII ⇒
/// `CaretPos` (USV) == byte offset, and `line15` occurs exactly once.
fn twenty_lines() -> String {
    (0..20)
        .map(|i| format!("line{i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// **w7-15c — the area MOUNTED in a live runtime, focused.** The find reveal
/// is now the declared
/// scroll viewport's follow (`ScrollViewport::follow`), revealed at the
/// engine's commit, which only a mounted runtime runs.
struct Mounted {
    h: openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    id: WidgetId,
}

fn mounted_area(body: &str) -> Mounted {
    openapp_text::install_default_text_model_registry_factory();
    let body = body.to_owned();
    let mut h = openapp_widgets_testkit::mount_at(
        Size {
            width: WIDTH,
            height: 400.0,
        },
        Size {
            width: WIDTH,
            height: 300.0,
        },
        move || {
            text_area(EditHistory::new(openapp_text::GapBuffer::from(body)))
                .max_rows(Some(MAX_ROWS))
                .build()
        },
    );
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the harness window's runtime");
    let id = runtime.find(openapp_platform::query::Query::type_name("TextArea"))[0];
    runtime.set_focus(Some(id));
    h.tick_until_idle();
    Mounted { h, id }
}

impl Mounted {
    /// Run `f` against the MOUNTED area.
    fn area<R>(&self, f: impl FnOnce(&TextArea<EditHistory<openapp_text::GapBuffer>>) -> R) -> R {
        let runtime = self
            .h
            .app()
            .runtime(self.h.window_id())
            .expect("the harness window's runtime");
        let arena = runtime.arena();
        let widget = arena.get(self.id).expect("the area is mounted");
        f((widget as &dyn std::any::Any)
            .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
            .expect("a TextArea"))
    }

    /// Settle the frame (the engine commits and follows) and record the whole
    /// window's paint through the runtime's own walk.
    fn frame(&mut self) -> Vec<PaintCall> {
        self.h.tick_until_idle();
        let mut painter = MockPainter::new();
        openapp_widgets_testkit::paint_frame_into(&mut self.h, &mut painter);
        painter.calls
    }
}

fn paragraph_origin_y(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.y)
        .expect("no DrawParagraph recorded — the area never shaped its text")
}

/// Full intrinsic HEIGHT of the shaped paragraph (all visual lines) — divided by
/// the line count it gives the real per-row height, so the witness does not
/// hard-code a font-metric-dependent constant.
fn ink_height(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.height)
        .expect("no DrawParagraph recorded")
}

/// **The headline arm — `scroll_to` reveals an off-screen match line.**
#[test]
fn scroll_to_reveals_an_off_screen_match_line() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let mut registry = openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    &mut registry,
                    openapp_style::__test_resets(),
                )
                .expect("register style owner");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset before mounting editor fixture");
            }
            let body = twenty_lines();
            let mut mt = mounted_area(&body);

            // Warm the paragraph cache so `scroll_to` has geometry to work with.
            let _ = mt.frame();

            // The edit caret starts at the document start (line 0). Record it.
            let caret = mt
                .area(|area| area.probe().caret())
                .expect("caret installed");
            let caret_before = caret.position_value();

            let matches = mt.area(|area| area.find("line15", FindOptions::default()));
            assert_eq!(matches.len(), 1, "`line15` occurs exactly once");
            let m = matches[0].clone();
            let range = m.byte_range().expect("byte anchor");
            assert_eq!(
                &body[range.clone()],
                "line15",
                "match maps to the right text"
            );
            // Sanity: the match is on `MATCH_LINE`.
            assert_eq!(
                body[..range.start].matches('\n').count(),
                MATCH_LINE,
                "fixture: `line15` is on line {MATCH_LINE}"
            );

            mt.area(|area| area.highlight_match(m.clone()));
            mt.area(|area| area.scroll_to(m));

            let calls = mt.frame();
            let offset = mt.area(|area| area.vscroll_offset_for_test());
            let origin_y = paragraph_origin_y(&calls);
            // Real per-row height straight off the painted paragraph (avoids a
            // hard-coded font metric). 20 numbered lines, one visual row each.
            let row_h = ink_height(&calls) / 20.0;
            let match_line_top = origin_y + MATCH_LINE as f32 * row_h;
            let match_line_bottom = match_line_top + row_h;

            eprintln!(
                "[A4-11 TA] offset {offset} origin_y {origin_y} row_h {row_h} match_line \
                 [{match_line_top}, {match_line_bottom}] viewport [0, {VIEWPORT_H}]"
            );

            assert!(
                offset > 0.0,
                "scroll_to must scroll the capped area toward the match; got \
                 offset {offset} (the empty-body no-op leaves it at 0 — A4-11)"
            );
            // The match line's on-screen band intersects the viewport.
            assert!(
                match_line_bottom > 0.0 && match_line_top < VIEWPORT_H,
                "the match line's on-screen band [{match_line_top}, {match_line_bottom}] \
                 must intersect the viewport [0, {VIEWPORT_H}] — the highlight is \
                 off-screen, so scroll_to did not bring it into view (A4-11)"
            );
            // The edit caret must NOT have moved.
            assert_eq!(
                caret.position_value(),
                caret_before,
                "scroll_to must not move the edit caret"
            );
        });
    });
}

/// **Contrast arm — without `scroll_to`, `find` + `highlight_match` alone leave
/// the caret-chased offset at 0.** Proves the reveal is `scroll_to`-driven (this
/// arm stays GREEN across the AP#18 revert).
#[test]
fn find_and_highlight_without_scroll_to_do_not_move_the_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let mut registry = openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    &mut registry,
                    openapp_style::__test_resets(),
                )
                .expect("register style owner");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset before mounting editor fixture");
            }
            let body = twenty_lines();
            let mut mt = mounted_area(&body);
            let _ = mt.frame();

            let matches = mt.area(|area| area.find("line15", FindOptions::default()));
            let m = matches[0].clone();
            mt.area(|area| area.highlight_match(m)); // NO scroll_to

            let _ = mt.frame();
            let offset = mt.area(|area| area.vscroll_offset_for_test());
            assert_eq!(
                offset, 0.0,
                "with the caret at line 0 and no scroll_to, the caret-chase keeps \
                 the viewport at the top (offset 0); got {offset}"
            );
        });
    });
}
