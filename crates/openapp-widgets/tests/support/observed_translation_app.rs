//! Test-only actual-frame observer. WidgetApp draws once into the supplied
//! harness painter; two companion window stores follow that exact sequence.
use crate::canonical_outline_reference::{record_frame, ValidatedFrame};
use crate::style_support::roster::CanonicalOutlineRecipe;
use crate::translation_outline_capture::{
    self as outline, DeclarationInput, DeclaredViewport, StockCapture, StockDeclaration,
};
use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Painter, SkiaPainter, WindowPainterState};
use openapp_platform::app::{
    App, AxGesture, AxHit, AxTarget, FrameReport, HeadlessAnswer, HeadlessAxDemand, HitEntry,
    NextWake,
};
use openapp_platform::{EventResult, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::pseudo_state_paint::PseudoStateRead;
use std::cell::Cell;

/// The shared gesture algorithm can use an ordinary WidgetApp unchanged.
/// Only typed component cases supply a recorder-backed implementation.
pub(crate) trait TranslationApp: App {
    fn widget_app(&self) -> &WidgetApp;
    fn widget_app_mut(&mut self) -> &mut WidgetApp;
    fn outline_checkpoint(
        &mut self,
        _actual: &[u8],
        _size: (u32, u32),
    ) -> Result<Option<StockCapture>, String> {
        Ok(None)
    }
}
impl TranslationApp for WidgetApp {
    fn widget_app(&self) -> &WidgetApp {
        self
    }
    fn widget_app_mut(&mut self) -> &mut WidgetApp {
        self
    }
}

pub(crate) struct ObservedTranslationApp {
    inner: WidgetApp,
    recipe: CanonicalOutlineRecipe,
    logical_size: Size,
    box_size: Size,
    size: (u32, u32),
    viewports: Vec<DeclaredViewport>,
    evidence_placement: &'static str,
    // The exact return of the driver's one clear_color call, not a second
    // application/theme read and not a geometry cache.
    prepared_clear: Cell<Option<(WindowId, Color)>>,
    omitted: Option<WindowPainterState>,
    canonical: Option<WindowPainterState>,
    validated: Option<ValidatedFrame>,
    last_declaration: Option<StockDeclaration>,
    frames: u64,
}
impl ObservedTranslationApp {
    pub(crate) fn new(
        inner: WidgetApp,
        recipe: CanonicalOutlineRecipe,
        logical_size: Size,
        box_size: Size,
        viewports: Vec<DeclaredViewport>,
        evidence_placement: &'static str,
    ) -> Self {
        assert_eq!(logical_size.width.fract(), 0.0);
        assert_eq!(logical_size.height.fract(), 0.0);
        let size = (logical_size.width as u32, logical_size.height as u32);
        Self {
            inner,
            recipe,
            logical_size,
            box_size,
            size,
            viewports,
            evidence_placement,
            prepared_clear: Cell::new(None),
            omitted: Some(WindowPainterState::for_test_raster(size)),
            canonical: Some(WindowPainterState::for_test_raster(size)),
            validated: None,
            last_declaration: None,
            frames: 0,
        }
    }

    fn declaration(&self) -> Result<Option<StockDeclaration>, String> {
        let window = self.inner.primary_window();
        let runtime = self
            .inner
            .runtime(window)
            .ok_or("outline app has no receiving runtime")?;
        let ring = runtime.focus().focused().is_some_and(|owner| {
            PseudoStateRead::read_arena(&runtime.arena(), owner.id()).focus_ring()
        });
        let fixture_root = if ring {
            Some(fixture_root(runtime, self.box_size)?)
        } else {
            None
        };
        outline::declaration(
            runtime,
            DeclarationInput {
                recipe: self.recipe,
                fixture_root,
                viewports: &self.viewports,
                size: self.size,
                scale_factor: runtime.scale_factor(),
                evidence_placement: self.evidence_placement,
            },
        )
    }

    fn pixels(state: &mut WindowPainterState, size: (u32, u32)) -> Vec<u8> {
        let surface = state
            .surface_mut_for_test()
            .expect("companion presented surface exists after draw");
        let info = skia_safe::ImageInfo::new(
            (size.0 as i32, size.1 as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0; size.0 as usize * size.1 as usize * 4];
        assert!(surface.read_pixels(&info, &mut pixels, size.0 as usize * 4, (0, 0)));
        pixels
    }
}

fn fixture_root(runtime: &openapp_widget::Runtime, box_size: Size) -> Result<WidgetId, String> {
    let arena = runtime.arena();
    let bounds = runtime.bounds_for_test_support();
    let mut pending = vec![runtime.root().ok_or("translation runtime has no root")?];
    let mut candidates = Vec::new();
    while let Some(id) = pending.pop() {
        let widget = arena
            .get(id)
            .ok_or("translation fixture has a retired child")?;
        let mut children = Vec::new();
        widget.children(&mut children);
        if widget.type_name() == "Container" && bounds.get(id).is_some_and(|r| r.size == box_size) {
            if children.len() != 1 {
                return Err("declared box must have exactly one fixture child".into());
            }
            candidates.push(children[0]);
        }
        pending.extend(children);
    }
    if candidates.len() != 1 {
        return Err(format!(
            "declared translation host has {} candidates",
            candidates.len()
        ));
    }
    Ok(candidates[0])
}

impl TranslationApp for ObservedTranslationApp {
    fn widget_app(&self) -> &WidgetApp {
        &self.inner
    }
    fn widget_app_mut(&mut self) -> &mut WidgetApp {
        &mut self.inner
    }
    fn outline_checkpoint(
        &mut self,
        actual: &[u8],
        size: (u32, u32),
    ) -> Result<Option<StockCapture>, String> {
        if size != self.size {
            return Err("outline companion and native frame dimensions differ".into());
        }
        let current = self.declaration()?;
        if current != self.last_declaration {
            return Err("outline declaration changed after the last actual draw".into());
        }
        let canonical = Self::pixels(
            self.canonical
                .as_mut()
                .expect("canonical state restored after draw"),
            size,
        );
        if actual != canonical.as_slice() {
            return Err(
                "actual native frame differs from its persistent canonical companion".into(),
            );
        }
        let Some(declaration) = current else {
            return Ok(None);
        };
        let validated = self
            .validated
            .as_ref()
            .ok_or("visible outline has no validated actual-frame receipt")?;
        let omitted = Self::pixels(
            self.omitted
                .as_mut()
                .expect("omitted state restored after draw"),
            size,
        );
        let frame = validated.capture(actual.to_vec(), omitted, canonical)?;
        Ok(Some(declaration.into_capture(frame)))
    }
}

impl App for ObservedTranslationApp {
    #[cfg(any(
        all(feature = "wgpu-compositor", target_os = "macos"),
        all(feature = "wgpu-vulkan", windows)
    ))]
    fn compositor_presented_for_test(
        &mut self,
        window: WindowId,
        compositor: &mut openapp_paint::__private::compositor::GpuCompositor,
    ) {
        <WidgetApp as App>::compositor_presented_for_test(&mut self.inner, window, compositor);
    }
    fn prepare_quit_input(&mut self) -> bool {
        <WidgetApp as App>::prepare_quit_input(&mut self.inner)
    }
    fn quit_input_is_settled(&self) -> bool {
        <WidgetApp as App>::quit_input_is_settled(&self.inner)
    }
    fn quit_policy(&self) -> openapp_platform::QuitPolicy {
        <WidgetApp as App>::quit_policy(&self.inner)
    }
    fn quit_window_ids(&self) -> Vec<WindowId> {
        <WidgetApp as App>::quit_window_ids(&self.inner)
    }
    fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
        <WidgetApp as App>::take_final_teardown(&mut self.inner)
    }
    fn configure_window(&self, window: WindowId, config: &mut WindowConfig) {
        <WidgetApp as App>::configure_window(&self.inner, window, config);
    }
    fn clear_color(&self, window: WindowId) -> Color {
        let color = <WidgetApp as App>::clear_color(&self.inner, window);
        self.prepared_clear.set(Some((window, color)));
        color
    }

    fn draw(&mut self, window: WindowId, actual: &mut dyn Painter, size: Size) {
        assert_eq!(
            window,
            self.inner.primary_window(),
            "typed translation capture observes its actual primary window"
        );
        assert_eq!(
            size, self.logical_size,
            "translation fixture has a fixed native extent"
        );
        let scale = self
            .inner
            .runtime(window)
            .expect("receiving runtime")
            .scale_factor();
        assert_eq!(scale, 1.0, "translation fixture declares unit scale");
        let (clear_window, color) = self
            .prepared_clear
            .take()
            .expect("actual driver must prepare clear_color once before draw");
        assert_eq!(clear_window, window);
        let before = self
            .declaration()
            .unwrap_or_else(|error| panic!("before actual draw: {error}"));
        let mut omitted = SkiaPainter::begin_test_frame_into(
            self.omitted.take().expect("omitted state"),
            self.size,
            scale,
            color,
        );
        let mut canonical = SkiaPainter::begin_test_frame_into(
            self.canonical.take().expect("canonical state"),
            self.size,
            scale,
            color,
        );
        let frame_cleared = self.frames == 0;
        let receipt = record_frame(
            self.size,
            frame_cleared,
            before.as_ref().map(|declaration| declaration.spec.clone()),
            actual,
            &mut omitted,
            &mut canonical,
            |painter| <WidgetApp as App>::draw(&mut self.inner, window, painter, size),
        );
        // Restore both retained stores before any validation panic; no fresh
        // canvas is substituted on the following real frame.
        self.omitted = Some(omitted.end_test_frame_into());
        self.canonical = Some(canonical.end_test_frame_into());
        let after = self
            .declaration()
            .unwrap_or_else(|error| panic!("after actual draw: {error}"));
        assert_eq!(
            before, after,
            "the independent outline declaration changed inside App::draw"
        );
        let native_damage = <WidgetApp as App>::last_damage_rects(&self.inner, window)
            .expect("WidgetApp reports real frame damage");
        self.validated = receipt
            .validate(
                after.as_ref().map(|declaration| &declaration.spec),
                &native_damage,
                self.validated.as_ref(),
            )
            .unwrap_or_else(|error| panic!("actual-frame outline protocol: {error}"));
        self.last_declaration = after;
        self.frames = self.frames.checked_add(1).expect("frame counter overflow");
    }
    fn primary_window(&self) -> WindowId {
        <WidgetApp as App>::primary_window(&self.inner)
    }

    fn pointer_facts_changed(&mut self, _window: WindowId, _facts: openapp_platform::PointerFacts) {
        <WidgetApp as App>::pointer_facts_changed(&mut self.inner, _window, _facts)
    }

    fn pointer_released_without_position(
        &mut self,
        _window: WindowId,
        _button: openapp_platform::event::MouseButton,
        _modifiers: openapp_platform::event::Modifiers,
    ) {
        <WidgetApp as App>::pointer_released_without_position(
            &mut self.inner,
            _window,
            _button,
            _modifiers,
        )
    }

    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        <WidgetApp as App>::on_event(&mut self.inner, window, event)
    }

    fn about_to_wait(&mut self) -> NextWake {
        <WidgetApp as App>::about_to_wait(&mut self.inner)
    }

    fn advance_animations(&mut self, _delta: std::time::Duration) {
        <WidgetApp as App>::advance_animations(&mut self.inner, _delta)
    }

    fn advance_intervals(&mut self, _now: std::time::Instant) {
        <WidgetApp as App>::advance_intervals(&mut self.inner, _now)
    }

    fn widget_bounds(
        &self,
        _window: WindowId,
        _widget_id: openapp_geo::WidgetId,
    ) -> Option<Option<openapp_geo::Rect>> {
        <WidgetApp as App>::widget_bounds(&self.inner, _window, _widget_id)
    }

    fn focused_widget(&self, _window: WindowId) -> Option<openapp_geo::WidgetId> {
        <WidgetApp as App>::focused_widget(&self.inner, _window)
    }

    fn last_resolved_cursor(&self, _window: WindowId) -> openapp_geo::CursorIcon {
        <WidgetApp as App>::last_resolved_cursor(&self.inner, _window)
    }

    fn open_popup_count(&self, _window: WindowId) -> usize {
        <WidgetApp as App>::open_popup_count(&self.inner, _window)
    }

    fn mounted_popup_ids(&self, _window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        <WidgetApp as App>::mounted_popup_ids(&self.inner, _window)
    }

    fn ax_hits(&self, _window: WindowId) -> Option<Vec<AxHit>> {
        <WidgetApp as App>::ax_hits(&self.inner, _window)
    }

    fn ax_perform(&mut self, _window: WindowId, _target: AxTarget, _action: AxGesture) -> bool {
        <WidgetApp as App>::ax_perform(&mut self.inner, _window, _target, _action)
    }

    fn hit_chain(&self, _window: WindowId, _pos: openapp_geo::Point) -> Option<Vec<HitEntry>> {
        <WidgetApp as App>::hit_chain(&self.inner, _window, _pos)
    }

    fn tab_order(&self, _window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        <WidgetApp as App>::tab_order(&self.inner, _window)
    }

    fn focus_path(
        &self,
        _window: WindowId,
        _id: openapp_geo::WidgetId,
    ) -> Option<Vec<openapp_geo::WidgetId>> {
        <WidgetApp as App>::focus_path(&self.inner, _window, _id)
    }

    fn window_needs_redraw(&self, window: WindowId) -> bool {
        <WidgetApp as App>::window_needs_redraw(&self.inner, window)
    }

    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        <WidgetApp as App>::create_window(&mut self.inner, config)
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        <WidgetApp as App>::on_window_close(&mut self.inner, window)
    }

    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        <WidgetApp as App>::window_created(&mut self.inner, id, config, handle)
    }

    fn on_window_occluded(&mut self, window: WindowId, occluded: bool) {
        <WidgetApp as App>::on_window_occluded(&mut self.inner, window, occluded)
    }

    fn on_window_minimized(&mut self, window: WindowId, minimized: bool) {
        <WidgetApp as App>::on_window_minimized(&mut self.inner, window, minimized)
    }

    fn set_headless_scale_factor(&mut self, window: WindowId, scale: f32) -> HeadlessAnswer<()> {
        <WidgetApp as App>::set_headless_scale_factor(&mut self.inner, window, scale)
    }

    fn set_headless_ax_demand(
        &mut self,
        window: WindowId,
        demand: HeadlessAxDemand,
    ) -> HeadlessAnswer<()> {
        <WidgetApp as App>::set_headless_ax_demand(&mut self.inner, window, demand)
    }

    fn headless_ax_publish_count(&self, window: WindowId) -> usize {
        <WidgetApp as App>::headless_ax_publish_count(&self.inner, window)
    }

    fn last_damage_rects(&self, window: WindowId) -> Option<Vec<openapp_geo::Rect>> {
        <WidgetApp as App>::last_damage_rects(&self.inner, window)
    }

    fn focused_caret_visible(&self, window: WindowId) -> Option<bool> {
        <WidgetApp as App>::focused_caret_visible(&self.inner, window)
    }

    fn bounds_snapshot(
        &self,
        window: WindowId,
    ) -> Option<Vec<(openapp_geo::WidgetId, openapp_geo::Rect)>> {
        <WidgetApp as App>::bounds_snapshot(&self.inner, window)
    }

    fn widget_type_name(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<&'static str> {
        <WidgetApp as App>::widget_type_name(&self.inner, window, widget_id)
    }

    fn set_headless_frame_probe(&mut self, window: WindowId, enabled: bool) -> HeadlessAnswer<()> {
        <WidgetApp as App>::set_headless_frame_probe(&mut self.inner, window, enabled)
    }

    fn take_frame_report(&mut self, window: WindowId) -> Option<FrameReport> {
        <WidgetApp as App>::take_frame_report(&mut self.inner, window)
    }

    fn set_headless_system_theme(&mut self, theme: openapp_style::Theme) {
        <WidgetApp as App>::set_headless_system_theme(&mut self.inner, theme)
    }

    fn set_headless_accessibility_prefs(&mut self, prefs: openapp_style::AccessibilityPreferences) {
        <WidgetApp as App>::set_headless_accessibility_prefs(&mut self.inner, prefs)
    }

    fn set_headless_system_locales(&mut self, locales: Vec<openapp_geo::Locale>) {
        <WidgetApp as App>::set_headless_system_locales(&mut self.inner, locales)
    }

    fn set_headless_system_region(&mut self, region: Option<String>) {
        <WidgetApp as App>::set_headless_system_region(&mut self.inner, region)
    }

    fn set_headless_occluded(&mut self, window: WindowId, occluded: bool) {
        <WidgetApp as App>::set_headless_occluded(&mut self.inner, window, occluded)
    }

    fn set_headless_power_paused(&mut self, window: WindowId, paused: bool) {
        <WidgetApp as App>::set_headless_power_paused(&mut self.inner, window, paused)
    }

    fn reset_headless_env(&mut self) {
        <WidgetApp as App>::reset_headless_env(&mut self.inner)
    }

    fn drain_main_thread(&mut self, window: WindowId) -> HeadlessAnswer<()> {
        <WidgetApp as App>::drain_main_thread(&mut self.inner, window)
    }

    fn set_headless_async_hold(&mut self, held: bool) -> HeadlessAnswer<()> {
        <WidgetApp as App>::set_headless_async_hold(&mut self.inner, held)
    }

    fn main_thread_notifier(&self) -> Option<openapp_platform::MainThreadNotifier> {
        <WidgetApp as App>::main_thread_notifier(&self.inner)
    }

    fn layout_node_count(&self, window: WindowId) -> Option<usize> {
        <WidgetApp as App>::layout_node_count(&self.inner, window)
    }
}
