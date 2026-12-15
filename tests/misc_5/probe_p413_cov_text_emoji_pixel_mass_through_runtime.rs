//! P4.13 COVERAGE probe — a complex-script (EMOJI) `Text` widget paints a
//! substantial mass of NON-BACKGROUND ink through the production Runtime:
//! the emoji glyph actually reaches the framebuffer, not just sane metrics.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS. Every prior end-to-end TEXT
//! pixel probe (T7 `probe_p413_text_pixel_rows`, `…_text_paint_divergence`)
//! and every demo-app golden harness renders **Latin** labels. The handful
//! of emoji/CJK/RTL tests in the suite are all **metrics / shaping /
//! caret**-level (`openapp-text` `TextLayoutEngine`, font-fallback,
//! caret grapheme nav) — none drives a complex-script glyph through
//! `Text::paint → draw_paragraph_cached → Skia Surface` to the real
//! framebuffer. This probe closes that gap: a single large emoji must
//! deposit a substantial ink mass on the headless backbuffer.
//!
//! # Seam (re-derived by grep on this worktree — phase4.13-tests)
//!
//!   `text("\u{1F600}").font_size(48.0)`
//!     → `Text` builder            (crates/openapp-widgets/src/text.rs:520)
//!     → `Text::font_size`         (text.rs:242)
//!   `WidgetApp::new(Box::new(widget))`
//!     → `HeadlessHarness::new(app, size)`  (crates/openapp-platform/src/headless.rs:259)
//!     → `HeadlessHarness::tick_n(2)`       (headless.rs:553 → :486 `tick`)
//!       → `App::draw(MAIN, &mut SkiaPainter, size)`
//!         → `Runtime::layout` (tight root viewport) → leaf flex placement
//!         → `Runtime::paint` → `paint_subtree`
//!           → `Text::paint` → `with_cached_paragraph` → `build_paragraph`
//!             → Skia shaping (color-emoji fallback in the FontCollection)
//!             → `painter.draw_paragraph_cached(arc, bounds.origin)` →
//!                glyph pixels on the harness's owned `skia_safe::Surface`.
//!       → `framebuffer_rgba` / `count_non_background_pixels`
//!                                          (headless.rs:618 / :715)
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! The whole-frame count of pixels that differ from the (corner-sampled)
//! window background by more than a small tolerance must exceed a modest
//! floor (`INK_FLOOR`). A 48px emoji that rasterizes — even rendered
//! monochrome via a B/W fallback face rather than the color COLR/sbix
//! table — covers many hundreds of pixels. If the count is near zero, the
//! complex glyph never reached the framebuffer: a RED witness that the
//! production paint path drops emoji ink (tofu/missing-glyph collapse, an
//! empty fallback, or a paint short-circuit). This is the inverse of a
//! vacuous assertion — it would fire if emoji rendering regressed to a
//! blank cluster.
//!
//! The window is sized generously (one 48px line ≪ the viewport height) so
//! a near-zero result CANNOT be blamed on DEFECT-A flex-shrink height
//! crush squeezing the single short widget — the line has ample room.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if the emoji rasterizes (hundreds+ of
//! non-background pixels). A near-zero count is a VALID RED witness that
//! complex glyphs do not reach the framebuffer. No assertion weakening,
//! no `#[ignore]`, no band-aid, regardless of outcome.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! - `tests/probe_p413_text_pixel_rows.rs` (T7) and
//!   `tests/probe_p413_text_paint_divergence.rs` — Latin-only labels.
//! - `tests/probe_p413_cov_text_color_blue_through_runtime.rs` and the
//!   sibling `…_cov_text_*` pixel probes — Latin "ABC" / coverage glyphs.
//! - `crates/openapp-text/tests/probe_2/probe_p413_cov_text_emoji_zwj_family_shapes_sane_metrics.rs`,
//!   `…_multi_script_per_script_metrics.rs`, `font_fallback_multi_script.rs` —
//!   METRICS/shaping only; never construct a `HeadlessHarness` or read a
//!   framebuffer.
//! No existing test asserts EMOJI (or any complex-script) ink at the
//! pixel level through the production Runtime.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `text` builder: crates/openapp-widgets/src/text.rs:520;
//!   `font_size`: text.rs:242.
//! - `HeadlessHarness`: crates/openapp-platform/src/headless.rs:196;
//!   `new` (:259), `tick_n` (:553), `physical_size` (:327),
//!   `pixel_at` (:640), `framebuffer_rgba` (:618),
//!   `count_non_background_pixels` (:715).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Comfortably large in BOTH dimensions so
/// the single 48px emoji line sits well clear of the corners and there is
/// no flex-shrink height crush conflating the result with DEFECT A —
/// one line ≪ `WIN_H`.
const WIN_W: f32 = 400.0;
const WIN_H: f32 = 200.0;

