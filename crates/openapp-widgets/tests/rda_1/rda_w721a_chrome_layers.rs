//! **App chrome over the document is ONE layer type that owns its paint, its
//! hit and its z** (card `w7-21a`; the w7-21 INDEX and its 2026-10-10
//! addendum).
//!
//! A `DocChromeLayer` answers its `rect` once per block fragment; the widget
//! paints it there (clipped to it) and offers it a press only there. The
//! layers are a LIST: painted in registration order within their band
//! (`ChromeZ`), asked at a press in the REVERSE paint order, BEFORE the
//! built-in chrome; the first `begin == true` claims.
//!
//! 1. Two layers, no app ordering: the layer painted on top is asked first and
//!    wins; a decline falls through to the one under it; an Overlay layer is
//!    above an Underlay layer whatever their registration order.
//! 2. Paint = hit: a layer that over-paints its rect shows exactly its rect
//!    (the probe colour's pixel bounding box IS the rect), and a press one
//!    pixel inside each edge is offered to it while one pixel outside is not —
//!    continuous and paged.
//! 3. The press place against the built-ins: a layer claiming a press on a
//!    selected embed's corner handle wins (no resize starts); a declining one
//!    lets the handle take it.
//!
//! Observables: the layers' own logs (who was asked, in which order, what the
//! request said), real pixels of a real frame, the embed renderer's own
//! `resize` calls. The window placement of a fragment comes from the
//! harness's widget bounds and the public `page_rect`, never from the code
//! under test.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Local, Rect as SpaceRect};
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{
    BlockId, DocCaret, DocEmbedRenderer, PageSetup, RichDocModel, RichStyle, SharedRichDocModel,
};
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_doc_area_shared, BlockOverlayCtx, ChromeZ, DocChromeLayer, DocDragRequest, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// What the layers saw: `(layer, press)` in the order they were asked.
type Asked = Rc<RefCell<Vec<(&'static str, DocDragRequest)>>>;
/// The `(ctx, rect)` each paint of a layer received.
type Painted = Rc<RefCell<Vec<(BlockOverlayCtx, SpaceRect<Local>)>>>;

/// A probe layer: its rect is the horizontal slice `[from, to)` (fractions of
/// the fragment width, `grow` px past the fragment's top and bottom — negative
/// insets) on ONE
/// block's first fragment; it paints `ink` 8 px PAST that rect on every side
/// (the clip must hold it), logs every press it is asked, and claims or
/// declines as told.
struct Probe {
    name: &'static str,
    z: ChromeZ,
    block: BlockId,
    from: f32,
    to: f32,
    grow: f32,
    ink: Color,
    claim: bool,
    asked: Asked,
    painted: Painted,
}

impl DocChromeLayer for Probe {
    fn z(&self) -> ChromeZ {
        self.z
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<SpaceRect<Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        (ctx.block == self.block && ctx.fragment_index == 0).then(|| {
            let r = ctx.rect;
            SpaceRect::new(
                (r.origin.x + r.size.width * self.from).round(),
                (r.origin.y - self.grow).round(),
                (r.size.width * (self.to - self.from)).round(),
                (r.size.height + 2.0 * self.grow).max(6.0).round(),
            )
        })
    }
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        rect: SpaceRect<Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        self.painted.borrow_mut().push((ctx.clone(), rect));
        let over = SpaceRect::new(
            rect.origin.x - 8.0,
            rect.origin.y - 8.0,
            rect.size.width + 16.0,
            rect.size.height + 16.0,
        );
        painter.fill_rect(over, &Paint::Solid(self.ink));
    }
    fn begin(
        &self,
        req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: SpaceRect<Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        self.asked.borrow_mut().push((self.name, req.clone()));
        self.claim
    }
}

struct Spec {
    name: &'static str,
    z: ChromeZ,
    from: f32,
    to: f32,
    ink: Color,
    claim: bool,
}

