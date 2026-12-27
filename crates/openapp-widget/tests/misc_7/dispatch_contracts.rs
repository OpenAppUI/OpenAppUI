//! **Dispatch-side contracts of the runtime.**
//!
//! 1. A content-damage rect is local to the widget that raised it: a widget
//!    that is not focused damages its OWN region, never the focused widget's.
//! 2. An interceptor registered for an unrelated chord does not switch off
//!    the drawn menu bar's access keys (F10); an active focus trap (a modal)
//!    does.
//! 3. A declared accessible name is honoured by every widget without an
//!    `accessibility()` override; an override that answers `None` on purpose
//!    (a closed overlay) publishes nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::space::{Committed, Local, Rect as SpaceRect};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{EventResult, Key, ModifierMatch, Modifiers, Point, UiEvent, WindowId};
use openapp_test_worker::on_main;
use openapp_widget::{
    AlignItems, AxDecl, EventCtx, EventFilter, FlexDirection, MenuBarFactory, PaintCtx, Renderable,
    Runtime, TaffyStyleContribution, Widget, WidgetApp, WidgetArena, WidgetHandle,
};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn fresh_window() -> WindowId {
    static NEXT: AtomicU64 = AtomicU64::new(0xD15_0000);
    WindowId::from_raw(NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).unwrap())
}

fn tick(rt: &mut Runtime) {
    rt.tick(&[], VIEWPORT, &mut MockPainter::new());
}

// ── fixtures ───────────────────────────────────────────────────────────────

