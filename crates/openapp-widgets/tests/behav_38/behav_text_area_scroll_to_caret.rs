//! **TextArea vertical scroll-to-caret when `.max_rows` caps the box (CARD A).**
//!
//! A base `TextArea` is a `TaffyStyleContribution::IntrinsicFill` leaf. Before
//! CARD 4 it grew to fit ALL content; CARD 4's `.max_rows(Some(n))` stamped a
//! definite `max_height` so the box stops growing at `n` rows — but the
//! over-tall content CLIPPED at the edge (a documented v0.1 limitation: "no
//! scroll-to-caret yet"). So as the caret moved onto a line below the cap it
//! walked straight out of the visible box and vanished.
//!
//! This card adds an internal VERTICAL scroll offset (kept in the widget's own
//! [`ScrollController`]) that keeps the caret's own visual LINE inside the
//! capped viewport. It is the vertical mirror of the single-line horizontal
//! scroll-to-caret (`behav_text_field_hscroll.rs`): the offset is threaded
//! through every x-site — the paint origin (content translated UP by
//! `offset.y`), the caret rect, the selection rects, the squiggle overlay, and
//! the hit-test (`pad_top`) — so nothing drifts from the caret.
//!
//! # The band-aid-immune observables
//!
//! Every arm MOUNTS a FOCUSED `text_area(..)` in a live runtime (w7-15c: the
//! caret follow is the declared scroll viewport's, revealed at the engine's
//! commit; was a stand-alone layout+paint), records the window's frame into a
//! `MockPainter` through the runtime's own paint walk, and reads what the
//! painter actually recorded:
//!
//! * **the ink origin** — the `DrawParagraph` origin y (where the glyphs start).
//!   A scrolled area draws its content ABOVE the box top (origin y `< 0`), so
//!   the head clips off the top and the caret's line is revealed.
//! * **the caret rect** — the narrow (`CARET_WIDTH`) `FillRect` a focused area
//!   paints for the collapsed caret; its y must stay inside the viewport
//!   `[bounds.top, bounds.top + viewport_h]`.
//!
//! # AP#18 revert-replay
//!
//! Drop the vertical scroll term — restore `y: bounds.origin.y` (remove the
//! `- scroll_y` fold) in `TextArea::paint`'s `content_origin`, or make
//! `vscroll_offset` return `0.0` — and:
//!
//! * `caret_at_the_last_line_scrolls_content_up` flips RED (the last-line caret
//!   parks far BELOW the 3-row viewport, and the ink origin stays at `0`);
//! * `typing_at_the_bottom_keeps_the_caret_visible` flips RED (the appended
//!   line's caret leaves the box).
//!
//! `an_unset_area_is_never_scrolled` stays GREEN both before and after — an
//! area with NO `.max_rows` never enters the scroll path (its over-tall content
//! clips exactly as it did pre-card), so its ink origin stays pinned at `0`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Size, WidgetId};
use openapp_widgets_testkit::EditorProbeExt as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_signals::SignalScope;
use openapp_text::{CaretPos, EditHistory};
use openapp_widgets::{text_area, Styled as _, TextArea};

use common::on_main;

/// The default-theme resolved line box: `DEFAULT_FONT_SIZE (14) *
/// LINE_HEIGHT_FACTOR (1.4)` = 19.6px. The per-row extent `max_rows` multiplies.
const ROW_H: f32 = 14.0 * 1.4; // 19.6

/// The cap under test — 3 rows.
const MAX_ROWS: usize = 3;

/// The capped viewport height (`MAX_ROWS * ROW_H` = 58.8). The direct paint
/// harness passes this as the box height (in the live app the `max_height`
/// stamp CARD 4 added caps the Taffy-solved box to the same extent).
/// `TextArea::PADDING`'s vertical inset (8) — the bare widget's internal
/// content padding.
const PAD_V: f32 = 8.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

const VIEWPORT_H: f32 = ROW_H * MAX_ROWS as f32; // 58.8

/// A width wide enough that each short line fits on ONE visual line (no soft
/// wrap), so the paragraph has exactly one visual line per `\n`.
const WIDTH: f32 = 240.0;

/// 10 short ASCII lines — well past the 3-row cap, so the content overflows the
/// viewport by ~7 rows. ASCII ⇒ `CaretPos` (a USV count) equals the byte count,
/// so `set_position` lines up 1:1 with the model length.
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

fn mounted_area(
    build: impl FnOnce() -> TextArea<EditHistory<openapp_text::GapBuffer>> + 'static,
) -> Mounted {
    openapp_text::install_default_text_model_registry_factory();
    let mut h = openapp_widgets_testkit::mount_at(
        Size {
            width: WIDTH,
            height: 400.0,
        },
        Size {
            width: WIDTH,
            height: 300.0,
        },
        build,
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

/// The 10-line area, capped at `cap` rows (`None`: unset).
fn area_with(
    body: &str,
    cap: Option<usize>,
) -> impl FnOnce() -> TextArea<EditHistory<openapp_text::GapBuffer>> + 'static {
    let body = body.to_owned();
    move || {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(body)));
        match cap {
            Some(n) => builder.max_rows(Some(n)),
            None => builder,
        }
        .build()
    }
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

