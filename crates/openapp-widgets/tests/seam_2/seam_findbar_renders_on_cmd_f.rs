//! **P1.10.9 / SA52 — AP#11 case #5 closure** boundary test:
//! Cmd+F surfaces the FindBar AND the FindBar's paint pass renders
//! pixels in the top-right region of the viewport.
//!
//! **Producer:** [`openapp_widget::Runtime::dispatch_event`] (Cmd+F
//! intercept arm at `runtime.rs:518-526`) → `surface_find_bar` →
//! `find_bar` slot becomes `Some(_)`.
//!
//! **Consumer (post-SA52):** [`openapp_widget::Runtime::paint`]'s
//! overlay paint pass (lines added in P1.10.9) walks the surfaced bar
//! and invokes [`openapp_widget::FindBarOverlay::paint`] which calls
//! `Painter::fill_rrect` + `Painter::fill_rect` + `draw_paragraph`
//! against the painter handed by the runtime.
//!
//! # The defect this seam guards against (SA52 / Class E #14)
//!
//! Pre-SA52 main shipped a Cmd+F intercept that surfaced the FindBar
//! state but had NO consumer turning that state into pixels. The
//! `FindBarOverlay` trait had no `paint` method; `Runtime::paint`
//! walked `paint_subtree` for the widget tree but never invoked the
//! overlay paint pass; `FindBar::paint` was an explicit empty stub
//! whose rustdoc said "v0.1 stub paint body. The overlay rendering
//! hook lands in the v0.2 follow-on." Result: Cmd+F surfaced nothing
//! visible to the user. Canonical motivating case for AP#11 BINDING
//! (anti-pattern #11 case #5 — final canonical case in the v0.1
//! enumeration).
//!
//! # No-shortcut discipline (BINDING per anti-pattern #11)
//!
//! These tests drive ONLY the production-path Cmd+F + Runtime::paint
//! → spy painter chain. They do NOT call `bar.paint(...)` directly;
//! the whole point is to prove the runtime's overlay paint pass
//! invokes the bar without test shims. Reverting the SA52 fix turns
//! all four sub-tests RED.

use std::sync::Once;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Test setup ──────────────────────────────────────────────────────

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window `Runtime` containing one TextField as
/// the root. Lays out into a 800x600 viewport so the FindBar's
/// top-right anchor lands far from the screen origin (the in-bounds
/// vs out-of-bounds tests need a meaningful separation).
fn make_runtime() -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap()));
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    runtime
}

/// Drive a `Runtime::paint` call into a `MockPainter` and return the
/// recorded call sequence.
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// Compute the expected FindBar anchored rect for a 800x600 viewport.
/// Mirrors `find_bar.rs::compute_bar_rect` with the canonical bar geometry:
/// `BAR_WIDTH` = 400 (find_bar.rs:834, bumped 360→400 by phase6.7 round 6),
/// `BAR_HEIGHT` = 36 (find_bar.rs:839, bumped 32→36), `MARGIN` = 12
/// (find_bar.rs:1019). Anchored top-right: `x = viewport_w - BAR_WIDTH - MARGIN`
/// (per ARCH §3.8 FindBar overlay anchoring subsection).
fn expected_bar_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(800.0 - 400.0 - 12.0, 12.0),
        size: Size {
            width: 400.0,
            height: 36.0,
        },
    }
}

/// Test whether a recorded paint-call's bounding rect intersects the
/// FindBar's anchored region (for assertion: "pixels filled in the
/// top-right region").
fn rect_intersects_bar_region(rect: Rect) -> bool {
    let bar = expected_bar_rect();
    let r_right = rect.origin.x + rect.size.width;
    let r_bottom = rect.origin.y + rect.size.height;
    let b_right = bar.origin.x + bar.size.width;
    let b_bottom = bar.origin.y + bar.size.height;
    rect.origin.x < b_right
        && r_right > bar.origin.x
        && rect.origin.y < b_bottom
        && r_bottom > bar.origin.y
}

/// FindBar backdrop color (mirror of `find_bar.rs::FALLBACK_BACKDROP_COLOR`).
/// `0xFFFFFFFF` — the no-theme legibility-floor white pill, now FULLY OPAQUE
/// (Phase 6.7 FB3a / p6-7-30 bumped the fallback alpha `0xEE → 0xFF` so the
/// pill is a genuine opaque cover, not a ~93 % scrim).
const BACKDROP_COLOR: Color = Color::from_rgba_u32(0xFFFF_FFFF);

