//! Persistent explicit owner for direct FindBar tests. No fake mounted Frame.
#![allow(dead_code)]
use openapp_geo::{
    space::{Committed, Rect, Window},
    LayoutDirection, WidgetId,
};
use openapp_paint::Painter;
use openapp_signals::SignalRuntime;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{FindBarOverlay, FindBarRegion, GeometryCtx, WidgetArena};
use openapp_widgets_testkit::FixtureGeometry;
use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
    rc::Rc,
};

pub struct FindBarFixture {
    bar: openapp_widgets::FindBar,
    geometry: RefCell<FixtureGeometry>,
    search_geometry: RefCell<FixtureGeometry>,
    replace_geometry: RefCell<FixtureGeometry>,
    arena: Rc<RefCell<WidgetArena>>,
    id: WidgetId,
    viewport: Rect<Committed>,
    theme: RefCell<Rc<Theme>>,
}
impl FindBarFixture {
    pub fn new(mut bar: openapp_widgets::FindBar, viewport: Rect<Committed>) -> Self {
        openapp_text::install_default_text_model_registry_factory();
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        let id = openapp_widget::build_arena::with_build_arena_scope(&arena, || {
            let mut arena = arena.borrow_mut();
            let (id, _) = arena.insert_dyn(Box::new(openapp_widgets::spacer_of(0.0)));
            // Register actual embedded editors once, so their prepared ink uses
            // persistent canonical handles and the real text-model registry.
            bar.overlay_register_children(&mut arena);
            id
        });
        let fixture = Self {
            bar,
            geometry: RefCell::new(FixtureGeometry::default()),
            search_geometry: RefCell::new(FixtureGeometry::default()),
            replace_geometry: RefCell::new(FixtureGeometry::default()),
            arena,
            id,
            viewport,
            theme: RefCell::new(Rc::new(Theme::light())),
        };
        fixture.prepare(&Theme::light(), LayoutDirection::Ltr);
        fixture
    }
    fn prepare(&self, theme: &Theme, direction: LayoutDirection) {
        let theme = Rc::new(theme.clone());
        let style = ComputedStyle::from_theme(&theme);
        self.geometry.borrow_mut().publish_with_theme(
            &self.bar,
            self.viewport,
            style.clone(),
            theme.clone(),
            direction,
            openapp_widgets_testkit::produced_pseudo_state(&self.bar),
        );
        SignalRuntime::settle_derived();
        let arena = self.arena.borrow();
        // This isolated fixture explicitly owns the entire native canvas. No
        // mounted mapping is claimed; the numerical identity is its setup.
        let native = Rect::<Window>::new(
            self.viewport.origin.x,
            self.viewport.origin.y,
            self.viewport.size.width,
            self.viewport.size.height,
        );
        let ctx =
            GeometryCtx::new_detached(&style, &theme, &arena, self.id, native, 1.0, direction);
        ctx.prepare_detached(&self.bar, self.viewport);
        for (id, rect, geometry) in [
            (
                self.bar.overlay_search_field_id(),
                self.bar
                    .overlay_search_field_layout_rect(direction, self.viewport),
                &self.search_geometry,
            ),
            (
                self.bar.overlay_replace_field_id(),
                self.bar
                    .overlay_replace_field_layout_rect(direction, self.viewport),
                &self.replace_geometry,
            ),
        ] {
            if let (Some(id), Some(rect)) = (id, rect) {
                let child = arena.get(id).expect("registered embedded field");
                geometry.borrow_mut().publish_with_theme(
                    child,
                    rect,
                    style.clone(),
                    theme.clone(),
                    direction,
                    openapp_widgets_testkit::produced_pseudo_state(child),
                );
                SignalRuntime::settle_derived();
                ctx.prepare_detached(child, rect);
            }
        }
        SignalRuntime::settle_derived();
        *self.theme.borrow_mut() = theme;
    }
    pub fn region_rect_for_test(
        &self,
        direction: LayoutDirection,
        viewport: Rect<Committed>,
        region: FindBarRegion,
        replace: bool,
    ) -> Option<Rect<Committed>> {
        assert_eq!(
            viewport, self.viewport,
            "query and paint use one explicit allocation"
        );
        let theme = self.theme.borrow().clone();
        self.prepare(&theme, direction);
        FindBarOverlay::region_rect_for_test(&self.bar, direction, viewport, region, replace)
    }
    pub fn paint(&self, painter: &mut dyn Painter, theme: &Theme) {
        self.paint_in_direction(painter, theme, LayoutDirection::Ltr);
    }
    // Prepare and paint the same persistent owner in the requested direction;
    // `paint()` keeps the LTR default for its callers.
    pub fn paint_in_direction(
        &self,
        painter: &mut dyn Painter,
        theme: &Theme,
        direction: LayoutDirection,
    ) {
        self.prepare(theme, direction);
        let arena = self.arena.borrow();
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(painter, theme, 1.0, self.id, &arena);
        ctx.direction = direction;
        self.geometry.borrow().paint(&mut ctx, &self.bar);
    }
}
impl Deref for FindBarFixture {
    type Target = openapp_widgets::FindBar;
    fn deref(&self) -> &Self::Target {
        &self.bar
    }
}
impl DerefMut for FindBarFixture {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.bar
    }
}
