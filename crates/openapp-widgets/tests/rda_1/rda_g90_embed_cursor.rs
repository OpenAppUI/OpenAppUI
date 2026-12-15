//! **G90 — an embed answers the cursor over its OWN ink.**
//!
//! Card G90(a): the whole-widget `Styled::cursor` PROPERTY answers for the
//! entire widget once declared, so an app that wants a shape over an embed's
//! own ink (a corner handle, a badge) had to relay the framework's
//! table-edge / text cursors for the WHOLE document — app code standing in for
//! framework logic. The owner ruling: region-owned cursors. The typed embed
//! renderer trait gains [`openapp_text::DocEmbedRenderer::cursor_at`]
//! (`local point in the embed → Option<CursorIcon>`), which
//! [`RichDocArea::cursor_icon`] consults BEFORE its own resize-handle /
//! table-edge / text classification: the embed answers over its own ink with
//! `Some`, and `None` DECLINES so the framework's regions answer.
//!
//! These witnesses drive the REAL cursor seam — `last_resolved_cursor` after a
//! SINGLE `MouseMove` (no double-hover, the G90(b) L2 order) — through a mounted
//! [`HeadlessHarness`], never a derived-geometry or literal-RGB pin:
//!
//! 1. `embed_answers_over_its_ink_and_declines_to_the_framework_regions`:
//!    over the embed's badge the renderer's `NwseResize` resolves with NO
//!    property set; over the embed's body (renderer declines) the framework's
//!    text `IBeam` returns; over a table edge (a different block, not an embed)
//!    the framework's `EwResize` returns.
//! 2. `whole_widget_cursor_property_still_overrides_the_embed`:
//!    a whole-widget `Styled::cursor` short-circuits the intrinsic query, so it
//!    beats the embed's `cursor_at` everywhere (the documented precedence).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{BytePos, DocCaret, DocEmbedRenderer, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, DocHoverReporter, DocTableEdge, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};

/// Embed row height — tall enough that the top BADGE strip and the body below
/// it are comfortably separate probe bands.
const EMBED_H: f32 = 90.0;
/// The renderer's badge strip: `cursor_at` answers `NwseResize` for a point in
/// the top `BADGE_STRIP` px of the embed's box, and DECLINES (`None`) below.
const BADGE_STRIP: f32 = 24.0;

struct BadgeEmbed;

/// A test embed whose `cursor_at` answers over its OWN ink (the top badge
/// strip) and declines everywhere else — so the framework's regions answer the
/// body. No property, no `handle`, no resize: this pins the `cursor_at` seam
/// alone.
struct BadgeRenderer;

impl DocEmbedRenderer for BadgeRenderer {
    fn measure(&self, _payload: &dyn Any, _wrap: f32) -> f32 {
        EMBED_H
    }

    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }

    fn cursor_at(
        &self,
        _payload: &dyn Any,
        local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        // The app's badge ink is the top strip; below it the renderer declines
        // so the framework's own regions (here, the text I-beam) answer.
        (local.y < BADGE_STRIP).then_some(CursorIcon::NwseResize)
    }
}

/// A document with a table block (blocks: para 0, table 1, para 2) AND an embed
/// block appended after the trailing paragraph — so one witness can probe both
/// the embed's ink and the framework's table edge.
fn model_with_table_and_embed() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    // Table at start → para0, table1, para2 (the shared E2 shape).
    m.insert_table_block(DocCaret::start(), 1, 2);
    // Embed after the trailing paragraph (block 2).
    m.push_paragraph("tail", RichStyle::plain());
    let last = m.block_count() - 1;
    m.insert_embed_after(
        DocCaret {
            block: last,
            pos: BytePos(0),
        },
        Rc::new(BadgeEmbed),
    );
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    property: Option<CursorIcon>,
    reporter: DocHoverReporter,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let mut area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .embed_renderer(BadgeRenderer)
            .with_hover_reporter(reporter.clone());
        if let Some(icon) = property {
            area = area.cursor(icon);
        }
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