/// Count recorded fills that are the FindBar backdrop pill: a solid
/// `BACKDROP_COLOR` fill whose rect EXACTLY equals the bar's anchored
/// rect.
///
/// The exact-rect key (not a loose intersection) is load-bearing since
/// p6-7-30 bumped the no-theme fallback to fully-opaque white
/// (`0xFFFFFFFF`): the underlying root `TextField` also paints an
/// opaque-white background, but it fills the WHOLE viewport
/// (`800x600`), whereas the FindBar backdrop fills exactly
/// `compute_bar_rect` (== [`expected_bar_rect`]). Matching the bar rect
/// exactly disambiguates the distinctive pill from the field's
/// full-viewport background, so the count is 0 with no bar surfaced and
/// > 0 once Cmd+F surfaces it — the same observable this seam has always
/// pinned. (Mirrors the exact-rect disambiguation the FB3 own-witnesses
/// use in `p67_fb3_no_theme_backdrop_is_opaque.rs`.)
///
/// Contract (card `single-channel-roles`): the backdrop is the glass material
/// whenever the theme's `surface` role is opaque — `.no_theme()` and bare
/// runtimes included — and the painter, not the widget, degrades it to opaque
/// frost on a non-split target; so the pill counts as the `GlassRrect` at the
/// bar rect, or the solid alpha-0-token floor fill.
fn count_findbar_backdrop_fills(calls: &[PaintCall]) -> usize {
    let bar_rect = expected_bar_rect();
    calls
        .iter()
        .filter(|c| match c {
            PaintCall::Material { rect, .. } => *rect == bar_rect,
            _ => {
                let is_bar_rect = c.rect() == Some(bar_rect);
                let is_backdrop = c
                    .fill_paint()
                    .and_then(paint_solid_color)
                    .is_some_and(|c| c == BACKDROP_COLOR);
                is_bar_rect && is_backdrop
            }
        })
        .count()
}

// ── Sub-test 1: paint pass renders pixels in top-right region ───────

/// **SA52 sub-test 1.** Cmd+F surfaces the FindBar; the next
/// `Runtime::paint` call records `Painter::fill_rrect` /
/// `Painter::fill_rect` calls AT the bar's expected top-right
/// anchored rect. Pre-SA52: Cmd+F flips state, paint records ZERO
/// fills in the top-right region (the bar's `paint` body was an
/// empty stub).
#[test]
fn seam_findbar_paint_pass_renders_pixels() {
    on_main(|| {
        let mut runtime = make_runtime();

        // Pre-Cmd+F: paint produces NO FindBar-backdrop-color fills
        // in the bar region (no bar surfaced; the underlying
        // TextField fills the viewport with its theme-resolved
        // background which is NOT the FindBar's distinctive
        // `0xFFFFFFFF` opaque-white pill).
        let pre_calls = paint_into_mock(&mut runtime);
        let pre_backdrop = count_findbar_backdrop_fills(&pre_calls);
        assert_eq!(
            pre_backdrop, 0,
            "PRE-Cmd+F: no FindBar surfaced ⇒ no FindBar-backdrop \
             fills in top-right region (got {pre_backdrop})"
        );

        // Surface the FindBar via the canonical Cmd+F production path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "Cmd+F must surface the FindBar (production path; reverting SA52 \
             does NOT regress this — the surface path was already wired pre-SA52)"
        );

        // Post-Cmd+F: paint produces ≥1 FindBar-backdrop fill in the
        // bar region. SA52 binding — pre-SA52 this assertion FAILS
        // because `FindBar::paint` was an empty stub.
        let post_calls = paint_into_mock(&mut runtime);
        let post_backdrop = count_findbar_backdrop_fills(&post_calls);
        assert!(
            post_backdrop > 0,
            "POST-Cmd+F: FindBar paint pass must record ≥1 backdrop \
             fill in the top-right anchored region (SA52 BINDING — \
             pre-fix this stayed 0 because FindBar::paint was an \
             empty stub and Runtime::paint had no overlay pass). \
             Got {post_backdrop} backdrop fills."
        );

        // Sanity: also confirm the frame painter pixel counter
        // increased post-Cmd+F (the overlay paint pass produces
        // pixels visible in `frame::complete.fill_pixel_count`).
        // This is the outcome-trace observable per ARCH §3.10
        // V-21 binding.
        let post_total_fills = post_calls
            .iter()
            .filter_map(|c| c.rect())
            .filter(|r| rect_intersects_bar_region(*r))
            .count();
        assert!(
            post_total_fills
                > pre_calls
                    .iter()
                    .filter_map(|c| c.rect())
                    .filter(|r| rect_intersects_bar_region(*r))
                    .count(),
            "Total fills in bar region should INCREASE post-Cmd+F \
             (overlay paint adds backdrop + buttons + border); \
             got pre-count = {} vs post-count = {post_total_fills}",
            pre_calls
                .iter()
                .filter_map(|c| c.rect())
                .filter(|r| rect_intersects_bar_region(*r))
                .count()
        );
    });
}

