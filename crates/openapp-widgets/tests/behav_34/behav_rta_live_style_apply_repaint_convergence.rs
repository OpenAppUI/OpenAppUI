//! **Card C (rta-live-damage-fix) — live style-apply must CONVERGE to the
//! clean render.**
//!
//! This is the SHIP GATE for the original finding: applying a run-level style
//! op (superscript / bold) to a LIVE `RichTextArea` selection, then collapsing
//! the selection, must leave the framebuffer PIXEL-EQUAL to a fresh clean-mount
//! render of the identical final model state. It pins Card A (keyboard-driven
//! selection-collapse damage) and Card B (clip all ink to bounds) TOGETHER as
//! one composite: the two defects each leave stale pixels that are OUTSIDE every
//! reachable damage region under engaged partial repaint —
//!   • Defect A: the vacated selection wash (incl. the beyond-line-box tail) is
//!     never damaged when a keyboard nav COLLAPSES the selection.
//!   • Defect B: glyph ink painted past the widget's right/bottom edge, which a
//!     later line-shortening style op can never erase (it is outside bounds AND
//!     `paint_overflow() == 0`).
//! With both fixes landed the live surface CONVERGES to the clean render; revert
//! either fix and a measurable field of stale pixels re-appears in the LIVE
//! frame only (the clean render is always correct), so the full-frame diff
//! blows past the tiny budget. That coupling is what makes this gate
//! band-aid-immune: nothing local to the paint path can green it while a damage
//! hole remains.
//!
//! ## Caret / focus neutralization (must NOT mask the defect)
//! The caret is a live-only artifact. It CANNOT be neutralized by blurring: a
//! focus change repaints the whole widget, which would incidentally erase the
//! very stale wash Defect A leaves — masking the bug. Nor by blinking it OFF via
//! `advance`: that clock anchors to real `Instant::now`, so the live and clean
//! mounts (different real wall-time) fire a different number of blink toggles,
//! leaving a residual caret. Instead BOTH frames are captured with the RTA still
//! FOCUSED and the caret VISIBLE at the IDENTICAL terminal byte: a clamping
//! `ArrowDown, ArrowDown, End` drives the caret to document end (last line, line
//! end) from ANY starting line, so the live and clean carets paint the same
//! pixels and CANCEL in the diff. `tick_n` never advances the blink clock, so
//! the caret stays at its fresh `visible = true` in both — no blink skew. This
//! terminal nav is itself a plain (non-Shift) keyboard COLLAPSE of the live
//! selection, so it exercises the Defect-A collapse path while positioning.
//!
//! ## The metric
//! A full-frame per-pixel compare: a pixel DIFFERS when any RGBA channel is off
//! by more than `TOL` (absorbs Skia blend/AA rounding at damage seams). The gate
//! asserts the differing-pixel count is `<= BUDGET`, with a NON-VACUITY guard
//! that both frames actually rendered the styled paragraph (so the equality
//! cannot pass by comparing two blank surfaces). `BUDGET` (a few dozen px) sits
//! far below the hundreds-to-thousands of stale px either reverted defect
//! injects (Card A ≈ 1500–4700 stale wash px; Card B ≈ 450–2700 escaped ink px,
//! measured on this gate's own reverts), so a real damage hole cannot hide.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions (e.g. inflate `BUDGET` toward the defect signal, drop the
//! non-vacuity guard, or swap the blink-off neutralization for a blur — a blur
//! would mask Defect A behind the focus-loss whole-widget repaint).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, RichStyle, RunFormat, StyledString, StyledTextModel};
use openapp_widget::build_arena::paint_build;
use openapp_widget::Styled;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area, RichTextArea, RichTextAreaHandle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

type Model = StyledString;
type Handle = RichTextAreaHandle<Model>;
type Area = RichTextArea<Model>;

const WINDOW: Size = Size {
    width: 900.0,
    height: 320.0,
};
const INSIDE: Point = Point::new(20.0, 16.0);

/// A differing pixel: any RGBA channel off by more than this. Absorbs Skia
/// blend/AA rounding where a damage rect seams into retained partial-repaint
/// pixels; well under the flat delta a stale wash/ink field produces.
const TOL: u8 = 24;
/// Max differing pixels tolerated between the LIVE and CLEAN frames. A few dozen
/// px of seam AA is plausible; the reverted defects inject HUNDREDS-to-THOUSANDS
/// (Card A ≈ 1500–4700, Card B ≈ 450–2700), so this cannot mask a damage hole.
const BUDGET: u32 = 60;

// ── mount ────────────────────────────────────────────────────────────────

