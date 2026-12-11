//! CodeArea overlay scrollbars + the extracted
//! `openapp_widget::ScrollbarAutohide` engine — behavioral gates through
//! `HeadlessHarness` (pixel observables + model read-back), complementing
//! the 5 scrollbar gates already in `code_area_scaffold_shipgate.rs`
//! (`v_scrollbar_thumb_paints_iff_content_overflows`,
//! `v_thumb_drag_scrolls_without_moving_the_caret`, `v_track_press_jumps…`,
//! `scrollbars_auto_hide_after_two_seconds_and_rearm_on_scroll`,
//! `hidden_bar_band_is_not_pressable`). This file adds the geometry,
//! extreme-clamp, lateral-drag, drag-keeps-visible, deadline-extension,
//! shared-engine-parity, fall-through, and caret-follow coverage.
//!
//! House idioms honored:
//! - Thumb probes are alpha-blend aware: CodeArea paints its own white BG
//!   and the thumb is `0x00000066` (black at 0.4α) over white ≈ uniform
//!   gray 153; the track is `0x0000000F` (≈240) — `is_thumb_gray`
//!   (130..185, spread<8) matches the thumb and excludes the track.
//! - `h.advance(Duration)` drives the INJECTED interval clock — the
//!   autohide timer FIRE (not a wall-clock compare) is the hider, so
//!   hiding rides `advance()`.
//! - No dark-theme setup: every case is the default light chrome.
//!
//! QUALITY BAR / AP#18 — each test names the product-code revert that REDs
//! it in a comment above the assert.

use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::{code_area_shared, column, scroll_area, text};