/// Body font size — large enough that a rasterized emoji covers a sizeable
/// pixel area (several thousand physical px at this size, even before
/// HiDPI scaling), keeping us comfortably above `INK_FLOOR` when the glyph
/// renders at all.
const FONT_SIZE: f32 = 48.0;

/// The content: U+1F600 GRINNING FACE — a single, ubiquitous emoji
/// codepoint that exercises the complex-script / color-font fallback path
/// rather than the base Latin face.
const EMOJI: &str = "\u{1F600}";

/// Per-channel tolerance for "is this pixel the window background?". Small
/// — the window-clear is a solid fill; emoji ink (color OR a monochrome
/// fallback) differs from it by far more than this.
const BG_TOLERANCE: u8 = 8;

/// Minimum whole-frame non-background pixel count for GREEN. A 48px emoji
/// that rasterizes deposits many hundreds-to-thousands of ink pixels; 200
/// is a deliberately modest floor that is unreachable by readback noise or
/// a stray anti-alias speckle, yet trivially cleared by a real glyph. A
/// count below this is the RED witness (the emoji never reached the
/// framebuffer).
const INK_FLOOR: u32 = 200;

#[test]
fn emoji_text_paints_substantial_ink_mass_through_runtime() {
    on_main(|| {
        // ── Build the production-shape body + harness. ───────────────
        let widget = || WidgetApp::root(text(EMOJI).font_size(FONT_SIZE));
        let app = WidgetApp::new(widget);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // First tick: registration-time side effects + first cache MISS
        // (the closure runs, shaping the emoji into the cached Paragraph).
        // Second tick: steady-state paint exercising the cache-HIT path.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();

        // Sample the window background from a far corner the single short
        // emoji line never reaches (top-right corner). The emoji is laid
        // out at the top-left origin, so the top-right corner is safe
        // backdrop.
        let bg = harness.pixel_at(pw - 2, 1);

        // ── The load-bearing measurement: whole-frame ink mass. ──────
        let ink = harness.count_non_background_pixels(0, 0, pw, ph, bg, BG_TOLERANCE);

        // Diagnostic geometry for a RED failure: how big is the frame, and
        // what did the background sample look like.
        assert!(
            ink >= INK_FLOOR,
            "[probe cov:text_emoji_pixel_mass — emoji ink NOT reached] only {ink} \
             non-background pixels (tolerance {BG_TOLERANCE}) in the whole {pw}x{ph} \
             framebuffer; need ≥{INK_FLOOR}. The 48px emoji '{EMOJI}' (U+1F600) did NOT \
             deposit a substantial ink mass through the production Runtime paint path. \
             Background corner = {bg:?}. \
             A near-zero count means the complex glyph never rastered: a missing-glyph / \
             tofu collapse, an empty color-font fallback in the FontCollection, or a \
             paint short-circuit in Text::paint → draw_paragraph_cached. The window is \
             {WIN_W}x{WIN_H} logical — one {FONT_SIZE}px line has ample vertical room, so \
             this is NOT a DEFECT-A flex-shrink height crush."
        );
    });
}
