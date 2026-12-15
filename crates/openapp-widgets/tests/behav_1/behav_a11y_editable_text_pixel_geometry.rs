//! **Editable text × A11y (a11y-airtight, compliance-by-default) — pixel
//! geometry legs for magnifier / Voice-Control caret tracking.**
//!
//! The four editable-text widgets (`TextField`, `TextArea`, `RichTextField`,
//! `RichTextArea`) publish, DEFAULT-ON (zero dev effort), the browse-mode
//! `AxTextRun` pixel-geometry triple — run `bounds` + per-character
//! `character_positions` + `character_widths` — that backs `AXBoundsForRange` /
//! the insertion-point-line magnifier. This pins, against the widget's OWN
//! shaped `LaidOutParagraph` caret rects (NOT constants), that:
//!
//!   1. a painted single-line field's run carries positions/widths whose prefix
//!      layout equals `paragraph.caret_rect(byte).origin.x` per accesskit
//!      character (the SAME boundaries the `character_lengths` use);
//!   2. a multi-line area attaches PER-LINE bounds off the whole shaped
//!      paragraph, positions run-leading relative;
//!   3. the legs compose the window scale — asserted at `scale = 2.0` through
//!      the REAL publish path (`publish_ax_incremental_with_lookup_and_text`);
//!   4. edges: EMPTY content degrades to a geometry-less run; the caret-at-END
//!      trailing edge equals the shaped paragraph width;
//!   5. a `password(true)` field publishes NO text runs at all — so no geometry
//!      (nor content) can leak.
//!
//! Band-aid-immune: every geometry assertion compares the published leg to the
//! widget's own `caret_rect` shaped source, so a constant / faked array cannot
//! satisfy it.
//!
//! AP#18 (verified at execution): neutering the position source in
//! `text_ax::single_line_run_geometry` / `multiline_run_geometry` (return
//! `RunGeometry::NONE`, or emit empty `character_positions`) re-REDs the
//! prefix-match + scale + trailing-edge assertions while leaving the text/role
//! legs (covered elsewhere) green.
//!
//! DO NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_widgets_testkit::EditorProbeExt as _;

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Painter, Paragraph as _};
use openapp_style::Theme;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, EditHistory, LaidOutParagraph, RichStyle, StyledString};
use openapp_widget::{publish_ax_incremental_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widget::{AxTextContent, AxTextRun, Widget, WidgetArena};
use openapp_widgets::{
    rich_text_area, rich_text_field, text_area, text_field, RichTextArea, RichTextField, TextArea,
    TextField,
};

type Model = EditHistory<openapp_text::GapBuffer>;

/// A wide+tall box so single lines never wrap and the whole area is on-screen.
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: openapp_geo::Size {
        width: 600.0,
        height: 300.0,
    },
};

/// Reserved synthetic-`TextRun` NodeId window `[2^62, 2^63)`.
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;

/// Tolerance for a caret-rect vs published-position float compare (sub-pixel).
const EPS: f32 = 0.5;

// ── standalone paint (keeps ownership of the widget) ───────────────────────

/// Paint `widget` once into a `MockPainter` at `scale` after explicit geometry preparation
/// so its paragraph (`peek`) and canonical geometry are available — WITHOUT moving
/// it into an arena, so the caller keeps `&widget` to read `accessibility_text`
/// + `__test_peek_paragraph`.
fn paint_once<W: Widget>(widget: &W, scale: f32) -> openapp_widgets_testkit::FixtureGeometry {
    let computed = (Theme::light()).clone();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &computed,
        scale,
        id,
        &arena,
    );
    // Own the declared detached allocation until the caller finishes its AX
    // and paragraph observations. Layout/raw paint cannot mint this authority.
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    owner.publish_with_theme(
        widget,
        BOUNDS,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, BOUNDS.size.width, BOUNDS.size.height),
        scale,
        ctx.direction,
    );
    geometry.prepare_detached(widget, BOUNDS);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, widget);
    owner
}

/// Assert a run's geometry legs equal the widget's own shaped caret rects.
/// `run_start` = the run's byte offset in the whole text; `leading` = the run's
/// visual-line leading x (subtracted so positions are run-leading relative).
fn assert_run_matches_caret(
    run: &AxTextRun,
    para: &LaidOutParagraph,
    run_start: usize,
    leading: f32,
) {
    assert!(run.bounds.is_some(), "a shaped run carries bounds");
    let positions = run
        .character_positions
        .as_ref()
        .expect("a shaped run carries character_positions");
    let widths = run
        .character_widths
        .as_ref()
        .expect("a shaped run carries character_widths");
    assert_eq!(
        positions.len(),
        run.character_lengths.len(),
        "one position per accesskit character"
    );
    assert_eq!(
        widths.len(),
        run.character_lengths.len(),
        "one width per accesskit character"
    );
    let mut b = 0usize;
    for (i, &clen) in run.character_lengths.iter().enumerate() {
        let expected = para.caret_rect(BytePos(run_start + b)).origin.x - leading;
        assert!(
            (positions[i] - expected).abs() < EPS,
            "position[{i}] = {} must equal caret_rect({}) − leading = {}",
            positions[i],
            run_start + b,
            expected
        );
        let nb = b + clen as usize;
        let next_x = para.caret_rect(BytePos(run_start + nb)).origin.x - leading;
        let exp_w = (next_x - expected).max(0.0);
        assert!(
            (widths[i] - exp_w).abs() < EPS,
            "width[{i}] = {} must equal the caret-rect gap {}",
            widths[i],
            exp_w
        );
        b = nb;
    }
}

