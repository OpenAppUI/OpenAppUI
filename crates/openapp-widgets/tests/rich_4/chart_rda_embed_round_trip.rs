//! Chart heat lane D — a chart is a RichDocArea embed through the typed embed
//! registry, and it round-trips.
//!
//! A `Chart` is the embed payload; `ChartRenderer` is its
//! `TypedDocEmbedRenderer<Chart>`, SEEDED into every RichDocArea's registry
//! (`embed::seed_builtin`) under the app's own registrations, so the document
//! paints the chart through the ONE ink path the widget uses (the ink hooks
//! take a `LocalPaintCtx`) with no registration at all. Inserted through the
//! handle into a mounted three-paragraph document with NO renderer
//! registered:
//! 1. the block the handle names is an embed whose payload IS the inserted
//!    chart (the same `Rc`, downcast as `Chart`);
//! 2. the document paints chart ink: the frame gains saturated pixels (the
//!    chart's categorical marks; a plain-text document paints black text on a
//!    neutral page, so only the caret is coloured before the insert);
//! 3. undo removes the block and its ink (back to the plain document);
//! 4. redo restores the SAME payload and the same ink.
//!
//! `RichDocAreaHandle::insert_chart(impl Into<Chart>)` is THE door: it takes a
//! constructor's typed front (`line_chart(data)` is a `TypedChart<T>`, not a
//! `Chart`) and inserts the `Chart`. The generic `insert_embed` keeps any
//! payload, but a payload no renderer resolves (e.g. the typed front itself)
//! would paint the empty fallback SILENTLY, so in debug builds it emits one
//! `widgets::embed_without_renderer` warning naming the payload type.
//!
//! An app that registers its own `TypedDocEmbedRenderer<Chart>` replaces the
//! built-in one: its renderer (which paints nothing) is used, and the
//! document shows no chart ink.
//!
//! COMPILE-GATED (heat rule): the kind constructors are lanes A and B's. Registered in `main.rs` by lane D's
//! integration commit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::space::{Local, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::TypedDocEmbedRenderer;
use openapp_text::{BlockId, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::LocalPaintCtx;
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{bar_chart, rich_doc_area_shared, Chart, RichDocAreaHandle};

const WIN: Size = Size {
    width: 640.0,
    height: 640.0,
};
const PAD: f32 = 16.0;

/// A pixel counts as chart ink when its channels spread by more than this:
/// text, page and rules are neutral greys.
const SATURATION: u8 = 80;

fn saturated(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4)
        .filter(|p| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) > SATURATION)
        .count()
}

fn tick(h: &mut HeadlessHarness<WidgetApp>, frames: u64) {
    let _ = h.now();
    for _ in 0..frames {
        let _ = h.tick();
    }
}

fn three_paragraphs() -> SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain());
    m.push_paragraph("Bravo", RichStyle::plain());
    m.push_paragraph("Charlie", RichStyle::plain());
    SharedRichDocModel::new(m)
}

/// An app's own chart renderer: a fixed row that paints nothing.
struct Blank;

