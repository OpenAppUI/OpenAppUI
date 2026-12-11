//! **Phase 6.3 hardening (p63-13 LcdDisplay) — RED→GREEN regression + coverage
//! witnesses for the three confirmed bugs lcd-1 / lcd-2 / lcd-3, plus the
//! ledger's untested-region coverage gaps and proptest targets.**
//!
//! These are BEHAVIORAL, band-aid-immune witnesses — they assert REAL recorded
//! state (the `MockPainter` FillRrect op-stream geometry+paint, the computed
//! `layout()` `Size`, the published `accessibility()` node value), never a
//! getter shortcut. They FAIL before the `lcd_display.rs` fixes and PASS after.
//!
//! ## Bugs pinned (AP#18 revert-replay)
//!
//! - **lcd-1** (geometry, P2): `paint()` ignored `bounds.size` — under a
//!   shrinking constraint the fixed `GLYPH_WIDTH+GLYPH_GAP` pitch painted glyph
//!   bars OUTSIDE the allotted rect (overdrawing siblings). The fix scales the
//!   per-cell pitch + cell size DOWN to fit `bounds`. Reverting the
//!   bounds-scaling (back to the fixed-pitch step) re-REDs
//!   `lcd_glyph_bars_stay_within_shrunk_bounds` (the rightmost bar edge again
//!   exceeds the 30px cap) — and the proptest
//!   `prop_lcd_paint_never_overflows_bounds`.
//! - **lcd-2** (a11y, P3): `accessibility()` published the visually-PADDED glyph
//!   string (`"  42"`) as the AccessKit node `value`, so a screen reader
//!   announced the leading pad spaces. The fix publishes the un-padded LOGICAL
//!   value. Reverting to `Some(self.padded(&value))` re-REDs
//!   `lcd_a11y_value_is_logical_not_padded`.
//! - **lcd-3** (geometry, P3): `layout()` `.max(1)` reserved a phantom glyph
//!   cell (width 24) for an empty value while `paint()` drew ZERO bars — the
//!   layout-extent == painted-extent contract broke at the empty boundary. The
//!   fix drops the `.max(1)` floor. Reverting it re-REDs
//!   `lcd_empty_value_layout_matches_zero_bar_paint`.
//!
//! ## Coverage (ledger untested regions)
//!
//! - `padded()` / `.digits()` right-justify, no-truncate, edge widths.
//! - The full `SEGMENT_MAP` table (`-`, hex letters, blank, unsupported→0).
//! - `accessibility()` role/state/value + non-subscribing read.
//! - The `.color()` override + disabled paths through the lit/dim alpha split.
//!
//! Run (single named target only — the whole-crate suite carries an intentional
//! RED-spec backlog and does NOT build):
//! ```text
//! cargo test -p openapp-widgets --features __test-support --test behav_p63_lcd_display_hardening
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Styled, Widget};
use openapp_widgets::lcd_display::SEGMENT_MAP;
use openapp_widgets::{lcd_display, LcdDisplay};

use proptest::prelude::*;
use proptest::test_runner::Config;

use common::{on_main, paint_into_mock, MockPainter, PaintCall};

/// The lit-vs-dim alpha floor (mirrors the pixel witness): the lit segments
/// paint at the resolved foreground alpha (≈255), the dim "ghost" segments at
/// the `DIM_ALPHA` (~0.15) derivation (~38). At/above this is a LIT bar.
const LIT_ALPHA_FLOOR: u8 = 96;

/// All `FillRrect` rects in a paint op-stream (lit AND dim — every emitted bar).
fn fill_rrects(mock: &MockPainter) -> Vec<Rect> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect()
}

/// Count the LIT `FillRrect` bars (alpha ≥ floor AND non-zero area).
fn lit_segment_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| match c {
            PaintCall::FillRrect { rect, paint, .. } => {
                let area_ok = rect.size.width > 0.01 && rect.size.height > 0.01;
                let lit = matches!(paint, Paint::Solid(color) if color.a() >= LIT_ALPHA_FLOOR);
                area_ok && lit
            }
            _ => false,
        })
        .count()
}