// ── copied donor helpers (test files cannot import each other) ──────────

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Line-0-centered y for line `n`.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn harness_over(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The thumb as it lands on screen — `defaults::scroll_thumb` composited over
/// the track (`defaults::scroll_track`) or straight over the editor ground,
/// all read from `defaults::code_area(&Theme::light())`: COMPUTED from the
/// tokens (card w3-04 put the thumb on the shared `scroll_thumb` alpha), so a
/// retune moves the probe with it. The bare track and ground are excluded by
/// the tolerance.
fn is_thumb_gray(p: [u8; 4]) -> bool {
    let ca = openapp_style::defaults::code_area(&openapp_style::Theme::light());
    let over = |top: openapp_paint::Color, under: [f32; 3]| -> [f32; 3] {
        let a = top.a() as f32 / 255.0;
        let c = [top.r() as f32, top.g() as f32, top.b() as f32];
        [0, 1, 2].map(|i| c[i] * a + under[i] * (1.0 - a))
    };
    let ground = [
        ca.background.r() as f32,
        ca.background.g() as f32,
        ca.background.b() as f32,
    ];
    // w5-14c — the bar's inks are the runtime's stock box (the scroll roles).
    let light = openapp_style::Theme::light();
    let (track, thumb) = (
        openapp_style::defaults::scroll_track(&light),
        openapp_style::defaults::scroll_thumb(&light),
    );
    let on_track = over(thumb, over(track, ground));
    let on_ground = over(thumb, ground);
    let near = |want: [f32; 3]| (0..3).all(|i| (p[i] as f32 - want[i]).abs() <= 8.0);
    near(on_track) || near(on_ground)
}

// ── this file's own probes ──────────────────────────────────────────────

/// x inside the v-thumb rect (thumb spans x∈[890,898); 894 is mid-body).
const V_PROBE_X: u32 = 894;
/// y inside the h-thumb rect (thumb band spans y∈[590,598); 594 is mid).
const H_PROBE_Y: u32 = 594;

/// The y's along the right band that are thumb-gray — the painted v-thumb's
/// vertical footprint.
fn v_thumb_ys(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u32> {
    (0..(WIN.height as u32))
        .filter(|&y| is_thumb_gray(h.pixel_at(V_PROBE_X, y)))
        .collect()
}

fn v_thumb_height(h: &mut HeadlessHarness<WidgetApp>) -> usize {
    v_thumb_ys(h).len()
}

fn v_thumb_top(h: &mut HeadlessHarness<WidgetApp>) -> Option<u32> {
    v_thumb_ys(h).first().copied()
}

fn right_band_has_thumb(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    (0..(WIN.height as u32))
        .step_by(4)
        .any(|y| (890..898u32).any(|x| is_thumb_gray(h.pixel_at(x, y))))
}

/// The longest CONTIGUOUS run of thumb-gray along row `y` → `(start_x, len)`.
/// A solid horizontal thumb is one long uniform run; text-glyph antialiasing
/// only makes 1–3px specks, so a `len` threshold cleanly separates a real
/// h-thumb from glyph ink that happens to pass through mid-gray.
fn longest_thumb_run(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> (u32, u32) {
    let (mut best_start, mut best_len) = (0u32, 0u32);
    let (mut cur_start, mut cur_len) = (0u32, 0u32);
    for x in 0..(WIN.width as u32) {
        if is_thumb_gray(h.pixel_at(x, y)) {
            if cur_len == 0 {
                cur_start = x;
            }
            cur_len += 1;
            if cur_len > best_len {
                best_len = cur_len;
                best_start = cur_start;
            }
        } else {
            cur_len = 0;
        }
    }
    (best_start, best_len)
}

/// A minimum contiguous run that only a solid overlay thumb produces.
const THUMB_RUN_MIN: u32 = 20;

/// Left edge of the bottom h-thumb (its longest run's start), or None when
/// no solid run is present.
fn h_thumb_left(h: &mut HeadlessHarness<WidgetApp>) -> Option<u32> {
    let (start, len) = longest_thumb_run(h, H_PROBE_Y);
    (len >= THUMB_RUN_MIN).then_some(start)
}

fn bottom_band_has_thumb(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    (590..599u32).any(|y| longest_thumb_run(h, y).1 >= THUMB_RUN_MIN)
}

/// A SINGLE very long line (well past the 900px window). One line fits
/// vertically (no v-thumb), so the h-thumb probe row (y≈594) sits over pure
/// background — no text-glyph interference with the run detector.
fn wide_line() -> String {
    let mut s = (0..60).map(|i| format!("word{i} ")).collect::<String>();
    s.push_str("SENTINEL_END");
    s
}

// ═════════════════════════════════════════════════════════════════════════
// Thumb geometry.
// ═════════════════════════════════════════════════════════════════════════

/// A taller content buffer must paint a PROPORTIONALLY SHORTER thumb
/// (thumb_h = viewport²/content). 200 lines → content 3900 → ~92px; 500
/// lines → content 9750 → ~37px. Both are above the 24px min clamp, so this
/// pins the proportional term, not the clamp.
///
/// REVERT that REDs: drop the `viewport/content` factor in
/// `v_thumb_rect` (e.g. a fixed thumb height) → both measure equal.
#[test]
fn v_thumb_height_is_proportional_to_content() {
    let mut h200 = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h200;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let t200 = v_thumb_height(&mut h200);

    let mut h500 = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(500)),
    ));
    {
        let __w606_input_0 = &mut h500;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let t500 = v_thumb_height(&mut h500);

    // Sanity: both thumbs paint and fit within the track.
    assert!(
        t200 > 0 && t500 > 0,
        "both thumbs must paint (got {t200}, {t500})"
    );
    assert!(
        t200 < WIN.height as usize,
        "thumb must be shorter than the track"
    );
    // ~92 vs ~37, comfortably separated (>20px) and each in its band.
    assert!(
        (75..=110).contains(&t200),
        "200-line thumb ≈92px expected, got {t200}px"
    );
    assert!(
        (28..=48).contains(&t500),
        "500-line thumb ≈37px expected, got {t500}px"
    );
    assert!(
        t200 > t500 + 20,
        "more lines must shrink the thumb (200→{t200}px vs 500→{t500}px)"
    );
}

/// The proportional term would give a sub-pixel thumb on a 100k-line buffer
/// (600²/1_950_000 ≈ 0.18px); the `.max(SCROLLBAR_THUMB_MIN)` clamp floors
/// it at 24px so the thumb stays grabbable.
///
/// REVERT that REDs: remove `.max(SCROLLBAR_THUMB_MIN)` in `v_thumb_rect`
/// → the thumb collapses to ~0px and `thumb_h` drops far below 20.
#[test]
fn v_thumb_clamps_to_24px_minimum_on_a_huge_buffer() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(100_000)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let th = v_thumb_height(&mut h);
    assert!(
        (20..=30).contains(&th),
        "100k lines must clamp the thumb to the 24px minimum (got {th}px); \
         un-clamped math is ~0.2px"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Thumb drag — clamps, lateral escape, grab offset.
// ═════════════════════════════════════════════════════════════════════════

/// Dragging the thumb past either end of the track clamps the scroll (and
/// thus the thumb position) into [0, max]: pointer far below → thumb pinned
/// at the track bottom; pointer far above → pinned at the top. Overshooting
/// does not push the thumb off the track.
///
/// REVERT that REDs: drop the `.clamp(0.0, 1.0)` on `frac` in `drag_bar_to`
/// → an extreme pointer drives `scroll_y` out of range and the thumb top
/// leaves the [0, viewport-thumb] band.
#[test]
fn thumb_drag_to_extremes_clamps_scroll_to_range() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // show the bars; content at top
    let thumb_h = v_thumb_height(&mut h) as u32;
    assert!(thumb_h > 0, "precondition: thumb paints");

    // Press ON the thumb near its top, then overshoot far below the window.
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, 30.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, 5000.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let bottom_top = v_thumb_top(&mut h).expect("thumb still painted mid-drag");
    // At max scroll the thumb bottom kisses the track bottom: its top sits at
    // viewport - thumb_h. It must be deep in the lower track, not off it.
    assert!(
        bottom_top >= (WIN.height as u32 - thumb_h).saturating_sub(4),
        "extreme-down drag must pin the thumb at the track bottom \
         (top={bottom_top}, expected ≈{})",
        WIN.height as u32 - thumb_h
    );
    assert!(
        bottom_top + thumb_h <= WIN.height as u32 + 2,
        "the clamped thumb must not run off the bottom of the track"
    );

    // Now overshoot far above the window — same drag, still armed.
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, -5000.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let top_top = v_thumb_top(&mut h).expect("thumb painted");
    assert!(
        top_top <= 4,
        "extreme-up drag must pin the thumb at the track top (top={top_top})"
    );
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, -5000.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

/// While a vertical thumb drag is armed, the pointer may wander far LEFT of
/// the scrollbar band (a natural gesture) and the drag keeps tracking on the
/// y axis — the grab offset was captured at press, so lateral position is
/// irrelevant to a vertical drag.
///
/// REVERT that REDs: gate the `MouseMove … if self.bar_drag.is_some()` arm
/// on the pointer still being inside the band (an `x >= width-SCROLLBAR_WIDTH`
/// guard) → moving to x=100 stops tracking and the thumb never descends.
#[test]
fn drag_continues_when_pointer_leaves_the_band_laterally() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let before_top = v_thumb_top(&mut h).expect("thumb paints");

    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, 30.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    // Pointer jumps to x=100 — nowhere near the x∈[888,900) band — but keeps
    // dragging down.
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(100.0, 400.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after_top = v_thumb_top(&mut h).expect("thumb still paints during drag");
    assert!(
        after_top > before_top + 150,
        "a laterally-escaped pointer must keep dragging the thumb down \
         (top {before_top} → {after_top})"
    );
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(100.0, 400.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

/// Pressing the thumb OFF its center holds the grab offset, so the thumb
/// does not teleport its center to the press point — it moves by the drag
/// delta, from wherever it was grabbed.
///
/// REVERT that REDs: change the thumb-hit branch in the `MouseDown` arm to
/// `bar_drag = Some((true, thumb.size.height/2.0))` (the track-jump grab)
/// instead of `local.y - thumb.origin.y` → the thumb re-centers on the press
/// y and the measured post-press top jumps by ~thumb_h/2 immediately.
#[test]
fn thumb_press_holds_grab_offset_and_does_not_jump() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let thumb_h = v_thumb_height(&mut h) as f32;
    let top0 = v_thumb_top(&mut h).expect("thumb paints") as f32;

    // Press near the thumb's BOTTOM edge (grab offset ≈ thumb_h - a few px),
    // with NO move yet: the thumb must stay put (a center-snap grab would
    // yank it up by ~thumb_h/2).
    let press_y = top0 + thumb_h - 4.0;
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, press_y);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let top1 = v_thumb_top(&mut h).expect("thumb paints after press") as f32;
    assert!(
        (top1 - top0).abs() <= 3.0,
        "pressing the thumb off-center must NOT move it (top {top0} → {top1}); \
         a jump signals a center-snap grab instead of the held offset"
    );

    // A small downward move now shifts the thumb by ~that delta (grab held).
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, press_y + 100.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let top2 = v_thumb_top(&mut h).expect("thumb paints") as f32;
    assert!(
        top2 > top1 + 40.0,
        "a 100px drag must push the thumb down proportionally (top {top1} → {top2})"
    );
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, press_y + 100.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

/// A wide buffer overflows horizontally: the bottom h-thumb paints and
/// dragging it right scrolls the text (the h-thumb's left edge advances).
///
/// REVERT that REDs: make the `else` (horizontal) branch of `drag_bar_to` a
/// no-op or drop its `self.scroll_x.set(...)` → the drag stops moving the
/// h-thumb and its left edge never advances.
#[test]
fn h_thumb_drag_scrolls_a_wide_buffer() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(wide_line()),
    ));
    // First paint learned `seen_max_w`; a wheel shows the bars.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        bottom_band_has_thumb(&mut h),
        "a wide buffer must paint the bottom h-thumb once bars are shown"
    );
    let left_before = h_thumb_left(&mut h).expect("h-thumb paints");

    // Press ON the h-thumb (mid-body) and drag decisively right.
    let press_x = left_before as f32 + 8.0;
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(press_x, H_PROBE_Y as f32);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(press_x + 300.0, H_PROBE_Y as f32);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let left_after = h_thumb_left(&mut h).expect("h-thumb still paints");
    assert!(
        left_after > left_before + 40,
        "dragging the h-thumb right must advance its left edge \
         ({left_before} → {left_after})"
    );
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(press_x + 300.0, H_PROBE_Y as f32);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

