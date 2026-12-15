//! Named paragraph defaults and direct intent on the existing native carriers.
use super::*;
use openapp_geo::MemoEq as _;

/// One independently authored native paragraph property.
/// The value identifies one paragraph override, allowing direct intent to be tracked separately
/// from inherited named-style properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParagraphStyleField {
    /// The native `align` property.
    Alignment,
    /// The native `font_size` property.
    FontSize,
    /// The native `list` property.
    List,
    /// The native `list_level` property.
    ListLevel,
    /// The native `line_spacing` property.
    LineSpacing,
    /// The native `number_style` property.
    NumberStyle,
    /// The native `indents` property.
    Indents,
    /// The native `heading` property.
    Heading,
    /// The native `spacing` property.
    Spacing,
    /// Keep the paragraph end with the following beginning.
    KeepWithNext,
    /// Keep a paragraph intact when possible.
    KeepTogether,
    /// Minimum lines before a split.
    OrphanLines,
    /// Minimum lines after a split.
    WidowLines,
    /// Start on a fresh physical page.
    PageBreakBefore,
    /// Explicit native list sequence identity.
    ListInstance,
    /// Positive level restart at this source paragraph.
    ListStart,
    /// Physical left inset only.
    IndentLeft,
    /// Physical right inset only.
    IndentRight,
    /// Signed first-line delta only.
    IndentFirstLine,
    /// Space before only.
    SpaceBefore,
    /// Space after only.
    SpaceAfter,
    /// Native overflow policy; bits21/22 remain component-mode markers.
    OverflowWrap = 23,
    /// Independent native list-label geometry, including explicit stock intent.
    ListMarkerGeometry = 24,
}
/// Opaque set of explicit paragraph properties; empty preserves legacy inheritance.
/// Individual properties can be marked or cleared without replacing the named style binding or the
/// paragraph's other direct overrides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ParagraphStyleFields(u32);
impl ParagraphStyleFields {
    /// No explicit overrides.
    pub const EMPTY: Self = Self(0);
    /// Every native paragraph property.
    pub const ALL: Self = Self(((1 << 21) - 1) | (1 << 23) | (1 << 24));
    /// Whether this property was explicitly authored.
    pub const fn contains(self, field: ParagraphStyleField) -> bool {
        self.0 & (1 << field as u32) != 0
    }
    /// Mark one property as directly authored.
    pub fn insert(&mut self, field: ParagraphStyleField) {
        use ParagraphStyleField::*;
        match field {
            IndentLeft | IndentRight | IndentFirstLine => self.use_components(Indents),
            SpaceBefore | SpaceAfter => self.use_components(Spacing),
            Indents | Spacing => self.clear_component_group(field),
            _ => {}
        }
        self.0 |= 1 << field as u32;
    }
    /// Restore inheritance for one property.
    pub fn remove(&mut self, field: ParagraphStyleField) {
        // Keep the component interpretation after the last owned member is
        // removed. Unowned raw values must never become legacy grouped intent.
        if self.contains(field) {
            match field {
                ParagraphStyleField::IndentLeft
                | ParagraphStyleField::IndentRight
                | ParagraphStyleField::IndentFirstLine => self.0 |= 1 << 21,
                ParagraphStyleField::SpaceBefore | ParagraphStyleField::SpaceAfter => {
                    self.0 |= 1 << 22
                }
                _ => {}
            }
        }
        self.0 &= !(1 << field as u32);
    }
    /// Whether this group uses independent ownership, including when every
    /// component inherits. Persist this alongside member ownership when raw
    /// unowned values are retained. Other fields return false.
    pub const fn uses_components(self, group: ParagraphStyleField) -> bool {
        match group {
            ParagraphStyleField::Indents => self.0 & ((1 << 21) | (7 << 16)) != 0,
            ParagraphStyleField::Spacing => self.0 & ((1 << 22) | (3 << 19)) != 0,
            _ => false,
        }
    }
    /// Select independent ownership for Indents or Spacing. An explicitly
    /// owned legacy group expands to its members. Other fields are unchanged.
    /// Member editing of raw legacy values uses the native paragraph command.
    pub fn use_components(&mut self, group: ParagraphStyleField) {
        let Some((members, mode)) = Self::component_bits(group) else {
            return;
        };
        if self.contains(group) {
            self.0 |= members;
            self.0 &= !(1 << group as u32);
        }
        self.0 |= mode;
    }
    fn component_bits(group: ParagraphStyleField) -> Option<(u32, u32)> {
        match group {
            ParagraphStyleField::Indents => Some((7 << 16, 1 << 21)),
            ParagraphStyleField::Spacing => Some((3 << 19, 1 << 22)),
            _ => None,
        }
    }
    pub(crate) fn clear_component_group(&mut self, group: ParagraphStyleField) {
        if let Some((members, mode)) = Self::component_bits(group) {
            self.0 &= !(members | mode);
        }
    }
}
openapp_geo::reflexive_eq!(ParagraphStyleField);
openapp_geo::reflexive_eq!(ParagraphStyleFields);

