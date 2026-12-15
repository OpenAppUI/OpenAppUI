//! **w5-177 — the embed resize affordance is TWO-dimensional: four corner
//! handles feeding the renderer's two-dimensional clamp.**
//!
//! `DocEmbedRenderer::resize(payload, requested: Size, wrap)` is a pure clamp
//! over a 2-D box whose doc names the aspect ratio as the thing to inspect.
//! The editor's built-in affordance fed it from ONE bottom-centre square that
//! moved height only, so an aspect-locking clamp could never be exercised by
//! the editor's own drag. The rule (macOS status quo — Pages / TextEdit /
//! Preview resize from the corners; one geometry on every host):
//!
//! - the handles are the FOUR CORNERS of the selected resizable embed's
//!   display box, painted where they grab, in BOTH view modes;
//! - a corner drag hands the clamp the start box grown by BOTH deltas (sign
//!   by corner); the clamp alone decides aspect / min / max / wrap;
//! - the horizontal anchor is the opposite EDGE (a left-corner drag moves
//!   `x_offset` so the right edge stays); the vertical anchor is the box's
//!   FLOW TOP — a document flow fixes the top, so a top-corner drag grows
//!   (up = grow) downward from it;
//! - each corner shows its diagonal resize cursor, read from the PAINTED
//!   position (top-left / bottom-right `NwseResize`, the other two
//!   `NeswResize`) whatever the window direction;
//! - the clamp sees the wrap the row LAID OUT at (paged: the column band, not
//!   the continuous window band).
//!
//! Observables are the model's display box, the renderer's own calls, the
//! actual backend fills (`NativeFillProbe`) and `Widget::cursor_icon` — no
//! private geometry. Box geometry is DERIVED from the renderer's painted
//! bounds; expected sizes are DERIVED from the clamp the test installs.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::Local;
use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_paint::test_support::NativeFillProbe;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_style::Theme;
use openapp_text::{
    DocCaret, DocEmbedRenderer, PageSetup, RichDocModel, RichStyle, SharedRichDocModel,
};
use openapp_widget::Styled as _;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};
/// The embed's marker ink (the renderer paints its whole box with it).
const MARKER: Color = Color::rgb(20, 160, 90);
/// The embed block (paragraph 0 · embed 1 · paragraph 2).
const EMBED: usize = 1;
/// The aspect the probe's clamp locks (width : height).
const ASPECT: f32 = 2.0;

/// The compact page the paged arms carve (the `rda_mode_matrix` shape —
/// page 0 fully on-screen at scroll 0); its column is narrower than the
/// continuous wrap, so a wrong wrap is visible.
fn compact_setup() -> PageSetup {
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
}

// ── probe renderer ──────────────────────────────────────────────────────────

/// What the editor handed the renderer.
#[derive(Default)]
struct Calls {
    /// `(requested, wrap_width)` of every `resize`.
    resizes: Vec<(Size, f32)>,
}

/// An aspect-locking PURE clamp: the largest `ASPECT`-shaped box inside the
/// request and the wrap. Stores nothing.
fn aspect_fit(requested: Size, wrap: f32) -> Size {
    let width = requested
        .width
        .min(requested.height * ASPECT)
        .min(wrap)
        .max(8.0);
    Size {
        width,
        height: width / ASPECT,
    }
}

struct Probe(Rc<RefCell<Calls>>);

impl DocEmbedRenderer for Probe {
    fn measure(&self, _payload: &dyn Any, _wrap_width: f32) -> f32 {
        40.0
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<Local>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(MARKER));
    }
    fn offers_resize_handles(&self, _payload: &dyn Any) -> bool {
        true
    }
    fn resize(&self, _payload: &dyn Any, requested: Size, wrap_width: f32) -> Option<Size> {
        self.0.borrow_mut().resizes.push((requested, wrap_width));
        Some(aspect_fit(requested, wrap_width))
    }
}

// ── harness ─────────────────────────────────────────────────────────────────

struct Rig {
    h: HeadlessHarness<WidgetApp>,
    root: WidgetId,
    model: SharedRichDocModel,
    calls: Rc<RefCell<Calls>>,
    fills: NativeFillProbe,
    /// The fill-record mark taken just before the selection click: every
    /// fill after it was painted with the embed selected.
    selected_mark: usize,
}

/// para · embed (display `start`, `x_offset`) · para, continuous or paged,
/// in `dir`. The embed starts SELECTED (one click on its interior).
fn rig(paged: bool, dir: LayoutDirection, start: Size, x_offset: f32) -> Rig {
    rig_zoomed(paged, dir, start, x_offset, 1.0)
}

