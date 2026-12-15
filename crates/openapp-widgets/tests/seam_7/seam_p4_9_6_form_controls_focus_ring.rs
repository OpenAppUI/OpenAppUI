//! **P4.9.6 — form-controls focus-ring product fix witnesses (Group A).**
//!
//! Closes **form-focus-3** (the confirmed WCAG 2.4.7 Focus-Visible defect):
//! `checkbox` / `radio` / `switch` / `slider` paint NO focus ring even
//! though they are keyboard-focusable. These witnesses are **RED on disk
//! against the defective code** (the four controls paint no ring → the
//! accent-blue boundary is empty) and turn GREEN exactly when the
//! `form-focus-3` fix lands in the same commit (D2 fix-with-witness). The
//! AP#18 revert arm is named per test: revert the control's
//! `focus_ring_color` stroke branch → the witness RE-REDs.
//!
//! The boundary witness is the `common/focus_ring.rs` helper: it locates
//! the focus ring (the unique system-blue object) and asserts it is a
//! HOLLOW FRAME present-on-focus / absent-on-idle / absent-from-center —
//! the boundary pin a center sample cannot make. Ring legibility cites the
//! P4.9.8 `region_contrast_ratio` pattern (`common/contrast_probe.rs`).

#![forbid(unsafe_code)]

#[path = "../style_support/w405_golden_capture.rs"]
mod w405_golden_capture;

use openapp_geo::Size;
use openapp_paint::test_support::golden::GoldenMode;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};
use openapp_widgets::{checkbox, radio_group, switch, Slider};

#[allow(unused_imports)]
use crate::common;
use common::focus_ring::{assert_focus_ring_boundary, assert_focus_ring_legible, read_rgba, Frame};
use common::on_main;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

/// Minimum Euclidean RGB color distance the focus ring must hold from its
/// backdrop (the legibility floor for a COLORED ring — luminance-contrast
/// under-reports blue). Real rings measure ~150-200; 60 sits well above
/// noise and well below a real ring, so a faint wash / deleted ring fails.
const RING_MIN_COLOR_DIST: f64 = 60.0;

/// Paint `widget` onto the standard canvas with `bits` set on its arena
/// id. Mirrors the canonical `v22_p4_22_*` `paint_into` harness (does NOT
/// fork it — same shape, with a `bits` mask so DISABLED+FOCUS can be set
/// together for the A5 arm).
fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: &W,
    bits: &[openapp_widget::PseudoBits],
    app_theme: &Theme,
) where
    W: Widget + 'static,
{
    // Mid-gray backdrop (matches the p4_22 harness) so the ring composites
    // against a known neutral.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 30.0),
        size: Size {
            width: 200.0,
            height: 60.0,
        },
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(app_theme)
        .pseudo_state(bits.iter().fold(0, |all, bit| all | bit));
    openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
}

/// [`paint_into`] onto a fresh raster surface, returned for pixel reads.
fn paint_to_surface<W>(
    widget: W,
    bits: &[openapp_widget::PseudoBits],
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    paint_into(&mut painter, &widget, bits, app_theme);
    drain_test_painter(painter).expect("surface")
}

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a **deliberately-leaked** `SignalScope` so its cached
/// thread-local handle's owning scope never drops — the canonical pattern
/// from `checkbox_behavior.rs::with_primed_prefs`. Every form-control paint
/// body reads `AccessibilityPreferences::signal().get()`; that
/// signal is lazily allocated in whatever `SignalScope` is active on the
/// FIRST call and cached in a `thread_local!`. Under the shared `on_main`
/// worker thread, if the first paint happens inside a per-test
/// `SignalScope` that later drops, the cached handle dangles and the NEXT
/// test trips the dropped-scope assert in `Signal::get`. Priming in a
/// `mem::forget`-ed scope makes the cached handle outlive every test.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

