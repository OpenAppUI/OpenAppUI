//! **a11y-airtight (final coverage) — the text-run geometry SCALE sweep.**
//!
//! `behav_a11y_editable_text_pixel_geometry` pins that a published `AxTextRun`'s
//! `character_positions` compose the window scale — but only at scale 2.0, and
//! only for `character_positions` (not the parallel `character_widths`). The
//! browse-mode `AXBoundsForRange` / insertion-point magnifier reads BOTH arrays
//! at the LIVE backing factor, so both must scale coherently at 2× AND 3×, or a
//! Retina / super-Retina user's per-character boxes are the wrong size.
//!
//! This extends the scale arm across `TextField` (single line) and `TextArea`
//! (multi line) at scale 2.0 AND 3.0, asserting BOTH the positions and the
//! widths equal the widget-local (logical, scale-1.0-shaped) arrays × the active
//! factor. The scale is driven through the REAL incremental publisher's `scale`
//! param (`publish_ax_incremental_with_lookup_and_text`, the same runtime seam
//! the editor's dirty-republish drives) — the publisher's
//! `p * scale` / `w * scale` fold on the `AxTextRun` geometry (accessibility_
//! publish.rs).
//!
//! Band-aid-immune: the expected arrays are the widget's OWN shaped local
//! geometry (never constants), and the sweep proves coherence at two distinct
//! non-unit factors so a hardcoded `× 2.0` fails the 3.0 arm. AP#18: neutering
//! the `p * scale` / `w * scale` fold in the publisher re-REDs both arms.
//!
//! macOS-gated: exercises the real Skia text shaping (like its sibling).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_style::Theme;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{publish_ax_incremental_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widget::{AxTextContent, Widget, WidgetArena};
use openapp_widgets::{text_area, text_field, TextArea, TextField};

type Model = EditHistory<openapp_text::GapBuffer>;

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: openapp_geo::Size {
        width: 600.0,
        height: 300.0,
    },
};

const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;
const EPS: f32 = 0.5;

/// Paint `widget` once into a `MockPainter` at `scale` so its cached paragraph +
/// prepared offsets are published, retaining explicit authority for the a11y reads.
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

/// One published run's `(character_positions, character_widths)`, in run order.
type RunGeom = (Vec<f32>, Vec<f32>);

/// Publish `content` (a painted widget's real `accessibility_text`) through the
/// REAL incremental publisher at `scale`, returning each emitted `TextRun`
/// node's positions + widths.
fn published_geometry_at_scale(
    node: openapp_widget::AccessibilityNode,
    content: AxTextContent,
    scale: f64,
) -> Vec<RunGeom> {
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
    update
        .nodes
        .iter()
        .filter(|(id, _)| id.0 >= RUN_LO && id.0 < RUN_HI)
        .map(|(_, n)| {
            (
                n.character_positions().unwrap_or(&[]).to_vec(),
                n.character_widths().unwrap_or(&[]).to_vec(),
            )
        })
        .collect()
}

/// Assert every published run's positions AND widths equal the widget-local
/// arrays × `scale`, run-parallel.
fn assert_geometry_scales(local: &[RunGeom], published: &[RunGeom], scale: f32) {
    assert_eq!(
        published.len(),
        local.len(),
        "one published run per widget-local run at scale {scale}"
    );
    for (r, (pub_run, local_run)) in published.iter().zip(local.iter()).enumerate() {
        let (pub_pos, pub_w) = pub_run;
        let (loc_pos, loc_w) = local_run;
        assert_eq!(
            pub_pos.len(),
            loc_pos.len(),
            "run {r} positions parallel at scale {scale}"
        );
        assert_eq!(
            pub_w.len(),
            loc_w.len(),
            "run {r} widths parallel at scale {scale}"
        );
        for (i, (&p, &l)) in pub_pos.iter().zip(loc_pos.iter()).enumerate() {
            assert!(
                (p - l * scale).abs() < EPS,
                "run {r} published position[{i}] = {p} must equal local {l} × {scale}"
            );
        }
        for (i, (&p, &l)) in pub_w.iter().zip(loc_w.iter()).enumerate() {
            assert!(
                (p - l * scale).abs() < EPS,
                "run {r} published width[{i}] = {p} must equal local {l} × {scale}"
            );
        }
    }
}

/// Widget-local `(positions, widths)` per run off the painted widget's real
/// `accessibility_text` (scale-1.0 shaped ⇒ logical geometry).
fn local_geometry(content: &AxTextContent) -> Vec<RunGeom> {
    content
        .runs
        .iter()
        .map(|r| {
            (
                r.character_positions.clone().unwrap_or_default(),
                r.character_widths.clone().unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn text_field_run_geometry_scales_positions_and_widths_at_two_and_three() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            "Scaled".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&field, 1.0);

        let content =
            <TextField<Model> as Widget>::accessibility_text(&field).expect("field publishes text");
        let local = local_geometry(&content);
        // Non-vacuity: the single run has real characters with real geometry.
        assert_eq!(local.len(), 1, "single-line field → one run");
        assert!(
            !local[0].0.is_empty() && !local[0].1.is_empty(),
            "the run carries addressable positions + widths (else the scale \
             assertions would be vacuous)"
        );

        for &scale in &[2.0_f64, 3.0_f64] {
            let node = <TextField<Model> as Widget>::accessibility(&field).expect("node");
            let content = <TextField<Model> as Widget>::accessibility_text(&field).expect("text");
            let published = published_geometry_at_scale(node, content, scale);
            assert_geometry_scales(&local, &published, scale as f32);
        }
    });
}

#[test]
fn text_area_per_line_run_geometry_scales_positions_and_widths_at_two_and_three() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let area = text_area(Model::new(openapp_text::GapBuffer::from(
            "aa\nbbb\nc".to_string(),
        )))
        .build();
        let _geometry_owner = paint_once(&area, 1.0);

        let content =
            <TextArea<Model> as Widget>::accessibility_text(&area).expect("area publishes text");
        let local = local_geometry(&content);
        assert_eq!(local.len(), 3, "three lines → three runs");
        assert!(
            local.iter().all(|(p, w)| !p.is_empty() && !w.is_empty()),
            "every visible line carries addressable positions + widths"
        );

        for &scale in &[2.0_f64, 3.0_f64] {
            let node = <TextArea<Model> as Widget>::accessibility(&area).expect("node");
            let content = <TextArea<Model> as Widget>::accessibility_text(&area).expect("text");
            let published = published_geometry_at_scale(node, content, scale);
            assert_geometry_scales(&local, &published, scale as f32);
        }
    });
}
