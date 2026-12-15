//! **w5-140 row c — through `WidgetApp::draw`: a theme change in window A does
//! not mark window B's widget of the same id when B draws in that frame.**
//!
//! Two windows with the same body shape (a holder around a leaf that reads the
//! window's own signal in paint), so their ids collide. A's theme flips (A's
//! theme edge marks A's root under A's owner) and B's leaf signal is written;
//! B draws. B's frame damage must be the leaf's rect: the leaf is the only
//! thing of B's that changed. Measured on `c207395f4`: B applies the flat
//! queue, A's root mark lands on B's colliding holder (`widget_owned_by_other`
//! does not skip an id nobody subscribes), and B's damage is the whole holder.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{
    ChildSlot, PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, StyleProps,
    TaffyStyleContribution, ThemeIntent, Widget, WidgetApp, WidgetArena,
};

use openapp_test_worker::on_main;

/// A 40×40 leaf that reads its window's signal in paint.
struct Leaf {
    sig: Signal<i32>,
}

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.sig.get();
    }
}

impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// A window-filling holder placing its one child at the top-left, at 40×40.
struct Holder {
    child: ChildSlot,
}

impl Renderable for Holder {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Holder {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Holder"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        self.child.id()?;
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let id = self.child.id()?;
        Some(
            StructuralPlacement::new(vec![StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 40.0, 40.0),
            )])
            .with_own_size(own_solved_size),
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

fn body(sig: Signal<i32>) -> Holder {
    Holder {
        child: ChildSlot::deferred(Box::new(Leaf { sig }) as Box<dyn Widget>),
    }
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 320.0,
};

fn leaf_and_holder(app: &WidgetApp, window: WindowId) -> (WidgetId, WidgetId) {
    let rt = app.runtime(window).expect("runtime");
    let leaf = rt.find(openapp_platform::query::Query::type_name("Leaf"))[0];
    let holder = rt.find(openapp_platform::query::Query::type_name("Holder"))[0];
    (leaf, holder)
}

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=finding; mechanism=a two-window app through WidgetApp::draw, identical body shapes (ids collide): A's theme flips and B's leaf signal is written; B draws: B's frame damage is the leaf's rect only; RED before w5-140 — A's theme-edge mark on its root lands on B's colliding holder (the flat queue) and B's damage is the whole window — closed by the owner-keyed pending queue
#[test]
fn a_theme_change_in_one_window_does_not_damage_a_colliding_widget_of_another() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();
        let (theme_a, theme_b) = (Signal::new(Theme::dark()), Signal::new(Theme::dark()));
        let (s_a, s_b) = (Signal::new(0), Signal::new(0));
        let s_b_for_body = s_b.clone();
        let s_a_for_body = s_a.clone();
        let mut app = WidgetApp::new_once(move || WidgetApp::root(body(s_a_for_body)))
            .theme(theme_a.clone())
            .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
                Box::new(body(s_b_for_body.clone()))
            });
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("w5140-a"),
            &main_handle,
        );
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("w5140-b")).expect("open B");
        let window_b = handle_b.id();
        let mut app =
            app.window_theme_intent(window_b, ThemeIntent::Explicit(theme_b.clone().into()));
        for (id, config) in drain_deferred_queue_for_test_support() {
            let h = empty_window_handle_for_test_support(id);
            app.window_created(id, &config, &h);
        }
        let mut painter = openapp_paint::test_support::MockPainter::default();
        for _ in 0..3 {
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
            app.draw(window_b, &mut painter, VIEWPORT);
        }
        let (leaf_a, holder_a) = leaf_and_holder(&app, WindowId::MAIN);
        let (leaf_b, holder_b) = leaf_and_holder(&app, window_b);
        assert!(
            leaf_a != leaf_b && holder_a != holder_b,
            "precondition: live arenas mint process-unique ids, so the two windows' ids differ"
        );
        let leaf_rect = app
            .runtime(window_b)
            .unwrap()
            .bounds_for_test_support()
            .get(leaf_b)
            .expect("leaf bounds");
        let within_leaf = |rects: &[Rect]| {
            rects.iter().all(|r| {
                r.origin.x >= leaf_rect.origin.x - 8.0
                    && r.origin.y >= leaf_rect.origin.y - 8.0
                    && r.origin.x + r.size.width <= leaf_rect.origin.x + leaf_rect.size.width + 8.0
                    && r.origin.y + r.size.height
                        <= leaf_rect.origin.y + leaf_rect.size.height + 8.0
            })
        };
        // Precondition: B's leaf alone changing damages the leaf only.
        s_b.set(1);
        app.draw(window_b, &mut painter, VIEWPORT);
        let alone = app.runtime(window_b).unwrap().last_damage_rects_for_test();
        assert!(
            !alone.is_empty() && within_leaf(&alone),
            "precondition: B's leaf alone damages its rect, got {alone:?}"
        );
        // The flip in A, and B's own change, in one frame; B draws first.
        theme_a.set(Theme::light());
        s_b.set(2);
        app.draw(window_b, &mut painter, VIEWPORT);
        let damage = app.runtime(window_b).unwrap().last_damage_rects_for_test();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        assert!(
            within_leaf(&damage),
            "[w5-140] window A's theme change damaged window B beyond B's own change: B's frame damage {damage:?}, \
             B's leaf {leaf_rect:?} — A's root mark landed on B's colliding holder"
        );
    });
}