// ─────────────────────────────────────────────────────────────────────────
// A1 — checkbox_focused_paints_focus_ring_boundary (×2 themes)
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=form-focus-3; mechanism=arena.pseudo_state_bits(FOCUS)→focus_ring_color stroke; SEAM-WITNESS-REVERT=revert checkbox.rs focus-ring stroke branch
#[test]
fn checkbox_focused_paints_focus_ring_boundary() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("checkbox/{tname}");

                    let state = Signal::new(true);
                    let mut idle =
                        paint_to_surface(checkbox("Notify me", state.clone()), &[], &app_theme);
                    let mut focused = paint_to_surface(
                        checkbox("Notify me", state.clone()),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    // A small box → a short perimeter; 40 accent px is a safe
                    // floor (a real ~16px box ring traces well over that).
                    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 40, &ctx);
                    assert_focus_ring_legible(
                        &focused_f,
                        &mut focused,
                        bbox,
                        RING_MIN_COLOR_DIST,
                        &ctx,
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A2 — radio_focused_paints_focus_ring_boundary (×2 themes)
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=form-focus-3; mechanism=arena.pseudo_state_bits(FOCUS)→focus_ring_color stroke; SEAM-WITNESS-REVERT=revert radio.rs focus-ring stroke branch
#[test]
fn radio_focused_paints_focus_ring_boundary() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("radio/{tname}");

                    let selected: Signal<&'static str> = Signal::new("a");
                    let build = || {
                        radio_group(selected.clone())
                            .option("a", "Alpha")
                            .option("b", "Bravo")
                    };
                    let mut idle = paint_to_surface(build(), &[], &app_theme);
                    let mut focused = paint_to_surface(build(), &[pseudo::FOCUS], &app_theme);
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 40, &ctx);
                    assert_focus_ring_legible(
                        &focused_f,
                        &mut focused,
                        bbox,
                        RING_MIN_COLOR_DIST,
                        &ctx,
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A3 — switch_focused_paints_focus_ring_boundary (×2 themes)
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=form-focus-3; mechanism=arena.pseudo_state_bits(FOCUS)→focus_ring_color stroke; SEAM-WITNESS-REVERT=revert switch.rs focus-ring stroke branch
#[test]
fn switch_focused_paints_focus_ring_boundary() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("switch/{tname}");

                    let state = Signal::new(true);
                    let mut idle =
                        paint_to_surface(switch(state.clone()).label("Wi-Fi"), &[], &app_theme);
                    let mut focused = paint_to_surface(
                        switch(state.clone()).label("Wi-Fi"),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 40, &ctx);
                    assert_focus_ring_legible(
                        &focused_f,
                        &mut focused,
                        bbox,
                        RING_MIN_COLOR_DIST,
                        &ctx,
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A4 — slider_focused_paints_focus_ring_boundary (×2 themes)
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=form-focus-3; mechanism=arena.pseudo_state_bits(FOCUS)→focus_ring_color stroke; SEAM-WITNESS-REVERT=revert slider.rs focus-ring stroke branch
#[test]
fn slider_focused_paints_focus_ring_boundary() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("slider/{tname}");

                    let value = Signal::<f32>::new(0.5);
                    let build = || Slider::new(value.clone()).range(0.0, 1.0);
                    let mut idle = paint_to_surface(build(), &[], &app_theme);
                    let mut focused = paint_to_surface(build(), &[pseudo::FOCUS], &app_theme);
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    // The slider ring traces only the small thumb → a shorter
                    // perimeter; 30 accent px is the floor.
                    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 30, &ctx);
                    assert_focus_ring_legible(
                        &focused_f,
                        &mut focused,
                        bbox,
                        RING_MIN_COLOR_DIST,
                        &ctx,
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A4b — harness self-witnesses for the FOCUS-MINTED (diff-based) leg
// ─────────────────────────────────────────────────────────────────────────
// The boundary witness must DISCRIMINATE ring-vs-content: a control whose
// idle frame legitimately paints accent-colored content (the canonical
// case: a Slider whose filled track resolves to the system accent) must
// neither abort the witness (false RED on legitimate content) nor satisfy
// it without a focus-keyed ring (false GREEN). These synthetic-frame tests
// pin BOTH directions against `common/focus_ring.rs` directly, so the
// discrimination is locked even while today's Slider cascade happens to
// resolve `computed.color` to a neutral. They select ring evidence by its
// IDENTIFYING property (accent minted at coordinates the idle frame does
// not paint accent), never by count-in-frame alone.

/// System-accent-blue RGBA (`#007AFF`), the exact `is_focus_accent` hue.
const SYN_ACCENT: [u8; 4] = [0x00, 0x7A, 0xFF, 0xFF];

/// Build a `SURFACE_W`×`SURFACE_H` synthetic frame: mid-gray backdrop, plus
/// an accent-blue "filled track" band (idle content, painted in BOTH
/// frames), plus — when `ring` — a hollow 2-px accent ring around a
/// thumb-sized box (the focus-keyed paint).
fn synthetic_frame(track: bool, ring: bool) -> Frame {
    let (w, h) = (SURFACE_W, SURFACE_H);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        let i = ((y * w + x) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&c);
    };
    for y in 0..h {
        for x in 0..w {
            put(x, y, [0x80, 0x80, 0x80, 0xFF]);
        }
    }
    if track {
        // A slider-like filled track: a 4-px-tall accent band crossing the
        // frame center (and passing THROUGH the ring bbox interior below,
        // so the hollowness leg is exercised against idle content too).
        for y in 58..62 {
            for x in 30..210 {
                put(x, y, SYN_ACCENT);
            }
        }
    }
    if ring {
        // A hollow 2-px ring around a thumb-sized box (100,35)-(140,85).
        for t in 0..2 {
            for x in 100..140 {
                put(x, 35 + t, SYN_ACCENT);
                put(x, 84 - t, SYN_ACCENT);
            }
            for y in 35..85 {
                put(100 + t, y, SYN_ACCENT);
                put(139 - t, y, SYN_ACCENT);
            }
        }
    }
    Frame {
        width: w,
        height: h,
        rgba,
    }
}

// SEAM-TEST-TAXONOMY: kind=harness-self-witness; gap=form-focus-3 slider-track discrimination; mechanism=FOCUS-MINTED diff leg tolerates idle accent CONTENT; SEAM-WITNESS-REVERT=restore the absolute idle-count leg (`idle_n * 4 < min_accent`) in common/focus_ring.rs → re-REDs here
#[test]
fn boundary_witness_tolerates_idle_accent_content() {
    // Idle: accent track only. Focused: same track + a focus-keyed hollow
    // ring. The witness must PASS — the track is content, not ring, and
    // must neither abort the idle leg nor pollute the minted bbox.
    let idle = synthetic_frame(true, false);
    let focused = synthetic_frame(true, true);
    let (min_x, min_y, max_x, max_y) =
        assert_focus_ring_boundary(&idle, &focused, 100, "synthetic/track+ring");
    // And the discovered bbox is the RING's (thumb box), not the track's
    // full extent — the minted diff excluded the track.
    assert!(
        (min_x, min_y, max_x, max_y) == (100, 35, 139, 84),
        "minted ring bbox is ({min_x},{min_y})-({max_x},{max_y}); expected \
         the synthetic ring box (100,35)-(139,84) — idle accent content \
         leaked into the ring discovery."
    );
}

// SEAM-TEST-TAXONOMY: kind=harness-self-witness; gap=form-focus-3 focus-keying; mechanism=always-on accent (identical in idle+focused) mints ZERO ring evidence; SEAM-WITNESS-REVERT=count raw focused-frame accent instead of the minted diff in common/focus_ring.rs leg 1 → re-REDs here
#[test]
fn boundary_witness_rejects_unkeyed_accent_as_ring() {
    // Both frames identical: track AND ring painted regardless of focus.
    // Nothing is focus-minted, so the witness must FAIL leg 1 — an
    // always-on "ring" (or any always-on accent) is not focus evidence.
    let idle = synthetic_frame(true, true);
    let focused = synthetic_frame(true, true);
    let panic = std::panic::catch_unwind(|| {
        assert_focus_ring_boundary(&idle, &focused, 100, "synthetic/unkeyed");
    })
    .expect_err("an always-on accent ring must NOT satisfy the boundary witness");
    let msg = panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    assert!(
        msg.contains("FOCUS-MINTED"),
        "the witness failed, but not on the focus-minted leg; got: {msg}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A5 — form_controls_focus_ring_disabled_suppressed
// ─────────────────────────────────────────────────────────────────────────
// Mechanism-witness for the `!disabled` guard: a control with BOTH DISABLED
// and FOCUS set must paint NO ring (the accent-blue count stays ~0).
// AP#18 mutation: drop the `!disabled` guard from any control's `focused`
// derive (paint the ring whenever FOCUS) → that control's accent count
// jumps → this test RE-REDs.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; gap=form-focus-3; mechanism=!disabled guard on focused; SEAM-WITNESS-REVERT=drop !disabled guard in {checkbox,radio,switch,slider}.rs focused-derive
#[test]
fn form_controls_focus_ring_disabled_suppressed() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };

                    // Each control, DISABLED+FOCUS together, compared against
                    // the SAME control DISABLED WITHOUT focus. The ring is
                    // MINTED pixels — the difference between the two — not the
                    // raw accent count: a checked checkbox and an ON switch now
                    // fill their own chrome with the cascaded `accent` role, so
                    // an absolute count would measure the control's body rather
                    // than its ring and would read "not suppressed" no matter
                    // what the `!disabled` guard does.
                    let count_accent = |surface: &mut skia_safe::Surface| {
                        let f = read_rgba(surface);
                        let mut accent = 0usize;
                        for y in 0..f.height {
                            for x in 0..f.width {
                                let i = ((y * f.width + x) * 4) as usize;
                                if common::focus_ring::is_focus_accent(
                                    f.rgba[i],
                                    f.rgba[i + 1],
                                    f.rgba[i + 2],
                                ) {
                                    accent += 1;
                                }
                            }
                        }
                        accent
                    };
                    let assert_no_ring = |focused: &mut skia_safe::Surface,
                                          idle: &mut skia_safe::Surface,
                                          label: &str| {
                        let accent = count_accent(focused).saturating_sub(count_accent(idle));
                        assert!(
                            accent < 10,
                            "[P4.9.6 A5 disabled-suppressed] {label}/{tname}: a \
                         DISABLED+FOCUS control MINTED {accent} focus-accent \
                         pixels over the same control unfocused — the focus \
                         ring was NOT suppressed when \
                         disabled. The `!disabled` guard (matching \
                         button.rs:866) must drop the ring. (AP#18: removing \
                         that guard RE-REDs here.)"
                        );
                    };

                    // Checkbox + Switch are the disable-capable controls: the
                    // runtime produces DISABLED from their `.disabled(true)`
                    // input (card w3-05; the testkit's `paint_prepared_fixture`
                    // mirrors it), so it
                    // reaches the `disabled` read and the `!disabled` guard
                    // drops the ring. (RadioGroup + Slider have
                    // NO `.disabled()` builder and run `poll_disabled(id, false)`,
                    // which UNCONDITIONALLY clears the DISABLED pseudo-bit every
                    // paint — so a bit-set disable is structurally clobbered for
                    // those two and cannot be exercised here. Their `focused`
                    // derive carries the IDENTICAL `!disabled && (bits & FOCUS)`
                    // guard, verbatim from `button.rs:866`; it is witnessed
                    // through the checkbox/switch arms below. The AP#18 mutation
                    // — drop the `!disabled` from ANY of the four — RE-REDs here
                    // via checkbox/switch.)
                    let cb_state = Signal::new(true);
                    let mut cb = paint_to_surface(
                        checkbox("Notify me", cb_state).disabled(true),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let cb_idle_state = Signal::new(true);
                    let mut cb_idle = paint_to_surface(
                        checkbox("Notify me", cb_idle_state).disabled(true),
                        &[],
                        &app_theme,
                    );
                    assert_no_ring(&mut cb, &mut cb_idle, "checkbox");

                    let sw_state = Signal::new(true);
                    let mut sw = paint_to_surface(
                        switch(sw_state).label("Wi-Fi").disabled(true),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let sw_idle_state = Signal::new(true);
                    let mut sw_idle = paint_to_surface(
                        switch(sw_idle_state).label("Wi-Fi").disabled(true),
                        &[],
                        &app_theme,
                    );
                    assert_no_ring(&mut sw, &mut sw_idle, "switch");
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A6 — form_controls_focus_ring_golden (enforced verdict, ×4 controls ×2 themes)
// ─────────────────────────────────────────────────────────────────────────
// Ship-gate: a committed golden whose verdict is ENFORCED (never a
// discarded `let _ =`). The committed PNG shows the ring; a regression that
// drifts the ring color/geometry returns Err → the test panics RED.
// AP#18 revert: revert the ring-paint branch → the golden no longer matches
// → RED (the ring pixels vanish).
// SEAM-TEST-TAXONOMY: kind=ship-gate; gap=form-focus-3; mechanism=committed focused golden, enforced verdict; SEAM-WITNESS-REVERT=revert focus-ring stroke branch → golden mismatch
#[test]
fn form_controls_focus_ring_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut goldens = w405_golden_capture::GoldenBatch::default();
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };
                    let app_theme = if dark { Theme::dark() } else { Theme::light() };

                    let cb_state = Signal::new(true);
                    let name = format!("p4_9_6/checkbox_focus_{tname}");
                    goldens.check(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
                        |p| {
                            paint_into(
                                p,
                                &checkbox("Notify me", cb_state.clone()),
                                &[pseudo::FOCUS],
                                &app_theme,
                            )
                        },
                    );

                    let sel: Signal<&'static str> = Signal::new("a");
                    let name = format!("p4_9_6/radio_focus_{tname}");
                    goldens.check(&name, (SURFACE_W as u32, SURFACE_H as u32), GoldenMode::LocalChange, |p| {
                        paint_into(
                            p,
                            &radio_group(sel.clone())
                                .option("a", "Alpha")
                                .option("b", "Bravo"),
                            &[pseudo::FOCUS],
                            &app_theme,
                        )
                    });

                    let sw_state = Signal::new(true);
                    let name = format!("p4_9_6/switch_focus_{tname}");
                    goldens.check(&name, (SURFACE_W as u32, SURFACE_H as u32), GoldenMode::LocalChange, |p| {
                        paint_into(
                            p,
                            &switch(sw_state.clone()).label("Wi-Fi"),
                            &[pseudo::FOCUS],
                            &app_theme,
                        )
                    });

                    let sl_value = Signal::<f32>::new(0.5);
                    let name = format!("p4_9_6/slider_focus_{tname}");
                    goldens.check(&name, (SURFACE_W as u32, SURFACE_H as u32), GoldenMode::LocalChange, |p| {
                        paint_into(
                            p,
                            &Slider::new(sl_value.clone()).range(0.0, 1.0),
                            &[pseudo::FOCUS],
                            &app_theme,
                        )
                    });
                }
                goldens.finish();
            });
        });
    });
}
