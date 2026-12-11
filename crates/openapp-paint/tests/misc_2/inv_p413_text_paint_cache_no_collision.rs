//! **Phase 4.13 invariant T-INV-CACHE-KEY** — the painted-paragraph
//! cache key has NO ghost-collision across distinct rendering inputs.
//!
//! THE PROPERTY (pure key algebra, host-independent — no skia, no
//! surface, no font): two [`PaintCacheKey`]s built from rendering-input
//! tuples that differ in EXACTLY ONE of
//!
//!   { text, font_family, font_size, color, max_width, weight, style, align }
//!
//! must compare `!=` (and, since `Eq`/`Hash` are derived from the inner
//! tuple, must therefore land in DISTINCT cache slots). If two distinct
//! paragraphs mapped to the same key, the per-window LRU
//! (`SkiaPainter::draw_paragraph_cached`) would serve whichever was
//! inserted first — a ghost-collision rendering the wrong glyphs.
//!
//! SEAM (the key algebra under test): `openapp_paint::PaintCacheKey`
//! (`cache.rs:118`):
//!   - `PaintCacheKey::new(text, font_family, font_size, color_rgba_u32,
//!     max_width)` — the 5-tuple constructor (`cache.rs:140`);
//!   - `.with_typography(weight_centiweight, style_discriminant)` — the
//!     P1.8.1 SA27 builder (`cache.rs:231`);
//!   - `.with_align(align_discriminant)` — the P4.13 builder
//!     (`cache.rs:257`).
//!   `PaintCacheKey` derives `PartialEq + Eq + Hash` over its private
//!   inner `ParagraphKey` 5-tuple+ (`cache.rs:118 / 276`).
//!
//! # The align sub-property is the P4.13 oracle-diff signal
//!
//! The `align` discriminant is the field this invariant exists to pin.
//! **Pre-P4.13** (origin/main) the key had NO align discriminant: a
//! `Center` paragraph and a `Start` paragraph at the SAME
//! `(text, family, size, color, max_width, weight, style)` produced
//! BIT-IDENTICAL keys → a ghost-collision. The shipped fix (cache.rs:257
//! `with_align`, atomic with `Text::paint`'s finite-box align honouring,
//! 841f79ad) fences them apart. On `phase4.13` this invariant is GREEN;
//! on `origin/main` the `keys_differ_when_align_differs` arm is an honest
//! RED-real-gap. We are benchmarked on `phase4.13` (design OQ2).
//!
//! # NON-VACUITY (band-aid-immune, not a tautology)
//!
//! - A POSITIVE anchor asserts the converse: two keys built from the
//!   IDENTICAL tuple (including identical builder stamps) compare `==`
//!   and hash-equal. Without this anchor, a degenerate `PaintCacheKey`
//!   that made EVERYTHING `!=` (e.g. an unconditional unique nonce) would
//!   pass the difference law vacuously; the anchor rejects it.
//! - The differing-field generators are constructed so the changed field
//!   is GENUINELY distinct AFTER the documented centipx encoding
//!   (font_size / max_width ×100 truncated to u32): font sizes are whole
//!   logical px ≥ 1px apart, widths are whole px ≥ 1px apart, so two
//!   "different" sizes can never collapse to the same `_centipx` bucket
//!   and produce a SPURIOUS RED. The text / family / color / weight /
//!   style / align generators pick provably-distinct values directly.
//! - The inputs exercise REALISTIC, VARYING text: short single words AND
//!   long multi-word strings (the content that, in the widget, wraps to
//!   multiple lines at a finite `max_width`) at varying finite widths
//!   INCLUDING the `f32::INFINITY` single-line sentinel — so the key
//!   algebra is pinned across exactly the (text, width) regime the
//!   wrapping paint path drives.
//!
//! Pure key algebra needs no host; this binary compiles + runs on any
//! platform (no `skia` feature gate).

#![forbid(unsafe_code)]

use openapp_paint::PaintCacheKey;
use proptest::prelude::*;

const CASES: u32 = 32;

// ── Rendering-input tuple (the cache key's full distinguishing state) ──

