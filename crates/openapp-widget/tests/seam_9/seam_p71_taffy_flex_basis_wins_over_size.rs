//! Phase 7.1 **T4-b F1-E fix** — the EXECUTABLE TRIPWIRE for the boundary
//! definiteness predicate's `flex_basis` term. Pins the ACTUAL taffy-0.7.7
//! flex-base semantics DIRECTLY against the vendored solver (openapp-widget
//! already depends on `taffy`), so the derivation comment at
//! `crates/openapp-widget/src/shadow.rs` (the `flex_basis` bullet of the
//! "DEFINITE CLASS, DERIVED EXHAUSTIVELY FROM taffy-0.7.7 SOLVER SEMANTICS"
//! block) is a RUNNABLE claim, not prose: if taffy's basis semantics ever
//! change under a dependency bump, THIS witness fires.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-E TRIPWIRE (is_red = false — a GREEN seam pinning a     ║
//! ║ TRUE taffy-0.7.7 fact). It is LOAD-BEARING for the shadow.rs         ║
//! ║ derivation comment + the `style.flex_basis.is_auto()` predicate       ║
//! ║ term (LOAD-BEARING — F1-F). This is                                     ║
//! ║ the taffy-semantics BACKSTOP; the boundary-path AP#18 lives in the      ║
//! ║ regression witness inv_p71_boundary_intrinsic_fill_basis_warm_cold_equal║
//! ║ .rs. Rigor check here: flip one                                          ║
//! ║ asserted width (e.g. change the childless `300.0` to `800.0`) and the  ║
//! ║ test FAILS, proving the assertion has teeth; restore it.               ║
//! ║ DO NOT delete / `#[ignore]` / weaken either exact-equality assertion / ║
//! ║ swap the shrink-0 grow-0 item for a flexible one / drop the min-content║
//! ║ child (it is the automatic-minimum channel the second leg pins).       ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Why this exists (the council block F1-E, verbatim intent)
//!
//! The round-4 council found the shadow.rs `flex_basis` derivation bullet was
//! FACTUALLY INVERTED about taffy-0.7.7. It claimed taffy resolves the used
//! main size from `size` when definite, treating `basis` as a fallback ONLY
//! when `size` is `Auto` — so a non-`Auto` `basis` "never participates" and is
//! INERT. taffy does the OPPOSITE:
//!
//!   1. **The flex base is `flex_basis.or(main_size)`** — a resolved non-`Auto`
//!      basis WINS over a definite main-axis `size`
//!      (`taffy/src/compute/flexbox.rs:695`:
//!      `if let Some(flex_basis) = flex_basis.or(main_size) { break … }`).
//!      A grow-0/shrink-0 item's used main size IS its clamped flex base, so a
//!      "cannot flex anyway" argument protects nothing.
//!
//!   2. **The automatic-minimum channel** — with `min_size: Auto`
//!      (`style_min_main_size == None`), taffy floors the used main size at the
//!      item's min-content contribution, capped by its specified `size` and
//!      `max_size` (`flexbox.rs:770-800`:
//!      `resolved_minimum_main_size = min_content.maybe_min(size).maybe_min(max)`
//!      then `hypothetical_inner = flex_basis.maybe_clamp(Some(min), max)`). A
//!      min-content child WIDER than the basis raises the used main size ABOVE
//!      the basis — up to the specified `size`.
//!
//! So a boundary carrying a non-`Auto` basis COMMITS a different box than its
//! declared `size`, and a min-content child can raise it further — the exact
//! F1-class divergence. And that basis IS reachable on a boundary-eligible node
//! (the `IntrinsicFill` + overlay channel — F1-F, see the LOAD-BEARING section
//! below): a split boundary's childless fixed proxy pins the basis-collapsed box
//! warm (width 0) while the unflagged cold path, children intact, solves the
//! declared box.
//!
//! # The F1-E predicate term is LOAD-BEARING (council block F1-F — the round-5
//! # "unconstructible no-op" claim was REFUTED by probe)
//!
//! The round-5 authoring of THIS file claimed a non-`Auto` `flex_basis` was
//! "CATEGORICALLY UNCONSTRUCTIBLE on a boundary-eligible node" and the
//! `style.flex_basis.is_auto()` term "flips ZERO
//! outcomes". That was WRONG: it evaluated the `IntrinsicFill` BASE stamp, not
//! the FINAL overlay-mutated style the predicate actually reads. A non-`Auto`
//! basis IS reachable on a boundary-eligible node via the `IntrinsicFill` +
//! overlay channel, using only PUBLIC `Widget` trait hooks:
//!   * the `IntrinsicFill` non-root arm (`shadow.rs`, `style_from_contribution`)
//!     stamps `flex_basis: Length(0.0)` on a base `Auto × Auto` size +
//!     `flex_grow 1` + `flex_shrink 1` box — this BASE stamp does fail the size +
//!     grow + shrink terms (the round-5 argument stopped here);
//!   * BUT the W1b overlay (`shadow.rs`, the `layout_overlay_applies` block —
//!     LAST writer of `style.size`) then stamps `style.size = Length × Length`
//!     from a `Px × Px` `layout_style`, and CSZ-1 (same block) zeroes
//!     `flex_grow` + `flex_shrink` when the declared extent is on the parent's
//!     MAIN axis (width in a `Row`);
//!   * NOTHING resets `flex_basis` — it stays `Length(0)`.
//! So an `IntrinsicFill` + `Px × Px` `layout_style` + `layout_boundary()` widget
//! in a `Row` reaches the predicate with `size Length × Length` + `flex_grow 0`
//! + `flex_shrink 0` + `flex_basis Length(0)`: the size + grow + shrink terms
//! PASS, and ONLY the `flex_basis == Auto` term rejects it. Delete the term and
//! the boundary is wrongly admitted DEFINITE + SPLIT; the split detaches its
//! children and the childless outer proxy's used main size clamps to its flex
//! base `Length(0)` (no child min-content floor survives the detach — the exact
//! taffy semantics legs A/B below pin), collapsing the boundary to width 0.
//!
//! The AP#18-proven RED regression witness for this real, constructible defect
//! is `tests/inv_p71_boundary_intrinsic_fill_basis_warm_cold_equal.rs`
//! (neutralize the term → the flagged boundary collapses to `[0,0,0,120]` vs the
//! connected cold `[0,0,80,120]`; the unflagged control stays green —
//! attribution). THIS file is its taffy-semantics BACKSTOP: it pins the flex-base
//! fact the collapse rests on DIRECTLY (no `Runtime`/arena), so the derivation
//! comment cannot silently rot under a taffy bump.
//!
//! # This witness's rigor (taffy-semantics tripwire)
//!
//! This file's job is the taffy fact, not the boundary-path AP#18 (that lives in
//! the regression witness above). Its rigor is the flip-one-width check
//! documented in the banner: the assertions have teeth (flipping either expected
//! width fails the test), and a taffy dependency bump to a version with the
//! (hypothetical) OLD `size`-wins semantics would flip this GREEN seam RED —
//! exactly its purpose as the derivation comment's runnable backstop.
//!
//! # The probe topology (the defensive-lens probe shape, verbatim)
//!
//! ```text
//!   root  flex Row,  size 1200 × 200,  Definite × Definite available
//!     └─ item  size 800 × 100,  flex_basis = Length(300),
//!              flex_grow = 0,  flex_shrink = 0
//!              (leg A: childless)          ⇒ solved width == 300
//!              (leg B: one min-content     ⇒ solved width == 600
//!                       child, size 600×50, shrink 0)
//! ```
//!
//! Leg A (childless): flex base = `flex_basis.or(main_size) = Some(300)`; the
//! item has no content so its min-content main is 0, `min(0, size 800) = 0`;
//! `hypothetical_inner = 300.clamp(min 0, max ∞) = 300`; grow 0 & shrink 0 ⇒ the
//! used main size stays the clamped base ⇒ **300**, NOT the 800 specified `size`.
//! (If the derivation's INVERTED claim were true, this would be 800.)
//!
//! Leg B (a 600-wide shrink-0 child): the item's min-content main is now 600
//! (the child forces it), `min(600, size 800) = 600`;
//! `hypothetical_inner = 300.clamp(min 600, max ∞) = 600` ⇒ the used main size is
//! floored to **600** — ABOVE the 300 basis, capped by the 800 `size`. The
//! automatic-minimum channel. (If basis simply "won" with no floor, this would
//! be 300; if `size` won, 800.) 600 pins that BOTH channels are live.
//!
//! Both legs were confirmed empirically against `taffy = "=0.7.7"` during
//! authoring (a throwaway probe crate, since deleted).

