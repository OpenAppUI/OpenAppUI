//! **G96 — a cascaded submenu closes when a sibling row is highlighted, and
//! the ONE published hover-intent policy governs the timing.**
//!
//! The framework's own submenu cascade (`Menu::open_submenu`) used to leave its
//! child popup mounted whenever the highlight moved to a row that was NOT itself
//! a submenu — the `MouseMove` arm opened a child for a `Submenu` row but had no
//! arm at all for a command / disabled / separator row, so the cascade stalled
//! behind the pointer (`open_popup_count()` stuck at 2). And there was no
//! hover-intent grace anywhere for an app cascading its own G84 peer popup to
//! read.
//!
//! These witnesses drive the REAL menu — a `menu_button` dropdown mounted in a
//! `HeadlessHarness`, hovered through `mouse_move`, popup liveness read through
//! `open_popup_count()` / `find_by_label` (never pixels). They pin, via the
//! theme's dwell scale (`Theme::dwell.submenu_grace`,
//! the single knob — the test never hard-codes a millisecond count; was the
//! `MENU_SUBMENU_CLOSE_GRACE` constant, retired by card api-tuning-consts):
//!
//!   * hovering a submenu row opens its child cascade;
//!   * hovering a plain sibling row does NOT close it within the grace, and
//!     DOES close it once the grace elapses (the close is timer-driven off the
//!     framework registry, fast-forwarded by `HeadlessHarness::advance`);
//!   * moving from the trigger row INTO the child panel keeps the child open
//!     forever (the reach succeeded — the safe-triangle cancel);
//!   * hovering a DIFFERENT submenu row swaps: the first child closes, the
//!     second opens, immediately.
//!
//! Band-aid immunity: reverting the `Menu` hover arm's sibling-close / cancel
//! logic (or `open_submenu`'s pending-close cancel) puts the count back at 2
//! after the grace — the AP#18 revert-replay recorded with the card. The grace
//! is the only timer: the same constant governs both the "within" and "past"
//! observations, so there is no second knob to tune.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button};

/// The submenu close grace the mounted (stock-themed) menu arms: the baseline
/// dwell scale's `submenu_grace` — the ONE knob, read the way the widget reads
/// it.
fn close_grace() -> std::time::Duration {
    openapp_style::DwellScale::baseline().submenu_grace
}

const SIZE: Size = Size {
    width: 480.0,
    height: 360.0,
};
/// The MenuButton trigger height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// Prime the process-global accessibility-preferences signal inside a leaked
/// scope so the MenuButton paint body has a live handle (the sibling
/// `behav_headless_popup_introspection` idiom).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The dropdown definition: two submenu rows straddling a plain command row, so
/// the walk "trigger → sibling → past grace" and the swap "submenu → submenu"
/// are both reachable.
///
///   row 0 — `More`  (submenu → Deep A / Deep B)
///   row 1 — `Plain Sibling` (command)
///   row 2 — `Other` (submenu → Other Leaf)
fn fixture_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::submenu(MenuDef::new(
                "More",
                vec![
                    MenuItem::item("Deep A", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_g96_submenu_hover_intent.rs:79", openapp_signals::Event::new()),
                    MenuItem::item("Deep B", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_g96_submenu_hover_intent.rs:80", openapp_signals::Event::new()),
                ],
            )),
            MenuItem::item("Plain Sibling", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_g96_submenu_hover_intent.rs:83", openapp_signals::Event::new()),
            MenuItem::submenu(MenuDef::new(
                "Other",
                vec![MenuItem::item("Other Leaf", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_g96_submenu_hover_intent.rs:86", openapp_signals::Event::new())],
            )),
        ],
    )
}

fn trigger_center() -> Point {
    Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// The window-local centre of the OPEN menu's row labelled `label`.
fn row_center(h: &HeadlessHarness<WidgetApp>, label: &str) -> Point {
    let hit = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("row {label:?} is in the open menu"));
    center(
        hit.bounds
            .unwrap_or_else(|| panic!("row {label:?} is laid out")),
    )
}

fn mount() -> HeadlessHarness<WidgetApp> {
    common::mount(SIZE, || column().child(menu_button(fixture_def())))
}

/// Open the dropdown and hover the `More` submenu row so its child cascade is
/// live (2 popups). Returns the harness ready for the sibling walk.
fn open_with_child(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.click_at(trigger_center());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.open_popup_count(), 1, "the dropdown opened");

    let more = row_center(h, "More");
    let _ = h.mouse_move(more);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        h.open_popup_count(),
        2,
        "hovering the submenu row opens its child cascade"
    );
}

