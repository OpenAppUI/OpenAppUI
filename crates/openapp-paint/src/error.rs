//! Paint-pipeline error type. Hand-written `Display` + `Error` impls — no
//! `thiserror` dependency, per the public API discipline.

use std::error::Error;
use std::fmt;

/// Errors raised by `openapp-paint` operations.
///
/// Exhaustive (policy P5) — a new variant is a compile error in a
///     downstream `match`. The variants are `SurfaceCreation`,
///     `ImageDecode`, `InvalidFont` (text — produced by
///     [`crate::Font::from_bytes`]) and `ShaderCompilation` (GPU —
///     produced at the gradient shader-build boundary,
///     `crate::GradientCache::get_or_build`).
#[derive(Debug)]
pub enum PaintError {
    /// Surface allocation failed (out of memory, GPU device lost, etc.).
    /// `backend` names the failing backend (`"softbuffer"` / `"metal"` /
    /// `"vulkan"`), matching the cross-crate `{ backend, message }` convention
    /// and the sibling `PlatformError` variants.
    SurfaceCreation {
        /// The backend whose surface allocation failed (`"softbuffer"` /
        /// `"metal"` / `"vulkan"`).
        backend: &'static str,
        /// Human-readable failure detail.
        message: String,
    },
    /// A native presentation target became unavailable or out of date.
    /// GPU frame policy recreates it before retrying, then falls back after
    /// repeated failures. This includes a bounded acquire timeout.
    SurfaceLost {
        /// The failed presentation backend.
        backend: &'static str,
        /// Driver failure detail.
        message: String,
    },
    /// Image decode failed.
    ImageDecode(String),
    /// Font bytes failed to decode into a usable typeface (truncated
    /// file, malformed table directory, unsupported flavor — or a
    /// no-`skia` build with no font manager at all). Produced by
    /// [`crate::Font::from_bytes`]; `openapp_style::watched_font` is the
    /// hot-reload consumer of that route.
    InvalidFont(String),
    /// A shader failed to build/compile. Produced at the gradient
    /// shader-build boundary when Skia yields no shader for inputs
    /// reachable through the public `Paint` surface (empty stops, a
    /// strictly-negative radial radius) — the frame still paints the
    /// base-color fallback (fail loud, degrade gracefully), with this
    /// error carrying the paint diagnostic vocabulary (GPU
    /// backend).
    ShaderCompilation(String),
}

impl fmt::Display for PaintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PaintError::SurfaceCreation { backend, message } => {
                write!(f, "surface creation failed on {backend}: {message}")
            }
            PaintError::SurfaceLost { backend, message } => {
                write!(f, "surface lost on {backend}: {message}")
            }
            PaintError::ImageDecode(msg) => write!(f, "image decode failed: {msg}"),
            PaintError::InvalidFont(msg) => write!(f, "invalid font: {msg}"),
            PaintError::ShaderCompilation(msg) => {
                write!(f, "shader compilation failed: {msg}")
            }
        }
    }
}

impl Error for PaintError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_creation_display() {
        let err = PaintError::SurfaceCreation {
            backend: "metal",
            message: "out of memory".into(),
        };
        assert_eq!(
            err.to_string(),
            "surface creation failed on metal: out of memory"
        );
    }

    #[test]
    fn image_decode_display() {
        let err = PaintError::ImageDecode("bad magic bytes".into());
        assert_eq!(err.to_string(), "image decode failed: bad magic bytes");
    }

    #[test]
    fn invalid_font_display() {
        let err = PaintError::InvalidFont("truncated table directory".into());
        assert_eq!(err.to_string(), "invalid font: truncated table directory");
    }

    #[test]
    fn shader_compilation_display() {
        let err = PaintError::ShaderCompilation("degenerate gradient (empty stops)".into());
        assert_eq!(
            err.to_string(),
            "shader compilation failed: degenerate gradient (empty stops)"
        );
    }
}
