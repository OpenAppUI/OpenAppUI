//! **Card K8 (Chip B2) — RichDocArea per-block UNDERLAY paint hook witnesses.**
//!
//! The single `block_overlay` hook paints strictly AFTER the widget's per-block
//! selection chrome (outline + resize handles): the consumer's AI-review diff
//! wash draws OVER the selection outline, where its original design painted
//! UNDER it. This card adds a sibling `block_underlay` hook that paints with the
//! IDENTICAL [`BlockOverlayCtx`] values but BEFORE the selection chrome, so a
//! wash sits UNDER the outline while the outline still frames the block.
//!
//! # Band-aid immunity (AP#15)
//!
//! The z-order witnesses assert the RELATIVE ORDER of three inks in the recorded
//! op stream on a SELECTED atomic block (a horizontal rule) with BOTH hooks
//! registered painting distinct solid colors over the full fragment rect:
//!
//!   (1) UNDERLAY fill < selection OUTLINE stroke  — the underlay is UNDER the
//!       chrome. This is RED for a lazy implementation that aliases the underlay
//!       to the overlay slot (painting AFTER the chrome): asserting the ordinal
//!       position, not mere presence, defeats an `underlay == overlay` band-aid.
//!   (2) selection OUTLINE stroke < OVERLAY fill   — the overlay still beats the
//!       outline (the regression arm; `block_overlay` behavior is byte-identical).
//!
//! Together: `underlay < outline < overlay`, proven in BOTH CONTINUOUS and PAGED
//! presentation. A fourth arm proves CTX PARITY: the underlay and overlay hooks
//! receive the SAME [`BlockOverlayCtx`] (same fragment rect / page / ordinals /
//! content rect) for the same block, in both presentations.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{BlockId, PageSetup, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_doc_area_shared, BlockOverlayCtx, ChromeZ, DocChromeLayer, DocDragRequest, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;

/// w7-21b — a paint-only chrome layer washing one block's fragment band in
/// `ink` and recording the ctx it was painted for.
struct RuleWash {
    z: ChromeZ,
    block: BlockId,
    ink: Color,
    seen: Rc<RefCell<Option<BlockOverlayCtx>>>,
}

impl DocChromeLayer for RuleWash {
    fn z(&self) -> ChromeZ {
        self.z
    }
    fn rect(
        &self,
        ctx: &openapp_widgets::ChromeAnchor,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        (ctx.block == self.block).then_some(ctx.rect)
    }
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        *self.seen.borrow_mut() = Some(ctx.clone());
        painter.fill_rect(
            rect,
            &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(self.ink),
        );
    }
    fn begin(
        &self,
        _req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}
use common::on_main;

// Distinct solid colors the two hooks paint the full fragment rect with — chosen
// to differ from each other and from any theme ink, so the recorder can pick
// each hook's fill out of the stream by color.
const UNDER: Color = Color::from_rgba_u32(0x11_22_33_44);
const OVER: Color = Color::from_rgba_u32(0x55_66_77_88);

const WIN: Size = Size {
    width: 700.0,
    height: 520.0,
};

