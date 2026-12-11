//! INTENTIONAL RED — SOURCE-PRESENCE witness for phase6.6 stream **A-sizing**
//! (card **A7**: the `C::ScrollViewport` reconciler arm honors the ScrollArea's
//! declared sizing — the runnable-RED-now twin of the behavioral ScrollArea
//! seam).
//!
//! EXPECTED TO FAIL until phase6.6 A7 wires a Some-gated definite-size +
//! min/max override, sourced from the widget's sizing / `layout_style()`, INTO
//! the `C::ScrollViewport` arm of `style_from_contribution` in the shadow tree.
//!
//! ## Gap (re-derived current as of HEAD)
//! * `crates/openapp-widget/src/shadow.rs:1565-1632` — the `C::ScrollViewport`
//!   arm of `style_from_contribution` (sig at :1278) selects the viewport NODE's
//!   size as `Length(viewport.{width,height})` at the window root / `Auto`
//!   non-root, then emits `flex_grow 1 + flex_shrink 1 + align_self Stretch`.
//!   It reads NOTHING from the widget's own sizing — there is **no
//!   `layout_style()` read, no `sizing` field read, and no
//!   `style.size.{width,height}` / `style.min_size.*` / `style.max_size.*`
//!   override** anywhere in this arm today.
//! * `crates/openapp-widget/src/shadow.rs:674-680` — the W1b overlay-STAMP gate
//!   (`layout_overlay_applies`) EXPLICITLY SUPPRESSES `ScrollViewport` (and
//!   `StructuralContainer`): a `matches!(... ScrollViewport { .. })` term sets
//!   the gate `false`. So routing a ScrollArea's `width()`/`height()`/min/max
//!   through `Widget::layout_style()` is a SILENT NO-OP for the viewport node —
//!   the overlay never runs for it. The declared sizing therefore MUST be
//!   consulted inside the `C::ScrollViewport` arm itself. This is the motivating
//!   ScrollArea collapse: with no in-arm size source, a sized `ScrollArea`
//!   cannot pin its clip box.
//!   Confirmed: `grep -nE 'style\.size\.(width|height)|layout_style|\bsizing\b'`
//!   over the sliced arm (`C::ScrollViewport {` … `C::IntrinsicLeaf { size }`)
//!   → none (the only `layout_style()` call, shadow.rs:1066, lives in the
//!   ScrollViewport-SUPPRESSED W1b block, not this arm).
//!
//! ## Why a SOURCE-PRESENCE witness (and band-aid-immune)
//! A7 wires a NEW in-arm size source for a NEW per-widget sizing surface
//! (`Sizable`/`Sizing`/the `width`/`height` fields are themselves greenfield —
//! see the sibling A2/A3 witnesses `spec_red_p66_layout_style_width_height.rs`
//! and `spec_red_p66_sizable_trait.rs`). A behavioral test that declares a
//! sized `ScrollArea` and asserts the laid-out viewport rect honored it cannot
//! COMPILE today (`ScrollArea` has no `width()`/`height()`/sizing surface — impl
//! Widget at `scroll.rs:1313`, no `layout_style` override) — an invalid "RED".
//! So per the AP#15 SOURCE-PRESENCE idiom (precedent:
//! `tests/spec_red_runtime_scale_factor.rs`, `tests/spec_red_window_size_api.rs`,
//! and the sibling A-sizing witness above) this witness reads the crate SOURCE
//! TEXT with line-comments STRIPPED and asserts the FULL spec'd shape is present
//! IN THE `C::ScrollViewport` ARM:
//!   1. the arm READS the widget's sizing — a `layout_style()` call OR a
//!      `.sizing()` / `sizing` field read (the design's two equivalent
//!      sources; `into_layout_style()` / the `Sizing = LayoutStyle` carrier).
//!   2. the arm contains a Some-gated DEFINITE size override on the viewport
//!      node — `style.size.width` AND `style.size.height` written from that
//!      sizing (NOT the unconditional `Length(viewport)` selection that exists
//!      today), routed through the finitizing `dim_to_taffy` (shadow.rs:2654;
//!      NaN/±Inf/neg → 0).
//!   3. the arm ALSO stamps the min/max clamps — `style.min_size.*` AND
//!      `style.max_size.*` from the same sizing (taffy clamps the preferred
//!      size by min/max natively; this is preferred-size, NOT min==max).
//! The arm is SLICED (`C::ScrollViewport {` … the next arm `C::IntrinsicLeaf {
//! size }`) so a `style.size.*` / min/max write smuggled into an UNRELATED arm
//! (the `FlexContainer` / `FillContainer` / `IntrinsicLeaf` paths) cannot
//! false-green this. Comments are stripped before every check, so writing the
//! read/stamp in a COMMENT cannot green it either. Per-axis `Some`-gating means
//! an unset width/height/min/max leaves the arm's existing selection — a
//! ScrollArea that declares no size stays byte-identical to HEAD.
//!
//! ## Greens on
//! phase6.6 A7: add the Some-gated size + min/max read into the
//! `C::ScrollViewport` arm — consult the widget's sizing (via `layout_style()`
//! or the `sizing()` accessor), and when a `width`/`height`/min/max axis is
//! `Some`, override the viewport node's `style.size.{width,height}` /
//! `style.min_size.*` / `style.max_size.*` via `dim_to_taffy`, replacing the
//! current `Length(viewport) at root / Auto non-root` selection for that axis.
//!
//! ## AP#18 revert-replay
//! After A7 greens this, reverting the in-arm sizing read OR the
//! `style.size.{width,height}` override OR the min/max stamps must flip the
//! corresponding assertion RED again. The three assertions are independent
//! (the sizing-source read + definite-size override; the min/max clamp stamps;
//! and the conditional flex_grow/flex_shrink zeroing), so a partial
//! implementation (size without clamps, a definite override that never reads
//! the widget's sizing, OR stamps that leave flex_grow:1.0 which taffy then
//! ignores so the declared size never takes) is caught.
//!
//! ## DO NOT delete / DO NOT #[ignore]
//! This witness is committed to `main` UN-`#[ignore]`'d and STAYS RED until A7
//! wires the production code. Do NOT add `#[ignore]`, delete it, comment it out,
//! or weaken/invert its assertions to "fix CI" — its RED status IS the
//! executable acceptance gate for A7 (the runnable-RED-now twin of the
//! behavioral ScrollArea seam). Flip it GREEN only by landing the real wiring.
//! If the `C::ScrollViewport` / `C::IntrinsicLeaf` arm anchors move, RE-ANCHOR
//! the slice; do not delete.
//!
//! Registry → docs/build/phase6.6/INDEX.md (RED-test registry, stream A-sizing).
//!
//! House convention: dependency-free (std-only), ungated, always runs.

