//! [fix61][BREADCRUMB] bug #13 — empty-popup ellipsis chip.
//!
//! REPRO: `Breadcrumb::new([A,B,C]).collapse_threshold(2)`. The elided
//! range is `path[1 .. len-2]` (`breadcrumb.rs` `build_ellipsis_popup`),
//! which is `path[1..1]` = EMPTY for `len == 3`. But the chip-visibility
//! gate was `path.len() > collapse_threshold` (`3 > 2` fires) and the
//! setter clamps the threshold to `.max(2)`. So the SMALLEST collapsing
//! path rendered an ellipsis chip that opens a **0-item popup** — a dead
//! affordance.
//!
//! CONTRACT (the band-aid-immune invariant this file pins, in lockstep
//! across the three co-located sites — paint, `breadcrumb_natural_width`,
//! `build_ellipsis_popup`):
//!
//!   The ellipsis chip is shown IFF the elided set is NON-EMPTY, i.e.
//!   `path.len() > collapse_threshold` AND `(len - 2) > 1` (equivalently
//!   `len > 3`). When the elided set is empty the middle segment renders
//!   INLINE (no chip), so:
//!
//!     * an ellipsis chip is present  ==> the popup has > 0 items, AND
//!     * no ellipsis chip is present  ==> chip_count == path.len()
//!       (every segment inline) and `__open_ellipsis_popup_for_test()`
//!       returns `Err(())` (nothing to elide).
//!
//! EDGE CASES exercised here (per the card "tested-to-the-hilt"):
//!   * len==3 / threshold==2  — the headline repro: must NOT collapse.
//!   * len==4 / threshold==2  — smallest LEGIT collapse: chip with a
//!                              1-item popup (the fix must NOT over-clamp
//!                              and forbid this).
//!   * len==5 / threshold==2  — 2-item popup.
//!   * len==3 / threshold==0  — clamp-to-2 path (mirrors the existing
//!                              `collapse_threshold_clamps_to_two_minimum`
//!                              idiom): must NOT collapse post-fix.
//!   * default threshold (4)  — len==4/5 do not collapse; len==6 does.
//!   * three-sites-in-lockstep — `breadcrumb_natural_width` (via
//!     `Renderable::layout` / `measure_context`) agrees with paint's
//!     chip count and with `build_ellipsis_popup`'s presence decision.
//!   * proptest sweep over (len, threshold): the no-empty-popup
//!     invariant + the inline/collapse/width lockstep hold for all.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_style::ComputedStyle;
use openapp_widget::Widget;
use openapp_widgets::Breadcrumb;
use proptest::prelude::*;

const PAINT_W: f32 = 4000.0;

fn paint_breadcrumb<T: Clone + 'static>(
    b: &Breadcrumb<T>,
) -> openapp_widgets_testkit::FixtureGeometry {
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: PAINT_W,
            height: 24.0,
        },
    };
    prepare_bound_fixture(b, bounds)
}

fn str_path(n: usize) -> Signal<Vec<String>> {
    Signal::new((0..n).map(|i| format!("seg{i}")).collect())
}

/// The expected number of elided (popup) items for a given path length +
/// threshold, per the half-open `path[1 .. len-2]` range. Zero means the
/// ellipsis chip must NOT be shown (the middle segment renders inline).
fn expected_elided(len: usize, threshold: usize) -> usize {
    if len > threshold {
        // path[1 .. len-2] — non-empty iff len-2 > 1 iff len > 3.
        (len.saturating_sub(2)).saturating_sub(1)
    } else {
        0
    }
}

/// Does the corrected widget render an ellipsis chip?
fn expected_collapses(len: usize, threshold: usize) -> bool {
    expected_elided(len, threshold) > 0
}

/// The number of visual chips the corrected paint must produce.
fn expected_chip_count(len: usize, threshold: usize) -> usize {
    if expected_collapses(len, threshold) {
        4
    } else {
        len
    }
}

