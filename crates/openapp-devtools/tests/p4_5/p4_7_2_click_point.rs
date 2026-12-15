//! **P4.7.2 — AP#15 RED pixel-witness: click-point on the pointer
//! dispatch path.**
//!
//! ARCH §15.5 (live L6083): the Hit-Test Replay pane "Shows **the click
//! point**, the propagation path …". At HEAD the pane renders only
//! `hops=N` + `handled_by` (`hit_test_replay.rs:145-148`); the
//! `event::dispatch` producer span carries only `target` + `kind`
//! (`dispatch.rs:139-143`); and `PointerDispatch` (`panes.rs:345-358`)
//! has NO positional field. So the §15.5 question "where was the click"
//! is unanswerable — the coordinate is neither emitted, materialized,
//! nor rendered.
//!
//! These witnesses PROVE that gap empirically through a **production-shape
//! drive** (`HeadlessHarness::new` → in-tick step-1 event drain via the
//! P4.4.6b Seam-A `tick_with_events` → real `Runtime::tick`) and assert
//! **rendered output** — the producer-populated ring fact (Witness 1) and
//! the painted pane-row geometry (Witness 2, the load-bearing pixel
//! witness). NEVER `open_secondary_window`; NEVER a "the span fired"
//! mechanism assertion.
//!
//! Acceptance: when Steps A–C of the card land (producer emits
//! `pos_x`/`pos_y`; `PointerDispatch` gains `click_point: Option<Point>`;
//! the pane row appends the `(x,y)` coordinate), BOTH witnesses go GREEN.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::HitTestReplay;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, HitTestReplayPaneWidget,
};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter};
use openapp_paint::{Color, Paint, Painter, Paragraph};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent};
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ─── Minimal full-surface clickable root — the center MouseDown hit-tests
//     to it (non-empty target path → production `event::dispatch` span
//     fires, `dispatch.rs:128`). Mirrors the P4.4.6b `CrossPaneRoot` shape,
//     stripped to just the hit-test obligation. ────────────────────────────
struct ClickRoot;

impl Renderable for ClickRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}
impl Widget for ClickRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "ClickRoot"
    }
}

// ─── Shared drive: populate the live ring with one production-shape
//     MouseDown dispatch at the surface center (400, 300 for DEFAULT_SIZE)
//     via the P4.4.6b Seam-A in-tick step-1 drain (`tick_with_events`).
//     This is the *production* `event::dispatch` SpanEnter path
//     (`dispatch.rs:139`), NOT the `dispatch_event` shim, NOT a
//     synthesized `Trace::Event`. ────────────────────────────────────────

/// Expected click coordinate for a `center_mouse_down(DEFAULT_SIZE)`
/// drive: `(width/2, height/2)` = `(400, 300)`.
const EXPECT_X: f32 = DEFAULT_SIZE.width / 2.0; // 400.0
const EXPECT_Y: f32 = DEFAULT_SIZE.height / 2.0; // 300.0

/// Drive one production-shape MouseDown through the in-tick step-1 drain
/// so the production `event::dispatch` span lands in the live shared ring.
fn drive_center_mouse_down() {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new(|| WidgetApp::root(ClickRoot));
    let mut harness: HeadlessHarness<WidgetApp> = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Warmup tick so the root lays out — then the center MouseDown
    // hit-tests to it (non-empty target path → production event::dispatch
    // fires). Mirrors the P4.4.6b SC-7 warmup (`p4_4_6b:896`).
    let _ = harness.tick();
    let ev = {
        let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
        openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
            __w606_size.width / 2.0,
            __w606_size.height / 2.0,
        ))
        .build()
    };
    harness.tick_with_events(std::slice::from_ref(&ev));
}

