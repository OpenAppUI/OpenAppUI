//! Ship-gate for the CodeArea **theming (`CodeAreaTheme`) + `.font_family` +
//! `.read_only`** surfaces (the follow-on that the scaffold consts recorded:
//! dark-mode/theme resolves through the cascade instead of hardcoded light
//! values; a monospace-family builder; a read-only viewer contract).
//!
//! Coverage, all behavioural (model text / published caret rects / painted
//! pixels — never widget internals):
//!
//! - **Dark theme** (the p7-2 idiom: `force_system_theme_for_test(dark)` +
//!   `app.window_created(MAIN, ..)` BEFORE `HeadlessHarness::new`, so the
//!   FollowSystem default resolves the CodeAreaTheme slot to
//!   `defaults::code_area(&Theme::dark())`; a bare harness stays light and is the negative
//!   control): a dark gutter band + dark editor background, LIGHT line-number
//!   glyphs over that band, and a dark-blue selection band on ⇧End — all with
//!   alpha-blend-aware pixel probes against the `defaults::code_area(&Theme::dark())` values.
//! - **Theme flip is PaintOnly** — `theme_diff_tag(light, light-with-a-
//!   different-code_area) == Some(PaintOnly)` (unit-level, via the
//!   `openapp_style` dep), with a `None` dedup control.
//! - **`.read_only(true)` BLOCKS** every user-input mutation: typing, Tab
//!   indent, ⇧Tab outdent, Enter, paste ⌘V (mock clipboard), IME commit, ⌘Z
//!   after a prior programmatic edit, and find-replace — each with a
//!   non-read-only positive control proving the SAME gesture mutates.
//! - **`.read_only(true)` ALLOWS** the viewer affordances: ⌘C copy, mouse
//!   drag-selection, caret navigation, and programmatic `handle.edit` /
//!   `handle.select`.
//! - **`.font_family`** changes the widget's caret metrics (the all-i / all-m
//!   monospace-vs-proportional idiom, measured through the published IME caret
//!   rect) and keeps click→byte hit-testing consistent under the non-default
//!   family.
//!
//! Each assertion REDs for the right reason if its product code regresses; the
//! reverting change that turns it red is stated in a comment (the AP#18 idiom).

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::Color;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{
    App as _, Clipboard, Key, Modifiers, MouseButton, UiEvent, WindowConfig, WindowId,
};
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::{defaults, theme_diff_tag, FieldTag, Theme};
use openapp_text::{BytePos, EditHistory, TextLayoutEngine, TextStyle};
use openapp_widget::{FindOptions, Findable, WidgetApp};
use openapp_widgets::{code_area_shared, CodeAreaHandle};

// ── donor helpers (copied from code_area_scaffold_shipgate.rs — test files
//    cannot import each other) ─────────────────────────────────────────────

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Line-`n`-centered y.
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

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

// w5-198: the local `caret_to_line_start` (click on the line, Home) is gone — callers use the harness's `click_at` + `press_key`.

/// Any pixel in the physical rect within `tol` per channel of `target`.
fn region_has_pixel_like(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
    target: [u8; 4],
    tol: u8,
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            if p.iter()
                .zip(target.iter())
                .all(|(a, b)| a.abs_diff(*b) <= tol)
            {
                return true;
            }
        }
    }
    false
}

/// Any pixel in the rect satisfying `pred`.
fn region_has<F: Fn([u8; 4]) -> bool>(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
    pred: F,
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            if pred(h.pixel_at(x, y)) {
                return true;
            }
        }
    }
    false
}