use std::fs;
use std::path::Path;

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required read/stamp in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the end
/// marker never appears. Panics with a re-anchoring hint if the start marker is
/// gone — pin TODAY's anchors; a rename must re-anchor, not delete.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this SPEC-RED p66 ScrollViewport-size-stamp witness pins was \
             renamed or moved. Re-anchor the witness to the new shape; do NOT \
             delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// Collapse all ASCII whitespace runs to a single space so the read / stamp
/// assertions are insensitive to line-wrapping / indentation (e.g. a stamp
/// whose RHS is rustfmt-wrapped across two lines).
fn squash_ws(src: &str) -> String {
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Slice the `C::ScrollViewport` match arm (comments stripped, whitespace
/// squashed): from the arm head `C::ScrollViewport {` up to the next arm head
/// `C::IntrinsicFill =>` that immediately follows it in
/// `style_from_contribution`. Pinning the ARM (not the whole file / function)
/// makes the assertions band-aid-immune to a `style.size.*` / min/max write
/// smuggled into an UNRELATED arm (the `FlexContainer` / `FillContainer` /
/// `IntrinsicLeaf` size selections, which the W1b overlay also does NOT govern
/// for the suppressed scroll path).
fn scrollviewport_arm() -> String {
    let shadow_rs = src_file("shadow.rs");
    let arm = slice_between(
        &shadow_rs,
        "shadow.rs",
        "C::ScrollViewport {",
        "C::IntrinsicFill =>",
    );
    squash_ws(&strip_comment_lines(arm))
}

// ─────────────────────────────────────────────────────────────────────────
// A7 part 1 — the ScrollViewport arm reads the widget's sizing and writes a
//              Some-gated DEFINITE size override (the clip-box pin)
// ─────────────────────────────────────────────────────────────────────────

// GUARD(A7, in-arm sizing read + definite-size override): the `C::ScrollViewport`
// arm must consult the widget's OWN sizing (via `layout_style()` or the
// `.sizing()` accessor / `sizing` carrier) and, when declared, override the
// viewport node's `style.size.{width,height}` via the finitizing `dim_to_taffy`
// — because the W1b overlay (shadow.rs:674-680) SUPPRESSES the ScrollViewport
// path, so this is the ONLY place a sized ScrollArea's clip box can be pinned.
// RED today because the arm reads no sizing and writes only the unconditional
// `Length(viewport)`/`Auto` selection; greens when A7 wires the override.
#[test]
fn scrollviewport_arm_reads_sizing_and_overrides_definite_size() {
    let arm = scrollviewport_arm();

    // SANITY: confirm we sliced the real ScrollViewport arm (its existing
    // viewport-fill `flex_grow` selection is present) so a refactor that
    // moved/renamed the arm can't vacuous-pass.
    assert!(
        arm.contains("flex_grow"),
        "SANITY: the sliced `C::ScrollViewport` arm does not contain its \
         existing `flex_grow: 1.0` viewport-fill selection — the arm was \
         refactored or the anchor moved. Re-anchor this witness; do NOT let it \
         vacuous-green. Sliced arm = {arm:?}"
    );

    // (1) The arm must READ the widget's sizing. The design's two equivalent
    //     sources: a `layout_style()` call (the SOLE runtime read point, the
    //     `Sizing = LayoutStyle` carrier via `into_layout_style()`), OR a
    //     `.sizing()` accessor / `sizing` field read. We accept either form.
    let reads_layout_style = arm.contains("layout_style ()") || arm.contains("layout_style()");
    let reads_sizing_accessor =
        arm.contains(". sizing ()") || arm.contains(".sizing()") || arm.contains("sizing");
    let reads_sizing = reads_layout_style || reads_sizing_accessor;

    // (2) The arm must write a Some-gated DEFINITE size override on the viewport
    //     node — `style.size.width` AND `style.size.height`, routed through the
    //     finitizing `dim_to_taffy` (a raw `taffy::Dimension::length(v)` that
    //     bypasses finitization would NOT satisfy the contract).
    let overrides_width = arm.contains("style . size . width = dim_to_taffy")
        || arm.contains("style.size.width = dim_to_taffy");
    let overrides_height = arm.contains("style . size . height = dim_to_taffy")
        || arm.contains("style.size.height = dim_to_taffy");

    assert!(
        reads_sizing && overrides_width && overrides_height,
        "CONTRACT (phase6.6 A7, gap shadow.rs:1565-1632): the `C::ScrollViewport` \
         arm must SOURCE the viewport clip-box size from the widget's OWN sizing \
         — read it via `layout_style()` or `.sizing()` — and, when a definite \
         width/height is declared, override the viewport node's \
         `style.size.width` / `style.size.height` via the finitizing \
         `dim_to_taffy` (shadow.rs:2654), replacing the current unconditional \
         `Length(viewport) at root / Auto non-root` selection for that axis. This \
         MUST live in THIS arm because the W1b overlay-STAMP gate \
         (shadow.rs:674-680) EXPLICITLY SUPPRESSES the ScrollViewport path, so \
         routing ScrollArea sizing through `layout_style()` is otherwise a silent \
         no-op. CURRENT STATE: reads sizing = {rs}; overrides size.width = {ow}; \
         overrides size.height = {oh}. (Comments stripped, whitespace squashed, \
         region sliced to the `C::ScrollViewport` arm; only live code in that \
         arm counts.)",
        rs = reads_sizing,
        ow = overrides_width,
        oh = overrides_height,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A7 part 2 — the ScrollViewport arm ALSO stamps the min/max clamps
// ─────────────────────────────────────────────────────────────────────────

// GUARD(A7, min/max clamp stamps): the `C::ScrollViewport` arm must, alongside
// the definite-size override, stamp the declared min/max clamps onto the
// viewport node — `style.min_size.*` AND `style.max_size.*` from the same sizing
// (taffy clamps the preferred size by min/max NATIVELY; this is preferred-size,
// NOT a min==max pin). RED today because the arm stamps no clamps; greens when
// A7 adds them.
#[test]
fn scrollviewport_arm_stamps_min_and_max_clamps() {
    let arm = scrollviewport_arm();

    // SANITY: as above — confirm we sliced the real arm.
    assert!(
        arm.contains("flex_shrink"),
        "SANITY: the sliced `C::ScrollViewport` arm does not contain its \
         existing `flex_shrink: 1.0` selection — the arm was refactored or the \
         anchor moved. Re-anchor this witness; do NOT let it vacuous-green. \
         Sliced arm = {arm:?}"
    );

    // The min clamp: `style.min_size.width` AND `style.min_size.height` must be
    // written from the sizing (either a direct `dim_to_taffy` stamp or the
    // `compose_min_floor`-composed form the W1b block uses for min). Accept
    // either routing — the contract is "a min clamp is stamped for both axes".
    let stamps_min_width =
        arm.contains("style . min_size . width") || arm.contains("style.min_size.width");
    let stamps_min_height =
        arm.contains("style . min_size . height") || arm.contains("style.min_size.height");

    // The max clamp: `style.max_size.width` AND `style.max_size.height` via the
    // finitizing `clamp_to_taffy`. RE-ANCHOR (w5-80): taffy 0.14 types the
    // clamps (`LengthPercentageAuto`) apart from `size` (`Dimension`), so the
    // clamp stamps route through `dim_to_taffy`'s clamp-typed twin, guarded the
    // same way.
    let stamps_max_width = arm.contains("style . max_size . width = clamp_to_taffy")
        || arm.contains("style.max_size.width = clamp_to_taffy");
    let stamps_max_height = arm.contains("style . max_size . height = clamp_to_taffy")
        || arm.contains("style.max_size.height = clamp_to_taffy");

    assert!(
        stamps_min_width && stamps_min_height && stamps_max_width && stamps_max_height,
        "CONTRACT (phase6.6 A7, gap shadow.rs:1565-1632): the `C::ScrollViewport` \
         arm must ALSO stamp the declared min/max clamps onto the viewport node \
         — `style.min_size.width` / `style.min_size.height` AND \
         `style.max_size.width = clamp_to_taffy(...)` / `style.max_size.height = \
         clamp_to_taffy(...)` — sourced from the same sizing the definite-size \
         override reads, so a sized ScrollArea's clip box is clamped (taffy \
         clamps the preferred size by min/max NATIVELY; preferred-size, NOT \
         min==max). The W1b overlay does NOT do this for the ScrollViewport path \
         (it is suppressed), so the clamps MUST live in THIS arm. CURRENT STATE: \
         min_size.width = {mnw}; min_size.height = {mnh}; max_size.width \
         (clamp_to_taffy) = {mxw}; max_size.height (clamp_to_taffy) = {mxh}. \
         (Comments stripped, whitespace squashed, region sliced to the \
         `C::ScrollViewport` arm; only live code in that arm counts.)",
        mnw = stamps_min_width,
        mnh = stamps_min_height,
        mxw = stamps_max_width,
        mxh = stamps_max_height,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A7 part 3 — the ScrollViewport arm ZEROES flex_grow/flex_shrink when a
//              definite/min size is declared (else taffy grow eats the size)
// ─────────────────────────────────────────────────────────────────────────

// GUARD(A7, conditional flex-grow/shrink zeroing): a definite/min MAIN-AXIS
// size on a flex item with `flex_grow: 1.0` is IGNORED — taffy grows the item
// to fill the parent's free main-axis space instead of honoring the declared
// extent. Empirically (Taffy 0.7.7, the pinned version): a non-root flex item
// with `flex_grow: 1.0` + `size.height = Length(250)` in a column with free
// space solves to the FILL height (~440), NOT 250; `min_size.height = 300` +
// `flex_grow: 1.0` solves to 440, NOT 300; only `flex_grow = 0.0` honors 250 /
// floors to 300. So the size/min/max stamps (parts 1+2) are INSUFFICIENT on
// their own — the arm MUST ALSO `Some`-gate `flex_grow` AND `flex_shrink` to
// `0.0` when a definite/min size is declared (keeping the `1.0` fill default
// only when sizing is unset). Without this, the source-presence parts 1+2 would
// green on a stamps-only mechanism while the BEHAVIORAL acceptance gate
// (`seam_p66_scrollarea_definite_and_minmax.rs`: height ~=250 and < the 440
// fill) stays RED — the "RED-for-right-reason yet un-greenable" trap. RED today
// because the arm only emits the unconditional `flex_grow: 1.0`; greens when A7
// adds the conditional zeroing.
/// Slice the SSOT resolver body (comments stripped, whitespace squashed): from
/// `fn resolve_child_sizing` up to the next free fn (`fn dim_to_taffy`).
///
/// **Re-authored by sizing-ssot-40 (flip-to-new-contract, never weaken).** The
/// G11-unify refactor first MOVED the CSZ-1 grow/shrink zeroing OUT of the
/// `C::ScrollViewport` arm into the shared `suppress_flex_on_declared_main_axis`
/// helper; sizing-ssot-40 then RETIRED that helper INTO the ONE composition
/// point `resolve_child_sizing` (its `Csz1Policy::Suppress` path), which the
/// arm now routes through. This witness follows the seam: the contract (grow
/// AND shrink zeroed, gated on a declared main-axis extent) is UNCHANGED, only
/// its home moved — the gate lives in the resolver, the literal zeroing in its
/// seed `compose_flex_grow_shrink`'s `suppress_main_axis` branch.
fn resolver_seam() -> String {
    let shadow_rs = src_file("shadow.rs");
    let helper = slice_between(
        &shadow_rs,
        "shadow.rs",
        "fn resolve_child_sizing",
        "fn dim_to_taffy",
    );
    squash_ws(&strip_comment_lines(helper))
}

/// Slice the `compose_flex_grow_shrink` seed body (comments stripped,
/// whitespace squashed): from its `fn` head up to the CSZ-1 predicate wrapper
/// (`fn layout_style_declares_main_axis_extent`). This is where the literal
/// CSZ-1 zeroing lives after sizing-ssot-40 (the resolver computes the gate and
/// feeds the `suppress_main_axis` flag into this ONE zeroing site).
fn compose_seed() -> String {
    let shadow_rs = src_file("shadow.rs");
    let seed = slice_between(
        &shadow_rs,
        "shadow.rs",
        "fn compose_flex_grow_shrink",
        "fn layout_style_declares_main_axis_extent",
    );
    squash_ws(&strip_comment_lines(seed))
}

#[test]
fn scrollviewport_arm_zeroes_flex_grow_when_sized() {
    let arm = scrollviewport_arm();
    let resolver = resolver_seam();
    let seed = compose_seed();

    // (a) The arm must DELEGATE the main-axis suppression — sizing-ssot-40
    //     routes the arm through the ONE composition point
    //     `resolve_child_sizing` (whose `Csz1Policy::Suppress` path IS the
    //     retired `suppress_flex_on_declared_main_axis` behavior). A raw inline
    //     `style.flex_grow = 0.0` in the arm would ALSO satisfy the contract,
    //     so accept either the delegation OR the inline form.
    let arm_delegates = arm.contains("resolve_child_sizing");
    let arm_inline_zeroes = arm.contains("flex_grow = 0.0") || arm.contains("flex_grow: 0.0");
    let arm_suppresses = arm_delegates || arm_inline_zeroes;

    // (b) The suppression mechanism (wherever it lives) must zero BOTH grow AND
    //     shrink. When the arm delegates, the literal zeroing lives in the
    //     resolver's seed `compose_flex_grow_shrink` (`grow = 0.0; shrink =
    //     0.0;` in the `suppress_main_axis` branch — which ALSO matches an
    //     inline `flex_grow = 0.0` spelling, so a fold-back-inline refactor
    //     stays green); when inline, in the arm.
    let region = if arm_delegates { &seed } else { &arm };
    let zeroes_grow = region.contains("grow = 0.0") || region.contains("grow: 0.0");
    let zeroes_shrink = region.contains("shrink = 0.0") || region.contains("shrink: 0.0");

    // (c) The suppression must be GATED on a declared main-axis extent (not an
    //     unconditional zero that would kill the grow-fill default). After
    //     sizing-ssot-40 the gate is the resolver's `Csz1Policy::Suppress` +
    //     `declares_main_axis_extent` conjunction feeding the seed's
    //     `suppress_main_axis` flag.
    let gate_region = if arm_delegates { &resolver } else { &arm };
    let gated = gate_region.contains("declares_main_axis_extent");
    let policy_gated = !arm_delegates || gate_region.contains("Csz1Policy::Suppress");

    assert!(
        arm_suppresses && zeroes_grow && zeroes_shrink && gated && policy_gated,
        "CONTRACT (phase6.6 A7 + G11 unify + sizing-ssot-40): when a definite/min \
         main-axis size is declared, the `C::ScrollViewport` arm must zero \
         `flex_grow` AND `flex_shrink` — otherwise taffy grows the viewport to \
         fill the parent's free main-axis space and the declared size/floor is \
         IGNORED (empirically Taffy 0.7.7: flex_grow:1.0 + size.height=250 solves \
         to the fill height ~440, NOT 250; only flex_grow=0.0 honors it). The \
         `1.0` fill default stays ONLY when sizing is unset. sizing-ssot-40 \
         retired the standalone suppress helper INTO the SSOT resolver \
         `resolve_child_sizing` (`Csz1Policy::Suppress` gated on \
         `declares_main_axis_extent`, zeroing via the `compose_flex_grow_shrink` \
         seed), which the arm now ROUTES THROUGH. CURRENT STATE: arm suppresses \
         (delegates={ad} | inline={ai}); zeroes grow = {zg}; zeroes shrink = \
         {zs}; gated on declares_main_axis_extent = {g}; Csz1Policy::Suppress \
         gate present = {p}. (Comments stripped, whitespace squashed.)",
        ad = arm_delegates,
        ai = arm_inline_zeroes,
        zg = zeroes_grow,
        zs = zeroes_shrink,
        g = gated,
        p = policy_gated,
    );
}
