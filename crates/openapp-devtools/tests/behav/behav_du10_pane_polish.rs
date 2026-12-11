//! du-10 — **pane-polish + overflow**: the five visual defects the blessed
//! goldens showed, pinned as pixel / geometry INVARIANTS (which token paints
//! where, and which rects never intersect — never a derived pixel coordinate).
//!
//! OBSERVABLES (one arm per defect, each RED for the genuine downstream reason
//! before the card's mechanism lands, GREEN through it after):
//!
//!  * **V1 — chips must not paint over the pane title.** The kit's
//!    `header_with_actions` reserves the pane's action-strip width and ELIDES
//!    the title so its glyphs stop short of that zone: the rightmost
//!    `actions_width` px of the header band carry NO `TEXT_PRIMARY` glyph, and
//!    `pane_kit::header_title_extent(..) ≤ rect.max_x - actions_width`. One
//!    collision mechanism in the kit, not four hand-computed chip x's.
//!  * **V2 — rows elide to their rect.** `pane_kit::row` / `kv_row` measure and
//!    `elide_to_width` their text: the rightmost `ROW_RIGHT_PAD` px of the
//!    content rect carry no glyph, and the production `elide_to_width` returns
//!    an ellipsis-terminated string for an over-wide input.
//!  * **V3 — no pane overflows the window, and the trailing pane fills it.** In
//!    ALL FIVE workspaces at 1000×650 AND 600×400 every mounted pane's `max_x`
//!    ≤ the window content `max_x` and `max_y` ≤ its `max_y`, and some pane
//!    reaches within 8 px of each edge (it fills without overflowing).
//!  * **V4 — the five rail icons are real, ≥12-px glyphs, pairwise distinct.**
//!    Each rail row's 16 px icon rect carries ≥ 12 glyph pixels at BOTH rail
//!    widths, and the five icons' shape signatures are pairwise different (no
//!    two rows paint the same blank square).
//!  * **V5 — the Signal Graph body is legible.** Every painted node's fill
//!    pixel is the `SURFACE_ELEVATED` token (not the old pale near-white wash),
//!    the token label/fill pair clears WCAG AA from the rendered pixels, and no
//!    two node rects intersect (labels ride inside non-overlapping chips).
//!  * **(f) migration** — the four newly-migrated panes (EventLog, DirtyDiff,
//!    RepaintChain, FrameFlameGraph) each paint a `SURFACE_ELEVATED` header band
//!    with an AA-clearing title (du-02's migration invariant).
//!  * **(g) dumps** — all five workspaces at both sizes to
//!    `OPENAPP_DUMP_DIR/devtools/du-10/` (the one dump policy), looked at and described in the maker's
//!    result.
//!
//! AP#18: reverting V1's collision elision, V2's row elision, the V3 split
//! geometry fix, the V4 glyph paint, or the V5 token swap — keeping this witness
//! — re-REDs the matching arm at its genuine assertion.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::any::Any;

use openapp_devtools::{
    devtools_palette as dp, install_devtools_with, pane_kit, DevToolsConfig, DevToolsRoot,
    SignalGraphPaneWidget,
};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};

use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, WidgetApp, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Shell geometry (mirrors window_widget.rs; the contrast/probe zones LOCATE
// text, the INVARIANT pinned is the token / the disjointness, never a rect) ──
const OUTER_PADDING: f32 = 6.0;
const STATUS_HEIGHT: f32 = 24.0;
const RAIL_ROW_H: f32 = 40.0;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

const WCAG_AA: f64 = 4.5;
const TOL: u8 = 6;

/// Every leaf pane type name that paints a card in some workspace — the V3
/// overflow audit checks all of them wherever they are mounted.
const PANE_TYPES: &[&str] = &[
    "FrameFlameGraphPane",
    "FramePane",
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
    "SignalGraphPaneWidget",
    "HitTestPaneWidget",
    "HitTestReplayPaneWidget",
    "EventLogPane",
    "RecordReplayToolbar",
    "EnvironmentPane",
    "FaultPane",
    "ShortcutPane",
    "AxTreePane",
    "AxInspectorPane",
];

// ─── Raster render of the kit helpers (du-02's harness) ─────────────────────

struct Placeholder;
impl openapp_widget::Renderable for Placeholder {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for Placeholder {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Placeholder"
    }
}

struct Frame {
    w: u32,
    px: Vec<u8>,
}
impl Frame {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }
}

