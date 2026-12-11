//! Std-only BCP-47 [`Locale`] carrier + the [`LayoutDirection`] enum.
//!
//! This module homes the **canonical `Locale` type** for the whole framework
//! (design decision Q1, vote 2-1, binding): the type lives at the BOTTOM of the
//! dependency graph in `openapp-geo` *because* it can be a thin, std-only data
//! carrier. Placing it here dissolves the "a Layer-4 crate names a Layer-3 type"
//! violation for every consumer at once — `openapp-i18n` (Layer 4) re-exports it
//! and owns ALL behavior.
//!
//! # Carrier-only contract
//!
//! [`Locale`] is **data + cheap cached accessors ONLY**. It stores a single
//! normalized BCP-47 tag string and exposes [`Locale::language`],
//! [`Locale::script`], [`Locale::region`], and [`Locale::as_bcp47`]. It is NOT a
//! re-export of `unic_langid::LanguageIdentifier` or `icu_locale::Locale` (that
//! would pull a third-party dep into geo and break the zero-dep invariant that
//! makes this home legal). Behavior — locale negotiation, the `unic-langid` /
//! `icu_locale` bridges, formatter wiring, and the derived `layout_direction()`
//! signal — lives in `openapp-i18n` over this type.
//!
//! # `FromStr` split
//!
//! Geo's [`FromStr`] performs **std-only SYNTACTIC** well-formedness
//! canonicalization: an RFC 5646 ABNF subtag split on `-` plus the per-kind case
//! conventions (language lowercase, script Titlecase, region UPPERCASE). It is
//! deliberately NOT the authoritative *semantic* validator — that is
//! `openapp-i18n`'s entry points (`set_locale`, negotiation, OS-locale), which
//! validate via `unic-langid` and then construct a geo [`Locale`] from the
//! canonical string. The two compose by this split: geo never embeds
//! `unic-langid`.
//!
//! Geo is the home of the locale carrier only, and
//! the canonical BCP-47 string is the single representation.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

/// The reading/writing direction of laid-out content.
///
/// Three variants (ruling R3): `Auto` defers to an upstream-resolved base
/// direction, while `Ltr` / `Rtl` are concrete. The default is [`Ltr`]. A
/// residual `Auto` that reaches the geo layer is treated as the conservative
/// `Ltr` default rather than a panic or sentinel — the `App` layer resolves
/// `Auto` to a base direction UPSTREAM of geo via the override > locale-default
/// chain, so geo only ever sees `Auto` as a fall-through.
///
/// This is a zero-dep pure-data enum; the BiDi behavior that consumes it (the
/// direction-aware alignment resolve, the derived `layout_direction()` signal,
/// and the `App`/ctx threading) lives in `openapp-i18n` over this type.
///
/// [`Ltr`]: LayoutDirection::Ltr
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutDirection {
    /// Defer to the upstream-resolved base direction. Resolved to a concrete
    /// direction above geo; a residual `Auto` reaching geo behaves as [`Ltr`].
    ///
    /// [`Ltr`]: LayoutDirection::Ltr
    Auto,
    /// Left-to-right (e.g. Latin, Cyrillic, CJK).
    Ltr,
    /// Right-to-left (e.g. Arabic, Hebrew).
    Rtl,
}

/// A key vocabulary that can reverse its horizontal arrow pair.
///
/// The platform implements this trait for its own key type, keeping geometry
/// independent of platform input. Non-horizontal keys retain their identity.
///
/// User-implementable: required `reversed_horizontal`; every other item has a default.
pub trait HorizontalKey: Clone {
    /// Swap the horizontal arrow pair and preserve every other key.
    fn reversed_horizontal(&self) -> Self;
}

impl LayoutDirection {
    /// Reflect a unit-interval fraction in RTL; LTR and Auto preserve it.
    /// Values outside the interval and non-finite inputs are not clamped.
    pub fn fraction(self, value: f32) -> f32 {
        self.reflect_scalar(1.0, value)
    }

    /// Reverse a horizontal displacement in RTL; LTR and Auto preserve it.
    pub fn delta(self, value: f32) -> f32 {
        self.reflect_scalar(0.0, value)
    }

    fn reflect_scalar(self, extent: f32, value: f32) -> f32 {
        // Keep the retired visual_x arithmetic, including its signed-zero
        // behavior. Replacing this with unary minus changes RTL delta(+0.0).
        self.visual_left(0.0, extent, value, 0.0)
    }