/// The narrow (`CARET_WIDTH`) caret `FillRect` a focused area paints. The
/// background is a `FillRrect` and a collapsed caret paints no selection, so the
/// only thin `FillRect` is the caret.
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
/// A 10-line body with `.max_rows(3)` overflows the 3-row (58.8px) viewport. The
/// caret is placed at end-of-text (the last line, ~9 rows down). The content
/// must scroll UP so that line is revealed: the ink origin y goes NEGATIVE (the
/// head clipped off the top) and the caret rect stays INSIDE the viewport.
///
/// **RED before the fix:** with no vertical scroll the last-line caret parks at
/// its content y (`~9 * 19.6 ≈ 176`), far below the 58.8px viewport, and the ink
/// origin stays pinned at `0`.
#[test]
fn caret_at_the_last_line_scrolls_content_up() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let mut registry = openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(&mut registry, openapp_style::__test_resets()).expect("register style owner"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset before mounting editor fixture"); }
            let body = ten_lines();
            let mut m = mounted_area(area_with(&body, Some(MAX_ROWS)));
            m.area(|area| area.probe().caret().expect("caret installed").set_position(CaretPos(body.chars().count()))); // caret at end (last line)

            let calls = m.frame();
            let bounds = m.bounds();
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);
            let viewport_bottom = bounds.origin.y + bounds.size.height;

            eprintln!(
                "[TA-vscroll] arm1: ink_h {ink_h} origin_y {origin_y} caret_y {} caret_bottom {} viewport [{}, {viewport_bottom}]",
                cr.origin.y,
                cr.origin.y + cr.size.height,
                bounds.origin.y
            );

            assert!(
                ink_h > VIEWPORT_H,
                "fixture sanity: the 10-line body must overflow the 3-row viewport \
                 (ink height {ink_h} > {VIEWPORT_H})"
            );
            // THE headline: the last-line caret cannot leave the visible box.
            assert!(
                cr.origin.y >= bounds.origin.y - 1.0
                    && cr.origin.y + cr.size.height <= viewport_bottom + 1.0,
                "the end-of-text caret must stay INSIDE the capped viewport \
                 [{}, {viewport_bottom}] as the content overflows; got caret \
                 [{}, {}]. A caret far below the box means the area never scrolled \
                 to the caret (the overflow-clips-the-caret defect this card fixes).",
                bounds.origin.y,
                cr.origin.y,
                cr.origin.y + cr.size.height,
            );
            // The ink head scrolled off the TOP edge (content translated up).
            assert!(
                origin_y < bounds.origin.y - 1.0,
                "an overflowing area with the caret on the last line must scroll its \
                 head ABOVE the box top ({}); got origin y {origin_y}. Origin == box \
                 top means no vertical scroll was applied.",
                bounds.origin.y
            );
            // And the controller's own offset agrees with the ink move
            // (offset.y = how far up the content was translated).
            let off = m.area(|area| area.vscroll_offset_for_test());
            assert!(
                off > 1.0,
                "the widget's ScrollController offset.y must be > 0 when the last-line \
                 caret pulls the view down; got {off}"
            );
            assert!(
                (off + origin_y - PAD_V).abs() < 1.0,
                "the painted ink origin y ({origin_y}) must equal PADDING.top − offset.y \
                 ({}) — the ink and the controller offset must move together",
                PAD_V - off
            );
        });
    });
}

