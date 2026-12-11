//! Shaped single-line string elision for chrome and other string consumers.
use crate::{TextLayoutEngine, TextStyle};
use openapp_paint::Paragraph;

impl TextLayoutEngine {
    /// Return the longest grapheme prefix that fits `width` with a shaped `…`.
    /// The whole string is returned when it fits. Every candidate, including
    /// the ellipsis, is shaped together, preserving kerning and ligatures.
    /// Non-positive/NaN widths and widths smaller than the ellipsis yield empty.
    /// Hard line breaks follow the single-line paragraph constructor's policy.
    pub fn elide_to_width(
        &self,
        text: &str,
        style: &TextStyle,
        width: f32,
        fallback: crate::LayoutDirection,
    ) -> String {
        if width.is_nan() || width <= 0.0 {
            return String::new();
        }
        let single_line = text.replace(crate::is_hard_break, " ");
        let fits = |text: &str| {
            let mut resolved = style.clone();
            resolved.direction =
                crate::bidi::resolved(style.direction, text, fallback.into()).into();
            // Reuse the engine's shaping-only width oracle. Its max-content
            // contract trims trailing spaces, so retain the full advance for
            // that exceptional case; candidates ending in … need no geometry.
            let advance = if text.ends_with(char::is_whitespace) {
                self.layout(text, &resolved, f32::INFINITY, fallback)
                    .intrinsic_size()
                    .width
            } else {
                self.measure_intrinsic_max_width(text, &resolved)
            };
            advance <= width
        };
        if fits(&single_line) {
            return single_line;
        }
        // Walk backwards from the full source: glyph widths need not be
        // monotone (joining scripts/ligatures), so an average-width estimate
        // or binary search cannot establish the longest fitting prefix.
        let mut end = single_line.len();
        loop {
            end = crate::prev_boundary(&single_line, end);
            let mut candidate = single_line[..end].to_string();
            candidate.push('…');
            if fits(&candidate) {
                return candidate;
            }
            if end == 0 {
                return String::new();
            }
        }
    }
}
