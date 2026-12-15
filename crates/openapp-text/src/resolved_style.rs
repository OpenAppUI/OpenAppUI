//! The style seam between app run-style vocabularies and the Skia fold —
//! generalizing the styled shaping path off the concrete [`RichStyle`].
//!
//! # Why
//!
//! `TextLayoutEngine::layout_styled` was pinned to
//! `StyledTextModel<Style = RichStyle>` — the trait's `type Style` genericity
//! existed, but no shaping path honored it. Both dogfood apps hit that wall
//! from opposite sides (the two-tier text-surface review): CodeArea needs
//! per-run color/background/size for syntax highlighting and inlay hints;
//! a document editor's word-processor `RunStyle` carries per-run font family, size,
//! highlight, and super/subscript baseline shift — none expressible in
//! [`RichStyle`], whose design deliberately inherits family/size from the
//! widget base.
//!
//! # Shape
//!
//! [`ResolvedRunStyle`] is the foreign-type-clean *shaping input*: everything
//! a run can override, each field `None`/`false` = inherit the base
//! [`TextStyle`](crate::TextStyle) (inheritance is
//! per-field). [`ShapedRunStyle`] is the trait an app's run-style vocabulary
//! implements to enter the shaper; [`RichStyle`]'s impl resolves to exactly
//! the values the old monomorphic fold produced, so every existing consumer
//! (RichTextArea / RichTextField / the HTML normalizer path) shapes
//! byte-identically.
//!
//! `RichStyle` remains the shipped default vocabulary — this seam ADDS the
//! ability to bring your own, it deprecates nothing.

use openapp_paint::Color;

use crate::rich_style::RichStyle;
use crate::{RunStyleField, RunStyleFields};

/// Baseline-relative script position for a run — the shaping intent behind
/// super/subscript, resolved base-RELATIVELY so the concrete glyph scale +
/// baseline shift are computed where the base size is known (the Skia fold,
/// `resolved_over_base_to_skia` in `layout.rs`).
///
/// A run does NOT carry an absolute baseline shift for scripts: the shift is a
/// FRACTION of the run-effective size (`SUPERSCRIPT_SHIFT_FACTOR` /
/// `SUBSCRIPT_SHIFT_FACTOR`) and the glyphs shrink by `SCRIPT_SIZE_FACTOR`, all
/// applied in the fold. An app that wants an ABSOLUTE shift uses
/// [`ResolvedRunStyle::baseline_shift`] instead (they compose additively).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptPosition {
    /// Shape smaller and RAISE above the baseline.
    Superscript,
    /// Shape smaller and DROP below the baseline.
    Subscript,
}

/// Everything one run can override when shaping, resolved to plain values.
/// `None` (or `false`) inherits the base unless `explicit_off` suppresses that attribute.
#[derive(Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct ResolvedRunStyle {
    /// Explicit neutral intent which suppresses the corresponding base attribute.
    pub explicit_off: RunStyleFields,
    /// Font family override (`None` = base family).
    pub family: Option<String>,
    /// Font size override in logical px (`None` = base size).
    pub size: Option<f32>,
    /// Bold: folds as *at least* Bold over the base weight (never lighter
    /// than the surrounding text — the weight-fold contract).
    pub bold: bool,
    /// Italic slant.
    pub italic: bool,
    /// Underline decoration.
    pub underline: bool,
    /// Strikethrough decoration. NOTE: the fold preserves the historical
    /// precedence — underline (or a link) WINS over strikethrough; Skia's
    /// decoration slot holds one value in this path.
    pub strikethrough: bool,
    /// Foreground color override.
    pub color: Option<Color>,
    /// Per-run background fill (highlight). NEW capability — not
    /// expressible in [`RichStyle`].
    pub background: Option<Color>,
    /// Independently resolved native shading. A present background highlight
    /// paints above it; source shade remains available after highlight removal.
    pub shading: Option<openapp_paint::Shading>,
    /// Baseline shift in logical px (positive = downward, Skia's
    /// convention). An ABSOLUTE shift a custom vocabulary can request; it
    /// composes ADDITIVELY on top of any [`Self::script`] shift. NEW
    /// capability.
    pub baseline_shift: Option<f32>,
    /// Base-relative super/subscript position (`None` = on the baseline). When
    /// set, the fold shrinks the glyphs by `SCRIPT_SIZE_FACTOR` and shifts the
    /// baseline by a FRACTION of the run-effective size — computed in the fold
    /// where the base size is known. Composes additively with an explicit
    /// [`Self::baseline_shift`]. NEW capability.
    pub script: Option<ScriptPosition>,
    /// Hyperlink target; a link renders underlined.
    pub link: Option<String>,
    /// Effective authored language roles projected over native script spans.
    pub languages: crate::AuthoredLanguages,
    /// Effective pair-kerning request; None leaves native defaults intact.
    pub kerning: Option<crate::KerningPolicy>,
}