fn rgba(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

// ── dark-theme mount (p7-2 idiom) ───────────────────────────────────────────

/// Mount a CodeArea over `model` with the system theme FORCED dark, resolving
/// the CodeAreaTheme slot to `defaults::code_area(&Theme::dark())` at `window_created` — the
/// theme MUST resolve before `HeadlessHarness::new` (a bare harness stays
/// light). Returns the guard; the caller must keep it alive for the test.
fn dark_harness(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> (HeadlessHarness<WidgetApp>, ForceSystemThemeGuard) {
    let guard = force_system_theme_for_test(Theme::dark());
    let area = code_area_shared(model);
    let mut app = WidgetApp::new_once(move || WidgetApp::root(area));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("opus-codearea-dark");
    app.window_created(WindowId::MAIN, &cfg, &handle);
    let mut h = {
        let __w606_mount_app = app;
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
    (h, guard)
}

// ════════════════════════════════════════════════════════════════════════
// Dark theme — the defaults::code_area(&Theme::dark()) cascade
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dark_theme_repaints_gutter_band_and_editor_background() {
    // The follow-on's raison d'être: with the system theme dark, the gutter
    // band and editor surface resolve to defaults::code_area(&Theme::dark()) values, NOT the
    // scaffold's hardcoded light constants. Reverting `paint`'s
    // `ctx.app_theme().code_area` resolution back to hardcoded light REDs this
    // (the dark harness would paint the light 0xF6F8FA band / white surface).
    let d = defaults::code_area(&Theme::dark());
    let (mut h, _g) = dark_harness(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(20)),
    ));

    // Gutter band (opaque fill) — the exact dark band color in the gutter col.
    assert!(
        region_has_pixel_like(&mut h, (3, 4), (14, 300), rgba(d.gutter_background), 2),
        "dark gutter band must paint defaults::code_area(&Theme::dark()).gutter_background"
    );
    // Editor background — the exact dark surface, right of the text.
    assert!(
        region_has_pixel_like(&mut h, (500, 4), (860, 300), rgba(d.background), 2),
        "dark editor surface must paint defaults::code_area(&Theme::dark()).background"
    );

    // Negative control: a BARE (light) harness paints the LIGHT band/surface,
    // and NONE of the dark values — proving the dark values came from the
    // resolved dark cascade, not a constant.
    let mut light = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(20)),
    ));
    assert!(
        region_has_pixel_like(
            &mut light,
            (3, 4),
            (14, 300),
            rgba(defaults::code_area(&Theme::light()).gutter_background),
            2
        ),
        "control: the light harness paints the light gutter band"
    );
    assert!(
        !region_has_pixel_like(&mut light, (3, 4), (14, 300), rgba(d.gutter_background), 2),
        "control: the light harness must NOT contain the dark gutter band color"
    );
}

#[test]
fn dark_theme_paints_light_line_numbers_over_the_dark_band() {
    // The gutter DIGITS must render in the dark palette's LIGHT gutter
    // foreground (`on_background_muted`) — glyph ink well above the dark band's luma. Probed
    // against the band itself (avg-luma > 70), so the band fill alone cannot
    // satisfy it (the vacuous-gutter-assert guard). Reverting `gutter_style`'s
    // `theme_cache.gutter_foreground` to a dark constant REDs this.
    let (mut h, _g) = dark_harness(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(20)),
    ));

    let is_light_glyph = |p: [u8; 4]| (p[0] as u16 + p[1] as u16 + p[2] as u16) / 3 > 70;
    // Gutter x-range only (x < text_x): digits are right-aligned in the band,
    // text glyphs start past it — so a hit here is a LINE NUMBER, not text.
    assert!(
        region_has(&mut h, (2, 0), (26, 120), is_light_glyph),
        "dark line numbers must paint light glyph ink over the dark gutter band"
    );
    // Sanity: the band away from any digit is the DARK band (not light) — the
    // probe above is discriminating, not matching the whole gutter.
    assert!(
        region_has_pixel_like(
            &mut h,
            (3, 4),
            (5, 300),
            rgba(defaults::code_area(&Theme::dark()).gutter_background),
            2
        ),
        "the gutter band between digits stays the dark band color"
    );
}

/// A pixel that can ONLY be the DARK selection band: the semi-transparent
/// `0x1F6FEB60` blended over the dark surface lands ≈ (20,52,102) — strongly
/// blue (b−r > 40) but NOT the opaque caret bar (whose b = 255): b < 160
/// excludes the caret, b > 60 excludes the near-white glyphs (b−r ≈ 13).
fn is_dark_selection_blue(p: [u8; 4]) -> bool {
    (p[2] as i16 - p[0] as i16) > 40 && p[2] > 60 && p[2] < 160 && p[1] < p[2]
}

#[test]
fn dark_theme_selection_band_is_dark_blue_on_shift_end() {
    // ⇧End selects the line; the band must paint the dark palette's
    // semi-transparent selection color, alpha-blended over the dark surface.
    // Reverting paint's selection fill from `th.selection` back to the light
    // constant would paint a light-blue band that fails `b < 160`.
    let (mut h, _g) = dark_harness(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(buffer(5)),
    ));

    let _ = h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Control: a bare caret (no selection) has NO dark-selection-blue pixel —
    // the caret bar (b = 255) is explicitly excluded by the predicate.
    assert!(
        !region_has(&mut h, (24, 0), (500, 19), is_dark_selection_blue),
        "control: a bare caret must not paint any selection-blue pixel"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = shift();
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
        region_has(&mut h, (24, 0), (500, 19), is_dark_selection_blue),
        "⇧End must paint the dark selection band (≈ RGB 20,52,102) over the dark surface"
    );
}