/// [`rig`] with a paged view zoom (`1.0` = none).
fn rig_zoomed(paged: bool, dir: LayoutDirection, start: Size, x_offset: f32, zoom: f32) -> Rig {
    let model = {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(DocCaret::start(), Rc::new(0u8) as Rc<dyn Any>);
        assert!(m.set_embed_display(EMBED, Some(start)));
        assert!(m.set_embed_x_offset(EMBED, x_offset));
        SharedRichDocModel::new(m)
    };
    let calls = Rc::new(RefCell::new(Calls::default()));
    let fills = NativeFillProbe::default();
    let (m2, c2) = (model.clone(), calls.clone());
    let app = WidgetApp::new(move || {
        let mut area = rich_doc_area_shared(m2.clone())
            .font_size(16.0)
            .embed_renderer(Probe(c2.clone()));
        if paged {
            area = area.paged(true);
        }
        if zoom != 1.0 {
            area = area.page_zoom(zoom);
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
    h.observe_native_fills(fills.clone());
    if dir.is_rtl() {
        h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    }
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
    let mut rig = Rig {
        h,
        root,
        model,
        calls,
        fills,
        selected_mark: 0,
    };
    let b = rig.embed_box();
    rig.selected_mark = rig.fills.records().len();
    let inside = Point::new(b.origin.x + 10.0, b.origin.y + b.size.height / 2.0);
    {
        let __w606_arg_0 = inside;
        let __w606_receiver = &mut rig;
        let pos: Point = __w606_arg_0;
        {
            let _ = __w606_receiver.h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            __w606_receiver.h.tick()
        };
    };
    {
        let __w606_arg_0 = inside;
        let __w606_receiver = &mut rig;
        let pos: Point = __w606_arg_0;
        {
            let _ = __w606_receiver.h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            __w606_receiver.h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.h.tick();
            }
        };
    };
    rig
}

impl Rig {
    /// The embed's display box in window space — the LAST marker fill the
    /// renderer actually painted (unclipped: page 0 / the viewport hold it).
    fn embed_box(&self) -> Rect {
        let records = self.fills.records();
        let r = records
            .iter()
            .rev()
            .find(|f| f.color == MARKER)
            .expect("the embed painted")
            .rect;
        Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
    }
    fn display(&self) -> Size {
        self.model
            .borrow()
            .block(EMBED)
            .as_embed()
            .unwrap()
            .display()
            .expect("a display box")
    }
    /// The block-outline-ink fills painted since record `mark`.
    fn outline_ink_since(&self, mark: usize) -> Vec<Rect> {
        let ink = openapp_style::defaults::rich_doc_area(&Theme::light()).block_outline;
        self.fills.records()[mark..]
            .iter()
            .filter(|f| f.color == ink)
            .map(|f| {
                Rect::new(
                    f.rect.origin.x,
                    f.rect.origin.y,
                    f.rect.size.width,
                    f.rect.size.height,
                )
            })
            .collect()
    }
    fn cursor_at(&self, pos: Point) -> Option<CursorIcon> {
        let owner = self
            .h
            .widget_bounds(self.root)
            .expect("native editor allocation");
        let local = openapp_geo::space::Point::new(pos.x - owner.origin.x, pos.y - owner.origin.y);
        let runtime = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(self.root).expect("root present") as &dyn Any)
            .downcast_ref::<RichDocArea>()
            .expect("root is a RichDocArea");
        <RichDocArea as Widget>::cursor_icon(area, local)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}
const CORNERS: [Corner; 4] = [
    Corner::TopLeft,
    Corner::TopRight,
    Corner::BottomLeft,
    Corner::BottomRight,
];

impl Corner {
    fn of(self, b: Rect) -> Point {
        let x = match self {
            Corner::TopLeft | Corner::BottomLeft => b.origin.x,
            _ => b.origin.x + b.size.width,
        };
        let y = match self {
            Corner::TopLeft | Corner::TopRight => b.origin.y,
            _ => b.origin.y + b.size.height,
        };
        Point::new(x, y)
    }
    /// The diagonal the painted corner resizes along.
    fn cursor(self) -> CursorIcon {
        match self {
            Corner::TopLeft | Corner::BottomRight => CursorIcon::NwseResize,
            Corner::TopRight | Corner::BottomLeft => CursorIcon::NeswResize,
        }
    }
}

fn centre(r: &Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}
fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= 0.5 && (a.y - b.y).abs() <= 0.5
}
fn bottom_centre(b: Rect) -> Point {
    Point::new(b.origin.x + b.size.width / 2.0, b.origin.y + b.size.height)
}
fn is_resize_cursor(c: Option<CursorIcon>) -> bool {
    matches!(
        c,
        Some(
            CursorIcon::NwseResize
                | CursorIcon::NeswResize
                | CursorIcon::NsResize
                | CursorIcon::EwResize
        )
    )
}

const START: Size = Size {
    width: 200.0,
    height: 100.0,
};

// ── (1) a corner drag hands the clamp BOTH deltas ───────────────────────────

#[test]
fn a_bottom_right_corner_drag_hands_the_clamp_both_deltas_and_keeps_the_left_edge_and_top() {
    on_main(|| {
        let mut r = rig(false, LayoutDirection::Ltr, START, 0.0);
        let before = r.embed_box();
        let grab = Corner::BottomRight.of(before);
        {
            let __w606_arg_0 = grab;
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x + 40.0, grab.y + 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x + 40.0, grab.y + 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };

        let (requested, wrap) = *r
            .calls
            .borrow()
            .resizes
            .last()
            .expect("a bottom-right corner drag must reach the renderer's clamp");
        assert_eq!(
            requested,
            Size {
                width: START.width + 40.0,
                height: START.height + 10.0
            },
            "the editor hands the clamp the start box grown by BOTH deltas"
        );
        assert_eq!(
            r.display(),
            aspect_fit(requested, wrap),
            "the clamp's answer is the stored box"
        );
        assert!(
            r.display().width != START.width && r.display().height != START.height,
            "an aspect-locking clamp changes BOTH dimensions, got {:?}",
            r.display()
        );
        let after = r.embed_box();
        assert!(
            (after.origin.x - before.origin.x).abs() <= 0.5,
            "the left edge (opposite edge) stays"
        );
        assert!(
            (after.origin.y - before.origin.y).abs() <= 0.5,
            "the flow top stays"
        );
    });
}

#[test]
fn a_top_left_corner_drag_grows_up_and_left_keeping_the_right_edge_and_the_flow_top() {
    on_main(|| {
        let mut r = rig(false, LayoutDirection::Ltr, START, 100.0);
        let before = r.embed_box();
        let grab = Corner::TopLeft.of(before);
        {
            let __w606_arg_0 = grab;
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x - 40.0, grab.y - 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x - 40.0, grab.y - 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };

        let (requested, wrap) = *r
            .calls
            .borrow()
            .resizes
            .last()
            .expect("a top-left corner drag must reach the renderer's clamp");
        assert_eq!(
            requested,
            Size {
                width: START.width + 40.0,
                height: START.height + 10.0
            },
            "left / up from the top-left corner GROWS the box on both axes"
        );
        assert_eq!(r.display(), aspect_fit(requested, wrap));
        let after = r.embed_box();
        let right = |b: Rect| b.origin.x + b.size.width;
        assert!(
            (right(after) - right(before)).abs() <= 0.5,
            "the right edge (opposite edge) stays: {before:?} -> {after:?}"
        );
        assert!(
            (after.origin.y - before.origin.y).abs() <= 0.5,
            "the box grows DOWNWARD from its flow top: {before:?} -> {after:?}"
        );
    });
}

// ── (2) four handles, painted on the corners, in both view modes ────────────

#[test]
fn four_handles_are_painted_centred_on_the_box_corners_and_none_at_the_bottom_centre() {
    on_main(|| {
        for paged in [false, true] {
            let r = rig(paged, LayoutDirection::Ltr, START, 0.0);
            let mark = r.selected_mark;
            let b = r.embed_box();
            let ink = r.outline_ink_since(mark);
            for c in CORNERS {
                assert!(
                    ink.iter().any(|f| near(centre(f), c.of(b))),
                    "paged={paged}: a handle is painted centred on the {c:?} corner of {b:?}; outline-ink fills {ink:?}"
                );
            }
            assert!(
                !ink.iter().any(|f| near(centre(f), bottom_centre(b))),
                "paged={paged}: no handle at the bottom centre (the one-dimensional square is gone)"
            );
        }
    });
}

// ── (3) the cursor per corner, from the painted position ────────────────────

#[test]
fn each_corner_shows_its_diagonal_resize_cursor_in_both_directions_and_modes() {
    on_main(|| {
        for paged in [false, true] {
            for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let r = rig(paged, dir, START, 0.0);
                let b = r.embed_box();
                for c in CORNERS {
                    assert_eq!(
                        r.cursor_at(c.of(b)),
                        Some(c.cursor()),
                        "paged={paged} {dir:?}: the {c:?} corner shows its diagonal"
                    );
                }
                assert!(
                    !is_resize_cursor(r.cursor_at(bottom_centre(b))),
                    "paged={paged} {dir:?}: the bottom centre is no handle"
                );
            }
        }
    });
}

