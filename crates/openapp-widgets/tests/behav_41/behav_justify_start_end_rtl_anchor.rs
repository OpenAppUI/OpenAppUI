//! **`Row::justify(Start)` / `justify(End)` must anchor the child cluster on
//! the LOGICAL main-axis edge under `Rtl` — the FIX-5 contract, on the path
//! that actually paints.**
//!
//! # The defect this pins
//!
//! `justify` reaches taffy down two INDEPENDENT chains:
//!
//! ```text
//!   LIVE   → openapp_layout::to_taffy_justify_content
//!              Start -> taffy::JustifyContent::FLEX_START   (flex-relative, reverse-AWARE)
//!   SHADOW → shadow.rs::to_taffy_justify
//!              Start -> taffy::JustifyContent::START       (ABSOLUTE, reverse-BLIND)
//! ```
//!
//! FIX-5 moved the LIVE converter to the flex-relative `FlexStart`/`FlexEnd` so
//! that logical `Start` follows the `Rtl -> RowReverse` main-axis reversal. It
//! was **never propagated to `shadow.rs`** — and the shadow tree is what
//! governs committed bounds and therefore what paints. `shadow.rs` *does* apply
//! the axis flip (`to_taffy_axis_with_direction`, `Row` + `Rtl` → `RowReverse`),
//! so the child ORDER reverses correctly; only the cluster ANCHOR stayed
//! reverse-blind. The result:
//!
//!   * live layout says an `Rtl` `Start` cluster packs at the physical RIGHT;
//!   * the painted frame packs it at the physical LEFT.
//!
//! In an RTL locale a `Start`-justified row therefore hugs the wrong edge.
//!
//! # Why it hid for so long
//!
//! With EQUAL-SIZED children a reversal is invisible: the occupied slot set is
//! unchanged and the children are interchangeable, so a reverse-blind anchor
//! and a correct one paint identical frames. This fixture uses UNEQUAL children
//! (30px and 60px) precisely so the child→slot mapping is observable.
//!
//! # Oracle (parent 240, children A=30 then B=60, gap 20 ⇒ content 110, slack 130)
//!
//! | mode    | LTR cluster | RTL cluster (CORRECT)        | RTL cluster (the BUG) |
//! |---------|-------------|------------------------------|-----------------------|
//! | `Start` | `[0, 110]`  | `[130, 240]` (trailing/RIGHT)| `[0, 110]`            |
//! | `End`   | `[130, 240]`| `[0, 110]`   (leading/LEFT)  | `[130, 240]`          |
//!
//! Under `Rtl` the cluster must MOVE to the opposite edge. The bug is exactly
//! "the cluster did not move", so asserting the moved envelope is a direct,
//! non-vacuous RED at HEAD.
//!
//! LTR is asserted too, as the NON-REGRESSION guard: taffy defines
//! `FlexStart ≡ Start` whenever the direction is not reversed, so the fix must
//! leave every LTR frame byte-identical.
//!
//! Run:
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_justify_start_end_rtl_anchor
//! ```
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=widgets×flex-justify×direction×pixel; kind=correctness; mechanism=under-
//! Rtl-a-Start-justified-Row-must-pack-its-cluster-at-the-TRAILING-physical-RIGHT-
//! edge-and-an-End-justified-Row-at-the-LEADING-physical-LEFT-edge-because-
//! shadow-rs-must-map-logical-Start-End-to-the-flex-relative-FlexStart-FlexEnd-
//! like-openapp-layout-already-does-while-every-Ltr-frame-stays-byte-identical`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_geo::{LayoutDirection, Size};
use openapp_layout::JustifyContent;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;
use openapp_widgets::{avatar, row, AvatarShape};

const MAIN: f32 = 240.0;
const CROSS: f32 = 100.0;
/// The children are UNEQUAL on purpose — see the module doc.
const SMALL: f32 = 30.0;
const LARGE: f32 = 60.0;
/// Separates the two children so their ink runs never merge (the glyph-AA merge
/// threshold below is 8px).
const GAP: f32 = 20.0;
/// Total main-axis extent the cluster occupies: 30 + 20 + 60.
const CONTENT: f32 = SMALL + GAP + LARGE;
const CLEAR_TOL: i32 = 24;
/// Logical-px tolerance on ink boundaries (AA + squircle corner radius).
const EPS: f32 = 3.0;

