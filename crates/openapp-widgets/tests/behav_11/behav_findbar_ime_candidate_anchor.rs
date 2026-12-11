//! Card **AN-findbar-candidate-anchor** (P2) — behavioral IME candidate-window
//! anchor witnesses for the ⌘F find bar's embedded search / replace fields.
//!
//! The bug: the find bar embeds real `TextField<EditHistory<openapp_text::GapBuffer>>` search +
//! replace inputs (drained into the arena via `overlay_register_children` so
//! they own a live `Caret` + take IME), but the OS IME candidate window never
//! anchors to their caret. The find-bar overlay paints its field carets
//! DIRECTLY through the popup overlay pass (never through `paint_subtree`), so
//! those field arena nodes carry NO committed `self.bounds` and NO laid-out
//! `CaretView` paragraph. The step-7 publisher `Runtime::publish_ime_cursor_area`
//! resolves the caret rect from `self.bounds.get(focused_id)` — which is `None`
//! for a find-bar field — so it bails and `set_ime_cursor_area` is NEVER fired.
//! A CJK/JP/KR user composing in ⌘F sees the candidate window dock at the
//! window origin / top-left (the CoWriter bug class this campaign started from).
//!
//! ## Band-aid-immune observable
//!
//! The find bar paints its VISIBLE caret as a thin vertical `FillRect` (width
//! `CARET_WIDTH`, the theme's caret width) inside the focused field's sub-rect — the glyph the
//! user actually sees. These witnesses drive the REAL production pipeline
//! (`Runtime::tick`: dispatch → flush → layout → paint, which runs the step-7
//! `publish_ime_cursor_area` AND the find-bar caret paint in the SAME frame),
//! capture the `set_ime_cursor_area` rect via `set_ime_cursor_area_request`, and
//! assert it EQUALS the visible caret `FillRect` recorded by the same paint pass.
//! Two independent code paths (the paint caret + the IME publish) resolving the
//! same on-screen caret glyph: if the publish is missing (RED at HEAD) the
//! captured rect is absent and the equality fails.
//!
//! Additional independent facts (none a source string / return-value proxy):
//!   - the captured rect lies INSIDE the field's live SSOT sub-rect
//!     (`find_bar_region_rect_for_test(SearchField|ReplaceField)`),
//!   - it is at the window's top-RIGHT (where the bar anchors), NOT the origin,
//!   - its x ADVANCES as text is typed (it tracks the CARET glyph, not a static
//!     field anchor),
//!   - it is width `CARET_WIDTH` (a caret sliver, not the whole field box).
//!
//! ## RED at HEAD
//! `publish_ime_cursor_area` bails on the missing field bounds → no rect is
//! captured → the equality + not-origin assertions fail (the candidate window
//! is never anchored). GREEN once the publisher routes a find-bar field's caret
//! rect through the overlay (the SAME geometry `FindBar::paint` strokes the
//! visible caret at).
//!
//! ## AP#18 revert-replay
//! Neuter the find-bar branch in `publish_ime_cursor_area` (return `None` from
//! the overlay caret-rect path) → the captured rect goes absent again → these
//! re-RED at the equality / presence assertion.
//!
//! ## Adversarial input
//! CJK (multi-byte), astral emoji (surrogate pair / 4-byte UTF-8), combining
//! marks — proving the caret-byte math anchors the candidate window at the true
//! glyph advance, matching the visible caret for non-ASCII composition.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// The find bar's visible caret rule width — the theme's `caret_width` (the
/// stock theme here). The caret is the ONLY thin-vertical `FillRect` inside a
/// field sub-rect (the field fill is a `fill_rrect`; the bar bottom border is
/// a wide `fill_rect`). One caret width, the theme's.
const CARET_WIDTH: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;