// ── (4) paged: painted ⇔ grabbable ──────────────────────────────────────────

#[test]
fn paged_handles_are_painted_exactly_where_they_grab() {
    on_main(|| {
        let r = rig(true, LayoutDirection::Ltr, START, 0.0);
        let mark = r.selected_mark;
        let b = r.embed_box();
        let ink = r.outline_ink_since(mark);
        let candidates: Vec<Point> = CORNERS
            .iter()
            .map(|c| c.of(b))
            .chain([bottom_centre(b)])
            .collect();
        let mut grabbable = 0;
        for p in candidates {
            let grabs = is_resize_cursor(r.cursor_at(p));
            let painted = ink.iter().any(|f| near(centre(f), p));
            assert_eq!(
                grabs, painted,
                "paged: at {p:?} the handle grabs={grabs} but painted={painted}"
            );
            grabbable += usize::from(grabs);
        }
        assert_eq!(grabbable, 4, "paged: four grabbable, painted handles");
    });
}

// ── (5) paged: the clamp sees the wrap the row laid out at ──────────────────

#[test]
fn a_paged_corner_drag_clamps_against_the_wrap_the_row_laid_out_at() {
    on_main(|| {
        // A display box WIDER than any band: the row lays it out clamped to
        // its wrap, so the painted width IS the wrap the row laid out at.
        let mut r = rig(
            true,
            LayoutDirection::Ltr,
            Size {
                width: 4000.0,
                height: 100.0,
            },
            0.0,
        );
        let laid_out = r.embed_box().size.width;
        assert!(
            laid_out < WIN.width - 100.0,
            "paged: the row lays out in the column band, got {laid_out}"
        );
        let grab = Corner::BottomRight.of(r.embed_box());
        {
            let __w606_arg_0 = grab;
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x - 20.0, grab.y + 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x - 20.0, grab.y + 10.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        let (_, wrap) = *r
            .calls
            .borrow()
            .resizes
            .last()
            .expect("a paged corner drag reaches the clamp");
        assert_eq!(
            wrap, laid_out,
            "paged: the clamp's wrap is the column band the row laid out at, not the window band"
        );
    });
}

// ── (5b) paged under zoom: the handles stay on the painted corners and a
//         window drag resizes in text units ───────────────────────────────

#[test]
fn a_zoomed_page_paints_its_handles_where_they_grab_and_drags_in_text_units() {
    on_main(|| {
        const ZOOM: f32 = 1.5;
        let mut r = rig_zoomed(true, LayoutDirection::Ltr, START, 0.0, ZOOM);
        let ink = r.outline_ink_since(r.selected_mark);
        let b = r.embed_box();
        assert!(
            (b.size.width - START.width * ZOOM).abs() <= 0.5,
            "the zoomed box paints at display x zoom, got {b:?}"
        );
        for c in CORNERS {
            let p = c.of(b);
            assert!(
                ink.iter().any(|f| near(centre(f), p)),
                "zoom {ZOOM}: a handle is painted centred on the {c:?} corner of {b:?}"
            );
            assert_eq!(
                r.cursor_at(p),
                Some(c.cursor()),
                "zoom {ZOOM}: the {c:?} corner grabs"
            );
        }
        let grab = Corner::BottomRight.of(b);
        {
            let __w606_arg_0 = grab;
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x + 30.0, grab.y + 15.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
        };
        {
            let __w606_arg_0 = Point::new(grab.x + 30.0, grab.y + 15.0);
            let __w606_receiver = &mut r;
            let pos: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        let (requested, _) = *r
            .calls
            .borrow()
            .resizes
            .last()
            .expect("a zoomed corner drag reaches the clamp");
        assert_eq!(
            requested,
            Size {
                width: START.width + 30.0 / ZOOM,
                height: START.height + 15.0 / ZOOM
            },
            "window deltas reach the clamp in TEXT units (÷ zoom)"
        );
    });
}

// ── (6) AP#15 source arm: the flag says what it does ────────────────────────

#[test]
fn the_renderer_flag_is_offers_resize_handles_not_resizable() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-text/src/doc_layout.rs"
    ))
    .expect("read openapp-text doc_layout.rs");
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let src = squash(&src);
    for (trait_name, payload) in [
        ("DocEmbedRenderer", "&dyn std::any::Any"),
        ("TypedDocEmbedRenderer", "&P"),
    ] {
        let decl = format!("fn offers_resize_handles(&self, payload: {payload}) -> bool {{");
        assert!(
            src.contains(&decl),
            "{trait_name} declares `{decl}` (the question is about the BUILT-IN handles)"
        );
        let old = format!("fn resizable(&self, payload: {payload}) -> bool {{");
        assert!(
            !src.contains(&old),
            "{trait_name} no longer declares `{old}` (tombstoned)"
        );
    }
}
