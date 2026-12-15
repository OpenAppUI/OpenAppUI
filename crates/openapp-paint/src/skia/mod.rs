//! Skia raster reference backend.
//!
//! This module wires the abstract [`crate::Painter`] trait to a concrete
//! Skia raster surface and presents the resulting pixels into a
//! [`softbuffer::Buffer<'_>`]. GPU windows on every platform draw through the
//! wgpu compositor with Skia Graphite (`crate::compositor`): Metal on macOS,
//! Vulkan on Windows and Linux (Direct3D 12 is not planned).
//!
//! ## Architecture
//!
//! - [`SkiaPainter`] — borrows a [`softbuffer::Buffer<'_>`] for the
//!   duration of one frame, retains a Skia raster `Surface` keyed on size,
//!   and implements every method of [`crate::Painter`].
//! - [`RasterSurface`] — caches the Skia `Surface` between frames so we
//!   don't reallocate on every redraw. Re-allocates on size mismatch.
//! - [`blit`] — the load-bearing BGRA8-premul → softbuffer-`u32`-`0xRRGGBB`
//!   swizzle (the present step).
//! - [`paint_convert`] — translates [`crate::Paint`] / [`crate::Color`] /
//!   [`crate::Stroke`] into `skia_safe::Paint`.
//!
//! ## Frame lifecycle
//!
//! ```ignore
//! // Inside the platform's per-frame redraw callback:
//! let mut buffer = surface.buffer_mut().unwrap();
//! let mut painter = SkiaPainter::begin_frame(&mut buffer, (w, h), scale_factor);
//! app.draw(&mut painter, size);                  // user code
//! painter.end_frame();                            // flush + swizzle + present
//! ```
//!
//! `end_frame` consumes the painter so callers can't accidentally paint
//! after present. The `softbuffer::Buffer<'_>` borrow ends when the
//! frame ends.

mod blit;
mod deferred_fill;
mod gradient_fill;
mod image_fill;
mod ink_watch;
mod layer_scratch;
pub(crate) mod paint_convert;
pub(crate) mod painter;
mod pattern_shader;
pub(crate) mod rounded_coverage;
mod shadow_flat;
mod shadow_template;
mod surface;
mod vector_page;

pub use painter::{SkiaPainter, WindowPainterState};