/// Ink runs on the avatars' mid-height scan line, as `(start, end)` logical-px
/// pairs, left-to-right. One run per avatar.
fn ink_runs(justify: JustifyContent, dir: LayoutDirection) -> Vec<(f32, f32)> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            row()
                .justify(justify)
                .gap(GAP)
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
    let scan_y = ((SMALL * scale) / 2.0) as u32;
    let is_ink = |p: [u8; 4]| {
        !((p[0] as i32 - clear[0] as i32).abs() <= CLEAR_TOL
            && (p[1] as i32 - clear[1] as i32).abs() <= CLEAR_TOL
            && (p[2] as i32 - clear[2] as i32).abs() <= CLEAR_TOL)
    };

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

    // Rejoin the sub-runs the avatar's initial glyph carves out of its own fill,
    // then drop anything still too short to be an avatar.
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

/// `[first_ink_start, last_ink_end)` — the cluster's outer envelope.
fn cluster(justify: JustifyContent, dir: LayoutDirection) -> (f32, f32) {
    let runs = ink_runs(justify, dir);
    assert_eq!(
        runs.len(),
        2,
        "fixture: {justify:?}/{dir:?} must paint exactly two ink runs (one per avatar), \
         got {n}: {runs:?}",
        n = runs.len(),
    );
    let w: Vec<f32> = runs.iter().map(|(s, e)| e - s).collect();
    let mut sorted = w.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    assert!(
        approx(sorted[0], SMALL) && approx(sorted[1], LARGE),
        "fixture: {justify:?}/{dir:?} — the two ink runs must measure {SMALL}px and \
         {LARGE}px in some order; got widths {w:?} from {runs:?}.",
    );
    (runs[0].0, runs[1].1)
}

/// The cluster's leading physical edge under LTR (all slack trails).
const FLUSH_LEFT: (f32, f32) = (0.0, CONTENT); // [0, 110)
/// The cluster's trailing physical edge (all slack leads).
const FLUSH_RIGHT: (f32, f32) = (MAIN - CONTENT, MAIN); // [130, 240)

