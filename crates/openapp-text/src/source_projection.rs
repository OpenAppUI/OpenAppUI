#![forbid(unsafe_code)]
//! Original-source identities for native text, tab gaps and embedded objects.
//! The existing paragraph owns source text; this projection owns only mapping
//! metadata and the existing sparse UTF-16 map of the actual native stream.
use crate::layout_types::Utf16ByteMap;
use core::ops::Range;
use std::{boxed::Box, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceByte(pub(crate) usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeByte(pub(crate) usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeUnits(pub(crate) usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeSlot(pub(crate) usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AuthoredSlot(pub(crate) usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectionError {
    SourceMismatch,
    InvalidBoundary,
    NativeOutOfBounds,
    IncompleteSource,
    NonFinitePlacement,
    InvalidNativeWidth,
    NativeSlotCountMismatch,
    NativeSlotIdentityMismatch,
    NativeSlots(skia_safe::textlayout::ParagraphSlotError),
    NativeInk(skia_safe::textlayout::ParagraphInkError),
    NativeRowMissing,
    NativeEmissionMismatch,
    CachesAlreadyInitialized,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotRole {
    TabGap,
    Authored(AuthoredSlot),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpanKind {
    Text,
    DirectionBoundary,
    Placeholder { slot: NativeSlot, role: SlotRole },
}
#[derive(Debug)]
struct ProjectionSpan {
    source: Range<usize>,
    native: Range<usize>,
    kind: SpanKind,
}
/// Original source position corresponding to a native UTF index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourcePosition {
    Original(SourceByte),
}

pub(crate) struct SourceProjection {
    source_len: usize,
    window_start: usize,
    native_len: usize,
    native_units: usize,
    native_map: Utf16ByteMap,
    spans: Box<[ProjectionSpan]>,
    native_slot_count: usize,
    authored_slot_count: usize,
    has_direction_boundaries: bool,
}
impl SourceProjection {
    pub(crate) fn window_start(&self) -> usize {
        self.window_start
    }
    /// A native line separator keeps the whole original bidi/shaping paragraph
    /// while forcing the source-position continuation onto its own native row.
    /// It is construction metadata, never an authored or model text byte.
    pub(crate) fn remove_context_boundary(&mut self, at: usize) -> Result<(), ProjectionError> {
        let end = at.checked_add(3).ok_or(ProjectionError::InvalidBoundary)?;
        if end > self.source_len || self.window_start != 0 {
            return Err(ProjectionError::SourceMismatch);
        }
        let mut spans = Vec::with_capacity(self.spans.len() + 2);
        for span in std::mem::take(&mut self.spans).into_vec() {
            if span.source.end <= at {
                spans.push(span);
                continue;
            }
            if span.source.start >= end {
                spans.push(ProjectionSpan {
                    source: span.source.start - 3..span.source.end - 3,
                    ..span
                });
                continue;
            }
            if !matches!(span.kind, SpanKind::Text)
                || span.source.start > at
                || span.source.end < end
            {
                return Err(ProjectionError::SourceMismatch);
            }
            let native = span.native.start + at - span.source.start;
            if span.source.start < at {
                spans.push(ProjectionSpan {
                    source: span.source.start..at,
                    native: span.native.start..native,
                    kind: SpanKind::Text,
                });
            }
            spans.push(ProjectionSpan {
                source: at..at,
                native: native..native + 3,
                kind: SpanKind::DirectionBoundary,
            });
            if span.source.end > end {
                spans.push(ProjectionSpan {
                    source: at..span.source.end - 3,
                    native: native + 3..span.native.end,
                    kind: SpanKind::Text,
                });
            }
        }
        self.spans = spans.into_boxed_slice();
        self.source_len -= 3;
        self.window_start = at;
        self.has_direction_boundaries = true;
        Ok(())
    }

    pub(crate) fn has_direction_boundaries(&self) -> bool {
        self.has_direction_boundaries
    }

    /// Takes the immutable original text from the SAME paragraph owner.
    pub(crate) fn native_byte_for_source(
        &self,
        source: &str,
        byte: SourceByte,
    ) -> Result<NativeByte, ProjectionError> {
        if source.len() != self.source_len || !source.is_char_boundary(byte.0) {
            return Err(ProjectionError::InvalidBoundary);
        }
        if byte.0 == self.source_len {
            return Ok(NativeByte(self.native_len));
        }
        // Direction controls do not consume original source bytes.
        let index = self.spans.partition_point(|span| span.source.end <= byte.0);
        let span = self
            .spans
            .get(index)
            .ok_or(ProjectionError::InvalidBoundary)?;
        if byte.0 < span.source.start {
            return Err(ProjectionError::InvalidBoundary);
        }
        let native = match span.kind {
            SpanKind::Text => span.native.start + byte.0 - span.source.start,
            SpanKind::DirectionBoundary => return Err(ProjectionError::InvalidBoundary),
            SpanKind::Placeholder { .. } if byte.0 == span.source.start => span.native.start,
            SpanKind::Placeholder { .. } => return Err(ProjectionError::InvalidBoundary),
        };
        Ok(NativeByte(native))
    }
    pub(crate) fn units_for_source(
        &self,
        source: &str,
        byte: SourceByte,
    ) -> Result<NativeUnits, ProjectionError> {
        let byte = self.native_byte_for_source(source, byte)?;
        Ok(NativeUnits(self.native_map.units_for_byte(byte.0)))
    }
    pub(crate) fn native_range_for_source(
        &self,
        source: &str,
        range: Range<SourceByte>,
    ) -> Result<Range<NativeUnits>, ProjectionError> {
        if range.start.0 > range.end.0 {
            return Err(ProjectionError::InvalidBoundary);
        }
        Ok(
            self.units_for_source(source, range.start)?
                ..self.units_for_source(source, range.end)?,
        )
    }
    /// Native UTF-8 cluster indices enter through this distinct method.
    pub(crate) fn source_for_native_byte(
        &self,
        source: &str,
        byte: NativeByte,
    ) -> Result<SourcePosition, ProjectionError> {
        if byte.0 > self.native_len {
            return Err(ProjectionError::NativeOutOfBounds);
        }
        if source.len() != self.source_len {
            return Err(ProjectionError::SourceMismatch);
        }
        if byte.0 == self.native_len {
            return Ok(SourcePosition::Original(SourceByte(self.source_len)));
        }
        let unit = self.native_map.units_for_byte(byte.0);
        if self.native_map.byte_for_units(unit) != byte.0 {
            return Err(ProjectionError::InvalidBoundary);
        }
        let index = self.spans.partition_point(|span| span.native.end <= byte.0);
        let span = self
            .spans
            .get(index)
            .ok_or(ProjectionError::NativeOutOfBounds)?;
        let result = match span.kind {
            SpanKind::Placeholder { .. } => span.source.start,
            SpanKind::Text => span.source.start + byte.0 - span.native.start,
            SpanKind::DirectionBoundary => span.source.start,
        };
        if !source.is_char_boundary(result) {
            return Err(ProjectionError::InvalidBoundary);
        }
        Ok(SourcePosition::Original(SourceByte(result)))
    }
    /// Retains the existing sparse map's FLOOR convention inside a surrogate.
    /// A native out-of-range position is rejected rather than silently clamped.
    pub(crate) fn source_for_native_units(
        &self,
        source: &str,
        units: NativeUnits,
    ) -> Result<SourcePosition, ProjectionError> {
        if units.0 > self.native_units {
            return Err(ProjectionError::NativeOutOfBounds);
        }
        self.source_for_native_byte(source, NativeByte(self.native_map.byte_for_units(units.0)))
    }

    /// The only native slot roles are authored objects and tab gaps. This
    /// constant-time predicate uses their construction counts, never geometry.
    pub(crate) fn has_tab_gaps(&self) -> bool {
        self.native_slot_count > self.authored_slot_count
    }

    /// Number of authored objects, excluding tab gaps and text.
    pub(crate) fn authored_slot_count(&self) -> usize {
        self.authored_slot_count
    }
    pub(crate) fn native_units_len(&self) -> usize {
        self.native_units
    }

    /// Stable native ordinal, original source byte and role for every ACTUAL
    /// emitted placeholder. Consumers never infer roles from raw rectangles.
    pub(crate) fn slots(
        &self,
    ) -> impl Iterator<Item = (NativeSlot, SourceByte, NativeByte, SlotRole)> + '_ {
        self.spans.iter().filter_map(|span| match span.kind {
            SpanKind::Placeholder { slot, role } => Some((
                slot,
                SourceByte(span.source.start),
                NativeByte(span.native.start),
                role,
            )),
            SpanKind::Text | SpanKind::DirectionBoundary => None,
        })
    }

    pub(crate) fn validate_slot_counts(&self, native: usize, authored: usize) -> bool {
        self.native_slot_count == native && self.authored_slot_count == authored
    }
}

/// Construction-only metadata builder. Existing native builders record each
/// ACTUAL emission in its existing text/placeholder branch. No callbacks,
/// shaping, model mutation, query cache, or retained second source string.
pub(crate) struct ProjectionBuilder<'a> {
    source: &'a str,
    source_cursor: usize,
    native_text: String,
    spans: Vec<ProjectionSpan>,
    native_slots: usize,
    authored_slots: usize,
    has_direction_boundaries: bool,
}
impl<'a> ProjectionBuilder<'a> {
    pub(crate) fn new(source: &'a str) -> Result<Self, ProjectionError> {
        let result = Self {
            source,
            source_cursor: 0,
            native_text: String::new(),
            spans: Vec::new(),
            native_slots: 0,
            authored_slots: 0,
            has_direction_boundaries: false,
        };
        Ok(result)
    }
    /// Original text bytes and actual emitted bytes are parallel. The only
    /// length-preserving substitutions are a legacy U+0009 -> ASCII space
    /// and the emission owner's isolated CR -> LF hard break. CRLF is retained;
    /// engaged tab gaps MUST instead enter through push_tab.
    pub(crate) fn push_text(&mut self, actual_native: &str) -> Result<(), ProjectionError> {
        let end = self
            .source_cursor
            .checked_add(actual_native.len())
            .ok_or(ProjectionError::SourceMismatch)?;
        let original = self
            .source
            .get(self.source_cursor..end)
            .ok_or(ProjectionError::InvalidBoundary)?;
        if original != actual_native && original.replace('\t', " ") != actual_native {
            let emitted = crate::native_emission::native_line_breaks(
                original,
                self.source.as_bytes().get(end).copied(),
            );
            if emitted.as_ref() != actual_native && emitted.replace('\t', " ") != actual_native {
                return Err(ProjectionError::SourceMismatch);
            }
        }
        if actual_native.is_empty() {
            return Ok(());
        }
        let native_start = self.native_text.len();
        self.native_text.push_str(actual_native);
        self.spans.push(ProjectionSpan {
            source: self.source_cursor..end,
            native: native_start..self.native_text.len(),
            kind: SpanKind::Text,
        });
        self.source_cursor = end;
        Ok(())
    }
    pub(crate) fn push_direction_boundary(&mut self) {
        let start = self.native_text.len();
        self.native_text.push('\u{200f}');
        self.spans.push(ProjectionSpan {
            source: self.source_cursor..self.source_cursor,
            native: start..self.native_text.len(),
            kind: SpanKind::DirectionBoundary,
        });
        self.has_direction_boundaries = true;
    }

    pub(crate) fn push_tab(&mut self) -> Result<(), ProjectionError> {
        if !self.source[self.source_cursor..].starts_with('\t') {
            return Err(ProjectionError::SourceMismatch);
        }
        self.placeholder(1, SlotRole::TabGap);
        Ok(())
    }

    pub(crate) fn push_authored_object(&mut self) -> Result<(), ProjectionError> {
        if !self.source[self.source_cursor..].starts_with('\u{fffc}') {
            return Err(ProjectionError::SourceMismatch);
        }
        let ordinal = AuthoredSlot(self.authored_slots);
        self.authored_slots += 1;
        self.placeholder(3, SlotRole::Authored(ordinal));
        Ok(())
    }
    fn placeholder(&mut self, source_len: usize, role: SlotRole) {
        let native_start = self.native_text.len();
        self.native_text.push('\u{fffc}');
        self.spans.push(ProjectionSpan {
            source: self.source_cursor..self.source_cursor + source_len,
            native: native_start..self.native_text.len(),
            kind: SpanKind::Placeholder {
                slot: NativeSlot(self.native_slots),
                role,
            },
        });
        self.native_slots += 1;
        self.source_cursor += source_len;
    }
    /// Compare against the SAME ParagraphBuilder's actual complete UTF8 text
    /// before Build. A self-inverse expected map is not emission evidence.
    pub(crate) fn finish_against(
        self,
        actual_native: &str,
    ) -> Result<SourceProjection, ProjectionError> {
        if self.native_text != actual_native {
            return Err(ProjectionError::NativeEmissionMismatch);
        }
        self.finish()
    }
    pub(crate) fn finish(self) -> Result<SourceProjection, ProjectionError> {
        if self.source_cursor != self.source.len() {
            return Err(ProjectionError::IncompleteSource);
        }
        let native_map = Utf16ByteMap::build(&self.native_text);
        Ok(SourceProjection {
            source_len: self.source.len(),
            window_start: 0,
            native_len: self.native_text.len(),
            native_units: self.native_text.encode_utf16().count(),
            native_map,
            spans: self.spans.into_boxed_slice(),
            native_slot_count: self.native_slots,
            authored_slot_count: self.authored_slots,
            has_direction_boundaries: self.has_direction_boundaries,
        })
    }
}

/// Source identities and conservative drawing bounds from the same native owner.
pub(crate) struct NativeProjection {
    pub(crate) source: SourceProjection,
    pub(crate) ink: openapp_geo::space::Rect<openapp_geo::space::Local>,
    pub(crate) leaders: Vec<crate::native_projection_geometry::TabLeaderDrawing>,
    pub(crate) content_horizontal: (f32, f32),
}
