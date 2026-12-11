//! **`Row::justify(SpaceAround|SpaceEvenly)` is DIRECTION-SAFE end-to-end:
//! under `Rtl` the painted distribution is the exact mirror of `Ltr` — the
//! occupied slots are unchanged and only the child order flips.**
//!
//! # Why this test is not redundant with the layout-crate RTL witness
//!
//! `openapp-layout/tests/spec_justify_space_modes_rtl_axis_symmetry.rs` pins
//! direction-invariance at the LIVE converter (`to_taffy_justify_content`).
//! But the live converter is **not what paints**. Committed bounds come from
//! the SHADOW tree, which reaches taffy through an entirely separate mapper
//! chain (`justify_to_style` → `JustifyContent` → `shadow.rs::to_taffy_justify`)
//! that applies its OWN `Rtl -> RowReverse` axis flip.
//!
//! Those two chains once DISAGREED on `Start`/`End` — the shadow mapper used
//! the absolute, reverse-blind `taffy::JustifyContent::START` while the live
//! converter used the flex-relative `FlexStart` — so an `Rtl` row painted with
//! the cluster on the wrong edge. That defect was found BY this file's control
//! arm and is fixed (`27feeeec0`); the two chains now agree on all six modes,
//! pinned by `shadow.rs`'s `agrees_with_the_openapp_layout_live_converter_on_
//! every_mode` unit and by `behav_justify_start_end_rtl_anchor.rs`.
//!
//! The lesson stands regardless: direction-safety of `SpaceAround`/`SpaceEvenly`
//! has to be proven on the path that actually RENDERS, not merely on the
//! converter — the converter was correct the whole time the painted frame was
//! wrong.
//!
//! # Fixture — asymmetric children, deliberately
//!
//! The two children have DIFFERENT main-axis extents (30px and 60px). This is
//! load-bearing: with equal-sized children a reversal is INVISIBLE (the slot
//! set is unchanged and the children are interchangeable), so an equal-sized
//! fixture cannot distinguish "the axis reversed" from "direction was ignored
//! entirely". Unequal children make the child→slot mapping observable.
//!
//! Ink is read off the rasterized frame (opaque `Avatar` squircles, the same
//! host-independent fixture the shipped justify pixel probe uses) at the
//! avatars' mid-height scan line. The observable is the ORDERED list of ink
//! RUNS — structure and position, never exact colors.
//!
//! # The oracle (parent 240, children A=30 then B=60, gap 0 ⇒ slack 150)
//!
//! | mode          | LTR runs                | RTL runs                |
//! |---------------|-------------------------|-------------------------|
//! | `SpaceAround` | A@[37,67]  B@[142,202]  | B@[37,97]  A@[172,202]  |
//! | `SpaceEvenly` | A@[50,80]  B@[130,190]  | B@[50,110] A@[160,190]  |
//!
//! Both directions occupy the same OUTER envelope and obey the same
//! distribution rule; only which child sits in which slot flips. Asserted as:
//! the ink envelope `[first_ink, last_ink)` is direction-INVARIANT, while the
//! internal run WIDTHS reverse (30,60 → 60,30) — proving the axis really did
//! reverse rather than direction being ignored.
//!
//! Run:
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_justify_space_modes_direction_safe
//! ```
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=widgets×flex-justify×direction×pixel; kind=correctness; mechanism=
//! through-the-real-shadow-tree-paint-path-SpaceAround-and-SpaceEvenly-under-
//! Rtl-must-paint-the-same-ink-ENVELOPE-as-Ltr-while-REVERSING-the-child-order-
//! proving-the-symmetric-modes-are-direction-safe-on-the-path-that-actually-
//! renders-not-merely-at-the-converter`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{LayoutDirection, Size};
use openapp_layout::JustifyContent;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;
use openapp_widgets::{avatar, row, AvatarShape};