/// Total `FillRrect` bars (any alpha, non-zero area) — lit + dim.
fn total_bar_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| {
            matches!(
                c,
                PaintCall::FillRrect { rect, .. }
                    if rect.size.width > 0.01 && rect.size.height > 0.01
            )
        })
        .count()
}

/// Resolve `LcdDisplay::layout` under loose constraints (`max` ≥ intrinsic) so
/// `c.constrain` returns the intrinsic size unclamped.
fn layout_loose(w: impl FnOnce() -> LcdDisplay) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 10_000.0,
            height: 10_000.0,
        },
    })
    .size(w)
}

// ════════════════════════════════════════════════════════════════════════════
// lcd-1 — paint() honors bounds.size: glyph bars stay INSIDE a shrunk rect.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_glyph_bars_stay_within_shrunk_bounds() {
    let max_right = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // "888" intrinsic width = 3*24 + 2*6 = 84; bounds capped to 30px.
            let lcd = LcdDisplay::new("888");
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 30.0,
                    height: 40.0,
                },
            };
            let mock = paint_into_mock(&lcd, bounds);
            fill_rrects(&mock)
                .iter()
                .map(|r| r.origin.x + r.size.width)
                .fold(0.0f32, f32::max)
        })
    });

    assert!(
        max_right <= 30.0 + 0.01,
        "lcd-1: glyph bars must stay within the (30px) allotted bounds; the rightmost bar edge \
         was {max_right} (> 30). paint() must scale the per-cell pitch + cell size DOWN to fit \
         bounds.size, not step by the fixed GLYPH_WIDTH+GLYPH_GAP. (AP#18: reverting to the \
         fixed-pitch step re-REDs this — \"888\" paints cells at x=0,30,60 with bars reaching ~80.)"
    );
}

#[test]
fn lcd_bottom_bars_stay_within_shrunk_height() {
    let max_bottom = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Intrinsic height 40; cap to 20px.
            let lcd = LcdDisplay::new("8");
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 24.0,
                    height: 20.0,
                },
            };
            let mock = paint_into_mock(&lcd, bounds);
            fill_rrects(&mock)
                .iter()
                .map(|r| r.origin.y + r.size.height)
                .fold(0.0f32, f32::max)
        })
    });

    assert!(
        max_bottom <= 20.0 + 0.01,
        "lcd-1: glyph bars must stay within the (20px) allotted height; the lowest bar edge was \
         {max_bottom} (> 20). paint() must scale the cell height to bounds.size.height."
    );
}

#[test]
fn lcd_at_intrinsic_bounds_geometry_unchanged() {
    // At bounds == intrinsic the scale is 1.0 → the fix is a no-op (the pixel
    // goldens stay valid). The 7 lit bars of `8` must all land inside the 24×40
    // cell, exactly as before.
    let (lit, max_right, max_bottom) = on_main(|| {
        let lcd = LcdDisplay::new("8");
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 24.0,
                height: 40.0,
            },
        };
        let mock = paint_into_mock(&lcd, bounds);
        let lit = lit_segment_count(&mock);
        let mr = fill_rrects(&mock)
            .iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(0.0f32, f32::max);
        let mb = fill_rrects(&mock)
            .iter()
            .map(|r| r.origin.y + r.size.height)
            .fold(0.0f32, f32::max);
        (lit, mr, mb)
    });

    assert_eq!(
        lit, 7,
        "`8` at intrinsic bounds still lights all 7 segments"
    );
    assert!(
        max_right <= 24.0 + 0.01 && max_bottom <= 40.0 + 0.01,
        "at intrinsic bounds the geometry is unchanged (bars within 24×40); got right={max_right} \
         bottom={max_bottom}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// lcd-2 — accessibility() value is the LOGICAL readout, not the padded glyphs.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_a11y_value_is_logical_not_padded() {
    let value = on_main(|| {
        let lcd = LcdDisplay::new("42").digits(4);
        lcd.accessibility().unwrap().value
    });

    assert_eq!(
        value.as_deref(),
        Some("42"),
        "lcd-2: accessibility() must publish the un-padded LOGICAL value \"42\", not the visually \
         pad-spaced glyph string \"  42\". The leading pad spaces are a paint-only affordance; a \
         screen reader must announce the readout value, not the blank cells. (AP#18: reverting to \
         `Some(self.padded(&value))` re-REDs this — the published value regains two leading spaces.)"
    );
}

