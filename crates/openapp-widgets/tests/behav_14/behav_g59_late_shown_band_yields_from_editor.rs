#![forbid(unsafe_code)]
//! **G59 / card K9 — a late-shown page band takes its height from the editor,
//! not from the footer's slot.**
//!
//! The consumer chrome is
//! `stack{ column[ toolbar, row[rail, workspace.fill()].fill(), band, footer ]
//! .height(Percent(1.0)).fill() ] }`, where `workspace` is a `Stack` wrapping a
//! paged `RichDocArea` (an `IntrinsicFill` `c.max`-reporting viewport leaf).
//!
//! A `NotificationBanner` raised LIVE (after the first solve) must take its
//! band height OFF the editor row — the footer must not move and the band must
//! not ink over it. The G44a widget fix already makes a settled-hidden banner a
//! zero-height slot and a shown banner a band-tall slot; this witness pins the
//! SIZING half one level up: the `workspace` `Stack`'s structural self-pin froze
//! its first-solve box as a definite `Length`, so the `.fill()` row could not
//! shrink when the band grew — the column overflowed the window and the band
//! inked over the footer (`workspace_bottom` stayed 966 instead of dropping to
//! 925; GAPS G59).
//!
//! Band-aid-immune: every assertion reads GENUINE resolved rects from the
//! production connected solve's per-child `WidgetBounds` (the `lay_out_column`
//! production-bounds idiom, driven live through `HeadlessHarness`) — never a
//! getter or flag the fix could invent. The core invariant is expressed as a
//! relation between the editor row and the band that ALSO encodes "footer did
//! not move" and "no overpaint": in the quiet state the footer sits flush at the
//! row's bottom, so `band.bottom` in the shown state must land exactly where the
//! footer's top was — the band fills the space vacated by the shrunk editor and
//! nothing spills past it.

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Dimension, Theme};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, notification_banner, rich_doc_area, row, spacer, stack, Severity};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
const TOOLBAR_H: f32 = 40.0;
const FOOTER_H: f32 = 30.0;
const RAIL_W: f32 = 60.0;

// Taffy whole-pixel rounding can shift a stacked boundary by ~1px per rounded
// coordinate.
const EPS: f32 = 1.5;
// A collapsed (settled-hidden) band must be ~zero height.
const EPS_ZERO: f32 = 0.5;

/// Build the G59 chrome. `band_above` places the band ABOVE the editor row
/// (the overflow-direction-flip arm); otherwise below it (the shipped shape).
fn build(visible: Signal<bool>, band_above: bool) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let banner = notification_banner("Auto-save failed: No space left on device.")
            .level(Severity::Error)
            .visible(visible.clone());
        // `workspace` = a Stack wrapping the paged editor (the G22 element).
        let workspace = stack().child(rich_doc_area().paged(true).fill()).fill();
        let middle = row().child(spacer().width(RAIL_W)).child(workspace).fill();

        let mut col = column().child(spacer().height(TOOLBAR_H));
        if band_above {
            col = col.child(banner).child(middle);
        } else {
            col = col.child(middle).child(banner);
        }
        col = col.child(spacer().height(FOOTER_H));

        WidgetApp::root(stack().child(col.height(Dimension::Percent(1.0)).fill()))
    })
    .theme(Signal::new(Theme::light()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// The GENUINE resolved rect of the first widget whose `type_name` ends with
/// `suffix`, from the connected solve's per-child `WidgetBounds`.
fn rect_of(
    harness: &HeadlessHarness<WidgetApp>,
    suffix: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let root = runtime.root().unwrap();
    let mut stack = vec![root];
    let mut found: Option<WidgetId> = None;
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name().ends_with(suffix) {
                found = Some(id);
                break;
            }
            let mut ch = Vec::new();
            w.children(&mut ch);
            stack.extend(ch);
        }
    }
    drop(arena);
    runtime
        .bounds_for_test_support()
        .get(found.unwrap_or_else(|| panic!("no widget ending in {suffix}")))
        .unwrap_or_else(|| panic!("{suffix} has no resolved bounds"))
}

fn editor_rect(
    h: &HeadlessHarness<WidgetApp>,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rect_of(h, "RichDocArea")
}
fn band_rect(
    h: &HeadlessHarness<WidgetApp>,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rect_of(h, "NotificationBanner")
}

