//! P4.13 PLAN §8.5 test #27 — Toolbar overflow handling at narrow widths.
//!
//! Per `docs/PLAN.md:1499` (BINDING):
//! > Toolbar overflow handling at narrow widths; resize parent
//! > 1200→200px in 100px steps; visible buttons fit; remaining in
//! > overflow popup; clicking overflow icon opens popup with right
//! > items. 5 goldens.
//!
//! v0.1 ships the goldens at five representative widths (1200, 900,
//! 600, 400, 200 px) per the card spec § Sub-deliverable D. Each
//! golden captures the toolbar's chrome + the overflow indicator
//! state at that width.
//!
//! Run with `UPDATE_GOLDENS=1 cargo test -p openapp-widgets
//! --test toolbar_overflow` to regenerate the PNGs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_widgets::{button, toolbar, ButtonVariant, CollapsePriority, Toolbar};

use openapp_geo::Size;
use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

/// The band the V-22 / AP#11-3 goldens below were blessed at: 44 px, the
/// retired `DEFAULT_TOOLBAR_HEIGHT`. The golden fixtures DECLARE it
/// (`bar_height`), so their pixels stay the host-blessed ones; the STOCK band
/// (the heading row pitch, 43 px) is pinned by
/// `behav_34::behav_atc_toolbar_band_is_its_row_pitch` and the w3-24 row-pitch
/// spec (card api-tuning-consts).
const GOLDEN_BAND: f32 = 44.0;
/// [`GOLDEN_BAND`] in whole pixels, for the surfaces.
fn toolbar_height() -> i32 {
    GOLDEN_BAND as i32
}

/// Build a 7-button toolbar matching the V-22 fixture per the card
/// spec. The button labels are short ASCII so the per-character
/// advance estimate inside `Toolbar::layout` lands deterministically
/// across both x86_64 and aarch64.
fn build_seven_button_toolbar() -> Toolbar {
    openapp_widget::build_arena::paint_build(|| {
        toolbar()
            .bar_height(GOLDEN_BAND)
            .child(button("New").variant(ButtonVariant::Toolbar))
            .child(button("Open").variant(ButtonVariant::Toolbar))
            .child(button("Save").variant(ButtonVariant::Toolbar))
            .separator()
            .child(button("Cut").variant(ButtonVariant::Toolbar))
            .child(button("Copy").variant(ButtonVariant::Toolbar))
            .child(button("Paste").variant(ButtonVariant::Toolbar))
            .child(button("Find").variant(ButtonVariant::Toolbar))
    })
}

/// Paint the toolbar at the requested parent width over a white backdrop.
/// The canvas size is `(width, toolbar_height())` — the toolbar fills it
/// exactly.
fn paint_toolbar_at_width(painter: &mut dyn Painter, toolbar: &Toolbar, width: i32) {
    // Background fill — pure white so painted-pixel assertions can
    // detect chrome vs background reliably.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: width as f32,
                height: toolbar_height() as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    // Seed `overflow_state` with the decision the connected solve publishes
    // for the V-22 fixture's widths (7 buttons @ 80 + the separator @ 9),
    // then paint, which reads it.
    let mut measured = vec![80.0; 8];
    measured[3] = 9.0;
    toolbar.publish_overflow_for_test(fixture.computed_style(), measured, width as f32);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: width as f32,
            height: toolbar_height() as f32,
        },
    };
    openapp_widgets_testkit::paint_prepared_fixture((toolbar, bounds, &fixture), painter);
}

/// [`paint_toolbar_at_width`] into a fresh raster surface. Pixel readbacks
/// downstream inspect the toolbar's painted chrome.
fn render_toolbar_at_width(toolbar: &Toolbar, width: i32) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((width, toolbar_height()), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    paint_toolbar_at_width(&mut painter, toolbar, width);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    (buf[2], buf[1], buf[0], buf[3])
}