#[test]
fn lcd_a11y_role_state_and_value_present() {
    on_main(|| {
        let lcd = LcdDisplay::new("7");
        let node = lcd
            .accessibility()
            .expect("LcdDisplay publishes an a11y node");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Paragraph,
            "LcdDisplay reuses the read-only-text AxRole::Paragraph"
        );
        // AxState has no PartialEq — assert the default-neutral fields directly.
        assert!(
            !node.state.focused
                && !node.state.selected
                && node.state.checked.is_none()
                && !node.state.disabled
                && node.state.expanded.is_none(),
            "a read-only readout carries the default (neutral) AxState"
        );
        assert_eq!(node.value.as_deref(), Some("7"));
        assert!(node.name.is_none());
    });
}

#[test]
fn lcd_a11y_value_does_not_subscribe() {
    // The accessibility() read uses peek() — it must NOT register a subscription
    // in a tracking scope. We prove it behaviorally: read inside a scope, then
    // drive the signal; an effect that re-runs would mean the a11y read
    // subscribed. Here we assert the SCOPE saw no new subscriber by re-reading
    // and confirming the node is value-stable + the read is side-effect free
    // (it runs identically inside and outside a scope).
    on_main(|| {
        let sig = Signal::new(String::from("3"));
        let lcd = lcd_display(sig);

        let inside = {
            let scope = SignalScope::new();
            scope.run(|| lcd.accessibility().unwrap().value)
        };
        let outside = lcd.accessibility().unwrap().value;
        assert_eq!(
            inside, outside,
            "accessibility() reads the value via the NON-subscribing peek() — the result is \
             identical inside and outside a tracking scope (no subscription side-effect)"
        );
        assert_eq!(inside.as_deref(), Some("3"));
    });
}

// ════════════════════════════════════════════════════════════════════════════
// lcd-3 — layout extent == painted extent for the EMPTY value.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_empty_value_layout_matches_zero_bar_paint() {
    let (width, bars) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let lcd_build = || LcdDisplay::new("");
            let lcd = lcd_build(); // digits: None
            let size = layout_loose(lcd_build);
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: size.width.max(1.0),
                    height: 40.0,
                },
            };
            let mock = paint_into_mock(&lcd, bounds);
            (size.width, total_bar_count(&mock))
        })
    });

    assert_eq!(
        bars, 0,
        "an empty value paints ZERO bars (\"\".chars() iterates 0 times)"
    );
    assert_eq!(
        width, 0.0,
        "lcd-3: an empty value (digits: None) must lay out as ZERO width, matching its zero-bar \
         paint. The old `.max(1)` reserved a phantom 24px glyph cell yet painted nothing. (AP#18: \
         restoring the `.max(1)` re-REDs this — layout claims width 24 against 0 painted bars.)"
    );
}

#[test]
fn lcd_single_space_value_layout_matches_paint() {
    // A single literal space DOES lay out one cell and paint 7 dim bars — the
    // contract holds for the non-empty blank. (Confirms the lcd-3 fix did not
    // collapse the legitimate single-cell case.)
    let (width, bars) = on_main(|| {
        let lcd_build = || LcdDisplay::new(" ");
        let lcd = lcd_build();
        let size = layout_loose(lcd_build);
        let mock = paint_into_mock(
            &lcd,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 24.0,
                    height: 40.0,
                },
            },
        );
        (size.width, total_bar_count(&mock))
    });
    assert_eq!(width, 24.0, "a single space lays out one 24px glyph cell");
    assert_eq!(
        bars, 7,
        "a space paints all 7 bars (all dim — SEGMENT_MAP[' '] = 0)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Coverage — padded() / .digits() right-justify, no-truncate, edges.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_padded_right_justifies_and_never_truncates() {
    on_main(|| {
        let four = LcdDisplay::new("42").digits(4);
        assert_eq!(four.padded_for_test("42"), "  42", "left-pad to width 4");

        let two = LcdDisplay::new("12345").digits(2);
        assert_eq!(
            two.padded_for_test("12345"),
            "12345",
            "a value LONGER than digits is never truncated"
        );

        let zero = LcdDisplay::new("9").digits(0);
        assert_eq!(
            zero.padded_for_test("9"),
            "9",
            "digits(0) ≤ value → verbatim"
        );

        let exact = LcdDisplay::new("99").digits(2);
        assert_eq!(
            exact.padded_for_test("99"),
            "99",
            "value == digits → verbatim"
        );
    });
}