fn text_runs(update: &accesskit::TreeUpdate) -> Vec<&accesskit::Node> {
    update
        .nodes
        .iter()
        .filter(|(id, _)| id.0 >= RUN_LO && id.0 < RUN_HI)
        .map(|(_, n)| n)
        .collect()
}

/// Publish `content` (a painted widget's real `accessibility_text`) through the
/// REAL incremental publisher at `scale`, returning the emitted `TextRun`
/// nodes' `character_positions` in run order.
fn published_positions_at_scale(
    node: openapp_widget::AccessibilityNode,
    content: AxTextContent,
    scale: f64,
) -> Vec<Vec<f32>> {
    let editor = WidgetId::from_raw(NonZeroU64::new(42).unwrap());
    let parent_bounds = accesskit::Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 600.0,
        y1: 300.0,
    };
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(editor);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        move |id: WidgetId| (id == editor).then(|| node.clone()),
        |_: WidgetId| Vec::<WidgetId>::new(),
        move |_: WidgetId| Some(parent_bounds),
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == editor).then(|| content.clone()),
        |_: WidgetId| None::<openapp_widget::AxItemCollection>,
        scale,
        Some(editor),
    );
    text_runs(&update)
        .iter()
        .map(|n| n.character_positions().unwrap_or(&[]).to_vec())
        .collect()
}

// ══════════════════════════════════════════════════════════════════════════
// Single-line fields — TextField + RichTextField.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_run_positions_match_shaped_caret_rects() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            "Widen".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&field, 1.0);

        let content = <TextField<Model> as Widget>::accessibility_text(&field)
            .expect("a non-secure field publishes text");
        assert_eq!(content.runs.len(), 1, "single-line field → one run");
        let para = field
            .probe()
            .paragraph()
            .expect("painted field cached its paragraph");
        // Single line: leading edge is x = 0.
        assert_run_matches_caret(&content.runs[0], &para, 0, 0.0);

        // Caret-at-END edge: the trailing edge of the last character equals the
        // shaped paragraph's intrinsic width.
        let positions = content.runs[0].character_positions.as_ref().unwrap();
        let widths = content.runs[0].character_widths.as_ref().unwrap();
        let trailing = positions.last().copied().unwrap() + widths.last().copied().unwrap();
        let ink_w = para.intrinsic_size().width;
        assert!(
            (trailing - ink_w).abs() < EPS,
            "caret-at-end trailing edge {trailing} must equal the shaped width {ink_w}"
        );
    });
}

#[test]
fn rich_text_field_run_positions_match_shaped_caret_rects() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = rich_text_field(StyledString::with_text("Kœrn", RichStyle::plain())).build();
        let _geometry_owner = paint_once(&field, 1.0);

        let content = <RichTextField<StyledString> as Widget>::accessibility_text(&field)
            .expect("a non-secure rich field publishes text");
        assert_eq!(content.runs.len(), 1, "single-line rich field → one run");
        let para = field
            .probe()
            .paragraph()
            .expect("painted rich field cached its paragraph");
        assert_run_matches_caret(&content.runs[0], &para, 0, 0.0);
    });
}

#[test]
fn text_field_geometry_composes_the_window_scale_at_two() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            "Scaled".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&field, 1.0);
        let node = <TextField<Model> as Widget>::accessibility(&field).expect("node");
        let content = <TextField<Model> as Widget>::accessibility_text(&field).expect("text");
        let local = content.runs[0]
            .character_positions
            .clone()
            .expect("widget-local positions");

        let published = published_positions_at_scale(node, content, 2.0);
        assert_eq!(published.len(), 1, "one published run");
        assert_eq!(
            published[0].len(),
            local.len(),
            "published positions parallel the widget-local ones"
        );
        for (i, (&p, &l)) in published[0].iter().zip(local.iter()).enumerate() {
            assert!(
                (p - l * 2.0).abs() < EPS,
                "published position[{i}] = {p} must equal widget-local {l} × scale 2.0"
            );
        }
    });
}

#[test]
fn empty_text_field_run_has_no_addressable_characters() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = text_field(Model::new(openapp_text::GapBuffer::new())).build();
        let _geometry_owner = paint_once(&field, 1.0);
        let content = <TextField<Model> as Widget>::accessibility_text(&field).expect("text");
        assert_eq!(content.runs.len(), 1, "empty field still publishes one run");
        let run = &content.runs[0];
        // No characters to address — the geometry arrays (whether attached with a
        // caret-line-box `bounds`, per the RichDocArea zero-length-run precedent,
        // or degraded to `None`) must stay PARALLEL to the empty `character_lengths`.
        assert!(run.character_lengths.is_empty(), "no characters to address");
        assert_eq!(
            run.character_positions.as_ref().map_or(0, Vec::len),
            0,
            "no positions for a zero-character run (parallel to character_lengths)"
        );
        assert_eq!(
            run.character_widths.as_ref().map_or(0, Vec::len),
            0,
            "no widths for a zero-character run"
        );
    });
}

