//! **Phase 6 hardening — trait / data surfaces (`trait_surfaces` module).**
//!
//! Exhaustive behavioral + type-level + source-presence hardening for the
//! Phase 6 rich-text trait/data LEAVES:
//!
//!   * [`openapp_text::RichStyle`]            (`src/rich_style.rs`, D2b/D9)
//!   * [`openapp_text::StyledTextModel`]      (`src/styled_model.rs`, §9.10, D1)
//!   * [`openapp_text::BoundaryInsertionStyle`]  (`src/styled_model.rs`, §9.10)
//!   * [`openapp_text::DynStyledTextModel`]   (`src/styled_model.rs`, §9.10 escape hatch)
//!   * [`openapp_text::NoBlock`] / [`openapp_text::NoBlockRenderer`]  (`src/block.rs`, D7)
//!
//! The one `model_traits` defect (`runs_in` "framework sorts" — a custom impl
//! that yields runs out of document order must still lay out in byte order) is
//! the `styled_layout` item's deliverable: it is fixed at root in `layout.rs`
//! (clamp + `sort_by_key` + contiguous-cover sweep) and regression-tested with
//! band-aid-immune Skia geometry observables in
//! `harden_p6_styled_layout.rs` / `harden_p6_styled_layout_proptest.rs`.
//! This file adds the COMPLEMENTARY trait-leaf assertions: a SECOND-engine
//! CONTRACT check that the documented `runs_in` permission ("any order; the
//! framework sorts") holds at the layout boundary (so the contract is pinned
//! from BOTH the data-leaf and the layout sides), plus the exhaustive data-leaf
//! suites the `styled_layout`/`styled_string` items do not own.
//!
//! ── Observables (AP#15: every assertion is a real observable) ──────────────
//!  * RichStyle equality/clone drives a REAL coalescing DECISION through the
//!    shipped `StyledString` run list (post-op run count + per-byte style),
//!    not the bare `==` (the bare `==` is also pinned, but the load-bearing
//!    observable is "did two adjacent runs merge?").
//!  * BoundaryInsertionStyle variants resolve to the documented RUN STYLE read
//!    back as a real `RichStyle` value from the model.
//!  * DynStyledTextModel faithfulness compares the erased path's downcast
//!    payload + text against the static path on the SAME edit sequence.
//!  * NoBlock uninhabitedness is a compile-time type-level fact (a const fn
//!    that can only be written because the type has zero values).
//!  * The D1 BytePos guard is a comment-stripped source-presence check
//!    (AP#15 source-presence idiom) — no `StyledTextModel` method silently
//!    took a raw `usize` position.
//!
//! ── AP#18 revert-replay ────────────────────────────────────────────────────
//! Each behavioral assertion is constructed so that reverting the seam it pins
//! (drop a `RichStyle` field from `PartialEq`; collapse a `BoundaryInsertionStyle`
//! arm; break the `Dyn` delegation; remove the `runs_in` sort) re-REDs it. The
//! mutation-kill block at the bottom names each seam and the mutation it dies on.
//!
//! Registry: docs/build/phase6-RichText/INDEX.md

use openapp_paint::Color;
use openapp_paint::Paragraph as _; // brings `intrinsic_size` into scope on LaidOutParagraph
use openapp_text::{
    BoundaryInsertionStyle, BytePos, DynStyledTextModel, RichStyle, StyledString, StyledTextModel,
    TextLayoutEngine, TextModel, TextStyle,
};
use std::any::Any;
use std::ops::Range;

// ════════════════════════════════════════════════════════════════════════════
// SECTION 1 — RichStyle: PartialEq distinguishes EVERY D9 attribute, and the
// distinction drives the real run-coalescing decision (test_plan item #3).
// ════════════════════════════════════════════════════════════════════════════

/// Build every single-attribute perturbation of `RichStyle::default()` paired
/// with a human label. Each entry differs from default in EXACTLY one attribute,
/// so it is the minimal witness that `PartialEq` reads that attribute.
fn single_attr_perturbations() -> Vec<(&'static str, RichStyle)> {
    vec![
        ("bold", RichStyle::default().with_bold(true)),
        ("italic", RichStyle::default().with_italic(true)),
        ("underline", RichStyle::default().with_underline(true)),
        (
            "strikethrough",
            RichStyle::default().with_strikethrough(true),
        ),
        (
            "color",
            RichStyle::default().with_color(Some(Color::rgb(1, 2, 3))),
        ),
        (
            "link",
            RichStyle::default().with_link(Some("https://example.com".into())),
        ),
        (
            "shading",
            RichStyle::default().with_shading(Some(openapp_paint::Shading::new(
                openapp_paint::ShadingPattern::Solid,
                openapp_paint::ShadingColor::Color(Color::rgb(7, 8, 9)),
                openapp_paint::ShadingColor::Automatic,
            ))),
        ),
    ]
}

#[test]
fn partialeq_reads_every_attribute_and_is_total_over_the_six() {
    let base = RichStyle::default();
    let perturbations = single_attr_perturbations();

    // (a) Each single-attribute change makes the style UNEQUAL to default — so
    // PartialEq genuinely reads all six fields (a `PartialEq` that ignored a
    // field would tie that field's perturbation to `base`).
    for (label, p) in &perturbations {
        assert_ne!(
            base, *p,
            "RichStyle::default() must NOT equal a style that differs only in `{label}` — \
             PartialEq must read the `{label}` attribute (D9 / §9.10 run-merge)"
        );
    }

    // (b) Every PAIR of distinct-attribute perturbations is unequal too (the
    // six attributes are independently discriminated — no two collapse).
    for i in 0..perturbations.len() {
        for j in (i + 1)..perturbations.len() {
            let (li, pi) = &perturbations[i];
            let (lj, pj) = &perturbations[j];
            assert_ne!(
                *pi, *pj,
                "the `{li}`-only and `{lj}`-only perturbations must be unequal — \
                 the two attributes are discriminated independently"
            );
        }
    }

    // (c) Reflexivity / symmetry on a fully-populated style (PartialEq sanity).
    let full = RichStyle::default()
        .with_bold(true)
        .with_italic(true)
        .with_underline(true)
        .with_strikethrough(true)
        .with_color(Some(Color::rgb(10, 20, 30)))
        .with_link(Some("href".into()));
    assert_eq!(full, full.clone(), "PartialEq must be reflexive");
    let full2 = full.clone();
    // Symmetry: assert BOTH directions independently (clippy's nonminimal_bool
    // would fold `a == b && b == a` to `a == b`, defeating the symmetry intent —
    // so the two directions are separate asserts).
    assert!(full == full2, "PartialEq symmetric (forward)");
    assert!(full2 == full, "PartialEq symmetric (reverse)");
}