// ── Sub-test 2: hit-test on Close button dismisses bar ──────────────

/// **SA52 sub-test 2.** Surface the bar; synthesize a MouseDown at
/// the Close button position; assert the bar dismisses.
#[test]
fn seam_findbar_hit_test_click_within_bounds() {
    on_main(|| {
        let mut runtime = make_runtime();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "PRE: bar surfaced");

        // Compute the Close (×) glyph position. phase6.7 (find-mode-cluster
        // fix): the find-mode right cluster (NavPrev ‹ / NavNext › / Close ×) is
        // a CONTIGUOUS right-anchored 3-cell strip. Close is the rightmost cell,
        // anchored at `bar_rect.right - BAR_PAD` with width 24: x ∈ [right-28,
        // right-4], so its CENTER is at `right - 16` — the SAME coordinate the
        // legacy 5-slot Close occupied (preserved by design), y at bar center.
        let bar = expected_bar_rect();
        let close_center = openapp_geo::space::Point::new(
            bar.origin.x + bar.size.width - 16.0,
            bar.origin.y + bar.size.height * 0.5,
        );
        let click = openapp_platform::input_recipe::MouseDown {
            pos: close_center,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _ = runtime.dispatch_event(&click);

        assert!(
            runtime.find_bar_mut().is_none(),
            "POST: Close-button click must dismiss the FindBar \
             (SA52 BINDING — runtime polls wants_dismiss after \
             hit_test_click and routes through dismiss_find_bar)"
        );
    });
}

// ── Sub-test 3: click outside bar bounds propagates ─────────────────

/// **SA52 sub-test 3.** Surface the bar; synthesize a MouseDown
/// OUTSIDE the bar's anchored bounds (e.g. center of the viewport);
/// assert the bar STAYS surfaced.
#[test]
fn seam_findbar_hit_test_click_outside_bounds_propagates() {
    on_main(|| {
        let mut runtime = make_runtime();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "PRE: bar surfaced");

        // Click at the center of the viewport (well outside the
        // top-right bar region).
        let click = openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(200.0, 300.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _ = runtime.dispatch_event(&click);

        assert!(
            runtime.find_bar_mut().is_some(),
            "POST: out-of-bounds click must NOT dismiss the FindBar \
             (SA52 BINDING — hit_test_click returns false for \
             positions outside the bar's anchored bounds)"
        );
    });
}

// ── Sub-test 4: post-dismiss returns to zero overlay pixels ─────────

/// **SA52 sub-test 4.** Surface the bar; paint frame N (overlay
/// pixels > 0); dismiss bar (programmatic Esc / Close-button click);
/// paint frame N+1; assert overlay pixels == 0.
///
/// The N+1 paint asserts the runtime's overlay paint pass is GATED
/// on `find_bar.is_some()` — once dismissed, the slot is empty and
/// no overlay paint runs.
#[test]
fn seam_findbar_paint_after_dismiss_returns_to_zero_overlay_pixels() {
    on_main(|| {
        let mut runtime = make_runtime();
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "PRE: bar surfaced");

        // Frame N — overlay backdrop pixels > 0.
        let n_calls = paint_into_mock(&mut runtime);
        let n_backdrop = count_findbar_backdrop_fills(&n_calls);
        assert!(
            n_backdrop > 0,
            "Frame N: FindBar backdrop fills must be present pre-dismiss \
             (got {n_backdrop})"
        );

        // Dismiss the bar via the Esc-key arm (canonical production
        // path; mirrors what a user typing Esc would do).
        let esc = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        let _ = runtime.dispatch_event(&esc);
        assert!(runtime.find_bar_mut().is_none(), "POST-Esc: bar dismissed");

        // Frame N+1 — overlay backdrop pixels == 0.
        let n1_calls = paint_into_mock(&mut runtime);
        let n1_backdrop = count_findbar_backdrop_fills(&n1_calls);
        assert_eq!(
            n1_backdrop, 0,
            "Frame N+1: FindBar backdrop fills must be 0 after dismiss \
             (SA52 BINDING — Runtime::paint's overlay pass is gated \
             on `find_bar.is_some()`; dismissed slot ⇒ no overlay \
             paint). Got {n1_backdrop} backdrop fills."
        );
    });
}

// ── Compilation witness for unused imports (suppress dead-code) ─────

#[allow(dead_code)]
fn _import_witness(theme: &openapp_style::Theme, painter: &mut dyn Painter) {
    // P3.7b: PaintCtx now requires widget_id + arena. The witness
    // construction is still cheap — a fresh arena + id-1 satisfy
    // the signature.
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let _ctx = openapp_widgets_testkit::PaintFixture::new(theme)
        .clone()
        .scale_factor(1.0)
        .context(painter, id, &arena);
}
