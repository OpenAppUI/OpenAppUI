//! **Card A (rta-live-damage-fix) — keyboard-driven selection changes must
//! damage the OLD selection region.**
//!
//! `RichTextArea`'s MOUSE paths call `EventCtx::damage_selection` (the C8 fix),
//! but keyboard-driven selection COLLAPSES route through the nav arm of
//! `Widget::handle`, which — before this card — only damaged the selection when
//! `Shift` was held. So collapsing a live selection with a plain `Home` / `End`
//! / `Arrow` (nav arm) or by TYPING a character over it (`TextInput` arm) never
//! erased the old highlight wash: under engaged partial repaint the blue wash
//! painted for the prior selection persists in the framebuffer indefinitely
//! (it is OUTSIDE every reachable damage region — the whole-widget version bump
//! a typed edit raises only covers the widget's own bounds, and a plain
//! `Home`/`Arrow` raises no damage at all for the selection region).
//!
//! These are RASTER witnesses under the headless harness's ENGAGED partial
//! repaint (the `did_full_clear`-once lifecycle): the persistent surface
//! retains prior-frame pixels, so a stale wash surfaces exactly as it does
//! live. The observable is the SELECTION-WASH color (theme `primary`
//! `#007AFF` blended over the white field background at overlay alpha `0x59`,
//! ≈ `rgb(166, 209, 255)`) — a bluish, light pixel that appears NOWHERE else in
//! the frame (white field bg, grey window bg, and black glyph ink are all
//! `r≈g≈b`, so none satisfy the wash predicate). Presence of many wash pixels
//! after the selection is built is the SETUP guard; ZERO wash pixels after the
//! collapse is the contract.
//!
//! "HELLO WORLD" at 44px in the 120px-wide well soft-wraps to `HELLO` / `WORLD`
//! (two visual lines); selecting the trailing `WORLD` and collapsing it is the
//! reproduction.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions (e.g. relax the ZERO-wash assertion to a threshold, or drop
//! the presence SETUP guard that proves the wash color target is correct).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{RichStyle, StyledString};
use openapp_widget::build_arena::paint_build;
use openapp_widget::Styled;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area, RichTextArea, RichTextAreaHandle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

type Model = StyledString;
type Handle = RichTextAreaHandle<Model>;

const WINDOW: Size = Size {
    width: 900.0,
    height: 320.0,
};
const INSIDE: Point = Point::new(20.0, 16.0);

/// Mount a `RichTextArea` seeded with `initial` (all plain) at `font_size` in a
/// definite 820x200 well (mirrors `behav_e2e_rich_text_area_flows.rs`). The
/// well is wider than the RTA's own laid-out box; the RTA soft-wraps its text.
fn mount(initial: &str, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let model = StyledString::with_text(initial, RichStyle::plain());
    let builder = rich_text_area(model).font_size(font_size);
    let handle = builder.handle();
    let area: RichTextArea<Model> = builder.build();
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

// ── wash detection ─────────────────────────────────────────────────────────

/// A SELECTION-WASH pixel: the theme `primary` blue `#007AFF` blended over the
/// white field background at overlay alpha `0x59` resolves to ≈ `rgb(166, 209,
/// 255)` — a LIGHT, distinctly BLUISH pixel (b highest, notably above r). None
/// of the frame's other surfaces satisfy this: the white field bg
/// (`r≈g≈b≈255`), the grey window bg (`r≈g≈b≈245`), and the black glyph ink
/// (`r≈g≈b` low) are all near-neutral (`|b − r|` tiny). The band is generous
/// enough to absorb Skia's blend rounding + edge antialiasing while excluding
/// every neutral surface.
fn is_wash(p: [u8; 4]) -> bool {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    b >= 235 && (140..=196).contains(&r) && (186..=230).contains(&g) && (b - r) >= 45
}

/// Count wash pixels across the whole framebuffer — except the focused
/// widget's focus-RING band (focus-outline: the ring's antialiased blue edge
/// over the grey window satisfies the wash predicate; it sits OUTSIDE the
/// bounds, within `ResolvedOutline::reach`, and is not selection wash).
fn wash_count(h: &mut HeadlessHarness<WidgetApp>) -> u32 {
    let w = WINDOW.width as usize;
    let hpx = WINDOW.height as usize;
    let ring_band = h
        .focused_widget()
        .and_then(|f| h.widget_bounds(f))
        .map(|b| {
            let light = openapp_style::Theme::light();
            let reach = openapp_style::defaults::focus_outline(&light)
                .resolve(&light)
                .reach()
                .right;
            (b, reach)
        });
    let in_ring_band = |x: usize, y: usize| {
        ring_band.is_some_and(|(b, reach)| {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = |m: f32| {
                x >= b.origin.x - m
                    && x < b.origin.x + b.size.width + m
                    && y >= b.origin.y - m
                    && y < b.origin.y + b.size.height + m
            };
            inside(reach) && !inside(0.0)
        })
    };
    let fb = h.framebuffer_rgba();
    let mut n = 0u32;
    for y in 0..hpx {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if is_wash([fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]) && !in_ring_band(x, y) {
                n += 1;
            }
        }
    }
    n
}

