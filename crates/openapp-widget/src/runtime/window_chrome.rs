//! Per-window menu chrome uses the same owned arena/root/layout path as overlays.
use super::*;

/// Builds a window's drawn menu-bar widget from the menu model it renders:
/// the app's installed [`MenuDef`](openapp_platform_services::MenuDef) — the
/// same model a native bar renders — and the receiving window. An owned,
/// cloneable closure handle (the `Rc<dyn Fn>` shape of
/// `WidgetApp::with_per_window_body`), so a custom bar can capture app state —
/// a `Signal`, an `Rc` — and one factory serves every window of the app,
/// called once per window (again when that window's bar is rebuilt). Installed
/// per Runtime; the upper widgets layer supplies the framework's drawn bar.
#[derive(Clone)]
pub struct MenuBarFactory(std::rc::Rc<BuildMenuBar>);

/// The closure a [`MenuBarFactory`] owns (private: apps build one with
/// [`MenuBarFactory::new`]).
type BuildMenuBar = dyn Fn(
    &openapp_platform_services::MenuDef,
    openapp_platform::WindowId,
) -> Box<dyn crate::Widget>;

impl MenuBarFactory {
    /// Wrap the builder. It is `'static`: a bar that shares state with the app
    /// clones a `Signal` / an `Rc` of it into the closure.
    pub fn new(
        build: impl Fn(
                &openapp_platform_services::MenuDef,
                openapp_platform::WindowId,
            ) -> Box<dyn crate::Widget>
            + 'static,
    ) -> Self {
        Self(std::rc::Rc::new(build))
    }

    /// Build the bar `window` mounts from `definition`.
    pub fn call(
        &self,
        definition: &openapp_platform_services::MenuDef,
        window: openapp_platform::WindowId,
    ) -> Box<dyn crate::Widget> {
        (self.0)(definition, window)
    }
}

impl std::fmt::Debug for MenuBarFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MenuBarFactory(..)")
    }
}

/// How the app's menu bar — the model installed with `with_menu_bar` — is
/// presented: the ONE presentation door (`WidgetApp::menu_bar_presentation`).
/// The framework sets the process-global menu policy and every window's
/// drawn-bar slot together from it. Choosing nothing is [`Self::Drawn`].
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum MenuBarPresentation {
    /// The platform's own menu bar: `NSApp.mainMenu` on macOS, a per-window
    /// HMENU on Windows, a dbusmenu export on Linux. Where no native bar is
    /// available (before a Windows HWND binds, Linux without an AppMenu
    /// registrar, a headless host) the drawn bar stands in, so the app keeps
    /// its menus.
    Native,
    /// The framework's drawn strip at the top of every window (the default).
    Drawn,
    /// The app's own drawn bar, built per window by the factory from the same
    /// model a native bar renders (`MenuBarFactory::new(|def, window| ..)`; the
    /// closure may capture app state).
    Custom(MenuBarFactory),
}

impl Runtime {
    /// Replace this window's menu-bar factory. Existing chrome is retired before
    /// the replacement is built at the next layout. Other windows are unchanged.
    pub fn set_menu_bar_factory(&mut self, factory: MenuBarFactory) {
        self.dismiss_window_chrome();
        self.menu_bar_factory = Some(factory);
        self.mark_root_paint_dirty_window_scoped();
    }

    pub(super) fn sync_window_chrome(&mut self) {
        let definition =
            openapp_platform_services::menu::registry::get_drawn_menu_bar(self.window_id);
        let shape = definition.as_ref().map(|def| def.items.len());
        let Some((factory, definition)) = self.menu_bar_factory.clone().zip(definition) else {
            self.dismiss_window_chrome();
            return;
        };
        if self.menu_bar_shape == shape
            && self
                .menu_bar_root
                .is_some_and(|id| self.node_origin_is_live(&self.arena.borrow(), id))
        {
            return;
        }
        self.dismiss_window_chrome();
        let scope = SignalScope::new();
        let id = scope.run(|| {
            let widget = factory.call(&definition, self.window_id);
            self.insert_dyn_scoped(widget).0
        });
        self.menu_bar_root = Some(id);
        self.menu_bar_shape = shape;
        self.menu_bar_signal_scope = Some(scope);
        self.root_owner_changed();
        self.mark_root_paint_dirty_window_scoped();
    }