#[test]
fn distinct_link_targets_do_not_compare_equal_owned_string() {
    // The owned `Option<String>` link must participate in PartialEq by VALUE,
    // not by `Some`-ness: two `Some(..)` links with different targets differ;
    // identical targets are equal; `Some` vs `None` differs.
    let a = RichStyle::default().with_link(Some("a".into()));
    let b = RichStyle::default().with_link(Some("b".into()));
    let a2 = RichStyle::default().with_link(Some("a".into()));
    let none = RichStyle::default();
    assert_ne!(a, b, "different link targets must be unequal");
    assert_eq!(a, a2, "identical link targets must be equal");
    assert_ne!(a, none, "Some(link) vs None must be unequal");
}

#[test]
fn distinct_colors_do_not_compare_equal() {
    let red = RichStyle::default().with_color(Some(Color::rgb(255, 0, 0)));
    let blue = RichStyle::default().with_color(Some(Color::rgb(0, 0, 255)));
    let red2 = RichStyle::default().with_color(Some(Color::rgb(255, 0, 0)));
    assert_ne!(red, blue, "different colors must be unequal");
    assert_eq!(red, red2, "identical colors must be equal");
    assert_ne!(red, RichStyle::default(), "Some(color) vs None must differ");
}

/// The LOAD-BEARING observable: the equality DECISION drives whether two
/// adjacent same-text runs coalesce in the shipped `StyledString` run list.
/// Identical styles → one run; any single distinct attribute → two runs.
#[test]
fn equality_decision_drives_real_run_coalescing() {
    // Helper: lay out "AB" with style on 0..1 and `right` on 1..2, return the
    // observed run count through the SHIPPED runs_in iterator.
    fn run_count_for(left: RichStyle, right: RichStyle) -> usize {
        let mut m = StyledString::with_text("AB", RichStyle::default());
        m.set_style(BytePos(0)..BytePos(1), left);
        m.set_style(BytePos(1)..BytePos(2), right);
        m.runs_in(BytePos(0)..m.len()).count()
    }

    // Identical styles → the two runs MUST coalesce into one (PartialEq-equal).
    assert_eq!(
        run_count_for(RichStyle::default(), RichStyle::default()),
        1,
        "two adjacent runs with EQUAL style must coalesce to a single run"
    );

    // Every single-attribute difference → the two runs must NOT coalesce.
    for (label, perturbed) in single_attr_perturbations() {
        let n = run_count_for(RichStyle::default(), perturbed);
        assert_eq!(
            n, 2,
            "two adjacent runs differing only in `{label}` must NOT coalesce \
             (PartialEq distinguishes `{label}`); observed {n} runs"
        );
    }
}