/// Install both registry factories once per test binary — the embedded search /
/// replace `TextField`s allocate their live `Caret` from the text-model registry
/// at `insert_dyn` (`register_text_model`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A fresh per-window [`Runtime`] with one document [`TextField`] root, in a
/// wide viewport so the top-right-anchored find bar lays out. Installs an en-US
/// translator so labels resolve (mirrors the sibling find-bar harnesses).
fn make_runtime_with_document(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Center of a find-bar control `region` on the SURFACED bar, from the LIVE
/// region SSOT (`Runtime::find_bar_region_rect_for_test`).
fn region_center(runtime: &Runtime, region: FindBarRegion, replace_mode: bool) -> Point {
    let rect = runtime
        .find_bar_region_rect_for_test(region, replace_mode)
        .expect("surfaced find bar must expose the control region from live geometry");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// Drive ONE full `Runtime::tick` (dispatch + flush + layout + paint, incl. the
/// step-7 IME publish) into a `MockPainter`; return the recorded op-stream.
fn tick_into_mock(runtime: &mut Runtime, events: &[UiEvent]) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.tick(events, VIEWPORT, &mut painter as &mut dyn Painter);
    painter.calls
}

/// Inclusive containment (a caret sliver may sit on the field's inset edge).
fn rect_within<S>(inner: openapp_geo::space::Rect<S>, outer: openapp_geo::space::Rect<S>) -> bool {
    const EPS: f32 = 0.5;
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}

/// Every `FillRect` that is a visible caret rule (thin vertical, width
/// `CARET_WIDTH`, taller than wide) inside `field_rect`.
fn caret_rules(
    calls: &[PaintCall],
    field_rect: Rect,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    const EPS: f32 = 0.01;
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, .. } => {
                let thin_vertical = (rect.size.width - CARET_WIDTH).abs() < EPS
                    && rect.size.height > rect.size.width;
                (thin_vertical && identity_overlay_contains_paint(field_rect, *rect))
                    .then_some(*rect)
            }
            _ => None,
        })
        .collect()
}

// This native FindBar overlay has no ancestor scroll/transform.
// Compare its Window IME anchor against raw Committed painter geometry independently.
fn rects_approx_eq(
    a: openapp_geo::space::Rect<openapp_geo::space::Window>,
    b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    const EPS: f32 = 0.5;
    (a.origin.x - b.origin.x).abs() < EPS
        && (a.origin.y - b.origin.y).abs() < EPS
        && (a.size.width - b.size.width).abs() < EPS
        && (a.size.height - b.size.height).abs() < EPS
}

/// Install a capturing `set_ime_cursor_area_request` sink; returns the shared
/// cell holding the most recently published candidate-window rect.
fn capture_ime_cursor_area(runtime: &mut Runtime) -> Rc<Cell<Option<Rect>>> {
    let captured: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
    let sink = Rc::clone(&captured);
    runtime.bind_window_sink(std::rc::Rc::new(
        openapp_widgets_testkit::RecordingWindowSink::with_observer({
            let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                Rc::new(move |rect| sink.set(Some(rect)));
            std::rc::Rc::new(move |event| match event {
                openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                    callback(value);
                    true
                }
                _ => true,
            })
        }),
    ));
    captured
}

// ── SEARCH FIELD — the candidate window anchors to the caret glyph ───────────
//
// Adversarial: a CJK query (multi-byte). After ⌘F auto-focuses the search
// field and the user composes text, the published candidate-window rect must
// equal the visible caret `FillRect`, sit inside the search field, be at the
// top-right (NOT origin), and advance with the caret.
#[test]
fn search_field_candidate_window_anchors_to_caret_glyph() {
    on_main(|| {
        let (mut runtime, _doc) = make_runtime_with_document(wid(9301), "hello world");
        let captured = capture_ime_cursor_area(&mut runtime);

        // ⌘F: surface + auto-focus the search field. Step-7 publishes the
        // empty-query caret anchor.
        let _ = tick_into_mock(
            &mut runtime,
            &[{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            }],
        );
        let empty_anchor = captured
            .get()
            .expect("⌘F must anchor the IME candidate window at the (empty) search caret");

        // Compose a real CJK query. The dispatch pokes the caret-dirty bit; the
        // step-7 publisher re-anchors at the advanced caret in the SAME paint
        // pass that draws the visible caret.
        let calls = tick_into_mock(
            &mut runtime,
            &[{
                let __w606_input_0 = "検索";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }],
        );
        let anchor = captured
            .get()
            .expect("composing into the search field must anchor the candidate window");

        let search_rect = runtime
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
            .expect("surfaced bar exposes the search-field rect");
        let carets = caret_rules(&calls, search_rect);
        assert_eq!(
            carets.len(),
            1,
            "exactly one visible caret rule must paint inside the focused search field"
        );
        let caret_glyph = carets[0];

        // (1) The candidate window anchors EXACTLY at the visible caret glyph.
        assert!(
            rects_approx_eq(anchor, caret_glyph),
            "AN: the IME candidate-window rect {anchor:?} must equal the visible \
             search-caret glyph {caret_glyph:?} painted this frame (the OS \
             candidate window must dock at the caret, not the window origin). \
             RED at HEAD: publish_ime_cursor_area bails on the find-bar field's \
             missing bounds, so no rect is captured."
        );
        // (2) Inside the search field, NOT the origin, at the top-right.
        assert!(
            rect_within(anchor, search_rect),
            "the anchor {anchor:?} must lie inside the search field {search_rect:?}"
        );
        assert!(
            anchor.origin.x > VIEWPORT.width * 0.5 && anchor.origin.y < 60.0,
            "the anchor {anchor:?} must be at the window's top-right (the bar's \
             anchored corner), NOT the origin/top-left"
        );
        // (3) A caret sliver, not the whole field box.
        assert!(
            (anchor.size.width - CARET_WIDTH).abs() < 0.5,
            "the anchor {anchor:?} must be a caret sliver (width {CARET_WIDTH}), \
             not the whole field box"
        );
        // (4) It TRACKS the caret: composing advanced x past the empty position.
        assert!(
            anchor.origin.x > empty_anchor.origin.x + 1.0,
            "the anchor x must advance with the caret: empty {empty:?} → composed \
             {anchor:?} (a static field anchor would not move)",
            empty = empty_anchor,
        );
    });
}