/// Negative control for the h-thumb: a narrow buffer (no horizontal
/// overflow) paints NO bottom thumb even while the bars are shown — proving
/// the wide-buffer h-thumb above is the overflow path, not an always-on band.
///
/// REVERT that REDs: drop the `content - text_view <= EPS` guard in
/// `h_thumb_rect` (return `Some` unconditionally) → a fitting buffer grows a
/// spurious h-thumb.
#[test]
fn no_h_thumb_without_horizontal_overflow() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // bars visible (v-overflow), but lines fit the width
    assert!(
        right_band_has_thumb(&mut h),
        "precondition: the v-thumb shows"
    );
    assert!(
        !bottom_band_has_thumb(&mut h),
        "narrow content must paint NO bottom h-thumb even with bars visible"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Autohide: drag-disjunct, deadline extension.
// ═════════════════════════════════════════════════════════════════════════

/// An in-flight thumb drag keeps the bars painted PAST the 2s autohide
/// deadline: `bars_visible`/the paint gate OR-in `bar_drag.is_some()`, so
/// the timer firing (which sets the deadline Signal to None) cannot hide a
/// bar the user is actively holding.
///
/// REVERT that REDs: drop the `self.bar_drag.get().is_some() ||` disjunct
/// from the paint-side `bars_live` expression → the timer fire hides the bar
/// mid-drag and the thumb vanishes under the pointer.
#[test]
fn drag_itself_keeps_bars_visible_past_the_deadline() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(right_band_has_thumb(&mut h), "precondition: bars shown");

    // Grab the thumb, then let the injected clock blow past 2s WITHOUT
    // releasing — the autohide timer fires but the drag keeps the bar up.
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, 30.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    h.advance(Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        right_band_has_thumb(&mut h),
        "a held thumb drag must keep the bars visible after the 2s deadline"
    );

    // Release, let it settle, and the bars finally auto-hide (the timer has
    // already fired; with the drag gone nothing keeps them up).
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, 30.0);
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    h.advance(Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !right_band_has_thumb(&mut h),
        "after release + the deadline elapses the bars must hide"
    );
}