    /// Convert a physical horizontal scroll offset into a leading-edge offset.
    /// This is a vector-axis value, not a point in any widget coordinate space.
    /// The range need not be positive; this operation does not clamp it.
    pub fn leading_offset(self, range: f32, offset: f32) -> f32 {
        self.reflect_scalar(range, offset)
    }

    /// Recover logical content placement from physical content placement.
    /// Content may extend beyond the viewport and is not widget-local geometry.
    /// Reflection changes the numeric x coordinate in that same content frame;
    /// it neither scrolls the rectangle nor changes its coordinate-space marker.
    ///
    /// ```compile_fail
    /// use openapp_geo::{LayoutDirection, space::{Local, Rect}};
    /// let local = Rect::<Local>::new(0.0, 0.0, 80.0, 20.0);
    /// LayoutDirection::Rtl.logical_content(local, local);
    /// ```
    pub fn logical_content(
        self,
        region: crate::space::Rect<crate::space::Content>,
        mut physical: crate::space::Rect<crate::space::Content>,
    ) -> crate::space::Rect<crate::space::Content> {
        physical.origin.x = self.visual_left(
            region.origin.x,
            region.size.width,
            physical.origin.x,
            physical.size.width,
        );
        physical
    }

    /// Reflect an index in a nonempty row in RTL. An empty row preserves it.
    /// For a nonempty row, the caller supplies an index less than `count`.
    pub fn index(self, logical: usize, count: usize) -> usize {
        if self.is_rtl() && count != 0 {
            count - 1 - logical
        } else {
            logical
        }
    }

    /// Map only the horizontal arrow pair to logical direction.
    /// The concrete key vocabulary is supplied by its owning platform layer.
    pub fn horizontal_key<K: HorizontalKey>(self, key: &K) -> K {
        if self.is_rtl() {
            key.reversed_horizontal()
        } else {
            key.clone()
        }
    }

    /// Map logical Local geometry into physical Visual geometry once.
    /// Text and artwork orientation is unaffected; only placement is reflected.
    pub fn visual(
        self,
        bounds: crate::space::Rect<crate::space::Local>,
        rect: crate::space::Rect<crate::space::Local>,
    ) -> crate::space::Rect<crate::space::Visual> {
        let x = self.visual_left(
            bounds.origin.x,
            bounds.size.width,
            rect.origin.x,
            rect.size.width,
        );
        crate::space::Rect::new(x, rect.origin.y, rect.size.width, rect.size.height)
    }

    fn visual_left(self, origin: f32, extent: f32, x: f32, width: f32) -> f32 {
        if !self.is_rtl() {
            return x;
        }
        origin + (extent - width - (x - origin))
    }

    /// Orient a popup's proposed placement inside its native Window anchor.
    /// Unlike widget artwork this is already a native placement, and unlike
    /// scrolled Content it has no viewport offset to recover. Only its numeric
    /// x coordinate changes; both inputs and the result remain in the same
    /// receiving window. Popup anchor resolution is the production consumer.
    ///
    /// ```compile_fail
    /// use openapp_geo::{LayoutDirection, space::{Local, Rect}};
    /// let local = Rect::<Local>::new(0.0, 0.0, 80.0, 20.0);
    /// LayoutDirection::Rtl.anchor_window(local, local);
    /// ```
    pub fn anchor_window(
        self,
        anchor: crate::space::Rect<crate::space::Window>,
        mut popup: crate::space::Rect<crate::space::Window>,
    ) -> crate::space::Rect<crate::space::Window> {
        popup.origin.x = self.visual_left(
            anchor.origin.x,
            anchor.size.width,
            popup.origin.x,
            popup.size.width,
        );
        popup
    }

    /// `true` when this is a right-to-left base direction
    /// ([`LayoutDirection::Rtl`]).
    ///
    /// A residual [`LayoutDirection::Auto`] reaching geo behaves as the
    /// conservative [`Ltr`] default (the `App` layer resolves `Auto` to a
    /// concrete direction upstream of geo), so `Auto.is_rtl() == false`. This
    /// is the additive accessor the
    /// direction-sensitive icon mirror reads at the breadcrumb / disclosure /
    /// tree chevron paint sites to decide whether to flip the glyph box.
    ///
    /// [`Ltr`]: LayoutDirection::Ltr
    #[inline]
    pub fn is_rtl(&self) -> bool {
        matches!(self, LayoutDirection::Rtl)
    }
}

