//! **Card B4 — the widget↔engine hit-test / geometry EQUIVALENCE property.**
//!
//! Over a dense mixed corpus (splits, multi-column, page / column breaks, empty
//! paragraphs, an atomic rule) this pins the ONE invariant the whole paged
//! campaign rests on: the widget's OWN geometry (`paged_block_fragments_for_test`
//! / `block_rects`) and its hit-test round-trip AGREE with engine truth (the A1
//! `DocPageLayout::slices_for_block` layer, reached via `with_page_layout`).
//!
//! For every corpus, in paged presentation, and for every block:
//!   * the widget's per-fragment enumeration matches the engine's slices
//!     field-for-field (page, column, first-line, line-count) — the A1 oracle;
//!   * `block_rects` returns exactly one fragment per engine slice, page-tagged;
//!   * clicking the CENTRE of each text fragment's FIRST line resolves (through
//!     the SAME `caret_at_point` a `MouseDown` runs) to a caret IN that block,
//!     whose painted caret bar lands back on that fragment's first line — and
//!     across a split block the resolved byte offset increases fragment-by-
//!     fragment (later fragment ⇒ later line ⇒ later byte: the "expected line").
//!
//! A continuous cross-check pins the same click→block round-trip on the linear
//! axis. Case counts are kept small (deterministic corpora, not a fuzz loop) so
//! the whole file stays nextest-fast.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_platform::{EventResult, Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_text::{BlockId, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const CARET_W: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;

/// A tall/wide viewport so every page card is on-screen at scroll 0.
const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 560.0,
        height: 3000.0,
    },
};

fn compact_setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(420.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(columns)
        .with_column_gap(18.0)
}

/// Long text that wraps into many lines so ONE paragraph overflows a page /
/// column and splits across the boundary.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..44 {
        s.push_str(&format!("Segment {i} of a long wrapping paragraph. "));
    }
    s
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping + caret/selection caches run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before every paint, as the sibling
// `rda_paged_caret.rs` fixture does — a repaint after a click re-prepares so
// the caret/selection caches track the interaction.
fn paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    geo.prepare(area, bounds);
    openapp_widgets_testkit::paint_into_mock_focused(&*area, bounds)
}

fn dispatch(scope: &SignalScope, w: &dyn Widget, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

fn caret_bars(mock: &MockPainter) -> Vec<Rect> {
    let caret = openapp_style::defaults::rich_doc_area(&Theme::light()).caret;
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint }
                if (rect.size.width - CARET_W).abs() < 0.2
                    && paint_solid_color(paint) == Some(caret) =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

/// One block the corpus builder captured: its absolute index, id, and whether
/// it is an ATOMIC block (rule/embed — no caret, one weightless fragment).
struct Cap {
    index: usize,
    id: BlockId,
    atomic: bool,
}

/// Build a corpus model + its captured block list. `next_index` tracks the
/// absolute entry index every push advances (paragraphs, breaks AND rules all
/// occupy an index).
struct Corpus {
    model: openapp_text::SharedRichDocModel,
    caps: Vec<Cap>,
}

fn corpus_single_column_mixed() -> Corpus {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(1)));
    let mut caps = Vec::new();
    let mut idx = 0usize;
    let para = |m: &mut RichDocModel, caps: &mut Vec<Cap>, idx: &mut usize, t: &str| {
        let id = m.push_paragraph(t, RichStyle::plain());
        caps.push(Cap {
            index: *idx,
            id,
            atomic: false,
        });
        *idx += 1;
    };
    para(&mut m, &mut caps, &mut idx, "Intro paragraph.");
    para(&mut m, &mut caps, &mut idx, &long_para()); // splits across pages
    para(&mut m, &mut caps, &mut idx, ""); // empty (weightless)
    m.push_page_break();
    idx += 1;
    para(&mut m, &mut caps, &mut idx, "After the forced break.");
    let rule = m.push_rule();
    caps.push(Cap {
        index: idx,
        id: rule,
        atomic: true,
    });
    idx += 1;
    para(&mut m, &mut caps, &mut idx, "Final tail paragraph here.");
    Corpus {
        model: openapp_text::SharedRichDocModel::new(m),
        caps,
    }
}

fn corpus_two_column() -> Corpus {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(2)));
    let mut caps = Vec::new();
    let mut idx = 0usize;
    let para = |m: &mut RichDocModel, caps: &mut Vec<Cap>, idx: &mut usize, t: &str| {
        let id = m.push_paragraph(t, RichStyle::plain());
        caps.push(Cap {
            index: *idx,
            id,
            atomic: false,
        });
        *idx += 1;
    };
    para(&mut m, &mut caps, &mut idx, &long_para()); // splits across columns/pages
    m.push_column_break();
    idx += 1;
    para(&mut m, &mut caps, &mut idx, "Second column paragraph.");
    para(&mut m, &mut caps, &mut idx, "Another short paragraph.");
    Corpus {
        model: openapp_text::SharedRichDocModel::new(m),
        caps,
    }
}