/// Main-axis extent of the Row (logical px).
const MAIN: f32 = 240.0;
/// Cross-axis extent of the window (logical px).
const CROSS: f32 = 100.0;
/// Child A's edge length. Child B is `2 × SMALL` — see the module doc on why
/// the children must be UNEQUAL.
const SMALL: f32 = 30.0;
const LARGE: f32 = 60.0;
/// Per-channel tolerance separating an avatar fill from the window clear.
const CLEAR_TOL: i32 = 24;
/// Logical-px tolerance on ink-run boundaries (AA + the squircle's corner
/// radius nibble the extreme edges of a run, never its middle).
const EPS: f32 = 3.0;
/// Gap used ONLY by the `Start` control. `Start` packs the children FLUSH, so at
/// gap 0 their ink is contiguous and merges into a single run — the child order
/// becomes unreadable. A 20px gap (well above the 8px glyph-AA merge threshold)
/// separates them without touching the anchoring question the control asks.
const CONTROL_GAP: f32 = 20.0;

/// Render a `Row` of one SMALL then one LARGE opaque avatar under `justify` +
/// `dir`, and return the ink runs on the avatars' mid-height scan line as
/// `(start, end)` pairs in LOGICAL px, left-to-right.
///
/// Runs shorter than 4 logical px are dropped: each avatar renders an initial
/// glyph over its fill, and the glyph's anti-aliased interior can split one
/// avatar's solid run into a few sub-runs. Merging across gaps < 8px rejoins
/// them, so each avatar yields exactly ONE run.
fn ink_runs(justify: JustifyContent, dir: LayoutDirection, gap: f32) -> Vec<(f32, f32)> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            row()
                .justify(justify)
                .gap(gap)
                .child(
                    avatar("A".to_string())
                        .size(SMALL)
                        .shape(AvatarShape::Squircle)
                        .color_seed(11),
                )
                .child(
                    avatar("B".to_string())
                        .size(LARGE)
                        .shape(AvatarShape::Squircle)
                        .color_seed(222),
                ),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: MAIN,
            height: CROSS,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let (pw, ph) = h.physical_size();
    let scale = pw as f32 / MAIN;
    let clear = h.pixel_at(pw - 1, ph - 1);
    // Scan at the SMALL avatar's mid-height: both avatars top-align, so this
    // line crosses BOTH (the LARGE one is taller, never shorter).
    let scan_y = ((SMALL * scale) / 2.0) as u32;
    let is_ink = |p: [u8; 4]| {
        !((p[0] as i32 - clear[0] as i32).abs() <= CLEAR_TOL
            && (p[1] as i32 - clear[1] as i32).abs() <= CLEAR_TOL
            && (p[2] as i32 - clear[2] as i32).abs() <= CLEAR_TOL)
    };

    // Collect raw physical runs.
    let mut raw: Vec<(u32, u32)> = Vec::new();
    let mut start: Option<u32> = None;
    for x in 0..pw {
        match (is_ink(h.pixel_at(x, scan_y)), start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                raw.push((s, x));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        raw.push((s, pw));
    }

    // Merge runs separated by < 8 logical px (glyph AA splits inside ONE
    // avatar), then drop anything still shorter than 4 logical px.
    let merge_gap = 8.0 * scale;
    let min_len = 4.0 * scale;
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (s, e) in raw {
        match merged.last_mut() {
            Some((_, pe)) if (s as f32) - (*pe as f32) < merge_gap => *pe = e,
            _ => merged.push((s, e)),
        }
    }
    merged
        .into_iter()
        .filter(|(s, e)| (*e as f32 - *s as f32) >= min_len)
        .map(|(s, e)| (s as f32 / scale, e as f32 / scale))
        .collect()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPS
}

/// `[first_ink_start, last_ink_end)` — the outer envelope the children occupy.
fn envelope(runs: &[(f32, f32)]) -> (f32, f32) {
    (runs[0].0, runs[runs.len() - 1].1)
}

fn widths(runs: &[(f32, f32)]) -> Vec<f32> {
    runs.iter().map(|(s, e)| e - s).collect()
}

