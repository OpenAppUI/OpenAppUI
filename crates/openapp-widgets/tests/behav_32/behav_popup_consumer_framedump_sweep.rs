//! P-5 CROSS-CONSUMER FRAMEDUMP SWEEP — Popup arena-content migration
//! (Phase 7.3 straggler, closes architectural_debt Entry 2).
//!
//! Every production popup consumer now paints through the NEW overlay descent
//! (`paint_subtree` over the arena-migrated content subtree) instead of the
//! retired inline `Popup::paint → self.content.paint` forward. This file is
//! the pixel BLAST-RADIUS gate: each consumer opens its popup through its own
//! production open path inside a real `HeadlessHarness` (Skia raster frames)
//! and the test asserts, in REAL pixels, that the popup content rasterized in
//! the expected region — then dumps a PNG for visual confirmation.
//!
//! Consumers covered (one test each):
//!   (a) Menu cascade — parent `Popup(Menu)` + child submenu popup (the
//!       §3.8 cascade), both painted in one frame.
//!   (b) Dropdown — trigger click mounts the option-list popup below the
//!       trigger (mechanism C, the Combobox-family open path).
//!   (c) CommandPalette — the window-centered palette popup paints its
//!       search field + result rows.
//!   (d) ColorWell — swatch click opens the `Popup<ColorPicker>` panel.
//!   (e) DatePicker — trigger click opens the `CalendarView` popup.
//!   (f) Toolbar overflow — chevron click mounts the overflow `Popup`
//!       hosting a `Column` of Buttons. BONUS-FIX gate: pre-migration those
//!       buttons were latently UNPAINTED (the composite Column children never
//!       rendered through the inline forward); under the overlay descent they
//!       must rasterize below the toolbar.
//!
//! Assertion style: pre-open vs post-open framebuffer DIFF inside the region
//! the popup must land in (theme-agnostic — no hardcoded chrome colors), plus
//! `popup_stack_depth()` so a diff can never green off an unrelated repaint
//! while no popup is even mounted. Framedumps land in the session sweep dir
//! for the orchestrator to LOOK at (house feedback_ui_verify_via_framedump).
//!
//! P4.28 BINDING: painted-frame tests drive through `HeadlessHarness::tick`,
//! never a hand-built `PaintCtx`. macOS-gated (Skia raster surface).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use std::any::Any;
use std::path::PathBuf;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Popup, PopupAnchor, Renderable, Widget, WidgetApp};
use openapp_widgets::{
    button, color_well, column, date_picker, dropdown, toolbar, ButtonVariant, CalendarDate,
    CollapsePriority, ColorWell, CommandPalette, Menu,
};

/// Deterministic background used by the BgLeaf roots (matches the render
/// witness + the §3.8 painted-frame smoke).
const BG: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

fn sweep_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("framedumps/sweep")
}

/// Root leaf that fills the whole viewport with `BG` so overlay-only frames
/// have a deterministic background.
struct BgLeaf;
impl Renderable for BgLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(Color::rgba(BG[0], BG[1], BG[2], BG[3])),
        );
    }
}
impl Widget for BgLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BgLeaf"
    }
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Count pixels inside `[x0,x1)×[y0,y1)` that DIFFER (any RGB channel by more
/// than `tol`) between two full-frame RGBA snapshots of width `w`.
// Eight arguments: the frame pair + the probed rect corners — a params
// struct for a test-local pixel probe would be pure ceremony.
#[allow(clippy::too_many_arguments)]
fn changed_in_region(
    pre: &[u8],
    post: &[u8],
    w: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    tol: u8,
) -> u64 {
    let row = (w as usize) * 4;
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * row + (x as usize) * 4;
            if pre[o].abs_diff(post[o]) > tol
                || pre[o + 1].abs_diff(post[o + 1]) > tol
                || pre[o + 2].abs_diff(post[o + 2]) > tol
            {
                n += 1;
            }
        }
    }
    n
}