/// A sized leaf; optionally focusable; optionally raises `damage` on a pointer
/// move; optionally declares an accessible name while publishing no node.
#[derive(Default)]
struct Leaf {
    focusable: bool,
    damage: Option<SpaceRect<Local>>,
    name: Option<&'static str>,
    own_node: Option<&'static str>,
}
impl Renderable for Leaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if let (Some(rect), UiEvent::MouseMove { .. }) = (self.damage, event) {
            ctx.damage_rect(rect);
        }
        EventResult::Ignored
    }
    fn ax_decl(&self) -> AxDecl {
        match self.name {
            Some(name) => AxDecl::default().with_name(name),
            None => AxDecl::default(),
        }
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // An OVERRIDE: publishes `own_node`, else nothing on purpose (a
        // closed overlay), whatever it declared.
        self.own_node.map(|name| {
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(name.to_string())
        })
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// A sized leaf with NO `accessibility()` override (a spinner, a custom
/// glyph): its declared name is its node.
struct DeclOnly(&'static str);
impl Renderable for DeclOnly {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for DeclOnly {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn ax_decl(&self) -> AxDecl {
        AxDecl::default().with_name(self.0)
    }
    fn type_name(&self) -> &'static str {
        "DeclOnly"
    }
}

struct Column {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: Rc<RefCell<Vec<WidgetId>>>,
}
impl Renderable for Column {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Column {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        for child in drained {
            let (id, _) = arena.insert_dyn(child);
            self.ids.borrow_mut().push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn type_name(&self) -> &'static str {
        "Column"
    }
}

fn column(children: Vec<Box<dyn Widget>>, ids: &Rc<RefCell<Vec<WidgetId>>>) -> Column {
    Column {
        inline: RefCell::new(children),
        ids: Rc::clone(ids),
    }
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ── 1. content damage belongs to its raiser ────────────────────────────────

#[test]
fn a_content_damage_rect_is_local_to_the_widget_that_raised_it() {
    on_main(|| {
        let raised = SpaceRect::<Local>::new(2.0, 3.0, 5.0, 7.0);
        let ids = Rc::new(RefCell::new(Vec::new()));
        let body_ids = Rc::clone(&ids);
        let app = WidgetApp::new(move || {
            WidgetApp::root(column(
                vec![
                    Box::new(Leaf {
                        focusable: true,
                        ..Leaf::default()
                    }),
                    Box::new(Leaf {
                        damage: Some(raised),
                        ..Leaf::default()
                    }),
                ],
                &body_ids,
            ))
        });
        let mut h = openapp_widget::test_support::MountSpec::new(DEFAULT_SIZE).install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let (focused, raiser) = (ids.borrow()[0], ids.borrow()[1]);
        let focused_rect = h.widget_bounds(focused).expect("focused leaf laid out");
        let raiser_rect = h.widget_bounds(raiser).expect("raiser laid out");
        assert_ne!(
            focused_rect.origin, raiser_rect.origin,
            "fixture: distinct origins"
        );
        let _ = h.click_at(center(focused_rect));
        for _ in 0..2 {
            let _ = h.tick();
        }
        assert_eq!(
            h.focused_widget(),
            Some(focused),
            "fixture: the first leaf is focused"
        );

        let _ = h.mouse_move(center(raiser_rect));
        let damage = h.last_damage_rects();
        let at = |x: f32, y: f32| {
            Rect::new(
                x + raised.origin.x,
                y + raised.origin.y,
                raised.size.width,
                raised.size.height,
            )
        };
        let right = at(raiser_rect.origin.x, raiser_rect.origin.y);
        let covers = |d: &Rect| {
            d.origin.x <= right.origin.x
                && d.origin.y <= right.origin.y
                && d.origin.x + d.size.width >= right.origin.x + right.size.width
                && d.origin.y + d.size.height >= right.origin.y + right.size.height
        };
        let touches_focused = |d: &Rect| {
            d.origin.x < focused_rect.origin.x + focused_rect.size.width
                && focused_rect.origin.x < d.origin.x + d.size.width
                && d.origin.y < focused_rect.origin.y + focused_rect.size.height
                && focused_rect.origin.y < d.origin.y + d.size.height
        };
        assert!(
            !damage.iter().any(touches_focused),
            "a pointer move over the raiser damaged the FOCUSED widget's region \
             {focused_rect:?} (its rect was resolved against the focused widget): {damage:?}"
        );
        assert!(
            damage.iter().any(covers),
            "the raiser's own region {right:?} must be damaged: {damage:?}"
        );
    });
}

// ── 2. menu-bar access keys vs interceptors ────────────────────────────────

struct MenuProbe {
    f10: Rc<Cell<u32>>,
}
impl Renderable for MenuProbe {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for MenuProbe {
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if matches!(event, UiEvent::KeyDown { key: Key::F10, .. }) {
            self.f10.set(self.f10.get() + 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "MenuProbe"
    }
}

#[test]
fn an_unrelated_interceptor_keeps_the_menu_bar_access_keys() {
    on_main(|| {
        let window = fresh_window();
        let ids = Rc::new(RefCell::new(Vec::new()));
        let mut rt = Runtime::new(window);
        let (root, _) = rt.insert_dyn_scoped(Box::new(column(
            vec![Box::new(Leaf {
                focusable: true,
                ..Leaf::default()
            })],
            &ids,
        )));
        rt.set_root(root);
        openapp_platform_services::menu::registry::register_menu_bar(
            window,
            openapp_platform_services::MenuDef::new("App", Vec::new()),
        );
        let f10_seen = Rc::new(Cell::new(0));
        let seen = Rc::clone(&f10_seen);
        rt.set_menu_bar_factory(MenuBarFactory::new(move |_, _| {
            Box::new(MenuProbe {
                f10: Rc::clone(&seen),
            })
        }));
        tick(&mut rt);
        tick(&mut rt);

        let _ = rt.dispatch_event(&openapp_platform::input_recipe::KeyDown::new(Key::F10).build());
        assert_eq!(f10_seen.get(), 1, "fixture: F10 reaches the drawn menu bar");

        // A custom widget's interceptor for an unrelated chord.
        let _k = rt.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(root),
            EventFilter::key_chord(
                Key::Character("k".into()),
                Modifiers::NONE,
                ModifierMatch::Exact,
            ),
        );
        let _ = rt.dispatch_event(&openapp_platform::input_recipe::KeyDown::new(Key::F10).build());
        assert_eq!(
            f10_seen.get(),
            2,
            "an interceptor for Ctrl-free `k` silently switched off the menu bar's F10"
        );

        // A focus trap (a modal) does take the access keys away.
        let _scope = rt.focus_mut().push_scope(ids.borrow()[0]);
        let _ = rt.dispatch_event(&openapp_platform::input_recipe::KeyDown::new(Key::F10).build());
        assert_eq!(
            f10_seen.get(),
            2,
            "with a focus trap active the menu bar's access keys stay off"
        );
        openapp_platform_services::menu::registry::clear_menu_bar(window);
    });
}

// ── 3. a declared name is honoured by every widget ─────────────────────────

#[test]
fn a_declared_name_publishes_a_node_for_a_widget_without_an_override() {
    on_main(|| {
        let ids = Rc::new(RefCell::new(Vec::new()));
        let body_ids = Rc::clone(&ids);
        let app = WidgetApp::new(move || {
            WidgetApp::root(column(
                vec![
                    Box::new(Leaf {
                        own_node: Some("Control"),
                        ..Leaf::default()
                    }),
                    Box::new(DeclOnly("Loading")),
                    Box::new(Leaf {
                        name: Some("Withheld"),
                        ..Leaf::default()
                    }),
                ],
                &body_ids,
            ))
        });
        let mut h = openapp_widget::test_support::MountSpec::new(DEFAULT_SIZE).install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let hits = h.ax_walk();
        assert!(
            hits.iter()
                .any(|hit| hit.node.name.as_deref() == Some("Control")),
            "fixture: the accessibility tree is published"
        );
        assert!(
            hits.iter()
                .any(|hit| hit.node.name.as_deref() == Some("Loading")),
            "a widget whose own accessibility() is None ignored its declared name \"Loading\": \
             {:?}",
            hits.iter().map(|h| &h.node.name).collect::<Vec<_>>()
        );
        assert!(
            !hits
                .iter()
                .any(|hit| hit.node.name.as_deref() == Some("Withheld")),
            "a widget whose accessibility() override answers None on purpose published a \
             node from its declaration \"Withheld\": {:?}",
            hits.iter().map(|h| &h.node.name).collect::<Vec<_>>()
        );
    });
}