impl Default for LayoutDirection {
    /// The conservative default is [`LayoutDirection::Ltr`].
    #[inline]
    fn default() -> Self {
        LayoutDirection::Ltr
    }
}

/// The owned (or `'static`-borrowed), normalized representation backing a
/// [`Locale`].
///
/// A single canonical BCP-47 **string** (Q4: one representation). The tag is a
/// [`Cow<'static, str>`] so the `const` constructors can store a `&'static str`
/// in `const` context (no allocation), while a runtime [`FromStr`] parse stores
/// an owned `String`. No third-party small-string crate is embedded — geo's
/// zero-dep invariant holds. The cached subtag boundaries let the accessors
/// return `&str` slices without re-parsing.
///
/// [`Cow<'static, str>`]: std::borrow::Cow
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LocaleRepr {
    /// The full canonical BCP-47 tag (e.g. `"sr-Cyrl-RS"`).
    tag: Cow<'static, str>,
    /// Byte length of the language subtag within `tag` (always `> 0`).
    lang_len: usize,
    /// Byte range of the script subtag within `tag`, if present.
    script: Option<(usize, usize)>,
    /// Byte range of the region subtag within `tag`, if present.
    region: Option<(usize, usize)>,
}

/// A std-only, canonicalizing BCP-47 locale carrier.
///
/// Constructed via [`FromStr`] (`"en-US".parse::<Locale>()`) or the `const`
/// constructors ([`Locale::EN_US`], [`Locale::FR`], …). The `FromStr` path
/// performs RFC 5646 syntactic canonicalization (language lowercase, script
/// Titlecase, region UPPERCASE) and rejects malformed tags with
/// [`ParseLocaleError`]. Accessors return cached subtag slices; [`Display`]
/// round-trips byte-identically to [`Locale::as_bcp47`].
///
/// [`Display`]: fmt::Display
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Locale(LocaleRepr);

impl Locale {
    /// English (United States) — `"en-US"`. The framework default.
    pub const EN_US: Locale = Locale(LocaleRepr {
        tag: Cow::Borrowed("en-US"),
        lang_len: 2,
        script: None,
        region: Some((3, 5)),
    });
    /// French — `"fr"`.
    pub const FR: Locale = Locale(LocaleRepr {
        tag: Cow::Borrowed("fr"),
        lang_len: 2,
        script: None,
        region: None,
    });
    /// German — `"de"`.
    pub const DE: Locale = Locale(LocaleRepr {
        tag: Cow::Borrowed("de"),
        lang_len: 2,
        script: None,
        region: None,
    });
    /// Japanese — `"ja"`.
    pub const JA: Locale = Locale(LocaleRepr {
        tag: Cow::Borrowed("ja"),
        lang_len: 2,
        script: None,
        region: None,
    });
    /// Arabic — `"ar"`.
    pub const AR: Locale = Locale(LocaleRepr {
        tag: Cow::Borrowed("ar"),
        lang_len: 2,
        script: None,
        region: None,
    });

    /// Construct a [`Locale`] from a BCP-47 tag, falling back to
    /// [`Locale::EN_US`] on a malformed tag.
    ///
    /// The ergonomic, **infallible** constructor over the fallible
    /// [`FromStr`] path (`"en-US".parse::<Locale>()`): it runs the SAME std-only
    /// RFC 5646 syntactic canonicalization, but a tag that [`FromStr`] rejects
    /// degrades to the framework-default [`Locale::EN_US`] rather than surfacing
    /// a [`ParseLocaleError`]. This is the carrier's "I have a string, give me a
    /// locale, never make me handle an error here" entry point. Validation is
    /// syntactic only: a well-formed tag for a language no catalog serves is a
    /// valid `Locale`, and setting it as the active locale accepts it as is;
    /// which translations and formats it gets is decided by negotiation against
    /// the available catalogs.
    ///
    /// `from_bcp47("fr-FR") == "fr-FR".parse::<Locale>().unwrap()`;
    /// `from_bcp47("") == Locale::EN_US`.
    #[inline]
    pub fn from_bcp47(tag: &str) -> Locale {
        tag.parse().unwrap_or(Locale::EN_US)
    }

    /// The full canonical BCP-47 tag (e.g. `"en-US"`, `"sr-Cyrl-RS"`).
    #[inline]
    pub fn as_bcp47(&self) -> &str {
        &self.0.tag
    }