#![forbid(unsafe_code)]

use taffy::{AvailableSpace, Dimension, Display, FlexDirection, Size, Style, TaffyTree};

/// The item under test: a `Length × Length` `size`, a non-`Auto` `flex_basis`,
/// and a grow-0/shrink-0 flex configuration — the exact shape a boundary would
/// carry if a future path exposed `flex_basis` (which is why the F1-E predicate
/// term guards it). `flex_basis = Length(300)` is DIFFERENT from the `size`
/// width `800`, so the solved width discriminates which one taffy uses.
fn item_style() -> Style {
    Style {
        size: Size {
            width: Dimension::length(800.0),
            height: Dimension::length(100.0),
        },
        flex_basis: Dimension::length(300.0),
        flex_grow: 0.0,
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// Build a `1200 × 200` flex `Row` root containing the item, solve it at a
/// `Definite × Definite` available space (the exact shape OpenApp's window-root
/// solve uses), and return the item's SOLVED main-axis (width) size. `with_child`
/// adds a single `600 × 50` shrink-0 leaf whose definite size forces the item's
/// min-content main width to 600 (the automatic-minimum channel).
fn solved_item_width(with_child: bool) -> f32 {
    let mut tree: TaffyTree<()> = TaffyTree::new();

    let item = if with_child {
        // A 600-wide fixed (shrink-0) child. Its definite `size` IS its
        // min-content contribution, so the item's min-content main becomes 600.
        let child = tree
            .new_leaf(Style {
                size: Size {
                    width: Dimension::length(600.0),
                    height: Dimension::length(50.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            })
            .expect("new_leaf child");
        tree.new_with_children(item_style(), &[child])
            .expect("new_with_children item")
    } else {
        tree.new_leaf(item_style()).expect("new_leaf item")
    };

    let root = tree
        .new_with_children(
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: Dimension::length(1200.0),
                    height: Dimension::length(200.0),
                },
                ..Style::DEFAULT
            },
            &[item],
        )
        .expect("new_with_children root");

    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(1200.0),
            height: AvailableSpace::Definite(200.0),
        },
    )
    .expect("compute_layout");

    tree.layout(item).expect("item layout").size.width
}