/// Optional typography stamp: `None` (no `.with_typography`) vs
/// `Some((weight, style))`. Modelled as an `Option` so the generator can
/// also vary "stamped vs not" — a pre-typography key and a stamped key
/// with non-default `(weight, style)` MUST differ (the `with_typography`
/// doctest contract).
type TypographyStamp = Option<(u16, u8)>;

/// Optional align stamp: `None` (Start fast path, no `.with_align`) vs
/// `Some(discriminant)` (Center=1 / End=2 / Justify=3). The P4.13 builder.
type AlignStamp = Option<u8>;

/// The full rendering-input tuple a `PaintCacheKey` is built from.
#[derive(Clone, Debug, PartialEq)]
struct KeySpec {
    text: String,
    font_family: String,
    /// Whole logical px (so two distinct sizes are ≥ 1px = 100 centipx
    /// apart and can never collapse to the same `font_size_centipx`).
    font_size: f32,
    color_rgba_u32: u32,
    /// Whole logical px OR the `f32::INFINITY` single-line sentinel.
    max_width: f32,
    typography: TypographyStamp,
    align: AlignStamp,
}

impl KeySpec {
    /// Build the actual `PaintCacheKey` from this spec, applying the
    /// builder stamps in the canonical order the widget paint path uses
    /// (`.new(..).with_typography(..)?.with_align(..)?`).
    fn key(&self) -> PaintCacheKey {
        let mut k = PaintCacheKey::new(
            self.text.clone(),
            self.font_family.clone(),
            self.font_size,
            self.color_rgba_u32,
            self.max_width,
        );
        if let Some((w, s)) = self.typography {
            k = k.with_typography(w, s);
        }
        if let Some(a) = self.align {
            k = k.with_align(a);
        }
        k
    }
}

// ── Generators: each field provably distinct after the key encoding ────

/// Short single words AND long multi-word strings (the content that
/// WRAPS to multiple lines at a finite `max_width` in the widget paint
/// path) — the comprehensive-coverage mandate at the key-algebra level.
const TEXTS: &[&str] = &[
    "ok",
    "Save",
    "Hello",
    "the quick brown fox jumps over the lazy dog",
    "wrapping multi word body content that reflows across several lines",
    "alpha bravo charlie delta echo foxtrot golf hotel india juliet",
];

const FAMILIES: &[&str] = &["Helvetica", "SF Pro", "Inter", "Menlo"];

fn key_spec_strategy() -> impl Strategy<Value = KeySpec> {
    (
        prop::sample::select(TEXTS),
        prop::sample::select(FAMILIES),
        // Whole-px sizes 8..=48 → distinct ⇒ ≥ 100 centipx apart.
        8i32..=48,
        any::<u32>(),
        // Finite whole-px widths 40..=800 OR the INFINITY sentinel.
        prop_oneof![
            5 => (40i32..=800).prop_map(|w| w as f32),
            1 => Just(f32::INFINITY),
        ],
        // Typography stamp: None, or Some((weight, style)).
        prop_oneof![
            1 => Just(None),
            2 => (prop::sample::select(vec![100u16, 400, 700, 900]),
                  prop::sample::select(vec![0u8, 1]))
                 .prop_map(Some),
        ],
        // Align stamp: None (Start), or Some(1/2/3).
        prop_oneof![
            1 => Just(None),
            2 => prop::sample::select(vec![1u8, 2, 3]).prop_map(Some),
        ],
    )
        .prop_map(|(text, family, sz, color, w, typography, align)| KeySpec {
            text: text.to_string(),
            font_family: family.to_string(),
            font_size: sz as f32,
            color_rgba_u32: color,
            max_width: w,
            typography,
            align,
        })
}