/// The single placed fragment rect of the block satisfying `pick` — at scroll 0
/// with the root at the window origin, `block_rects` content coords ARE window
/// coords (`content_scroll_top` and `content_to_window` agree at scroll 0), so
/// this is the space `MouseMove`/`cursor_icon` speak.
fn block_band(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    pick: impl Fn(&RichDocModel, usize) -> bool,
) -> Rect {
    let id = with_area(h, root, |a| {
        let m = a.model_rc_for_test();
        let m = m.borrow();
        let idx = (0..m.block_count())
            .find(|&i| pick(&m, i))
            .expect("a matching block");
        m.block(idx).id()
    });
    let rects = with_area(h, root, |a| a.handle().block_rects(id));
    assert_eq!(rects.len(), 1, "block places one fragment ({rects:?})");
    // These root fixtures have no scrolling: the published content band is
    // an independent native input oracle under this verified identity placement.
    let owner = h.widget_bounds(root).expect("native editor allocation");
    assert_eq!((owner.origin.x, owner.origin.y), (0.0, 0.0));
    let band = rects[0].rect;
    Rect::new(
        band.origin.x,
        band.origin.y,
        band.size.width,
        band.size.height,
    )
}

/// ONE `MouseMove` to `pos`, then the cursor the runtime resolved for it — the
/// real seam (`last_resolved_cursor`), settled in a SINGLE move (the G90(b) L2
/// order resolves against THIS move's committed hover).
fn resolved_cursor_after_one_move(h: &mut HeadlessHarness<WidgetApp>, pos: Point) -> CursorIcon {
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    SignalRuntime::flush();
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_resolved_cursor()
}

/// A point near a column boundary of the table (`+1px` past the equal-split
/// midline — robustly inside the resize slop band).
fn table_col_edge(band: Rect) -> Point {
    openapp_geo::space::Point::new(
        band.origin.x + band.size.width * 0.5 + 1.0,
        band.origin.y + band.size.height * 0.35,
    )
}

#[test]
fn embed_answers_over_its_ink_and_declines_to_the_framework_regions() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(
            model_with_table_and_embed(),
            /* property */ None,
            reporter.clone(),
        );

        let embed = block_band(&h, root, |m, i| m.block(i).as_embed().is_some());
        let table = block_band(&h, root, |m, i| m.block(i).as_table().is_some());

        // Over the embed's BADGE strip (its own ink): the renderer's NwseResize
        // resolves with NO property set — one move is enough.
        let badge = openapp_geo::space::Point::new(
            embed.origin.x + embed.size.width * 0.25,
            embed.origin.y + 4.0,
        );
        assert_eq!(
            resolved_cursor_after_one_move(&mut h, badge),
            CursorIcon::NwseResize,
            "over the embed's badge the renderer's cursor resolves with no property"
        );

        // Over the embed's BODY (renderer declines → None): the framework's
        // text region answers. `EMBED_H - 4` is well below the badge strip.
        let body = openapp_geo::space::Point::new(
            embed.origin.x + embed.size.width * 0.25,
            embed.origin.y + EMBED_H - 4.0,
        );
        assert_eq!(
            resolved_cursor_after_one_move(&mut h, body),
            CursorIcon::IBeam,
            "below the badge the embed declines and the framework's text I-beam answers"
        );

        // Over a TABLE column edge (a different block, not an embed): the
        // framework's own table-edge region answers — the embed never sees it.
        let edge = table_col_edge(table);
        let resolved = resolved_cursor_after_one_move(&mut h, edge);
        // Guard: the framework's own published classification stands behind this
        // point (the E2 hover seam), so the cursor cannot drift from it.
        assert_eq!(
            reporter.target().and_then(|t| t.table_edge),
            Some(DocTableEdge::Col { index: 0 }),
            "the probe point is a real table column edge"
        );
        assert_eq!(
            resolved,
            CursorIcon::EwResize,
            "beside the embed, the framework's table edge resolves the horizontal resize"
        );
    });
}

#[test]
fn whole_widget_cursor_property_still_overrides_the_embed() {
    on_main(|| {
        // The documented precedence: a whole-widget `Styled::cursor`
        // declaration short-circuits the intrinsic query (§5.4 property peek),
        // so it beats the embed's `cursor_at` everywhere — including over the
        // badge ink the embed would otherwise own.
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(
            model_with_table_and_embed(),
            /* property */ Some(CursorIcon::Crosshair),
            reporter,
        );
        let embed = block_band(&h, root, |m, i| m.block(i).as_embed().is_some());
        let badge = openapp_geo::space::Point::new(
            embed.origin.x + embed.size.width * 0.25,
            embed.origin.y + 4.0,
        );
        assert_eq!(
            resolved_cursor_after_one_move(&mut h, badge),
            CursorIcon::Crosshair,
            "a whole-widget cursor property overrides the embed's own cursor"
        );
    });
}