/// **LOAD-BEARING (leg A).** A grow-0/shrink-0 item with `size` width 800 but
/// `flex_basis = Length(300)` solves to **300**, NOT 800 — the resolved non-`Auto`
/// `flex_basis` WINS over the definite `size` as the flex base
/// (`taffy/src/compute/flexbox.rs:695`, `flex_basis.or(main_size)`), and grow-0
/// shrink-0 keeps the used main size at the clamped base. This DIRECTLY refutes
/// the (pre-F1-E) shadow.rs derivation claim that taffy resolves the used main
/// size from `size` when definite and `basis` "never participates".
#[test]
fn flex_basis_wins_over_definite_size_childless() {
    let w = solved_item_width(false);
    assert_eq!(
        w, 300.0,
        "TAFFY SEMANTICS DRIFT (F1-E): a grow-0/shrink-0 flex item with \
         `size.width == 800` but `flex_basis == Length(300)` solved to {w}, \
         expected 300 — the resolved non-Auto `flex_basis` must WIN over the \
         definite `size` as the flex base (flexbox.rs:695 `flex_basis.or(main_size)`). \
         If this is 800, taffy now resolves the used main size from `size` when \
         definite (the OLD, inverted claim the F1-E fix REMOVED from the shadow.rs \
         derivation) — the boundary definiteness `flex_basis` predicate term and \
         its derivation comment must be re-audited against the new taffy. \
         Do NOT weaken this assertion."
    );
}

/// **LOAD-BEARING (leg B).** The SAME item, now with a 600-wide shrink-0
/// min-content child, solves to **600** — the automatic-minimum channel
/// (`min_size: Auto` ⇒ the used main size is floored at the item's min-content
/// contribution, capped by its specified `size`; `flexbox.rs:770-800`). The
/// 600-wide child raises the item's min-content main to 600, and
/// `flex_basis(300).clamp(min 600, max ∞) == 600`, capped below the 800 `size`.
/// This pins that a non-`Auto` basis is deviated UPWARD by content — the second,
/// independent channel by which a basis-carrying boundary would diverge warm/cold.
#[test]
fn flex_basis_floored_by_automatic_minimum_with_min_content_child() {
    let w = solved_item_width(true);
    assert_eq!(
        w, 600.0,
        "TAFFY SEMANTICS DRIFT (F1-E): a grow-0/shrink-0 flex item with \
         `flex_basis == Length(300)` and a 600-wide shrink-0 min-content child \
         solved to {w}, expected 600 — the automatic-minimum channel \
         (min_size Auto ⇒ min-content floor capped by the specified `size`; \
         flexbox.rs:770-800) must raise the used main size to the child's \
         min-content 600, above the 300 basis and below the 800 `size`. If this \
         is 300 the automatic-minimum floor is gone; if 800 the specified `size` \
         now wins — either way the shadow.rs `flex_basis` derivation + predicate \
         term must be re-audited against the new taffy. Do NOT weaken this \
         assertion or drop the min-content child."
    );
}