/// Distinct links must NOT coalesce even though both runs are "a link" — the
/// run-merge contract compares the FULL owned `String`, not link-presence.
#[test]
fn distinct_links_do_not_coalesce_in_run_list() {
    let mut m = StyledString::with_text("AB", RichStyle::default());
    m.set_style(
        BytePos(0)..BytePos(1),
        RichStyle::default().with_link(Some("a".into())),
    );
    m.set_style(
        BytePos(1)..BytePos(2),
        RichStyle::default().with_link(Some("b".into())),
    );
    let runs: Vec<_> = m
        .runs_in(BytePos(0)..m.len())
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "runs with DIFFERENT link targets must not coalesce (owned-String equality); got {runs:?}"
    );
    // And same link DOES coalesce.
    let mut m2 = StyledString::with_text("AB", RichStyle::default());
    let link = RichStyle::default().with_link(Some("same".into()));
    m2.set_style(BytePos(0)..BytePos(1), link.clone());
    m2.set_style(BytePos(1)..BytePos(2), link);
    assert_eq!(
        m2.runs_in(BytePos(0)..m2.len()).count(),
        1,
        "runs with the SAME link target must coalesce"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 2 — RichStyle Default + Clone fidelity + the EXACT D9 attribute set.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn default_richstyle_is_all_attrs_off_default_color_no_link() {
    let d = RichStyle::default();
    assert!(!d.bold, "default bold must be off");
    assert!(!d.italic, "default italic must be off");
    assert!(!d.underline, "default underline must be off");
    assert!(!d.strikethrough, "default strikethrough must be off");
    assert!(
        d.color.is_none(),
        "default color must be None (inherit base)"
    );
    assert!(d.link.is_none(), "default link must be None (not a link)");
    assert!(
        d.shading.is_none(),
        "default shading inherits the source context"
    );
    // `plain()` is the documented const-friendly twin of `default()`.
    assert_eq!(
        d,
        RichStyle::plain(),
        "RichStyle::plain() must equal RichStyle::default() (the neutral style)"
    );
}

#[test]
fn clone_is_a_faithful_independent_copy() {
    // Clone must copy EVERY attribute (incl. the owned link String) and the
    // copy must be `==` the original but independently owned.
    let original = RichStyle::default()
        .with_bold(true)
        .with_italic(false)
        .with_underline(true)
        .with_strikethrough(false)
        .with_color(Some(Color::rgba(9, 8, 7, 200)))
        .with_link(Some("https://clone.test/path?q=1".into()));
    let cloned = original.clone();
    assert_eq!(
        cloned, original,
        "Clone must reproduce every attribute byte-for-byte"
    );
    // The link String is owned independently (deep, not shared) — mutating the
    // original's link does not affect the clone.
    let mut mutated = original.clone();
    mutated.link = Some("mutated".into());
    assert_eq!(
        cloned.link,
        Some("https://clone.test/path?q=1".into()),
        "the clone's owned link must be independent of a later mutation of a \
         sibling copy (deep Clone of the String)"
    );
    assert_ne!(mutated, cloned, "the mutated copy diverges from the clone");
}

/// All authored native attributes are representable through the original eleven
/// values, three language roles and kerning. The pin reads the field list of the
/// source definition and requires it to be EXACTLY this set, in order, so a new,
/// removed or renamed carrier field is a test failure.
///
/// `RichStyle` is `#[non_exhaustive]` (policy P1), so code outside openapp-text
/// can no longer pin the set with an exhaustive literal or a rest-free pattern;
/// the source read is the pin that survives that.
///
/// D9 v1 pinned "exactly six" and forbade per-run family/size; the
/// word-processor parity campaign KNOWINGLY revisits that decision (the
/// CoWriter port needs per-run family/size/highlight/super/subscript), so the
/// set now includes those eleven values plus language/kerning source and
/// the immutable portable defaults context. G282 adds an independent authored
/// shading channel; highlighting can hide it without deleting its source.
#[test]
fn richstyle_exhaustive_authored_typography_and_named_direct_metadata() {
    let body = rich_style_struct_body();
    let fields: Vec<&str> = body
        .split("pub ")
        .skip(1)
        .filter_map(|decl| decl.split(':').next().map(str::trim))
        .collect();
    assert_eq!(
        fields,
        [
            "named_style",
            "default_context",
            "direct",
            "bold",
            "italic",
            "underline",
            "strikethrough",
            "color",
            "link",
            "highlight",
            "shading",
            "superscript",
            "subscript",
            "font_family",
            "font_size",
            "languages",
            "kerning",
        ],
        "the RichStyle carrier field set changed:\n{body}"
    );
}

/// D9 (word-processor-parity revision, source-presence): font family + size
/// ARE now per-run OVERRIDE fields on `RichStyle` (`None` = inherit the base).
/// This inverts the D9-v1 negative pin — the CoWriter port's per-run
/// `RunStyle` requires them — while keeping the field NAMES stable so the fold
/// + normalizer target them by name.
#[test]
fn richstyle_carries_the_wordproc_override_fields() {
    let body = rich_style_struct_body();
    // Non-vacuity guard: the struct body must have been read AND must contain
    // the original D9 fields, so a presence check cannot come from an empty /
    // unparsed body.
    assert!(
        !body.is_empty(),
        "could not extract the `pub struct RichStyle` body from src/rich_style.rs"
    );
    for required in [
        "bold",
        "italic",
        "underline",
        "strikethrough",
        "color",
        "link",
        // The word-processor parity additions — present by name.
        "highlight",
        "shading",
        "superscript",
        "subscript",
        "font_family",
        "font_size",
    ] {
        assert!(
            names_token(&body, required),
            "the RichStyle body must name the per-run field `{required}` \
             (D9 word-processor-parity revision):\n{body}"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 3 — BoundaryInsertionStyle: enum exhaustiveness + documented
// resolution at the data leaf (test_plan item #4).
// ════════════════════════════════════════════════════════════════════════════

/// The type-level exhaustiveness witness (an EXHAUSTIVE match, no `_` arm,
/// that compiles ONLY while the variant set is exactly {LeftRun, RightRun,
/// Active}) moved into the crate's own unit tests
/// (`styled_model::boundary_mode_totality`, api-h2 lane E2):
/// `BoundaryInsertionStyle` is `#[non_exhaustive]` (P1, a growable styled-model
/// option), so only the defining crate can still match it without a `_` arm.
/// This test keeps the observable half: the three variants are distinct values.
#[test]
fn boundary_insertion_style_has_exactly_three_variants() {
    let modes = [
        BoundaryInsertionStyle::LeftRun,
        BoundaryInsertionStyle::RightRun,
        BoundaryInsertionStyle::Active,
    ];
    for (i, a) in modes.iter().enumerate() {
        for b in &modes[i + 1..] {
            assert_ne!(a, b, "the three variants must be distinct");
        }
    }
    // Copy + PartialEq are part of the enum's derived surface (consumed by the
    // trait method signature and by callers).
    let a = BoundaryInsertionStyle::LeftRun;
    let b = a; // Copy
    assert_eq!(a, b, "BoundaryInsertionStyle is Copy + PartialEq");
    assert_ne!(
        BoundaryInsertionStyle::LeftRun,
        BoundaryInsertionStyle::RightRun
    );
}

/// Documented resolution AT THE DATA LEAF: across a boundary between a LEFT
/// (bold) run and a RIGHT (italic) run, each variant resolves to the documented
/// run's style read back as a real `RichStyle` value.
///
/// (The exhaustive 9-cell pos×mode matrix incl. start/end/past-end edge cells is
/// the `styled_string` item's deliverable in `p6_styled_string_harden.rs`; this
/// asserts the CORE documented semantics from the trait-leaf side so the enum's
/// contract is pinned independently of the styled_string suite.)
#[test]
fn boundary_insertion_style_resolves_left_right_active_as_documented() {
    let bold = RichStyle::default().with_bold(true);
    let italic = RichStyle::default().with_italic(true);
    // "AB": 0..1 bold (LEFT run), 1..2 italic (RIGHT run). Boundary at byte 1.
    let mut m = StyledString::with_text("AB", RichStyle::default());
    m.set_style(BytePos(0)..BytePos(1), bold.clone());
    m.set_style(BytePos(1)..BytePos(2), italic.clone());

    // LeftRun @ boundary → the run immediately BEFORE the boundary (bold).
    assert_eq!(
        m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::LeftRun),
        bold,
        "LeftRun at a run boundary must resolve to the LEFT (preceding) run's style"
    );
    // RightRun @ boundary → the run immediately AFTER the boundary (italic).
    assert_eq!(
        m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::RightRun),
        italic,
        "RightRun at a run boundary must resolve to the RIGHT (following) run's style"
    );
    // Active @ boundary → left-bias (the documented typing convention: a
    // just-typed char at a boundary adopts the preceding run's style).
    assert_eq!(
        m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::Active),
        bold,
        "Active at a run boundary must resolve left-bias (preceding run's style), \
         matching the directly-typed-keystroke convention"
    );

    // The three modes are genuinely discriminated here (Left != Right at this
    // boundary), so the assertions above are non-vacuous.
    assert_ne!(
        m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::LeftRun),
        m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::RightRun),
        "the fixture must present distinct left/right styles for the test to bite"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 4 — D1: every StyledTextModel position is a concrete BytePos, never a
// raw usize (test_plan item #2; AP#15 comment-stripped source-presence guard).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn styled_text_model_methods_take_concrete_bytepos_not_usize() {
    // D1: no StyledTextModel method silently took a raw `usize` position. Read
    // the trait body from `src/styled_model.rs`, strip comments (so a doc-comment
    // mention of `usize` cannot false-RED), and assert each position-bearing
    // method's signature spells `BytePos` and that the `runs_in` / `replace_styled`
    // / `set_style` / `style_at` / `boundary_insertion_style` methods do NOT take a
    // bare `usize` position.
    let trait_body = styled_text_model_trait_body();
    assert!(
        !trait_body.is_empty(),
        "could not read the `pub trait StyledTextModel` body from \
         src/styled_model.rs — the trait must exist"
    );

    // (a) Positive: the BytePos-typed signatures are present (whitespace-normalized).
    for (sig, what) in [
        (
            "fn runs_in(&self, range: Range<BytePos>)",
            "runs_in over Range<BytePos>",
        ),
        (
            "fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: Self::Style) -> BytePos",
            "replace_styled over Range<BytePos> returning BytePos",
        ),
        (
            "fn set_style(&mut self, range: Range<BytePos>, style: Self::Style)",
            "set_style over Range<BytePos>",
        ),
        (
            "fn style_at(&self, pos: BytePos) -> &Self::Style",
            "style_at over BytePos",
        ),
        (
            "fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle)",
            "boundary_insertion_style over BytePos",
        ),
    ] {
        assert!(
            trait_body.contains(&normalize_ws(sig)),
            "D1 (§9.10): StyledTextModel must declare `{sig}` ({what}) — positions \
             are concrete BytePos, never raw usize. Not found in the \
             comment-stripped trait body."
        );
    }

    // (b) Negative: NO position-bearing parameter spells a bare `usize`. The
    // ONLY `usize` the trait legitimately touches is none at all (the IME/AX
    // raw `Range<usize>` seam lives on `TextModel`, NOT StyledTextModel — D1).
    // A `pos: usize` / `Range<usize>` resurfacing in StyledTextModel would be a
    // D1 regression.
    assert!(
        !trait_body.contains("usize"),
        "D1 (§9.10): the `StyledTextModel` trait body must NOT mention `usize` \
         (positions are concrete BytePos; the raw `Range<usize>` IME/AX seam \
         lives on TextModel). A `usize` appeared in the comment-stripped trait \
         body:\n{trait_body}"
    );

    // (c) There is NO associated `type Pos` (D1: positions are concrete, not a
    // generic associated type).
    assert!(
        !trait_body.contains("type Pos"),
        "D1: StyledTextModel must have NO associated `type Pos` — positions are \
         concrete BytePos."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 5 — DynStyledTextModel escape hatch: object-safety + downcast
// round-trip + FAITHFUL delegation to the static path (test_plan item #5).
// ════════════════════════════════════════════════════════════════════════════

/// A `DynStyledTextModel` impl that ERASES `RichStyle` into `Box<dyn Any>` and
/// stores it back, mirroring how an app-side dynamic-schema model would use the
/// escape hatch. Built over a `StyledString` so we can compare the erased path
/// against the static path on the SAME edit sequence.
///
/// Design note (no `unsafe`): the `dyn_runs_in` / `dyn_style_at` methods must
/// return GENUINE `&Box<dyn Any>` borrows, so the boxed-Any run payloads are
/// stored in an OWNED `erased` field that is rebuilt from the inner model's run
/// list at the end of every `&mut self` mutator. The `&self` readers then borrow
/// directly out of `erased` — real borrows, no lifetime gymnastics. This is a
/// faithful realization of a dynamic-schema model that keeps its erased payloads
/// resident (exactly the shape the escape hatch exists to support).
struct DynModel {
    inner: StyledString,
    /// Owned boxed-Any run payloads, kept in lockstep with `inner`'s run list
    /// (rebuilt after every mutation). Each entry is the run's byte range + its
    /// erased `Box<dyn Any>` (a boxed `RichStyle`).
    erased: Vec<(Range<BytePos>, Box<dyn Any>)>,
    /// A stable owned erased default style, so `dyn_style_at` past the last run
    /// (or over an empty document) can return a real `&Box<dyn Any>` borrow.
    erased_default: Box<dyn Any>,
}

impl DynModel {
    fn new(text: &str, style: RichStyle) -> Self {
        let mut m = Self {
            inner: StyledString::with_text(text, style),
            erased: Vec::new(),
            erased_default: Box::new(RichStyle::default()) as Box<dyn Any>,
        };
        m.rebuild_erased();
        m
    }

    /// Re-materialize the owned `erased` run list from the inner model so the
    /// `&self` readers can hand back real borrows. Called after every mutation.
    fn rebuild_erased(&mut self) {
        self.erased = self
            .inner
            .runs_in(BytePos(0)..self.inner.len())
            .map(|(r, s)| (r, Box::new(s.clone()) as Box<dyn Any>))
            .collect();
    }

    /// The `erased` index whose byte range contains `pos` (clamped). Used by
    /// `dyn_style_at` to return a real borrow.
    fn erased_index_at(&self, pos: BytePos) -> Option<usize> {
        let p = pos.0.min(self.inner.len().0);
        self.erased
            .iter()
            .position(|(r, _)| p >= r.start.0 && p < r.end.0)
    }
}

// Forward the base TextModel surface to the inner StyledString so the dyn model
// is a genuine TextModel (the DynStyledTextModel supertrait).
impl TextModel for DynModel {
    fn len(&self) -> BytePos {
        self.inner.len()
    }
    fn text_slice(&self, range: Range<BytePos>) -> std::borrow::Cow<'_, str> {
        self.inner.text_slice(range)
    }
    fn replace(
        &mut self,
        range: Range<BytePos>,
        text: &str,
    ) -> Result<BytePos, openapp_text::TextError> {
        self.inner.replace(range, text)
    }
    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        self.inner.set_composition(range, text)
    }
    fn commit_composition(&mut self) {
        self.inner.commit_composition()
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.composition_range()
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.prev_boundary(pos)
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.next_boundary(pos)
    }
    fn version(&self) -> u64 {
        self.inner.version()
    }
}