/// Hash a key to a `u64` so the difference law can also assert the
/// DERIVED `Hash` (not just `PartialEq`) lands them in distinct buckets —
/// the cache hashes the inner tuple, so a `!=` that nonetheless hash-
/// collided every time would still ghost-collide the LRU. (Distinct keys
/// CAN legitimately share a 64-bit hash by the pigeonhole principle; we
/// only assert `!=` on the keys, and use the hash for the equality
/// anchor where equal keys MUST hash-equal.)
fn hash_of(k: &PaintCacheKey) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    h.finish()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// POSITIVE anchor (anti-vacuity): a key built TWICE from the
    /// identical spec compares `==` AND hashes equal. Rejects a
    /// degenerate "everything-distinct" key that would pass the
    /// difference law for free.
    #[test]
    fn identical_spec_yields_equal_and_hash_equal_keys(spec in key_spec_strategy()) {
        let a = spec.key();
        let b = spec.key();
        prop_assert_eq!(&a, &b,
            "PaintCacheKey built twice from the IDENTICAL rendering tuple \
             must compare == (cache-slot identity). spec = {:?}", spec);
        prop_assert_eq!(hash_of(&a), hash_of(&b),
            "equal PaintCacheKeys must hash-equal (derived Hash over the \
             inner tuple). spec = {:?}", spec);
    }

    /// text differs ⇒ keys differ.
    #[test]
    fn keys_differ_when_text_differs(base in key_spec_strategy()) {
        // Pick a DIFFERENT text from the base.
        let other_text = TEXTS.iter().find(|t| **t != base.text)
            .expect("TEXTS has >= 2 entries");
        let mut other = base.clone();
        other.text = other_text.to_string();
        prop_assert_ne!(base.key(), other.key(),
            "distinct text must produce distinct cache keys. \
             base.text = {:?}, other.text = {:?}", base.text, other.text);
    }

    /// font_family differs ⇒ keys differ.
    #[test]
    fn keys_differ_when_family_differs(base in key_spec_strategy()) {
        let other_family = FAMILIES.iter().find(|f| **f != base.font_family)
            .expect("FAMILIES has >= 2 entries");
        let mut other = base.clone();
        other.font_family = other_family.to_string();
        prop_assert_ne!(base.key(), other.key(),
            "distinct font_family must produce distinct cache keys. \
             base = {:?}, other = {:?}", base.font_family, other.font_family);
    }

    /// font_size differs ⇒ keys differ. Sizes are whole px (≥ 100 centipx
    /// apart) so the change survives the centipx truncation.
    #[test]
    fn keys_differ_when_font_size_differs(base in key_spec_strategy(), bump in 1i32..=20) {
        let mut other = base.clone();
        // Move ≥ 1px away (and clamp into range), guaranteed distinct bucket.
        other.font_size = if base.font_size + bump as f32 <= 48.0 {
            base.font_size + bump as f32
        } else {
            base.font_size - bump as f32
        };
        prop_assume!((other.font_size - base.font_size).abs() >= 1.0);
        prop_assert_ne!(base.key(), other.key(),
            "distinct font_size (>= 1px apart) must produce distinct cache \
             keys. base = {}, other = {}", base.font_size, other.font_size);
    }

    /// color differs ⇒ keys differ.
    #[test]
    fn keys_differ_when_color_differs(base in key_spec_strategy(), xor in 1u32..=u32::MAX) {
        let mut other = base.clone();
        other.color_rgba_u32 = base.color_rgba_u32 ^ xor; // guaranteed != base
        prop_assert_ne!(base.key(), other.key(),
            "distinct color must produce distinct cache keys. \
             base = {:#010x}, other = {:#010x}",
            base.color_rgba_u32, other.color_rgba_u32);
    }

    /// max_width differs ⇒ keys differ. Crucially includes the
    /// finite↔INFINITY transition (the single-line sentinel `u32::MAX`
    /// vs a finite width must be distinct — the wrap-vs-no-wrap split).
    #[test]
    fn keys_differ_when_max_width_differs(base in key_spec_strategy(), bump in 1i32..=200) {
        let mut other = base.clone();
        other.max_width = if base.max_width.is_infinite() {
            // INFINITY → a finite width (the wrap boundary).
            400.0
        } else if base.max_width + bump as f32 <= 800.0 {
            base.max_width + bump as f32
        } else {
            base.max_width - bump as f32
        };
        // Distinct after encoding: either inf↔finite, or ≥ 1px apart.
        prop_assume!(
            base.max_width.is_infinite() != other.max_width.is_infinite()
                || (other.max_width - base.max_width).abs() >= 1.0
        );
        prop_assert_ne!(base.key(), other.key(),
            "distinct max_width (incl. finite↔INFINITY) must produce \
             distinct cache keys. base = {}, other = {}",
            base.max_width, other.max_width);
    }

    /// typography differs ⇒ keys differ. Covers the pre-`with_typography`
    /// (None) ↔ stamped transition AND weight/style value changes.
    #[test]
    fn keys_differ_when_typography_differs(base in key_spec_strategy()) {
        // Construct an UNAMBIGUOUSLY different typography stamp.
        let other_typ: TypographyStamp = match base.typography {
            // Unstamped → a non-default stamp (the doctest's regular↔bold law).
            None => Some((700, 1)),
            // Stamped → flip BOTH weight and style to provably-different values.
            Some((w, s)) => Some((if w == 700 { 400 } else { 700 },
                                  if s == 1 { 0 } else { 1 })),
        };
        let mut other = base.clone();
        other.typography = other_typ;
        prop_assert_ne!(base.key(), other.key(),
            "distinct typography stamp must produce distinct cache keys \
             (bold/italic must not ghost-collide with regular). \
             base = {:?}, other = {:?}", base.typography, other.typography);
    }

    /// align differs ⇒ keys differ. **THE P4.13 oracle-diff arm.** On
    /// origin/main (no align discriminant) this is RED — a Center
    /// paragraph ghost-collides with a Start one. On phase4.13 it is
    /// GREEN via `with_align`. Covers BOTH the Start(None)↔Center/End/
    /// Justify(Some) transition AND distinct non-Start discriminants.
    #[test]
    fn keys_differ_when_align_differs(base in key_spec_strategy()) {
        // Build an UNAMBIGUOUSLY different align stamp.
        let other_align: AlignStamp = match base.align {
            // Start fast path (None) → Center (the headline collision pair).
            None => Some(1),
            // Center/End/Justify → a different non-Start discriminant
            // (rotate within {1,2,3}).
            Some(a) => Some(if a == 3 { 1 } else { a + 1 }),
        };
        let mut other = base.clone();
        other.align = other_align;
        prop_assert_ne!(base.key(), other.key(),
            "distinct text-align must produce distinct cache keys — the \
             P4.13 ghost-collision fence. A Start and a Center paragraph at \
             the SAME (text, family, size, color, max_width, weight, style) \
             must NOT collide. base.align = {:?}, other.align = {:?}",
            base.align, other.align);
    }
}