/// Render `f` into a `w×h` raster surface pre-cleared to `clear`, returning the
/// read-back rgba frame. The kit reads its own `dp` tokens (not `ctx.theme`).
fn render(w: i32, h: i32, clear: Color, f: impl FnOnce(&mut PaintCtx<'_>)) -> Frame {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface.canvas().clear(skia_safe::Color::from_argb(
        clear.a(),
        clear.r(),
        clear.g(),
        clear.b(),
    ));
    let mut painter = build_test_painter(surface);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(Placeholder));
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::root_default(),
            1.0,
            widget_id,
            &arena,
        );
        f(&mut ctx);
    }
    let mut surface = drain_test_painter(painter).expect("surface");
    let width = surface.width() as u32;
    let height = surface.height() as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let _ = height;
    Frame { w: width, px: rgba }
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    (i32::from(a) - i32::from(b)).abs() <= i32::from(tol)
}
fn is_color(px: [u8; 4], c: Color, tol: u8) -> bool {
    within(px[0], c.r(), tol) && within(px[1], c.g(), tol) && within(px[2], c.b(), tol)
}
fn lum(px: [u8; 4]) -> u32 {
    u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])
}
/// WCAG contrast between two straight-rgb pixels (alpha ignored — surfaces are
/// opaque), via the style crate's ratio over `Color`.
fn px_contrast(a: [u8; 4], b: [u8; 4]) -> f64 {
    (Color::rgb(a[0], a[1], a[2])).contrast_against(Color::rgb(b[0], b[1], b[2]))
}

// ─── Live DevToolsRoot mount (seam recipe) ──────────────────────────────────

fn mount(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_widget::clear_devtools_window_predicate();
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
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

fn cmd_alt(digit: &str) -> (Key, Modifiers) {
    (
        Key::Character(digit.to_string()),
        Modifiers::NONE
            .with_cmd(true)
            .with_alt(true)
            .with_accelerator(true),
    )
}

fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(root));
    let _ = h.tick();
}

