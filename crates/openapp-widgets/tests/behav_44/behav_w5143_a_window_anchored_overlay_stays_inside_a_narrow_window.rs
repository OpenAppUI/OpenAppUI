//! **An overlay that anchors to the window stays inside a narrow window**
//! (card `w5-143`).
//!
//! The FindBar was a fixed 400 px anchored to the window's top trailing
//! corner: in a 360-px window its search pill ran 56 px past the leading edge
//! (past the LEFT edge left to right, the RIGHT edge right to left). The
//! ToastQueue's fixed 320-px pill did the same in a 280-px window. One rule
//! sizes every window-anchored overlay, `window_overlay::overlay_width_in`: its
//! wish, at most the window less its margin each side.
//!
//! Two legs:
//! - The FindBar gives in its query field: at 360 and 280 px, both directions,
//!   find and replace mode, every FIXED part (the disclosure, the counter band,
//!   the three cluster cells, the two replace buttons) keeps the width it has
//!   in an 800-px window, only the search and replacement fields shrink, and
//!   every part lies inside the window.
//! - The roster (the overlays that anchor to the WINDOW; menus, tooltips and
//!   pickers anchor to an owner through the popup solve and are not in it):
//!   FindBar, ToastQueue (trailing, leading, centre), CommandPalette, and the
//!   modal dialog as a control. Each is opened in windows 360 and 280 px wide,
//!   left to right and right to left, and stays inside the window: the FindBar
//!   and a toast keep a gap from both side edges (their margin; their painted
//!   change is diffed against the frame before they opened), the palette's
//!   mounted popup keeps its margin from BOTH side edges, centred (card
//!   `w5-156`: it was a control row, flush with both edges at 280 px), and the
//!   dialog's card lies inside `[0, width]`.
//!
//! RED before the card: the FindBar (both legs) and the ToastQueue at 280.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use crate::findbar_fixture;
use findbar_fixture::FindBarFixture;
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::headless::{Frame, HeadlessHarness};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_widget::{FindBarRegion, Sizable, WidgetApp};
use openapp_widgets::{
    column, container, find_bar, modal_dialog, text, CommandPalette, Toast, ToastPosition,
    ToastQueue,
};
use openapp_widgets_testkit::on_main;

const WIDTHS: [f32; 2] = [360.0, 280.0];
const HEIGHT: f32 = 240.0;
const DIRECTIONS: [LayoutDirection; 2] = [LayoutDirection::Ltr, LayoutDirection::Rtl];

fn install_catalog() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US catalog"),
    ));
}

fn inside<S>(r: openapp_geo::space::Rect<S>, width: f32) -> bool {
    r.origin.x >= -0.01 && r.origin.x + r.size.width <= width + 0.01
}

// ── Leg 1: the FindBar gives in its query field ──────────────────────────────