// ── Deterministic static witnesses (re-executable by hand) ─────────────

/// The headline P4.13 collision pair, pinned as a fixed case: a Center
/// paragraph and a Start paragraph identical in every other input must
/// produce DISTINCT keys. On origin/main (no align discriminant) this
/// assertion is RED; on phase4.13 it is GREEN.
#[test]
fn static_center_vs_start_distinct_keys() {
    let start = PaintCacheKey::new(
        "Hello".to_string(),
        "Helvetica".to_string(),
        14.0,
        0xFF00_00FF,
        320.0,
    ); // Start fast path → no .with_align (align_discriminant None).
    let center = PaintCacheKey::new(
        "Hello".to_string(),
        "Helvetica".to_string(),
        14.0,
        0xFF00_00FF,
        320.0,
    )
    .with_align(1); // Center.
    assert_ne!(
        start, center,
        "T-INV-CACHE-KEY (P4.13 align fence): a Center paragraph must NOT \
         ghost-collide with a Start paragraph at the same (text, family, \
         size, color, max_width). On origin/main this is RED (no align \
         discriminant); on phase4.13 GREEN via with_align."
    );
}

/// Anti-vacuity static anchor: two keys from the IDENTICAL inputs +
/// identical builder stamps MUST be equal (and hash-equal). Proves the
/// key is not a degenerate everything-distinct nonce.
#[test]
fn static_identical_inputs_equal_keys() {
    let mk = || {
        PaintCacheKey::new(
            "Save All".to_string(),
            "Inter".to_string(),
            18.0,
            0x1234_5678,
            f32::INFINITY,
        )
        .with_typography(700, 1)
        .with_align(2)
    };
    let a = mk();
    let b = mk();
    assert_eq!(a, b, "identical inputs must yield equal keys");
    assert_eq!(
        hash_of(&a),
        hash_of(&b),
        "equal keys must hash-equal (cache-slot identity)"
    );
}