// ─────────────────────────────────────────────────────────────────────
// (1) THE FIX — under Rtl the logical Start cluster packs at the
//     TRAILING (physical RIGHT) edge.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=correctness; mechanism=under-Rtl-a-Start-justified-Row-must-pack-its-child-cluster-at-the-TRAILING-physical-RIGHT-edge-because-logical-Start-must-follow-the-RowReverse-main-axis-reversal-via-flex-relative-FlexStart
#[test]
fn rtl_start_packs_the_cluster_at_the_trailing_right_edge() {
    on_main(|| {
        let (s, e) = cluster(JustifyContent::Start, LayoutDirection::Rtl);
        assert!(
            approx(s, FLUSH_RIGHT.0) && approx(e, FLUSH_RIGHT.1),
            "Under Rtl, logical `justify(Start)` must pack the cluster at the TRAILING \
             (physical RIGHT) edge — envelope [{want0}, {want1}) — got [{s}, {e}).\n\
             An envelope of [{l0}, {l1}) means `shadow.rs::to_taffy_justify` is still \
             mapping logical Start to the ABSOLUTE, reverse-blind \
             `taffy::JustifyContent::START` instead of the flex-relative `FlexStart`. \
             `openapp-layout`'s converter already does the right thing (FIX-5); the \
             shadow tree — which is what PAINTS — was never updated.",
            want0 = FLUSH_RIGHT.0,
            want1 = FLUSH_RIGHT.1,
            l0 = FLUSH_LEFT.0,
            l1 = FLUSH_LEFT.1,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=correctness; mechanism=under-Rtl-an-End-justified-Row-must-pack-its-child-cluster-at-the-LEADING-physical-LEFT-edge-the-mirror-of-the-Start-contract-via-flex-relative-FlexEnd
#[test]
fn rtl_end_packs_the_cluster_at_the_leading_left_edge() {
    on_main(|| {
        let (s, e) = cluster(JustifyContent::End, LayoutDirection::Rtl);
        assert!(
            approx(s, FLUSH_LEFT.0) && approx(e, FLUSH_LEFT.1),
            "Under Rtl, logical `justify(End)` must pack the cluster at the LEADING \
             (physical LEFT) edge — envelope [{want0}, {want1}) — got [{s}, {e}). An \
             envelope of [{r0}, {r1}) means End is still mapping to the ABSOLUTE, \
             reverse-blind `taffy::JustifyContent::END`.",
            want0 = FLUSH_LEFT.0,
            want1 = FLUSH_LEFT.1,
            r0 = FLUSH_RIGHT.0,
            r1 = FLUSH_RIGHT.1,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// (2) Rtl actually MOVES the cluster — Start and End land on opposite
//     edges. Kills a "both anchors collapsed to the same side" fix.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=correctness; mechanism=under-Rtl-Start-and-End-must-land-on-OPPOSITE-physical-edges-and-each-must-be-the-MIRROR-of-its-own-Ltr-anchor-so-a-fix-that-collapsed-both-onto-one-side-cannot-pass
#[test]
fn rtl_start_and_end_are_mirror_images_of_their_ltr_anchors() {
    on_main(|| {
        let ltr_start = cluster(JustifyContent::Start, LayoutDirection::Ltr);
        let ltr_end = cluster(JustifyContent::End, LayoutDirection::Ltr);
        let rtl_start = cluster(JustifyContent::Start, LayoutDirection::Rtl);
        let rtl_end = cluster(JustifyContent::End, LayoutDirection::Rtl);

        // Rtl Start sits where Ltr End sits, and vice versa — the anchors swap.
        assert!(
            approx(rtl_start.0, ltr_end.0) && approx(rtl_start.1, ltr_end.1),
            "Rtl `Start` must occupy the SAME physical edge that Ltr `End` does (both are \
             the trailing edge under their own direction). Got Rtl Start [{a:?}] vs Ltr \
             End [{b:?}].",
            a = rtl_start,
            b = ltr_end,
        );
        assert!(
            approx(rtl_end.0, ltr_start.0) && approx(rtl_end.1, ltr_start.1),
            "Rtl `End` must occupy the SAME physical edge that Ltr `Start` does. Got Rtl \
             End [{a:?}] vs Ltr Start [{b:?}].",
            a = rtl_end,
            b = ltr_start,
        );
        // And they are genuinely on OPPOSITE sides (not collapsed together).
        assert!(
            !approx(rtl_start.0, rtl_end.0),
            "Rtl Start ({a:?}) and Rtl End ({b:?}) collapsed onto the SAME edge. A fix that \
             maps BOTH to the same flex-relative variant would pass the individual \
             assertions above only if one of them were wrong — this catches that.",
            a = rtl_start,
            b = rtl_end,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// (3) NON-REGRESSION — every LTR frame is unchanged.
// ─────────────────────────────────────────────────────────────────────

/// taffy defines `FlexStart ≡ Start` (and `FlexEnd ≡ End`) whenever the flex
/// direction is NOT reversed, so switching `shadow.rs` to the flex-relative
/// variants must leave the entire LTR world byte-identical. This is the guard
/// that the fix is genuinely RTL-only.
// SEAM-TEST-TAXONOMY: cell=widgets × flex-justify × direction × pixel; kind=regression-guard; mechanism=under-Ltr-Start-still-packs-flush-LEFT-and-End-flush-RIGHT-because-taffy-treats-FlexStart-as-identical-to-Start-on-a-non-reversed-axis-so-the-shadow-mapper-fix-must-be-RTL-only
#[test]
fn ltr_anchors_are_unchanged_by_the_flex_relative_mapping() {
    on_main(|| {
        let (s, e) = cluster(JustifyContent::Start, LayoutDirection::Ltr);
        assert!(
            approx(s, FLUSH_LEFT.0) && approx(e, FLUSH_LEFT.1),
            "NON-REGRESSION: under Ltr, `justify(Start)` must still pack flush-LEFT \
             ([{w0}, {w1})) — got [{s}, {e}). taffy treats FlexStart as identical to Start \
             on a non-reversed axis, so the shadow-mapper fix must not perturb LTR at all.",
            w0 = FLUSH_LEFT.0,
            w1 = FLUSH_LEFT.1,
        );
        let (s, e) = cluster(JustifyContent::End, LayoutDirection::Ltr);
        assert!(
            approx(s, FLUSH_RIGHT.0) && approx(e, FLUSH_RIGHT.1),
            "NON-REGRESSION: under Ltr, `justify(End)` must still pack flush-RIGHT \
             ([{w0}, {w1})) — got [{s}, {e}).",
            w0 = FLUSH_RIGHT.0,
            w1 = FLUSH_RIGHT.1,
        );
    });
}