// ─── Witness 1 (AC-1) — producer → ring, real producer ─────────────────
//
// Asserts the §15.3-additive `pos_x` / `pos_y` f64 fields are present on
// the production `event::dispatch` SpanEnter record and carry the driven
// coordinate. Read off the RAW record fields (NOT `PointerDispatch.click_point`,
// which does not exist at HEAD) so the witness COMPILES and is RED *by
// assertion*, never by compile-break (a compile-break would take the whole
// binary down and mask Witness 2).
//
// **RED at HEAD:** `dispatch.rs:139-143` opens the span with only `target`
// + `kind` — no `pos_x`/`pos_y` field is ever emitted, so the find below
// returns `None` and the assert fires.
#[test]
fn click_point_reaches_ring_through_real_producer() {
    on_main(|| {
        drive_center_mouse_down();

        // Read the most-recent production `event::dispatch` SpanEnter and
        // pull its `pos_x` / `pos_y` f64 fields off the raw record.
        let coord: Option<(f64, f64)> = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "event::dispatch")
                .filter_map(|r| {
                    let px = r.fields.iter().find_map(|(k, v)| match v {
                        OwnedFieldValue::F64(n) if k == "pos_x" => Some(*n),
                        _ => None,
                    });
                    let py = r.fields.iter().find_map(|(k, v)| match v {
                        OwnedFieldValue::F64(n) if k == "pos_y" => Some(*n),
                        _ => None,
                    });
                    match (px, py) {
                        (Some(x), Some(y)) => Some((x, y)),
                        _ => None,
                    }
                })
                .last()
        })
        .flatten();

        let (x, y) = coord.expect(
            "P4.7.2 AC-1: the production event::dispatch span MUST carry pos_x / pos_y f64 \
             fields (the §15.3-additive click-point encoding) so the §15.5 'where was the \
             click' question is answerable. At HEAD dispatch.rs:139-143 opens the span with \
             only `target` + `kind`, so the coordinate never reaches the ring. Carry \
             pos_x/pos_y on the pointer-event arm of the span open (Step A).",
        );

        // f32 -> f64 widen is exact for these integral coords; allow a
        // tiny tolerance for the documented widen.
        assert!(
            (x - f64::from(EXPECT_X)).abs() < 0.5 && (y - f64::from(EXPECT_Y)).abs() < 0.5,
            "P4.7.2 AC-1: event::dispatch pos_x/pos_y must equal the driven click \
             coordinate ({EXPECT_X}, {EXPECT_Y}); got ({x}, {y})."
        );
    });
}

// ─── Witness 2 (AC-2) — pane PIXEL render, the acceptance proof ─────────
//
// After the same production-shape drive, paint `HitTestReplayPaneWidget`
// through the PRODUCTION paint body (`Renderable::paint`) and assert the
// rendered click-coordinate text is present in the painted row.
//
// Glyph IDENTITY is not reachable through the object-safe `Paragraph`
// trait (it exposes only `intrinsic_size` / `glyph_count`, no text), so we
// witness the RENDERED GEOMETRY: the row paragraph the pane handed the
// painter is STRICTLY WIDER than the HEAD-shape `hops`-only row for the
// same dispatch. The coordinate substring `@(400,300)` is inserted into
// the row (`hit_test_replay.rs:145-148` → card Step C), so the shaped row
// width grows by the rendered width of that inserted text. Both the pane
// row and the control are shaped by the SAME real Skia shaper
// (`LaidOutParagraph`), so the comparison is deterministic.
//
// **RED at HEAD:** the pane renders `@<wall>ns kind=<kind> hops=<N>
// handled_by=<sid>` with NO coordinate, so the painted row width EQUALS
// the hops-only control width → the strict-greater assertion fires.
#[test]
fn hit_test_replay_pane_paints_the_click_coordinate() {
    on_main(|| {
        drive_center_mouse_down();

        // Paint the pane through its production `Renderable::paint` body
        // into a recording painter so we can read back the row paragraph's
        // SHAPED intrinsic width (the geometry the pane actually emitted to
        // the painter). The pane reads the live shared ring via
        // `with_current_subscriber`, which `install_devtools` wired to the
        // SAME ring the producer drive wrote to.
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(10.0, 10.0),
            size: Size {
                width: 600.0,
                height: 360.0,
            },
        };
        let row_paragraphs = paint_pane_capture_paragraphs(bounds);

        // The header paragraph is drawn at origin.y == bounds.y + PADDING(8);
        // data rows are drawn at origin.y >= bounds.y + PADDING + HEADER(22).
        // Keep only the data-row paragraphs (skip the header).
        let header_y = bounds.origin.y + 8.0;
        let row_widths: Vec<f32> = row_paragraphs
            .iter()
            .filter(|(origin, _)| origin.y > header_y + 1.0)
            .map(|(_, size)| size.width)
            .collect();

        assert!(
            !row_widths.is_empty(),
            "P4.7.2 AC-2: the production drive must produce ≥1 rendered dispatch row in the \
             Hit-Test Replay pane (the producer→ring→query→paint chain). No data row was \
             painted — the harness drive or shared-ring wiring is broken (this is a \
             precondition failure, not the click-point gap)."
        );
        let widest_row = row_widths.iter().cloned().fold(0.0_f32, f32::max);

        // Control: rebuild the EXACT HEAD-format row string the pane
        // produces for EACH dispatch currently in the ring
        // (`hit_test_replay.rs:145-148` verbatim), shaped by the SAME Skia
        // shaper at the SAME font size (FONT_SIZE = 12.0). The control
        // tracks the ACTUAL dispatch values (wall_time / hop count /
        // handled_by), so the ONLY width difference a green render can show
        // is the inserted `(x,y)` coordinate. Take the widest HEAD control
        // across all dispatches; at HEAD each painted row IS exactly its
        // HEAD control, so `widest_row == widest_control` and the strict
        // assertion fires. After Step C the painted row = HEAD control +
        // ` @(400,300)`, so `widest_row > widest_control` → GREEN.
        let widest_head_control = with_current_subscriber(|sub| {
            HitTestReplay::default()
                .dispatches(sub)
                .iter()
                .map(|d| {
                    let kind_str = d.kind.as_deref().unwrap_or("<unknown>");
                    let hops = d.propagation_path.len();
                    let handled_str: String = d
                        .handled_by
                        .map(|s| format!("span#{}", s.as_u64()))
                        .unwrap_or_else(|| "none".to_string());
                    let head_row = format!(
                        "@{}ns kind={kind_str} hops={hops} handled_by={handled_str}",
                        d.wall_time_ns
                    );
                    LaidOutParagraph::from_simple_string(
                        &head_row,
                        12.0,
                        Color::rgb(0, 0, 0),
                        openapp_geo::LayoutDirection::Ltr,
                    )
                    .intrinsic_size()
                    .width
                })
                .fold(0.0_f32, f32::max)
        })
        .unwrap_or(0.0);

        assert!(
            widest_row > widest_head_control,
            "P4.7.2 AC-2 (load-bearing pixel-witness): the painted Hit-Test Replay row must \
             render the click coordinate. The widest painted row's shaped width ({widest_row}) \
             does NOT exceed the HEAD-shape `hops`-only control for the same dispatch \
             ({widest_head_control}) — so NO coordinate text was painted into the row. At HEAD \
             hit_test_replay.rs:145-148 formats `@<wall>ns kind=<kind> hops=<N> handled_by=<sid>` \
             with no coordinate. Append the `(x,y)` click point to the row (Step C) so the \
             §15.5 pane answers 'where was the click'."
        );
    });
}

