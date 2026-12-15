//! **sizing-ssot-40 (S4) — the TABLE-TUPLE UNIT LOCK.** Pins the exact
//! `(grow, shrink, align_self)` tuple `family_sizing_defaults` returns for
//! EVERY `TaffyStyleContribution` family × root × [`SizingPath`] cell —
//! INCLUDING the two NAMED `None`-leaf entries (arena `shrink 1.0` rewrap
//! contract vs detached `shrink 0.0` tight-pin contract). This is the
//! executable form of the INDEX §D8 decision: the historical arena/detached
//! measure-leaf shrink DIVERGENCE is not silently mirrored any more — it is
//! visible, co-located, PINNED data, and this lock REDs if anyone "unifies"
//! (or accidentally drifts) either cell without a deliberate re-bless.
//!
//! Companion guards:
//! * `spec_red_ssot_resolve_child_sizing.rs` — the (greened) source-presence
//!   witness that the table + resolver exist and are WIRED;
//! * `behav_ssot_family_default_parity.rs` (openapp-widgets) — absolute
//!   committed-rect geometry on BOTH paths per family (a single-table flip
//!   that moves both paths together still REDs there);
//! * `cardb_detached_arena_flex_parity.rs` — the 22-arm arena↔detached matrix.
//!
//! Registry → docs/build/sizing-ssot/INDEX.md (entry S4, card sizing-ssot-40).

use openapp_geo::Alignment;
use openapp_widget::{
    family_sizing_defaults, AlignItems, FamilySizingDefaults, FlexDirection, SelfAlign, SizingPath,
    TaffyStyleContribution as C,
};

/// Shorthand for the expected tuple.
fn exp(grow: f32, shrink: f32, align_self: Option<SelfAlign>) -> FamilySizingDefaults {
    FamilySizingDefaults {
        grow,
        shrink,
        align_self,
    }
}

/// One representative constructor per contribution family (field payloads are
/// irrelevant to the family row — the table matches on the variant only).
fn families() -> Vec<(&'static str, C)> {
    vec![
        (
            "FlexContainer",
            C::flex(FlexDirection::Row).with_align(AlignItems::Start),
        ),
        (
            "FillContainer",
            C::fill()
                // The DELIBERATE fill row. The `.with_pass_through(true)` flavor
                // is a path-DIVERGENT cell at sizing-ssot-01 (detached hug
                // anchor) and is pinned separately in LOCK 4 below, NOT here
                // (LOCK 1 asserts path-invariance).
                .with_anchor(Alignment::TopLeft),
        ),
        ("GrowSpacer", C::GrowSpacer),
        ("FixedSpacer", C::fixed_spacer(8.0)),
        ("GridContainer", C::grid(Vec::new(), Vec::new())),
        (
            "StructuralContainer",
            C::structural(openapp_widget::OwnSize::Auto, Vec::new()),
        ),
        ("ScrollViewport", C::scroll_viewport(None, false)),
        ("IntrinsicFill", C::IntrinsicFill),
    ]
}

/// The expected NON-ROOT tuple per family — the table's rustdoc table, row by
/// row. Identical on BOTH paths for every `Some(contribution)` family (the
/// lockstep contract); only the `None` leaf diverges by path (pinned below).
fn expected_non_root(name: &str) -> FamilySizingDefaults {
    match name {
        // The FILL family: grow-to-fill + cross-fill by default.
        "FillContainer" | "ScrollViewport" | "IntrinsicFill" => {
            exp(1.0, 1.0, Some(SelfAlign::Stretch))
        }
        // Grows (slack absorption) but does not cross-fill.
        "GrowSpacer" => exp(1.0, 1.0, None),
        // Definite intrinsic box: neither grows nor Taffy-shrinks (DEFECT-A).
        "FixedSpacer" => exp(0.0, 0.0, None),
        // taffy's in-flow default.
        "FlexContainer" | "GridContainer" | "StructuralContainer" => exp(0.0, 1.0, None),
        other => panic!("unknown family {other:?} — extend the unit lock"),
    }
}

// LOCK 1 — every `Some(contribution)` family row, NON-root, on BOTH paths:
// the tuples match the pinned table AND the two paths agree cell-for-cell
// (the CARD-B lockstep contract, now BY CONSTRUCTION but pinned anyway so a
// future per-path special-case cannot creep in silently).
#[test]
fn family_rows_non_root_pinned_and_path_invariant() {
    for (name, contribution) in families() {
        let want = expected_non_root(name);
        for path in [SizingPath::Arena, SizingPath::Detached] {
            let got = family_sizing_defaults(Some(&contribution), false, path);
            assert_eq!(
                got, want,
                "family {name} (non-root, {path:?}): family_sizing_defaults tuple \
                 drifted from the pinned sizing-ssot-40 table"
            );
        }
    }
}

// LOCK 2 — the ROOT halves: grow/shrink are unchanged at the root, and the
// FILL family's cross-fill `Stretch` collapses to `None` (align_self is inert
// at the window root — no parent flex line; the definite viewport pin governs
// — and the table emits `None` to keep byte-identity with the old root arms).
#[test]
fn family_rows_root_drop_fill_family_align_self_only() {
    for (name, contribution) in families() {
        let non_root = expected_non_root(name);
        let want_root = FamilySizingDefaults {
            align_self: match name {
                "FillContainer" | "ScrollViewport" | "IntrinsicFill" => None,
                _ => non_root.align_self,
            },
            ..non_root
        };
        for path in [SizingPath::Arena, SizingPath::Detached] {
            let got = family_sizing_defaults(Some(&contribution), true, path);
            assert_eq!(
                got, want_root,
                "family {name} (ROOT, {path:?}): the root half must differ from \
                 non-root ONLY by the FILL family's align_self collapsing to None"
            );
        }
    }
}