// ════════════════════════════════════════════════════════════════════════
// Theme flip is PaintOnly (openapp_style unit-level, via the dep)
// ════════════════════════════════════════════════════════════════════════

#[test]
fn code_area_theme_flip_is_paint_only() {
    // CARD B1: a `Theme` is TOKENS ONLY — the editor color bundle is no longer a
    // `Theme` field, it is a pure function of the tokens (`defaults::code_area`).
    // A theme delta that recolors the editor is therefore a TOKEN delta; the
    // editor tokens are the color roles + `surface`, all classified PaintOnly.
    // (The old test swapped a stored `theme.code_area` slot, which no longer
    // exists.) Here: a `surface` role change — the editor's reading background
    // token — classifies as PaintOnly.
    let light = Theme::light();
    assert_eq!(
        theme_diff_tag(&light, &light),
        None,
        "identical themes dedup to None"
    );

    let mut surface_diff = Theme::light();
    surface_diff.surface = Color::from_rgba_u32(0x12_34_56_FF);
    assert_eq!(
        theme_diff_tag(&light, &surface_diff),
        Some(FieldTag::PaintOnly),
        "a surface token change (the editor reading background) is PaintOnly"
    );
    // Symmetry: the diff does not depend on argument order.
    assert_eq!(
        theme_diff_tag(&surface_diff, &light),
        Some(FieldTag::PaintOnly)
    );
}

// ════════════════════════════════════════════════════════════════════════
// read_only BLOCKS user-input edits
// ════════════════════════════════════════════════════════════════════════

/// Mount a read_only (or editable, per `read_only`) CodeArea over a fresh
/// String model; returns the harness, the handle, and the shared model.
fn mount(
    text: &str,
    read_only: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    CodeAreaHandle<openapp_text::GapBuffer>,
    openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text.to_string()));
    let area = code_area_shared(model.clone()).read_only(read_only);
    let handle = area.handle();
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
    (h, handle, model)
}

#[test]
fn read_only_blocks_typing_tab_and_enter() {
    // The one `edit()` read_only guard covers typing / Tab / Enter. Reverting
    // that `if self.read_only { return; }` guard REDs this (each keystroke
    // would mutate). The editable control proves the SAME keystrokes mutate.
    for (ro, expect_changed) in [(true, false), (false, true)] {
        let (mut h, handle, _m) = mount("abc\ndef", ro);
        let _ = h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Home);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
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
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Tab;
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Enter;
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let changed = handle.text().with(str::to_owned) != "abc\ndef";
        assert_eq!(
            changed,
            expect_changed,
            "read_only={ro}: typing/Tab/Enter changed={changed}, expected {expect_changed} \
             (text now {:?})",
            handle.text().with(str::to_owned)
        );
    }
}

#[test]
fn read_only_blocks_shift_tab_outdent() {
    // ⇧Tab outdent routes through `edit()`; the read_only guard makes the
    // splice a no-op even though `outdent_lines` still reports it "removed"
    // indentation. Reverting the guard would actually strip the leading
    // spaces. Editable control proves ⇧Tab DOES outdent.
    for (ro, expect) in [(true, "    indented\ntail"), (false, "indented\ntail")] {
        let (mut h, handle, _m) = mount("    indented\ntail", ro);
        let _ = h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Home);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Tab;
                let __w606_input_1 = shift();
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.text().with(str::to_owned),
            expect,
            "read_only={ro}: ⇧Tab outdent result mismatch"
        );
    }
}

#[test]
fn read_only_blocks_paste() {
    // ⌘V paste is an `edit()` — blocked in read_only. Mock clipboard so the
    // OS pasteboard is deterministic. Reverting the guard would splice the
    // clipboard text in. Editable control proves the paste otherwise lands.
    with_mock_backend(|| {
        let _ = Clipboard::set_text("PASTED");
        for (ro, expect_changed) in [(true, false), (false, true)] {
            let (mut h, handle, _m) = mount("abc", ro);
            let _ = h.click_at(Point::new(60.0, line_y(0)));
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.press_key(Key::Home);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let _ = h.dispatch_event(&{
                    let __w606_input_0 = Key::Character("v".into());
                    let __w606_input_1 = primary();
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let changed = handle.text().with(str::to_owned).contains("PASTED");
            assert_eq!(
                changed, expect_changed,
                "read_only={ro}: paste changed={changed}"
            );
        }
    });
}

#[test]
fn read_only_blocks_ime_commit() {
    // ImeCommit (the ONLY route for CJK + dead-key accents) funnels through
    // `edit()` — blocked in read_only. Reverting the guard would insert the
    // committed text. Editable control proves the commit otherwise inserts.
    for (ro, expect_changed) in [(true, false), (false, true)] {
        let (mut h, handle, _m) = mount("abc", ro);
        let _ = h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Home);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "字".into() });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let changed = handle.text().with(str::to_owned).contains('字');
        assert_eq!(
            changed, expect_changed,
            "read_only={ro}: ImeCommit changed={changed}"
        );
    }
}