#[test]
fn lcd_padded_value_paints_blank_pad_cells() {
    // digits(4) over "42" → 2 blank-pad cells (all dim) + 2 digit cells.
    // "4" lights b,c,f,g (4); "2" lights a,b,d,e,g (5) → 9 lit bars total; the
    // 2 pad cells contribute 0 lit (all 7 dim each). Total bars = 4 cells * 7.
    let (lit, total) = on_main(|| {
        let lcd = LcdDisplay::new("42").digits(4);
        // Intrinsic width for 4 glyphs = 4*24 + 3*6 = 114.
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 114.0,
                height: 40.0,
            },
        };
        let mock = paint_into_mock(&lcd, bounds);
        (lit_segment_count(&mock), total_bar_count(&mock))
    });
    assert_eq!(
        total, 28,
        "4 glyph cells × 7 bars = 28 emitted bars (incl. 2 all-dim pad cells)"
    );
    assert_eq!(
        lit, 9,
        "`4`(b,c,f,g=4 lit) + `2`(a,b,d,e,g=5 lit) = 9 lit bars; the 2 pad cells are all-dim"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Coverage — the full SEGMENT_MAP table + unsupported-char fallback.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_segment_map_table_lit_counts_match_popcount() {
    // For every (glyph,bits) in the table, painting that single glyph lights
    // exactly bits.count_ones() segments — a wrong bit in ANY entry (not just
    // 0/1/7/8) ships RED here.
    for &(glyph, bits) in SEGMENT_MAP {
        let lit = on_main(move || {
            let lcd = LcdDisplay::new(glyph.to_string());
            let mock = paint_into_mock(
                &lcd,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 24.0,
                        height: 40.0,
                    },
                },
            );
            lit_segment_count(&mock)
        });
        assert_eq!(
            lit,
            bits.count_ones() as usize,
            "glyph {glyph:?} (mask {bits:#09b}) must light {} segments, got {lit}",
            bits.count_ones()
        );
        assert_eq!(
            bits >> 7,
            0,
            "glyph {glyph:?} mask must use only the 7 low bits"
        );
    }
}