// LOCK 3 — THE TWO NAMED None-leaf entries (INDEX §D8, the load-bearing
// decision). The no-contribution measure leaf is the ONE cell where the paths
// diverge, ON PURPOSE, as pinned data:
//   * ARENA    (0.0, 1.0, None) — main-axis SHRINKABLE so a Row/Column
//     resolves the leaf to the proposed width and the measure context rewraps
//     (`redx_p413_row-shrink-rewrap-spill`);
//   * DETACHED (0.0, 0.0, None) — the ephemeral leaf's pre-measured intrinsic
//     is pinned tight (min == max), the CARD-B tight-constraint contract.
// Behavioral unification is OUT of S4 scope; anyone merging these cells must
// re-bless this lock deliberately.
#[test]
fn none_leaf_entries_pin_the_arena_detached_shrink_divergence() {
    let arena = family_sizing_defaults(None, false, SizingPath::Arena);
    let detached = family_sizing_defaults(None, false, SizingPath::Detached);

    assert_eq!(
        arena,
        exp(0.0, 1.0, None),
        "ARENA None-leaf entry drifted: the measure leaf must stay main-axis \
         shrinkable (shrink 1.0) — the rewrap contract"
    );
    assert_eq!(
        detached,
        exp(0.0, 0.0, None),
        "DETACHED None-leaf entry drifted: the ephemeral measure leaf must stay \
         intrinsic-tight (shrink 0.0) — the CARD-B tight-constraint contract"
    );
    // The divergence itself, stated positively: exactly the shrink cell.
    assert_eq!(arena.grow, detached.grow, "None-leaf grow must NOT diverge");
    assert_eq!(
        arena.align_self, detached.align_self,
        "None-leaf align_self must NOT diverge"
    );
    assert_ne!(
        arena.shrink, detached.shrink,
        "the D8 divergence VANISHED: if the None-leaf shrink cells were \
         deliberately unified, re-bless this lock (and the behavioral \
         contracts it names) in the same change — do not let them drift \
         together silently"
    );
    // Root flavor of the None row: identical (no align_self to drop).
    for path in [SizingPath::Arena, SizingPath::Detached] {
        assert_eq!(
            family_sizing_defaults(None, true, path),
            family_sizing_defaults(None, false, path),
            "None-leaf ({path:?}): root and non-root rows must be identical"
        );
    }
}

// LOCK 4 — the sizing-ssot-01 DETACHED pass-through hug entry. A transparent
// reactive wrapper (`FillContainer { pass_through: true }` — `Dynamic`/
// `ReactiveBranch`) on the DETACHED ephemeral path is always the CHILDLESS
// shape (a mounted wrapper cannot occur there), so its base is HUG:
//   grow 0.0 (hug main), shrink 1.0 (hug means grow 0, NOT shrink 0 — D3),
//   align_self Stretch non-root (cross Stretch kept unconditionally — inert,
//   preserves the scroll-wrap/severance contract) / None at root.
// This is the parity anchor the arena's childless wrapper is pinned EQUAL to
// (the `C::FillContainer` arm stamps hug for a transparent wrapper; w5-150
// retired `resolve_pass_through_fill` — a wrapper with a child takes the
// child's flex-item style). The ARENA cell deliberately stays on the
// FILL row — PERMANENTLY (re-blessed at sizing-ssot-02): a pass-through
// wrapper's arena grow is never a blanket table cell; the `C::FillContainer`
// arm derives it PER NODE from the built child (the -02 resolver + the
// physical-axis mapping), while `fam.shrink`/`fam.align_self` still come from
// this fill row (shrink 1, Stretch non-root — kept in every pass-through
// outcome). A blanket arena hug cell would be the "hardcode pass_through →
// hug" mutant the S1 lockstep seam arm (a) kills.
#[test]
fn pass_through_detached_hug_entry_and_arena_inertness() {
    let pass_through = C::fill()
        .with_anchor(Alignment::TopLeft)
        .with_pass_through(true);
    // DETACHED: the hug anchor.
    assert_eq!(
        family_sizing_defaults(Some(&pass_through), false, SizingPath::Detached),
        exp(0.0, 1.0, Some(SelfAlign::Stretch)),
        "DETACHED pass-through entry drifted: the childless-shape hug anchor \
         must stay (grow 0, shrink 1, Stretch)"
    );
    assert_eq!(
        family_sizing_defaults(Some(&pass_through), true, SizingPath::Detached),
        exp(0.0, 1.0, None),
        "DETACHED pass-through ROOT entry: align_self collapses to None like \
         every fill-family root row"
    );
    // ARENA: byte-identical to the deliberate fill row — permanently. The -02
    // resolver derives the pass-through grow per node in the arm; the TABLE's
    // arena cell stays the fill base (its shrink/align_self halves are what
    // the arm still reads for a pass-through node).
    assert_eq!(
        family_sizing_defaults(Some(&pass_through), false, SizingPath::Arena),
        exp(1.0, 1.0, Some(SelfAlign::Stretch)),
        "ARENA pass-through cell moved off the fill base — the arena table cell \
         must STAY the fill row (the sizing-ssot-02 resolver derives grow per \
         node in the C::FillContainer arm; a blanket arena hug cell is the \
         lockstep-arm-(a) mutant)"
    );
}
