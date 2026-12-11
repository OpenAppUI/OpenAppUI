//! Explicit direct intent for the native run-style attributes.

/// One independently inherited native run attribute.
/// Each enum value identifies one run attribute whose direct formatting can override named
/// character or paragraph defaults independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunStyleField {
    /// The native `bold` attribute.
    Bold,
    /// The native `italic` attribute.
    Italic,
    /// The native `underline` attribute.
    Underline,
    /// The native `strikethrough` attribute.
    Strikethrough,
    /// The native `color` attribute.
    Color,
    /// The native `link` attribute.
    Link,
    /// The native `highlight` attribute.
    Highlight,
    /// The native `superscript` attribute.
    Superscript,
    /// The native `subscript` attribute.
    Subscript,
    /// The native `font_family` attribute.
    FontFamily,
    /// The native `font_size` attribute.
    FontSize,
    /// Primary authored language, including explicit automatic fallback.
    Language,
    /// Independently authored East Asian language.
    EastAsianLanguage,
    /// Independently authored complex-script language.
    ComplexLanguage,
    /// Native kerning policy and nominal size threshold.
    Kerning,
    /// Independent native text shading, retained below highlighting.
    Shading,
}

/// Opaque set of explicitly authored fields; an empty set preserves legacy inheritance.
/// The set records direct intent separately from resolved attribute values, allowing removal of one
/// override to restore inheritance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RunStyleFields(u16);
impl RunStyleFields {
    /// No explicitly authored attributes.
    pub const EMPTY: Self = Self(0);
    /// Every native run attribute.
    pub const ALL: Self = Self(u16::MAX);
    /// Whether this field has explicit direct intent.
    pub const fn contains(self, field: RunStyleField) -> bool {
        self.0 & (1 << field as u16) != 0
    }
    /// Mark one field as explicitly authored.
    pub fn insert(&mut self, field: RunStyleField) {
        self.0 |= 1 << field as u16;
    }
    /// Restore inheritance for one field.
    pub fn remove(&mut self, field: RunStyleField) {
        self.0 &= !(1 << field as u16);
    }
}
openapp_geo::reflexive_eq!(RunStyleField);
openapp_geo::reflexive_eq!(RunStyleFields);
