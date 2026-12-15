//! **RichTextArea vertical scroll-to-caret when `.max_rows` caps the box
//! (CARD A, mirror of `behav_text_area_scroll_to_caret.rs`).**
//!
//! `RichTextArea` mirrors `TextArea`: when `.max_rows(Some(n))` caps the box and
//! the content overflows, the area SCROLLS its content up to keep the caret's
//! own visual LINE inside the viewport instead of clipping the overflow at the
//! edge. Unlike the base area, `RichTextArea` draws at `bounds.origin + PADDING`
//! (a `4px` top inset), so the scroll folds into the `PADDING.top` anchor.
//!
//! # The band-aid-immune observables
//!
//! Each arm MOUNTS a FOCUSED `rich_text_area(..)` in a live runtime (w7-15c: the
//! caret follow is the declared scroll viewport's, revealed at the engine's
//! commit; was a stand-alone layout+paint), records the window's frame into a
//! `MockPainter` through the runtime's own paint walk, and reads what the painter recorded: the `DrawParagraph` origin
//! y (a scrolled area draws its content ABOVE the box top) and the narrow
//! (`CARET_WIDTH`) caret `FillRect` (which must stay inside the viewport).
//!
//! # AP#18 revert-replay
//!
//! Drop the vertical scroll term — restore `y: text_origin.y` (remove the
//! `- scroll_y` fold) in `RichTextArea::paint`'s `content_origin`, or make
//! `vscroll_offset` return `0.0` — and `caret_at_the_last_line_scrolls_content_up`
//! + `typing_at_the_bottom_keeps_the_caret_visible` flip RED while
//! `an_unset_area_is_never_scrolled` stays GREEN.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Size, WidgetId};
use openapp_widgets_testkit::EditorProbeExt as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_signals::SignalScope;
use openapp_text::{CaretPos, RichStyle, StyledString};
use openapp_widgets::{rich_text_area, RichTextArea};

use common::on_main;

/// The default-theme resolved line box (`14 * 1.4`). The `max_rows` cap
/// multiplies it in the live app; the direct harness passes the capped height.
const ROW_H: f32 = 14.0 * 1.4; // 19.6

/// The cap under test — 3 rows.
const MAX_ROWS: usize = 3;

/// The capped viewport height passed to the direct paint harness.
const VIEWPORT_H: f32 = ROW_H * MAX_ROWS as f32; // 58.8

/// `RichTextArea::PADDING.top` mirrored (the ink's top inset).
const PAD_TOP: f32 = 4.0;

/// Wide enough that each short line fits on ONE visual line (no soft wrap).
const WIDTH: f32 = 240.0;

/// 10 short ASCII lines — well past the 3-row cap. ASCII ⇒ char count == byte
/// count, so `set_position` lines up 1:1 with the model length.
fn ten_lines() -> String {
    (0..10)
        .map(|i| format!("line{i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// **w7-15c — the area MOUNTED in a live runtime, focused.** The caret follow
/// is now the declared
/// scroll viewport's (`ScrollViewport::follow`): the engine reveals the caret at
/// its commit, which only a mounted runtime runs. The area sits in a 300 px box
/// (its `.max_rows` cap is shorter), so the visible box is its own bounds.
struct Mounted {
    h: openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    id: WidgetId,
}

fn mounted_area(body: &str, cap: Option<usize>) -> Mounted {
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
            let builder = rich_text_area(StyledString::with_text(&body, RichStyle::plain()));
            match cap {
                Some(n) => builder.max_rows(Some(n)),
                None => builder,
            }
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

    /// The area's committed window box — the visible box the caret must stay in.
    fn bounds(&self) -> Rect {
        let b = self.h.widget_bounds(self.id).expect("the area is laid out");
        Rect::new(b.origin.x, b.origin.y, b.size.width, b.size.height)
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

/// The y-origin of the first `DrawParagraph` — where the painter drew the ink.
fn paragraph_origin_y(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.y)
        .expect("no DrawParagraph recorded — the area never shaped its text")
}

/// The full intrinsic HEIGHT of the shaped paragraph (all visual lines).
fn ink_height(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.height)
        .expect("no DrawParagraph recorded")
}

/// The narrow (`CARET_WIDTH`) caret `FillRect` a focused area paints.
fn caret_rect(calls: &[PaintCall]) -> Rect {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused area drew no caret")
}

/// **Arm 1 — the last-line caret scrolls the content UP into view.**
///
/// **RED before the fix:** the last-line caret parks below the viewport and the
/// ink origin stays pinned at `PADDING.top`.
#[test]
fn caret_at_the_last_line_scrolls_content_up() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let mut registry = openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(&mut registry, openapp_style::__test_resets()).expect("register style owner"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset before mounting editor fixture"); }
            let body = ten_lines();
            let mut m = mounted_area(&body, Some(MAX_ROWS));
            m.area(|area| area.probe().caret().expect("caret installed").set_position(CaretPos(body.chars().count()))); // caret at end

            let calls = m.frame();
            let bounds = m.bounds();
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);
            let viewport_bottom = bounds.origin.y + bounds.size.height;

            eprintln!(
                "[RTA-vscroll] arm1: ink_h {ink_h} origin_y {origin_y} caret [{}, {}] viewport [{}, {viewport_bottom}]",
                cr.origin.y,
                cr.origin.y + cr.size.height,
                bounds.origin.y
            );

            assert!(
                ink_h > VIEWPORT_H,
                "fixture sanity: the 10-line body must overflow the viewport (ink {ink_h})"
            );
            assert!(
                cr.origin.y >= bounds.origin.y - 1.0
                    && cr.origin.y + cr.size.height <= viewport_bottom + 1.0,
                "the end-of-text caret must stay INSIDE the capped viewport \
                 [{}, {viewport_bottom}]; got caret [{}, {}]. A caret far below the \
                 box means the area never scrolled to the caret.",
                bounds.origin.y,
                cr.origin.y,
                cr.origin.y + cr.size.height,
            );
            assert!(
                origin_y < bounds.origin.y - 1.0,
                "an overflowing area with the caret on the last line must scroll its \
                 head ABOVE the box top ({}); got origin y {origin_y}.",
                bounds.origin.y
            );
            let off = m.area(|area| area.vscroll_offset_for_test());
            assert!(
                off > 1.0,
                "the ScrollController offset.y must be > 0 when the last-line caret \
                 pulls the view down; got {off}"
            );
            // `origin_y == PADDING.top - offset.y`, so `off + origin_y == PADDING.top`.
            assert!(
                (off + origin_y - PAD_TOP).abs() < 1.0,
                "the painted ink origin y ({origin_y}) must equal PADDING.top - offset.y \
                 ({}); the ink and the controller offset must move together",
                PAD_TOP - off
            );
        });
    });
}