// ── SEARCH FIELD — astral emoji (surrogate pair / 4-byte UTF-8) ──────────────
//
// The caret-byte math must land the candidate window at the true glyph advance
// for a 4-byte scalar, matching the visible caret (no mid-scalar / UTF-16 slip).
#[test]
fn search_field_candidate_window_anchors_with_astral_emoji() {
    on_main(|| {
        let (mut runtime, _doc) = make_runtime_with_document(wid(9302), "doc");
        let captured = capture_ime_cursor_area(&mut runtime);

        let _ = tick_into_mock(
            &mut runtime,
            &[{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            }],
        );
        // U+1D54F MATHEMATICAL DOUBLE-STRUCK CAPITAL X (astral) + a combining
        // mark on an ASCII base ("e" + U+0301 COMBINING ACUTE ACCENT).
        let calls = tick_into_mock(
            &mut runtime,
            &[{
                let __w606_input_0 = "𝕏e\u{0301}";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }],
        );
        let anchor = captured
            .get()
            .expect("astral/combining composition must still anchor the candidate window");

        let search_rect = runtime
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
            .expect("surfaced bar exposes the search-field rect");
        let carets = caret_rules(&calls, search_rect);
        assert_eq!(carets.len(), 1, "one visible search caret must paint");
        assert!(
            rects_approx_eq(anchor, carets[0]),
            "AN (astral): the candidate-window rect {anchor:?} must equal the \
             visible caret glyph {glyph:?} even for a surrogate-pair / combining \
             composition",
            glyph = carets[0],
        );
    });
}

// ── REPLACE FIELD — the candidate window anchors to the row-2 replace caret ──
#[test]
fn replace_field_candidate_window_anchors_to_caret_glyph() {
    on_main(|| {
        let (mut runtime, _doc) = make_runtime_with_document(wid(9303), "hello world");
        let captured = capture_ime_cursor_area(&mut runtime);

        // ⌘F, then toggle replace mode via the disclosure chevron, then PAINT so
        // the taller two-row bar's content-bounds are committed (the MouseDown
        // find-bar arm consults them to classify an inside-click).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        runtime.layout(VIEWPORT);
        let disc = region_center(&runtime, FindBarRegion::Disclosure, false);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = disc.x;
            let __w606_input_1 = disc.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = tick_into_mock(&mut runtime, &[]);

        // Click into the row-2 replace field to focus it (the runtime's
        // click-to-focus arm flips pseudo::FOCUS via apply_focus_transition).
        let field_c = region_center(&runtime, FindBarRegion::ReplaceField, true);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = field_c.x;
            let __w606_input_1 = field_c.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        // Compose into the focused replace field; the step-7 publisher anchors
        // at the replace caret in the SAME paint that draws it.
        let calls = tick_into_mock(
            &mut runtime,
            &[{
                let __w606_input_0 = "置換";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }],
        );
        let anchor = captured
            .get()
            .expect("composing into the replace field must anchor the candidate window");

        let replace_rect = runtime
            .find_bar_region_rect_for_test(FindBarRegion::ReplaceField, true)
            .expect("replace-mode bar exposes the replace-field rect");
        let carets = caret_rules(&calls, replace_rect);
        assert_eq!(
            carets.len(),
            1,
            "exactly one visible caret rule must paint inside the focused replace field"
        );
        assert!(
            rects_approx_eq(anchor, carets[0]),
            "AN: the candidate-window rect {anchor:?} must equal the visible \
             REPLACE-field caret glyph {glyph:?} (row 2), not the window origin",
            glyph = carets[0],
        );
        assert!(
            rect_within(anchor, replace_rect),
            "the anchor {anchor:?} must lie inside the replace field {replace_rect:?} (row 2)"
        );
        // Row-2 replace caret sits BELOW the row-1 search field — the anchor
        // must be in the second row, distinguishing it from the search anchor.
        let search_rect = runtime
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
            .expect("bar exposes the search-field rect");
        assert!(
            anchor.origin.y > search_rect.origin.y + search_rect.size.height,
            "the replace anchor {anchor:?} must sit in row 2, below the search \
             field {search_rect:?}"
        );
    });
}