/// Mount a `RichTextArea` over `model` in a definite 820x200 well (mirrors
/// `behav_e2e_rich_text_area_flows.rs`). The well is wider than the RTA's own
/// 120px box, so "HELLO WORLD" @44px soft-wraps to `HELLO` / `WORLD`.
fn mount_model(model: Model, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = rich_text_area(model).font_size(font_size);
    let handle = builder.handle();
    let area: Area = builder.build();
    let well = paint_build(|| container().width(820.0).height(200.0).body(area));
    let root = move || WidgetApp::root(column().child(well));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW;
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
    (h, handle)
}

fn mount(initial: &str, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    mount_model(
        StyledString::with_text(initial, RichStyle::plain()),
        font_size,
    )
}

// ── event helpers (mirrors the e2e flows file) ─────────────────────────────

fn press_n(h: &mut HeadlessHarness<WidgetApp>, ev: &UiEvent, n: usize) {
    for _ in 0..n {
        h.dispatch_event(ev);
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// w5-198: the local `to_doc_end` (Down, Down, End, two frames) is gone — callers press those keys through the harness's `press_key`.

/// The USV index of the collapsed caret (ASCII fixture → byte == USV), for the
/// terminal-parity guard.
fn caret_usv(handle: &Handle) -> Option<usize> {
    handle.caret().map(|c| c.position_value().0)
}

// ── framebuffer compare ────────────────────────────────────────────────────

fn bg_of(rgba: &[u8], w: u32) -> [u8; 4] {
    let o = (w as usize + 1) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

/// Count non-background pixels (real ink/wash) — the non-vacuity guard.
fn ink_count(rgba: &[u8], w: u32, hpx: u32, bg: [u8; 4]) -> u32 {
    let mut n = 0u32;
    for i in 0..(w as usize * hpx as usize) {
        let o = i * 4;
        if (0..4).any(|c| rgba[o + c].abs_diff(bg[c]) > TOL) {
            n += 1;
        }
    }
    n
}

/// Count pixels where the two frames differ beyond `TOL` on any channel.
fn diff_count(a: &[u8], b: &[u8], w: u32, hpx: u32) -> u32 {
    let mut n = 0u32;
    for i in 0..(w as usize * hpx as usize) {
        let o = i * 4;
        if (0..4).any(|c| a[o + c].abs_diff(b[o + c]) > TOL) {
            n += 1;
        }
    }
    n
}

/// The shared convergence check: `live` (the composited live surface) must match
/// `clean` (a fresh full-clear render of the same final model) to within
/// `BUDGET` differing pixels, and both must be non-blank.
fn assert_converges(live: &[u8], clean: &[u8], scenario: &str) {
    let (w, hpx) = (WINDOW.width as u32, WINDOW.height as u32);
    let bg = bg_of(clean, w);
    let live_ink = ink_count(live, w, hpx, bg);
    let clean_ink = ink_count(clean, w, hpx, bg);
    assert!(
        clean_ink > 300 && live_ink > 300,
        "NON-VACUITY [{scenario}]: both frames must render the styled paragraph \
         (live ink {live_ink} px, clean ink {clean_ink} px) — a blank frame would \
         let the equality pass vacuously"
    );
    let diff = diff_count(live, clean, w, hpx);
    assert!(
        diff <= BUDGET,
        "CONVERGENCE [{scenario}]: the LIVE style-apply surface must match the \
         clean render within {BUDGET} px, but {diff} px differ. A reverted Card A \
         (selection-collapse damage) or Card B (clip-to-bounds) leaves a stale \
         wash / beyond-bounds ink field the clean render never has — that is the \
         stale composite this gate forbids."
    );
}

// ── clean-render oracles ────────────────────────────────────────────────────

/// Fresh full-clear render of "HELLO WORLD" with `WORLD` (bytes 6..11) styled by
/// `apply` (superscript / bold). Focused (matching the live path's focus state)
/// with the caret parked at document end. This is the CORRECT terminal image the
/// live path must converge to.
fn clean_frame(apply: impl FnOnce(&mut RichStyle)) -> Vec<u8> {
    let mut model = StyledString::with_text("HELLO WORLD", RichStyle::plain());
    let mut s = RichStyle::plain();
    apply(&mut s);
    model.set_style(BytePos(6)..BytePos(11), s);
    let (mut h, handle) = mount_model(model, 44.0);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let _ = h.press_key(Key::ArrowDown);
    let _ = h.press_key(Key::ArrowDown);
    let _ = h.press_key(Key::End);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        caret_usv(&handle),
        Some(11),
        "clean caret parked at doc end"
    );
    h.framebuffer_rgba()
}

/// Clean render of plain "HELLO WORLD" (no run style), caret parked at the
/// paragraph start (byte 0, line 1) — matching the live arm's terminal
/// Home-collapse caret. "HELLO WORLD" is ONE soft-wrapped logical line, so Home
/// jumps to byte 0, which sits on line 1 — nowhere near the line-2 `WORLD` wash,
/// so the caret can never mask it.
fn clean_plain_frame() -> Vec<u8> {
    let (mut h, handle) = mount("HELLO WORLD", 44.0);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    h.dispatch_event(&{
        let __w606_input_0 = Key::Home;
        let k: Key = __w606_input_0;
        openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: Modifiers::NONE,
            repeat: false,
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
    assert_eq!(
        caret_usv(&handle),
        Some(0),
        "clean caret at paragraph start"
    );
    h.framebuffer_rgba()
}

// ── ARM 1: live SUPERSCRIPT (with_area path) converges ──────────────────────
//
// Superscript SHRINKS the `WORLD` line; a reverted Card B leaves the pre-shrink
// WORLD's beyond-bounds ink stale (the unclearable ghost), so this arm couples
// hard to the clip fix.
#[test]
fn live_superscript_apply_converges_to_clean_render() {
    on_main(|| {
        let (mut h, handle) = mount("", 44.0);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "HELLO WORLD";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Select WORLD (bytes 6..11) and superscript it on the LIVE widget.
        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            5,
        );
        handle.toggle_format(RunFormat::Superscript);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Collapse the selection + park the caret at doc end via the plain
        // keyboard path. NO blur: the RTA stays focused so the terminal focus
        // state matches the clean render and the stale-ink field is not masked
        // by a focus-loss repaint.
        let _ = h.press_key(Key::ArrowDown);
        let _ = h.press_key(Key::ArrowDown);
        let _ = h.press_key(Key::End);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(caret_usv(&handle), Some(11), "live caret parked at doc end");
        let live = h.framebuffer_rgba();

        let clean = clean_frame(|s| s.superscript = true);
        assert_converges(&live, &clean, "superscript");
    });
}

// ── ARM 2: live BOLD via ⌘B (dispatch-time path) converges ───────────────────
//
// Bold WIDENS `WORLD`, pushing ink further past the 120px box; a reverted Card B
// leaves that escaped ink stale.
#[test]
fn live_bold_cmd_b_apply_converges_to_clean_render() {
    on_main(|| {
        let (mut h, handle) = mount("", 44.0);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "HELLO WORLD";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            5,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "b";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }; // ⌘B bolds the live selection (dispatch-time path)
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let _ = h.press_key(Key::ArrowDown);
        let _ = h.press_key(Key::ArrowDown);
        let _ = h.press_key(Key::End);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(caret_usv(&handle), Some(11), "live caret parked at doc end");
        let live = h.framebuffer_rgba();

        let clean = clean_frame(|s| s.bold = true);
        assert_converges(&live, &clean, "bold");
    });
}

// ── ARM 3: stale-wash convergence (Card A's scenario, full-frame) ────────────
//
// Card A's raster arm as a full-frame EQUALITY check: select WORLD, collapse via
// plain Home (the keyboard-collapse path Card A damages), and require the live
// frame to match the clean plain render. A reverted Card A leaves the WORLD wash
// (incl. its beyond-line-box tail) stale — a large differing field.
#[test]
fn keyboard_collapse_stale_wash_converges_to_clean_render() {
    on_main(|| {
        let (mut h, handle) = mount("", 44.0);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "HELLO WORLD";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            5,
        );
        assert_eq!(
            handle
                .caret()
                .and_then(|c| c.selection())
                .map(|r| (r.end as isize - r.start as isize).unsigned_abs()),
            Some(5),
            "SETUP: WORLD is selected"
        );

        // Collapse with a plain Home (no Shift) — the keyboard-collapse path
        // Card A damages. Home jumps to byte 0 (paragraph start, line 1), far
        // from the line-2 WORLD wash. DO NOT move the caret afterward: a caret
        // move that crossed bytes 6..11 would damage — and thus incidentally
        // erase — the very stale wash this arm must expose. The clean render
        // parks its caret at the same byte 0 for pixel parity.
        h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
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
        assert_eq!(caret_usv(&handle), Some(0), "live caret at paragraph start");
        let live = h.framebuffer_rgba();

        let clean = clean_plain_frame();
        assert_converges(&live, &clean, "stale-wash");
    });
}
