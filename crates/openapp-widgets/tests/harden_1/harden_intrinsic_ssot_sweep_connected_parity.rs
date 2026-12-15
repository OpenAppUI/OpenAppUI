//! Intrinsic-SSOT sweep — the remaining constant-size widgets' CONNECTED-TREE
//! committed size must agree with their one size door (heat 3 / U5-1: was the
//! `Renderable::layout` intrinsic, a second formula since deleted).
//!
//! sizing-ssot-32: the mounting row in `connected_committed_rect` carries an
//! EXPLICIT `.align(AlignItems::Start)` opt-out so the S3 bare-`row()` Stretch
//! default does not inflate the child's cross (height) extent — an anchor that
//! keeps the intrinsic-parity assertions byte-identical.
//!
//! Companion to `harden_button_intrinsic_connected_parity.rs` (see its
//! module docs for the two-size-sources drift class and the parity idiom).
//! This file pins the sweep that migrated the remaining constant-size
//! `measure_context` overrides onto the `Widget::intrinsic_size` hook:
//! `Checkbox`, `RadioGroup`, `Switch`, `MenuButton` (label, icon+label, and
//! icon-only trigger shapes), and `Chip` (icon-aware `intrinsic_width`).
//! Unlike Button, these widgets' two paths already shared one formula —
//! the witnesses pin that agreement BEHAVIORALLY so it survives the next
//! builder that teaches only one path about itself (the exact way Button's
//! icon/shortcut/size reservations rotted).
//!
//! # AP#18 revert-replay
//!
//! Re-introduce a divergent per-widget `measure_context` override (e.g. a
//! label-only formula) → that widget's parity arm re-REDs. Teach a future
//! width-affecting builder to `Renderable::layout` only → same.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_intrinsic_ssot_sweep_connected_parity
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{checkbox, chip, menu_button, radio_group, row, switch};

/// Fixture glyph — only `icon.is_some()` matters to the reservation arms.
const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="2" y="2" width="12" height="12" fill="#333333"/></svg>"##;

fn fixture_icon() -> openapp_paint::Icon {
    openapp_paint::Icon::template(ICON_SVG).expect("fixture svg parses")
}