    pub(super) fn dismiss_window_chrome(&mut self) {
        self.menu_bar_shape = None;
        let Some(id) = self.menu_bar_root.take() else {
            return;
        };
        self.root_owner_changed();
        self.remove_widget_now(id);
        // This ending also runs during layout, after the frame's usual anchor
        // reconcile. Use that same ending funnel now so chrome cannot leave an
        // orphan popup on an otherwise idle window.
        self.reconcile_anchor_unmounted_popups();
        self.menu_bar_signal_scope.take();
        self.mark_root_paint_dirty_window_scoped();
    }

    pub(super) fn prepare_window_chrome_geometry(&mut self) -> Option<WidgetId> {
        let id = self.menu_bar_root?;
        let viewport = self.receiving_window_viewport()?;
        let arena = self.arena.borrow();
        if !self.node_origin_is_live(&arena, id) {
            return None;
        }
        let _tracking = SignalRuntime::push_widget_tracking(id, FieldTag::LayoutAffecting);
        let theme = self
            .overlay_cascade_root(&arena, crate::OverlayOrigin::Window)
            .0;
        let strip = Rect::new(
            viewport.origin.x,
            viewport.origin.y,
            viewport.size.width,
            menu_bar_strip_height(&theme),
        );
        let (_, rects, _) = self.solve_root(RootSolve {
            id,
            stamp: RootStamp::Pinned { rect: strip },
            arena: &arena,
            theme: &theme,
            direction: self.direction.peek(),
            scale_factor: self.scale_factor(),
            memo_pass: self.layout_frame_counter.get(),
            restamp_pass: self.last_populated_layout_frame,
            restamp: &self.frame_restamp,
            detached: &HashSet::new(),
        });
        for (child, rect) in rects {
            self.bounds.insert(child, rect);
        }
        self.commit_root_scroll_extents(id);
        Some(id)
    }
    /// A typed owned-root redirect through the ordinary widget dispatcher.
    /// Pointer activation remains on the normal overlay hit path. A press is
    /// observed only to end keyboard menu mode before its actual recipient runs.
    ///
    /// The drawn bar's access keys stay on while an interceptor is registered
    /// for something else; they are off only while an interceptor would take
    /// this very event, a focus trap (a modal) is active, or a popup is open.
    pub(super) fn dispatch_window_chrome_input(&mut self, event: &UiEvent) -> EventResult {
        if self
            .interception
            .entries_top_first()
            .any(|entry| entry.matches(event))
            || self.focus.has_trapping_scope()
            || self.popup_stack_depth() != 0
            || !matches!(
                event,
                UiEvent::KeyDown { .. }
                    | UiEvent::KeyUp { .. }
                    | UiEvent::TextInput { .. }
                    | UiEvent::FocusLost
                    | UiEvent::MouseDown { .. }
            )
        {
            return EventResult::Ignored;
        }
        let Some(id) = self.menu_bar_root else {
            return EventResult::Ignored;
        };
        let path = [id];
        let previous = self.focus.focused().map(|handle| handle.id());
        let closed_signal_popups = self.signal_popups.closed_for_dispatch();
        let mut effects = crate::DispatchEffects::default();
        let (mut result, consumer) = {
            let mut ctx = EventCtx::new(&self.scope, &mut self.interception, &mut effects);
            ctx.direction = self.direction.peek();
            ctx.window = Some(self.window_id);
            dispatch::dispatch_with_consumer(
                &self.arena.borrow(),
                &self.bounds,
                &path,
                event,
                &mut ctx,
            )
        };
        self.complete_dispatch(
            effects,
            DispatchCompletion::Input {
                event,
                path: &path,
                previous,
                closed_signal_popups,
                tab_fallback: false,
                result: &mut result,
            },
        );
        #[cfg(any(test, feature = "__test-support", feature = "devtools-bridge"))]
        if result == EventResult::Handled {
            self.last_dispatch_consumer.set(consumer);
        }
        #[cfg(not(any(test, feature = "__test-support", feature = "devtools-bridge")))]
        let _ = consumer;
        result
    }
}