const FIXED: [(&str, FindBarRegion); 5] = [
    ("Disclosure", FindBarRegion::Disclosure),
    ("Counter", FindBarRegion::Counter),
    ("NavPrev", FindBarRegion::NavPrev),
    ("NavNext", FindBarRegion::NavNext),
    ("Close", FindBarRegion::Close),
];
const FIXED_REPLACE: [(&str, FindBarRegion); 2] = [
    ("Replace", FindBarRegion::ReplaceBtn),
    ("Replace all", FindBarRegion::ReplaceAllBtn),
];
const FLEXIBLE: [(&str, FindBarRegion, bool); 2] = [
    ("SearchField", FindBarRegion::SearchField, false),
    ("ReplaceField", FindBarRegion::ReplaceField, true),
];

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=in a window narrower than the FindBar's wish (360 and 280 px, both directions, find and replace mode) every fixed part keeps its 800-px width, only the search and replacement fields shrink, and every part lies inside the window — the region SSOT the paint, the hit-test and the IME read
#[test]
fn in_a_narrow_window_the_find_bar_gives_in_its_query_field() {
    on_main(|| {
        install_catalog();
        // Keep each width's actual prepared owner; fixed-part and flexible-field
        // comparisons still use the same production regions and numeric limits.
        // Each width retains an explicit FindBar owner, its registered editors,
        // and its published allocation; region queries never inspect an unbound bar.
        let view = |w: f32| {
            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(0.0, 0.0, w, HEIGHT)
        };
        let bars: Vec<_> = [800.0, WIDTHS[0], WIDTHS[1]]
            .into_iter()
            .map(|w| (w, FindBarFixture::new(find_bar().build(), view(w))))
            .collect();
        let region = |d, w, r, replace| {
            bars.iter()
                .find(|(width, _)| *width == w)
                .expect("declared fixture width")
                .1
                .region_rect_for_test(d, view(w), r, replace)
        };
        let mut failures = Vec::new();
        for d in DIRECTIONS {
            for replace in [false, true] {
                let mut fixed: Vec<(&str, FindBarRegion)> = FIXED.to_vec();
                if replace {
                    fixed.extend(FIXED_REPLACE);
                }
                for w in WIDTHS {
                    for (name, r) in &fixed {
                        let (Some(wide), Some(narrow)) =
                            (region(d, 800.0, *r, replace), region(d, w, *r, replace))
                        else {
                            failures.push(format!(
                                "{d:?} replace={replace} {w}: {name} does not resolve"
                            ));
                            continue;
                        };
                        if (wide.size.width - narrow.size.width).abs() > 0.01 {
                            failures.push(format!(
                                "{d:?} replace={replace} {w} px: the fixed part {name} is {:.1} wide (800 px: {:.1})",
                                narrow.size.width, wide.size.width
                            ));
                        }
                        if !inside(narrow, w) {
                            failures.push(format!("{d:?} replace={replace} {w} px: {name} {narrow:?} runs past the window"));
                        }
                    }
                    for (name, r, needs_replace) in FLEXIBLE {
                        if needs_replace && !replace {
                            continue;
                        }
                        let (Some(wide), Some(narrow)) =
                            (region(d, 800.0, r, replace), region(d, w, r, replace))
                        else {
                            failures.push(format!(
                                "{d:?} replace={replace} {w}: {name} does not resolve"
                            ));
                            continue;
                        };
                        if !(narrow.size.width > 0.0 && narrow.size.width < wide.size.width) {
                            failures.push(format!(
                                "{d:?} replace={replace} {w} px: {name} is {:.1} wide (800 px: {:.1}) — the field must be the part that gives",
                                narrow.size.width, wide.size.width
                            ));
                        }
                        if !inside(narrow, w) {
                            failures.push(format!("{d:?} replace={replace} {w} px: {name} {narrow:?} runs past the window"));
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-143] the FindBar does not give in its query field\n{}",
            failures.join("\n")
        );
    });
}

// ── Leg 2: the roster of window-anchored overlays ────────────────────────────

fn harness(app: WidgetApp, width: f32, d: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    let mut app = app;
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width,
            height: HEIGHT,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, d);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The painted change between `before` and `after` keeps a gap from both side
/// edges of a window `width` wide.
fn change_keeps_its_margins(
    name: &str,
    before: &Frame,
    after: &Frame,
    width: f32,
) -> Result<(), String> {
    let Some(b) = before.diff(after).bbox_logical() else {
        return Err(format!("{name}: opening it changed no pixel"));
    };
    if b.origin.x < 1.0 || b.origin.x + b.size.width > width - 1.0 {
        return Err(format!(
            "{name}: its painted change spans x {:.1}..{:.1} in a {width}-px window — it runs to or past the edge",
            b.origin.x,
            b.origin.x + b.size.width
        ));
    }
    Ok(())
}

fn find_bar_row(width: f32, d: LayoutDirection) -> Result<(), String> {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut h = harness(
        WidgetApp::new_once(|| WidgetApp::root(text("haystack")))
            .with_find_bar(openapp_widgets::find_bar_surface),
        width,
        d,
    );
    let before = h.snapshot();
    let _ = h.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = h.snapshot();
    change_keeps_its_margins("FindBar", &before, &after, width)
}

fn toast_row(position: ToastPosition, width: f32, d: LayoutDirection) -> Result<(), String> {
    // A toast pushed before the window exists slides in on its first viewport
    // (behav_40's ordering); reduce motion lands it at rest at once. The
    // "before" frame is the same app with an empty queue.
    openapp_widget::animation::set_reduce_motion_for_test(true);
    let frame = |with_toast: bool| {
        let queue = ToastQueue::new().position(position);
        if with_toast {
            queue.push(Toast::info("Saved").duration(Duration::from_secs(600)));
        }
        let app = WidgetApp::new_once(|| WidgetApp::root(text("page")))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = harness(app, width, d);
        let window = h.window_id();
        // Install the real presenter in the created receiving window; compare
        // the same frames.
        h.app_mut()
            .install_detached(window, openapp_widget::OverlayOrigin::Window, move || queue);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.snapshot()
    };
    let (before, after) = (frame(false), frame(true));
    change_keeps_its_margins(&format!("ToastQueue {position:?}"), &before, &after, width)
}

fn palette_row(width: f32, d: LayoutDirection) -> Result<(), String> {
    // Open from its first frame (it autofocuses its search field).
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut h = harness(
        WidgetApp::new_once(|| {
            WidgetApp::root(
                column().child(
                    CommandPalette::<String>::new(Signal::new(true))
                        .items(Signal::new(vec!["Open".to_owned(), "Save".to_owned()])),
                ),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface),
        width,
        d,
    );
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // The mounted popup's bounds; else the autofocused search field's.
    let bounds = h
        .mounted_popup_ids()
        .into_iter()
        .find_map(|id| h.widget_bounds(id))
        .or_else(|| h.focused_widget().and_then(|id| h.widget_bounds(id)));
    let Some(bounds) = bounds else {
        return Err(
            "CommandPalette: neither a mounted popup nor its focused field after opening it"
                .to_owned(),
        );
    };
    // w5-156: the palette takes the window-anchored overlay's margin (ruling
    // a1: the FindBar's, the spacing ramp's `lg`) from both side edges, centred.
    let margin = openapp_style::defaults::palette_margin(
        &openapp_style::ComputedStyle::root_default().spacing,
    );
    let (lead, trail) = (
        bounds.origin.x,
        width - (bounds.origin.x + bounds.size.width),
    );
    if inside(bounds, width) && (lead - margin).abs() <= 1.0 && (trail - margin).abs() <= 1.0 {
        Ok(())
    } else {
        Err(format!(
            "CommandPalette: {bounds:?} keeps {lead:.1} / {trail:.1} px from the edges of a {width}-px window, not its {margin}-px margin on both sides"
        ))
    }
}

/// The dialog's card: from the window's centre, the run of the centre pixel's
/// colour along the centre row (the card holds an empty 200×80 box).
fn dialog_row(width: f32, d: LayoutDirection) -> Result<(), String> {
    let visible = Signal::new(false);
    let v = visible.clone();
    let mut h = harness(
        WidgetApp::new_once(move || {
            WidgetApp::root(modal_dialog(
                v.clone(),
                container().width(200.0).height(80.0),
            ))
        })
        .with_find_bar(openapp_widgets::find_bar_surface),
        width,
        d,
    );
    visible.set(true);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let f = h.snapshot();
    let (cx, cy) = (width * 0.5, HEIGHT * 0.5);
    let card = f.pixel_logical(cx, cy);
    let mut left = cx;
    while left > 0.0 && f.pixel_logical(left - 1.0, cy) == card {
        left -= 1.0;
    }
    let mut right = cx;
    while right < width - 1.0 && f.pixel_logical(right + 1.0, cy) == card {
        right += 1.0;
    }
    if left >= 1.0 && right <= width - 2.0 {
        Ok(())
    } else {
        Err(format!(
            "modal dialog: its card spans x {left:.0}..{right:.0} in a {width}-px window"
        ))
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=every overlay that anchors to the window (FindBar; ToastQueue trailing / leading / centre; CommandPalette; the modal dialog as a control) opened in a 360- and a 280-px window, both directions, stays inside the window — the one width rule `overlay_width_in`; the palette keeps its margin from both side edges, centred (w5-156)
#[test]
fn every_window_anchored_overlay_stays_inside_a_narrow_window() {
    on_main(|| {
        install_catalog();
        let mut failures = Vec::new();
        for d in DIRECTIONS {
            for w in WIDTHS {
                let mut rows: Vec<Result<(), String>> = vec![find_bar_row(w, d)];
                for p in [
                    ToastPosition::BottomTrailing,
                    ToastPosition::BottomLeading,
                    ToastPosition::BottomCenter,
                ] {
                    rows.push(toast_row(p, w, d));
                }
                rows.push(palette_row(w, d));
                rows.push(dialog_row(w, d));
                for r in rows {
                    if let Err(e) = r {
                        failures.push(format!("{d:?} {w} px: {e}"));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-143] a window-anchored overlay runs past a narrow window\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L1; kind=source-arm; mechanism=the window-anchored overlays size themselves through the one rule: find_bar.rs and toast.rs call `window_overlay::overlay_width_in`, and neither sizes its rect with its bare wish constant
#[test]
fn the_window_anchored_overlays_share_one_width_rule() {
    // Pin the actual allocation producers and the resolved width they return.
    let find = include_str!("../../src/find_bar.rs");
    let toast = include_str!("../../src/toast.rs");
    assert!(
        overlay_width_source::findbar_uses_clamped_width(find),
        "FindBar allocation bypasses the shared width rule"
    );
    assert!(
        overlay_width_source::toast_uses_clamped_width(toast),
        "Toast allocation bypasses the shared width rule"
    );
}

#[path = "../support/overlay_width_source.rs"]
mod overlay_width_source;