struct Rig {
    h: HeadlessHarness<WidgetApp>,
    root: WidgetId,
    asked: Asked,
    painted: Vec<Painted>,
}

fn text_model(paged: bool) -> SharedRichDocModel {
    let mut m = RichDocModel::new();
    if paged {
        assert!(m.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(420.0)
                .with_page_height(300.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(1)
                .with_column_gap(24.0)
        ));
    }
    m.push_paragraph(
        "The first paragraph of the document, a line or two long.",
        RichStyle::plain(),
    );
    m.push_paragraph("A second paragraph under it.", RichStyle::plain());
    SharedRichDocModel::new(m)
}

/// The layers of `specs`, registered in that order on block 0, over a
/// two-paragraph document, painted at scale 1.
fn rig(paged: bool, specs: &[Spec]) -> Rig {
    openapp_text::install_default_text_model_registry_factory();
    let model = text_model(paged);
    let block = model.borrow().block(0).id();
    let asked: Asked = Rc::default();
    let painted: Vec<Painted> = specs.iter().map(|_| Painted::default()).collect();
    let layers: Vec<Probe> = specs
        .iter()
        .zip(&painted)
        .map(|(s, p)| Probe {
            name: s.name,
            z: s.z,
            block,
            from: s.from,
            to: s.to,
            grow: -4.0,
            ink: s.ink,
            claim: s.claim,
            asked: Rc::clone(&asked),
            painted: Rc::clone(p),
        })
        .collect();
    let layers = RefCell::new(Some(layers));
    let app = WidgetApp::new(move || {
        let mut area = rich_doc_area_shared(model.clone()).font_size(16.0);
        if paged {
            area = area.paged(true);
        }
        for layer in layers.borrow_mut().take().expect("built once") {
            area = area.chrome_layer(layer);
        }
        WidgetApp::root(area)
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .scale_factor(1.0)
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    Rig {
        h,
        root,
        asked,
        painted,
    }
}

impl Rig {
    fn with_area<R>(&self, f: impl FnOnce(&RichDocArea) -> R) -> R {
        let runtime = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(self.root).expect("root present") as &dyn Any)
            .downcast_ref::<RichDocArea>()
            .expect("a RichDocArea");
        f(area)
    }

    /// Layer `i`'s last painted rect, in WINDOW space: its local rect moved by
    /// the widget's window origin and — paged — by the page card's origin
    /// (`page_rect`, content space = widget-local at scroll 0).
    fn window_rect(&self, i: usize) -> Rect {
        let (ctx, rect) = self.painted[i]
            .borrow()
            .last()
            .expect("the layer painted")
            .clone();
        let owner = self
            .h
            .widget_bounds(self.root)
            .expect("the editor's allocation");
        let (mut x, mut y) = (owner.origin.x, owner.origin.y);
        if let Some(page) = ctx.page {
            let card = self
                .with_area(|a| a.handle().page_rect(page))
                .expect("the page card");
            x += card.origin.x;
            y += card.origin.y;
        }
        Rect::new(
            rect.origin.x + x,
            rect.origin.y + y,
            rect.size.width,
            rect.size.height,
        )
    }

    fn names(&self) -> Vec<&'static str> {
        self.asked.borrow().iter().map(|(n, _)| *n).collect()
    }
}