/// Immutable named defaults and direct intent for one native paragraph.
/// Authored raw values remain in the carrier's existing Copy ParagraphProps.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ParagraphFormatting {
    /// Immutable conditional context on a native cell projection. Original cell
    /// writes strip it and derive it again from their actual owning table.
    /// This never makes conditional declarations direct paragraph/run source.
    pub(crate) table_context: Option<std::sync::Arc<Vec<DocTableStyleText>>>,
    /// The named definition snapshot, independent of model lifetime.
    pub named_style: Option<ParagraphStyleBinding>,
    /// Immutable document baseline; foreign source paste retains its origin.
    pub document_defaults: Option<DocParagraphDefaultsBinding>,
    /// Explicit neutral values override named defaults as well as nonneutral ones.
    pub direct: ParagraphStyleFields,
    /// Authored tab ruler; None inherits the named definition or ordinary tabs.
    pub tab_stops: Option<crate::ParagraphTabs>,
}

impl ParagraphFormatting {
    /// This value with [`Self::named_style`] set to `named_style`.
    #[must_use]
    pub fn with_named_style(mut self, named_style: Option<ParagraphStyleBinding>) -> Self {
        self.named_style = named_style;
        self
    }

    /// This value with [`Self::document_defaults`] set to `document_defaults`.
    #[must_use]
    pub fn with_document_defaults(
        mut self,
        document_defaults: Option<DocParagraphDefaultsBinding>,
    ) -> Self {
        self.document_defaults = document_defaults;
        self
    }

    /// This value with [`Self::direct`] set to `direct`.
    #[must_use]
    pub fn with_direct(mut self, direct: ParagraphStyleFields) -> Self {
        self.direct = direct;
        self
    }

    /// This value with [`Self::tab_stops`] set to `tab_stops`.
    #[must_use]
    pub fn with_tab_stops(mut self, tab_stops: Option<crate::ParagraphTabs>) -> Self {
        self.tab_stops = tab_stops;
        self
    }
}
impl ParagraphFormatting {
    /// Resolve the same owned tab ruler for body, cell and page-region stories.
    pub fn effective_tabs(&self) -> crate::ParagraphTabs {
        let ordinary = crate::ParagraphTabs::ordinary();
        let resolved = self.context_paragraph();
        let defaults = resolved.as_ref();
        let baseline = defaults.map_or_else(
            || ordinary.clone(),
            |value| value.tab_stops.resolved_over(&ordinary),
        );
        let inherited = self
            .named_style
            .as_ref()
            .map_or(baseline.clone(), |binding| {
                binding.paragraph_over(defaults).tab_stops
            });
        self.tab_stops
            .as_ref()
            .map_or(inherited.clone(), |tabs| tabs.resolved_over(&inherited))
    }

    /// Resolve the paragraph's character defaults beneath a native run.
    /// Named character styles and direct run intent remain more specific.
    pub fn effective_run(&self, raw: ParagraphProps, run: &RichStyle) -> RichStyle {
        run.effective_over(
            &self.character_defaults_in(
                raw,
                run.default_context
                    .as_ref()
                    .or(self.document_defaults.as_ref()),
            ),
        )
    }

