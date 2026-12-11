//! **Phase 6.3 polish — DatePicker / TimePicker / ColorWell disabled-state
//! paint dim.**
//!
//! Band-aid-immune RED→GREEN witnesses for the confirmed defect: all three
//! pickers GATE interaction on their disabled `MaybeSignal<bool>` (the `handle`
//! early-return) but their `paint` NEVER reads it — so a `.disabled(true)`
//! picker was BYTE-IDENTICAL to an enabled one (no visible dim, and a reactive
//! `.disabled(signal)` flip never re-painted). The sibling `Dropdown` reads
//! `self.is_disabled.get()` (SUBSCRIBING) in paint and dims its foreground by a
//! 0.5-opacity wash (`with_opacity`, dropdown.rs); `RadioGroup` does the same.
//! This file pins the same treatment on the three pickers.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! These are **paint-observable behavioral** tests. Like the Dropdown
//! disabled-dim precedent (`behav_p62_dropdown_disabled_and_keynav.rs`), the
//! dim is only visible in the RENDERED PIXELS — `MockPainter` records
//! `PaintCall::Other` for `stroke_rect` and captures no color for
//! `draw_paragraph` / fills, so the mechanism is asserted via real Skia
//! raster readback: the total foreground "ink darkness" (Σ `765 - (r+g+b)`
//! over every painted pixel, 0 for white) of a `.disabled(true)` picker is
//! STRICTLY LESS than the enabled picker's. We assert the *mechanism* (a
//! strict dim delta + a reactive re-paint on signal flip), NOT exact pixel
//! values.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `with_opacity(.., opacity)` dim in any picker's `paint` (or
//! the `self.<disabled>.get()` read) makes the disabled + enabled passes
//! render identically → the `..._disabled_dims_...` arm re-REDs (the totals
//! become equal); the `..._disabled_flip_repaints_dim` reactive arm re-REDs
//! because a `.get()`-less paint never re-runs on the signal write.
//!
//! # RUN
//!
//! cargo test -p openapp-widgets --features __test-support --test behav_p63_picker_disabled_dim

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{color_well, date_picker, time_picker, CalendarDate, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// leaked `SignalScope` (the Dropdown witness helper) so paint bodies that read
/// the prefs signal (TimePicker's cascade) have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Paint `w` into a fresh Skia raster surface (opaque-white background, via the
/// shared `render_one_frame` harness) and return the total foreground "ink
/// darkness" — Σ over every painted pixel of `765 - (r + g + b)` (0 for a white
/// pixel, large for dark/saturated ink). Dimming foreground alpha toward the
/// white surface STRICTLY lowers this total.
fn ink_darkness<W: openapp_widget::Widget>(w: &W, width: u32, height: u32) -> u64 {
    let mut slot = Some(common::new_skia_surface(width, height));
    common::render_one_frame(w, &mut slot);
    let mut surface = slot.expect("surface returned");

    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "Surface::read_pixels failed"
    );
    rgba.chunks_exact(4)
        .map(|px| 765u64.saturating_sub(px[0] as u64 + px[1] as u64 + px[2] as u64))
        .sum()
}

const W: u32 = 200;
const H: u32 = 28;

// ═════════════════════════════════════════════════════════════════════════
// DatePicker
// ═════════════════════════════════════════════════════════════════════════

/// A `.disabled(true)` DatePicker dims its trigger foreground (border +
/// placeholder/label) — the rendered ink-darkness is STRICTLY LESS than the
/// enabled trigger's. Pre-fix `paint` never read the `disabled` signal, so the
/// two passes rendered identically.
#[test]
fn date_picker_disabled_dims_trigger() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ink = |disabled: bool| -> u64 {
                    let dp = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 7, 19))))
                        .placeholder("Select date")
                        .disabled(disabled);
                    ink_darkness(&dp, W, H)
                };
                let enabled = ink(false);
                let disabled = ink(true);
                assert!(
                    enabled > 0,
                    "DatePicker enabled trigger must render non-zero foreground ink \
                     (border + placeholder). Got {enabled}."
                );
                assert!(
                    disabled < enabled,
                    "DatePicker `.disabled(true)` must dim the trigger foreground: the \
                     rendered ink-darkness ({disabled}) must be STRICTLY LESS than the \
                     enabled total ({enabled}). Pre-fix paint never read `disabled` \
                     (AP#18 revert arm)."
                );
            });
        });
    });
}