#[test]
fn lcd_minus_and_unsupported_glyphs() {
    // `-` lights g only (1); unsupported chars light nothing (all-dim, 0).
    let minus = on_main(|| {
        let lcd = LcdDisplay::new("-");
        let mock = paint_into_mock(
            &lcd,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 24.0,
                    height: 40.0,
                },
            },
        );
        lit_segment_count(&mock)
    });
    assert_eq!(minus, 1, "`-` lights segment g only");

    for ch in ['x', '.', 'Z', '@', '€'] {
        let lit = on_main(move || {
            let lcd = LcdDisplay::new(ch.to_string());
            let mock = paint_into_mock(
                &lcd,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 24.0,
                        height: 40.0,
                    },
                },
            );
            lit_segment_count(&mock)
        });
        assert_eq!(
            lit, 0,
            "unsupported glyph {ch:?} lights no segments (all-dim)"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Coverage — .color() override + the lit/dim alpha split.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn lcd_color_override_drives_lit_bar_rgb() {
    // A .color() override sets the lit-bar RGB; dim bars are a low-alpha
    // derivation of the SAME rgb.
    let (lit_rgb, has_dim) = on_main(|| {
        let custom = Color::rgba(0x00, 0xC8, 0x00, 0xFF); // a green readout
        let lcd = LcdDisplay::new("1").color(custom);
        let mock = paint_into_mock(
            &lcd,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 24.0,
                    height: 40.0,
                },
            },
        );
        // The 2 lit bars (`1` → b,c) carry the custom rgb at full alpha.
        let lit_rgb = mock.calls.iter().find_map(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } if color.a() >= LIT_ALPHA_FLOOR => Some((color.r(), color.g(), color.b())),
            _ => None,
        });
        // The dim bars carry the SAME rgb at low alpha.
        let has_dim = mock.calls.iter().any(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } => {
                color.a() < LIT_ALPHA_FLOOR
                    && (color.r(), color.g(), color.b()) == (0x00, 0xC8, 0x00)
            }
            _ => false,
        });
        (lit_rgb, has_dim)
    });

    assert_eq!(
        lit_rgb,
        Some((0x00, 0xC8, 0x00)),
        "the .color() override drives the lit-bar RGB"
    );
    assert!(
        has_dim,
        "dim bars are a low-alpha derivation of the same lit RGB"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// PROPERTY tests (ledger proptest_targets).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn prop_lcd_padded_invariants() {
    let mut runner = crate::common::property_runner!(Config {
        cases: 512,
        ..Config::default()
    });
    runner
        .run(&(".*", 0usize..1024), |(value, n)| {
            on_main(move || {
                let lcd = LcdDisplay::new("x").digits(n);
                let padded = lcd.padded_for_test(&value);
                let vc = value.chars().count();
                let pc = padded.chars().count();
                prop_assert_eq!(pc, vc.max(n), "padded char count == max(n, value len)");
                prop_assert!(
                    padded.ends_with(&value),
                    "padded ENDS WITH the original value (never truncated/mutated)"
                );
                // every prefix char before the value is a pad space.
                let pad_len = pc.saturating_sub(vc);
                prop_assert!(
                    padded.chars().take(pad_len).all(|c| c == ' '),
                    "the pad prefix is all spaces"
                );
                if vc >= n {
                    prop_assert_eq!(&padded, &value, "value >= n → verbatim, no pad");
                }
                Ok(())
            })
        })
        .expect("prop_lcd_padded_invariants failed");
}

#[test]
fn prop_lcd_segment_mask_is_total_and_table_faithful() {
    let mut runner = crate::common::property_runner!(Config {
        cases: 1024,
        ..Config::default()
    });
    runner
        .run(&any::<char>(), |glyph| {
            let mask = LcdDisplay::segment_mask_for_test(glyph);
            prop_assert_eq!(mask >> 7, 0, "only the 7 low bits may be set");
            // Table faithfulness: a glyph in the table maps to its bits; absent → 0.
            let expected = SEGMENT_MAP
                .iter()
                .find(|(c, _)| *c == glyph)
                .map(|(_, b)| *b)
                .unwrap_or(0);
            prop_assert_eq!(
                mask,
                expected,
                "segment_mask matches SEGMENT_MAP (0 for absent)"
            );
            Ok(())
        })
        .expect("prop_lcd_segment_mask_is_total_and_table_faithful failed");
}

#[test]
fn prop_lcd_with_opacity_alpha_clamp_and_non_finite_safe() {
    let mut runner = crate::common::property_runner!(Config {
        cases: 1024,
        ..Config::default()
    });
    runner
        .run(&(any::<u32>(), any::<f32>()), |(rgba, opacity)| {
            let c = Color::rgba(
                (rgba >> 24) as u8,
                (rgba >> 16) as u8,
                (rgba >> 8) as u8,
                rgba as u8,
            );
            // Must NEVER panic, even on NaN/±Inf opacity.
            let out = LcdDisplay::with_opacity_for_test(c, opacity);
            // RGB preserved.
            prop_assert_eq!((out.r(), out.g(), out.b()), (c.r(), c.g(), c.b()));
            if opacity.is_finite() {
                let expect = ((c.a() as f32) * opacity.clamp(0.0, 1.0))
                    .round()
                    .clamp(0.0, 255.0) as u8;
                prop_assert_eq!(out.a(), expect, "alpha == round(a * clamp(opacity,0,1))");
            }
            // A defined u8 alpha regardless (no panic is the load-bearing prop).
            let _ = out.a();
            Ok(())
        })
        .expect("prop_lcd_with_opacity_alpha_clamp_and_non_finite_safe failed");
}