// The editor's caret timer stays armed, so a settle never quiesces: keep the
// counted samples, then establish reactive/paint quiescence without waiting
// for the permanent caret to end.

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 1 — the quiet band reserves no slot; the footer sits flush at the
//  editor row's bottom (the G44a zero-slot, now consumed one level up).
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn quiet_band_reserves_no_slot_below_the_editor() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let visible = Signal::new(false);
        let mut h = build(visible, false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let band = band_rect(&h);
        assert!(
            band.size.height <= EPS_ZERO,
            "a settled-hidden band must reserve ZERO height; got {}",
            band.size.height
        );
        // The editor row fills to the footer: editor bottom == window - footer.
        let editor = editor_rect(&h);
        let expected_bottom = WIN.height - FOOTER_H;
        assert!(
            (editor.origin.y + editor.size.height - expected_bottom).abs() <= EPS,
            "quiet: the editor must fill down to the footer top (expected \
             bottom {expected_bottom}, got {})",
            editor.origin.y + editor.size.height
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 2 — the LIVE-shown band takes its height from the EDITOR: the editor
//  shrinks by the band, the band fills the vacated space, the footer does not
//  move and nothing overpaints it. THE G59 ACCEPTANCE.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn live_shown_band_takes_its_height_from_the_editor() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let visible = Signal::new(false);
        let mut h = build(visible.clone(), false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let editor_quiet = editor_rect(&h);
        let quiet_bottom = editor_quiet.origin.y + editor_quiet.size.height;

        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut h;
            let visible: &Signal<bool> = &visible;
            visible.set(true);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }

        let editor_shown = editor_rect(&h);
        let band = band_rect(&h);
        let band_h = band.size.height;
        assert!(band_h > 1.0, "a shown band must reserve a real band");

        // (a) The editor SHRANK by exactly the band height.
        let shrink = editor_quiet.size.height - editor_shown.size.height;
        assert!(
            (shrink - band_h).abs() <= EPS,
            "the editor must give the band EXACTLY its height: editor shrank \
             {shrink}, band is {band_h}"
        );
        // (b) The band sits directly below the shrunk editor.
        let editor_shown_bottom = editor_shown.origin.y + editor_shown.size.height;
        assert!(
            (band.origin.y - editor_shown_bottom).abs() <= EPS,
            "the band must sit at the editor's new bottom (editor bottom \
             {editor_shown_bottom}, band top {})",
            band.origin.y
        );
        // (c) The footer did NOT move / nothing overpaints it: the band's
        //     bottom lands exactly where the footer's top was in the quiet
        //     state (the editor row was flush to the footer then).
        let band_bottom = band.origin.y + band.size.height;
        assert!(
            (band_bottom - quiet_bottom).abs() <= EPS,
            "the band must fill the space the editor vacated and NOT spill \
             past the footer top: band bottom {band_bottom}, footer top was \
             {quiet_bottom} (a difference of {} px — the band overpainted the \
             footer / window edge)",
            band_bottom - quiet_bottom
        );
        // (d) The whole band is inside the window (no clipping at the edge).
        assert!(
            band_bottom <= WIN.height + EPS,
            "the band must be fully within the window; its bottom is \
             {band_bottom} against a {}px window",
            WIN.height
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 3 — hiding the band returns the height to the editor.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn hiding_the_band_returns_the_height_to_the_editor() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let visible = Signal::new(false);
        let mut h = build(visible.clone(), false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let editor_quiet_h = editor_rect(&h).size.height;

        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut h;
            let visible: &Signal<bool> = &visible;
            visible.set(true);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }
        assert!(
            editor_rect(&h).size.height < editor_quiet_h - 1.0,
            "precondition: showing shrinks the editor"
        );

        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut h;
            let visible: &Signal<bool> = &visible;
            visible.set(false);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }
        let editor_requiet_h = editor_rect(&h).size.height;
        assert!(
            (editor_requiet_h - editor_quiet_h).abs() <= EPS,
            "hiding the band must return the editor to its full height \
             (quiet {editor_quiet_h}, re-quiet {editor_requiet_h})"
        );
        assert!(
            band_rect(&h).size.height <= EPS_ZERO,
            "the settled-hidden band collapses its slot again"
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 4 — the COLD-shown arm stays correct AND matches the live-shown
//  geometry (the same layout whether the band was up at build or raised live).
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn cold_shown_matches_live_shown() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        // COLD: built with the band already visible.
        let mut cold = build(Signal::new(true), false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = cold.now();
            for _ in 0..__w606_frame_count {
                let _ = cold.tick();
            }
        };
        for _ in 0..64 {
            let _ = cold.advance(Duration::from_millis(16));
        }
        cold.tick_until_idle();
        {
            let __w606_frame_count: u64 = 1;
            let _ = cold.now();
            for _ in 0..__w606_frame_count {
                let _ = cold.tick();
            }
        };
        let cold_editor_bottom = {
            let e = editor_rect(&cold);
            e.origin.y + e.size.height
        };
        let cold_band_bottom = {
            let b = band_rect(&cold);
            b.origin.y + b.size.height
        };

        // LIVE: raised after the first solve.
        let visible = Signal::new(false);
        let mut live = build(visible.clone(), false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = live.now();
            for _ in 0..__w606_frame_count {
                let _ = live.tick();
            }
        };
        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut live;
            let visible: &Signal<bool> = &visible;
            visible.set(true);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }
        let live_editor_bottom = {
            let e = editor_rect(&live);
            e.origin.y + e.size.height
        };
        let live_band_bottom = {
            let b = band_rect(&live);
            b.origin.y + b.size.height
        };

        assert!(
            (cold_editor_bottom - live_editor_bottom).abs() <= EPS,
            "cold-shown and live-shown must agree on the editor bottom \
             (cold {cold_editor_bottom}, live {live_editor_bottom})"
        );
        assert!(
            (cold_band_bottom - live_band_bottom).abs() <= EPS,
            "cold-shown and live-shown must agree on the band bottom \
             (cold {cold_band_bottom}, live {live_band_bottom})"
        );
        // Both must keep the band above the footer.
        assert!(
            live_band_bottom <= WIN.height - FOOTER_H + EPS,
            "the band must stay above the footer band; band bottom \
             {live_band_bottom}, footer top {}",
            WIN.height - FOOTER_H
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 5 — band ABOVE the editor: the same redistribution, opposite
//  direction. Showing pushes the editor DOWN by the band; the footer still
//  does not move and the editor bottom stays flush to it.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn band_above_editor_pushes_editor_down_not_the_footer() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let visible = Signal::new(false);
        let mut h = build(visible.clone(), true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let editor_quiet = editor_rect(&h);
        let quiet_top = editor_quiet.origin.y;
        let quiet_bottom = editor_quiet.origin.y + editor_quiet.size.height;

        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut h;
            let visible: &Signal<bool> = &visible;
            visible.set(true);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }

        let editor_shown = editor_rect(&h);
        let band = band_rect(&h);
        let band_h = band.size.height;
        assert!(band_h > 1.0, "a shown band must reserve a real band");

        // The editor top moved DOWN by the band height (the band is above it).
        assert!(
            (editor_shown.origin.y - (quiet_top + band_h)).abs() <= EPS,
            "band-above: the editor top must drop by the band height \
             (expected {}, got {})",
            quiet_top + band_h,
            editor_shown.origin.y
        );
        // The editor BOTTOM did not move — the footer stayed put, the editor
        // yielded height, not the footer's slot.
        let editor_shown_bottom = editor_shown.origin.y + editor_shown.size.height;
        assert!(
            (editor_shown_bottom - quiet_bottom).abs() <= EPS,
            "band-above: the editor bottom (== footer top) must not move \
             (quiet {quiet_bottom}, shown {editor_shown_bottom})"
        );
        // The band does not overlap the editor.
        assert!(
            band.origin.y + band.size.height <= editor_shown.origin.y + EPS,
            "band-above: the band must sit ABOVE the editor, not over it"
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 6 — paint no-overlap arm: the shown band's resolved rect does not
//  intersect the footer's slot region (the overpaint the pixels show).
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn shown_band_rect_does_not_overlap_the_footer_slot() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let visible = Signal::new(false);
        let mut h = build(visible.clone(), false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let harness: &mut HeadlessHarness<WidgetApp> = &mut h;
            let visible: &Signal<bool> = &visible;
            visible.set(true);
            SignalRuntime::flush();
            let _ = harness.tick();
            for _ in 0..64 {
                let _ = harness.advance(Duration::from_millis(16));
            }
            harness.tick_until_idle();
        }

        let band = band_rect(&h);
        // The footer slot is the bottom FOOTER_H of the window.
        let footer_top = WIN.height - FOOTER_H;
        let band_bottom = band.origin.y + band.size.height;
        assert!(
            band_bottom <= footer_top + EPS,
            "the band rect must not intrude into the footer slot: band bottom \
             {band_bottom}, footer slot starts at {footer_top}"
        );
        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}