    /// The lowercase language subtag (e.g. `"en"`, `"sr"`). Always non-empty.
    #[inline]
    pub fn language(&self) -> &str {
        &self.0.tag[..self.0.lang_len]
    }

    /// The Titlecase script subtag (e.g. `"Cyrl"`), or `""` when absent.
    #[inline]
    pub fn script(&self) -> &str {
        match self.0.script {
            Some((start, end)) => &self.0.tag[start..end],
            None => "",
        }
    }

    /// The UPPERCASE region subtag (e.g. `"US"`, `"RS"`), or `""` when absent.
    #[inline]
    pub fn region(&self) -> &str {
        match self.0.region {
            Some((start, end)) => &self.0.tag[start..end],
            None => "",
        }
    }
}

impl Default for Locale {
    /// The default locale is [`Locale::EN_US`] (`"en-US"`).
    #[inline]
    fn default() -> Self {
        Locale::EN_US
    }
}

impl fmt::Display for Locale {
    /// Writes the canonical tag byte-for-byte (identical to [`Locale::as_bcp47`]).
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_bcp47())
    }
}

/// The error returned when a string is not a well-formed BCP-47 language tag.
///
/// `FromStr` is a strict RFC 5646 syntactic parser — empty input, a
/// privateuse-only `"x-"` fragment, an over-long primary language subtag, and
/// any subtag whose shape violates the grammar all yield this error rather than
/// a lenient best-effort tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseLocaleError {
    /// A short human-readable reason the tag was rejected.
    reason: &'static str,
}

impl ParseLocaleError {
    #[inline]
    const fn new(reason: &'static str) -> Self {
        ParseLocaleError { reason }
    }
}

impl fmt::Display for ParseLocaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid BCP-47 locale tag: {}", self.reason)
    }
}

impl std::error::Error for ParseLocaleError {}

/// Classification of one (non-primary) BCP-47 subtag by its shape, used to drive
/// the per-kind case fold during canonicalization. The primary language subtag
/// is canonicalized directly in [`Locale::from_str`] and never classified here.
enum SubtagKind {
    /// 4 ALPHA — a script subtag (Titlecased).
    Script,
    /// 2 ALPHA — a region subtag (UPPERCASED).
    Region,
    /// 3 DIGIT — a UN M.49 region code (kept verbatim; digits have no case).
    RegionNumeric,
    /// Anything well-formed that is not the above (variants, extensions,
    /// privateuse payloads) — lowercased, the BCP-47 default for the remainder.
    Other,
}

impl FromStr for Locale {
    type Err = ParseLocaleError;

