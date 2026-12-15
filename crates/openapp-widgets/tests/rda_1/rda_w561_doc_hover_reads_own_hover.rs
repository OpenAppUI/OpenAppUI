//! **`DocHoverReporter` answers "which document region is under the pointer"
//! from the node's OWN hover bit** (card `w5-61`).
//!
//! A document region can be under the pointer only while the RichDocArea
//! itself is the hit leaf: it has no arena children (an inline embed is ink it
//! paints, not a child widget). `pseudo::HOVER_WITHIN` reaches it only
//! through a popup it declared, its context menu, and then no document region
//! is under the pointer. So the reporter gates on `pseudo::HOVER`, never on
//! `HOVER_WITHIN` (which `HoverReporter` reads for a container, whose subtree
//! is real content).
//!
//! 1. Guard: over an inline embed the RichDocArea is the leaf (it holds
//!    `HOVER`) and the reporter's target is present.
//! 2. With the document's context menu open and the pointer over the menu,
//!    the RichDocArea carries `HOVER_WITHIN` (the bit IS there) and the
//!    reporter's target is `None` (it is deliberately not read). A reporter
//!    reading `HOVER | HOVER_WITHIN` keeps the stale region lit behind the
//!    menu: RED.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{BytePos, DocCaret, DocEmbedRenderer, RichDocModel, RichStyle};
use openapp_widget::{pseudo, PseudoBits, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, DocHoverReporter, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};

/// Embed row height: a comfortable probe band.
const EMBED_H: f32 = 90.0;

struct Embed;

/// An embed renderer that paints nothing and claims no cursor: the embed is
/// document ink the RichDocArea paints, not a child widget.
struct QuietRenderer;

impl DocEmbedRenderer for QuietRenderer {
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
}

/// A paragraph, then an embed block.
fn model_with_embed() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("some words before the embed", RichStyle::plain());
    let last = m.block_count() - 1;
    m.insert_embed_after(
        DocCaret {
            block: last,
            pos: BytePos(0),
        },
        Rc::new(Embed),
    );
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(reporter: DocHoverReporter) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let model = model_with_embed();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .embed_renderer(QuietRenderer)
                .with_hover_reporter(reporter.clone()),
        )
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

/// The embed block's placed rect (window coordinates at scroll 0).
fn embed_band(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rect {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    let id = {
        let m = area.model_rc_for_test();
        let m = m.borrow();
        let idx = (0..m.block_count())
            .find(|&i| m.block(i).as_embed().is_some())
            .expect("an embed block");
        m.block(idx).id()
    };
    let rects = area.handle().block_rects(id);
    assert_eq!(rects.len(), 1, "the embed places one fragment ({rects:?})");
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

fn move_to(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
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
}

fn bits(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> PseudoBits {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arena()
        .pseudo_state_bits(id)
}

fn centre(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

#[test]
fn the_pointer_over_an_inline_embed_is_over_the_document() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(reporter.clone());
        let p = centre(embed_band(&h, root));
        move_to(&mut h, p);
        let leaf = h.hit_chain(p).first().map(|e| e.widget);
        assert_eq!(
            leaf,
            Some(root),
            "control: over its embed the RichDocArea is the hit leaf"
        );
        assert_ne!(
            bits(&h, root) & pseudo::HOVER,
            0,
            "control: the RichDocArea holds HOVER"
        );
        assert!(
            reporter.target().is_some(),
            "the pointer over the document's embed is over the document: the reporter has a target"
        );
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-own-hover")
            .expect("actual own-hover frame");
    });
}

#[test]
fn a_document_region_is_not_hovered_behind_its_own_context_menu() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(reporter.clone());
        let p = centre(embed_band(&h, root));
        move_to(&mut h, p);
        assert!(
            reporter.target().is_some(),
            "control: a region is under the pointer"
        );

        // Open the document's context menu at the pointer.
        for event in [
            openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
            openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
            }
            .build(),
        ] {
            {
                let _ = h.dispatch_event(&event);
                h.tick()
            };
        }
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // A point over the menu: the first probe point whose topmost hit is
        // not the RichDocArea.
        let over_menu = (0..60)
            .flat_map(|i| {
                [20.0_f32, 60.0, 100.0]
                    .map(|dx| openapp_geo::space::Point::new(p.x + dx, p.y + i as f32 * 6.0))
            })
            .find(|q| {
                h.hit_chain(*q)
                    .first()
                    .is_some_and(|e| e.widget != root && e.type_name.contains("Menu"))
            });
        let Some(q) = over_menu else {
            panic!("precondition: the right-click opened no context menu under the probe points");
        };
        move_to(&mut h, q);

        let b = bits(&h, root);
        assert_ne!(
            b & pseudo::HOVER_WITHIN,
            0,
            "control: the pointer over the menu the document declared sets HOVER_WITHIN on it ({b:#b})"
        );
        assert_eq!(
            b & pseudo::HOVER,
            0,
            "control: the document is not the hit leaf ({b:#b})"
        );
        assert!(
            reporter.target().is_none(),
            "the pointer is over the document's context menu, so no document region is under it: \
             the reporter must read the node's own HOVER, not HOVER_WITHIN (got {:?})",
            reporter.target()
        );
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-menu-hover")
            .expect("actual context-menu hover frame");
    });
}