// ─── Companion smoke (NOT an AP#15 RED witness) — None-branch no-panic ──
//
// AC-3 negative space: painting the pane against an EMPTY ring must not
// panic and must render the hint path. This PASSES at HEAD (the hint path
// already exists), so it is explicitly NOT counted as the card's RED
// acceptance proof — it is a regression guard that the Step-C
// `Option<Point>::None` render does not introduce an `unwrap()`-shaped
// panic. The RED acceptance witnesses are #1 and #2 above.
#[test]
fn hit_test_replay_pane_renders_cleanly_without_click_point() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        // Paint against whatever the ring holds without a fresh pointer
        // drive; the pane must paint (hint or rows) without panicking and
        // emit ≥1 paragraph (the header at minimum).
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 600.0,
                height: 360.0,
            },
        };
        // Real Skia paint path — proves the paint body completes against a
        // real surface (the production paint shape), not just the mock.
        let info = skia_safe::ImageInfo::new_n32_premul((600, 360), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        let mut painter = build_test_painter(surface);
        let theme = ComputedStyle::root_default();
        let mut arena = openapp_widget::WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(HitTestReplayPaneWidget::new()));
        {
            let ctx = PaintCtx::new(
                &mut painter as &mut dyn Painter,
                theme.clone(),
                1.0,
                widget_id,
                &arena,
            );
            let mut ctx = openapp_devtools::in_instrument_palette(ctx);
            let w = arena.get(widget_id).expect("widget");
            w.paint(&mut ctx, bounds);
        }
        let _ = drain_test_painter(painter);
        // No panic == pass. (Structural smoke; see module note.)
    });
}

// ─── helper: paint the pane via its production body into a MockPainter and
//     return the recorded (origin, intrinsic_size) of every drawn
//     paragraph. ──────────────────────────────────────────────────────────
fn paint_pane_capture_paragraphs(
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<(
    openapp_geo::space::Point<openapp_geo::space::Committed>,
    Size,
)> {
    let mut painter = MockPainter::new();
    let theme = ComputedStyle::root_default();
    let mut arena = openapp_widget::WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(HitTestReplayPaneWidget::new()));
    {
        let ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            theme.clone(),
            1.0,
            widget_id,
            &arena,
        );
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        let w = arena.get(widget_id).expect("widget");
        w.paint(&mut ctx, bounds);
    }
    painter.paragraph_calls().collect()
}
