#![cfg(any(target_os = "macos", windows, target_os = "linux"))]
//! Workspace-private viewport production; the compositor owns output and submission.
use crate::{Color, Paint, Painter};
use openapp_geo::space::{Committed, Rect};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
/// Resources for a single owned output; no queue or presentation authority is exposed.
pub struct ViewportFrame<'a> {
    /// The shared device, for creating resources only.
    pub device: &'a wgpu::Device,
    /// Commands join the compositor's serialized submission.
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// Compositor-owned linear-premultiplied RGBA16Float output.
    pub target: &'a wgpu::TextureView,
    /// Physical output dimensions.
    pub size: (u32, u32),
    /// Monotonic device epoch.
    pub generation: u64,
    /// Time since this viewport's initialization.
    pub elapsed: std::time::Duration,
}
/// Per-device producer state. Drop runs on the render owner after retirement.
pub trait ViewportRenderer {
    /// Update size-dependent resources; the compositor allocates the output.
    fn resize(&mut self, _device: &wgpu::Device, _size: (u32, u32)) -> Result<(), String> {
        Ok(())
    }
    /// Encode into the borrowed output, never present or submit independently.
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String>;
    /// Discard references to a lost device before replacement.
    fn device_lost(&mut self) {}
}
/// CPU-side factory retained by the widget; each device/window gets independent state.
pub trait ViewportFactory {
    /// Initialize renderer state on the compositor's device.
    fn init(
        &self,
        device: &wgpu::Device,
        generation: u64,
    ) -> Result<Box<dyn ViewportRenderer>, String>;
}
struct Handle {
    id: u64,
    factory: Rc<dyn ViewportFactory>,
    revision: Cell<u64>,
    animate: Cell<bool>,
    paused: Cell<bool>,
    fallback: Color,
}
/// Stable, owner-thread-only private viewport identity. Cloning preserves identity.
#[derive(Clone)]
pub struct Viewport(Rc<Handle>);
impl Viewport {
    /// Construct a private producer with an opaque software/print/error fallback.
    pub fn new(factory: impl ViewportFactory + 'static, fallback: Color) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(Rc::new(Handle {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            factory: Rc::new(factory),
            revision: Cell::new(1),
            animate: Cell::new(false),
            paused: Cell::new(false),
            fallback: Color::rgba(fallback.r(), fallback.g(), fallback.b(), 255),
        }))
    }
    /// Request a new GPU frame without dirtying widget paint or text shaping.
    /// Call from a native event/timer on the owner thread; that event wakes the loop.
    pub fn request_frame(&self) {
        self.0.revision.set(self.0.revision.get().wrapping_add(1));
    }
    /// Enable bounded 60 Hz decorative frames; callers apply reduced-motion policy.
    pub fn set_animated(&self, enabled: bool) {
        if self.0.animate.replace(enabled) != enabled {
            self.request_frame();
        }
    }
    /// Suspend automatic animation without changing the widget's animation policy.
    /// Explicit frame requests still work while paused, including render-time requests.
    /// Repainting a widget cannot undo this pause; resume with `set_paused(false)`.
    pub fn set_paused(&self, paused: bool) {
        if self.0.paused.replace(paused) != paused {
            self.request_frame();
        }
    }
    /// Stable non-recycled producer identity.
    pub fn id(&self) -> u64 {
        self.0.id
    }
    pub(super) fn factory(&self) -> &dyn ViewportFactory {
        self.0.factory.as_ref()
    }
    pub(super) fn revision(&self) -> u64 {
        self.0.revision.get()
    }
    pub(super) fn animated(&self) -> bool {
        self.0.animate.get() && !self.0.paused.get()
    }
    pub(super) fn fallback(&self) -> Color {
        self.0.fallback
    }
}
/// Insert at the exact current paint position, or draw the declared fallback.
pub fn draw_viewport(painter: &mut dyn Painter, viewport: &Viewport, bounds: Rect<Committed>) {
    if !painter.record_viewport(viewport, bounds) {
        painter.fill_rect(bounds, &Paint::Solid(viewport.fallback()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Factory;
    impl ViewportFactory for Factory {
        fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            unreachable!("policy test does not initialize a GPU")
        }
    }
    #[test]
    fn explicit_pause_survives_repaint_policy_and_allows_requested_frames() {
        let viewport = Viewport::new(Factory, Color::rgb(0, 0, 0));
        viewport.set_animated(true);
        viewport.set_paused(true);
        viewport.set_animated(true); // GpuViewport re-applies this when UI repaints.
        assert!(!viewport.animated());
        let revision = viewport.revision();
        viewport.request_frame();
        assert_ne!(viewport.revision(), revision);
        assert!(!viewport.animated());
        viewport.set_paused(false);
        assert!(viewport.animated());
        viewport.set_animated(false); // Reduced motion must still disable animation.
        viewport.set_paused(true);
        viewport.set_paused(false);
        assert!(!viewport.animated());
    }
}