/// Assert the fixture produced exactly two clean runs whose widths are the two
/// avatar sizes in SOME order — the precondition for every claim below.
fn check_fixture(runs: &[(f32, f32)], label: &str) {
    assert_eq!(
        runs.len(),
        2,
        "{label}: expected exactly TWO ink runs (one per avatar), got {n}: {runs:?}. \
         If the runs fragmented, the glyph-AA merge heuristic needs widening; if there is \
         one run, the two avatars are touching and their order cannot be read.",
        n = runs.len(),
    );
    let w = widths(runs);
    let mut sorted = w.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert!(
        approx(sorted[0], SMALL) && approx(sorted[1], LARGE),
        "{label}: the two ink runs must measure {SMALL}px and {LARGE}px (the two avatar \
         sizes) in some order; got widths {w:?} from runs {runs:?}. A different width means \
         a child grew/shrank and the order assertions below would be meaningless.",
    );
}

// ─────────────────────────────────────────────────────────────────────
// The two new modes are DIRECTION-SAFE through the real paint path.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=correctness; mechanism=under-Rtl-Row-justify-SpaceAround-and-SpaceEvenly-must-paint-the-SAME-outer-ink-envelope-as-Ltr-while-REVERSING-the-child-order-30/60-becomes-60/30-proving-the-shadow-tree-paint-path-treats-them-as-axis-symmetric
#[test]
fn space_modes_paint_a_direction_invariant_envelope_with_reversed_children() {
    on_main(|| {
        for j in [JustifyContent::SpaceAround, JustifyContent::SpaceEvenly] {
            let ltr = ink_runs(j, LayoutDirection::Ltr, 0.0);
            let rtl = ink_runs(j, LayoutDirection::Rtl, 0.0);
            check_fixture(&ltr, &format!("{j:?} LTR"));
            check_fixture(&rtl, &format!("{j:?} RTL"));

            // (a) The outer ENVELOPE is direction-invariant. The distribution
            //     rule places the cluster identically; only the occupants swap.
            let (l0, l1) = envelope(&ltr);
            let (r0, r1) = envelope(&rtl);
            assert!(
                approx(l0, r0) && approx(l1, r1),
                "{j:?} is axis-symmetric, so reversing the main axis must map its \
                 distribution onto ITSELF: the painted ink ENVELOPE must be identical \
                 under Ltr and Rtl. Got Ltr [{l0}, {l1}) vs Rtl [{r0}, {r1}).\n  \
                 ltr runs = {ltr:?}\n  rtl runs = {rtl:?}\n\
                 If the envelope MOVED, this mode is being treated as direction-RESOLVED \
                 (like Start/End) on the shadow/paint path.",
            );

            // (b) The child ORDER really did reverse — widths go (30,60) under
            //     Ltr and (60,30) under Rtl. Without this, (a) would also pass
            //     if direction were ignored ENTIRELY.
            let lw = widths(&ltr);
            let rw = widths(&rtl);
            assert!(
                approx(lw[0], SMALL) && approx(lw[1], LARGE),
                "{j:?} Ltr: children must paint in DECLARATION order (A={SMALL}px then \
                 B={LARGE}px); got widths {lw:?}.",
            );
            assert!(
                approx(rw[0], LARGE) && approx(rw[1], SMALL),
                "{j:?} Rtl: the main axis must REVERSE, so child B ({LARGE}px) paints \
                 FIRST (leftmost) and A ({SMALL}px) second; got widths {rw:?}. If these \
                 are still ({SMALL}, {LARGE}) the Rtl -> RowReverse axis flip never \
                 reached the shadow tree, and assertion (a) passed VACUOUSLY (an ignored \
                 direction trivially preserves the envelope).",
            );

            // (c) The DEFINING rule still holds under Rtl: SpaceAround's edges
            //     are half its inter-child gap; SpaceEvenly's are equal to it.
            let lead = rtl[0].0;
            let gap = rtl[1].0 - rtl[0].1;
            let trail = MAIN - rtl[1].1;
            assert!(
                approx(lead, trail),
                "{j:?} under Rtl must stay edge-symmetric: leading {lead} vs trailing \
                 {trail}.",
            );
            match j {
                JustifyContent::SpaceAround => assert!(
                    approx(gap, 2.0 * lead),
                    "SpaceAround under Rtl: the inter-child gap ({gap}) must be TWICE the \
                     edge ({lead}). If gap == edge, the reversal turned it into \
                     SpaceEvenly.",
                ),
                JustifyContent::SpaceEvenly => assert!(
                    approx(gap, lead),
                    "SpaceEvenly under Rtl: the inter-child gap ({gap}) must EQUAL the \
                     edge ({lead}). If gap == 2×edge, the reversal turned it into \
                     SpaceAround.",
                ),
                _ => unreachable!(),
            }
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// CONTROL — the envelope-invariance property is a REAL discriminator.
// ─────────────────────────────────────────────────────────────────────

/// `Start` must NOT satisfy envelope-invariance: it is direction-RESOLVED, so
/// under `Rtl` its whole cluster RELOCATES to the opposite edge. That is what
/// makes the symmetric-mode assertions above non-vacuous — they hold a property
/// that a direction-resolved mode measurably fails.
///
/// **History.** This control originally CHARACTERIZED a real divergence: the
/// shadow mapper resolved `Start` to the ABSOLUTE, reverse-blind
/// `taffy::JustifyContent::START` while `openapp-layout`'s live converter
/// resolved it to the flex-relative `FlexStart` (FIX-5). Because the shadow tree
/// is what paints, an `Rtl` `Start` row hugged the physical LEFT instead of the
/// trailing edge. That defect is now FIXED — `shadow.rs::to_taffy_justify` maps
/// `Start -> FlexStart` / `End -> FlexEnd`, and the two chains agree on every
/// mode. This test now asserts the CORRECT behavior: the cluster moves.
///
/// The dedicated witness for the fix is
/// `behav_justify_start_end_rtl_anchor.rs`, which pins the exact anchors on both
/// axes plus the LTR non-regression guard.
// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=control; mechanism=Start-under-Rtl-both-reverses-the-child-order-AND-relocates-its-whole-cluster-to-the-opposite-physical-edge-so-it-measurably-FAILS-the-envelope-invariance-property-that-the-axis-symmetric-modes-satisfy-proving-that-property-is-a-real-discriminator
#[test]
fn control_start_relocates_its_cluster_under_rtl() {
    on_main(|| {
        let ltr = ink_runs(JustifyContent::Start, LayoutDirection::Ltr, CONTROL_GAP);
        let rtl = ink_runs(JustifyContent::Start, LayoutDirection::Rtl, CONTROL_GAP);
        check_fixture(&ltr, "Start LTR");
        check_fixture(&rtl, "Start RTL");

        // The axis flip reaches the shadow tree: child order reverses.
        let rw = widths(&rtl);
        assert!(
            approx(rw[0], LARGE) && approx(rw[1], SMALL),
            "Start under Rtl must reverse the child order (B={LARGE}px paints leftmost); \
             got widths {rw:?}. If it does not, the shadow tree ignores LayoutDirection \
             entirely and the direction-safety claims in this file are all vacuous.",
        );

        // THE DISCRIMINATOR: unlike the axis-symmetric modes, Start's whole
        // CLUSTER relocates — Ltr packs it flush-left, Rtl packs it flush-right.
        let (l0, l1) = envelope(&ltr);
        let (r0, r1) = envelope(&rtl);
        assert!(
            !(approx(l0, r0) && approx(l1, r1)),
            "CONTROL FAILED — `Start` satisfied envelope-invariance (Ltr [{l0}, {l1}) == \
             Rtl [{r0}, {r1})), the very property that is supposed to SEPARATE the \
             axis-symmetric modes from the direction-resolved ones. Start is \
             direction-RESOLVED (FlexStart), so under Rtl its cluster must move to the \
             trailing edge.\n\
             If this fires, `shadow.rs::to_taffy_justify` has regressed to the ABSOLUTE, \
             reverse-blind `taffy::JustifyContent::START` — and every symmetric-mode \
             assertion in this file is now VACUOUS.",
        );
        // And it moved to the TRAILING (physical RIGHT) edge specifically.
        assert!(
            r1 > l1 + EPS,
            "Start under Rtl must pack the cluster at the TRAILING (physical RIGHT) edge, \
             so its envelope end ({r1}) must sit strictly right of the Ltr one ({l1}).",
        );
    });
}
