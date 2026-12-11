//! Intrinsic-SSOT hardening — a `Button`/`ToggleButton`'s CONNECTED-TREE
//! committed size must agree with its one size door (heat 3 / U5-1: was the
//! `Renderable::layout` intrinsic, a second formula since deleted).
//!
//! sizing-ssot-32: the mounting row in `connected_committed_rect` carries an
//! EXPLICIT `.align(AlignItems::Start)` opt-out so the S3 bare-`row()` Stretch
//! default does not inflate the child's cross (height) extent — an anchor that
//! keeps the intrinsic-parity assertions byte-identical, not a re-bless of any
//! asserted value.
//!
//! # The bug class this pins (band-aid-immune, BEHAVIORAL geometry)
//!
//! Every widget carries TWO size sources: `Renderable::layout` (the
//! single-leaf driver) and `Widget::measure_context` (the Mechanism-B
//! closure the connected reconciler stamps onto the shadow leaf —
//! `shadow.rs:1535`). Nothing structural forced them to agree. `Button`'s
//! `measure_context` routed through the label-ONLY `button_label_intrinsic`,
//! so THREE `Renderable::layout` reservations never reached a real tree:
//!
//! - the icon box (`icon_box + ICON_LABEL_GAP`, C1c / card p61-13),
//! - the shortcut hint (`hint_w + SHORTCUT_HINT_GAP`, p64-16 AIRTIGHT #22),
//! - the `ControlSize` padding/font-scale lever (p64-16).
//!
//! Observed: an icon-only `.shortcut()` toolbar button commits 24 px (pure
//! padding); paint right-aligns the hint to that box, placing "⇧⌘D" at
//! x = −23.4 — outside the button, across the icon glyph. A labeled
//! `.shortcut()` button commits 39.4 px short and the hint overdraws its
//! own label. `ToggleButton` has the same drift for its icon arm.
//!
//! ## The witnesses
//!
//! 1. **Parity** — mount the widget in a REAL connected tree
//!    (`HeadlessHarness`), read its committed rect, and compare against
//!    `Renderable::layout` on an identically-built instance. The two paths
//!    must agree to ≤ 1 px (Taffy rounds committed rects to whole px).
//!    Post-SSOT they agree by construction (both call the same per-type
//!    intrinsic); pre-fix each un-plumbed reservation is a parity gap.
//! 2. **First-principles floor** (icon-only + shortcut) — the committed
//!    width must fit at least the icon box + the independently-shaped hint
//!    glyphs. This guards the FORMULA itself: parity alone would pass if
//!    both paths were identically wrong.
//!
//! # AP#18 revert-replay
//!
//! - Revert `Button::intrinsic_size`/`measure_context` to the label-only
//!   `button_label_intrinsic` → every parity arm re-REDs.
//! - Drop the icon (or hint) reservation from the shared intrinsic → the
//!   floor arm and the matching parity arm re-RED.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_button_intrinsic_connected_parity
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_paint::Paragraph;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, Shortcut, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_text::LaidOutParagraph;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, row, toggle_button, ButtonVariant, ControlSize};

/// Fixture glyph — a plain filled square; only `icon.is_some()` matters to
/// the reservation arms.
const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="2" y="2" width="12" height="12" fill="#333333"/></svg>"##;

fn fixture_icon() -> openapp_paint::Icon {
    openapp_paint::Icon::template(ICON_SVG).expect("fixture svg parses")
}

fn shift_cmd_d() -> Shortcut {
    Shortcut::new(
        Modifiers::CMD | Modifiers::SHIFT,
        Key::Character("D".into()),
    )
}