fn centre(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

const RED: Color = Color::rgb(251, 3, 7);
const BLUE: Color = Color::rgb(5, 9, 249);

fn spec(name: &'static str, z: ChromeZ, from: f32, to: f32, ink: Color, claim: bool) -> Spec {
    Spec {
        name,
        z,
        from,
        to,
        ink,
        claim,
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=two DocChromeLayers with overlapping rects on one fragment, mounted on a real runtime: a press in the overlap is asked of the later-registered (top-painted) layer first, which claims — the earlier one is never asked; registered the other way round, the other one wins; a top layer that declines lets the one under it claim; an Overlay layer is asked before an Underlay layer registered after it
#[test]
fn the_top_layer_wins_the_press_without_the_app_ordering_them() {
    on_main(|| {
        let mut failures = Vec::new();
        let cases: [(&str, Vec<Spec>, Vec<&str>); 4] = [
            (
                "A then B, both claim",
                vec![
                    spec("A", ChromeZ::Overlay, 0.0, 0.6, RED, true),
                    spec("B", ChromeZ::Overlay, 0.3, 0.9, BLUE, true),
                ],
                vec!["B"],
            ),
            (
                "B then A, both claim",
                vec![
                    spec("B", ChromeZ::Overlay, 0.3, 0.9, BLUE, true),
                    spec("A", ChromeZ::Overlay, 0.0, 0.6, RED, true),
                ],
                vec!["A"],
            ),
            (
                "A then B, B declines",
                vec![
                    spec("A", ChromeZ::Overlay, 0.0, 0.6, RED, true),
                    spec("B", ChromeZ::Overlay, 0.3, 0.9, BLUE, false),
                ],
                vec!["B", "A"],
            ),
            (
                "Overlay O then Underlay U",
                vec![
                    spec("O", ChromeZ::Overlay, 0.0, 0.6, RED, true),
                    spec("U", ChromeZ::Underlay, 0.3, 0.9, BLUE, true),
                ],
                vec!["O"],
            ),
        ];
        for (label, specs, want) in cases {
            let mut r = rig(false, &specs);
            // The overlap: x in [0.3, 0.6) of the fragment, read off both
            // layers' painted rects.
            let (a, b) = (r.window_rect(0), r.window_rect(1));
            let left = a.origin.x.max(b.origin.x);
            let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
            let at = Point::new((left + right) / 2.0, a.origin.y + a.size.height / 2.0);
            let _ = r.h.click_at(at);
            let _ = r.h.tick();
            let got = r.names();
            if got != want {
                failures.push(format!(
                    "{label}: a press in the overlap asked {got:?}, want {want:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w7-21a] two layers: {} findings\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

/// The bounding box of the pixels painted exactly `ink`, in window space.
fn ink_box(h: &mut HeadlessHarness<WidgetApp>, ink: Color) -> Option<Rect> {
    let [r, g, b] = [ink.r(), ink.g(), ink.b()];
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..WIN.height as u32 {
        for x in 0..WIN.width as u32 {
            let p = h.pixel_at(x, y);
            if p[0] == r && p[1] == g && p[2] == b {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x0 <= x1).then(|| {
        Rect::new(
            x0 as f32,
            y0 as f32,
            (x1 + 1 - x0) as f32,
            (y1 + 1 - y0) as f32,
        )
    })
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=a DocChromeLayer that fills its rect PLUS 8 px on every side with an unpaintable probe colour, continuous and paged, painted on a real raster: the probe pixels' bounding box equals the layer's rect (the clip IS the rect); a press one pixel inside each of the box's edges is offered to the layer, one pixel outside each edge is not
#[test]
fn a_layers_painted_rect_is_its_hit_rect() {
    on_main(|| {
        let mut failures = Vec::new();
        for paged in [false, true] {
            let mode = if paged { "paged" } else { "continuous" };
            let mut r = rig(paged, &[spec("L", ChromeZ::Overlay, 0.2, 0.7, RED, true)]);
            let rect = r.window_rect(0);
            let Some(ink) = ink_box(&mut r.h, RED) else {
                failures.push(format!("{mode}: the layer painted no pixel"));
                continue;
            };
            let off = |a: f32, b: f32| (a - b).abs() > 0.5;
            if off(ink.origin.x, rect.origin.x)
                || off(ink.origin.y, rect.origin.y)
                || off(ink.size.width, rect.size.width)
                || off(ink.size.height, rect.size.height)
            {
                failures.push(format!(
                    "{mode}: the painted pixels span {ink:?}, the layer's rect is {rect:?}"
                ));
                continue;
            }
            let c = centre(ink);
            let (l, t, rt, b) = (
                ink.origin.x,
                ink.origin.y,
                ink.origin.x + ink.size.width,
                ink.origin.y + ink.size.height,
            );
            let inside = [
                Point::new(l + 1.0, c.y),
                Point::new(rt - 1.0, c.y),
                Point::new(c.x, t + 1.0),
                Point::new(c.x, b - 1.0),
            ];
            let outside = [
                Point::new(l - 1.0, c.y),
                Point::new(rt + 1.0, c.y),
                Point::new(c.x, t - 1.0),
                Point::new(c.x, b + 1.0),
            ];
            for at in inside {
                let before = r.asked.borrow().len();
                let _ = r.h.click_at(at);
                let _ = r.h.tick();
                if r.asked.borrow().len() != before + 1 {
                    failures.push(format!("{mode}: a press at {at:?}, 1 px inside the painted rect {ink:?}, was not offered to the layer"));
                }
            }
            for at in outside {
                let before = r.asked.borrow().len();
                let _ = r.h.click_at(at);
                let _ = r.h.tick();
                if r.asked.borrow().len() != before {
                    failures.push(format!("{mode}: a press at {at:?}, 1 px outside the painted rect {ink:?}, was offered to the layer"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w7-21a] paint = hit: {} findings\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// ── (3) the press place against the built-in embed handles ──────────────────

/// An embed renderer with the built-in corner handles; it paints its box in
/// `MARKER` and records every `resize` the editor hands it.
struct Embed(Rc<RefCell<usize>>);
const MARKER: Color = Color::rgb(20, 160, 90);
impl DocEmbedRenderer for Embed {
    fn measure(&self, _payload: &dyn Any, _wrap_width: f32) -> f32 {
        40.0
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: SpaceRect<Local>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(MARKER));
    }
    fn offers_resize_handles(&self, _payload: &dyn Any) -> bool {
        true
    }
    fn resize(&self, _payload: &dyn Any, requested: Size, _wrap_width: f32) -> Option<Size> {
        *self.0.borrow_mut() += 1;
        Some(requested)
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=para · selected resizable embed · para; a DocChromeLayer whose rect covers the embed fragment right of its interior: a press-drag on the embed's bottom-right corner handle is offered to the layer first (its request names the corner); claiming, the layer wins and the renderer sees no resize; declining, the handle takes the drag and the renderer is asked to resize
#[test]
fn a_claiming_layer_wins_a_press_on_an_embed_handle_and_a_declining_one_lets_the_handle_take_it() {
    on_main(|| {
        let mut failures = Vec::new();
        for claim in [true, false] {
            openapp_text::install_default_text_model_registry_factory();
            let model = {
                let mut m = RichDocModel::new();
                m.push_paragraph("aaa", RichStyle::plain());
                m.push_paragraph("bbb", RichStyle::plain());
                m.insert_embed_after(DocCaret::start(), Rc::new(0u8) as Rc<dyn Any>);
                assert!(m.set_embed_display(
                    1,
                    Some(Size {
                        width: 200.0,
                        height: 100.0
                    })
                ));
                SharedRichDocModel::new(m)
            };
            let block = model.borrow().block(1).id();
            let asked: Asked = Rc::default();
            let resizes = Rc::new(RefCell::new(0usize));
            // 16 px past the fragment's top and bottom: the corner handles (and
            // their grab slop) straddle the box's edges.
            let layer = Probe {
                name: "L",
                z: ChromeZ::Overlay,
                block,
                from: 0.15,
                to: 1.0,
                grow: 16.0,
                ink: RED,
                claim,
                asked: Rc::clone(&asked),
                painted: Painted::default(),
            };
            let layer = RefCell::new(Some(layer));
            let (m2, r2) = (model.clone(), Rc::clone(&resizes));
            let app = WidgetApp::new(move || {
                let area = rich_doc_area_shared(m2.clone())
                    .font_size(16.0)
                    .embed_renderer(Embed(Rc::clone(&r2)));
                WidgetApp::root(area.chrome_layer(layer.borrow_mut().take().expect("built once")))
            });
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .scale_factor(1.0)
                .unpainted()
                .install(app);
            h.observe_native_fills(fills.clone());
            for _ in 0..3 {
                let _ = h.tick();
            }
            let root = h
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .root()
                .expect("root set");
            let mut r = Rig {
                h,
                root,
                asked: Rc::clone(&asked),
                painted: Vec::new(),
            };
            let embed = |fills: &openapp_paint::test_support::NativeFillProbe| {
                let f = fills
                    .records()
                    .iter()
                    .rev()
                    .find(|f| f.color == MARKER)
                    .expect("the embed painted")
                    .rect;
                Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height)
            };
            // Select the embed: a click on its interior, left of the layer.
            let b = embed(&fills);
            let _ = r.h.click_at(Point::new(
                b.origin.x + 6.0,
                b.origin.y + b.size.height / 2.0,
            ));
            let _ = r.h.tick();
            let asked_before = r.asked.borrow().len();
            if asked_before != 0 {
                failures.push(format!(
                    "claim={claim}: the selecting click (left of the layer) was offered to it"
                ));
            }
            // Drag the bottom-right corner handle.
            let grab = Point::new(b.origin.x + b.size.width, b.origin.y + b.size.height);
            let _ = r.h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: grab,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = r.h.tick();
            let to = Point::new(grab.x + 30.0, grab.y + 20.0);
            let _ = r.h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: to,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            let _ = r.h.tick();
            let _ = r.h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: to,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            for _ in 0..2 {
                let _ = r.h.tick();
            }
            let asked = r.asked.borrow();
            match asked.last() {
                Some((_, req)) if req.target.resize_corner.is_some() => {}
                Some(_) => failures.push(format!("claim={claim}: the layer was asked, but its request names no corner handle (the press missed the handle)")),
                None => failures.push(format!("claim={claim}: the press on the handle was not offered to the layer")),
            }
            let resized = *resizes.borrow();
            if claim && resized != 0 {
                failures.push(format!("claim=true: the layer claimed the handle's press, yet the renderer was asked to resize {resized} times"));
            }
            if !claim && resized == 0 {
                failures.push(
                    "claim=false: the layer declined, yet the handle did not resize the embed"
                        .to_owned(),
                );
            }
        }
        assert!(
            failures.is_empty(),
            "[w7-21a] the press place: {} findings\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

/// RDA-0 records the actual layer pixels and press ordering on both presentations.
#[test]
fn rda0_capture_chrome_frames_and_operation_streams() {
    on_main(|| {
        let output = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT").map(std::path::PathBuf::from);
        if let Some(path) = &output {
            std::fs::create_dir_all(path).unwrap();
        }
        for paged in [false, true] {
            let mut r = rig(
                paged,
                &[
                    spec("under", ChromeZ::Underlay, 0.0, 0.9, RED, true),
                    spec("top", ChromeZ::Overlay, 0.0, 0.9, BLUE, false),
                ],
            );
            let at = centre(r.window_rect(1));
            r.h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            r.h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            r.h.tick();
            assert_eq!(r.names(), vec!["top", "under"]);
            assert!(ink_box(&mut r.h, BLUE).is_some());
            if let Some(output) = &output {
                let stem = if paged {
                    "chrome-paged"
                } else {
                    "chrome-continuous"
                };
                std::fs::write(output.join(format!("{stem}.rgba")), r.h.framebuffer_rgba())
                    .unwrap();
                openapp_widgets_testkit::dump::dump_with_traces(&mut r.h, &output.join(stem), None)
                    .expect("reference dump");
                std::fs::write(
                    output.join(format!("{stem}.txt")),
                    format!(
                        "painted={:?}\nasked={:?}\n",
                        r.painted
                            .iter()
                            .map(|p| p.borrow().clone())
                            .collect::<Vec<_>>(),
                        r.asked.borrow()
                    ),
                )
                .unwrap();
            }
        }
    });
}