    pub(crate) fn character_defaults(&self, raw: ParagraphProps) -> RichStyle {
        self.character_defaults_in(raw, self.document_defaults.as_ref())
    }
    fn context_paragraph(&self) -> Option<DocParagraphDefaults> {
        let mut value = self
            .document_defaults
            .as_ref()
            .map(|b| b.resolved_paragraph());
        // Source-preserving paragraph captures have the same authority as
        // captured run context; receiving conditional appearance stays lower.
        let captured = self
            .document_defaults
            .as_ref()
            .is_some_and(|b| !b.table_style_context().is_empty());
        if !captured {
            if let Some(layers) = &self.table_context {
                for layer in layers.iter() {
                    let mut base = value.unwrap_or_default();
                    base.paragraph = ParagraphFormatting {
                        direct: layer.paragraph.fields,
                        ..Self::default()
                    }
                    .overlay(layer.paragraph.paragraph, base.paragraph);
                    base.tab_stops = layer.paragraph.tab_stops.resolved_over(&base.tab_stops);
                    value = Some(base);
                }
            }
        }
        value
    }
    fn character_defaults_in(
        &self,
        raw: ParagraphProps,
        context: Option<&DocParagraphDefaultsBinding>,
    ) -> RichStyle {
        let mut base =
            context.map_or_else(RichStyle::plain, |binding| binding.resolved_character());
        if context.is_none_or(|c| c.table_style_context().is_empty()) {
            if let Some(layers) = &self.table_context {
                for layer in layers.iter() {
                    base = super::named_styles::relations::combine(
                        &layer.character,
                        &base,
                        layer.combination,
                    );
                }
            }
        }
        let mut value = self
            .named_style
            .as_ref()
            .map_or(base.clone(), |binding| binding.character_over(&base));
        // Preserve the established paragraph-level size override as a more
        // specific context, without materializing a direct run on typed text.
        if (self.named_style.is_some()
            || base.font_size.is_some()
            || base.direct.contains(crate::RunStyleField::FontSize))
            && (raw.font_size.is_some()
                || self.direct.contains(ParagraphStyleField::FontSize)
                || self
                    .named_style
                    .as_ref()
                    .is_some_and(|binding| binding.definition().paragraph.font_size.is_some()))
        {
            value.font_size = self.effective(raw).font_size;
            value.direct.insert(crate::RunStyleField::FontSize);
        }
        value
    }

    /// Resolve native paragraph defaults beneath explicit and legacy authored values.
    pub fn effective(&self, raw: ParagraphProps) -> ParagraphProps {
        let resolved = self.context_paragraph();
        let defaults = resolved.as_ref();
        let base = self.named_style.as_ref().map_or_else(
            || defaults.map(|value| value.paragraph),
            |binding| Some(binding.paragraph_over(defaults).paragraph),
        );
        base.map_or(raw, |base| self.overlay(raw, base))
    }
    pub(in crate::rich_doc) fn overlay(
        &self,
        raw: ParagraphProps,
        mut result: ParagraphProps,
    ) -> ParagraphProps {
        let neutral = ParagraphProps::default();
        if self
            .direct
            .contains(ParagraphStyleField::ListMarkerGeometry)
            || raw.list_marker.is_some()
        {
            result.list_marker = raw.list_marker;
        }
        if self.direct.contains(ParagraphStyleField::Alignment)
            || !raw.align.memo_eq(&neutral.align)
        {
            result.align = raw.align;
        }
        if self.direct.contains(ParagraphStyleField::FontSize)
            || !raw.font_size.memo_eq(&neutral.font_size)
        {
            result.font_size = raw.font_size;
        }
        if self.direct.contains(ParagraphStyleField::List) || !raw.list.memo_eq(&neutral.list) {
            result.list = raw.list;
        }
        if self.direct.contains(ParagraphStyleField::ListLevel)
            || !raw.list_level.memo_eq(&neutral.list_level)
        {
            result.list_level = raw.list_level;
        }
        if self.direct.contains(ParagraphStyleField::LineSpacing)
            || !raw.line_spacing.memo_eq(&neutral.line_spacing)
        {
            result.line_spacing = raw.line_spacing;
        }
        if self.direct.contains(ParagraphStyleField::NumberStyle)
            || !raw.number_style.memo_eq(&neutral.number_style)
        {
            result.number_style = raw.number_style;
        }
        if self.direct.contains(ParagraphStyleField::Indents)
            || (!self.direct.has_indents_components() && !raw.indents.memo_eq(&neutral.indents))
        {
            result.indents = raw.indents;
        }
        if self.direct.contains(ParagraphStyleField::IndentLeft) {
            result.indents.left = raw.indents.left;
        }
        if self.direct.contains(ParagraphStyleField::IndentRight) {
            result.indents.right = raw.indents.right;
        }
        if self.direct.contains(ParagraphStyleField::IndentFirstLine) {
            result.indents.first_line = raw.indents.first_line;
        }
        if self.direct.contains(ParagraphStyleField::Heading)
            || !raw.heading.memo_eq(&neutral.heading)
        {
            result.heading = raw.heading;
        }
        if self.direct.contains(ParagraphStyleField::Spacing)
            || (!self.direct.has_spacing_components() && !raw.spacing.memo_eq(&neutral.spacing))
        {
            result.spacing = raw.spacing;
        }
        if self.direct.contains(ParagraphStyleField::SpaceBefore) {
            result.spacing.before = raw.spacing.before;
        }
        if self.direct.contains(ParagraphStyleField::SpaceAfter) {
            result.spacing.after = raw.spacing.after;
        }
        if self.direct.contains(ParagraphStyleField::KeepWithNext)
            || raw.pagination.keep_with_next != neutral.pagination.keep_with_next
        {
            result.pagination.keep_with_next = raw.pagination.keep_with_next;
        }
        if self.direct.contains(ParagraphStyleField::KeepTogether)
            || raw.pagination.keep_together != neutral.pagination.keep_together
        {
            result.pagination.keep_together = raw.pagination.keep_together;
        }
        if self.direct.contains(ParagraphStyleField::OrphanLines)
            || raw.pagination.orphan_lines != neutral.pagination.orphan_lines
        {
            result.pagination.orphan_lines = raw.pagination.orphan_lines;
        }
        if self.direct.contains(ParagraphStyleField::WidowLines)
            || raw.pagination.widow_lines != neutral.pagination.widow_lines
        {
            result.pagination.widow_lines = raw.pagination.widow_lines;
        }
        if self.direct.contains(ParagraphStyleField::PageBreakBefore)
            || raw.pagination.page_break_before != neutral.pagination.page_break_before
        {
            result.pagination.page_break_before = raw.pagination.page_break_before;
        }
        if self.direct.contains(ParagraphStyleField::ListInstance) || raw.list_instance.is_some() {
            result.list_instance = raw.list_instance;
        }
        if self.direct.contains(ParagraphStyleField::ListStart) || raw.list_start.is_some() {
            result.list_start = raw.list_start;
        }
        if self.direct.contains(ParagraphStyleField::OverflowWrap)
            || raw.overflow_wrap != neutral.overflow_wrap
        {
            result.overflow_wrap = raw.overflow_wrap;
        }
        result
    }
}