impl TypedDocEmbedRenderer<Chart> for Blank {
    fn measure(&self, _: &Chart, _: f32) -> f32 {
        120.0
    }
    fn paint(&self, _: &Chart, _: &mut LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}

/// Mount `model` (with the app's `Blank` chart renderer when `app_renderer`);
/// the caret lands in the first paragraph so the insert goes mid-document.
fn mount(
    model: SharedRichDocModel,
    app_renderer: bool,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let area = if app_renderer {
        area.embed_renderer_for(Blank)
    } else {
        area
    };
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    tick(&mut h, 3);
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    tick(&mut h, 1);
    (h, handle, root)
}

/// Three bars in one series.
fn chart() -> Chart {
    Chart::from(bar_chart([("Q1", 30.0), ("Q2", 50.0), ("Q3", 40.0)]))
}

fn index_of(model: &SharedRichDocModel, id: BlockId) -> Option<usize> {
    let m = model.borrow();
    (0..m.block_count()).find(|&i| m.block(i).id() == id)
}

/// The embed payload at `id`, if that block is an embed whose payload is `want`.
fn holds(model: &SharedRichDocModel, id: BlockId, want: &Rc<Chart>) -> bool {
    let Some(idx) = index_of(model, id) else {
        return false;
    };
    let m = model.borrow();
    let Some(embed) = m.block(idx).as_embed() else {
        return false;
    };
    embed
        .payload()
        .downcast_ref::<Chart>()
        .is_some_and(|got| std::ptr::eq(got, Rc::as_ptr(want)))
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=with NO renderer registered (the built-in ChartRenderer is seeded), a bar chart inserted through RichDocAreaHandle::insert_embed is the block's payload (same Rc), paints saturated chart ink into the mounted document, is gone with its ink after undo and comes back with the same payload and ink after redo
#[test]
fn a_chart_embed_paints_and_round_trips_through_undo_and_redo() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let model = three_paragraphs();
        let (mut h, handle, _root) = mount(model.clone(), false);
        let blocks = model.borrow().block_count();
        let plain = saturated(&h.framebuffer_rgba());

        let chart = Rc::new(chart());
        let id = handle
            .insert_embed(chart.clone())
            .expect("insert_embed returns the new block");
        tick(&mut h, 3);
        assert!(
            holds(&model, id, &chart),
            "the inserted block is an embed whose payload is the inserted chart"
        );
        let inked = saturated(&h.framebuffer_rgba());
        assert!(
            inked > plain + 1_000,
            "the document paints the chart's marks: {inked} saturated pixels with the chart, {plain} without"
        );

        assert!(handle.undo(), "the insert is one undo step");
        tick(&mut h, 3);
        assert_eq!(
            model.borrow().block_count(),
            blocks,
            "undo removes the embed block"
        );
        let undone = saturated(&h.framebuffer_rgba());
        assert!(
            undone <= plain + 200,
            "undo removes the chart's ink: {undone} saturated pixels, {plain} before the insert"
        );

        assert!(handle.redo(), "redo re-applies the insert");
        tick(&mut h, 3);
        let back = (0..model.borrow().block_count())
            .map(|i| model.borrow().block(i).id())
            .find(|b| holds(&model, *b, &chart));
        assert!(
            back.is_some(),
            "redo restores an embed whose payload is the SAME chart"
        );
        let redone = saturated(&h.framebuffer_rgba());
        assert!(
            redone.abs_diff(inked) <= 200,
            "redo paints the same chart ink: {redone} saturated pixels, {inked} after the first insert"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=an app that registers its own TypedDocEmbedRenderer<Chart> (one that paints nothing) replaces the seeded built-in: the inserted chart's block is there but the document shows no chart ink
#[test]
fn an_app_chart_renderer_replaces_the_built_in_one() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let model = three_paragraphs();
        let (mut h, handle, _root) = mount(model.clone(), true);
        let plain = saturated(&h.framebuffer_rgba());
        let chart = Rc::new(chart());
        let id = handle
            .insert_embed(chart.clone())
            .expect("insert_embed returns the new block");
        tick(&mut h, 3);
        assert!(
            holds(&model, id, &chart),
            "the inserted block is an embed whose payload is the inserted chart"
        );
        let shown = saturated(&h.framebuffer_rgba());
        assert!(shown <= plain + 200, "the app's renderer (no ink) is used, not the built-in: {shown} saturated pixels, {plain} before");
    });
}

/// The debug warning an unrendered embed payload emits.
const UNRENDERED: &str = "widgets::embed_without_renderer";

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=insert_chart(line_chart(..)) takes the typed front and paints the chart with no warning, while insert_embed of the raw typed front (a payload no renderer resolves) emits one widgets::embed_without_renderer warning naming TypedChart (debug builds)
#[test]
fn insert_chart_paints_the_typed_front_and_an_unrendered_embed_warns() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let model = three_paragraphs();
        let (mut h, handle, _root) = mount(model.clone(), false);
        let plain = saturated(&h.framebuffer_rgba());
        let mut trace = openapp_trace::TestSubscriber::install();

        let id = handle
            .insert_chart(bar_chart([("Q1", 30.0), ("Q2", 50.0), ("Q3", 40.0)]))
            .expect("insert_chart returns the new block");
        tick(&mut h, 3);
        let is_chart = {
            let m = model.borrow();
            let idx = index_of(&model, id).expect("the new block is live");
            m.block(idx)
                .as_embed()
                .is_some_and(|e| e.payload().downcast_ref::<Chart>().is_some())
        };
        assert!(
            is_chart,
            "insert_chart inserts a `Chart` payload, not the typed front"
        );
        let inked = saturated(&h.framebuffer_rgba());
        assert!(
            inked > plain + 1_000,
            "insert_chart's chart paints: {inked} saturated pixels, {plain} before"
        );
        assert_eq!(
            trace.subscriber().count_events_named(UNRENDERED),
            0,
            "a resolved chart embed does not warn"
        );

        let _ = handle.insert_embed(Rc::new(bar_chart([("Q4", 10.0)])));
        tick(&mut h, 1);
        let warned: Vec<String> = trace
            .subscriber_mut()
            .drain()
            .into_iter()
            .filter(|r| r.name == UNRENDERED)
            .map(|r| format!("{:?}", r.fields))
            .collect();
        if cfg!(debug_assertions) {
            assert_eq!(
                warned.len(),
                1,
                "one warning for the unrendered typed-front payload: {warned:?}"
            );
            assert!(
                warned[0].contains("TypedChart"),
                "the warning names the payload type: {warned:?}"
            );
        }
    });
}