/// Mount `make()` as the sole child of a root row in a REAL headless
/// connected tree and return its committed layout rect — the size the
/// Mechanism-B measure path actually resolves (`bounds_for_test_support`).
///
/// `Theme::light()` is forced so the harness cascade matches the
/// `ComputedStyle::root_default()` theme `lay_out_leaf` shapes against
/// (both resolve the same `font_size` — the parity comparison is
/// theme-apples-to-apples).
fn connected_committed_rect<W, F>(
    make: F,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed>
where
    W: Widget + 'static,
    F: Fn() -> W + 'static,
{
    let _theme_guard = force_system_theme_for_test(Theme::light());

    // sizing-ssot-32 re-bless: this parity harness measures the widget's
    // INTRINSIC committed size, so its mounting row must not stretch the child
    // on the cross (height) axis. Pre-S3 a bare `row()` did that implicitly
    // (default AlignItems::Start); post-S3 the default is Stretch, so the Start
    // opt-out is made EXPLICIT here — an anchor, not a weaken. The child hugs
    // its intrinsic height exactly as before the flip and every assertion below
    // is byte-identical.
    let mut app =
        WidgetApp::new(move || WidgetApp::root(row().align(AlignItems::Start).child(make())));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("intrinsic-parity-witness");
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
    // Two ticks settle the theme-signal effect flush + layout so the
    // committed-bounds sidecar is populated.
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
        (committed.size.width - intrinsic.width).abs() <= EPS,
        "{case}: connected-tree committed width ({:.2}) diverges from the \
         size door's intrinsic ({:.2}) — Widget::measure_context is \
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

// ─────────────────────────────────────────────────────────────────────────
// (1) The reported shape: icon-only + shortcut toolbar button. Parity AND
//     the first-principles floor (icon box + shaped hint glyphs must fit).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn icon_only_shortcut_button_commits_room_for_icon_and_hint() {
    on_main(|| {
        let make = || {
            button("")
                .icon(fixture_icon())
                .variant(ButtonVariant::Toolbar)
                .shortcut(shift_cmd_d())
        };
        let committed = connected_committed_rect(make);
        let intrinsic = door_intrinsic(&make());
        assert_parity("icon-only + shortcut", committed, intrinsic);

        // First-principles floor: the box must fit the icon glyph (a
        // font_size square) plus the independently-shaped hint glyphs —
        // BEFORE padding/gaps, so the floor stays valid if tokens change.
        let theme = openapp_style::ComputedStyle::root_default();
        let hint_w = LaidOutParagraph::from_simple_string(
            &shift_cmd_d().to_string(),
            13.0, // SHORTCUT_HINT_FONT_SIZE (crate-private; the menu-hint size)
            openapp_paint::Color::rgba(0, 0, 0, 0xFF),
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
        let floor = theme.font_size.max(2.0) + hint_w;
        assert!(
            committed.size.width >= floor,
            "icon-only + shortcut: committed width ({:.2}) cannot even fit \
             the icon box + hint glyphs ({floor:.2}) — the paint-time \
             right-aligned hint lands on/left of the icon",
            committed.size.width,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Labeled + icon — the C1c reservation must reach the connected tree.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn labeled_icon_button_connected_committed_matches_renderable_layout() {
    on_main(|| {
        let make = || button("Add Item").icon(fixture_icon());
        let committed = connected_committed_rect(make);
        let intrinsic = door_intrinsic(&make());
        assert_parity("labeled + icon", committed, intrinsic);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) Labeled + shortcut — the p64-16 #22 hint reservation must reach the
//     connected tree (pre-fix the hint overdraws its own label by ~23 px).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn labeled_shortcut_button_connected_committed_matches_renderable_layout() {
    on_main(|| {
        let make = || button("Save Changes").shortcut(shift_cmd_d());
        let committed = connected_committed_rect(make);
        let intrinsic = door_intrinsic(&make());
        assert_parity("labeled + shortcut", committed, intrinsic);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (4) The `ControlSize` lever — a `.size(Large)` button must commit a
//     STRICTLY larger box than the same Medium button in a real tree
//     (pre-fix `measure_context` hardwires Medium metrics for every size).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn size_lever_reaches_connected_tree() {
    on_main(|| {
        let large = connected_committed_rect(|| button("Go").size(ControlSize::Large));
        let medium = connected_committed_rect(|| button("Go"));
        assert!(
            large.size.width > medium.size.width && large.size.height > medium.size.height,
            "`.size(Large)` must commit a strictly larger connected-tree box \
             than Medium (Large {:?} vs Medium {:?}) — the size lever is not \
             reaching Widget::measure_context",
            large.size,
            medium.size,
        );
        // And Large parity: the committed Large box matches its own
        // size door's intrinsic.
        let intrinsic = door_intrinsic(&button("Go").size(ControlSize::Large));
        assert_parity("size lever (Large)", large, intrinsic);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (5) ToggleButton + icon — the p62-08 mirror of the C1c reservation must
//     reach the connected tree (same label-only measure drift as Button).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn toggle_button_icon_reservation_reaches_connected_tree() {
    on_main(|| {
        let make =
            || toggle_button("Bold", openapp_signals::Signal::new(false)).icon(fixture_icon());
        let committed = connected_committed_rect(make);
        let intrinsic = door_intrinsic(&make());
        assert_parity("ToggleButton + icon", committed, intrinsic);
    });
}
