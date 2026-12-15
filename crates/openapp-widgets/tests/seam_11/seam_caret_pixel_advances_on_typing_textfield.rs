//! SA65 boundary test — TextField caret PIXEL x-position advances on
//! keystroke (sibling of SA57's `seam_caret_position_advances_on_typing`
//! which guards the model-side advance).
//!
//! **Producer:** `WidgetApp::on_event(TextInput)` →
//! `TextField::handle_text_input` (SA57 advances `caret.position()`) →
//! `WidgetApp::draw` → `TextField::paint` (SA65 reads
//! `caret.position()` and renders the caret rect at the byte offset
//! via `LaidOutParagraph::caret_rect`).
//!
//! **Consumer:** the recording-painter (`SpyPainter`) sequence of
//! `fill_rect` calls — specifically the caret rect (width = 1.0px,
//! distinguishable from the field's full-bounds background `fill_rrect`).
//!
//! **Post-condition observable:** after each typed USV, the caret
//! rect's `origin.x` recorded on that paint pass is STRICTLY GREATER
//! than the x recorded on the previous paint pass. Over 5 keystrokes,
//! the recorded x sequence is `[x0, x1, x2, x3, x4]` with
//! `x0 < x1 < x2 < x3 < x4`.
//!
//! # The defect this seam guards against (SA65 / Class E #16 — left half)
//!
//! Pre-SA65 main: `text_field.rs::paint` lines 908-919 painted the
//! caret rect at `(text_origin.x, ...)` — a constant. Typing into the
//! TextField correctly advanced `caret.position()` (SA57 fix) AND
//! updated the model, but the visible caret rectangle never moved. The
//! model→signal seam (SA57) and the model→pixel seam (SA65) are
//! siblings of the same caret-input-to-render pipeline.
//!
//! # Mutation-resistance witness (load-bearing per SA65 spec)
//!
//! Reverting the SA65 paint fix (re-pinning caret rect x at
//! `text_origin.x`) turns this test RED — the recorded x sequence is
//! `[k, k, k, k, k]` (constant), failing the strict-monotonic check
//! on the second keystroke.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton worker (mirrors sibling SA57 seam test) ──────────────

use openapp_widgets_testkit::on_main;

// ── SpyPainter ─────────────────────────────────────────────────────
//
// Lightweight recording painter that captures every `fill_rect` rect.
// The caret rect has width == `TextField::CARET_WIDTH` (== 1.0px) which
// is far narrower than the field's full-bounds background `fill_rrect`
// (which goes through `fill_rrect`, not `fill_rect`) — the only
// `fill_rect` call in the TextField paint body is the caret rect.

struct SpyPainter {
    fill_rect_calls: Vec<Rect>,
}

impl SpyPainter {
    fn new() -> Self {
        Self {
            fill_rect_calls: Vec::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for SpyPainter {}
impl Painter for SpyPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &openapp_paint::Paint,
    ) {
        self.fill_rect_calls.push(rect);
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &openapp_paint::Path, _: &openapp_paint::Paint) {}
    fn stroke_path(
        &mut self,
        _: &openapp_paint::Path,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn openapp_paint::Paragraph,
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
    fn draw_shadow(&mut self, _: &openapp_paint::Path, _: &openapp_paint::Shadow) {}
}

fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// Find the narrow caret rect in a recorded fill_rect sequence. The
/// caret rect has width 1.0 (`TextField::CARET_WIDTH`). Any other
/// fill_rect would be much wider; the caret rect is unambiguous.
fn find_caret_x(rects: &[Rect]) -> Option<f32> {
    rects
        .iter()
        .rev()
        .find(|r| r.size.width <= 2.0)
        .map(|r| r.origin.x)
}

/// **SA65 — TextField caret x-coordinate advances on each keystroke.**
///
/// Drive 5 ASCII keystrokes through a real click → focus → typing
/// sequence; on each pass capture the caret rect's `origin.x`; assert
/// the resulting 5-element x-sequence is strictly monotonically
/// increasing.
#[test]
fn seam_textfield_caret_pixel_x_advances_strict_monotonic() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };

        // Warmup paint: populate WidgetBounds so the click hit-tests.
        // Also gets the caret installed via __register_text_model.
        let mut warmup = SpyPainter::new();
        app.draw(WindowId::MAIN, &mut warmup, viewport);

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        let click_pos = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Type 5 USVs; after each, paint into a fresh SpyPainter and
        // capture the caret rect's x.
        let mut caret_xs: Vec<f32> = Vec::with_capacity(5);
        for ch in ['a', 'b', 'c', 'd', 'e'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );

            let mut spy = SpyPainter::new();
            app.draw(WindowId::MAIN, &mut spy, viewport);

            let x = find_caret_x(&spy.fill_rect_calls).unwrap_or_else(|| {
                panic!(
                    "SA65 BINDING — TextField paint must emit at least \
                     one narrow fill_rect (the caret). Pre-SA65 the \
                     caret WAS emitted but at hardcoded x; if no narrow \
                     fill_rect at all, the caret block is gone entirely. \
                     Recorded rects: {:?}",
                    spy.fill_rect_calls
                )
            });
            caret_xs.push(x);
        }

        // PRE-condition sanity: model received the keystrokes.
        assert_eq!(
            handle.text(),
            "abcde",
            "SA57 sanity (sibling): TextField model must accumulate \
             keystrokes; SA65 is meaningless if SA57 regresses."
        );

        // POST-condition: strict monotonic x advance.
        for i in 1..caret_xs.len() {
            assert!(
                caret_xs[i] > caret_xs[i - 1],
                "SA65 BINDING — TextField caret pixel x MUST advance \
                 on each keystroke. Sequence: {:?}. Failed at index {} \
                 ({} not strictly greater than {}). Pre-SA65 main: \
                 sequence was constant `[k, k, k, k, k]` because \
                 text_field.rs::paint pinned caret_rect.x at \
                 text_origin.x regardless of caret.position(). Closes \
                 Class E #16 (TextField half).",
                caret_xs,
                i,
                caret_xs[i],
                caret_xs[i - 1],
            );
        }
    });
}