openapp_geo::memo_eq_fields!(ParagraphFormatting {
    named_style,
    document_defaults,
    table_context,
    direct,
    tab_stops
});

impl ParagraphStyleFields {
    pub(crate) fn has_indents_components(self) -> bool {
        self.uses_components(ParagraphStyleField::Indents)
    }
    pub(crate) fn has_spacing_components(self) -> bool {
        self.uses_components(ParagraphStyleField::Spacing)
    }
    // Expand a legacy whole-group override before editing one member. Raw values
    // stay in ParagraphProps; there is no second component-value carrier.
    pub(crate) fn component_intent(&mut self, raw: ParagraphProps, field: ParagraphStyleField) {
        use ParagraphStyleField::*;
        let (group, members, legacy) = match field {
            IndentLeft | IndentRight | IndentFirstLine => (
                Indents,
                &[IndentLeft, IndentRight, IndentFirstLine][..],
                !self.has_indents_components() && raw.indents != ParagraphIndents::default(),
            ),
            SpaceBefore | SpaceAfter => (
                Spacing,
                &[SpaceBefore, SpaceAfter][..],
                !self.has_spacing_components() && raw.spacing != ParagraphSpacing::default(),
            ),
            _ => return,
        };
        if self.contains(group) || legacy {
            for &member in members {
                self.insert(member);
            }
        }
        self.remove(group);
    }
}
impl ParagraphFormatting {
    pub(crate) fn clear_overrides(
        &mut self,
        raw: &mut ParagraphProps,
        fields: ParagraphStyleFields,
    ) {
        use ParagraphStyleField::*;
        let neutral = ParagraphProps::default();
        if fields.contains(ListMarkerGeometry) {
            raw.list_marker = neutral.list_marker;
            self.direct.remove(ListMarkerGeometry);
        }
        if fields.contains(OverflowWrap) {
            raw.overflow_wrap = neutral.overflow_wrap;
            self.direct.remove(OverflowWrap);
        }
        if fields.contains(Alignment) {
            self.direct.component_intent(*raw, Alignment);
            raw.align = neutral.align;
            self.direct.remove(Alignment);
        }
        if fields.contains(FontSize) {
            self.direct.component_intent(*raw, FontSize);
            raw.font_size = neutral.font_size;
            self.direct.remove(FontSize);
        }
        if fields.contains(List) {
            self.direct.component_intent(*raw, List);
            raw.list = neutral.list;
            self.direct.remove(List);
        }
        if fields.contains(ListLevel) {
            self.direct.component_intent(*raw, ListLevel);
            raw.list_level = neutral.list_level;
            self.direct.remove(ListLevel);
        }
        if fields.contains(LineSpacing) {
            self.direct.component_intent(*raw, LineSpacing);
            raw.line_spacing = neutral.line_spacing;
            self.direct.remove(LineSpacing);
        }
        if fields.contains(NumberStyle) {
            self.direct.component_intent(*raw, NumberStyle);
            raw.number_style = neutral.number_style;
            self.direct.remove(NumberStyle);
        }
        if fields.contains(Indents) {
            self.direct.component_intent(*raw, Indents);
            raw.indents = neutral.indents;
            self.direct.remove(Indents);
            self.direct.clear_component_group(Indents);
        }
        if fields.contains(Heading) {
            self.direct.component_intent(*raw, Heading);
            raw.heading = neutral.heading;
            self.direct.remove(Heading);
        }
        if fields.contains(Spacing) {
            self.direct.component_intent(*raw, Spacing);
            raw.spacing = neutral.spacing;
            self.direct.remove(Spacing);
            self.direct.clear_component_group(Spacing);
        }
        if fields.contains(KeepWithNext) {
            self.direct.component_intent(*raw, KeepWithNext);
            raw.pagination.keep_with_next = neutral.pagination.keep_with_next;
            self.direct.remove(KeepWithNext);
        }
        if fields.contains(KeepTogether) {
            self.direct.component_intent(*raw, KeepTogether);
            raw.pagination.keep_together = neutral.pagination.keep_together;
            self.direct.remove(KeepTogether);
        }
        if fields.contains(OrphanLines) {
            self.direct.component_intent(*raw, OrphanLines);
            raw.pagination.orphan_lines = neutral.pagination.orphan_lines;
            self.direct.remove(OrphanLines);
        }
        if fields.contains(WidowLines) {
            self.direct.component_intent(*raw, WidowLines);
            raw.pagination.widow_lines = neutral.pagination.widow_lines;
            self.direct.remove(WidowLines);
        }
        if fields.contains(PageBreakBefore) {
            self.direct.component_intent(*raw, PageBreakBefore);
            raw.pagination.page_break_before = neutral.pagination.page_break_before;
            self.direct.remove(PageBreakBefore);
        }
        if fields.contains(ListInstance) {
            self.direct.component_intent(*raw, ListInstance);
            raw.list_instance = neutral.list_instance;
            self.direct.remove(ListInstance);
        }
        if fields.contains(ListStart) {
            self.direct.component_intent(*raw, ListStart);
            raw.list_start = neutral.list_start;
            self.direct.remove(ListStart);
        }
        if fields.contains(IndentLeft) {
            self.direct.component_intent(*raw, IndentLeft);
            raw.indents.left = neutral.indents.left;
            self.direct.remove(IndentLeft);
        }
        if fields.contains(IndentRight) {
            self.direct.component_intent(*raw, IndentRight);
            raw.indents.right = neutral.indents.right;
            self.direct.remove(IndentRight);
        }
        if fields.contains(IndentFirstLine) {
            self.direct.component_intent(*raw, IndentFirstLine);
            raw.indents.first_line = neutral.indents.first_line;
            self.direct.remove(IndentFirstLine);
        }
        if fields.contains(SpaceBefore) {
            self.direct.component_intent(*raw, SpaceBefore);
            raw.spacing.before = neutral.spacing.before;
            self.direct.remove(SpaceBefore);
        }
        if fields.contains(SpaceAfter) {
            self.direct.component_intent(*raw, SpaceAfter);
            raw.spacing.after = neutral.spacing.after;
            self.direct.remove(SpaceAfter);
        }
    }
}

impl ParagraphFormatting {
    /// Immutable derived conditional text context on a cell projection. Raw
    /// stored paragraphs have none; original table definitions remain the owner.
    pub fn table_context(&self) -> &[DocTableStyleText] {
        self.table_context.as_deref().map_or(&[], Vec::as_slice)
    }
}
