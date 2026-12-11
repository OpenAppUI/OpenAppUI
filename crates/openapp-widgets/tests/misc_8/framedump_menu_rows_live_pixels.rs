//! **a11y-menu-rows — real-pixel framedump of the recomposed menu through
//! the PRODUCTION paint pipeline (damage tracking + partial repaints).**
//!
//! The rows-as-arena-children recomposition split menu painting: the
//! `Menu` body paints only surface + border while each `MenuRow` arena
//! child paints its own label + highlight via the runtime's
//! `paint_subtree` recursion. A flake unique to that split — and
//! invisible to every MockPainter/介-level witness — is a PARTIAL
//! repaint that re-fills the menu surface without re-painting the rows
//! (or vice-versa): row labels intermittently blank out while
//! interacting ("flaky viewing").
//!
//! This witness drives a real `MenuButton` dropdown in a
//! `HeadlessHarness` (skia raster, the production damage/repaint path)
//! through the interaction sequence a user performs — open → hover →
//! arrow-nav → idle — and, at EVERY step, pixel-gates that the row
//! label ink is still present inside the committed menu rect. Each
//! frame is also dumped as a PNG for human inspection
//! (`OPENAPP_DUMP_DIR/framedump_menu_rows_live_pixels/menu_rows_f*.png`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button};

const WINDOW: Size = Size {
    width: 360.0,
    height: 420.0,
};

/// `menu_button.rs` `TRIGGER_HEIGHT` — the dropdown mounts Below the
/// trigger, so the menu's top edge sits at ~this y.
const TRIGGER_HEIGHT: f32 = 28.0;
/// `menu_widget.rs` `MENU_ITEM_ROW_HEIGHT` (label-bearing rows).
const ROW_HEIGHT: f32 = 24.0;
/// `menu_widget.rs` `MENU_SEPARATOR_ROW_HEIGHT` (the compact native
/// divider metric — G65). A separator is HALF an item row, so every row
/// below it sits at a different top than a uniform `i × ROW_HEIGHT`.
const SEP_HEIGHT: f32 = 12.0;
/// Per-type heights of the fixed menu under test
/// (`[Alpha, Bravo, Charlie, separator, Delta Section]`).
const ROW_HEIGHTS: [f32; 5] = [ROW_HEIGHT, ROW_HEIGHT, ROW_HEIGHT, SEP_HEIGHT, ROW_HEIGHT];

/// **GAPS G83.** The panel's vertical content inset
/// (`menu_chrome::MENU_PANEL_INSET_Y`): the first row's band starts this far
/// below the panel's own top edge, on BOTH the paint and the committed-bounds
/// paths, so the pixel probes below must offset by it.
const PANEL_INSET_Y: f32 = 4.0;

/// Menu-local y of row `i`'s top edge — the panel's content inset plus the
/// accumulated per-type heights above it (the geometry the widget lays rows
/// out at: `MENU_PANEL_INSET_Y + Menu::row_top(i)`).
fn row_top(i: usize) -> f32 {
    PANEL_INSET_Y + ROW_HEIGHTS[..i].iter().sum::<f32>()
}

/// Menu-local y of row `i`'s vertical centre.
fn row_center(i: usize) -> f32 {
    row_top(i) + ROW_HEIGHTS[i] / 2.0
}