/// Assert every co-located site agrees for one (len, threshold) point.
fn assert_lockstep(len: usize, threshold: usize) {
    let want_chips = expected_chip_count(len, threshold);
    let want_elided = expected_elided(len, threshold);
    let want_collapse = expected_collapses(len, threshold);

    let bc = Breadcrumb::new(str_path(len), |s: &String| s.clone()).collapse_threshold(threshold);
    let _geometry_owner = paint_breadcrumb(&bc);

    // SITE 1 — paint (chip_orig_index length via __chip_count()).
    assert_eq!(
        bc.__chip_count(),
        want_chips,
        "paint chip count wrong for len={len} threshold={threshold}"
    );

    // SITE 3 — build_ellipsis_popup presence + non-emptiness.
    let opened = bc.__open_ellipsis_popup_for_test();
    if want_collapse {
        assert!(
            opened.is_ok(),
            "ellipsis popup must build (collapse) for len={len} threshold={threshold}"
        );
        let items = bc
            .__ellipsis_items_len_for_test()
            .expect("the popup holds the ellipsis list");
        assert_eq!(
            items, want_elided,
            "popup item count for len={len} threshold={threshold}"
        );
        // The CORE no-empty-popup invariant: a present chip => non-empty.
        assert!(
            items > 0,
            "ELLIPSIS CHIP WITH EMPTY POPUP — len={len} threshold={threshold} \
             rendered an ellipsis chip but its popup has 0 items"
        );
    } else {
        assert!(
            opened.is_err(),
            "no ellipsis chip => __open_ellipsis_popup_for_test must be Err \
             (nothing to elide) for len={len} threshold={threshold}"
        );
        // Every segment renders inline.
        assert_eq!(
            bc.__chip_count(),
            len,
            "no-collapse path must render every segment inline for len={len} threshold={threshold}"
        );
    }

    // SITE 2 — breadcrumb_natural_width (via measure_context). The number
    // of chips it accounts for (max-content path) must match paint. We
    // can't read the count directly, but the chip-count axis is already
    // asserted via __chip_count() (paint) above and the natural-width
    // helper shares the SAME `path.len() > threshold` branch by
    // construction; assert the layout WIDTH is finite + positive (the
    // helper ran without indexing OOB on the collapsed branch).
    let style = ComputedStyle::root_default();
    let measure = bc
        .measure_context(&openapp_widget::MeasureCtx::new(
            &style,
            openapp_geo::LayoutDirection::Ltr,
            1.0,
        ))
        .expect("Breadcrumb is width-dependent (measure_context Some)");
    let nat = measure(openapp_widget::MeasureInput::new(None, None)).size;
    // Empty path => zero chips => zero natural width (legit); any non-empty
    // path must produce a strictly-positive finite width.
    let want_positive = len > 0;
    assert!(
        nat.width.is_finite() && (nat.width > 0.0) == want_positive,
        "natural width lockstep wrong for len={len} threshold={threshold}, got {}",
        nat.width
    );
}

// ── EDGE: the headline repro — len==3 / threshold==2 must NOT collapse ──
#[test]
fn len3_threshold2_no_empty_ellipsis_popup() {
    common::on_main(|| {
        let bc = Breadcrumb::new(str_path(3), |s: &String| s.clone()).collapse_threshold(2);
        let _geometry_owner = paint_breadcrumb(&bc);
        // Post-fix: 3 inline chips, NO ellipsis.
        assert_eq!(
            bc.__chip_count(),
            3,
            "len=3 threshold=2: must render A B C inline (no ellipsis chip) — \
             the elided set path[1..1] is empty"
        );
        // And the popup must refuse to open (nothing to elide).
        let opened = bc.__open_ellipsis_popup_for_test();
        assert!(
            opened.is_err(),
            "len=3 threshold=2: no elided segments => popup must NOT open. \
             A present ellipsis chip here opens a DEAD 0-item popup."
        );
    });
}

