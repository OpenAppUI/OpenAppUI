//! Typed authored typography consumed by the existing native text pipeline.
use icu_properties::{props::Script, script::ScriptWithExtensionsBorrowed};
use openapp_geo::Locale;
/// An authored document language role, independent of the interface locale.
/// Native script projection chooses among these roles for shaping and proofing;
/// assigning one neither detects a language nor changes application translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunLanguageRole {
    /// General text, including Latin and otherwise unspecified script roles.
    Primary,
    /// Han, kana, Hangul and Bopomofo text.
    EastAsian,
    /// Complex-script text, including Indic scripts which are left-to-right.
    Complex,
}
/// Three independently inherited authored language values on a native run.
/// Values are immutable and shared by clones; authoring one role uses COW.
/// The default has no allocation. None uses the caller's automatic fallback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct AuthoredLanguages {
    values: Option<std::sync::Arc<LanguageValues>>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct LanguageValues {
    primary: Option<Locale>,
    east_asian: Option<Locale>,
    complex: Option<Locale>,
}
impl AuthoredLanguages {
    /// Read one raw authored role without resolving another role or UI locale.
    pub fn get(&self, role: RunLanguageRole) -> Option<&Locale> {
        let values = self.values.as_deref()?;
        match role {
            RunLanguageRole::Primary => values.primary.as_ref(),
            RunLanguageRole::EastAsian => values.east_asian.as_ref(),
            RunLanguageRole::Complex => values.complex.as_ref(),
        }
    }
    /// Replace one role while clones retain their immutable original values.
    /// Direct ownership remains in the existing RunStyleFields carrier.
    pub fn set(&mut self, role: RunLanguageRole, value: Option<Locale>) {
        if self.get(role) == value.as_ref() {
            return;
        }
        let values = std::sync::Arc::make_mut(self.values.get_or_insert_with(Default::default));
        match role {
            RunLanguageRole::Primary => values.primary = value,
            RunLanguageRole::EastAsian => values.east_asian = value,
            RunLanguageRole::Complex => values.complex = value,
        }
        if values.primary.is_none() && values.east_asian.is_none() && values.complex.is_none() {
            self.values = None;
        }
    }
    /// Resolve authored locales over native script spans. Common/Inherited
    /// characters retain the preceding strong role, or the first following one
    /// at the start. Word segmentation and script shaping remain their owners.
    pub fn spans<'a>(&'a self, text: &str) -> Vec<(std::ops::Range<usize>, Option<&'a Locale>)> {
        self.spans_with_fields(text, crate::RunStyleFields::EMPTY)
    }
    pub(crate) fn spans_with_fields<'a>(
        &'a self,
        text: &str,
        fields: crate::RunStyleFields,
    ) -> Vec<(std::ops::Range<usize>, Option<&'a Locale>)> {
        if text.is_empty() {
            return Vec::new();
        }
        if self.values.is_none() {
            return vec![(0..text.len(), None)];
        }
        let data = ScriptWithExtensionsBorrowed::new();
        let role = |ch| script_role(data, ch);
        let mut current = text
            .chars()
            .find_map(role)
            .unwrap_or(RunLanguageRole::Primary);
        let mut result: Vec<(std::ops::Range<usize>, Option<&Locale>)> = Vec::new();
        for (byte, ch) in text.char_indices() {
            if let Some(role) = role(ch) {
                current = role;
            }
            let field = match current {
                RunLanguageRole::Primary => crate::RunStyleField::Language,
                RunLanguageRole::EastAsian => crate::RunStyleField::EastAsianLanguage,
                RunLanguageRole::Complex => crate::RunStyleField::ComplexLanguage,
            };
            let locale = if fields.contains(field) && self.get(current).is_none() {
                None
            } else {
                self.get(current).or(self.get(RunLanguageRole::Primary))
            };
            if let Some((range, previous)) = result.last_mut() {
                if *previous == locale {
                    range.end = byte + ch.len_utf8();
                    continue;
                }
            }
            result.push((byte..byte + ch.len_utf8(), locale));
        }
        result
    }
}
fn script_role(data: ScriptWithExtensionsBorrowed<'_>, ch: char) -> Option<RunLanguageRole> {
    let script = data.get_script_val(ch);
    if [
        Script::Han,
        Script::Hiragana,
        Script::Katakana,
        Script::Hangul,
        Script::Bopomofo,
    ]
    .iter()
    .any(|s| data.has_script(ch, *s))
    {
        return Some(RunLanguageRole::EastAsian);
    }
    if matches!(script, Script::Common | Script::Inherited | Script::Unknown) {
        return None;
    }
    if matches!(
        script,
        Script::Arabic
            | Script::Hebrew
            | Script::Syriac
            | Script::Thaana
            | Script::Nko
            | Script::Samaritan
            | Script::Mandaic
            | Script::Devanagari
            | Script::Bengali
            | Script::Gurmukhi
            | Script::Gujarati
            | Script::Oriya
            | Script::Tamil
            | Script::Telugu
            | Script::Kannada
            | Script::Malayalam
            | Script::Sinhala
            | Script::Thai
            | Script::Lao
            | Script::Tibetan
            | Script::Myanmar
            | Script::Khmer
            | Script::Mongolian
    ) {
        Some(RunLanguageRole::Complex)
    } else {
        Some(RunLanguageRole::Primary)
    }
}
/// Pair-kerning intent, independent of a file format's omission policy.
/// The threshold uses nominal resolved logical font size before script shrinking
/// or view/export scaling. Adapters own unit conversion and omitted-value policy.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum KerningPolicy {
    /// Preserve the selected native shaper's normal feature defaults.
    #[default]
    NativeDefault,
    /// Explicitly disable pair kerning for the run.
    Disabled,
    /// Enable kerning at/above this nominal resolved logical font size.
    /// Zero always enables; negative and nonfinite thresholds refuse mutation.
    MinimumSize(f32),
}
impl KerningPolicy {
    pub(crate) fn valid(self) -> bool {
        match self {
            Self::MinimumSize(v) => v.is_finite() && v >= 0.0,
            _ => true,
        }
    }
    #[cfg(feature = "skia")]
    pub(crate) fn feature(self, size: f32) -> Option<i32> {
        match self {
            Self::NativeDefault => None,
            Self::Disabled => Some(0),
            Self::MinimumSize(v) if self.valid() => Some(i32::from(size >= v)),
            Self::MinimumSize(_) => None,
        }
    }
}
openapp_geo::reflexive_eq!(RunLanguageRole);
openapp_geo::reflexive_eq!(AuthoredLanguages);
impl openapp_geo::MemoEq for KerningPolicy {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::NativeDefault, Self::NativeDefault) | (Self::Disabled, Self::Disabled) => true,
            (Self::MinimumSize(a), Self::MinimumSize(b)) => openapp_geo::MemoEq::memo_eq(a, b),
            _ => false,
        }
    }
}
