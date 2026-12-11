//! # Caret is NOT snapped — T2 monotonicity GUARD (GREEN; must stay GREEN)
//!
//! The round-to-pixel snapping feature deliberately EXCLUDES the text
//! caret (FINAL PLAN §0.3 / T2 / MF-3). This witness pins that exclusion
//! decision and keeps its justification EXECUTABLE, so a future maker who
//! "helpfully" snaps the caret x is caught before they break the GREEN
//! caret seam tests.
//!
//! ## The contract the caret seam tests hold (must not be broken)
//!
//! `crates/openapp-widget/tests/seam_caret_pixel_advances_on_typing_*`
//! record the caret rect's **logical** `origin.x` from a recording
//! painter at scale 1.0 and assert it advances STRICTLY monotonically
//! over keystrokes (`x0 < x1 < … < x4`). Those tests are GREEN today.
//!
//! ## What this guard pins (all three prongs GREEN today, verified)
//!
//!   1. **The unsnapped caret advances strict-monotonically** — the same
//!      contract the seam tests hold, re-pinned here at the workspace
//!      level over a longer keystroke run.
//!
//!   2. **The caret x carries SUB-PIXEL fractional precision** (e.g.
//!      `9.11`, `12.22` — not whole logical integers). This is the
//!      CERTAIN regression that snapping would cause: round-to-pixel would
//!      QUANTIZE the caret to integer logical px, destroying the smooth
//!      sub-pixel advance and making the caret visibly step in chunks.
//!      Measured on this worktree, every captured x has a non-zero
//!      fractional part. So snapping the caret is provably a behavior
//!      CHANGE (not a no-op) — reason enough to exclude it.
//!
//!   3. **Snapping CAN collapse adjacent positions when the device
//!      advance drops below one device pixel** — demonstrated in closed
//!      form on a CONSTRUCTED tight-advance sequence (the collapse
//!      hazard is real wherever caret advances are sub-device-pixel:
//!      tight kerning, ligatures, condensed/variable fonts, or small
//!      effective scale). This keeps the T2 collapse rationale executable
//!      WITHOUT overclaiming that the current default-font advances
//!      (~3 logical px each on this worktree) collapse — they do not, and
//!      a guard that asserted they did would be false. The honest, robust
//!      facts are prongs 1+2 over the LIVE caret; prong 3 pins the
//!      mechanism that makes the exclusion a blanket policy.
//!
//! Prongs are inlined (round-to-nearest), so this file COMPILES and runs
//! GREEN today and stays GREEN after the snap feature lands (production
//! never snaps the caret). If a future change DOES snap the caret, the
//! real seam tests turn RED and THIS guard documents WHY.
//!
//! ## Status policy
//!
//! GREEN guard (NOT a truth-bomb RED). Must remain GREEN before and after
//! the snap feature ships.
//!
//! ## Anchors (re-derived by grep on this worktree)
//!
//! - caret pixel seam contract: crates/openapp-widget/tests/
//!   seam_caret_pixel_advances_on_typing_textfield.rs:171-275 (logical x,
//!   strict `>`); SpyPainter `scale` no-op: :116.
//! - `text_field(model)` / `.handle()` / `.build()`: openapp-widgets text_field.
//! - caret rect width ≤ 2.0 (narrow): text_field.rs paint body.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton worker (mirrors the sibling caret seam tests) ──────────

use openapp_test_worker::on_main;

// ── Recording painter capturing the LOGICAL caret rect x ─────────────

struct SpyPainter {
    fill_rect_calls: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
}
impl SpyPainter {
    fn new() -> Self {
        Self {
            fill_rect_calls: Vec::new(),
        }
    }
}
impl openapp_paint::PainterSealForTest for SpyPainter {}
impl Painter for SpyPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp::space::Rect<openapp::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp::space::Rect<openapp::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp::space::Rect<openapp::space::Committed>,
        _: &openapp_paint::Paint,
    ) {
        self.fill_rect_calls.push(rect);
    }
    fn fill_rrect(
        &mut self,
        _: openapp::space::Rect<openapp::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp::space::Rect<openapp::space::Committed>,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp::space::Rect<openapp::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &openapp_paint::Path, _: &openapp_paint::Paint) {}
    fn stroke_path(
        &mut self,
        _: &openapp_paint::Path,
        _: &openapp_paint::Paint,
        _: &openapp_paint::Stroke,
    ) {
    }
    fn fill_circle(
        &mut self,
        _: openapp::space::Point<openapp::space::Committed>,
        _: f32,
        _: &openapp_paint::Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn openapp_paint::Paragraph,
        _: openapp::space::Point<openapp::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &openapp_paint::Path, _: &openapp_paint::Shadow) {}
}

fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// Narrow caret rect (width ≤ 2.0) → its logical x.
fn find_caret_x(rects: &[openapp_geo::space::Rect<openapp_geo::space::Committed>]) -> Option<f32> {
    rects
        .iter()
        .rev()
        .find(|r| r.size.width <= 2.0)
        .map(|r| r.origin.x)
}