    /// Parse + syntactically canonicalize a BCP-47 tag.
    ///
    /// Splits on `-`, classifies each subtag by its ABNF shape, applies the
    /// per-kind case fold (language lowercase / script Titlecase / region
    /// UPPERCASE), and rejects malformed input with [`ParseLocaleError`]. This
    /// is std-only syntactic canonicalization, NOT semantic validation (see the
    /// module docs).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.is_empty() {
            return Err(ParseLocaleError::new("empty string"));
        }

        let mut subtags = s.split('-');

        // --- Primary language subtag (mandatory) -----------------------------
        let lang = subtags
            .next()
            .ok_or_else(|| ParseLocaleError::new("missing language subtag"))?;
        // A leading `x` (privateuse singleton) or any empty primary subtag means
        // there is no language: `"x-..."` and `""`/`"-en"` are malformed here.
        if lang.is_empty() {
            return Err(ParseLocaleError::new("empty language subtag"));
        }
        if lang.len() == 1 {
            // A single-char primary subtag is a singleton (privateuse `x` or an
            // extension) with no preceding language — not a valid language tag.
            return Err(ParseLocaleError::new(
                "tag must begin with a language subtag, not a singleton",
            ));
        }
        // Primary language: 2*3ALPHA (shortest ISO 639) or 4ALPHA (reserved) or
        // 5*8ALPHA (registered). Anything outside 2..=8 ALPHA is malformed — in
        // particular a 9-char primary subtag exceeds the 1*8ALPHA rule.
        if lang.len() > 8 || !lang.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Err(ParseLocaleError::new(
                "language subtag must be 2-8 ASCII letters",
            ));
        }

        let mut out = lang.to_ascii_lowercase();
        let lang_len = out.len();
        let mut script_range: Option<(usize, usize)> = None;
        let mut region_range: Option<(usize, usize)> = None;

        // --- Remaining subtags ----------------------------------------------
        // Once a singleton (`u`, `t`, `x`, …) opens an extension / privateuse
        // section, EVERY following subtag is an extension body — lowercased per
        // RFC 5646 and never re-classified as a script/region (so `de-DE-u-ca-
        // gregory` canonicalizes with `ca` lowercase, not as an UPPERCASE region).
        let mut in_extension = false;
        for subtag in subtags {
            if subtag.is_empty() {
                return Err(ParseLocaleError::new("empty subtag (stray `-`)"));
            }

            if in_extension {
                // Extension body: well-formedness only (1-8 alphanumerics, or a
                // nested singleton opening another extension), always lowercased.
                if subtag.len() > 8 || !subtag.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return Err(ParseLocaleError::new(
                        "extension subtag must be 1-8 ASCII alphanumerics",
                    ));
                }
                out.push('-');
                out.push_str(&subtag.to_ascii_lowercase());
                continue;
            }

            let kind = classify_subtag(subtag)?;
            let (canon, kind) = canonicalize_subtag(subtag, kind);

            out.push('-');
            let start = out.len();
            out.push_str(&canon);
            let end = out.len();

            match kind {
                // RFC 5646 `langtag` ABNF: at most ONE script, at most ONE
                // region, script strictly BEFORE region. A violating subtag is
                // REJECTED, never silently carried: recording only the first
                // occurrence while keeping the extra in the canonical tag made
                // `as_bcp47()` and the typed accessors describe two different
                // locales with no error anywhere (redx_advgeo_locale l1-l4).
                // The shapes are unambiguous — a 4-ALPHA subtag can never be a
                // variant (those are 5-8 alnum, or DIGIT+3alnum), and 2-ALPHA /
                // 3-DIGIT can never be variants either — so rejection cannot
                // misfire on a legal variant.
                SubtagKind::Script => {
                    if script_range.is_some() {
                        return Err(ParseLocaleError::new("duplicate script subtag"));
                    }
                    if region_range.is_some() {
                        return Err(ParseLocaleError::new(
                            "script subtag after region — RFC 5646 orders script before region",
                        ));
                    }
                    script_range = Some((start, end));
                }
                SubtagKind::Region | SubtagKind::RegionNumeric => {
                    if region_range.is_some() {
                        return Err(ParseLocaleError::new("duplicate region subtag"));
                    }
                    region_range = Some((start, end));
                }
                SubtagKind::Other if subtag.len() == 1 => {
                    // A singleton opens the extension / privateuse section.
                    in_extension = true;
                }
                SubtagKind::Other => {}
            }
        }

        Ok(Locale(LocaleRepr {
            tag: Cow::Owned(out),
            lang_len,
            script: script_range,
            region: region_range,
        }))
    }
}

/// Classify a (non-primary) subtag by its ABNF shape, rejecting malformed shapes.
fn classify_subtag(subtag: &str) -> Result<SubtagKind, ParseLocaleError> {
    let len = subtag.len();
    let all_alpha = subtag.bytes().all(|b| b.is_ascii_alphabetic());
    let all_digit = subtag.bytes().all(|b| b.is_ascii_digit());
    let all_alnum = subtag.bytes().all(|b| b.is_ascii_alphanumeric());

    if len == 1 {
        // A singleton (`x`, or an extension marker) — well-formed; its payload
        // subtags follow and are treated as `Other`.
        if all_alnum {
            return Ok(SubtagKind::Other);
        }
        return Err(ParseLocaleError::new("malformed singleton subtag"));
    }

    if len == 4 && all_alpha {
        return Ok(SubtagKind::Script);
    }
    if len == 2 && all_alpha {
        return Ok(SubtagKind::Region);
    }
    if len == 3 && all_digit {
        return Ok(SubtagKind::RegionNumeric);
    }
    // Variants / extension payloads / privateuse payloads: 1*8 alphanum
    // (variants are 5*8alphanum or 4 starting with a digit, but for syntactic
    // well-formedness 1*8 alphanum is the permissive remainder).
    if (1..=8).contains(&len) && all_alnum {
        return Ok(SubtagKind::Other);
    }
    Err(ParseLocaleError::new(
        "subtag must be 1-8 ASCII alphanumerics",
    ))
}