/// Select workspace `digit` (Cmd+Alt+digit) and settle geometry.
fn select_workspace(h: &mut HeadlessHarness<WidgetApp>, digit: &str) {
    focus_root(h);
    let (k, m) = cmd_alt(digit);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: m,
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The window content rect (right of the rail is not carved here — this is the
/// whole card region: `[OUTER_PADDING, size-OUTER_PADDING]` on both axes below
/// the status bar). The pane audit uses only its right/bottom edges.
fn content_max(size: Size) -> (f32, f32) {
    (size.width - OUTER_PADDING, size.height - OUTER_PADDING)
}

/// Bounds of every mounted pane (by the `PANE_TYPES` set) in `WidgetId → Rect`.
fn pane_bounds(h: &HeadlessHarness<WidgetApp>) -> Vec<(String, Rect)> {
    let bounds: std::collections::HashMap<WidgetId, Rect> =
        h.annotations().bounds.into_iter().collect();
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut out = Vec::new();
    for &ty in PANE_TYPES {
        for id in rt.find(openapp_platform::query::Query::type_name(ty)) {
            if let Some(r) = bounds.get(&id) {
                out.push((ty.to_string(), *r));
            }
        }
    }
    out
}

fn rails_active_first() -> &'static str {
    "1"
}

fn rects_intersect<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

// ════════════════════════════════════════════════════════════════════════
//  (a) V1 — the header collision rule keeps the title clear of the actions
// ════════════════════════════════════════════════════════════════════════

#[test]
fn v1_header_actions_never_overlap_title() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let _ = install_devtools_with(DevToolsConfig::default());

        // The exact long title the FrameFlameGraph pane carries (the golden
        // showed the FPS chip painting straight through it).
        let title = "Frame Flame Graph — 60 frames in window; 16.6ms budget reference";
        let actions_width = 150.0_f32;
        let (w, h) = (420, 40);
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(4.0, 4.0),
            size: Size {
                width: w as f32 - 8.0,
                height: pane_kit::HEADER_HEIGHT,
            },
        };
        let frame = render(w, h, dp::SURFACE_ELEVATED, |ctx| {
            pane_kit::header_with_actions(ctx, rect, title, None, actions_width);
        });

        // Geometry invariant: the (elided) title stops left of the actions zone.
        let actions_left = rect.origin.x + rect.size.width - actions_width;
        let extent = pane_kit::header_title_extent(rect, title, actions_width);
        assert!(
            extent <= actions_left + 0.5,
            "[du-10 V1] header_title_extent {extent:.1} must be ≤ the actions-zone left \
             edge {actions_left:.1} (the collision rule elides the title; the chip cannot \
             paint over it)"
        );

        // Pixel invariant: the actions zone carries NO TEXT_PRIMARY glyph (the
        // title was elided away from it). Scan the band interior, skipping the
        // bottom hairline row.
        let band_top = rect.origin.y as u32 + 1;
        let band_bot = (rect.origin.y + rect.size.height) as u32 - 2;
        let zone_x0 = (actions_left + 2.0) as u32;
        let zone_x1 = (rect.origin.x + rect.size.width - 2.0) as u32;
        let mut glyph_px_in_zone = 0u32;
        for y in band_top..band_bot {
            for x in zone_x0..zone_x1 {
                if is_color(frame.at(x, y), dp::TEXT_PRIMARY, TOL) {
                    glyph_px_in_zone += 1;
                }
            }
        }
        assert!(
            glyph_px_in_zone <= 4,
            "[du-10 V1] the header's reserved actions zone must carry no title glyph \
             (got {glyph_px_in_zone} TEXT_PRIMARY px) — the un-elided title still runs under \
             the chip"
        );

        // Sanity: the title IS drawn (its leading glyphs light the left of the band).
        let mut glyph_px_left = 0u32;
        for y in band_top..band_bot {
            for x in (rect.origin.x as u32 + 2)..(rect.origin.x as u32 + 90) {
                if is_color(frame.at(x, y), dp::TEXT_PRIMARY, TOL) {
                    glyph_px_left += 1;
                }
            }
        }
        assert!(
            glyph_px_left >= 12,
            "[du-10 V1] the title must still render at the band's left (got {glyph_px_left} \
             TEXT_PRIMARY px) — the collision rule elides, it does not blank the title"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (b) V2 — kit rows / kv rows elide to their rect
// ════════════════════════════════════════════════════════════════════════

#[test]
fn v2_row_and_kv_row_elide_to_rect() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let _ = install_devtools_with(DevToolsConfig::default());

        let long = "[937250] kind=Event name=signal::set {file=crates/openapp-devtools/src/inner/panes_widget/scroll_rows.rs:272} Size { width: 0.0, height: 0.0 }";
        let (w, h) = (300, 24);
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(4.0, 1.0),
            size: Size {
                width: w as f32 - 8.0,
                height: pane_kit::ROW_HEIGHT,
            },
        };
        let frame = render(w, h, dp::SURFACE, |ctx| {
            pane_kit::row(ctx, rect, long, pane_kit::RowState::default());
        });

        // Rightmost ROW_RIGHT_PAD-ish (probe the last 6) px carry no glyph.
        let x1 = (rect.origin.x + rect.size.width) as u32;
        let x0 = x1 - 6;
        let y0 = rect.origin.y as u32 + 1;
        let y1 = (rect.origin.y + rect.size.height) as u32 - 1;
        for y in y0..y1 {
            for x in x0..x1 {
                assert!(
                    is_color(frame.at(x, y), dp::SURFACE, TOL),
                    "[du-10 V2] row content's rightmost 6 px must be clear card fill (no \
                     glyph) — the row ran off the card; px ({x},{y}) = {:?}",
                    frame.at(x, y)
                );
            }
        }

        // The production elide helper truncates + marks with an ellipsis.
        let avail = rect.size.width - pane_kit::INSET - pane_kit::ROW_RIGHT_PAD;
        let shown = pane_kit::elide_to_width(long, 13.0, avail);
        assert!(
            shown.ends_with('…'),
            "[du-10 V2] elide_to_width must end an over-wide value with the ellipsis \
             sentinel; got {shown:?}"
        );

        // kv_row value column: a very long value elides + leaves the right clear.
        let long_val = "Size { width: 1234.5, height: 6789.0 } @ crates/openapp/src/very/long/path/name.rs:4096";
        let frame2 = render(w, h, dp::SURFACE, |ctx| {
            pane_kit::kv_row(ctx, rect, "value", long_val);
        });
        for y in y0..y1 {
            for x in x0..x1 {
                assert!(
                    is_color(frame2.at(x, y), dp::SURFACE, TOL),
                    "[du-10 V2] kv_row VALUE column's rightmost 6 px must be clear card fill \
                     (no glyph); px ({x},{y}) = {:?}",
                    frame2.at(x, y)
                );
            }
        }
        let val_avail = rect.size.width - 130.0 - pane_kit::ROW_RIGHT_PAD;
        assert!(
            pane_kit::elide_to_width(long_val, 13.0, val_avail).ends_with('…'),
            "[du-10 V2] kv_row's value must elide with an ellipsis when wider than its column"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (c) V3 — no pane overflows the window; the trailing pane fills it
// ════════════════════════════════════════════════════════════════════════

fn assert_no_overflow_and_fills(size: Size, label: &str) {
    let mut h = mount(size);
    for digit in ["1", "2", "3", "4", "5"] {
        select_workspace(&mut h, digit);
        let (cmx, cmy) = content_max(size);
        let panes = pane_bounds(&h);
        assert!(
            !panes.is_empty(),
            "[du-10 V3] {label} workspace {digit}: expected mounted panes, found none"
        );
        let mut max_right = f32::MIN;
        let mut max_bottom = f32::MIN;
        for (ty, r) in &panes {
            let rx = r.origin.x + r.size.width;
            let ry = r.origin.y + r.size.height;
            assert!(
                rx <= cmx + 0.75,
                "[du-10 V3] {label} ws{digit}: pane {ty} right edge {rx:.1} overflows the \
                 window content edge {cmx:.1} (panes wider than the workspace)"
            );
            assert!(
                ry <= cmy + 0.75,
                "[du-10 V3] {label} ws{digit}: pane {ty} bottom edge {ry:.1} overflows the \
                 window content bottom {cmy:.1}"
            );
            max_right = max_right.max(rx);
            max_bottom = max_bottom.max(ry);
        }
        assert!(
            max_right >= cmx - 8.0,
            "[du-10 V3] {label} ws{digit}: the trailing pane must FILL to within 8 px of the \
             content right edge {cmx:.1}; the furthest reached {max_right:.1}"
        );
        assert!(
            max_bottom >= cmy - 8.0,
            "[du-10 V3] {label} ws{digit}: a pane must fill to within 8 px of the content \
             bottom {cmy:.1}; the furthest reached {max_bottom:.1}"
        );
    }
}

#[test]
fn v3_panes_never_overflow_wide() {
    on_main(|| assert_no_overflow_and_fills(WIN_WIDE, "1000x650"));
}

#[test]
fn v3_panes_never_overflow_small() {
    on_main(|| assert_no_overflow_and_fills(WIN_SMALL, "600x400"));
}

// ════════════════════════════════════════════════════════════════════════
//  (d) V4 — five real, distinct rail glyphs at both rail widths
// ════════════════════════════════════════════════════════════════════════

/// The 16 px icon rect of rail row `i` (mirrors `window_widget::paint_rail`:
/// icon at row.x+14, y+(40-16)/2, 16×16). Independent of rail width (the icon
/// hugs the rail's left).
fn icon_rect(i: usize) -> openapp_geo::space::Rect {
    let x = OUTER_PADDING + 14.0;
    let y = OUTER_PADDING + STATUS_HEIGHT + (i as f32) * RAIL_ROW_H + (RAIL_ROW_H - 16.0) * 0.5;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: 16.0,
            height: 16.0,
        },
    }
}