impl DynStyledTextModel for DynModel {
    fn dyn_runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Box<dyn Any>)> + '_> {
        // Borrow directly out of the resident `erased` run list — real borrows,
        // no `unsafe`. Clip each run to the requested range (mirrors the inner
        // `runs_in` clipping semantics).
        let req_start = range.start.0;
        let req_end = range.end.0;
        Box::new(self.erased.iter().filter_map(move |(r, b)| {
            let cs = r.start.0.max(req_start);
            let ce = r.end.0.min(req_end);
            (ce > cs).then_some((BytePos(cs)..BytePos(ce), b))
        }))
    }

    fn dyn_replace_styled(
        &mut self,
        range: Range<BytePos>,
        text: &str,
        style: Box<dyn Any>,
    ) -> BytePos {
        let rs = *style
            .downcast::<RichStyle>()
            .expect("DynModel uses RichStyle as its erased Style");
        let out = self.inner.replace_styled(range, text, rs);
        self.rebuild_erased();
        out
    }

    fn dyn_set_style(&mut self, range: Range<BytePos>, style: Box<dyn Any>) {
        let rs = *style
            .downcast::<RichStyle>()
            .expect("DynModel uses RichStyle as its erased Style");
        self.inner.set_style(range, rs);
        self.rebuild_erased();
    }

    fn dyn_style_at(&self, pos: BytePos) -> &Box<dyn Any> {
        // Return a real borrow into the resident `erased` list (or the resident
        // default past the last run / over an empty document).
        match self.erased_index_at(pos) {
            Some(i) => &self.erased[i].1,
            None => &self.erased_default,
        }
    }

    fn dyn_boundary_insertion_style(
        &self,
        pos: BytePos,
        mode: BoundaryInsertionStyle,
    ) -> Box<dyn Any> {
        Box::new(self.inner.boundary_insertion_style(pos, mode))
    }
}

