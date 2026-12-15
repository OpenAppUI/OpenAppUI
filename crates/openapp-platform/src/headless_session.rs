//! Multi-window session replay against one shared App and persistent raster
//! surfaces. This uses the production Skia frame lifecycle and App callbacks;
//! tests provide initial application state, window configuration and external IO.
use crate::{
    input_session::{InputSession, SessionEvent},
    input_trace::TraceEvent,
    App, UiEvent, WindowConfig, WindowId,
};
use openapp_geo::Size;
use openapp_paint::{Color, SkiaPainter, WindowPainterState};
use std::{collections::HashMap, time::Instant};
struct Window {
    size: Size,
    scale: f32,
    painter: Option<WindowPainterState>,
    prepared: Option<Color>,
}
impl Window {
    fn physical_size(&self) -> (u32, u32) {
        (
            (self.size.width * self.scale).round().max(1.0) as u32,
            (self.size.height * self.scale).round().max(1.0) as u32,
        )
    }
}
/// Replay multiple windows with a single application instance and clock.
/// Unlike independent single-window harnesses, global updates run only once.
pub struct SessionHarness<A: App> {
    app: A,
    windows: HashMap<WindowId, Window>,
    /// The session's clock through the thread's ONE clock owner:
    /// installed at the top of every door (sticky), handed back
    /// when the last harness on the thread drops.
    clock: crate::clock_scope::ClockOwner,
    saved_focus: Option<WindowId>,
    replayed: bool,
}
impl<A: App> SessionHarness<A> {
    /// Install this session's clock as the thread's (sticky) —
    /// the first statement of every door.
    fn enter_clock(&self) {
        self.clock.install();
    }

    /// Own the supplied initial app and install a synthetic clock for this scope.
    pub fn new(app: A) -> Self {
        let clock = crate::clock_scope::ClockOwner::new();
        let saved_focus = crate::window::focused_window();
        crate::window::set_focused_window_for_test_support(None);
        Self {
            app,
            windows: HashMap::new(),
            clock,
            saved_focus,
            replayed: false,
        }
    }
    /// Inspect the resulting shared application state.
    pub fn app(&self) -> &A {
        self.enter_clock();
        &self.app
    }
    /// Inspect the synthetic session clock.
    pub fn now(&self) -> Instant {
        self.enter_clock();
        self.clock.now()
    }
    /// Current physical surface size, or None for an absent/closed window.
    pub fn physical_size(&self, id: WindowId) -> Option<(u32, u32)> {
        self.enter_clock();
        self.windows.get(&id).map(Window::physical_size)
    }
    /// Read one physical pixel from a retained window surface.
    pub fn pixel_at(&mut self, id: WindowId, x: u32, y: u32) -> Option<[u8; 4]> {
        self.enter_clock();
        let window = self.windows.get_mut(&id)?;
        let (w, h) = window.physical_size();
        if x >= w || y >= h {
            return None;
        }
        let surface = window.painter.as_mut()?.surface_mut_for_test()?;
        let info = skia_safe::ImageInfo::new(
            (1, 1),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let mut pixel = [0; 4];
        surface
            .read_pixels(&info, &mut pixel, 4, (x as i32, y as i32))
            .then_some(pixel)
    }
    /// Replay once into a fresh harness. The factory supplies each window's
    /// original configuration; recorded size overrides its size field.
    /// Validates all routing and frame ordering before touching the app.
    pub fn replay(
        &mut self,
        session: &InputSession,
        mut config: impl FnMut(WindowId) -> WindowConfig,
    ) -> Result<usize, String> {
        self.enter_clock();
        session.validate()?;
        if self.replayed {
            return Err("session replay requires a fresh harness".into());
        }
        session
            .steps
            .iter()
            .try_fold(self.clock.now(), |now, step| {
                now.checked_add(step.delta).ok_or("session clock overflow")
            })?;
        self.replayed = true;
        for step in &session.steps {
            let next = self
                .clock
                .now()
                .checked_add(step.delta)
                .ok_or("session clock overflow")?;
            self.clock.set(next);
            match &step.event {
                SessionEvent::Open { id, size, scale } => {
                    let window = Window {
                        size: *size,
                        scale: *scale,
                        painter: Some(WindowPainterState::for_test_raster((
                            (size.width * scale).round().max(1.0) as u32,
                            (size.height * scale).round().max(1.0) as u32,
                        ))),
                        prepared: None,
                    };
                    self.windows.insert(*id, window);
                    let mut config = config(*id);
                    config.size = *size;
                    let handle = crate::window::empty_window_handle_for_test_support(*id);
                    self.app.window_created(*id, &config, &handle);
                    self.app.set_headless_scale_factor(*id, *scale).machinery();
                }
                SessionEvent::Geometry { id, size, scale } => {
                    let window = self.windows.get_mut(id).expect("validated geometry");
                    window.size = *size;
                    window.scale = *scale;
                    self.app.set_headless_scale_factor(*id, *scale).machinery();
                }
                SessionEvent::Update => {
                    self.app.about_to_wait();
                }
                SessionEvent::CloseRequested(id) => {
                    self.app.on_window_close(*id);
                }
                SessionEvent::Closed(id) => {
                    self.windows.remove(id);
                    crate::window::note_focus_event(*id, false);
                    crate::window::notify_window_close_observers_for_test_support(*id);
                }
                SessionEvent::Window { id, event } => {
                    match event {
                        TraceEvent::FocusGained => crate::window::note_focus_event(*id, true),
                        TraceEvent::FocusLost => crate::window::note_focus_event(*id, false),
                        _ => {}
                    }
                    let window = self.windows.get_mut(id).expect("validated window");
                    match event {
                        TraceEvent::PrepareFrame => {
                            window.prepared = Some(self.app.clear_color(*id))
                        }
                        TraceEvent::Frame => {
                            let clear = window.prepared.take().expect("validated preparation");
                            let mut painter = SkiaPainter::begin_test_frame_into(
                                window.painter.take().unwrap(),
                                window.physical_size(),
                                window.scale,
                                clear,
                            );
                            self.app.draw(*id, &mut painter, window.size);
                            window.painter = Some(painter.end_test_frame_into());
                        }
                        TraceEvent::Resize { size } => {
                            window.size = *size;
                            self.app.on_event(*id, &UiEvent::Resize { new_size: *size });
                        }
                        TraceEvent::Scale(scale) => {
                            window.scale = *scale;
                            self.app.set_headless_scale_factor(*id, *scale).machinery();
                        }
                        _ => {
                            if let Some(event) = event.to_ui_event() {
                                self.app.on_event(*id, &event);
                            }
                        }
                    }
                }
            }
        }
        Ok(session.steps.len())
    }
}
impl<A: App> Drop for SessionHarness<A> {
    fn drop(&mut self) {
        // The clock: `self.clock` hands the thread's clock back when the last
        // harness on the thread drops (w6-06a).
        crate::window::set_focused_window_for_test_support(self.saved_focus);
    }
}