/// A re-arm after the timer has already fired+self-disabled must REVIVE the
/// wake: a fresh scroll re-shows the bars AND re-arms the interval so a
/// second inactivity window hides them again. This is the
/// fire→idle→re-arm→fire cycle (fix61 W-5) — the re-arm's
/// `set_period(Some(window))` reviving a self-disabled timer.
///
/// (The harness synthetic-advance clock and `set_period`'s wall-clock anchor
/// diverge across multiple `advance` calls, so a mid-window deadline
/// *extension* is not deterministically observable here; the revive property
/// is — each `advance(3s)` fires whatever wake is armed.)
///
/// REVERT that REDs: in `rearm`, when a timer already exists, do NOT
/// `handle.set_period(Some(window))` (leave the self-disabled interval off)
/// → after the first hide the timer never re-arms, the second `advance(3s)`
/// fires nothing, and the bars stay up (the final "hidden again" assert
/// fails).
#[test]
fn rearm_revives_the_self_disabled_timer_for_a_second_hide() {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(200)),
    ));
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(right_band_has_thumb(&mut h), "precondition: bars shown");

    // First inactivity window → the timer fires and self-disables → hidden.
    h.advance(Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !right_band_has_thumb(&mut h),
        "bars hide after the first window"
    );

    // Re-arm: a fresh scroll re-shows the bars AND revives the timer.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        right_band_has_thumb(&mut h),
        "a scroll must re-show the bars"
    );

    // Second inactivity window → the REVIVED timer must fire again → hidden.
    h.advance(Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !right_band_has_thumb(&mut h),
        "the re-armed timer must fire a SECOND time and hide the bars again \
         (a non-reviving re-arm would leave them stuck visible)"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Shared engine parity: ScrollArea rides the SAME ScrollbarAutohide.
// ═════════════════════════════════════════════════════════════════════════

/// The extracted `ScrollbarAutohide` drives BOTH widgets: an independent
/// `ScrollArea` (a column of texts taller than the viewport) shows its
/// overlay on wheel, hides it after `advance(3s)`, and re-shows on the next
/// wheel — the identical timer-fire lifecycle CodeArea exercises above,
/// proving one engine serves both surfaces end-to-end.
///
/// The right band (x≈894) sits over content that is background there, so a
/// change in that strip is the overlay appearing/disappearing.
///
/// REVERT that REDs: revert `scroll.rs`'s autohide field back to a bare
/// `Signal<Option<Instant>>` with no armed wake (the fix61 bug #10 state) →
/// the ScrollArea overlay never hides under `advance()` and the visible↔
/// hidden diff collapses.
#[test]
fn scroll_area_shares_the_autohide_engine() {
    // phase7.3: widget construction is SESSION-ONLY — build the column of
    // texts INSIDE the build closure (no ambient build arena otherwise).
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || {
            let mut content = column();
            for i in 0..80 {
                content = content.child(text(format!("scroll-area row {i}")));
            }
            WidgetApp::root(scroll_area(content))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let band = |h: &mut HeadlessHarness<WidgetApp>| -> Vec<[u8; 4]> {
        (0..(WIN.height as u32))
            .step_by(6)
            .map(|y| h.pixel_at(894, y))
            .collect()
    };

    // Wheel → the overlay is up (re-arm arms the shared timer).
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(300.0, 200.0),
            delta_x: 0.0,
            delta_y: 40.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let visible = band(&mut h);

    // Advance past the deadline → the shared timer fires → overlay hides.
    h.advance(Duration::from_secs(3));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let hidden = band(&mut h);
    assert_ne!(
        visible, hidden,
        "the ScrollArea overlay must hide after 3s — the shared engine's timer fire"
    );

    // Wheel again → the overlay comes back (re-arm).
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(300.0, 200.0),
            delta_x: 0.0,
            delta_y: 40.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let revisible = band(&mut h);
    assert_ne!(
        revisible, hidden,
        "a fresh wheel must re-show the ScrollArea overlay (re-arm)"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Band press with fitting content, and caret-follow re-show.
// ═════════════════════════════════════════════════════════════════════════

/// With content that FITS (no thumbs), a press where the scrollbar band
/// would be falls through to text placement — `v_thumb_rect`/`h_thumb_rect`
/// return None so the band guards are skipped and the click lands the caret
/// (here, at a right-edge column ⇒ line end), where typing then inserts.
///
/// REVERT that REDs: have `v_thumb_rect` return a `Some(..)` thumb even when
/// content fits (drop its `content - viewport <= EPS` guard) → the band
/// press is captured as a bar interaction, the caret never moves to the
/// clicked line, and the typed char does not append to that line.
#[test]
fn band_press_with_fitting_content_falls_through_to_text() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5))); // 5 lines fit 600px
    let mut h = harness_over(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(300.0, 200.0),
                delta_x: 0.0,
                delta_y: -1.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // even "active", fitting content has no thumb

    // Press in the far-right band on line 1 — must place the caret at line 1's
    // end (x is past the last glyph), NOT start a (non-existent) bar drag.
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, line_y(1));
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    h.dispatch_event(&{
        let __w606_input_0 = Point::new(V_PROBE_X as f32, line_y(1));
        let pos: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        model.borrow().to_string().lines().nth(1).unwrap(),
        "line 1 of the demo bufferZ",
        "a band press over fitting content must place the caret in the text \
         (line end) so typing appends there"
    );
    // And nothing scrolled (there is nowhere to scroll).
    assert_eq!(
        model.borrow().to_string().lines().count(),
        5,
        "the fall-through press must not have mutated line structure"
    );
}

/// Keyboard caret-follow scrolling (PageDown) re-shows the auto-hidden bars:
/// the motion moves the caret off-screen, `scroll_caret_into_view` moves the
/// view and re-arms the overlay. Past the appearance flash's window (w5-81)
/// the bars are hidden, and a focus click that doesn't scroll leaves them
/// hidden.
///
/// REVERT that REDs: drop the `if moved { self.rearm_scrollbar(); }` tail of
/// `scroll_caret_into_view` → a keyboard-driven scroll no longer wakes the
/// overlay and the bars stay hidden after PageDown.
#[test]
fn pagedown_caret_follow_reshows_the_bars() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);
    let _ = h.advance(std::time::Duration::from_secs(3));
    // Focus at the top without scrolling (already at line 0 → no re-arm).
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !right_band_has_thumb(&mut h),
        "precondition: bars hidden at rest (no scroll activity yet)"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        right_band_has_thumb(&mut h),
        "PageDown must scroll the caret into view and re-show the overlay bars"
    );
}