#[test]
fn read_only_blocks_undo_after_a_programmatic_edit() {
    // A programmatic `handle.edit` is ALLOWED in read_only (the app owns its
    // buffer) and records an undo transaction; the USER's ⌘Z is blocked
    // (`try_undo`'s read_only guard). Reverting that guard would undo the
    // programmatic edit. The editable control proves ⌘Z otherwise reverts it.
    for (ro, expect_after_undo) in [(true, "hello world"), (false, "hello")] {
        let model = openapp_text::SharedTextModel::new(EditHistory::new(
            openapp_text::GapBuffer::from("hello"),
        ));
        let area = code_area_shared(model).read_only(ro);
        let handle = area.handle();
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

        assert!(
            handle.replace(5..5, " world").is_ok(),
            "programmatic edit is allowed even read_only"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello world",
            "the programmatic edit landed"
        );

        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("z".into());
                let __w606_input_1 = primary();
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
        assert_eq!(
            handle.text().with(str::to_owned),
            expect_after_undo,
            "read_only={ro}: ⌘Z after a programmatic edit"
        );
    }
}

#[test]
fn read_only_blocks_find_replace() {
    // `replace_for_findable` short-circuits `Err(())` in read_only, so
    // `Findable::replace` returns false and the buffer is untouched. Reverting
    // its `if self.read_only { return Err(()) }` guard would mutate. The
    // editable control proves the same match otherwise replaces. Static path
    // (no mount needed): find/replace read the coherent snapshot directly.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("alpha beta alpha"));
    let ro = code_area_shared(model.clone()).read_only(true);
    let m = ro
        .find("alpha", FindOptions::default())
        .into_iter()
        .next()
        .expect("a match");
    assert!(
        !ro.replace(m, "ZZZ"),
        "read_only find-replace must be refused"
    );
    assert_eq!(
        *model.borrow(),
        "alpha beta alpha",
        "read_only buffer unchanged by replace"
    );

    let model2 =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("alpha beta alpha"));
    let ed = code_area_shared(model2.clone());
    let m2 = ed
        .find("alpha", FindOptions::default())
        .into_iter()
        .next()
        .expect("a match");
    assert!(
        ed.replace(m2, "ZZZ"),
        "control: an editable widget replaces the match"
    );
    assert_eq!(
        *model2.borrow(),
        "ZZZ beta alpha",
        "control: the replacement landed"
    );
}

// ════════════════════════════════════════════════════════════════════════
// read_only ALLOWS navigation / selection / copy / programmatic edits
// ════════════════════════════════════════════════════════════════════════

#[test]
fn read_only_allows_copy_navigation_and_drag_selection() {
    with_mock_backend(|| {
        let (mut h, handle, _m) = mount("hello world\nsecond line", true);

        // Navigation: caret moves under arrow keys (not an edit).
        let _ = h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Home);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(handle.caret(), 0, "Home lands at line start");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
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
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(handle.caret(), 2, "read_only must still navigate the caret");

        // Drag-selection: MouseDown → MouseMove → MouseUp selects a range.
        let a = Point::new(60.0, line_y(0));
        let b = Point::new(120.0, line_y(0));
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = a;
                let __w606_input_1 = 1;
                let pos: Point = __w606_input_0;
                let click_count: u8 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build()
            });
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: b,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = b;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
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
        let sel = handle
            .selection()
            .expect("read_only must allow a drag selection");
        assert!(
            !sel.is_empty(),
            "the drag must produce a non-empty selection"
        );

        // Copy: ⌘C over the selection populates the clipboard (not an edit).
        let selected = handle.text().with(str::to_owned)[sel].to_string();
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("c".into());
                let __w606_input_1 = primary();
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
        assert_eq!(
            Clipboard::get_text().unwrap_or_default(),
            selected,
            "read_only must allow ⌘C copy of the selection"
        );
        // And the buffer is still pristine after all of that.
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello world\nsecond line",
            "no gesture mutated the buffer"
        );
    });
}