/// A `.disabled(Signal<bool>)` DatePicker re-paints dimmed AFTER the signal
/// flips true — proves `paint` reads `self.disabled.get()` (subscribing), not a
/// snapshot. Paints the SAME widget twice (false → true).
#[test]
fn date_picker_disabled_flip_repaints_dim() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dis = Signal::<bool>::new(false);
                let dp = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 7, 19))))
                    .placeholder("Select date")
                    .disabled(dis.clone());
                let bright = ink_darkness(&dp, W, H);
                dis.set(true);
                let dimmed = ink_darkness(&dp, W, H);
                assert!(
                    dimmed < bright,
                    "DatePicker `.disabled(Signal)` must dim after the signal flips true \
                     (paint reads `self.disabled.get()`). Got bright={bright}, dimmed={dimmed}."
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// TimePicker
// ═════════════════════════════════════════════════════════════════════════

/// A `.disabled(true)` TimePicker dims its H/M(/S) segment ink — strictly less
/// ink-darkness than the enabled picker.
#[test]
fn time_picker_disabled_dims_segments() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ink = |disabled: bool| -> u64 {
                    let tp = time_picker(Signal::new(Time::from_hms(13, 45, 0))).disabled(disabled);
                    ink_darkness(&tp, W, H)
                };
                let enabled = ink(false);
                let disabled = ink(true);
                assert!(
                    enabled > 0,
                    "TimePicker enabled must render non-zero segment ink. Got {enabled}."
                );
                assert!(
                    disabled < enabled,
                    "TimePicker `.disabled(true)` must dim its segment ink: disabled \
                     ({disabled}) must be STRICTLY LESS than enabled ({enabled}). Pre-fix \
                     paint never read `is_disabled` (AP#18 revert arm)."
                );
            });
        });
    });
}

/// A `.disabled(Signal<bool>)` TimePicker re-paints dimmed after the flip —
/// proves the subscribing `self.is_disabled.get()` read in paint.
#[test]
fn time_picker_disabled_flip_repaints_dim() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dis = Signal::<bool>::new(false);
                let tp = time_picker(Signal::new(Time::from_hms(13, 45, 0))).disabled(dis.clone());
                let bright = ink_darkness(&tp, W, H);
                dis.set(true);
                let dimmed = ink_darkness(&tp, W, H);
                assert!(
                    dimmed < bright,
                    "TimePicker `.disabled(Signal)` must dim after the signal flips true. \
                     Got bright={bright}, dimmed={dimmed}."
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// ColorWell
// ═════════════════════════════════════════════════════════════════════════

/// A `.disabled(true)` ColorWell dims its swatch (fill + border) — strictly less
/// ink-darkness than the enabled well. A saturated opaque bound color makes the
/// dim measurable against the white surface.
#[test]
fn color_well_disabled_dims_swatch() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ink = |disabled: bool| -> u64 {
                    let cw = color_well(Signal::new(Some(Color::rgba(0x30, 0x60, 0xC0, 0xFF))))
                        .disabled(disabled);
                    ink_darkness(&cw, W, H)
                };
                let enabled = ink(false);
                let disabled = ink(true);
                assert!(
                    enabled > 0,
                    "ColorWell enabled must render non-zero swatch ink. Got {enabled}."
                );
                assert!(
                    disabled < enabled,
                    "ColorWell `.disabled(true)` must dim its swatch (fill + border): \
                     disabled ({disabled}) must be STRICTLY LESS than enabled ({enabled}). \
                     Pre-fix paint never read `disabled` (AP#18 revert arm)."
                );
            });
        });
    });
}

/// A `.disabled(Signal<bool>)` ColorWell re-paints dimmed after the flip —
/// proves the subscribing `self.disabled.get()` read in paint.
#[test]
fn color_well_disabled_flip_repaints_dim() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dis = Signal::<bool>::new(false);
                let cw = color_well(Signal::new(Some(Color::rgba(0x30, 0x60, 0xC0, 0xFF))))
                    .disabled(dis.clone());
                let bright = ink_darkness(&cw, W, H);
                dis.set(true);
                let dimmed = ink_darkness(&cw, W, H);
                assert!(
                    dimmed < bright,
                    "ColorWell `.disabled(Signal)` must dim after the signal flips true. \
                     Got bright={bright}, dimmed={dimmed}."
                );
            });
        });
    });
}