/// `dyn DynStyledTextModel` must be object-safe — constructing a trait object
/// proves it (a non-object-safe trait fails to compile here).
#[test]
fn dyn_styled_text_model_is_object_safe() {
    let m = DynModel::new("hi", RichStyle::default());
    let obj: &dyn DynStyledTextModel = &m;
    assert_eq!(obj.len(), BytePos(2), "the trait object forwards len()");
    // The erased run iterator is reachable through the trait object.
    let runs: Vec<_> = obj.dyn_runs_in(BytePos(0)..obj.len()).collect();
    assert_eq!(runs.len(), 1, "one default run over 'hi'");
}

#[test]
fn dyn_downcast_round_trips_the_erased_style() {
    let mut m = DynModel::new("", RichStyle::default());
    let bold = RichStyle::default().with_bold(true);
    // Erase → store → read back → downcast: the round-trip must return the
    // exact RichStyle value.
    m.dyn_replace_styled(BytePos(0)..BytePos(0), "X", Box::new(bold.clone()));
    let got: &Box<dyn Any> = m.dyn_style_at(BytePos(0));
    let downcast: &RichStyle = got
        .downcast_ref::<RichStyle>()
        .expect("the erased payload must downcast back to RichStyle");
    assert_eq!(
        *downcast, bold,
        "the Box<dyn Any> escape-hatch payload must downcast back to the exact \
         RichStyle that was stored"
    );

    // The runs_in erased payload also downcasts.
    let runs: Vec<_> = m.dyn_runs_in(BytePos(0)..m.len()).collect();
    assert_eq!(runs.len(), 1);
    let run_style = runs[0]
        .1
        .downcast_ref::<RichStyle>()
        .expect("dyn_runs_in payload must downcast to RichStyle");
    assert_eq!(*run_style, bold);
}