/// **F3 / G65 — LOOK dump of a Format-menu-shaped stack of compact
/// separators.** The owner-reported defect is a divider costing a full
/// item slot (~11.5px of dead space each side of the rule). This opens a
/// menu with SEVERAL separators (the owner's Format menu spends seven) and
/// dumps it for human inspection: the rules must read tight — half an item
/// row — with the labels above/below sitting close, and every label row
/// still aligned in one column.
#[test]
fn framedump_format_menu_compact_separators() {
    common::on_main(|| {
        let def = MenuDef::new(
            "Format",
            vec![
                MenuItem::item("Bold", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:83", openapp_signals::Event::new()),
                MenuItem::item("Italic", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:84", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::item("Align Left", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:86", openapp_signals::Event::new()),
                MenuItem::item("Align Center", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:87", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::item("Line Spacing", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:89", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::item("Clear Formatting", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:91", openapp_signals::Event::new()),
            ],
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .gap(0.0)
                    .child(menu_button(def.clone()).label("Format")),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let trigger_centre = Point::new(40.0, TRIGGER_HEIGHT * 0.5);
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = trigger_centre;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = trigger_centre;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        assert_eq!(runtime.popup_stack_depth(), 1, "the Format menu opened");

        openapp_widgets_testkit::dump(
            &mut harness,
            "framedump_menu_rows_live_pixels/menu_f3_format_compact_separators",
        )
        .expect("scenario dump");
    });
}

/// Count NON-BACKGROUND ("ink") pixels inside `[x0,x1)×[y0,y1)`: pixels
/// whose RGB differs from the region's dominant surface tone by more
/// than `tol` on any channel. The menu surface is a near-uniform fill;
/// label glyphs + the border + the highlight fill all register as ink.
fn ink_in_region(frame: &[u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32, tol: u8) -> u64 {
    let row = (w as usize) * 4;
    // Dominant tone: sample the region centre-left (inside the surface,
    // clear of the 12px label inset is NOT guaranteed — use the median-ish
    // corner just inside the border instead).
    let sx = (x0 + 4) as usize;
    let sy = (y0 + 4) as usize;
    let so = sy * row + sx * 4;
    let (br, bg, bb) = (frame[so], frame[so + 1], frame[so + 2]);
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * row + (x as usize) * 4;
            if frame[o].abs_diff(br) > tol
                || frame[o + 1].abs_diff(bg) > tol
                || frame[o + 2].abs_diff(bb) > tol
            {
                n += 1;
            }
        }
    }
    n
}

/// Per-row ink counts inside the committed menu rect (logical → physical
/// via `scale`), excluding a 2px border margin on every side.
///
/// NOTE: the tone is sampled at the region's own corner, so a UNIFORM
/// fill covering the whole row (the hover highlight) cancels out — this
/// metric measures GLYPH ink presence only. Highlight appearance is
/// asserted separately via [`changed_in_region`] frame diffs.
fn row_ink(frame: &[u8], w: u32, menu: Rect, scale: f32, rows: usize) -> Vec<u64> {
    (0..rows)
        .map(|i| {
            let x0 = ((menu.origin.x + 2.0) * scale) as u32;
            let x1 = ((menu.origin.x + menu.size.width - 2.0) * scale) as u32;
            let y0 = ((menu.origin.y + row_top(i) + 2.0) * scale) as u32;
            let y1 = ((menu.origin.y + row_top(i) + ROW_HEIGHTS[i] - 2.0) * scale) as u32;
            ink_in_region(frame, w, x0, y0, x1, y1, 24)
        })
        .collect()
}

/// Count pixels inside a row's region that CHANGED between two frames
/// (any RGB channel differing by more than `tol`) — the direct measure
/// of a highlight fill appearing/moving (the color-well witness idiom).
fn row_changed(pre: &[u8], post: &[u8], w: u32, menu: Rect, scale: f32, row: usize) -> u64 {
    let x0 = ((menu.origin.x + 2.0) * scale) as u32;
    let x1 = ((menu.origin.x + menu.size.width - 2.0) * scale) as u32;
    let y0 = ((menu.origin.y + row_top(row) + 2.0) * scale) as u32;
    let y1 = ((menu.origin.y + row_top(row) + ROW_HEIGHTS[row] - 2.0) * scale) as u32;
    let rowb = (w as usize) * 4;
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * rowb + (x as usize) * 4;
            if pre[o].abs_diff(post[o]) > 8
                || pre[o + 1].abs_diff(post[o + 1]) > 8
                || pre[o + 2].abs_diff(post[o + 2]) > 8
            {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn menu_rows_survive_partial_repaints_with_ink() {
    common::on_main(|| {
        let def = MenuDef::new(
            "Menu",
            vec![
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:219", openapp_signals::Event::new()),
                MenuItem::item("Bravo", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:220", openapp_signals::Event::new()),
                MenuItem::item("Charlie", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_menu_rows_live_pixels.rs:221", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::disabled("Delta Section"),
            ],
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .gap(0.0)
                    .child(menu_button(def.clone()).label("Menu")),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (w, _h) = harness.physical_size();
        let dump = |h: &mut HeadlessHarness<WidgetApp>, name: &str| {
            openapp_widgets_testkit::dump(
                h,
                &format!(
                    "framedump_menu_rows_live_pixels/{}",
                    name.trim_end_matches(".png")
                ),
            )
            .expect("scenario dump");
        };

        // F1 — closed baseline.
        dump(&mut harness, "menu_rows_f1_closed.png");

        // Open the dropdown through the production trigger click — a REAL
        // click (press + release): without the MouseUp the press stays
        // in flight and pointer capture routes every subsequent MouseMove
        // to the pressed trigger's chain instead of the popup.
        let trigger_centre = Point::new(40.0, TRIGGER_HEIGHT * 0.5);
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = trigger_centre;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = trigger_centre;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "trigger click mounts the dropdown"
        );
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("topmost popup present")
            .widget_id();
        let menu_id = {
            let arena_ref = runtime.arena();
            let popup = arena_ref.get(popup_id).expect("popup in arena");
            let mut kids = Vec::new();
            openapp_widget::Widget::children(popup, &mut kids);
            *kids.first().expect("popup has drained menu content")
        };
        let menu = harness
            .widget_bounds(menu_id)
            .expect("open menu has committed bounds");
        // Physical/logical ratio (HeadlessHarness::new is 1.0; derived so
        // a future with_scale_factor fixture keeps the math honest).
        let scale = (w as f32) / WINDOW.width;

        // F2 — freshly opened (full paint of the overlay).
        let f2 = harness.framebuffer_rgba();
        dump(&mut harness, "menu_rows_f2_open.png");
        let ink2 = row_ink(&f2, w, menu, scale, 5);
        for (i, label) in ["Alpha", "Bravo", "Charlie", "separator", "Delta Section"]
            .iter()
            .enumerate()
        {
            assert!(
                ink2[i] > 40,
                "F2 (fresh open): row {i} ({label}) must show ink inside the \
                 menu rect; got {} ink px. Rows painting nothing on the FULL \
                 overlay paint means the arena-children paint recursion is \
                 severed. (menu rect {menu:?}, scale {scale})",
                ink2[i]
            );
        }

        // F3 — hover row 1 (Bravo): a PARTIAL repaint driven by the
        // highlighted-signal PaintOnly edges. The flake under test: the
        // damage pass re-fills the surface but drops the row labels.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = Point::new(
                menu.origin.x + menu.size.width * 0.5,
                menu.origin.y + row_center(1),
            );
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        // State-vs-paint discriminator: the hover must have reached
        // `Menu::handle`'s MouseMove arm and written the highlight model
        // BEFORE we judge the pixels (separates "dispatch never routed the
        // hover into the popup" from "the repaint dropped the frame").
        {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let arena_ref = runtime.arena();
            let menu_w = (arena_ref.get(menu_id).expect("menu in arena") as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::Menu>()
                .expect("popup content is a Menu");
            assert_eq!(
                menu_w.highlighted_for_test(),
                Some(1),
                "F3 pre-paint: the MouseMove over row 1 must reach \
                 Menu::handle's hover arm and set the highlight model \
                 (None ⇒ the popup hover routing is broken)"
            );
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let f3 = harness.framebuffer_rgba();
        dump(&mut harness, "menu_rows_f3_hover_bravo.png");
        let ink3 = row_ink(&f3, w, menu, scale, 5);
        for (i, label) in ["Alpha", "Bravo", "Charlie"].iter().enumerate() {
            assert!(
                ink3[i] > 40,
                "F3 (hover partial repaint): row {i} ({label}) lost its ink \
                 ({} px, was {} px at F2) — the partial repaint re-filled the \
                 menu surface without re-painting the row children (the \
                 'flaky viewing' defect).",
                ink3[i],
                ink2[i]
            );
        }
        let hl3 = row_changed(&f2, &f3, w, menu, scale, 1);
        assert!(
            hl3 > 500,
            "F3: hovering Bravo must paint the highlight fill over its row \
             (frame-diff registered only {hl3} changed px in the row region; \
             a ~196×20 fill is ~3900 px) — the hover→highlight→row-repaint \
             chain is dropping frames in the live pipeline."
        );

        // F4 — ArrowDown (keyboard highlight to Alpha): another partial.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let f4 = harness.framebuffer_rgba();
        dump(&mut harness, "menu_rows_f4_arrow_alpha.png");
        let ink4 = row_ink(&f4, w, menu, scale, 5);
        for (i, label) in ["Alpha", "Bravo", "Charlie"].iter().enumerate() {
            assert!(
                ink4[i] > 40,
                "F4 (arrow-nav partial repaint): row {i} ({label}) lost its \
                 ink ({} px).",
                ink4[i]
            );
        }
        // Hover left the highlight on row 1 (Bravo); ArrowDown advances the
        // MERGED highlight model to row 2 (Charlie) — row 2 gains the fill
        // and row 1 loses it in the same frame.
        let hl4_on = row_changed(&f3, &f4, w, menu, scale, 2);
        assert!(
            hl4_on > 500,
            "F4: ArrowDown (from the hovered row 1) must paint the highlight \
             fill on row 2 (Charlie); frame-diff registered only {hl4_on} \
             changed px."
        );
        let hl4_off = row_changed(&f3, &f4, w, menu, scale, 1);
        assert!(
            hl4_off > 500,
            "F4: row 1 (Bravo) must lose its hover fill when the highlight \
             moves on; frame-diff registered only {hl4_off} changed px."
        );

        // F4b — hover the DISABLED "Delta Section" row: the NARROW-damage
        // partial repaint. A disabled row is not selectable, so the hover
        // arm never writes the highlight signal — the ONLY dirt this frame
        // is the T1 hover-bit on that single row, and the damage sliver is
        // one row tall. The defect this pins (the live "flaky viewing"
        // report, screenshots 2026-07-16): the popup overlay pass leaked
        // the tree damage sliver into its `paint_subtree` descent (the
        // modal pass takes `ctx.damage_rect`; the popup pass only CLAIMED
        // to), so the Menu — intersecting the sliver — refilled its whole
        // surface under the FULL overlay canvas clip while every clean row
        // was damage-skipped: all labels outside the hovered row erased.
        // ONE tick only: the harness's next QUIET tick has an EMPTY damage
        // set, which maps to damage_rect=None — an unconditional full
        // repaint that HEALS the erase (that accidental heal is exactly
        // what a live window never gets: quiet frames don't paint at all,
        // so the erased frame stays on screen). The witness must observe
        // the frame the narrow-damage paint actually produced.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = Point::new(
                menu.origin.x + menu.size.width * 0.5,
                menu.origin.y + row_center(4),
            );
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let f4b = harness.framebuffer_rgba();
        dump(&mut harness, "menu_rows_f4b_hover_disabled.png");
        let ink4b = row_ink(&f4b, w, menu, scale, 5);
        for (i, label) in ["Alpha", "Bravo", "Charlie", "separator", "Delta Section"]
            .iter()
            .enumerate()
        {
            assert!(
                ink4b[i] > 40,
                "F4b (NARROW-damage partial repaint — disabled-row hover): \
                 row {i} ({label}) lost its ink ({} px, was {} px) — the \
                 popup overlay pass must force a FULL subtree repaint \
                 (damage_rect bracket, the modal-pass idiom); leaking the \
                 tree damage sliver erases every clean row under the \
                 freshly-refilled menu surface.",
                ink4b[i],
                ink4[i]
            );
        }

        // F5 — idle frames (no state change): the steady-state must not
        // decay (a damage-skip that blanks the overlay would show here).
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let f5 = harness.framebuffer_rgba();
        dump(&mut harness, "menu_rows_f5_idle.png");
        let ink5 = row_ink(&f5, w, menu, scale, 5);
        for (i, label) in ["Alpha", "Bravo", "Charlie", "separator", "Delta Section"]
            .iter()
            .enumerate()
        {
            assert!(
                ink5[i] > 40,
                "F5 (idle steady-state): row {i} ({label}) ink decayed to {} \
                 px after idle ticks.",
                ink5[i]
            );
        }
    });
}