/// The property, run over one corpus in PAGED mode. The corpus is BUILT inside
/// `on_main` (its `Rc<RefCell<..>>` is not `Send`, so it must be minted on the
/// worker thread that owns the signals runtime).
fn run_paged_equivalence(build: fn() -> Corpus) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let corpus = build();
            let model = corpus.model;
            let mut area = rich_doc_area_shared(model.clone()).paged(true);
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);

            for cap in &corpus.caps {
                // ── ENGINE TRUTH: the A1 slice layer for this block. ──
                let engine: Vec<(usize, u32, usize, usize)> = area
                    .handle()
                    .with_page_layout(|pl| {
                        pl.slices_for_block(cap.id)
                            .iter()
                            .map(|(p, s)| (*p, s.column, s.first_line, s.line_count))
                            .collect()
                    })
                    .expect("paged");

                // ── WIDGET enumeration must match the engine field-for-field. ──
                let frags = area.probe_paged_block_fragments(cap.index);
                assert_eq!(
                    frags.len(),
                    engine.len(),
                    "block {}: widget fragment count == engine slice count",
                    cap.index
                );
                for (fi, (f, e)) in frags.iter().zip(engine.iter()).enumerate() {
                    assert_eq!(
                        (f.page, f.column, f.first_line, f.line_count),
                        *e,
                        "block {} fragment {fi}: widget (page,col,first_line,line_count) == engine",
                        cap.index
                    );
                }

                // ── block_rects agrees on fragment count + page tags. ──
                let rects = area.handle().block_rects(cap.id);
                assert_eq!(
                    rects.len(),
                    engine.len(),
                    "block {}: block_rects fragment count == engine slice count",
                    cap.index
                );
                for (fi, (r, e)) in rects.iter().zip(engine.iter()).enumerate() {
                    assert_eq!(
                        r.page,
                        Some(e.0),
                        "block {} fragment {fi}: block_rects page tag == engine page",
                        cap.index
                    );
                }

                if cap.atomic {
                    // An atomic block enumerates exactly one weightless fragment
                    // and never panics the geometry walk; it holds no caret.
                    assert_eq!(frags.len(), 1, "atomic block is one fragment");
                    assert_eq!(frags[0].line_count, 0, "atomic fragment is weightless");
                    continue;
                }

                // ── HIT-TEST ROUND-TRIP over each TEXT fragment's first line. ──
                let mut last_byte: Option<usize> = None;
                for (fi, f) in frags.iter().enumerate() {
                    if f.line_count == 0 {
                        // Weightless (empty paragraph): no line to click.
                        continue;
                    }
                    // Click the centre of the fragment's first painted line.
                    let click: openapp_geo::Point = openapp_geo::space::Point::new(
                        f.paint_origin.x + 5.0,
                        f.clip_top_window + (f.clip_height.min(18.0) * 0.5).max(3.0),
                    );
                    assert_eq!(
                        dispatch(&scope, &area, &{
                            let __w606_input_0 = click.x;
                            let __w606_input_1 = click.y;
                            let x: f32 = __w606_input_0;
                            let y: f32 = __w606_input_1;

                            openapp_platform::input_recipe::MouseDown {
                                pos: openapp_geo::space::Point::new(x, y),
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build()
                        }),
                        EventResult::Handled,
                        "block {} fragment {fi}: click handled",
                        cap.index
                    );
                    let caret = area.probe().doc_caret();
                    assert_eq!(
                        caret.block, cap.index,
                        "block {} fragment {fi}: click lands the caret IN this block",
                        cap.index
                    );

                    // The painted caret bar lands back on THIS fragment's first
                    // line (window y within a line height of the fragment top).
                    let mock = paint(&mut area, &mut area_geo, TALL);
                    let bars = caret_bars(&mock);
                    assert_eq!(
                        bars.len(),
                        1,
                        "block {} fragment {fi}: exactly one caret bar",
                        cap.index
                    );
                    assert!(
                        (bars[0].origin.y - f.clip_top_window).abs() < 30.0,
                        "block {} fragment {fi}: caret bar y {} lands on the fragment's \
                         first line (top {})",
                        cap.index,
                        bars[0].origin.y,
                        f.clip_top_window
                    );

                    // "Expected line": across a split block the resolved byte
                    // offset strictly increases fragment-by-fragment.
                    if let Some(prev) = last_byte {
                        assert!(
                            caret.pos.0 > prev,
                            "block {} fragment {fi}: a later fragment's first line \
                             resolves to a LATER byte ({} > {prev})",
                            cap.index,
                            caret.pos.0
                        );
                    }
                    last_byte = Some(caret.pos.0);
                }
            }
        });
    });
}

#[test]
fn paged_equivalence_single_column_mixed() {
    run_paged_equivalence(corpus_single_column_mixed);
}

#[test]
fn paged_equivalence_two_column() {
    run_paged_equivalence(corpus_two_column);
}

/// Continuous cross-check: the same click→block round-trip on the linear axis,
/// using the widget's continuous view-transform geometry as the click source.
#[test]
fn continuous_click_to_block_round_trip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A plain multi-paragraph document (no page setup — continuous).
            let mut m = RichDocModel::new();
            let mut ids = Vec::new();
            for i in 0..8 {
                ids.push(m.push_paragraph(
                    &format!("Continuous paragraph number {i}."),
                    RichStyle::plain(),
                ));
            }
            let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m));
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);

            for (idx, _id) in ids.iter().enumerate() {
                let p = area.probe_view_transform(idx).expect("continuous probe");
                let click: openapp_geo::Point = openapp_geo::space::Point::new(
                    p.window_origin.x + 5.0,
                    p.window_origin.y + 6.0,
                );
                dispatch(&scope, &area, &{
                    let __w606_input_0 = click.x;
                    let __w606_input_1 = click.y;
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
                    area.probe().doc_caret().block,
                    idx,
                    "continuous click lands the caret in block {idx}"
                );
            }
        });
    });
}
