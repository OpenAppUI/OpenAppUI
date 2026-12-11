//! **An idle frame with an overlay open lays out nothing** (card `w3-18`).
//!
//! Phase 7.1's layout is incremental: a frame in which nothing changed
//! re-solves no subtree, measures nothing, and — once every animation has
//! settled — asks the platform for no further frame, so the live loop runs no
//! `layout::pass` at all. w3-12's counters showed open overlays breaking that
//! (a modal solved every frame in a fresh ephemeral `ShadowTree`).
//!
//! Every overlay KIND is opened through the real runtime — each popup a roster
//! widget opens on a click (Dropdown, Combobox, FontPicker, MenuButton,
//! SplitButton, DatePicker, DateTimePicker, ColorWell), the text context menu,
//! a tooltip, the find bar, a toast, and a modal dialog — its open animation is
//! run to completion on the injected clock, and then N bare idle ticks must
//! each read:
//!
//! * `FrameReport::layout_solved == 0` (no subtree re-solved),
//! * no frame request (`NextWake::Soon`, or a timed wake within 50 ms — an
//!   animation's next frame; a caret blink or a toast's lifetime is a timer,
//!   not a frame request),
//! * over the N ticks no shadow tree was solved and no widget measured —
//!   the window's persistent tree OR a detached one (`layout_work_counts`),
//! * and the content-floor pass measured and re-solved nothing (w3-12's
//!   counters).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::Rect;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::NextWake;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::test_support::{content_floor_counts_for_test, layout_work_counts_for_test};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, modal_dialog, text};

use crate::common::on_main;
use crate::style_support::overlay::{locate, mount_with, overlay_cases};

const IDLE_TICKS: usize = 5;

/// Whether a wake decision asks the platform for a FRAME: `Soon`, or a timed
/// wake due within a frame's reach (an animation asks for its next frame as
/// `At(now + 16 ms)` on the injected clock). A real timer — a caret blink
/// (~530 ms), a toast's lifetime (seconds) — is not a frame request.
pub(crate) fn asks_for_a_frame(wake: &NextWake) -> bool {
    wake.is_soon()
        || wake.deadline().is_some_and(|t| {
            t.saturating_duration_since(openapp_platform::clock::now()) <= Duration::from_millis(50)
        })
}

// Run the open animations to completion on the injected clock.
// w6-06b5: preserve the recorded three 250ms samples and two following frames explicitly.

/// The offender lines for `IDLE_TICKS` idle frames of a settled harness.
fn idle_verdict(name: &str, h: &mut HeadlessHarness<WidgetApp>) -> Vec<String> {
    let mut out = Vec::new();
    let _ = content_floor_counts_for_test();
    let _ = layout_work_counts_for_test();
    let mut solved = Vec::new();
    let mut soon = 0;
    for _ in 0..IDLE_TICKS {
        h.tick();
        let report = h.last_frame().expect("a ticked harness reports its frame");
        solved.push(report.layout_solved);
        if asks_for_a_frame(&report.wake) {
            soon += 1;
        }
    }
    let (measured, resolved) = content_floor_counts_for_test();
    let (solves, leaf_measures) = layout_work_counts_for_test();
    if solves != 0 || leaf_measures != 0 {
        out.push(format!(
            "{name}: {solves} shadow-tree solves and {leaf_measures} widget measures over \
             {IDLE_TICKS} idle frames"
        ));
    }
    if solved.iter().any(|&n| n != 0) {
        out.push(format!(
            "{name}: layout re-solved {solved:?} subtrees over {IDLE_TICKS} idle frames"
        ));
    }
    if soon != 0 {
        out.push(format!(
            "{name}: {soon} of {IDLE_TICKS} idle frames asked for the next frame"
        ));
    }
    if measured != 0 || resolved != 0 {
        out.push(format!(
            "{name}: the content-floor pass measured {measured} children and re-solved \
             {resolved} times over {IDLE_TICKS} idle frames"
        ));
    }
    out
}