/// Capture the LOGICAL caret x after each keystroke, exactly as the
/// existing pixel seam test does (scale 1.0, recording painter).
fn capture_caret_xs() -> Vec<f32> {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_field(model);
    let handle = builder.handle();
    let widget = builder.build();
    let body = || WidgetApp::root(widget);
    let mut app = WidgetApp::new_once(body);

    let viewport = Size {
        width: 320.0,
        height: 80.0,
    };

    let mut warmup = SpyPainter::new();
    app.draw(WindowId::MAIN, &mut warmup, viewport);

    let field_id = handle
        .widget_id()
        .expect("TextField must have a WidgetId after WidgetApp::new");
    let click_pos = widget_centroid(&mut app, field_id);
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseUp {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );

    let chars = ['i', 'l', 'i', '.', 'i', ',', 'l', 'i'];
    let mut caret_xs = Vec::with_capacity(chars.len());
    for ch in chars {
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: ch.to_string(),
            }
            .build(),
        );
        let mut spy = SpyPainter::new();
        app.draw(WindowId::MAIN, &mut spy, viewport);
        let x = find_caret_x(&spy.fill_rect_calls).unwrap_or_else(|| {
            panic!(
                "caret guard PRECONDITION: TextField paint must emit a narrow caret \
                 fill_rect; recorded rects: {:?}",
                spy.fill_rect_calls
            )
        });
        caret_xs.push(x);
    }
    caret_xs
}

/// `snap_edge(x, scale)` semantics, inlined: round the DEVICE image of
/// `x` to the nearest integer, then map back to logical. (Independent of
/// the snap module so this guard runs today.)
fn snap_edge_inline(x: f32, scale: f32) -> f32 {
    // NaN-safe degenerate-scale passthrough (a NaN scale is not finite;
    // 0/negative scale fails `> 0.0`). Written without a negated `>` so
    // clippy's `neg_cmp_op_on_partial_ord` lint is satisfied while keeping
    // NaN → passthrough.
    if !scale.is_finite() || scale <= 0.0 || !x.is_finite() {
        return x;
    }
    (x * scale).round() / scale
}

#[test]
fn caret_stays_unsnapped_so_seam_monotonicity_and_sub_pixel_precision_hold() {
    on_main(|| {
        let caret_xs = capture_caret_xs();

        // ── PRONG 1: the LIVE unsnapped caret advances strictly
        //    monotonically — the exact contract the seam tests guard.
        for i in 1..caret_xs.len() {
            assert!(
                caret_xs[i] > caret_xs[i - 1],
                "[caret guard] the unsnapped caret x MUST advance strictly (existing GREEN \
                 contract). Sequence {caret_xs:?}, failed at {i} \
                 (Δ={}).",
                caret_xs[i] - caret_xs[i - 1]
            );
        }

        // ── PRONG 2: the caret x carries SUB-PIXEL fractional precision,
        //    so snapping is a real behavior CHANGE (it would quantize the
        //    caret to integer logical px). At least one x must have a
        //    non-trivial fractional part.
        let any_fractional = caret_xs.iter().any(|&x| {
            let frac = (x - x.round()).abs();
            frac > 0.02
        });
        assert!(
            any_fractional,
            "[caret guard] PRECONDITION: caret x must carry sub-pixel fractional precision \
             (so round-to-pixel snapping would visibly quantize it). Sequence {caret_xs:?} \
             is all-integer — re-derive whether snapping is still a no-op before relying on \
             the exclusion."
        );

        // Snapping the LIVE sequence to integer logical px (scale 1.0)
        // changes at least one value — a concrete behavior change.
        let snapped_logical: Vec<f32> = caret_xs.iter().map(|&x| x.round()).collect();
        assert_ne!(
            snapped_logical, caret_xs,
            "[caret guard] snapping the caret to integer logical px must CHANGE the recorded \
             sequence (proving it is not a harmless no-op). live={caret_xs:?} \
             snapped={snapped_logical:?}"
        );

        // ── PRONG 3: the collapse mechanism is real wherever the DEVICE
        //    advance falls below one device pixel — demonstrated in closed
        //    form on a constructed tight-advance sequence. (The live
        //    default-font advances are ~3 logical px, which do NOT collapse
        //    at realistic scales; this prong pins the MECHANISM that makes
        //    the caret exclusion a blanket policy, without overclaiming the
        //    live advances collapse.)
        //
        // Construct caret positions that advance by 0.6 logical px each
        // (a plausible condensed/kerned advance). At scale 1.0,
        // snap_edge(x, 1.0) rounds 0.0, 0.6, 1.2, 1.8 → 0, 1, 1, 2 — the
        // pair (0.6 → 1, 1.2 → 1) COLLAPSES, breaking strict monotonicity.
        let tight: Vec<f32> = (0..6).map(|i| i as f32 * 0.6).collect();
        let tight_snapped: Vec<f32> = tight.iter().map(|&x| snap_edge_inline(x, 1.0)).collect();
        let mut collapsed = false;
        for i in 1..tight_snapped.len() {
            if tight_snapped[i] <= tight_snapped[i - 1] {
                collapsed = true;
                break;
            }
        }
        assert!(
            collapsed,
            "[caret guard] the collapse MECHANISM must hold: snapping sub-device-pixel caret \
             advances onto the device grid collapses adjacent positions (this is WHY the \
             caret is excluded from snapping — T2/MF-3). tight={tight:?} → \
             snapped={tight_snapped:?} showed no collapse; the snap_edge semantics changed."
        );

        // And the UNSNAPPED tight sequence is strictly increasing — i.e.
        // it was snapping (not the data) that destroyed monotonicity.
        for i in 1..tight.len() {
            assert!(
                tight[i] > tight[i - 1],
                "[caret guard] constructed tight sequence must be strictly increasing \
                 BEFORE snapping. {tight:?}"
            );
        }
    });
}