/// Mount `make()` as the sole child of a root row in a REAL headless
/// connected tree and return its committed layout rect (the Mechanism-B
/// measure path's resolution) — the `harden_button_intrinsic_connected_
/// parity` helper verbatim.
fn connected_committed_rect<W, F>(
    make: F,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed>
where
    W: Widget + 'static,
    F: Fn() -> W + 'static,
{
    let _theme_guard = force_system_theme_for_test(Theme::light());

    // sizing-ssot-32 re-bless: the parity harness measures the widget's
    // INTRINSIC committed size — its mounting row must not stretch the child on
    // the cross (height) axis. Pre-S3 the bare `row()` did that implicitly
    // (default AlignItems::Start); post-S3 the default is Stretch, so the Start
    // opt-out is made EXPLICIT here — an anchor, not a weaken; the child hugs
    // intrinsic height exactly as before the flip and the assertions are
    // byte-identical.
    let mut app =
        WidgetApp::new(move || WidgetApp::root(row().align(AlignItems::Start).child(make())));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("intrinsic-sweep-witness");
    app.window_created(WindowId::MAIN, &cfg, &handle);

    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 1180.0,
            height: 820.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime exists after window_created");
    let root_id = runtime.root().expect("runtime root is the row");
    let mut child_ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("row root is in the arena")
        .children(&mut child_ids);
    assert_eq!(child_ids.len(), 1, "the row registered its single child");

    runtime
        .bounds_for_test_support()
        .get(child_ids[0])
        .expect("the child has a committed layout rect")
}

/// The widget's one size door, read directly at max-content (heat 3 / U5-1:
/// was its `Renderable::layout` intrinsic — the second formula this parity
/// once held against the door, deleted with that method). The arm now pins
/// that the connected solve commits what the door answers.
fn door_intrinsic<W: Widget>(w: &W) -> Size {
    let theme = openapp_style::ComputedStyle::root_default();
    let ctx = openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    if let Some(measure) = w.measure_context(&ctx) {
        return measure(openapp_widget::MeasureInput::default()).size;
    }
    w.intrinsic_size(&ctx)
        .map(|i| i.size())
        .expect("a measured leaf declares a size door")
}

/// Committed rects are Taffy-rounded to whole px; intrinsics are fractional.
const EPS: f32 = 1.0;

fn assert_parity(
    case: &str,
    committed: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    intrinsic: Size,
) {
    assert!(
        intrinsic.width > 0.0 && intrinsic.height > 0.0,
        "{case}: sanity — the size door's intrinsic is non-empty \
         (got {intrinsic:?}); an empty oracle would make parity vacuous",
    );
    assert!(
        (committed.size.width - intrinsic.width).abs() <= EPS,
        "{case}: connected-tree committed width ({:.2}) diverges from the \
         size door's intrinsic ({:.2}) — Widget::intrinsic_size is \
         not what the connected solve commits",
        committed.size.width,
        intrinsic.width,
    );
    assert!(
        (committed.size.height - intrinsic.height).abs() <= EPS,
        "{case}: connected-tree committed height ({:.2}) diverges from the \
         size door's intrinsic ({:.2})",
        committed.size.height,
        intrinsic.height,
    );
}

#[test]
fn checkbox_connected_committed_matches_renderable_layout() {
    on_main(|| {
        let make = || checkbox("Remember me", Signal::new(false));
        assert_parity(
            "Checkbox",
            connected_committed_rect(make),
            door_intrinsic(&make()),
        );
    });
}

#[test]
fn radio_group_connected_committed_matches_renderable_layout() {
    on_main(|| {
        let make = || {
            radio_group(Signal::new("a"))
                .option("a", "Small")
                .option("b", "Medium plus a longer label")
                .option("c", "Large")
        };
        assert_parity(
            "RadioGroup (3 options)",
            connected_committed_rect(make),
            door_intrinsic(&make()),
        );
    });
}

#[test]
fn switch_connected_committed_matches_renderable_layout() {
    on_main(|| {
        // Labeled arm — the label-shaping half of `switch_intrinsic`.
        let labeled = || switch(Signal::new(false)).label("Wi-Fi");
        assert_parity(
            "Switch (labeled)",
            connected_committed_rect(labeled),
            door_intrinsic(&labeled()),
        );
        // Bare arm — the track-pill-only constant.
        let bare = || switch(Signal::new(false));
        assert_parity(
            "Switch (bare)",
            connected_committed_rect(bare),
            door_intrinsic(&bare()),
        );
    });
}

#[test]
fn menu_button_connected_committed_matches_renderable_layout() {
    on_main(|| {
        fn def() -> MenuDef {
            MenuDef::new(
                "File",
                vec![
                    MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.harden_1.harden_intrinsic_ssot_sweep_connected_parity.rs:201", openapp_signals::Event::new()),
                    MenuItem::item("Close", None, "u48.fixture.crates.openapp-widgets.tests.harden_1.harden_intrinsic_ssot_sweep_connected_parity.rs:202", openapp_signals::Event::new()),
                ],
            )
        }
        // Label-only trigger.
        let label_only = || menu_button(def());
        assert_parity(
            "MenuButton (label)",
            connected_committed_rect(label_only),
            door_intrinsic(&label_only()),
        );
        // Icon + label — the `icon_extent + gap` reservation arm.
        let icon_label = || menu_button(def()).icon(fixture_icon());
        assert_parity(
            "MenuButton (icon + label)",
            connected_committed_rect(icon_label),
            door_intrinsic(&icon_label()),
        );
        // Icon-only — the `hide_label` arm (label width 0, no gap).
        let icon_only = || menu_button(def()).icon_only(fixture_icon());
        assert_parity(
            "MenuButton (icon-only)",
            connected_committed_rect(icon_only),
            door_intrinsic(&icon_only()),
        );
    });
}

#[test]
fn chip_connected_committed_matches_renderable_layout() {
    on_main(|| {
        // Label-only chip.
        let plain = || chip("Tag");
        assert_parity(
            "Chip (label)",
            connected_committed_rect(plain),
            door_intrinsic(&plain()),
        );
        // Icon chip — the p62-08 `icon_box + gap` reservation arm (the exact
        // Button-borrowed formula the sweep audited for drift).
        let iconed = || chip("Tag").icon(fixture_icon());
        assert_parity(
            "Chip (icon + label)",
            connected_committed_rect(iconed),
            door_intrinsic(&iconed()),
        );
    });
}