#[test]
fn read_only_allows_programmatic_edit_and_select() {
    // The app owns its buffer: `CodeAreaHandle::edit` / `select` bypass the
    // user-input read_only guard (they route through the model directly, not
    // `CodeArea::edit`). This is the viewer contract's escape hatch.
    let (mut h, handle, model) = mount("read me", true);

    assert!(
        handle.replace(0..4, "SCAN").is_ok(),
        "handle.edit is allowed in read_only"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "SCAN me",
        "programmatic edit mutated the buffer"
    );
    assert_eq!(handle.text().with(str::to_owned), "SCAN me");

    handle.select(0..4);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(0..4),
        "handle.select is allowed in read_only"
    );
}

// ════════════════════════════════════════════════════════════════════════
// font_family — metrics + click-mapping under a non-default family
// ════════════════════════════════════════════════════════════════════════

/// Focus `line`, press End, and return the widget-local x of the published IME
/// caret rect — the caret's end-of-line x under whatever `family` shapes the
/// widget (the seam #2 publish is the observable). `None` family = default
/// (Menlo, monospace).
fn caret_end_x(text: &str, family: Option<&str>, line: usize) -> f32 {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text.to_string()));
    let mut area = code_area_shared(model);
    if let Some(f) = family {
        area = area.font_family(f);
    }
    let captured: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let c = Rc::clone(&captured);
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("registered window")
            .bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                        Rc::new(move |r| c.set(Some(r)));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(line)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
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
    captured
        .get()
        .expect("a focused caret must publish an IME cursor area")
        .origin
        .x
}

#[test]
fn font_family_changes_caret_metrics_all_i_all_m() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
                                                  // The all-i / all-m idiom: in the DEFAULT monospace (Menlo), a line of
                                                  // 'i' and a line of 'm' end at the SAME x; under a PROPORTIONAL family
                                                  // ('Helvetica') the 'm' line ends much further right. And Helvetica's 'i'
                                                  // run is far narrower than Menlo's — proving `.font_family` actually
                                                  // re-shapes the caret geometry. Reverting `text_style` to hardcode
                                                  // "Menlo" (ignoring `self.font_family`) collapses the Helvetica gap and
                                                  // REDs the middle assert.
    let text = "iiiiiiiiii\nmmmmmmmmmm";
    let menlo_i = caret_end_x(text, None, 0);
    let menlo_m = caret_end_x(text, None, 1);
    let helv_i = caret_end_x(text, Some("Helvetica"), 0);
    let helv_m = caret_end_x(text, Some("Helvetica"), 1);

    assert!(
        (menlo_i - menlo_m).abs() < 1.0,
        "monospace default: 'iiii' and 'mmmm' must end at the same x (i={menlo_i}, m={menlo_m})"
    );
    assert!(
        helv_m - helv_i > 30.0,
        "proportional family: the 'm' line must end well right of the 'i' line \
         (i={helv_i}, m={helv_m})"
    );
    assert!(
        helv_i + 10.0 < menlo_i,
        "font_family must be honored: Helvetica's 'i' run is narrower than Menlo's \
         (helv_i={helv_i}, menlo_i={menlo_i})"
    );
}

#[test]
fn font_family_click_mapping_stays_consistent() {
    // Under a non-default family, hit-testing and caret geometry both route
    // through the SAME `shape_line` (family-aware), so a click at a
    // Helvetica-shaped x maps to the right byte: typing there splits the word
    // exactly. If the hit-test shaped Menlo while paint shaped Helvetica, the
    // click x would resolve to a different byte and the split would be wrong.
    // Gutter OFF so text_x = PAD_X (8), no gutter-width arithmetic.
    let line = "hello world foo";
    let target_byte = line.find("world").unwrap(); // byte 6, start of 'w'

    // The Helvetica-shaped x of that byte (leading edge), + 1px inside 'w'.
    let x_local = {
        let eng = TextLayoutEngine::new();
        let style =
            TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Helvetica".to_string());
        let para = eng.layout(
            line,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        para.caret_rect(BytePos(target_byte)).origin.x
    };

    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(line.to_string()));
    let area = code_area_shared(model.clone())
        .font_family("Helvetica")
        .gutter(false);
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

    // text_x = PAD_X (8) with the gutter off.
    h.click_at(Point::new(8.0 + x_local + 1.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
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
        *model.borrow(),
        "hello Xworld foo",
        "a click at the Helvetica-shaped x of 'world' must insert exactly there \
         (a Menlo-shaped hit-test would land the split at a different byte)"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
