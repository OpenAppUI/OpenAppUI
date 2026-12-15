//! One exact fingerprint of resolved text style and paragraph options.

use crate::{Direction, LayoutDirection, ParagraphOptions, TextStyle};

// An explicit engine's immutable collection identity. The key retains the token,
// so allocator reuse cannot alias an older cached resource. No native handle,
// extra cache, global revision clock or font manager enters the key.
#[derive(Clone, Debug)]
pub(crate) struct CollectionKey(std::sync::Arc<()>);
impl PartialEq for CollectionKey {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for CollectionKey {}
impl std::hash::Hash for CollectionKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&std::sync::Arc::as_ptr(&self.0), state);
    }
}
#[cfg(feature = "skia")]
impl CollectionKey {
    pub(crate) fn new() -> Self {
        Self(std::sync::Arc::new(()))
    }
}

/// Immutable shaping inputs shared by paragraph and measurement caches.
/// Text content and layout width remain the owning cache's inputs. The
/// font-install generation fences off resources shaped against older faces. Float bits retain sub-pixel distinctions instead
/// of merging styles that produce different advances.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShapingKey {
    font_size: u32,
    color: u32,
    glyph_paint: openapp_paint::GlyphPaint,
    family: String,
    weight: u16,
    style: u8,
    align: u8,
    direction: u8,
    decoration: u8,
    letter_spacing: u32,
    word_spacing: u32,
    content_scale: u32,
    max_lines: Option<usize>,
    ellipsis: bool,
    line_height: Option<u32>,
    tab_width: Option<u32>,
    first_line: u32,
    overflow_wrap: crate::OverflowWrap,
    fallback_rtl: bool,
    font_generation: u64,
    collection: Option<CollectionKey>,
}

impl ShapingKey {
    /// Fingerprint every input supplied to the plain or styled shaper.
    /// Exhaustive destructuring makes adding a style or option field require
    /// updating this owner before any consumer can compile.
    pub fn new(
        style: &TextStyle,
        options: &ParagraphOptions,
        fallback: crate::LayoutDirection,
    ) -> Self {
        let fallback = crate::Direction::from(fallback);
        let TextStyle {
            font_size,
            color,
            glyph_paint,
            font_family,
            weight,
            style,
            align,
            direction,
            decoration,
            letter_spacing,
            word_spacing,
            content_scale,
        } = style;
        let ParagraphOptions {
            max_lines,
            ellipsis,
            line_height,
            tab_width,
            first_line,
            overflow_wrap,
        } = options;
        Self {
            font_size: font_size.to_bits(),
            glyph_paint: *glyph_paint,
            color: ((color.r() as u32) << 24)
                | ((color.g() as u32) << 16)
                | ((color.b() as u32) << 8)
                | color.a() as u32,
            family: font_family.clone(),
            weight: weight.centiweight(),
            style: style.discriminant(),
            align: align.cache_discriminant(),
            direction: match direction {
                LayoutDirection::Auto => 0,
                LayoutDirection::Ltr => 1,
                LayoutDirection::Rtl => 2,
            },
            decoration: decoration.cache_discriminant(),
            letter_spacing: letter_spacing.to_bits(),
            word_spacing: word_spacing.to_bits(),
            content_scale: content_scale.to_bits(),
            max_lines: *max_lines,
            ellipsis: *ellipsis,
            line_height: crate::line_height_discriminant(*line_height),
            tab_width: crate::finite_positive_tab_width(*tab_width).map(f32::to_bits),
            first_line: crate::layout_types::normalized_first_line(*first_line).to_bits(),
            overflow_wrap: *overflow_wrap,
            fallback_rtl: fallback == Direction::Rtl,
            font_generation: crate::font_install_generation(),
            collection: None,
        }
    }

    // Stamp the faces actually retained by this engine, rather than whichever
    // install happens to be current when an old engine is used again.
    #[cfg(feature = "skia")]
    pub(crate) fn with_font_context(
        mut self,
        generation: u64,
        collection: Option<CollectionKey>,
    ) -> Self {
        self.font_generation = generation;
        self.collection = collection;
        self
    }

    /// Internal renderer projection: legacy primitive metadata plus the exact key.
    #[doc(hidden)]
    pub fn paint_cache_key(&self, text: &str, width: f32) -> openapp_paint::PaintCacheKey {
        let mut key = openapp_paint::PaintCacheKey::new(
            text.to_owned(),
            self.family.clone(),
            f32::from_bits(self.font_size),
            self.color,
            width,
        );
        if self.weight != 400 || self.style != 0 {
            key = key.with_typography(self.weight, self.style);
        }
        if self.align != 0 {
            key = key.with_align(self.align);
        }
        if self.max_lines.is_some() || self.ellipsis || self.line_height.is_some() {
            key = key.with_paragraph_options(
                self.max_lines.map(|n| n.min(u32::MAX as usize) as u32),
                self.ellipsis,
                self.line_height,
            );
        }
        if text.contains('\t') {
            if let Some(tab) = self.tab_width {
                if let Some(disc) = crate::tab_width_discriminant(Some(f32::from_bits(tab))) {
                    key = key.with_tab_width(disc);
                }
            }
        }
        let spacing = |bits| {
            let value = f32::from_bits(bits);
            (value.is_finite() && value != 0.0).then(|| (value * 100.0).round() as i32)
        };
        let direction = match self.direction {
            1 => Direction::Ltr,
            2 => Direction::Rtl,
            _ => crate::bidi::strong(text).unwrap_or(if self.fallback_rtl {
                Direction::Rtl
            } else {
                Direction::Ltr
            }),
        };
        key = key.with_text_shaping(
            (self.decoration != 0).then_some(self.decoration),
            spacing(self.letter_spacing),
            spacing(self.word_spacing),
            (direction == Direction::Rtl).then_some(1),
        );
        let mut exact = self.clone();
        exact.direction = if direction == Direction::Rtl { 2 } else { 1 };
        exact.fallback_rtl = false; // resolved direction carries the actual shaping decision
        if !text.contains('\t') {
            exact.tab_width = None;
        }
        key.with_shaping_inputs((exact, width.to_bits()))
    }
}
