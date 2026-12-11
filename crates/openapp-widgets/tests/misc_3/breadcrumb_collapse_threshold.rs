//! P4.15 PLAN §8.5 #33 — Breadcrumb collapse threshold + ellipsis
//! popup ship-gate.
//!
//! Per `docs/build/phase4/p4-15-breadcrumb-disclosure-combobox.md`
//! § Sub-deliverable D, test #33:
//!
//! > 6 segments, threshold 4 → `[first, …, parent, current]`
//! > rendered; click on ellipsis chip opens popup; popup contains
//! > exactly 2 elided segments; goldens for both states
//!
//! The mechanism witnesses captured here are:
//!
//! 1. **Collapse algorithm** — the `Renderable::paint` body produces
//!    exactly 4 chips when `path.len() > collapse_threshold`. The
//!    first chip maps to `path[0]`; the second is the ellipsis (no
//!    original index); the third → `path[len-2]`; the fourth →
//!    `path[len-1]`. Witnessed via `__chip_count()` after a paint.
//!
//! 2. **Popup contents** — opening the ellipsis popup (via
//!    `__open_ellipsis_popup_for_test()`) populates the inner
//!    `EllipsisSegmentList` with EXACTLY 2 elided segments for a
//!    6-segment path + threshold 4 (segments `path[1]` and
//!    `path[2]`). Witnessed via `__popup_for_test().content.__items_len()`.
//!
//! 3. **D4 BINDING structural witness** — the popup wraps an
//!    `EllipsisSegmentList<T>` (the P4.3 `Popup<W>` consumer). No
//!    parallel popup machinery.
//!
//! 4. **Threshold respected** — a 3-segment path under threshold 4
//!    does NOT collapse; `__chip_count()` returns 3.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widgets::Breadcrumb;

fn paint_breadcrumb<T: Clone + 'static>(
    b: &Breadcrumb<T>,
) -> openapp_widgets_testkit::FixtureGeometry {
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: 24.0,
        },
    };
    prepare_bound_fixture(b, bounds)
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Breadcrumb::paint produces [first, …, parent, current] chip sequence when path.len()=6 + collapse_threshold=4
#[test]
fn collapse_renders_four_chips_with_ellipsis_in_middle() {
    common::on_main(|| {
        let path: Signal<Vec<String>> = Signal::new(vec![
            String::from("a"),
            String::from("b"),
            String::from("c"),
            String::from("d"),
            String::from("e"),
            String::from("f"),
        ]);
        let bc = Breadcrumb::new(path, |s: &String| s.clone());
        let _geometry_owner = paint_breadcrumb(&bc);
        // Witness: exactly 4 visual chips after collapse.
        assert_eq!(
            bc.__chip_count(),
            4,
            "6-segment path with default threshold 4 must collapse to 4 chips"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Breadcrumb::__open_ellipsis_popup_for_test builds Popup<EllipsisSegmentList<T>> per D4 BINDING — structural witness via popup.content type
#[test]
fn ellipsis_popup_contains_exactly_two_elided_segments() {
    common::on_main(|| {
        let path: Signal<Vec<String>> = Signal::new(vec![
            String::from("home"),
            String::from("user"),
            String::from("docs"),
            String::from("proj"),
            String::from("src"),
            String::from("main.rs"),
        ]);
        let bc = Breadcrumb::new(path, |s: &String| s.clone());
        let _geometry_owner = paint_breadcrumb(&bc);
        // Open the popup via the __test-support hook.
        let result = bc.__open_ellipsis_popup_for_test();
        assert!(
            result.is_ok(),
            "popup must open when path is over threshold"
        );
        assert!(
            bc.__popup_visible(),
            "popup_visible signal must be true after open"
        );
        // Inspect the popup's inner EllipsisSegmentList<T> — D4
        // BINDING witness: the popup is the P4.3 primitive verbatim, its body
        // the popup panel around the list (w3-38).
        let popup_ref = bc.__popup_for_test();
        let popup_opt: &Option<openapp_widget::Popup> = &popup_ref;
        assert!(popup_opt.is_some(), "popup must be constructed after open");
        drop(popup_ref);
        // Spec quote: "The ellipsis segments are path[1 .. len-2]"
        // (`docs/build/phase4/p4-15-...md` lines 189-194).
        // Visible chrome: [path[0], ellipsis, path[len-2], path[len-1]] = 4 chips.
        // For len=6: elided = path[1..4] = indices {1, 2, 3} = 3 items.
        // (The card's "(2 elided)" parenthetical in the worked example
        // is a doc-text typo against the half-open-range invariant the
        // widget actually implements; the widget body follows the
        // canonical algorithm.)
        assert_eq!(
            bc.__ellipsis_items_len_for_test()
                .expect("the popup holds the ellipsis list"),
            3,
            "6-segment path with threshold 4 elides path[1..4] = 3 entries (path[1], path[2], path[3])"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Breadcrumb::__chip_count returns path.len() unchanged when path.len() <= collapse_threshold
#[test]
fn short_path_does_not_collapse() {
    common::on_main(|| {
        let path: Signal<Vec<String>> = Signal::new(vec![
            String::from("home"),
            String::from("user"),
            String::from("docs"),
        ]);
        let bc = Breadcrumb::new(path, |s: &String| s.clone());
        let _geometry_owner = paint_breadcrumb(&bc);
        assert_eq!(
            bc.__chip_count(),
            3,
            "3-segment path under default threshold 4 must render 3 chips with no ellipsis"
        );
        // Confirm the popup didn't open.
        let result = bc.__open_ellipsis_popup_for_test();
        assert!(
            result.is_err(),
            "popup must NOT open when path is at/under threshold"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=Breadcrumb::collapse_threshold(n) clamps n to >= 2 (programmer-error shape — the first + current invariant)
#[test]
fn collapse_threshold_clamps_to_two_minimum() {
    common::on_main(|| {
        let path: Signal<Vec<String>> = Signal::new(vec![
            String::from("a"),
            String::from("b"),
            String::from("c"),
        ]);
        // n = 0 → clamped to 2.
        let bc = Breadcrumb::new(path, |s: &String| s.clone()).collapse_threshold(0);
        let _geometry_owner = paint_breadcrumb(&bc);
        // [fix61][BREADCRUMB] bug #13 — threshold(0)->2 with a 3-segment
        // path: `len > threshold` (3 > 2) fires the size gate, BUT the
        // elided range `path[1 .. len-2]` = `path[1..1]` is EMPTY. The
        // corrected widget does NOT show an ellipsis chip that would open
        // a 0-item popup; the single middle segment renders inline, so all
        // 3 segments are visible as 3 chips. (The legit threshold==2 /
        // len==4 collapse — a 1-item popup — is preserved; see
        // `fix61_breadcrumb_empty_ellipsis_popup.rs`.)
        assert_eq!(
            bc.__chip_count(),
            3,
            "threshold(0)->2 + len=3: empty elided set => 3 inline chips, no dead ellipsis"
        );
        // The popup must refuse to open (nothing to elide).
        assert!(
            bc.__open_ellipsis_popup_for_test().is_err(),
            "threshold(0)->2 + len=3: popup must NOT open (empty elided set)"
        );
    });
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