#[test]
fn secure_text_field_publishes_no_geometry() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            "hunter2".to_string(),
        )))
        .password(true)
        .build();
        let _geometry_owner = paint_once(&field, 1.0);
        assert!(
            <TextField<Model> as Widget>::accessibility_text(&field).is_none(),
            "a secure field publishes NO runs — so no geometry can leak"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// Multi-line areas — TextArea + RichTextArea.
// ══════════════════════════════════════════════════════════════════════════

/// Byte offset of each `'\n'`-delimited line start in `text` (the run model).
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

#[test]
fn text_area_attaches_per_line_geometry_off_the_shaped_paragraph() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let text = "alpha\nbeta\ngamma";
        let area = text_area(Model::new(openapp_text::GapBuffer::from(text.to_string()))).build();
        let _geometry_owner = paint_once(&area, 1.0);

        let content = <TextArea<Model> as Widget>::accessibility_text(&area).expect("text");
        assert_eq!(content.runs.len(), 3, "one run per line");
        let para = area
            .probe()
            .paragraph()
            .expect("painted area cached its paragraph");
        let starts = line_starts(text);

        for (idx, run) in content.runs.iter().enumerate() {
            let start = starts[idx];
            let leading = para.caret_rect(BytePos(start)).origin.x;
            assert_run_matches_caret(run, &para, start, leading);
            // Per-line bounds: y0 tracks the line's shaped top; each line sits
            // one line-box below the previous.
            let [_, y, _, _] = run.bounds.expect("visible line carries bounds");
            // The published bounds are DRAWN (widget-local) coordinates — the
            // shaped line top plus the bare widget's internal content padding
            // (`TextArea::PADDING.top` = 8).
            //
            // w5-172: the line's top is its LINE BOX's top. The area declares
            // 1.4 (ruling Q2(b)), so the shaped glyph box sits a half-leading
            // inside the line box and no longer coincides with its top.
            let line_top = para
                .line_box_for_byte(BytePos(start))
                .expect("shaped line box")
                .0;
            let expected_y =
                line_top + 8.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
            assert!(
                (y - expected_y).abs() < EPS,
                "run {idx} bounds y {y} must equal its shaped line top + PADDING.top \
                 ({expected_y})"
            );
        }
    });
}

#[test]
fn rich_text_area_attaches_per_line_geometry_off_the_shaped_paragraph() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let text = "one\ntwo\nthree";
        let area = rich_text_area(StyledString::with_text(text, RichStyle::plain())).build();
        let _geometry_owner = paint_once(&area, 1.0);

        let content =
            <RichTextArea<StyledString> as Widget>::accessibility_text(&area).expect("text");
        assert_eq!(content.runs.len(), 3, "one run per line");
        let para = area
            .probe()
            .paragraph()
            .expect("painted rich area cached its paragraph");
        let starts = line_starts(text);
        for (idx, run) in content.runs.iter().enumerate() {
            let start = starts[idx];
            let leading = para.caret_rect(BytePos(start)).origin.x;
            assert_run_matches_caret(run, &para, start, leading);
        }
    });
}

#[test]
fn text_area_geometry_composes_the_window_scale_at_two() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let area = text_area(Model::new(openapp_text::GapBuffer::from(
            "aa\nbb".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&area, 1.0);
        let node = <TextArea<Model> as Widget>::accessibility(&area).expect("node");
        let content = <TextArea<Model> as Widget>::accessibility_text(&area).expect("text");
        let locals: Vec<Vec<f32>> = content
            .runs
            .iter()
            .map(|r| {
                r.character_positions
                    .clone()
                    .expect("each visible line carries widget-local positions")
            })
            .collect();
        // Guard against a vacuous pass if geometry were neutered to empty arrays:
        // every line here ("aa" / "bb") has real characters to place.
        assert!(
            locals.iter().all(|r| !r.is_empty()),
            "every visible line has addressable characters"
        );

        let published = published_positions_at_scale(node, content, 2.0);
        assert_eq!(published.len(), locals.len(), "one published run per line");
        for (run_idx, (pub_run, local_run)) in published.iter().zip(locals.iter()).enumerate() {
            assert_eq!(
                pub_run.len(),
                local_run.len(),
                "run {run_idx} positions parallel"
            );
            for (i, (&p, &l)) in pub_run.iter().zip(local_run.iter()).enumerate() {
                assert!(
                    (p - l * 2.0).abs() < EPS,
                    "run {run_idx} published position[{i}] = {p} must equal local {l} × 2.0"
                );
            }
        }
    });
}