/// The erased path must produce byte-identical text + run partition as the
/// static path over the SAME edit sequence — the faithful-delegation gate.
#[test]
fn dyn_path_faithfully_mirrors_static_path() {
    let bold = RichStyle::default().with_bold(true);
    let italic = RichStyle::default().with_italic(true);

    // Static path.
    let mut s = StyledString::with_text("hello", RichStyle::default());
    s.replace_styled(BytePos(5)..BytePos(5), " world", bold.clone());
    s.set_style(BytePos(0)..BytePos(5), italic.clone());

    // Erased path — identical ops through the dyn_* methods.
    let mut d = DynModel::new("hello", RichStyle::default());
    d.dyn_replace_styled(BytePos(5)..BytePos(5), " world", Box::new(bold.clone()));
    d.dyn_set_style(BytePos(0)..BytePos(5), Box::new(italic.clone()));

    // (a) Text identical.
    assert_eq!(
        d.text_slice(BytePos(0)..d.len()),
        s.text_slice(BytePos(0)..s.len()),
        "the erased and static paths must produce identical text"
    );

    // (b) Run partition identical (range-by-range, style-by-style).
    let static_runs: Vec<(Range<usize>, RichStyle)> = s
        .runs_in(BytePos(0)..s.len())
        .map(|(r, st)| (r.start.0..r.end.0, st.clone()))
        .collect();
    let dyn_runs: Vec<(Range<usize>, RichStyle)> = d
        .dyn_runs_in(BytePos(0)..d.len())
        .map(|(r, b)| {
            (
                r.start.0..r.end.0,
                b.downcast_ref::<RichStyle>().unwrap().clone(),
            )
        })
        .collect();
    assert_eq!(
        dyn_runs, static_runs,
        "the erased path's run partition must match the static path byte-range \
         by byte-range and style by style"
    );

    // (c) boundary_insertion_style agrees across paths at the bold/italic boundary.
    let static_b = s.boundary_insertion_style(BytePos(5), BoundaryInsertionStyle::LeftRun);
    let dyn_b = *d
        .dyn_boundary_insertion_style(BytePos(5), BoundaryInsertionStyle::LeftRun)
        .downcast::<RichStyle>()
        .unwrap();
    assert_eq!(
        dyn_b, static_b,
        "dyn_boundary_insertion_style must mirror the static boundary_insertion_style"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 7 — runs_in "any order; the framework sorts" CONTRACT (model_traits),
// pinned from the trait-leaf side via a SECOND custom impl + the real layout.
//
// The root fix lives in `layout.rs` (the `styled_layout` item); this is a
// COMPLEMENTARY contract assertion so the documented permission is pinned from
// both the data-leaf and layout sides. The geometry oracle keeps it
// band-aid-immune.
// ════════════════════════════════════════════════════════════════════════════

/// A minimal conformant `StyledTextModel` whose `runs_in` yields its runs in
/// DESCENDING start order — a behavior the contract explicitly permits.
struct DescendingRunModel {
    text: String,
    /// (start, end, style) in DOCUMENT order; `runs_in` reverses them.
    runs: Vec<(usize, usize, RichStyle)>,
}

impl TextModel for DescendingRunModel {
    fn len(&self) -> BytePos {
        BytePos(self.text.len())
    }
    fn text_slice(&self, range: Range<BytePos>) -> std::borrow::Cow<'_, str> {
        std::borrow::Cow::Borrowed(&self.text[range.start.0..range.end.0])
    }
    fn replace(
        &mut self,
        _range: Range<BytePos>,
        _text: &str,
    ) -> Result<BytePos, openapp_text::TextError> {
        unimplemented!("read-only test model")
    }
    fn set_composition(&mut self, _range: Range<usize>, _text: &str) {}
    fn commit_composition(&mut self) {}
    fn composition_range(&self) -> Option<Range<usize>> {
        None
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        pos
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        pos
    }
    fn version(&self) -> u64 {
        0
    }
}

impl StyledTextModel for DescendingRunModel {
    type Style = RichStyle;
    fn runs_in(
        &self,
        _range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_> {
        // DESCENDING order (last run first) — the contract permits any order.
        Box::new(
            self.runs
                .iter()
                .rev()
                .map(|(s, e, st)| (BytePos(*s)..BytePos(*e), st)),
        )
    }
    fn replace_styled(&mut self, _r: Range<BytePos>, _t: &str, _s: Self::Style) -> BytePos {
        unimplemented!()
    }
    fn set_style(&mut self, _r: Range<BytePos>, _s: Self::Style) {}
    fn style_at(&self, _pos: BytePos) -> &Self::Style {
        &self.runs[0].2
    }
    fn boundary_insertion_style(
        &self,
        _pos: BytePos,
        _mode: BoundaryInsertionStyle,
    ) -> Self::Style {
        RichStyle::default()
    }
}

fn base_style_for_layout() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = "Helvetica Neue".to_string();
    s
}

#[test]
fn out_of_order_runs_in_still_lays_out_in_document_order() {
    // Document order: "Hello"(0..5) then "World"(5..10). The model yields them
    // DESCENDING. The laid-out paragraph MUST place "Hello" at x≈0 regardless.
    let eng = TextLayoutEngine::new();
    let base = base_style_for_layout();
    let model = DescendingRunModel {
        text: "HelloWorld".to_string(),
        runs: vec![(0, 5, RichStyle::default()), (5, 10, RichStyle::default())],
    };
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Independent oracle: single-style advances of the two distinct words.
    let hello_w = eng
        .layout(
            "Hello",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let world_w = eng
        .layout(
            "World",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    assert!(
        (hello_w - world_w).abs() > 0.5,
        "fixture needs distinct word widths; Hello={hello_w} World={world_w}"
    );

    // Byte 0..5 must shape "Hello" at the LEFT edge — NOT "World".
    let rects = para.selection_rects(0..5);
    assert!(!rects.is_empty(), "byte 0..5 must shape");
    let x0 = rects
        .iter()
        .map(|r| r.origin.x)
        .fold(f32::INFINITY, f32::min);
    let w0: f32 = rects.iter().map(|r| r.size.width).sum();
    assert!(
        x0.abs() < 0.5,
        "byte 0..5 must shape at x≈0 (document order) — got x={x0}; the \
         descending runs_in order leaked into the layout (the framework did not \
         sort per the documented contract)"
    );
    assert!(
        (w0 - hello_w).abs() < 0.5,
        "byte 0..5 must shape 'Hello' (w≈{hello_w}) — got w={w0}; equal to \
         World's width ({world_w}) would mean the runs rendered reversed"
    );
}

/// The STYLE half of the "framework sorts" contract — the half that is
/// load-bearing on the `sort_by_key` seam (the order-only observable above is
/// also corrected by the frontier sweep, but the STYLE observable is NOT). The
/// document-order-FIRST run is BOLD; `runs_in` yields it LAST (descending). With
/// the sort, byte 0..4 shapes BOLD; without it the bold run lands behind the
/// frontier, is dropped, and 0..4 fills DEFAULT (plain). Asserts the BOLD width.
///
/// AP#18: removing `layout.rs` `runs.sort_by_key(|(s,_,_)| *s)` re-REDs this
/// (verified at authoring — byte 0..4 then shapes at the plain width).
#[test]
fn out_of_order_runs_in_assigns_each_run_its_own_style() {
    let eng = TextLayoutEngine::new();
    let base = base_style_for_layout();
    let bold = RichStyle::default().with_bold(true);
    let model = DescendingRunModel {
        text: "AAAABBBB".to_string(),
        // Document order: 0..4 BOLD, 4..8 plain. runs_in yields [plain, bold].
        runs: vec![(0, 4, bold.clone()), (4, 8, RichStyle::default())],
    };
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Oracle widths: a bold 'AAAA' vs a plain 'AAAA' (distinct on this font).
    let bold_w = run_width_sum(
        &eng.layout_styled_items(
            &[openapp_text::StyledLayoutItem::text(
                "AAAA",
                openapp_text::ShapedRunStyle::resolve(&bold),
            )],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    let plain_w = run_width_sum(
        &eng.layout_styled_items(
            &[openapp_text::StyledLayoutItem::text(
                "AAAA",
                openapp_text::ResolvedRunStyle::default(),
            )],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    assert!(
        (bold_w - plain_w).abs() > 0.5,
        "fixture needs distinct bold/plain widths; bold={bold_w} plain={plain_w}"
    );

    // Byte 0..4 (document-order-first, BOLD run) must shape at the BOLD width —
    // not the plain width (which a sortless gap-fill would produce).
    let w0 = run_width_sum(&para, 0, 4);
    assert!(
        (w0 - bold_w).abs() < 0.5,
        "byte 0..4 must shape at the BOLD width ({bold_w}); got {w0}. If it equals \
         the plain width ({plain_w}), the bold run (yielded last by descending \
         runs_in) was dropped behind the frontier and the span filled \
         default-styled — the layout.rs sort_by_key seam was removed (the \
         'framework sorts' contract was violated)"
    );
}

/// Sum of the `selection_rects` widths over `start..end` in a laid-out paragraph
/// (the run's true shaped advance read back through the shipped query).
fn run_width_sum(para: &openapp_text::LaidOutParagraph, start: usize, end: usize) -> f32 {
    let rects = para.selection_rects(start..end);
    assert!(!rects.is_empty(), "selection_rects({start}..{end}) empty");
    rects.iter().map(|r| r.size.width).sum()
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 8 — MUTATION-KILL block. Each test DIES if the named data-leaf seam
// is mutated. (Verified at authoring by applying the mutation → RED → revert.)
// ════════════════════════════════════════════════════════════════════════════

/// Kill: `#[derive(PartialEq)]` on RichStyle dropping the `link` field (or a
/// hand-written `eq` ignoring `link`). If `link` were excluded from PartialEq,
/// the two distinct-link runs would coalesce → this RED-s.
#[test]
fn mutkill_partialeq_includes_link_field() {
    let a = RichStyle::default().with_link(Some("x".into()));
    let b = RichStyle::default().with_link(Some("y".into()));
    assert_ne!(
        a, b,
        "MUTKILL: PartialEq must include `link` — a mutant excluding it RED-s here"
    );
}

/// Kill: PartialEq dropping `color`. If `color` were ignored, two distinct-color
/// runs would compare equal.
#[test]
fn mutkill_partialeq_includes_color_field() {
    let a = RichStyle::default().with_color(Some(Color::rgb(1, 0, 0)));
    let b = RichStyle::default().with_color(Some(Color::rgb(0, 0, 1)));
    assert_ne!(
        a, b,
        "MUTKILL: PartialEq must include `color` — a mutant excluding it RED-s here"
    );
}

/// Kill: `boundary_insertion_style` collapsing the RightRun arm to the LeftRun
/// arm (or vice versa). At a bold|italic boundary, LeftRun=bold, RightRun=italic;
/// a collapsed arm ties them.
#[test]
fn mutkill_boundary_left_and_right_arms_are_distinct() {
    let bold = RichStyle::default().with_bold(true);
    let italic = RichStyle::default().with_italic(true);
    let mut m = StyledString::with_text("AB", RichStyle::default());
    m.set_style(BytePos(0)..BytePos(1), bold.clone());
    m.set_style(BytePos(1)..BytePos(2), italic.clone());
    let left = m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::LeftRun);
    let right = m.boundary_insertion_style(BytePos(1), BoundaryInsertionStyle::RightRun);
    assert_eq!(
        left, bold,
        "MUTKILL: LeftRun arm must resolve the preceding run"
    );
    assert_eq!(
        right, italic,
        "MUTKILL: RightRun arm must resolve the following run"
    );
    assert_ne!(
        left, right,
        "MUTKILL: collapsing the Left/Right arms ties them — must stay distinct"
    );
}

/// Kill: RichStyle::default() returning a non-neutral style (e.g. bold=true).
/// The default must be all-off — the neutral plain style.
#[test]
fn mutkill_default_is_neutral() {
    let d = RichStyle::default();
    assert_eq!(
        d,
        RichStyle::plain(),
        "MUTKILL: default() must be the neutral plain style"
    );
    assert!(
        !d.bold && !d.italic && !d.underline && !d.strikethrough,
        "MUTKILL: every default attribute must be off"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SECTION 9 — PROPTEST: RichStyle PartialEq is a genuine equivalence relation
// (the run-merge coalescing contract relies on it), Clone preserves equality,
// and "coalesce ⇔ PartialEq-equal" holds over an arbitrary style corpus.
// ════════════════════════════════════════════════════════════════════════════

mod prop_richstyle {
    use super::*;
    use proptest::prelude::*;

    /// An arbitrary `RichStyle` over the full D9 attribute space, including
    /// adversarial owned-link strings (multibyte / emoji / empty / long) so the
    /// owned-`String` equality path is exercised, not just ASCII.
    fn arb_rich_style() -> impl Strategy<Value = RichStyle> {
        let link_strat = prop_oneof![
            Just(None),
            "[a-z]{0,3}".prop_map(Some),
            // Adversarial owned-String targets: emoji / combining / CJK / empty.
            proptest::sample::select(vec![
                "".to_string(),
                "https://a".to_string(),
                "https://a/".to_string(), // distinct-by-one-char from the above
                "日本語".to_string(),
                "👨‍👩‍👧‍👦".to_string(),
                "e\u{0301}".to_string(), // é via combining
            ])
            .prop_map(Some),
        ];
        (
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            proptest::option::of(any::<u32>().prop_map(Color::from_rgba_u32)),
            link_strat,
        )
            .prop_map(|(bold, italic, underline, strikethrough, color, link)| {
                RichStyle::default()
                    .with_bold(bold)
                    .with_italic(italic)
                    .with_underline(underline)
                    .with_strikethrough(strikethrough)
                    .with_color(color)
                    .with_link(link)
            })
    }

    /// A PAIR of styles that share a base and differ in EXACTLY ONE attribute
    /// (`which` selects which of the six), with a `bool` that decides whether the
    /// second value is actually perturbed. This deliberately exercises the
    /// single-attribute-difference arm — the case a fully-random pair strategy
    /// almost never hits — so the "every attribute is read by PartialEq /
    /// coalescing" invariant is genuinely tested for all six attributes (incl.
    /// link-only and color-only differences). Returns `(a, b, differ)` where
    /// `differ == false` means `a == b` is guaranteed.
    fn arb_near_pair() -> impl Strategy<Value = (RichStyle, RichStyle, bool)> {
        (arb_rich_style(), 0u8..6, any::<bool>()).prop_map(|(base, which, differ)| {
            let mut b = base.clone();
            if differ {
                match which {
                    0 => b.bold = !b.bold,
                    1 => b.italic = !b.italic,
                    2 => b.underline = !b.underline,
                    3 => b.strikethrough = !b.strikethrough,
                    4 => {
                        // Flip color to a guaranteed-different value.
                        b.color = match b.color {
                            Some(c) => Some(Color::from_rgba_u32(
                                c.to_rgba_u32().wrapping_add(0x0101_0101) | 1,
                            )),
                            None => Some(Color::rgb(1, 2, 3)),
                        };
                    }
                    _ => {
                        // Flip link to a guaranteed-different owned String.
                        b.link = match &b.link {
                            Some(s) => Some(format!("{s}-DIFFERENT")),
                            None => Some("now-a-link".to_string()),
                        };
                    }
                }
            }
            (base, b, differ)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2048))]

        /// PartialEq is reflexive, and Clone produces an EQUAL, independently
        /// owned copy (the deep-clone of the owned link String).
        #[test]
        fn richstyle_eq_reflexive_and_clone_preserves(s in arb_rich_style()) {
            prop_assert_eq!(&s, &s, "reflexive");
            let c = s.clone();
            prop_assert_eq!(&s, &c, "clone must equal the original");
            // Independence: mutating the clone's link does not alias the original.
            let mut c2 = s.clone();
            c2.link = Some("MUTATED-SENTINEL-zzz".to_string());
            prop_assert_eq!(&s.link, &c.link, "the original/clone links are independent");
        }

        /// PartialEq is symmetric AND total over the six attributes: two styles
        /// are equal IFF every one of the six attributes is equal (the
        /// field-by-field contract the derive guarantees and coalescing relies on).
        #[test]
        fn richstyle_eq_is_field_by_field(a in arb_rich_style(), b in arb_rich_style()) {
            // Symmetry.
            prop_assert_eq!(a == b, b == a, "PartialEq must be symmetric");
            // Total field-by-field equivalence (an INDEPENDENT oracle: compare
            // each of the six attributes explicitly and require it to match `==`).
            let oracle = a.bold == b.bold
                && a.italic == b.italic
                && a.underline == b.underline
                && a.strikethrough == b.strikethrough
                && a.color == b.color
                && a.link == b.link;
            prop_assert_eq!(
                a == b, oracle,
                "RichStyle == must equal the field-by-field oracle (no attribute \
                 dropped, none spuriously added)"
            );
        }

        /// Transitivity: a == b && b == c ⇒ a == c. (A `clone`-built triple so we
        /// guarantee some equal cases land; the property holds for all inputs.)
        #[test]
        fn richstyle_eq_transitive(a in arb_rich_style(), use_clone in any::<bool>()) {
            let b = if use_clone { a.clone() } else { arb_rich_style_sample() };
            let c = b.clone();
            if a == b && b == c {
                prop_assert_eq!(a, c, "transitivity: a==b && b==c ⇒ a==c");
            }
        }

        /// The LOAD-BEARING invariant: in the shipped StyledString run list, two
        /// adjacent same-text runs coalesce into ONE run IFF their styles are
        /// PartialEq-equal — driven through the REAL model, not the bare `==`.
        #[test]
        fn coalesce_iff_partialeq_equal(left in arb_rich_style(), right in arb_rich_style()) {
            let mut m = StyledString::with_text("AB", RichStyle::default());
            m.set_style(BytePos(0)..BytePos(1), left.clone());
            m.set_style(BytePos(1)..BytePos(2), right.clone());
            let count = m.runs_in(BytePos(0)..m.len()).count();
            let expected = if left == right { 1 } else { 2 };
            prop_assert_eq!(
                count, expected,
                "coalesce ⇔ PartialEq-equal: styles {:?} / {:?} (equal={}) must \
                 produce {} run(s), got {}",
                left, right, left == right, expected, count
            );
        }

        /// EXHAUSTIVE single-attribute discrimination: a pair differing in EXACTLY
        /// one attribute (incl. link-only / color-only) must be UNEQUAL, and an
        /// un-perturbed pair must be EQUAL. This is the arm a fully-random pair
        /// almost never hits — it is what makes the proptest re-RED when any one
        /// attribute is dropped from PartialEq (AP#18-verified for the `link`
        /// drop).
        #[test]
        fn single_attribute_difference_breaks_equality((a, b, differ) in arb_near_pair()) {
            if differ {
                prop_assert_ne!(
                    &a, &b,
                    "a one-attribute-perturbed style must be UNEQUAL — every \
                     attribute must be read by PartialEq"
                );
            } else {
                prop_assert_eq!(&a, &b, "an un-perturbed clone must be EQUAL");
            }
        }

        /// The same single-attribute pairs driven through the REAL coalescing
        /// decision: a one-attribute difference must keep the two runs SEPARATE;
        /// an un-perturbed pair must coalesce. (Kills a dropped-attribute mutant
        /// at the model level, not just the bare `==`.)
        #[test]
        fn single_attribute_difference_prevents_coalesce((a, b, differ) in arb_near_pair()) {
            let mut m = StyledString::with_text("AB", RichStyle::default());
            m.set_style(BytePos(0)..BytePos(1), a.clone());
            m.set_style(BytePos(1)..BytePos(2), b.clone());
            let count = m.runs_in(BytePos(0)..m.len()).count();
            let expected = if differ { 2 } else { 1 };
            prop_assert_eq!(
                count, expected,
                "single-attribute difference (differ={}) must yield {} run(s); got {}; \
                 a={:?} b={:?}",
                differ, expected, count, a, b
            );
        }
    }

    /// A deterministic non-proptest sample used inside `richstyle_eq_transitive`
    /// (proptest strategies cannot be re-sampled inside a `#[test]` body without a
    /// runner, so we hand-pick a fixed varied style).
    fn arb_rich_style_sample() -> RichStyle {
        RichStyle::default()
            .with_bold(true)
            .with_italic(false)
            .with_underline(true)
            .with_strikethrough(false)
            .with_color(Some(Color::rgb(7, 8, 9)))
            .with_link(Some("sample".into()))
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Source-presence helpers (comment-stripped) — for the D1 / D9-font guards.
// ════════════════════════════════════════════════════════════════════════════

/// The comment-stripped, whitespace-normalized body of `pub trait StyledTextModel`
/// from `src/styled_model.rs`. Empty string if absent/unreadable (the caller's
/// `!is_empty()` guard surfaces that as a clear message).
fn styled_text_model_trait_body() -> String {
    let path = format!("{}/src/styled_model.rs", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).unwrap_or_default();
    let stripped = strip_comments(&src);
    brace_body(
        &normalize_ws(&stripped),
        "pub trait StyledTextModel: TextModel",
    )
    .unwrap_or_default()
}

/// The comment-stripped, ws-normalized body of `pub struct RichStyle` from
/// `src/rich_style.rs`.
fn rich_style_struct_body() -> String {
    let path = format!("{}/src/rich_style.rs", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).unwrap_or_default();
    let stripped = strip_comments(&src);
    brace_body(&normalize_ws(&stripped), "pub struct RichStyle").unwrap_or_default()
}

/// Extract the `{ … }` body that follows `header` in `norm` (balanced braces).
fn brace_body(norm: &str, header: &str) -> Option<String> {
    let start = norm.find(header)?;
    let after = &norm[start + header.len()..];
    let open = after.find('{')?;
    let body_start = start + header.len() + open + 1;
    let bytes = norm.as_bytes();
    let mut depth = 1usize;
    let mut j = body_start;
    while j < bytes.len() {
        match bytes[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(norm[body_start..j].to_string());
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Strip `//` line comments and `/* */` (nesting-aware) block comments.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True iff `attr` occurs in `body` as a whole identifier (delimited by
/// non-identifier chars), not a substring of a longer identifier.
fn names_token(body: &str, attr: &str) -> bool {
    let bytes = body.as_bytes();
    let ab = attr.as_bytes();
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0usize;
    while i + ab.len() <= bytes.len() {
        if &bytes[i..i + ab.len()] == ab {
            let before_ok = i == 0 || !is_ident(bytes[i - 1]);
            let after = i + ab.len();
            let after_ok = after >= bytes.len() || !is_ident(bytes[after]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}