/// A compact page so the paged doc still shows the rule on page 0 (mirrors the
/// A3/A5/B3 witnesses' setup).
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(300.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

// ── An ordered fill/stroke recorder (the shared MockPainter / OpRecorder both
// DROP stroke_rect, so the selection outline would be invisible to them). This
// records fill_rect (with its solid color) and stroke_rect (kind only) IN
// ORDER, so a z-order witness can compare ordinal positions. ─────────────────
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ink {
    Fill(Option<Color>),
    Stroke,
}

struct Rec {
    ink: Vec<Ink>,
}

impl Rec {
    fn new() -> Self {
        Self { ink: Vec::new() }
    }
}

fn solid(p: &Paint) -> Option<Color> {
    match p {
        Paint::Solid(c) => Some(*c),
        _ => None,
    }
}

impl openapp_paint::PainterSealForTest for Rec {}
impl Painter for Rec {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.ink.push(Ink::Fill(solid(paint)));
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        self.ink.push(Ink::Stroke);
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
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
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

/// The two hooks' recorded contexts for the RULE block (last invocation each).
type CtxSink = Rc<RefCell<Option<BlockOverlayCtx>>>;

fn harness(
    area_factory: impl Fn() -> RichDocArea + 'static,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || WidgetApp::root(area_factory()));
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

/// Manual full-surface paint of the (live-selected) area into an ordered ink
/// recorder — the selection signal is peeked at paint, so the outline paints.
fn record(h: &mut HeadlessHarness<WidgetApp>, _root: WidgetId) -> Vec<Ink> {
    let mut rec = Rec::new();
    let window = h.app().primary_window();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("mounted editor runtime");
    assert!(
        runtime.mark_root_paint_dirty_window_scoped(),
        "ordered full-paint recorder requires a live root"
    );
    runtime.paint(&mut rec);
    rec.ink
}

/// Center of the rule's painted band (window coords ≈ block_rects content coords
/// at scroll 0, mounted at the window origin).
fn rule_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, rule_id: BlockId) -> Point {
    let rects = with_area(h, root, |a| a.handle().block_rects(rule_id));
    let band = rects.first().expect("rule places a fragment").rect;
    openapp_geo::space::Point::new(
        band.origin.x + band.size.width * 0.5,
        band.origin.y + band.size.height * 0.5,
    )
}

/// Mount `[paragraph, rule, paragraph]` with BOTH block hooks registered, each
/// painting its color over the rule fragment and recording the rule's ctx.
fn mount(
    paged: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    BlockId,
    CtxSink,
    CtxSink,
) {
    let mut m = RichDocModel::new();
    if paged {
        assert!(m.set_page_setup(compact_setup()));
    }
    m.push_paragraph("Leading paragraph before the rule.", RichStyle::plain());
    let rule_id = m.push_rule();
    m.push_paragraph("Trailing paragraph after the rule.", RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);

    let under_ctx: CtxSink = Rc::new(RefCell::new(None));
    let over_ctx: CtxSink = Rc::new(RefCell::new(None));
    let (uc, oc) = (Rc::clone(&under_ctx), Rc::clone(&over_ctx));

    let factory = move || {
        let (uc, oc) = (Rc::clone(&uc), Rc::clone(&oc));
        rich_doc_area_shared(model.clone())
            .paged(paged)
            .font_size(16.0)
            // w7-21b — two NAMED paint-only chrome layers. Each layer's
            // piece is the rule's fragment band — exactly what the hook filled.
            .chrome_layer(RuleWash {
                z: ChromeZ::Underlay,
                block: rule_id,
                ink: UNDER,
                seen: uc,
            })
            .chrome_layer(RuleWash {
                z: ChromeZ::Overlay,
                block: rule_id,
                ink: OVER,
                seen: oc,
            })
    };
    let (h, root) = harness(factory);
    (h, root, rule_id, under_ctx, over_ctx)
}

/// Select the rule and assert `underlay < outline < overlay` in the ink stream.
fn assert_zorder(paged: bool) {
    let (mut h, root, rule_id, _uc, _oc) = mount(paged);

    let p = rule_center(&h, root, rule_id);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = p;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let sel = with_area(&h, root, |a| a.selected_block_for_test());
    assert!(
        sel.is_some(),
        "the rule click must select the atomic block so its selection chrome paints (got {sel:?})"
    );

    let ink = record(&mut h, root);

    let underlay = ink
        .iter()
        .position(|i| *i == Ink::Fill(Some(UNDER)))
        .expect("the block_underlay hook painted its fill");
    let overlay = ink
        .iter()
        .position(|i| *i == Ink::Fill(Some(OVER)))
        .expect("the block_overlay hook painted its fill");
    let strokes: Vec<usize> = ink
        .iter()
        .enumerate()
        .filter(|(_, i)| **i == Ink::Stroke)
        .map(|(n, _)| n)
        .collect();
    assert_eq!(
        strokes.len(),
        1,
        "exactly one stroke_rect — the selected rule's block-selection outline ({:?})",
        strokes
    );
    let outline = strokes[0];

    // (1) The selection outline BEATS the underlay (underlay is UNDER the chrome).
    assert!(
        underlay < outline,
        "underlay fill (#{underlay}) must precede the selection outline (#{outline}) — \
         the underlay paints UNDER the chrome, not aliased to the overlay slot"
    );
    // (2) The overlay hook still BEATS the outline (the byte-identical regression arm).
    assert!(
        outline < overlay,
        "selection outline (#{outline}) must precede the overlay fill (#{overlay}) — \
         block_overlay stays OVER the chrome"
    );
}

/// The underlay and overlay hooks receive the SAME ctx for the same block.
fn assert_ctx_parity(paged: bool) {
    let (mut h, root, _rule_id, uc, oc) = mount(paged);
    // A fresh recorded paint fires both hooks; the sinks hold the rule's ctx.
    let _ = record(&mut h, root);
    let under = uc
        .borrow()
        .clone()
        .expect("underlay hook fired for the rule");
    let over = oc
        .borrow()
        .clone()
        .expect("overlay hook fired for the rule");
    assert_eq!(
        under, over,
        "underlay and overlay receive IDENTICAL BlockOverlayCtx for the same block \
         (paged = {paged}): under {under:?} vs over {over:?}"
    );
}

// ── (1)+(2) z-order: underlay < outline < overlay, both presentations ─────────
#[test]
fn underlay_under_outline_under_overlay_continuous() {
    on_main(|| assert_zorder(false));
}

#[test]
fn underlay_under_outline_under_overlay_paged() {
    on_main(|| assert_zorder(true));
}

// ── (4) ctx parity: same fragment rect for the same block, both presentations ─
#[test]
fn underlay_overlay_ctx_parity_continuous() {
    on_main(|| assert_ctx_parity(false));
}

#[test]
fn underlay_overlay_ctx_parity_paged() {
    on_main(|| assert_ctx_parity(true));
}