/// **Arm 2 — typing at the bottom keeps the newly-typed caret visible.**
///
/// **RED before the fix:** the appended line's caret parks below the box.
#[test]
fn typing_at_the_bottom_keeps_the_caret_visible() {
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
            let body = ten_lines();
            let mut m = mounted_area(&body, Some(MAX_ROWS));
            m.area(|area| {
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(body.chars().count()))
            });
            let f1 = m.frame();
            let origin1 = paragraph_origin_y(&f1);

            let appended = "\nDOWN HERE";
            assert!(
                m.area(|area| area.append_for_test(appended)),
                "fixture: the append must commit"
            );
            let full_len = body.chars().count() + appended.chars().count();
            m.area(|area| {
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(full_len))
            });

            let f2 = m.frame();
            let bounds = m.bounds();
            let origin2 = paragraph_origin_y(&f2);
            let cr2 = caret_rect(&f2);
            let viewport_bottom = bounds.origin.y + bounds.size.height;

            eprintln!(
                "[RTA-vscroll] arm2: origin1 {origin1} origin2 {origin2} caret2 [{}, {}]",
                cr2.origin.y,
                cr2.origin.y + cr2.size.height
            );

            assert!(
                origin2 < origin1 - 1.0,
                "appending a line at the bottom must scroll the content FURTHER up; \
                 got origin1 {origin1} origin2 {origin2}"
            );
            assert!(
                cr2.origin.y >= bounds.origin.y - 1.0
                    && cr2.origin.y + cr2.size.height <= viewport_bottom + 1.0,
                "the caret on the freshly-typed bottom line must stay INSIDE the \
                 viewport [{}, {viewport_bottom}]; got caret [{}, {}]",
                bounds.origin.y,
                cr2.origin.y,
                cr2.origin.y + cr2.size.height,
            );
        });
    });
}

/// **Arm 3 — an area with NO `.max_rows` is never scrolled (regression guard).**
///
/// GREEN before and after the fix: an unset area keeps its non-scroll behavior
/// (the over-tall content clips), so the ink origin stays at `PADDING.top`.
#[test]
fn an_unset_area_is_never_scrolled() {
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
            let body = ten_lines();
            let mut m = mounted_area(&body, None);
            m.area(|area| {
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(body.chars().count()))
            });

            let calls = m.frame();
            let bounds = m.bounds();
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);

            eprintln!("[RTA-vscroll] arm3: ink_h {ink_h} origin_y {origin_y}");

            assert!(
                ink_h > VIEWPORT_H,
                "fixture sanity: the body must overflow the box (ink {ink_h})"
            );
            assert!(
                (origin_y - (bounds.origin.y + PAD_TOP)).abs() < 1.0,
                "an UNSET area must NOT scroll — the ink origin stays at PADDING.top \
                 ({}); got {origin_y}. A negative origin means the vertical scroll \
                 path leaked into the unset case.",
                bounds.origin.y + PAD_TOP
            );
            assert!(
                m.area(|area| area.vscroll_offset_for_test()).abs() < f32::EPSILON,
                "an UNSET area's ScrollController offset must stay 0; got {}",
                m.area(|area| area.vscroll_offset_for_test())
            );
        });
    });
}