/// Apply the per-kind case fold to a subtag, returning the canonical form.
fn canonicalize_subtag(subtag: &str, kind: SubtagKind) -> (String, SubtagKind) {
    let canon = match kind {
        SubtagKind::Script => titlecase(subtag),
        SubtagKind::Region => subtag.to_ascii_uppercase(),
        SubtagKind::RegionNumeric => subtag.to_string(),
        SubtagKind::Other => subtag.to_ascii_lowercase(),
    };
    (canon, kind)
}

/// Titlecase an ASCII subtag: first byte uppercase, the rest lowercase
/// (`"cyrl"` → `"Cyrl"`). Used for script subtags per RFC 5646. The caller
/// guarantees `s` is non-empty ASCII (a 4-ALPHA script subtag).
fn titlecase(s: &str) -> String {
    let mut out = s.to_ascii_lowercase();
    if let Some(first) = out.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    out
}

#[cfg(test)]
mod typed_visual_controls {
    use super::LayoutDirection;
    use crate::space::{Local, Rect};
    #[test]
    fn typed_visual_keeps_exact_reflection_arithmetic_and_unclamped_extents() {
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Auto,
        ] {
            for (origin, extent, x, width) in [
                (0.0, 0.0, -0.0, 0.0),
                (-17.25, 93.75, 4.5, 21.0),
                (1.0e6, 51.0, 1.0e6 + 13.0, 7.0),
                (-3.0, 5.0, 12.0, 19.0),
            ] {
                let bounds = Rect::<Local>::new(origin, 8.0, extent, 41.0);
                let logical = Rect::<Local>::new(x, -9.0, width, 12.0);
                let actual = direction.visual(bounds, logical);
                let expected = if direction.is_rtl() {
                    origin + (extent - width - (x - origin))
                } else {
                    x
                };
                assert_eq!(actual.origin.x.to_bits(), expected.to_bits());
                assert_eq!(actual.origin.y.to_bits(), logical.origin.y.to_bits());
                assert_eq!(actual.size, logical.size);
            }
        }
    }
}

#[cfg(test)]
mod content_orientation_controls {
    use super::LayoutDirection;
    use crate::space::{Content, Rect};
    #[test]
    fn content_inverse_and_vector_offsets_preserve_scalar_order() {
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Auto,
        ] {
            for origin in [-0.0, 0.0, 17.25, 1_000_000.25] {
                for (extent, x, width) in
                    [(600.0, 410.0, 40.0), (101.25, 7.5, 11.25), (0.0, -0.0, 0.0)]
                {
                    let expected = if direction.is_rtl() {
                        origin + (extent - width - (x - origin))
                    } else {
                        x
                    };
                    let actual = direction.logical_content(
                        Rect::<Content>::new(origin, 3.0, extent, 100.0),
                        Rect::<Content>::new(x, 7.0, width, 9.0),
                    );
                    assert_eq!(actual.origin.x.to_bits(), expected.to_bits());
                    assert_eq!(
                        (actual.origin.y, actual.size.width, actual.size.height),
                        (7.0, width, 9.0)
                    );
                }
            }
            for (range, offset) in [(600.0, 250.0), (0.0, 0.0), (0.0, -0.0), (-20.5, 4.25)] {
                let expected = if direction.is_rtl() {
                    0.0 + (range - 0.0 - (offset - 0.0))
                } else {
                    offset
                };
                assert_eq!(
                    direction.leading_offset(range, offset).to_bits(),
                    expected.to_bits()
                );
            }
        }
    }
}

#[cfg(test)]
mod native_anchor_orientation_controls {
    use super::LayoutDirection;
    use crate::space::{Rect, Window};
    #[test]
    fn native_anchor_keeps_exact_scalar_order_and_other_axes() {
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Auto,
        ] {
            for origin in [-0.0, 0.0, 17.25, 1_000_000.25] {
                for (extent, x, width) in [(0.0, origin, 80.0), (125.5, origin + 4.25, 83.5)] {
                    let expected = if direction.is_rtl() {
                        origin + (extent - width - (x - origin))
                    } else {
                        x
                    };
                    let actual = direction.anchor_window(
                        Rect::<Window>::new(origin, 20.0, extent, 30.0),
                        Rect::<Window>::new(x, 53.0, width, 90.0),
                    );
                    assert_eq!(actual.origin.x.to_bits(), expected.to_bits());
                    assert_eq!(
                        (actual.origin.y, actual.size.width, actual.size.height),
                        (53.0, width, 90.0)
                    );
                }
            }
        }
    }
}