/// Committed window rect of the TOPMOST mounted popup — the region the
/// overlay descent must have rasterized into. Clamped to the window.
fn topmost_popup_rect(harness: &HeadlessHarness<WidgetApp>, window: Size) -> Rect {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let id = runtime
        .popup_stack_topmost_id()
        .expect("a popup is mounted")
        .widget_id();
    let r = harness
        .widget_bounds(id)
        .expect("mounted popup has committed bounds (overlay solve)");
    let x0 = r.origin.x.max(0.0);
    let y0 = r.origin.y.max(0.0);
    let x1 = (r.origin.x + r.size.width).min(window.width);
    let y1 = (r.origin.y + r.size.height).min(window.height);
    Rect {
        origin: Point::new(x0, y0),
        size: Size {
            width: (x1 - x0).max(0.0),
            height: (y1 - y0).max(0.0),
        },
    }
}

// ────────────────────────────────────────────────────────────────────────────
// (a) MENU CASCADE — parent Popup(Menu) at (20,20); clicking the submenu row
// cascades the child menu to the RIGHT. Both must paint in one frame.
// (Reuses the behav_s3_8_submenu_cascade_painted_frame geometry.)
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_menu_cascade_parent_and_child_paint() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 480.0,
            height: 160.0,
        };
        const ROW_H: f32 = 24.0;
        const MENU_W: f32 = 200.0;
        const PX: f32 = 20.0; // parent anchor x
        const PY: f32 = 20.0; // parent anchor y

        let app = WidgetApp::new_once(|| WidgetApp::root(BgLeaf));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let parent: Popup = Popup::new(Menu::new(vec![
            MenuItem::item("Top-Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_32.behav_popup_consumer_framedump_sweep.rs:177", openapp_signals::Event::new()),
            MenuItem::submenu(MenuDef::new(
                "More",
                vec![
                    MenuItem::item("Deep-One", None, "u48.fixture.crates.openapp-widgets.tests.behav_32.behav_popup_consumer_framedump_sweep.rs:181", openapp_signals::Event::new()),
                    MenuItem::item("Deep-Two", None, "u48.fixture.crates.openapp-widgets.tests.behav_32.behav_popup_consumer_framedump_sweep.rs:182", openapp_signals::Event::new()),
                ],
            )),
        ]))
        .anchor(PopupAnchor::AtPoint(Point::new (  PX,  PY )));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(parent, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Parent menu painted at its anchor (glyph/chrome ink ≠ BG).
        let parent_painted = harness.region_has_non_background_pixel(
            (PX + 8.0) as u32,
            (PY + 4.0) as u32,
            (PX + MENU_W) as u32,
            (PY + ROW_H * 2.0) as u32,
            BG,
            8,
        );
        assert!(
            parent_painted,
            "menu cascade sweep: the PARENT menu must paint at its AtPoint(20,20) \
             anchor (rows Top-Alpha / More) — region right/below the anchor is \
             flat BG."
        );

        // Click the submenu trigger row → the child cascades to the right.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = Point::new(PX + 10.0, PY + ROW_H + ROW_H / 2.0);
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
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            2,
            "menu cascade sweep: submenu click must mount the CHILD popup \
             (parent + child on the stack)."
        );

        let child_painted = harness.region_has_non_background_pixel(
            (PX + MENU_W + 8.0) as u32, // 228 — right of the parent
            (PY + ROW_H) as u32,        // 44
            WINDOW.width as u32,
            (PY + ROW_H * 3.0) as u32, // 92
            BG,
            8,
        );
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/menu_cascade")
            .expect("scenario dump");
        assert!(
            child_painted,
            "menu cascade sweep: the CHILD submenu must paint to the RIGHT of \
             the parent (Deep-One / Deep-Two rows). If flat BG, the overlay \
             descent did not paint the cascaded child popup subtree."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (b) DROPDOWN — production mechanism-C open: a primary click on the closed
// trigger mounts the option-list popup; the options must rasterize BELOW the
// trigger.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_dropdown_open_paints_options_below_trigger() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 320.0,
            height: 240.0,
        };
        let selected = Signal::new(0i32);
        // Hosted in a column so the trigger takes its INTRINSIC height (the
        // production shape) instead of the bare-root fill-the-viewport
        // artifact, which would anchor the option list at the window edge.
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column().child(
                    dropdown(selected)
                        .option(0, "Alpha")
                        .option(1, "Bravo")
                        .option(2, "Charlie"),
                ),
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

        // Fixed point inside the closed trigger chrome (the
        // behav_p62_dropdown_behavioral click idiom: the trigger paints at
        // the widget's top-left with its intrinsic field height).
        let click = Point::new(24.0, 16.0);
        let (w, _h) = harness.physical_size();
        let pre = harness.framebuffer_rgba();

        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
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
        assert_eq!(
            popup_depth(&harness),
            1,
            "dropdown sweep: trigger click must mount the option-list popup \
             (mechanism C, ctx.mount_popup)."
        );

        let popup = topmost_popup_rect(&harness, WINDOW);
        let post = harness.framebuffer_rgba();
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/dropdown_open")
            .expect("scenario dump");

        // The option-list popup's committed rect must carry fresh ink.
        let changed = changed_in_region(
            &pre,
            &post,
            w,
            popup.origin.x as u32,
            popup.origin.y as u32,
            (popup.origin.x + popup.size.width) as u32,
            (popup.origin.y + popup.size.height) as u32,
            4,
        );
        assert!(
            changed > 200,
            "dropdown sweep: opening the dropdown must rasterize its option \
             rows inside the popup's committed rect {popup:?}; only {changed} \
             pixels changed. A mounted-but-unpainted popup means the overlay \
             descent skipped the option-list subtree."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (c) COMMAND PALETTE — the window-centered palette popup paints its search
// field + result rows over the BG.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_command_palette_centered_paints() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        // Card CP-command-palette-embed-textfield: the palette embeds a real
        // `TextField` that allocates its `Caret` from the text-model registry at
        // `insert_dyn` — install the factory before `push_popup` drains it.
        openapp_text::caret::install_default_text_model_registry_factory();
        const WINDOW: Size = Size {
            width: 480.0,
            height: 360.0,
        };
        let app = WidgetApp::new_once(|| WidgetApp::root(BgLeaf));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let visible = Signal::new(true);
        let palette: CommandPalette<String> =
            CommandPalette::new(visible).items(Signal::new(vec![
                "Open File".to_string(),
                "Close Tab".to_string(),
                "Run Task".to_string(),
            ]));
        let popup = palette.__into_popup_for_test();
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "palette sweep: the palette popup must be on the runtime stack."
        );

        // The palette is window-centered: a generous central band must carry
        // non-BG ink (panel chrome + search field + result rows).
        let painted = harness.region_has_non_background_pixel(
            (WINDOW.width * 0.25) as u32,
            (WINDOW.height * 0.15) as u32,
            (WINDOW.width * 0.75) as u32,
            (WINDOW.height * 0.85) as u32,
            BG,
            8,
        );
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/command_palette")
            .expect("scenario dump");
        assert!(
            painted,
            "palette sweep: the centered CommandPalette popup must rasterize \
             its panel in the central window band — found only flat BG."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (d) COLOR WELL — clicking the swatch opens the Popup<ColorPicker> panel;
// the panel (SV field / hue strip / chrome) must rasterize.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_color_well_click_opens_picker_panel() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 400.0,
            height: 400.0,
        };
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        // Column-hosted so the swatch takes its intrinsic (compact) size.
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(color_well(color))));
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

        // Swatch center from the well's cached trigger bounds (g9 idiom).
        let click = {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = runtime.root().expect("root set");
            let arena_ref = runtime.arena();
            let mut kids = Vec::new();
            arena_ref
                .get(root)
                .expect("root present")
                .children(&mut kids);
            let well_id = *kids.first().expect("column hosts the ColorWell");
            let well = (arena_ref.get(well_id).expect("well present") as &dyn Any)
                .downcast_ref::<ColorWell>()
                .expect("column child is a ColorWell");
            let r = well
                .trigger_bounds_for_test()
                .expect("swatch trigger_bounds populated after paint");
            Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            )
        };
        let (w, h) = harness.physical_size();
        let pre = harness.framebuffer_rgba();

        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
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
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "color-well sweep: swatch click must mount the ColorPicker popup."
        );

        let post = harness.framebuffer_rgba();
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/color_well_picker")
            .expect("scenario dump");

        let changed = changed_in_region(&pre, &post, w, 0, 0, w, h, 4);
        assert!(
            changed > 1000,
            "color-well sweep: opening the picker panel must rasterize the \
             SV field + hue strip + panel chrome (thousands of pixels); only \
             {changed} pixels changed frame-over-frame."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (e) DATE PICKER — clicking the trigger opens the CalendarView popup; the
// calendar grid must rasterize below the trigger.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_date_picker_opens_calendar() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 360.0,
            height: 420.0,
        };
        let selected = Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1)));
        // Column-hosted so the trigger field takes its intrinsic height.
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().child(date_picker(selected).placeholder("Pick a date")))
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

        // Fixed point inside the trigger field (the closed DatePicker paints
        // its trigger chrome at the widget's top; the spec_red_p63 witness
        // clicks the same band).
        let click = Point::new(24.0, 16.0);
        let (w, _h) = harness.physical_size();
        let pre = harness.framebuffer_rgba();

        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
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
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "date-picker sweep: trigger click must mount the CalendarView popup."
        );

        let popup = topmost_popup_rect(&harness, WINDOW);
        let post = harness.framebuffer_rgba();
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/date_picker_calendar")
            .expect("scenario dump");

        // The calendar popup's committed rect must carry fresh ink.
        let changed = changed_in_region(
            &pre,
            &post,
            w,
            popup.origin.x as u32,
            popup.origin.y as u32,
            (popup.origin.x + popup.size.width) as u32,
            (popup.origin.y + popup.size.height) as u32,
            4,
        );
        assert!(
            changed > 500,
            "date-picker sweep: opening the picker must rasterize the calendar \
             grid inside the popup's committed rect {popup:?}; only {changed} \
             pixels changed. A mounted-but-unpainted calendar means the overlay \
             descent skipped the CalendarView subtree."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (f) TOOLBAR OVERFLOW — chevron click mounts the overflow Popup hosting a
// Column of Buttons. BONUS-FIX gate: pre-migration the composite Column's
// Button children were latently UNPAINTED through the inline forward; under
// the overlay descent they must rasterize below the toolbar.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn sweep_toolbar_overflow_popup_buttons_rasterize() {
    let _ = std::fs::create_dir_all(sweep_dir());

    common::on_main(move || {
        // Bare-root toolbar (the ap11_3 golden fixture shape): the root fills
        // the window, so the toolbar lays out at the NARROW window width and
        // the 7 single-char buttons genuinely overflow. (A column-hosted
        // toolbar takes its INTRINSIC ~288px width — no overflow, no chevron.)
        const WINDOW: Size = Size {
            width: 200.0,
            height: 260.0,
        };
        // Every child opts into the overflow popup via
        // `child_with_popup_builder` (the v23 fix2 contract: bare `.child()`
        // children are DOCUMENTED to be skipped by `open_overflow_popup`,
        // which would leave the popup Column empty).
        let app = WidgetApp::new_once(|| {
            let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
            for label in ["A", "B", "C", "D", "E", "F", "G"] {
                tb = tb.child_with_popup_builder(
                    button(label).variant(ButtonVariant::Toolbar),
                    move || Box::new(button(label).variant(ButtonVariant::Toolbar)),
                );
            }
            WidgetApp::root(tb)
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

        // The chevron sits at the toolbar's trailing edge, vertically centered
        // in its committed rect (the root toolbar fills the window).
        let bar = {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = runtime.root().expect("root set");
            harness
                .widget_bounds(root)
                .expect("toolbar bounds committed after warmup")
        };
        let (w, _h) = harness.physical_size();
        let pre = harness.framebuffer_rgba();

        let click = Point::new(
            bar.origin.x + bar.size.width - 16.0,
            bar.origin.y + bar.size.height * 0.5,
        );
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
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
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            popup_depth(&harness) >= 1,
            "toolbar sweep: chevron click at {click:?} (toolbar rect {bar:?}) \
             must mount the overflow popup (depth={}).",
            popup_depth(&harness)
        );

        let popup = topmost_popup_rect(&harness, WINDOW);
        let post = harness.framebuffer_rgba();
        openapp_widgets_testkit::dump(&mut harness, "framedumps/sweep/toolbar_overflow")
            .expect("scenario dump");

        // BONUS-FIX gate: the overflow Column's Buttons rasterize inside the
        // popup's committed rect (they were latently unpainted pre-migration).
        let changed = changed_in_region(
            &pre,
            &post,
            w,
            popup.origin.x as u32,
            popup.origin.y as u32,
            (popup.origin.x + popup.size.width) as u32,
            (popup.origin.y + popup.size.height) as u32,
            4,
        );
        eprintln!("[sweep/toolbar] popup rect={popup:?} changed={changed}");
        assert!(
            changed > 200,
            "toolbar sweep (BONUS-FIX gate): the overflow popup's Button column \
             must rasterize inside its committed rect {popup:?}; only {changed} \
             pixels changed. Pre-migration these buttons were latently \
             unpainted — a regression here reopens that bug."
        );
    });
}

// ────────────────────────────────────────────────────────────────────────────
// (g) G114 — the `None` "no colour" glyph + the panel's preset strip + "No
// colour" row, framedumped in LIGHT + DARK for the orchestrator to LOOK at.
// ────────────────────────────────────────────────────────────────────────────

/// Dump the closed `None` swatch (the empty-well "none" glyph) in one theme.
fn dump_none_swatch(theme: openapp_style::Theme, name: &'static str) {
    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 120.0,
            height: 80.0,
        };
        let color = Signal::new(None);
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(color_well(color))));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        harness.env().set_system_theme(theme);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!("framedumps/sweep/{}", name.trim_end_matches(".png")),
        )
        .expect("scenario dump");
    });
}