// ── GATING — the anchor uses the find-bar geometry ONLY while a find-bar
//    field is focused. With the bar surfaced but focus released to the
//    document, the candidate window anchors to the DOCUMENT caret (the leaf
//    path), NOT the top-right bar geometry.
#[test]
fn candidate_anchor_gated_on_find_bar_field_focus() {
    on_main(|| {
        let (mut runtime, doc) = make_runtime_with_document(wid(9304), "hello world");
        let captured = capture_ime_cursor_area(&mut runtime);

        // Surface + focus the search field; confirm the anchor is at the bar.
        let _ = tick_into_mock(
            &mut runtime,
            &[{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            }],
        );
        let search_rect = runtime
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, false)
            .expect("surfaced bar exposes the search-field rect");
        let bar_anchor = captured.get().expect("⌘F anchors at the search caret");
        assert!(
            rect_within(bar_anchor, search_rect),
            "precondition: with the search field focused the anchor {bar_anchor:?} \
             is inside the top-right search field {search_rect:?}"
        );

        // Release focus to the document via an OUTSIDE-bar click (the bar stays
        // surfaced; native find bars do not close on an outside click). Then
        // type into the document + tick so step 7 re-anchors.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 100.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc),
            "precondition: the outside click moves focus to the document field"
        );
        let _ = tick_into_mock(
            &mut runtime,
            &[{
                let __w606_input_0 = "x";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }],
        );
        let doc_anchor = captured
            .get()
            .expect("with the document focused the candidate window anchors at the document caret");

        // The document caret is at the field's text position (top-left region),
        // well LEFT of the top-right search field — proving the find-bar
        // geometry is NOT used when a non-find-bar field is focused.
        assert!(
            doc_anchor.origin.x < search_rect.origin.x,
            "AN gating: with focus released to the document, the anchor \
             {doc_anchor:?} must be the DOCUMENT caret (left of the search field \
             at x {sx}), NOT the top-right find-bar geometry",
            sx = search_rect.origin.x,
        );
    });
}

#[test]
fn search_field_has_prepared_paragraph_and_bounds_before_first_overlay_paint() {
    on_main(|| {
        let (mut runtime, _) = make_runtime_with_document(wid(9312), "searchable document");
        runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        runtime.prepare_geometry();
        let search = runtime
            .focus()
            .focused()
            .expect("search field focused")
            .id();
        let bounds = runtime
            .bounds_for_test_support()
            .get(search)
            .expect("embedded field has committed bounds");
        assert!(bounds.origin.x > 100.0 && bounds.size.width > 0.0);
        let field = runtime
            .widget::<TextField<EditHistory<openapp_text::GapBuffer>>>(search)
            .expect("focused embedded text field");
        assert!(
            field.probe().paragraph().is_some(),
            "first input must not depend on painting the overlay"
        );
    });
}

// Same explicit overlay identity premise as the IME equality oracle above.
fn identity_overlay_contains_paint(
    outer: openapp_geo::space::Rect<openapp_geo::space::Window>,
    inner: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    const EPS: f32 = 0.5;
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}