/// The active selection span (non-degenerate), read off the shared caret.
fn selection_len(handle: &Handle) -> usize {
    handle
        .caret()
        .and_then(|c| c.selection())
        .map(|r| (r.end as isize - r.start as isize).unsigned_abs())
        .unwrap_or(0)
}

// ── ARM 1: collapse a live selection via plain Home ─────────────────────────
//
// Select "WORLD" (End, Shift+ArrowLeft×5) → wash present → press Home
// (COLLAPSES, no Shift) → the wash must be gone. At HEAD the nav arm damages
// the selection ONLY when Shift is held, so plain Home leaves the wash stale.
#[test]
fn plain_home_collapse_erases_selection_wash() {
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
            selection_len(&handle),
            5,
            "Shift+Arrow selected the 5-char WORLD"
        );

        let before = wash_count(&mut h);
        assert!(
            before > 100,
            "SETUP: the live selection paints a solid wash band (got {before} px); \
             re-derive is_wash() if the theme primary / overlay alpha drifted"
        );

        // Collapse the selection with a PLAIN Home (no Shift). The caret jumps
        // to the line start; the selection is provably None afterwards.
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
        assert_eq!(
            selection_len(&handle),
            0,
            "plain Home collapsed the selection"
        );

        let after = wash_count(&mut h);
        assert_eq!(
            after, 0,
            "plain Home collapsed the selection to a caret, but {after} wash \
             pixels persist — the OLD highlight was never damaged. RichTextArea's \
             nav arm must damage the selection region when a live selection is \
             collapsed by a non-Shift navigation, exactly as its mouse click path \
             does (C8)."
        );
    });
}

// ── ARM 2: shrink a live selection via Shift+Arrow (regression guard) ────────
//
// Select "WORLD" (active end at W), then Shift+ArrowRight×2 SHRINKS the
// selection to "RLD" — the vacated "WO" sliver must clear. The Shift path
// already damages the selection at HEAD; this arm LOCKS that against a
// regression from the Card A fix (which must not narrow the Shift arm).
#[test]
fn shift_arrow_shrink_clears_vacated_sliver() {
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
        assert_eq!(selection_len(&handle), 5, "WORLD selected");
        let five = wash_count(&mut h);
        assert!(five > 100, "SETUP: the 5-char wash paints ({five} px)");

        // Shrink from the left: active end moves right by 2 → "RLD" (len 3).
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            2,
        );
        assert_eq!(selection_len(&handle), 3, "the selection shrank to RLD");
        let three = wash_count(&mut h);

        // The wash strictly shrank — the vacated "WO" columns cleared (the wash
        // is a solid band, so a 5→3 char shrink drops a clearly-measurable count).
        assert!(
            three > 0 && three < five,
            "a Shift+Arrow shrink must clear the vacated sliver: 3-char wash \
             ({three} px) must be strictly less than the 5-char wash ({five} px)"
        );
    });
}

// ── ARM 3: collapse a live selection by TYPING over it ──────────────────────
//
// Select "WORLD" → wash present → type "x" (REPLACES the selection, collapsing
// it) → the wash must be gone. At HEAD the TextInput arm damages only the caret;
// the whole-widget version bump the edit raises covers only the widget's own
// bounds, so the portion of the wash that extended past the wrapped line's box
// is left stale.
#[test]
fn typing_over_selection_erases_selection_wash() {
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
        assert_eq!(selection_len(&handle), 5, "WORLD selected");
        let before = wash_count(&mut h);
        assert!(
            before > 100,
            "SETUP: the live selection paints a wash band ({before} px)"
        );

        // Type over the selection — the insert REPLACES WORLD with "x" and
        // collapses the selection to a caret.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "x";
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
        assert_eq!(handle.text(), "HELLO x", "the typed char replaced WORLD");
        assert_eq!(selection_len(&handle), 0, "typing collapsed the selection");

        let after = wash_count(&mut h);
        assert_eq!(
            after, 0,
            "typing over a live selection replaced (collapsed) it, but {after} \
             wash pixels persist — the old highlight beyond the whole-widget \
             version-bump damage was never erased. The TextInput arm must damage \
             the selection region when it collapses a live selection."
        );
    });
}