/// Glyph-occupancy signature of an icon rect: for each of 16 columns, the count
/// of pixels that differ (glyph) from the rect's top-left-corner background.
/// SHAPE-based, so it is robust to the active row's wash / colour and isolates
/// the drawn mark. Returns (total glyph px, per-column profile).
fn glyph_signature(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> (u32, Vec<u32>) {
    let bg = h.pixel_at_logical(r.origin.x + 0.5, r.origin.y + 0.5);
    let mut total = 0u32;
    let mut cols = vec![0u32; 16];
    for cx in 0..16u32 {
        for cy in 0..16u32 {
            let px = h.pixel_at_logical(r.origin.x + cx as f32 + 0.5, r.origin.y + cy as f32 + 0.5);
            if !is_color(px, Color::rgb(bg[0], bg[1], bg[2]), 24) {
                total += 1;
                cols[cx as usize] += 1;
            }
        }
    }
    (total, cols)
}

fn assert_rail_glyphs(size: Size, label: &str) {
    let mut h = mount(size);
    select_workspace(&mut h, rails_active_first());
    let mut sigs: Vec<Vec<u32>> = Vec::new();
    for i in 0..5usize {
        let r = icon_rect(i);
        let (total, cols) = glyph_signature(&mut h, r);
        assert!(
            total >= 12,
            "[du-10 V4] {label}: rail icon {i} must carry ≥12 glyph px (a real group mark, \
             not a blank square); got {total}"
        );
        sigs.push(cols);
    }
    for a in 0..sigs.len() {
        for b in (a + 1)..sigs.len() {
            assert_ne!(
                sigs[a], sigs[b],
                "[du-10 V4] {label}: rail icons {a} and {b} paint the SAME shape — the five \
                 group glyphs must be pairwise distinct"
            );
        }
    }
}

#[test]
fn v4_rail_icons_real_and_distinct_wide() {
    on_main(|| assert_rail_glyphs(WIN_WIDE, "1000x650"));
}

#[test]
fn v4_rail_icons_real_and_distinct_small() {
    on_main(|| assert_rail_glyphs(WIN_SMALL, "600x400"));
}

// ════════════════════════════════════════════════════════════════════════
//  (e) V5 — the Signal Graph body is legible
// ════════════════════════════════════════════════════════════════════════

#[test]
fn v5_signal_graph_nodes_legible_and_disjoint() {
    on_main(|| {
        // Token invariant: the fix's fill/label pair clears AA (the rendered
        // label rides on this exact fill, proven below).
        assert!(
            (dp::TEXT_PRIMARY).contrast_against(dp::SURFACE_ELEVATED) >= WCAG_AA,
            "[du-10 V5] the node label/fill token pair must clear WCAG AA"
        );

        // Every pixel/contrast/overlap pin runs over four real subject readers.
        let mut h = common::devtools_with_signal_readers(WIN_WIDE, 4);
        select_workspace(&mut h, "2"); // Signals
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name(
                "SignalGraphPaneWidget",
            ))
            .first()
            .expect("du-10 V5: the Signals workspace mounts a SignalGraphPaneWidget");
        let (nodes, viewport) = {
            let arena = rt.arena();
            let pane = (arena.get(id).expect("pane id resolves") as &dyn Any)
                .downcast_ref::<SignalGraphPaneWidget>()
                .expect("the Signals pane IS a SignalGraphPaneWidget");
            (pane.painted_nodes(), pane.painted_viewport())
        };
        assert!(
            !nodes.is_empty(),
            "[du-10 V5] the self-inspecting Signals workspace must paint graph nodes"
        );

        openapp_widgets_testkit::dump(&mut h, "testkit-cluster-evidence/w706-graph-contrast")
            .expect("scenario dump");
        // Every node's fill is SURFACE_ELEVATED (not the old pale wash), and its
        // rendered label clears AA against that fill. Scan EVERY interior pixel
        // (the rects are small) so the darkest is the solid fill and the
        // brightest is a SOLID label glyph — sampling a coarse grid can land on
        // an anti-aliased glyph EDGE (a dimmer partial) and under-report the
        // real token contrast.
        // Inset past the 4px corner radius so the scan stays on the FILLED chip
        // (the rounded corners let the pane SURFACE show through).
        const CORNER_INSET: f32 = 5.0;
        let mut visible_nodes = 0;
        for n in &nodes {
            let r = n.rect;
            // Offscreen records are scrollable content, not pixels in this frame.
            if r.origin.y < viewport.origin.y
                || r.origin.y + r.size.height > viewport.origin.y + viewport.size.height
            {
                continue;
            }
            visible_nodes += 1;
            if r.size.width < 2.0 * CORNER_INSET + 6.0 || r.size.height < 2.0 * CORNER_INSET + 4.0 {
                continue; // too small to sample the filled interior reliably
            }
            let x0 = (r.origin.x + CORNER_INSET).ceil() as i32;
            let x1 = (r.origin.x + r.size.width - CORNER_INSET).floor() as i32;
            let y0 = (r.origin.y + CORNER_INSET).ceil() as i32;
            let y1 = (r.origin.y + r.size.height - CORNER_INSET).floor() as i32;
            let mut darkest = [255u8; 4];
            let mut brightest = [0u8; 4];
            for py in y0..y1 {
                for px_x in x0..x1 {
                    let px = h.pixel_at_logical(px_x as f32 + 0.5, py as f32 + 0.5);
                    if lum(px) < lum(darkest) {
                        darkest = px;
                    }
                    if lum(px) > lum(brightest) {
                        brightest = px;
                    }
                }
            }
            assert!(
                is_color(darkest, dp::SURFACE_ELEVATED, TOL),
                "[du-10 V5] node {} fill must be SURFACE_ELEVATED (not the pale near-white \
                 default); darkest interior px = {darkest:?}",
                n.signal_id
            );
            // A chip narrower than the pane's label box shows no label; its
            // fill is checked above.
            if r.size.width < openapp_devtools::signal_graph_label_box_min_width_for_test() {
                continue;
            }
            assert!(
                px_contrast(brightest, darkest) >= WCAG_AA,
                "[du-10 V5] node {} label must clear WCAG AA against its fill from the \
                 pixels; got {:.2}:1 (brightest {brightest:?} / fill {darkest:?}) rect={r:?} label={:?}",
                n.signal_id,
                px_contrast(brightest, darkest),n.label
            );
        }

        assert!(visible_nodes > 0, "must probe real visible node pixels");

        // No two node rects intersect (labels ride inside disjoint chips).
        for a in 0..nodes.len() {
            for b in (a + 1)..nodes.len() {
                assert!(
                    !rects_intersect(nodes[a].rect, nodes[b].rect),
                    "[du-10 V5] nodes {} and {} rects intersect — the graph layout stacks \
                     overlapping node chips (labels paint on top of one another)",
                    nodes[a].signal_id,
                    nodes[b].signal_id
                );
            }
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (f) migration — the four migrated panes paint a SURFACE_ELEVATED header
// ════════════════════════════════════════════════════════════════════════

/// Sample a pane's header band just left of the title glyph, and assert the band
/// fill = SURFACE_ELEVATED with an AA-clearing title glyph in the title zone.
fn assert_migrated_header(h: &mut HeadlessHarness<WidgetApp>, ty: &str) {
    let bounds: std::collections::HashMap<WidgetId, Rect> =
        h.annotations().bounds.into_iter().collect();
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(ty))
        .first()
        .unwrap_or_else(|| panic!("du-10 (f): pane {ty} must be mounted"));
    let r = *bounds.get(&id).expect("pane bounds");
    // Header band: card margin 4 in, then the kit's 28px band.
    let band_x = r.origin.x + 4.0;
    let band_y = r.origin.y + 4.0;
    // Fill sample: left of the title glyph (x = band_x + 3), mid-band.
    let fill = h.pixel_at_logical(band_x + 3.0, band_y + 14.0);
    assert!(
        is_color(fill, dp::SURFACE_ELEVATED, TOL),
        "[du-10 (f)] pane {ty} must paint a SURFACE_ELEVATED header band (migrated onto \
         pane_kit::header); band fill px = {fill:?}"
    );
    // Title glyph contrast in the title zone.
    let mut brightest = [0u8; 4];
    for gx in 0..150u32 {
        for gy in 0..20u32 {
            let px = h.pixel_at_logical(band_x + 10.0 + gx as f32, band_y + 4.0 + gy as f32);
            if lum(px) > lum(brightest) {
                brightest = px;
            }
        }
    }
    assert!(
        px_contrast(brightest, fill) >= WCAG_AA,
        "[du-10 (f)] pane {ty} title must clear WCAG AA against the header band; got \
         {:.2}:1",
        px_contrast(brightest, fill)
    );
}

#[test]
fn f_migrated_panes_paint_header_band() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        // Performance (default) hosts DirtyDiff, RepaintChain, FrameFlameGraph.
        select_workspace(&mut h, "1");
        for ty in [
            "DirtyDiffPaneWidget",
            "RepaintChainPaneWidget",
            "FrameFlameGraphPane",
        ] {
            assert_migrated_header(&mut h, ty);
        }
        // Input hosts EventLog.
        select_workspace(&mut h, "3");
        assert_migrated_header(&mut h, "EventLogPane");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (g) dumps — every workspace at both sizes, looked at by the maker
// ════════════════════════════════════════════════════════════════════════

#[test]
fn g_dump_all_workspaces() {
    on_main(|| {
        for (size, tag) in [(WIN_WIDE, "1000x650"), (WIN_SMALL, "600x400")] {
            let mut h = mount(size);
            for (name, digit) in [
                ("performance", "1"),
                ("signals", "2"),
                ("input", "3"),
                ("environment", "4"),
                ("accessibility", "5"),
            ] {
                select_workspace(&mut h, digit);
                openapp_widgets_testkit::dump(&mut h, &format!("devtools/du-10/{name}_{tag}"))
                    .expect("scenario dump");
            }
        }
    });
}