#[test]
fn an_idle_frame_with_an_overlay_open_lays_out_nothing() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = Theme::light();
        let mut out = Vec::new();
        let mut opened = 0;
        for case in overlay_cases() {
            let mut h = mount_with(&theme, case.build, case.customize);
            let Some(r): Option<Rect> = locate(&h, case.type_name) else {
                out.push(format!("{}: the host widget was not found", case.name));
                continue;
            };
            let resting = h.framebuffer_rgba();
            (case.open)(&mut h, r);
            for _ in 0..3 {
                let _ = h.advance(Duration::from_millis(250));
                for _ in 0..2 {
                    let _ = h.tick();
                }
            }
            // Opened = the window's pixels changed (the w3-08 sweep's test).
            if h.framebuffer_rgba() == resting {
                out.push(format!(
                    "{}: nothing opened (the pixels never changed)",
                    case.name
                ));
                continue;
            }
            opened += 1;
            out.extend(idle_verdict(case.name, &mut h));
        }
        // A modal dialog, visible from its first frame.
        {
            let build: fn() -> Box<dyn Widget> = || {
                Box::new(
                    column()
                        .child(text("page"))
                        .child(modal_dialog(Signal::new(true), text("a modal body"))),
                )
            };
            let mut h = mount_with(&theme, build, |app| app);
            for _ in 0..3 {
                let _ = h.advance(Duration::from_millis(250));
                for _ in 0..2 {
                    let _ = h.tick();
                }
            }
            opened += 1;
            out.extend(idle_verdict("ModalDialog (visible)", &mut h));
        }
        assert!(
            opened >= 12,
            "the roster opened only {opened} overlays: it rotted\n  {}",
            out.join("\n  ")
        );
        out
    });
    assert!(
        offenders.is_empty(),
        "an idle frame with an overlay open still lays out:\n  {}",
        offenders.join("\n  ")
    );
}

/// **A modal skipped on idle frames still re-anchors on a resize** (card
/// `w3-18`). The idle-frame fix lets a modal keep last frame's window-anchored
/// rects while the layout pass skips; the one thing that must then still move
/// it is a window resize. After several idle frames, a resize re-centres the
/// modal's body in the NEW window (control: before the resize it was centred in
/// the old one).
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_modal_re_anchors_on_a_resize_after_idle_frames() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let build: fn() -> Box<dyn Widget> = || {
            Box::new(
                column()
                    .child(text("page"))
                    .child(modal_dialog(Signal::new(true), text("the modal body"))),
            )
        };
        let mut h = mount_with(&Theme::light(), build, |app| app);
        for _ in 0..3 {
            let _ = h.advance(Duration::from_millis(250));
            for _ in 0..2 {
                let _ = h.tick();
            }
        }
        {
            let __w606_frame_count: u64 = 5;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let centre_x = |h: &HeadlessHarness<WidgetApp>| -> f32 {
            let hit = h
                .find(openapp_platform::query::Query::label("the modal body"))
                .unique_ax()
                .expect("the modal body is published");
            let r = hit
                .bounds
                .or_else(|| hit.widget_id().and_then(|id| h.widget_bounds(id)))
                .expect("the modal body is laid out");
            r.origin.x + r.size.width / 2.0
        };
        let before = centre_x(&h);
        let old_w = crate::style_support::overlay::WIN.width;
        assert!(
            (before - old_w / 2.0).abs() <= 1.0,
            "control: the modal body is centred in the window before the resize ({before} vs {})",
            old_w / 2.0
        );
        let new_w = old_w + 200.0;
        h.resize(openapp_geo::Size {
            width: new_w,
            height: crate::style_support::overlay::WIN.height,
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = centre_x(&h);
        assert!(
            (after - new_w / 2.0).abs() <= 1.0,
            "after idle frames, a resize left the modal anchored to the OLD window: its body \
             is centred at x = {after}, the new window's centre is {}",
            new_w / 2.0
        );
    });
}
