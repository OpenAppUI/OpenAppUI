//! **A4-11 — `Findable::scroll_to` scrolls a `.max_rows`-capped `RichTextArea`
//! so an off-screen match's line is brought into the viewport** (mirror of the
//! base-`TextArea` witness).
//!
//! Before this fix `RichTextArea::scroll_to` had an empty body (`_m` ignored)
//! while `CodeArea` / `RichDocArea` scrolled the match into view — so ⌘F for a
//! line below a `.max_rows(3)` cap highlighted a match the user could not see.
//!
//! # The band-aid-immune observable
//!
//! A FOCUSED `rich_text_area(..).max_rows(3)` over 20 numbered lines is laid out
//! + painted into a `MockPainter`. The caret stays at the DOCUMENT START. We
//! `find` + `scroll_to` a match on line 15 — far below the 3-row viewport —
//! then read what the painter recorded: `vscroll_offset_for_test() > 0`, the
//! match line's on-screen band (derived from the painted paragraph, no
//! hard-coded metric) intersects the viewport, and the edit caret did NOT move.
//!
//! A contrast arm proves the reveal is `scroll_to`-driven (no `scroll_to` ⇒
//! offset stays 0 with the caret at the top).
//!
//! # AP#18 revert-replay
//!
//! Restore `RichTextArea::scroll_to`'s empty body (drop the
//! `scroll_match_into_view_for_findable` call) and
//! `scroll_to_reveals_an_off_screen_match_line` flips RED; the contrast arm
//! stays GREEN.

#![forbid(unsafe_code)]

use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_signals::SignalScope;
use openapp_text::{FindOptions, Findable, RichStyle, StyledString};
use openapp_widgets::{rich_text_area, RichTextArea};

use common::on_main;

const ROW_H: f32 = 14.0 * 1.4; // nominal — only sizes the viewport box
const MAX_ROWS: usize = 3;
const VIEWPORT_H: f32 = ROW_H * MAX_ROWS as f32; // 58.8
const WIDTH: f32 = 240.0;
const MATCH_LINE: usize = 15;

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
            rich_text_area(StyledString::with_text(&body, RichStyle::plain()))
                .max_rows(Some(MAX_ROWS))
                .build()
        },
    );
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the harness window's runtime");
    let id = runtime.find(openapp_platform::query::Query::type_name("RichTextArea"))[0];
    runtime.set_focus(Some(id));
    h.tick_until_idle();
    Mounted { h, id }
}

impl Mounted {
    /// Run `f` against the MOUNTED area.
    fn area<R>(&self, f: impl FnOnce(&RichTextArea<StyledString>) -> R) -> R {
        let runtime = self
            .h
            .app()
            .runtime(self.h.window_id())
            .expect("the harness window's runtime");
        let arena = runtime.arena();
        let widget = arena.get(self.id).expect("the area is mounted");
        f((widget as &dyn std::any::Any)
            .downcast_ref::<RichTextArea<StyledString>>()
            .expect("a RichTextArea"))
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

            let _ = mt.frame(); // warm the cache

            let caret = mt
                .area(|area| area.probe().caret())
                .expect("caret installed");
            let caret_before = caret.position_value();

            let matches = mt.area(|area| area.find("line15", FindOptions::default()));
            assert_eq!(matches.len(), 1, "`line15` occurs exactly once");
            let m = matches[0].clone();
            let range = m.byte_range().expect("byte anchor");
            assert_eq!(&body[range.clone()], "line15");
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
            let row_h = ink_height(&calls) / 20.0;
            let match_line_top = origin_y + MATCH_LINE as f32 * row_h;
            let match_line_bottom = match_line_top + row_h;

            eprintln!(
                "[A4-11 RTA] offset {offset} origin_y {origin_y} row_h {row_h} match_line \
                 [{match_line_top}, {match_line_bottom}] viewport [0, {VIEWPORT_H}]"
            );

            assert!(
                offset > 0.0,
                "scroll_to must scroll the capped area toward the match; got \
                 offset {offset} (the empty-body no-op leaves it at 0 — A4-11)"
            );
            assert!(
                match_line_bottom > 0.0 && match_line_top < VIEWPORT_H,
                "the match line's on-screen band [{match_line_top}, {match_line_bottom}] \
                 must intersect the viewport [0, {VIEWPORT_H}] — scroll_to did not \
                 bring the highlight into view (A4-11)"
            );
            assert_eq!(
                caret.position_value(),
                caret_before,
                "scroll_to must not move the edit caret"
            );
        });
    });
}

/// **Contrast arm — no `scroll_to` ⇒ caret-chased offset stays 0.**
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