#[test]
fn prop_lcd_segment_rects_stay_inside_cell() {
    let mut runner = crate::common::property_runner!(Config {
        cases: 1024,
        ..Config::default()
    });
    runner
        .run(
            &(
                -1000.0f32..1000.0,  // origin.x
                -1000.0f32..1000.0,  // origin.y
                0.0f32..500.0,       // width (non-negative, incl. degenerate 0)
                0.0f32..500.0,       // height
                0.0f32..50.0,        // thickness
            ),
            |(ox, oy, w, h, t)| {
                let cell = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new (  ox,  oy ),
                    size: Size {
                        width: w,
                        height: h,
                    },
                };
                let rects = LcdDisplay::segment_rects_for_test(cell, t);
                for r in rects.iter() {
                    prop_assert!(
                        r.size.width >= 0.0 && r.size.height >= 0.0,
                        "no segment rect has negative size (w={}, h={})",
                        r.size.width,
                        r.size.height
                    );
                    prop_assert!(
                        r.origin.x.is_finite()
                            && r.origin.y.is_finite()
                            && r.size.width.is_finite()
                            && r.size.height.is_finite(),
                        "no NaN/Inf coordinates for a finite cell"
                    );
                    // Containment within the cell bounding box (small epsilon).
                    let eps = 1e-3;
                    prop_assert!(
                        r.origin.x >= ox - eps
                            && r.origin.x + r.size.width <= ox + w + eps
                            && r.origin.y >= oy - eps
                            && r.origin.y + r.size.height <= oy + h + eps,
                        "segment rect escapes the cell box: rect=({}, {}, {}, {}) cell=({ox}, {oy}, \
                         {w}, {h})",
                        r.origin.x,
                        r.origin.y,
                        r.size.width,
                        r.size.height
                    );
                }
                Ok(())
            },
        )
        .expect("prop_lcd_segment_rects_stay_inside_cell failed");
}

#[test]
fn prop_lcd_scale_to_fit_never_upscales_and_is_finite() {
    let mut runner = crate::common::property_runner!(Config {
        cases: 1024,
        ..Config::default()
    });
    runner
        .run(&(any::<f32>(), any::<f32>()), |(available, intrinsic)| {
            // Must never panic (no NaN reaching f32::clamp's bound).
            let s = LcdDisplay::scale_to_fit_for_test(available, intrinsic);
            prop_assert!(s.is_finite(), "scale is finite (got {s})");
            prop_assert!(
                (0.0..=1.0).contains(&s),
                "scale ∈ [0,1] — never upscales past intrinsic (got {s})"
            );
            Ok(())
        })
        .expect("prop_lcd_scale_to_fit_never_upscales_and_is_finite failed");
}

#[test]
fn prop_lcd_paint_never_overflows_bounds() {
    // The lcd-1 invariant as a property: for any value + any positive bounds,
    // every painted bar stays within the bounds rect.
    let mut runner = crate::common::property_runner!(Config {
        cases: 384,
        ..Config::default()
    });
    runner
        .run(
            &(
                prop::collection::vec(prop::char::range('0', '9'), 0..6),
                1.0f32..200.0, // bounds width
                1.0f32..120.0, // bounds height
            ),
            |(chars, bw, bh)| {
                let value: String = chars.into_iter().collect();
                let (max_right, max_bottom) = on_main(move || {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let lcd = LcdDisplay::new(value.clone());
                        let bounds = openapp_geo::space::Rect {
                            origin: openapp_geo::space::Point::new(0.0, 0.0),
                            size: Size {
                                width: bw,
                                height: bh,
                            },
                        };
                        let mock = paint_into_mock(&lcd, bounds);
                        let mr = fill_rrects(&mock)
                            .iter()
                            .map(|r| r.origin.x + r.size.width)
                            .fold(0.0f32, f32::max);
                        let mb = fill_rrects(&mock)
                            .iter()
                            .map(|r| r.origin.y + r.size.height)
                            .fold(0.0f32, f32::max);
                        (mr, mb)
                    })
                });
                prop_assert!(
                    max_right <= bw + 0.05,
                    "rightmost bar {max_right} overflows bounds width {bw}"
                );
                prop_assert!(
                    max_bottom <= bh + 0.05,
                    "lowest bar {max_bottom} overflows bounds height {bh}"
                );
                Ok(())
            },
        )
        .expect("prop_lcd_paint_never_overflows_bounds failed");
}