/// **G96 core.** Hovering a plain sibling keeps the child within the grace and
/// closes it once the grace elapses — the close is timer-driven and the theme's
/// dwell scale's `submenu_grace` is the only knob.
#[test]
fn a_sibling_hover_closes_the_cascade_only_after_the_grace() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut h = mount();
            open_with_child(&mut h);

            // Move the highlight onto the plain command row.
            let sibling = row_center(&h, "Plain Sibling");
            let _ = h.mouse_move(sibling);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                h.open_popup_count(),
                2,
                "the child is NOT closed the instant the pointer touches a \
                 sibling (no advance yet — the close-grace is armed, not fired)"
            );

            // Still within the grace: advance strictly less than the whole
            // grace, the child holds.
            let _ = h.advance(close_grace() / 2);
            assert_eq!(
                h.open_popup_count(),
                2,
                "within the close grace the cascade stays open"
            );

            // Past the grace: the accumulated synthetic time now exceeds the
            // grace, the one-shot fires and the child dismisses.
            let _ = h.advance(close_grace());
            assert_eq!(
                h.open_popup_count(),
                1,
                "past the close grace the cascaded child closes"
            );
            assert!(
                h.find(openapp_platform::query::Query::label("Deep A"))
                    .unique_ax()
                    .is_none(),
                "the child's rows are gone from the tree once it closes"
            );
        })
    })
}

/// **G96 — the safe-triangle reach.** Moving from the trigger row INTO the child
/// panel keeps the child open indefinitely: the pointer left the parent's rows,
/// which cancels any pending close, and no amount of advancing closes it.
#[test]
fn moving_into_the_child_panel_keeps_the_cascade() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut h = mount();
            open_with_child(&mut h);

            // Hover a row that lives INSIDE the child panel (to the right of the
            // parent, outside the parent's `row_at`).
            let deep = row_center(&h, "Deep A");
            let _ = h.mouse_move(deep);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                h.open_popup_count(),
                2,
                "moving into the child panel keeps the cascade"
            );

            // Even past the grace it stays — the reach succeeded, no close is
            // pending.
            let _ = h.advance(close_grace() * 2);
            assert_eq!(
                h.open_popup_count(),
                2,
                "a settled pointer inside the child never triggers a close"
            );
            assert!(
                h.find(openapp_platform::query::Query::label("Deep A"))
                    .unique_ax()
                    .is_some(),
                "the child cascade is still mounted"
            );
        })
    })
}

/// **G96 — the swap.** Hovering a DIFFERENT submenu row closes the first child
/// and opens the second, immediately (no grace — a submenu-to-submenu move is a
/// deliberate reselection, and it cancels any pending close).
#[test]
fn hovering_another_submenu_row_swaps_the_cascade() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut h = mount();
            open_with_child(&mut h);
            assert!(
                h.find(openapp_platform::query::Query::label("Deep A"))
                    .unique_ax()
                    .is_some(),
                "precondition: More's child is the live cascade"
            );

            // Hover the OTHER submenu row.
            let other = row_center(&h, "Other");
            let _ = h.mouse_move(other);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                h.open_popup_count(),
                2,
                "swapping to another submenu row keeps exactly one child open"
            );
            assert!(
                h.find(openapp_platform::query::Query::label("Other Leaf"))
                    .unique_ax()
                    .is_some(),
                "the second submenu's child opened",
            );
            assert!(
                h.find(openapp_platform::query::Query::label("Deep A"))
                    .unique_ax()
                    .is_none(),
                "the first submenu's child closed on the swap",
            );
        })
    })
}