impl ResolvedRunStyle {
    /// This value with [`Self::explicit_off`] set to `explicit_off`.
    #[must_use]
    pub fn with_explicit_off(mut self, explicit_off: RunStyleFields) -> Self {
        self.explicit_off = explicit_off;
        self
    }

    /// This value with [`Self::family`] set to `family`.
    #[must_use]
    pub fn with_family(mut self, family: Option<String>) -> Self {
        self.family = family;
        self
    }

    /// This value with [`Self::size`] set to `size`.
    #[must_use]
    pub fn with_size(mut self, size: Option<f32>) -> Self {
        self.size = size;
        self
    }

    /// This value with [`Self::bold`] set to `bold`.
    #[must_use]
    pub fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    /// This value with [`Self::italic`] set to `italic`.
    #[must_use]
    pub fn with_italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    /// This value with [`Self::underline`] set to `underline`.
    #[must_use]
    pub fn with_underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    /// This value with [`Self::strikethrough`] set to `strikethrough`.
    #[must_use]
    pub fn with_strikethrough(mut self, strikethrough: bool) -> Self {
        self.strikethrough = strikethrough;
        self
    }

    /// This value with [`Self::color`] set to `color`.
    #[must_use]
    pub fn with_color(mut self, color: Option<Color>) -> Self {
        self.color = color;
        self
    }

    /// This value with [`Self::background`] set to `background`.
    #[must_use]
    pub fn with_background(mut self, background: Option<Color>) -> Self {
        self.background = background;
        self
    }

    /// This value with [`Self::baseline_shift`] set to `baseline_shift`.
    #[must_use]
    pub fn with_baseline_shift(mut self, baseline_shift: Option<f32>) -> Self {
        self.baseline_shift = baseline_shift;
        self
    }

    /// This value with [`Self::script`] set to `script`.
    #[must_use]
    pub fn with_script(mut self, script: Option<ScriptPosition>) -> Self {
        self.script = script;
        self
    }

    /// This value with [`Self::link`] set to `link`.
    #[must_use]
    pub fn with_link(mut self, link: Option<String>) -> Self {
        self.link = link;
        self
    }

    /// This value with [`Self::languages`] set to `languages`.
    #[must_use]
    pub fn with_languages(mut self, languages: crate::AuthoredLanguages) -> Self {
        self.languages = languages;
        self
    }

    /// This value with [`Self::kerning`] set to `kerning`.
    #[must_use]
    pub fn with_kerning(mut self, kerning: Option<crate::KerningPolicy>) -> Self {
        self.kerning = kerning;
        self
    }
}

/// An app run-style vocabulary the styled shaper can consume.
///
/// Implementations resolve their own fields into a [`ResolvedRunStyle`];
/// the shaper folds that over the widget base style and hands Skia the
/// result. Keep `resolve` pure and cheap — it runs per run per shape.
///
/// User-implementable: required `resolve`; every other item has a default.
pub trait ShapedRunStyle: Clone + PartialEq + 'static {
    /// Resolve to the shaping input.
    fn resolve(&self) -> ResolvedRunStyle;
}