/// Dump the OPEN panel (preset strip + "No color" row + HSV panel) in one theme,
/// the well seeded `None` so the swatch also shows the "none" glyph.
fn dump_open_panel_with_presets(theme: openapp_style::Theme, name: &'static str) {
    common::on_main(move || {
        const WINDOW: Size = Size {
            width: 320.0,
            height: 420.0,
        };
        let color = Signal::new(None);
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().child(color_well(color).presets(vec![
                Color::rgb(0xFF, 0xF1, 0x76),
                Color::rgb(0xB6, 0xF3, 0xC0),
                Color::rgb(0xA6, 0xD8, 0xFF),
                Color::rgb(0xF6, 0xB0, 0xC4),
                Color::rgb(0xE0, 0x10, 0x30),
            ])))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        harness.env().set_system_theme(theme);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let click = {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = runtime.root().expect("root set");
            let arena_ref = runtime.arena();
            let mut kids = Vec::new();
            arena_ref
                .get(root)
                .expect("root present")
                .children(&mut kids);
            let well_id = *kids.first().expect("column hosts the ColorWell");
            let well = (arena_ref.get(well_id).expect("well present") as &dyn Any)
                .downcast_ref::<ColorWell>()
                .expect("column child is a ColorWell");
            let r = well
                .trigger_bounds_for_test()
                .expect("swatch trigger_bounds populated after paint");
            Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            )
        };
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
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
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "G114 framedump: the panel must open so the preset strip + none row \
             rasterize."
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!("framedumps/sweep/{}", name.trim_end_matches(".png")),
        )
        .expect("scenario dump");
    });
}

#[test]
fn sweep_g114_none_glyph_and_preset_strip_light_dark() {
    let _ = std::fs::create_dir_all(sweep_dir());
    dump_none_swatch(openapp_style::Theme::light(), "g114_none_swatch_light.png");
    dump_none_swatch(openapp_style::Theme::dark(), "g114_none_swatch_dark.png");
    dump_open_panel_with_presets(
        openapp_style::Theme::light(),
        "g114_panel_presets_light.png",
    );
    dump_open_panel_with_presets(openapp_style::Theme::dark(), "g114_panel_presets_dark.png");
}