/// **Card api-tuning-consts — the close grace is the dwell token, frame by
/// frame.** The cascade opens on hover, still holds at 225 ms — three quarters of
/// the 300 ms `submenu_grace`, and past the 200 ms motion `standard` step (the
/// discriminator) — and is gone at 325 ms. The stock value is the retired
/// `MENU_SUBMENU_CLOSE_GRACE` (300 ms), unchanged. Each state is
/// dumped as a headless frame (`openapp_widgets_testkit::dump`, under
/// `OPENAPP_DUMP_DIR/atc-submenu-grace/`) so the cascade can be looked at.
#[test]
fn the_close_grace_is_the_dwell_token_in_frames() {
    on_main(|| {
        with_primed_prefs(|| {
            let grace = close_grace();
            assert_eq!(
                grace,
                std::time::Duration::from_millis(300),
                "the stock submenu_grace dwell"
            );
            let mut h = mount();
            open_with_child(&mut h);
            let _ = h.tick();
            openapp_widgets_testkit::dump::dump(&mut h, "atc-submenu-grace/1-child-open")
                .expect("frame evidence");

            let sibling = row_center(&h, "Plain Sibling");
            let _ = h.mouse_move(sibling);
            let _ = h.advance(grace * 3 / 4);
            assert_eq!(
                h.open_popup_count(),
                2,
                "at 225 ms (past the 200 ms standard step) the cascade holds"
            );
            let _ = h.tick();
            openapp_widgets_testkit::dump::dump(&mut h, "atc-submenu-grace/2-within-grace")
                .expect("frame evidence");

            // 225 + 100 = 325 ms: past the 300 ms slow step.
            let _ = h.advance(std::time::Duration::from_millis(100));
            assert_eq!(
                h.open_popup_count(),
                1,
                "at 325 ms, past the 300 ms grace, the cascade has closed"
            );
            let _ = h.tick();
            openapp_widgets_testkit::dump::dump(&mut h, "atc-submenu-grace/3-past-grace")
                .expect("frame evidence");
        })
    })
}

/// **Card api-tuning-consts — the grace survives reduce motion** (owner
/// ruling). Reduce motion turns the motion scale into the instant scale; the
/// close grace is a dwell, not motion, so a diagonal reach toward the open child
/// still has its 300 ms. The app theme here carries `MotionScale::instant()`,
/// exactly what `Theme::adapted_for_accessibility` produces under reduce motion.
#[test]
fn the_close_grace_survives_reduce_motion() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut prefs = openapp_style::AccessibilityPreferences::default();
            prefs.reduce_motion = true;
            let theme = openapp_style::Theme::light().adapted_for_accessibility(&prefs);
            assert_eq!(
                theme.motion,
                openapp_style::MotionScale::instant(),
                "the fixture's motion is collapsed"
            );
            let app =
                WidgetApp::new(|| WidgetApp::root(column().child(menu_button(fixture_def()))))
                    .theme(openapp_signals::Signal::new(theme));
            let mut h = openapp_widgets_testkit::MountSpec::new(SIZE).install(app);
            open_with_child(&mut h);

            let sibling = row_center(&h, "Plain Sibling");
            let _ = h.mouse_move(sibling);
            let _ = h.advance(close_grace() * 3 / 4);
            assert_eq!(
                h.open_popup_count(),
                2,
                "under reduce motion the child still holds within the grace"
            );
            let _ = h.advance(close_grace() / 2);
            assert_eq!(h.open_popup_count(), 1, "past the grace the child closes");
        })
    })
}