/// The shipped default vocabulary. Post word-processor-parity revision it
/// maps every field through: `font_family`/`font_size` → the override slots
/// (`None` still inherits the base, so a run that sets neither is
/// byte-identical to the pre-revision fold), `highlight` → `background`, and
/// `superscript`/`subscript` → the base-relative [`ResolvedRunStyle::script`]
/// (the absolute glyph scale + baseline shift are computed in the Skia fold,
/// where the base size is known).
impl ShapedRunStyle for RichStyle {
    fn resolve(&self) -> ResolvedRunStyle {
        let effective = self.effective();
        let mut explicit_off = RunStyleFields::EMPTY;
        for (field, off) in [
            (RunStyleField::Bold, !effective.bold),
            (RunStyleField::Italic, !effective.italic),
            (RunStyleField::Underline, !effective.underline),
            (RunStyleField::Strikethrough, !effective.strikethrough),
        ] {
            if off && effective.direct.contains(field) {
                explicit_off.insert(field);
            }
        }
        for (role, field) in [
            (crate::RunLanguageRole::Primary, RunStyleField::Language),
            (
                crate::RunLanguageRole::EastAsian,
                RunStyleField::EastAsianLanguage,
            ),
            (
                crate::RunLanguageRole::Complex,
                RunStyleField::ComplexLanguage,
            ),
        ] {
            if effective.languages.get(role).is_none() && effective.direct.contains(field) {
                explicit_off.insert(field);
            }
        }
        let style = &effective;
        // Super/subscript are mutually exclusive on APPLY (the model op that
        // sets one clears the other). Defensively, if a hand-built value
        // carries BOTH, superscript WINS (documented on `RichStyle`).
        let script = if style.superscript {
            Some(ScriptPosition::Superscript)
        } else if style.subscript {
            Some(ScriptPosition::Subscript)
        } else {
            None
        };
        ResolvedRunStyle {
            explicit_off,
            family: style.font_family.clone(),
            size: style.font_size,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strikethrough: style.strikethrough,
            color: style.color,
            background: style.highlight,
            shading: style.shading,
            // A `RichStyle` never carries an ABSOLUTE baseline shift — its
            // super/subscript intent rides on `script`, resolved base-
            // relatively in the fold. `baseline_shift` stays a custom-
            // vocabulary-only capability.
            baseline_shift: None,
            script,
            link: style.link.clone(),
            languages: style.languages.clone(),
            kerning: style.kerning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_style_resolves_field_for_field_with_unset_fields_inheriting() {
        let rs = RichStyle {
            bold: true,
            underline: true,
            color: Some(Color::rgb(1, 2, 3)),
            link: Some("https://example.test".into()),
            ..RichStyle::default()
        };
        let r = rs.resolve();
        assert!(r.bold && r.underline && !r.italic && !r.strikethrough);
        assert_eq!(r.color, Some(Color::rgb(1, 2, 3)));
        assert_eq!(r.link.as_deref(), Some("https://example.test"));
        // Fields left unset still INHERIT (D9 semantics, per-field): a run that
        // sets no family/size/highlight/script resolves them to None/None.
        assert_eq!(r.family, None);
        assert_eq!(r.size, None);
        assert_eq!(r.background, None);
        assert_eq!(r.baseline_shift, None);
        assert_eq!(r.script, None);
    }

    #[test]
    fn default_is_the_neutral_style() {
        assert_eq!(RichStyle::plain().resolve(), ResolvedRunStyle::default());
    }

    // ── Word-processor-parity mapping table (D9 revision) ──────────────────

    #[test]
    fn resolve_maps_family_and_size_overrides() {
        let rs = RichStyle {
            font_family: Some("Menlo".into()),
            font_size: Some(21.5),
            ..RichStyle::default()
        };
        let r = rs.resolve();
        assert_eq!(
            r.family.as_deref(),
            Some("Menlo"),
            "family override maps through"
        );
        assert_eq!(r.size, Some(21.5), "size override maps through");
        // Untouched fields still inherit.
        assert_eq!(r.background, None);
        assert_eq!(r.script, None);
    }

    #[test]
    fn resolve_maps_highlight_to_background() {
        let rs = RichStyle {
            highlight: Some(Color::rgb(0xFF, 0xD6, 0x0A)),
            ..RichStyle::default()
        };
        let r = rs.resolve();
        assert_eq!(
            r.background,
            Some(Color::rgb(0xFF, 0xD6, 0x0A)),
            "highlight resolves to the background wash"
        );
        // Highlight is NOT a foreground color.
        assert_eq!(
            r.color, None,
            "highlight must not leak into the foreground color"
        );
    }

    #[test]
    fn resolve_maps_superscript_and_subscript_to_script_position() {
        let sup = RichStyle {
            superscript: true,
            ..RichStyle::default()
        }
        .resolve();
        assert_eq!(sup.script, Some(ScriptPosition::Superscript));
        // Script is resolved base-relatively — no absolute baseline_shift here.
        assert_eq!(
            sup.baseline_shift, None,
            "script carries no absolute shift at resolve time"
        );

        let sub = RichStyle {
            subscript: true,
            ..RichStyle::default()
        }
        .resolve();
        assert_eq!(sub.script, Some(ScriptPosition::Subscript));
    }

    #[test]
    fn resolve_superscript_wins_when_both_script_flags_set() {
        // Decision 3: super/subscript are mutually exclusive on apply; a
        // hand-built value carrying BOTH resolves as SUPERSCRIPT (documented).
        let both = RichStyle {
            superscript: true,
            subscript: true,
            ..RichStyle::default()
        }
        .resolve();
        assert_eq!(
            both.script,
            Some(ScriptPosition::Superscript),
            "both flags set => superscript wins"
        );
    }

    #[test]
    fn resolve_carries_the_full_wordproc_run_faithfully() {
        // A CoWriter-shaped run exercising every field at once.
        let rs = RichStyle {
            bold: true,
            italic: true,
            underline: false,
            strikethrough: true,
            color: Some(Color::rgb(10, 20, 30)),
            link: Some("https://x.test".into()),
            highlight: Some(Color::rgb(40, 50, 60)),
            superscript: true,
            subscript: false,
            font_family: Some("Georgia".into()),
            font_size: Some(15.0),
            ..RichStyle::plain()
        };
        let r = rs.resolve();
        assert!(r.bold && r.italic && r.strikethrough && !r.underline);
        assert_eq!(r.color, Some(Color::rgb(10, 20, 30)));
        assert_eq!(r.link.as_deref(), Some("https://x.test"));
        assert_eq!(r.background, Some(Color::rgb(40, 50, 60)));
        assert_eq!(r.script, Some(ScriptPosition::Superscript));
        assert_eq!(r.family.as_deref(), Some("Georgia"));
        assert_eq!(r.size, Some(15.0));
    }
}