/// **Arm 2 — typing at the bottom keeps the newly-typed caret visible.**
///
/// Two frames on the SAME area (the scroll state persists). Frame 1: caret at
/// the current end (already scrolled). Frame 2: append a fresh line and move the
/// caret onto it — the view must scroll FURTHER so the new bottom line is
/// revealed and the caret stays inside the viewport.
///
/// **RED before the fix:** the appended line's caret parks below the box and the
/// ink origin never moves.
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
            let mut m = mounted_area(area_with(&body, Some(MAX_ROWS)));
            m.area(|area| {
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(body.chars().count()))
            });
            let f1 = m.frame();
            let origin1 = paragraph_origin_y(&f1);

            // Type a fresh line at the bottom + advance the caret onto it.
            assert!(
                m.area(|area| area.append_for_test("\nDOWN HERE")),
                "fixture: the append must commit"
            );
            m.area(|area| {
                let end = area.plaintext_for_test().chars().count();
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(end));
            });

            let f2 = m.frame();
            let bounds = m.bounds();
            let origin2 = paragraph_origin_y(&f2);
            let cr2 = caret_rect(&f2);
            let viewport_bottom = bounds.origin.y + bounds.size.height;

            eprintln!(
                "[TA-vscroll] arm2: origin1 {origin1} origin2 {origin2} caret2 [{}, {}]",
                cr2.origin.y,
                cr2.origin.y + cr2.size.height
            );

            // The freshly-typed bottom line pulled the view down further.
            assert!(
                origin2 < origin1 - 1.0,
                "appending a line at the bottom must scroll the content FURTHER up \
                 (origin y goes more negative); got origin1 {origin1} origin2 {origin2}"
            );
            // And the new caret is still inside the box.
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
/// The same 10-line body in the same 58.8px box, but with NO row cap. An unset
/// area keeps its pure `IntrinsicFill` behavior: it does NOT enter the vertical
/// scroll path, so its over-tall content clips at the edge exactly as it did
/// before this card (the ink origin stays pinned at the box top, offset 0).
/// GREEN before and after the fix; guards the unset case against the new path.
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
            let mut m = mounted_area(area_with(&body, None));
            m.area(|area| {
                area.probe()
                    .caret()
                    .expect("caret installed")
                    .set_position(CaretPos(body.chars().count()))
            }); // caret at end

            let calls = m.frame();
            let bounds = m.bounds();
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);

            eprintln!("[TA-vscroll] arm3: ink_h {ink_h} origin_y {origin_y}");

            assert!(
                ink_h > VIEWPORT_H,
                "fixture sanity: the body must overflow the box (ink {ink_h})"
            );
            assert!(
                (origin_y - (bounds.origin.y + PAD_V)).abs() < 1.0,
                "an UNSET area must NOT scroll — the ink origin stays at bounds.top + \
                 PADDING.top ({}); got {origin_y}. A negative origin means the vertical \
                 scroll path leaked into the unset (IntrinsicFill) case.",
                bounds.origin.y + PAD_V
            );
            assert!(
                m.area(|area| area.vscroll_offset_for_test()).abs() < f32::EPSILON,
                "an UNSET area's ScrollController offset must stay 0; got {}",
                m.area(|area| area.vscroll_offset_for_test())
            );
        });
    });
}

/// **w6-04a2a — the scroll-to-caret line box reads the DISPLAY byte.** A
/// byte-growing case fold (`ΐ` U+0390, 2 bytes, uppercases to `Ϊ́`, 6 bytes)
/// puts every display line three times as far into the paragraph as its model
/// line. The caret's line box (`EditorCore::caret_line_box`, the one copy over
/// both areas) must index the folded paragraph at the display-mapped caret
/// byte: an unmapped model byte lands in the first third of the text, the
/// area scrolls to THAT line, and the painted end-of-text caret sits below the
/// capped viewport. (The equality behind the one copy's empty guard is
/// `editor::caret`'s measured leg.)
#[test]
fn a_case_folded_last_line_caret_stays_inside_the_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let mut registry = openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(&mut registry, openapp_style::__test_resets()).expect("register style owner"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset before mounting editor fixture"); }
            openapp_text::install_default_text_model_registry_factory();
            let body = (0..10).map(|_| "\u{390}\u{390}\u{390}\u{390}").collect::<Vec<_>>().join("\n");
            let folded = body.clone();
            let mut m = mounted_area(move || {
                text_area(EditHistory::new(openapp_text::GapBuffer::from(folded)))
                    .max_rows(Some(MAX_ROWS))
                    .text_transform(openapp_style::TextTransform::Uppercase)
                    .build()
            });
            m.area(|area| area.probe().caret().expect("caret installed").set_position(CaretPos(body.chars().count()))); // end of text (last line)
            let calls = m.frame();
            let bounds = m.bounds();
            let display_len = m.area(|area| area.display_string_for_test().len());
            assert!(
                display_len > body.len() * 2,
                "fixture sanity: the uppercase fold must grow the display (model {} bytes, display {display_len})",
                body.len()
            );
            let ink_h = ink_height(&calls);
            let cr = caret_rect(&calls);
            let viewport_bottom = bounds.origin.y + bounds.size.height;
            assert!(ink_h > VIEWPORT_H, "fixture sanity: the 10-line body must overflow the 3-row viewport (ink {ink_h})");
            assert!(
                cr.origin.y >= bounds.origin.y - 1.0 && cr.origin.y + cr.size.height <= viewport_bottom + 1.0,
                "under a byte-growing case fold the end-of-text caret must stay INSIDE the capped viewport \
                 [{}, {viewport_bottom}]; got caret [{}, {}] — the scroll followed the line at the UNMAPPED \
                 model byte, not the caret's display line",
                bounds.origin.y,
                cr.origin.y,
                cr.origin.y + cr.size.height,
            );
        });
    });
}