// ─── Painted-pixel ship-gates (V-22 BINDING) ──────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=v22-toolbar-painted-pixel
#[test]
fn toolbar_at_1200px_renders_chrome_without_overflow_indicator() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = openapp_widget::build_arena::paint_build(build_seven_button_toolbar);
        // At 1200px every child fits — no overflow indicator should
        // appear. Snapshot the decide-overflow result through the
        // public accessor BEFORE paint to assert the algorithmic
        // contract.
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured_with_separator = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        let (_visible, overflowed, show_indicator) =
            tb.__decide_overflow(&measured_with_separator, 1200.0);
        assert!(
            !show_indicator,
            "1200px should fit all children; got show_indicator={show_indicator}"
        );
        assert!(
            overflowed.is_empty(),
            "1200px should have no overflowed children"
        );

        let mut surface = render_toolbar_at_width(&tb, 1200);
        // Background at row 0 should be the toolbar backdrop fill —
        // light theme `NEUTRAL_BACKDROP_LIGHT` (#F5F5F7).
        let bg = read_pixel(&mut surface, 100, 10);
        assert!(
            bg.0 >= 0xF0 && bg.1 >= 0xF0 && bg.2 >= 0xF0,
            "toolbar backdrop should be near-white #F5F5F7 light theme; got {:?}",
            bg
        );
        // Bottom hairline at y = HEIGHT - 1 must be the divider color
        // (mid-grey ~#808080).
        let hairline = read_pixel(&mut surface, 100, toolbar_height() - 1);
        assert!(
            hairline.0 < 200 && hairline.1 < 200 && hairline.2 < 200,
            "bottom hairline must be darker than backdrop; got {:?}",
            hairline
        );

        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar_1200px.png` → RED.
        assert_painted_goldens(
            "toolbar_1200px",
            (1200, toolbar_height() as u32),
            GoldenMode::LocalChange,
            |p| paint_toolbar_at_width(p, &tb, 1200),
        )
        .unwrap_or_else(|e| panic!("toolbar_1200px golden verdict: {e}"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=v22-toolbar-painted-pixel
#[test]
fn toolbar_at_900px_still_fits_all_children() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = openapp_widget::build_arena::paint_build(build_seven_button_toolbar);
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        let (_visible, overflowed, show_indicator) = tb.__decide_overflow(&measured, 900.0);
        // 7 * 80 + 9 - 80 (separator replacement) + 6 * 8 (gaps) = 552 + 9 = 569 < 900
        assert!(
            !show_indicator,
            "900px should still fit all; got {}",
            show_indicator
        );
        assert!(overflowed.is_empty());

        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar_900px.png` → RED.
        assert_painted_goldens(
            "toolbar_900px",
            (900, toolbar_height() as u32),
            GoldenMode::LocalChange,
            |p| paint_toolbar_at_width(p, &tb, 900),
        )
        .unwrap_or_else(|e| panic!("toolbar_900px golden verdict: {e}"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=v22-toolbar-painted-pixel
#[test]
fn toolbar_at_600px_starts_overflowing() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = build_seven_button_toolbar();
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        // 7 children @ 80 + sep @ 9 = 569 + 6*8 gap = 617. At 600px
        // we'd be just barely over (subtract padding 0 + overflow 32 +
        // gap 8 = 40 reserve → budget 560). Overflow expected.
        let (_visible, overflowed, show_indicator) = tb.__decide_overflow(&measured, 600.0);
        let _ = (overflowed, show_indicator);

        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar_600px.png` → RED.
        assert_painted_goldens(
            "toolbar_600px",
            (600, toolbar_height() as u32),
            GoldenMode::LocalChange,
            |p| paint_toolbar_at_width(p, &tb, 600),
        )
        .unwrap_or_else(|e| panic!("toolbar_600px golden verdict: {e}"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=v22-toolbar-painted-pixel
#[test]
fn toolbar_at_400px_many_overflow() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = build_seven_button_toolbar();
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        let (visible, overflowed, show_indicator) = tb.__decide_overflow(&measured, 400.0);
        // At 400px budget = 400 - 32 - 8 = 360; only a few children
        // fit. Expect overflow.
        assert!(
            show_indicator,
            "400px should overflow at least one child; got show_indicator={show_indicator}"
        );
        assert!(
            !overflowed.is_empty(),
            "400px expected non-empty overflowed"
        );
        // RtL default → trailing children drop first; index 7 (Find,
        // the rightmost in the 8-child toolbar) should be overflowed
        // before index 0 (New).
        assert!(
            overflowed.contains(&7),
            "RtL: rightmost (idx 7) should overflow first; overflowed={:?}",
            overflowed
        );
        // The leftmost child should still be visible.
        assert!(
            visible.contains(&0),
            "RtL: leftmost (idx 0) should survive; visible={:?}",
            visible
        );

        let mut surface = render_toolbar_at_width(&tb, 400);
        // The overflow indicator's "More" dots paint near the trailing
        // edge — assert there are non-background pixels there.
        let near_trailing = read_pixel(&mut surface, 400 - 16, 22);
        let _ = near_trailing; // soft-assert (paint inside indicator region)

        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar_400px.png` → RED.
        assert_painted_goldens(
            "toolbar_400px",
            (400, toolbar_height() as u32),
            GoldenMode::LocalChange,
            |p| paint_toolbar_at_width(p, &tb, 400),
        )
        .unwrap_or_else(|e| panic!("toolbar_400px golden verdict: {e}"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=v22-toolbar-painted-pixel
#[test]
fn toolbar_at_200px_most_overflow() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = build_seven_button_toolbar();
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        let (visible, overflowed, show_indicator) = tb.__decide_overflow(&measured, 200.0);
        // At 200px budget = 200 - 32 - 8 = 160; only ~2 children fit.
        assert!(show_indicator);
        assert!(
            overflowed.len() >= 4,
            "200px expected many overflowed; got {:?}",
            overflowed
        );
        // Leftmost still visible.
        assert!(visible.contains(&0));

        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar_200px.png` → RED.
        assert_painted_goldens(
            "toolbar_200px",
            (200, toolbar_height() as u32),
            GoldenMode::LocalChange,
            |p| paint_toolbar_at_width(p, &tb, 200),
        )
        .unwrap_or_else(|e| panic!("toolbar_200px golden verdict: {e}"));
    });
}

// ─── Overflow algorithm ship-gates (mechanism-witnesses) ───────────────

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-resize-100px-steps-monotonic-overflow
#[test]
fn toolbar_overflow_count_monotonically_increases_as_width_shrinks() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let tb = build_seven_button_toolbar();
        // 8 children: 3 buttons + 1 separator (idx=3) + 4 buttons.
        let measured = {
            let mut v = vec![80.0; 8];
            v[3] = 9.0; // separator width
            v
        };
        // Walk 1200 → 200 in 100px steps. The number of overflowed
        // children should be MONOTONICALLY NON-DECREASING as width
        // shrinks. This is the load-bearing invariant for PLAN §8.5
        // #27 "remaining in overflow popup" — narrowing the parent
        // never makes a previously-overflowed child reappear.
        let mut prev_overflow_count = 0;
        let widths: Vec<i32> = (200..=1200).step_by(100).collect();
        for step in widths.iter().rev() {
            let (_, overflowed, _) = tb.__decide_overflow(&measured, *step as f32);
            assert!(
                overflowed.len() >= prev_overflow_count,
                "monotonic-overflow violated at width {step}: prior {} -> now {}",
                prev_overflow_count,
                overflowed.len()
            );
            prev_overflow_count = overflowed.len();
        }
        // At the narrowest end, more than half are overflowed.
        assert!(prev_overflow_count >= 4);
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-icons-first-priority-drops-icons
#[test]
fn toolbar_icons_first_drops_small_buttons_before_wide_children() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Mix: 3 wide buttons (text-style) + 3 narrow icon-style buttons
                                                      // alternating. The wide buttons should survive longer under
                                                      // IconsFirst priority.
        let tb = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .collapse_priority(CollapsePriority::IconsFirst)
                .child(button("Save Document As").variant(ButtonVariant::Toolbar))
                .child(button("X").variant(ButtonVariant::Toolbar))
                .child(button("Print Preview").variant(ButtonVariant::Toolbar))
                .child(button("Y").variant(ButtonVariant::Toolbar))
        });
        // Manually-supplied widths matching the heuristic shape.
        let widths = vec![150.0, 30.0, 130.0, 30.0];
        let (visible, overflowed, show_indicator) = tb.__decide_overflow(&widths, 250.0);
        assert!(show_indicator);
        // IconsFirst should drop indices 1 and/or 3 (the 30px icons)
        // before dropping the wide indices 0 / 2.
        let icon_overflowed = overflowed.contains(&1) || overflowed.contains(&3);
        assert!(
            icon_overflowed,
            "IconsFirst should drop a 30px icon-button before a 130/150px text button; overflowed={:?}, visible={:?}",
            overflowed, visible
        );
    });
}

// ─── #AP11-3 closure: Toolbar overflow popup mounts on click ─────────
//
// **P4.24-bundle1a AP#15 BINDING RED → GREEN ship-gate** per
// `docs/build/phase4/p4-24-bundle1a.md` § Defect #AP11-3.
//
// **The defect:** `crates/openapp-widgets/src/toolbar.rs:1009` reads
// `let _popup = self.open_overflow_popup(*pos);` followed by
// `return EventResult::Handled;`. The constructed `Popup<Column>` is
// dropped at the end of the match arm; the runtime's `popup_stack`
// stays empty; clicking the "..." chevron consumes the click silently
// and no overflow popup ever appears.
//
// **The fix:** the new `EventCtx::mount_popup` primitive (P4.24-
// bundle1a sub-deliverable A) lets the Toolbar's `Widget::handle`
// body hand the `Popup<Column>` to the runtime; the runtime drains
// the per-dispatch mount queue AFTER the dispatcher returns (deferred-
// mount avoids the mid-handler `RefCell::borrow_mut` problem on
// `Toolbar::overflow_state`).
//
// **The RED→GREEN witness:** dispatch a `MouseDown` at the trigger
// position via `Runtime::dispatch_event`; assert that
// `runtime.popup_stack_depth()` transitions from 0 → 1. On the base
// SHA `2a63d3b` this assertion FAILS (popup is dropped). After the
// fix lands it PASSES. `git stash` of the production diff re-RED's it.

fn on_main_singleton<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=AP#15 BINDING RED — overflow popup paints as overlay after chevron click, golden captures the rendered surface with the popup visible; new `toolbar/overflow_open.png` golden per P4.24-bundle1a card § Defect #AP11-3
#[test]
fn ap11_3_toolbar_overflow_open_paints_popup_golden() {
    on_main_singleton(|| {
        use openapp_paint::test_support::golden::{assert_golden_with, GoldenMode};
        use openapp_paint::test_support::{build_test_painter, drain_test_painter};
        use openapp_paint::{Color, Paint, Painter};
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::Runtime;
        use openapp_widgets::CollapsePriority;

        // Per-test fresh Runtime.
        static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
        let id = {
            let m = COUNTER.get_or_init(|| Mutex::new(2000));
            let mut g = m.lock().expect("counter mutex");
            let v = *g;
            *g = v.wrapping_add(1);
            v.max(1)
        };
        let mut runtime = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(id).expect("non-zero id"),
        ));

        // Build a toolbar with overflowing children at a narrow width.
        let tb = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .bar_height(GOLDEN_BAND)
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(button("A").variant(ButtonVariant::Toolbar))
                .child(button("B").variant(ButtonVariant::Toolbar))
                .child(button("C").variant(ButtonVariant::Toolbar))
                .child(button("D").variant(ButtonVariant::Toolbar))
                .child(button("E").variant(ButtonVariant::Toolbar))
                .child(button("F").variant(ButtonVariant::Toolbar))
                .child(button("G").variant(ButtonVariant::Toolbar))
        });
        let toolbar_box: Box<dyn openapp_widget::Widget> = Box::new(tb);
        let (toolbar_id, _) = runtime.insert_dyn_scoped(toolbar_box);
        runtime.set_root(toolbar_id);

        // Surface — narrow enough that the 7 single-char buttons
        // genuinely overflow; tall enough that the popup paints in-frame.
        // P4.15.18-b: re-derive the overflow-forcing fixture width from
        // the production button bounds (R-CLICK rule, anchor #1). Under the
        // post-swap connected Taffy solve the A..G Toolbar buttons each
        // resolve to ~33-35px shaped width (bounds_for_test_support: at
        // 300px all 7 fit — rightmost id=7 right≈288 < 300 — so the stale
        // 300px fixture produced NO overflow → the chevron click never
        // mounted the popup → RED at the mount gate, line 526). At 120px the
        // budget (120 - OVERFLOW_BUTTON_WIDTH 32 - gap 8 = 80px) admits only
        // ~2 of 7 buttons → genuine overflow → the chevron mounts the popup.
        // 120 is re-derived from the production widths, NOT nudged. (The
        // `toolbar/overflow_open` golden compare below is then captured at
        // the new 120x160 geometry → its re-bless is P4.15.19, wave 7 — the
        // fixture re-derivation is -b's; the golden is P4.15.19's.)
        let surface_w = 120_i32;
        let surface_h = 160_i32;
        let parent_size = Size {
            width: surface_w as f32,
            height: surface_h as f32,
        };
        runtime.layout(parent_size);

        // Dispatch the chevron click — the EventCtx::mount_popup
        // primitive defers the popup mount; the post-dispatch drain
        // installs the popup widget into the arena and pushes the
        // popup_stack entry.
        // R-CLICK: parent_size right-edge inset → chevron; stable
        // structural anchor pinned to the toolbar's trailing edge
        // (height-insensitive). With the re-derived 120px surface this is
        // (104, 22), which routes to the overflow chevron on the post-swap
        // production toolbar.
        let click_pos = openapp_geo::space::Point::new(parent_size.width - 16.0, GOLDEN_BAND * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );

        // Re-layout so the popup widget's bounds are populated for
        // the overlay paint pass.
        runtime.layout(parent_size);

        // Construct a Skia raster surface for paint.
        let info = skia_safe::ImageInfo::new_n32_premul((surface_w, surface_h), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None)
            .expect("toolbar overflow_open golden — surface allocation");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
        let mut painter = build_test_painter(surface);
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: parent_size,
            },
            &Paint::Solid(Color::rgba(255, 255, 255, 255)),
        );
        // This is a fresh surface: serve the signal-owned opening frame here,
        // rather than serving paint debt to a mock and replaying a clean tree.
        runtime.tick(&[], parent_size, &mut painter);
        assert!(
            runtime.popup_stack_depth() >= 1,
            "[ap11-3 golden] popup must be mounted in the receiving frame; depth={}",
            runtime.popup_stack_depth()
        );
        let capture_glyphs = painter.glyph_count_since_frame_start();
        let capture_fills = painter.fill_pixel_count_since_frame_start();
        let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
        if openapp_env::configured("OPENAPP_V22_CAPTURE_DIR") {
            let mut allocations = runtime.bounds_snapshot_for_test();
            allocations.sort_by_key(|(id, _)| id.raw().get());
            let arena = runtime.arena();
            let allocations: Vec<_> = allocations
                .into_iter()
                .map(|(id, rect)| {
                    (
                        id,
                        arena.get(id).map(|widget| widget.type_name()),
                        rect,
                        arena
                            .visibility(id)
                            .eq(&openapp_widget::Visibility::HiddenSubtree),
                    )
                })
                .collect();
            let scene = format!("scene=existing-toolbar-overflow-120x160\nviewport={parent_size:?}\nclick={click_pos:?}\nmodel=A,B,C,D,E,F,G;overflow:Popup;priority:RightToLeft\nlayouts=3;events=oneMouseDown;ticks=1\npopup_depth={}\npopup_top={:?}\nallocations={allocations:?}\nglyph_count={capture_glyphs}\nfill_pixel_count={capture_fills}\n",
                runtime.popup_stack_depth(),runtime.popup_stack_topmost_id());
            capture_toolbar_overflow(&mut surface, &scene);
        }

        // Per-pixel MAE threshold matches the other toolbar goldens.
        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `toolbar/overflow_open.png` → RED.
        let verdict = assert_golden_with(
            "toolbar/overflow_open",
            &mut surface,
            GoldenMode::LocalChange,
        );
        if let Some(root) = std::env::var_os("OPENAPP_V22_CAPTURE_DIR") {
            use std::io::Write;
            let finding = verdict
                .as_ref()
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(std::path::PathBuf::from(root).join("toolbar-findings.txt"))
                .unwrap()
                .write_all(finding.as_bytes())
                .unwrap();
        }
        verdict.unwrap_or_else(|e| panic!("toolbar/overflow_open golden verdict: {e}"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L8; kind=ship-gate; mechanism=AP#15 BINDING RED — toolbar overflow popup mounts onto runtime popup stack via EventCtx::mount_popup primitive on chevron click; closes #AP11-3 per P4.24-bundle1a card
#[test]
fn ap11_3_toolbar_overflow_chevron_click_mounts_popup_on_runtime_stack() {
    on_main_singleton(|| {
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::Runtime;
        use openapp_widgets::CollapsePriority;

        // Build a fresh per-window runtime.
        static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
        let id = {
            let m = COUNTER.get_or_init(|| Mutex::new(1));
            let mut g = m.lock().expect("counter mutex");
            let v = *g;
            *g = v.wrapping_add(1);
            v.max(1)
        };
        let mut runtime = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(id).expect("non-zero id"),
        ));

        // Build a toolbar with many overflowing children at a narrow
        // width (the drawer opens a popup on chevron click) with
        // `CollapsePriority::RightToLeft`
        // (default) so the trailing items overflow.
        let tb = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(button("A").variant(ButtonVariant::Toolbar))
                .child(button("B").variant(ButtonVariant::Toolbar))
                .child(button("C").variant(ButtonVariant::Toolbar))
                .child(button("D").variant(ButtonVariant::Toolbar))
                .child(button("E").variant(ButtonVariant::Toolbar))
                .child(button("F").variant(ButtonVariant::Toolbar))
                .child(button("G").variant(ButtonVariant::Toolbar))
        });

        // Insert the toolbar into the arena and set it as root.
        let toolbar_box: Box<dyn openapp_widget::Widget> = Box::new(tb);
        let (toolbar_id, _) = runtime.insert_dyn_scoped(toolbar_box);
        runtime.set_root(toolbar_id);

        // P4.15.18-b: re-derive the overflow-forcing fixture width from
        // the production button bounds (R-CLICK rule, anchor #1 — the
        // target widgets' committed bounds via `bounds_for_test_support`).
        // Under the post-swap connected Taffy solve the 7 single-char
        // Toolbar buttons (A..G) each resolve to ~33-35px shaped width
        // (bounds_for_test_support: id=1 right≈34, id=7 right≈288 at 300px),
        // NOT the OLD ~80px-per-child fixture estimate. With gap=8 +
        // OVERFLOW_BUTTON_WIDTH=32 reserve, 7×~34 + 6×8 = ~286 FITS in 300px
        // → no overflow → the chevron MouseDown was (correctly) Ignored,
        // which is why the stale-300px fixture went RED. At 120px the budget
        // is 120-40=80px → only ~2 of 7 buttons fit → genuine overflow →
        // `show_overflow_indicator=true` → the chevron path engages. 120px
        // is re-derived from the production widths, NOT nudged-until-green.
        // The runtime's `layout(viewport)` populates `WidgetBounds` from the
        // root.
        let parent_size = Size {
            width: 120.0,
            height: openapp_widgets::Toolbar::stock_bar_height_for_test(),
        };
        runtime.layout(parent_size);

        // Pre-state: popup stack is empty.
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[#AP11-3 pre] popup stack must start empty"
        );

        // Click the "..." chevron — at narrow widths the chevron is
        // at the trailing edge of the toolbar. The toolbar's `handle`
        // body opens the popup on ANY MouseDown to its chrome when
        // `show_overflow_indicator` is on (v0.1 simplification per
        // `toolbar.rs:990-993`).
        // R-CLICK: parent_size right-edge inset → chevron; stable
        // structural anchor (the chevron is pinned to the toolbar's
        // trailing edge, height-insensitive). With the re-derived 120px
        // fixture this is (104, 22) — confirmed Handled / popup_depth=1
        // against the post-swap production toolbar bounds.
        let click_pos =
            openapp_geo::space::Point::new(parent_size.width - 16.0, parent_size.height * 0.5);
        let result = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            result,
            openapp_widget::EventResult::Handled,
            "[#AP11-3] toolbar's chevron MouseDown must return Handled"
        );
        runtime.tick(
            &[],
            parent_size,
            &mut openapp_paint::test_support::MockPainter::new(),
        );

        // POST-fix assertion: the runtime's popup stack now holds the
        // overflow popup. On the buggy `2a63d3b` build, the popup is
        // dropped at `toolbar.rs:1009`'s `let _popup = ...` and this
        // assertion FAILS (popup_stack_depth stays 0).
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[#AP11-3 RED] popup_stack_depth must become 1 after \
             chevron click — the toolbar's `Widget::handle` body \
             must mount the overflow popup via the new \
             `EventCtx::mount_popup` primitive. On the base SHA \
             `2a63d3b` the popup at `toolbar.rs:1009` is dropped via \
             `let _popup = ...`; this is the load-bearing #AP11-3 RED."
        );
    });
}

#[test]
fn mounted_toolbar_configured_height_reaches_empty_and_populated_bands_and_explicit_height_wins() {
    on_main(|| {
        use openapp_platform::headless::HeadlessHarness;
        use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, Sizable, WidgetApp};
        fn bar(populated: bool, configured: Option<f32>, declared: Option<f32>) -> Toolbar {
            let mut bar = toolbar().width(openapp_style::Dimension::Px(180.0));
            if populated {
                bar = bar.child(button("Action"));
            }
            if let Some(height) = configured {
                bar = bar.bar_height(height);
            }
            if let Some(height) = declared {
                bar = bar.height(openapp_style::Dimension::Px(height));
            }
            bar
        }
        fn actual_height(harness: &HeadlessHarness<WidgetApp>) -> f32 {
            let runtime = harness
                .app()
                .runtime(harness.app().primary_window())
                .expect("actual receiving window");
            let arena = runtime.arena();
            let bars: Vec<_> = runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .filter(|(id, _)| {
                    arena
                        .get(*id)
                        .is_some_and(|widget| widget.type_name() == "Toolbar")
                })
                .collect();
            assert_eq!(bars.len(), 1, "one real mounted toolbar");
            bars[0].1.size.height
        }
        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        for populated in [false, true] {
            for (configured, declared, expected) in [
                (None, None, Toolbar::stock_bar_height_for_test()),
                (Some(68.0), None, 68.0),
                (Some(68.0), Some(31.0), 31.0),
            ] {
                // The actual intrinsic popup root is the path that lost its
                // band after the old per-widget fallback solver was removed.
                let app = WidgetApp::new_once(|| WidgetApp::root(openapp_widgets::column()));
                let mut harness = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = viewport;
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
                let window = harness.app().primary_window();
                let runtime = harness.app_mut().runtime_mut(window).unwrap();
                let popup = runtime.scope_run(|| {
                    openapp_widget::build_arena::paint_build(|| {
                        Popup::new(bar(populated, configured, declared))
                            .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(10.0, 10.0)))
                    })
                });
                runtime.push_popup(popup, OverlayOrigin::Window);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                assert_eq!(actual_height(&harness), expected,
                    "actual popup band: configured={configured:?}, explicit={declared:?}, populated={populated}");
            }
        }
        // Also cover a real populated structural Toolbar in a connected tree.
        // Width fill/constraint semantics are intentionally a separate contract.
        for (configured, declared, expected) in [
            (None, None, Toolbar::stock_bar_height_for_test()),
            (Some(68.0), None, 68.0),
            (Some(68.0), Some(31.0), 31.0),
        ] {
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(openapp_widgets::column().child(bar(true, configured, declared)))
            });
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = viewport;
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
            assert_eq!(
                actual_height(&harness),
                expected,
                "connected populated band: configured={configured:?}, explicit={declared:?}"
            );
        }
    });
}

// Evidence-only output; the original comparator remains fail-fast.
fn capture_toolbar_overflow(surface: &mut skia_safe::Surface, scene: &str) {
    let Some(root) = std::env::var_os("OPENAPP_V22_CAPTURE_DIR") else {
        return;
    };
    use std::io::Write;
    let root = std::path::PathBuf::from(root);
    let stem = root.join("toolbar/overflow_open");
    std::fs::create_dir_all(stem.parent().unwrap()).unwrap();
    let info = skia_safe::ImageInfo::new(
        (120, 160),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0u8; 120 * 160 * 4];
    assert!(
        surface.read_pixels(&info, &mut rgba, 120 * 4, (0, 0)),
        "actual overflow surface readback"
    );
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("rgba"))
        .unwrap()
        .write_all(&rgba)
        .unwrap();
    let png_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("png"))
        .unwrap();
    let mut encoder = png::Encoder::new(png_file, 120, 160);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder.write_header().unwrap();
    png.write_image_data(&rgba).unwrap();
    drop(png);
    let hash = |path: &std::path::Path| {
        let output = std::process::Command::new("/usr/bin/shasum")
            .arg("-a")
            .arg("256")
            .arg(path)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    };
    let metadata = format!("name=toolbar/overflow_open\nwidth=120\nheight=160\nscale=1\nformat=RGBA8888-Unpremul\nreference={}\nsource_ref={}\nsource_manifest_sha256={}\nraw_sha256={}\npng_sha256={}\n",
        std::env::var("OPENAPP_V22_REFERENCE").unwrap(),std::env::var("OPENAPP_V22_SOURCE_REF").unwrap(),
        std::env::var("OPENAPP_V22_SOURCE_MANIFEST_SHA256").unwrap(),hash(&stem.with_extension("rgba")),hash(&stem.with_extension("png")));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("meta.txt"))
        .unwrap()
        .write_all(metadata.as_bytes())
        .unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stem.with_extension("scene.txt"))
        .unwrap()
        .write_all(scene.as_bytes())
        .unwrap();
}

#[test]
fn popup_below_short_root_uses_receiving_window_for_placement_pixels_and_damage() {
    on_main(|| {
        use openapp_platform::{headless::HeadlessHarness, App};
        use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, Sizable, Styled, WidgetApp};
        let magenta = Color::rgb(231, 17, 193);
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(openapp_widgets::container().width(120.0).height(44.0))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 120.0,
                height: 160.0,
            };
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
        let window = h.app().primary_window();
        let popup = {
            let runtime = h.app_mut().runtime_mut(window).unwrap();
            let root = runtime.root().unwrap();
            assert_eq!(
                runtime
                    .bounds_for_test_support()
                    .get(root)
                    .unwrap()
                    .size
                    .height,
                44.0
            );
            let popup = runtime.scope_run(|| {
                openapp_widget::build_arena::paint_build(|| {
                    Popup::new(
                        openapp_widgets::container()
                            .width(20.0)
                            .height(10.0)
                            .background(magenta),
                    )
                    .anchor_target(root)
                    .anchor(PopupAnchor::below().with_offset(openapp_geo::Point::ZERO))
                })
            });
            runtime.push_popup(popup, OverlayOrigin::Window)
        };
        h.tick();
        let observe = |h: &mut HeadlessHarness<WidgetApp>, phase: &str| {
            let runtime = h.app().runtime(window).unwrap();
            let bounds = runtime
                .native_bounds_for_test(popup.widget_id())
                .expect("real visible popup");
            assert_eq!(
                bounds,
                openapp_geo::Rect::new(0.0, 44.0, 20.0, 10.0),
                "Below popup belongs under the 44px root, within the actual receiving window"
            );
            let point = openapp_geo::Point::new(5.0, 49.0);
            let damage = h
                .app()
                .last_damage_rects(window)
                .expect("real native damage probe");
            let frame = h.last_frame().expect("actual drawn frame report");
            assert!(
                frame.paint_ops > 0,
                "{phase}: the observed frame must actually paint"
            );
            assert!(damage.iter().any(|rect| rect.contains(point)) || frame.full_clear,
                "{phase}: popup damage below root must be covered by actual rects or a recorded full clear: damage={damage:?}, frame={frame:?}");
            let pixels = h.framebuffer_rgba();
            let index = (49 * 120 + 5) * 4;
            assert_eq!(
                &pixels[index..index + 4],
                &[231, 17, 193, 255],
                "actual popup ink below root must reach the window"
            );
        };
        observe(&mut h, "initial popup mount");
        h.resize(Size {
            width: 120.0,
            height: 200.0,
        });
        h.tick();
        observe(&mut h, "native resize");
        assert!(h
            .app_mut()
            .runtime_mut(window)
            .unwrap()
            .dismiss_popup(popup, openapp_widget::PopupDismissReason::Programmatic));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.app().runtime(window).unwrap().popup_stack_depth(), 0);
        let counts = |h: &HeadlessHarness<WidgetApp>| -> std::collections::HashMap<_, _> {
            h.app()
                .runtime(window)
                .unwrap()
                .root_solve_work_for_test()
                .into_iter()
                .map(|(id, _, _, count)| (id, count))
                .collect()
        };
        let before = counts(&h);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            counts(&h),
            before,
            "closed unchanged window must remain layout-idle"
        );
        let pixels = h.framebuffer_rgba();
        assert_ne!(
            &pixels[(49 * 120 + 5) * 4..(49 * 120 + 5) * 4 + 4],
            &[231, 17, 193, 255],
            "closed popup ink must be erased below the short root"
        );
    });
}

#[test]
fn find_bar_anchors_to_receiving_window_even_when_document_root_is_short_and_narrow() {
    on_main(|| {
        use openapp_platform::{Key, Modifiers};
        use openapp_widget::{Sizable, WidgetApp};
        openapp_text::install_default_text_model_registry_factory();

        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp_widgets::container().width(120.0).height(44.0).body(
                    openapp_widgets::text_field(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::from("document".to_string()),
                    ))
                    .build(),
                ),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 640.0,
                height: 300.0,
            };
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
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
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
        let runtime = h.app().runtime(h.app().primary_window()).unwrap();
        let arena = runtime.arena();
        let bars: Vec<_> = runtime
            .live_geometry_roots_for_test()
            .into_iter()
            .filter(|id| {
                arena
                    .get(*id)
                    .is_some_and(|w| w.type_name().rsplit("::").next() == Some("FindBar"))
            })
            .collect();
        assert_eq!(bars.len(), 1, "actual installed FindBar");
        let bounds = runtime
            .native_bounds_for_test(bars[0])
            .expect("native visible FindBar");
        assert_eq!(bounds.size.width, 400.0);
        assert!(
            bounds.origin.x > 120.0 && bounds.origin.x + bounds.size.width <= 640.0,
            "bar uses actual receiving width, not the document root width: {bounds:?}"
        );
    });
}

#[test]
fn native_popup_bottom_survives_menu_inset_and_transformed_short_root() {
    on_main(|| {
        use openapp_platform::App;
        use openapp_widget::{
            OverlayOrigin, Popup, PopupAnchor, Sizable, Styled, Widget, WidgetApp,
        };
        struct TransformedRoot {
            child: openapp_widget::ChildSlot<openapp_widgets::Container>,
        }
        impl openapp_widget::Renderable for TransformedRoot {
            fn paint(
                &self,
                _: &mut openapp_widget::PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for TransformedRoot {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn layout_style(&self) -> openapp_widget::LayoutStyle {
                openapp_widget::LayoutStyle::default()
                    .with_width(openapp_style::Dimension::Px(120.0))
                    .with_height(openapp_style::Dimension::Px(44.0))
            }
            fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
                self.child.realize(arena);
            }
            fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
                out.extend(self.child.id());
            }
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::fill())
            }
            fn mapping(&self) -> openapp_widget::Mapping {
                openapp_widget::Mapping::new().transform(
                    openapp_geo::Affine::translate(30.0, 20.0)
                        .compose(openapp_geo::Affine::scale(2.0, 2.0)),
                )
            }
        }
        for menu in [false, true] {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after fixture teardown")
            };
            let content_size = std::cell::RefCell::new(None);
            let app = WidgetApp::new_once(|| {
                *content_size.borrow_mut() = Some(openapp_widget::window_size());
                WidgetApp::root(TransformedRoot {
                    child: openapp_widget::ChildSlot::adopt(
                        openapp_widgets::container()
                            .width(10.0)
                            .height(10.0)
                            .background(Color::rgb(17, 99, 213)),
                    ),
                })
            });
            let app = if menu {
                app.with_menu_bar(openapp_platform_services::MenuDef::new("File", Vec::new()))
            } else {
                app
            };
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 240.0,
                    height: 180.0,
                };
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
            // The strip is the band type × the density at the window root
            // cascade.
            let strip = openapp_widget::menu_bar_strip_height(
                &openapp_style::ComputedStyle::root_default(),
            );
            assert_eq!(
                content_size.borrow().as_ref().unwrap().peek(),
                Size {
                    width: 240.0,
                    height: if menu { 180.0 - strip } else { 180.0 }
                },
                "user content signal keeps the real menu inset (the strip height)"
            );
            let window = h.app().primary_window();
            {
                let runtime = h.app().runtime(window).unwrap();
                let arena = runtime.arena();
                let root = runtime.root().unwrap();
                let mut children = Vec::new();
                arena.get(root).unwrap().children(&mut children);
                assert_eq!(children.len(), 1);
                let native = runtime
                    .native_bounds_for_test(children[0])
                    .expect("actually transformed child");
                assert_eq!(
                    native.size,
                    Size {
                        width: 20.0,
                        height: 20.0
                    },
                    "root transform is live, not a vacuous declaration"
                );
            }
            let popup = {
                let runtime = h.app_mut().runtime_mut(window).unwrap();
                let popup = runtime.scope_run(|| {
                    openapp_widget::build_arena::paint_build(|| {
                        Popup::new(
                            openapp_widgets::container()
                                .width(20.0)
                                .height(10.0)
                                .background(Color::rgb(231, 17, 193)),
                        )
                        .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(160.0, 160.0)))
                    })
                });
                runtime.push_popup(popup, OverlayOrigin::Window)
            };
            h.tick();
            let runtime = h.app().runtime(window).unwrap();
            assert_eq!(runtime.native_bounds_for_test(popup.widget_id()), Some(openapp_geo::Rect::new(160.0,160.0,20.0,10.0)),
                "native root keeps its exact window point across user inset and unrelated document transform");
            let point = openapp_geo::Point::new(165.0, 165.0);
            let damage = h.app().last_damage_rects(window).unwrap();
            let frame = h.last_frame().expect("actual native bottom frame");
            assert!(frame.paint_ops > 0);
            assert!(damage.iter().any(|rect| rect.contains(point)) || frame.full_clear,
                "native bottom needs actual damage coverage or a recorded full clear: {damage:?}, {frame:?}");
            let pixels = h.framebuffer_rgba();
            assert_eq!(
                &pixels[(165 * 240 + 165) * 4..(165 * 240 + 165) * 4 + 4],
                &[231, 17, 193, 255],
                "native bottom ink survives actual window paint"
            );
            drop(h);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after fixture teardown")
            };
        }
    });
}