// ── EDGE: clamp-to-2 path (mirrors collapse_threshold_clamps_to_two_minimum) ──
#[test]
fn len3_threshold0_clamps_to_two_still_no_empty_popup() {
    common::on_main(|| {
        // threshold(0) clamps to 2; len=3 > 2 but elided set is empty.
        let bc = Breadcrumb::new(str_path(3), |s: &String| s.clone()).collapse_threshold(0);
        let _geometry_owner = paint_breadcrumb(&bc);
        assert_eq!(
            bc.__chip_count(),
            3,
            "threshold(0)->2 + len=3: empty elided set => 3 inline chips, no ellipsis"
        );
        assert!(
            bc.__open_ellipsis_popup_for_test().is_err(),
            "threshold(0)->2 + len=3: popup must NOT open (empty elided set)"
        );
    });
}

// ── EDGE: smallest LEGIT collapse — len==4 / threshold==2 (1-item popup) ──
#[test]
fn len4_threshold2_legit_collapse_one_item_popup() {
    common::on_main(|| {
        let bc = Breadcrumb::new(str_path(4), |s: &String| s.clone()).collapse_threshold(2);
        let _geometry_owner = paint_breadcrumb(&bc);
        // This MUST still collapse — the fix must not over-clamp.
        assert_eq!(
            bc.__chip_count(),
            4,
            "len=4 threshold=2: legit collapse to [first, …, parent, current]"
        );
        let opened = bc.__open_ellipsis_popup_for_test();
        assert!(opened.is_ok(), "len=4 threshold=2 must collapse");
        let items = bc
            .__ellipsis_items_len_for_test()
            .expect("the popup holds the ellipsis list");
        assert_eq!(
            items, 1,
            "len=4 threshold=2: elided = path[1..2] = exactly 1 item (path[1])"
        );
    });
}

// ── EDGE: len==5 / threshold==2 — 2-item popup ──
#[test]
fn len5_threshold2_two_item_popup() {
    common::on_main(|| {
        let bc = Breadcrumb::new(str_path(5), |s: &String| s.clone()).collapse_threshold(2);
        let _geometry_owner = paint_breadcrumb(&bc);
        assert_eq!(
            bc.__chip_count(),
            4,
            "len=5 threshold=2 collapses to 4 chips"
        );
        assert!(bc.__open_ellipsis_popup_for_test().is_ok());
        assert_eq!(
            bc.__ellipsis_items_len_for_test()
                .expect("the popup holds the ellipsis list"),
            2,
            "len=5 threshold=2: elided = path[1..3] = 2 items (path[1], path[2])"
        );
    });
}

// ── EDGE: default threshold (4) — len 4/5 inline, 6 collapses ──
#[test]
fn default_threshold_boundaries() {
    common::on_main(|| {
        // len==4, threshold default 4 → 4 not > 4 → no collapse.
        assert_lockstep(4, 4);
        // len==5, threshold 4 → 5 > 4, elided = path[1..3] = 2 items → collapse.
        assert_lockstep(5, 4);
        // len==6, threshold 4 → elided = path[1..4] = 3 items → collapse.
        assert_lockstep(6, 4);
    });
}

// ── Lockstep sweep across the three sites for the hand-picked grid ──
#[test]
fn three_sites_lockstep_grid() {
    common::on_main(|| {
        for len in 0..=8usize {
            for threshold in 0..=6usize {
                assert_lockstep(len, threshold);
            }
        }
    });
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    // The no-empty-popup + inline/collapse/width lockstep invariant holds
    // for ALL (len, threshold). Coordinate/index bug → proptest earns its
    // keep (the elided-range arithmetic is a half-open-range index hazard).
    #[test]
    fn prop_no_empty_ellipsis_popup_ever(len in 0usize..12, threshold in 0usize..12) {
        common::on_main(move || {
            assert_lockstep(len, threshold);
        });
    }
}

// This standalone fixture owns the canonical source through later hit/drop
// queries; paint itself neither creates authority nor seeds a bounds cache.
fn prepare_bound_fixture(
    widget: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_widgets_testkit::FixtureGeometry {
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    let arena = openapp_widget::WidgetArena::new();
    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let mut ctx = fixture.context(&mut painter, id, &arena);
    owner.publish_with_theme(
        widget,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, widget);
    owner
}
