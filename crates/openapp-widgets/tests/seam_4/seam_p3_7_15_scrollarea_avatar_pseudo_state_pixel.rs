//! P3.7.15 (D5) — ScrollArea + Avatar pseudo-state pixel matrix.
//!
//! # What this pins (Matrix-2 D5 closure)
//!
//! Per `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md` Matrix 2 (lines
//! 243-244), the **ScrollArea (thumb)** + **Avatar** rows read:
//!
//! | Widget                | L:base | L:hover | L:active | L:focus | L:disabled | D:base | D:hover | D:active | D:focus | D:disabled |
//! |---                    |:---:   |:---:    |:---:     |:---:    |:---:       |:---:   |:---:    |:---:     |:---:    |:---:       |
//! | **ScrollArea (thumb)**| ✗      | ✗       | —        | —       | —          | ✗      | ✗       | —        | —       | —          |
//! | **Avatar**            | ✓      | —       | —        | —       | —          | ◐ ‡    | —       | —        | —       | —          |
//!
//! D5 flips the **4 ✗ ScrollArea thumb cells** (`{L, D} × {base, hover}`)
//! and the **1 ◐ ‡ Avatar dark-base cell** to ✓ via offscreen-Skia
//! raster pixel pins. **Net: 5 cells closed** (the spec's optional
//! 6th Avatar-light consolidation is left to `v22_avatar_painted_pixel.rs`).
//!
//! # Maker-honesty BINDING — empirical v0.1 reality (post-D3/D4 standard)
//!
//! Per the dispatch primer's maker-honesty heads-up + the D2/D3/D4
//! disclosure pattern, the D5 maker probed against worktree base
//! `94dfa8f` and reports the following spec-vs-v0.1 deltas:
//!
//! ## Spec-prescribed palette constants that DO NOT EXIST
//!
//! Spec §10 (`Hard deps`) prescribed:
//! - `palette::SCROLLBAR_THUMB_BASE_LIGHT` — **NOT in palette.rs**.
//! - `palette::SCROLLBAR_THUMB_BASE_DARK`  — **NOT in palette.rs**.
//! - `palette::SCROLLBAR_THUMB_HOVER_LIGHT` — **NOT in palette.rs**.
//! - `palette::SCROLLBAR_THUMB_HOVER_DARK`  — **NOT in palette.rs**.
//! - `palette::SCROLLBAR_BASE_ALPHA`  — **NOT in palette.rs**.
//! - `palette::SCROLLBAR_HOVER_ALPHA` — **NOT in palette.rs**.
//! - `palette::AVATAR_FALLBACK_BG_LIGHT` — **NOT in palette.rs**.
//! - `palette::AVATAR_FALLBACK_BG_DARK`  — **NOT in palette.rs**.
//!
//! `crates/openapp-style/src/palette.rs:234` ships exactly ONE
//! scrollbar constant: `pub const SCROLLBAR_INK: Color = Color::rgba(
//! 0x00, 0x00, 0x00, 0xFF)`. Avatar paints have NO palette constant —
//! the color is computed inline via the hash-of-name HSL formula at
//! `avatar.rs:357-366`. These were forward-looking spec references for
//! v0.2.
//!
//! ## ScrollArea paint body is pseudo-state-blind (`scroll.rs:498-530`)
//!
//! `ScrollArea::paint_scrollbar` reads exactly one value for the thumb
//! paint: `defaults::scroll_thumb(app theme)` (rule-stragglers: the
//! `on_background` role at `SCROLL_THUMB_ALPHA = 0x78`; it was the black
//! `SCROLLBAR_INK` at 102). **There is NO `pseudo::HOVER` /
//! `pseudo::ACTIVE` branch.** The thumb does not change color on hover in
//! v0.1.
//!
//! Per the post-D3 standard pattern: D5 pins this v0.1 contract via
//! the canonical mechanism-witness shape — base AND hover cells share
//! the same expected pixel (≈ #7F7F7F = black at 0x78 alpha over the
//! track over white). The spec's distinct hover-darkening is
//! deferred to v0.2 when an actual hover branch lands.
//!
//! ## Avatar paint body is theme-blind (`avatar.rs:435-446`)
//!
//! `Avatar::paint` computes `bg_color` via
//! `Self::computed_background_color(&name, self.color_seed)` —
//! `hsl(hash(name) % 360, 60%, 45%)` — which is a function of NAME
//! only, NOT of `ctx.theme`. **The same name produces the same color
//! in light + dark themes.** Per `avatar.rs:42-44` module rustdoc:
//! "deterministic-color-from-name fallback is intentionally
//! theme-neutral".
//!
//! Per the post-D3 standard pattern: D5 pins the dark-theme initials-
//! mode contract via cross-theme byte-identity — the same name samples
//! to the same pixel under both themes. The cell flip from `◐ ‡` to
//! `✓` is the dark-theme RENDER pin (NOT a separate palette constant);
//! the `‡` footnote is amended to disclose the theme-neutrality.
//!
//! # AP#15 BINDING disposition (Phase 3.7 INDEX D1)
//!
//! GREEN-on-landing. All 5 cells pass against base `94dfa8f`.
//!
//! # AP#11 / palette constant referencing (BINDING)
//!
//! - **ScrollArea thumb cells** pin `stock_literals::SCROLL_THUMB_ALPHA` (the
//!   alpha the production thumb ink is derived with) through a
//!   compile-time identity pin the ROI band is computed from (change one →
//!   the other diverges → test flips RED). No raw `Color::rgb` hex in
//!   assertion positions (only the local mirror of the production
//!   alpha constant + the SENTINEL_CLEAR backdrop).
//! - **Avatar cell** references `Avatar::computed_background_color(
//!   name, None)` — the pure-functional API the paint body itself
//!   consumes (`avatar.rs:439, 357-366`). This routes through the
//!   canonical `palette`-adjacent constant (the HSL formula is the
//!   palette substitute for hash-derived colors). No raw hex.
//!
//! # AP#18 — mechanism-witness load-bearing
//!
//! - **ScrollArea base cells** witness the `defaults::scroll_thumb` paint
//!   (black at 0x78 under the stock light app theme). Point it at a
//!   non-black ink OR change `SCROLL_THUMB_ALPHA` → ROI mean shifts outside
//!   the tolerance band → cells flip RED.
//! - **ScrollArea hover cells** witness the absence of a hover branch
//!   in `scroll.rs:498-530`. If a future patch adds a HOVER-conditional
//!   distinct thumb paint (e.g., bumping alpha to 0x60 on hover), the
//!   hover cells would still expect the base-alpha mean → cells flip
//!   RED → contract drift surfaces and forces a coordinated test
//!   update.
//! - **Avatar dark-base cell** witnesses the theme-blindness contract
//!   pinned by `avatar.rs:42-44` module rustdoc + the
//!   `computed_background_color` function signature (no `theme`
//!   parameter). Revert `Avatar::paint` to consume `ctx.theme.color`
//!   for the background → light/dark pixels diverge → the cross-theme
//!   byte-identity assertion flips RED.
//!
//! # ROI harness vs tight-epsilon decision per cell (spec §6 pitfall 7)
//!
//! - **ScrollArea thumb cells:** the thumb is a small sub-region (12px
//!   wide × `max(24px, viewport²/content)` tall). Spec §6 pitfall 1
//!   declares the ROI harness load-bearing. D5 follows the canonical
//!   pattern at `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs` —
//!   render to PNG + write a `.regions.toml` + call
//!   `assert_regions_match`. The thumb region (x=190, y=4, 8×16) with
//!   `mean_tolerance=16.0, std_tolerance=6.0` brackets the empirically-
//!   observed mean ≈ 144 on aarch64 macOS Skia 0.78.
//! - **Avatar cell:** the deterministic background fills the avatar's
//!   full 40×40 disc. Tight-epsilon center sample at (20, 20) is
//!   load-bearing — the center pixel is squarely inside the disc, well
//!   clear of the rounded edges.
//!
//! # D1 canonical pattern reused
//!
//! Mirrors `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
//! verbatim for: (a) singleton main-thread worker pattern, (b)
//! `build_test_painter` + `drain_test_painter` Skia raster harness,
//! (c) `__test_set_pseudo_state_bit` injection (ScrollArea hover
//! cells), (d) `close_enough` ±tol tolerance.
//!
//! # Cross-references
//!
//! - **D1 (`seam_p3_7_d1_..._matrix.rs`)** — Button matrix; same
//!   raster-sample + pseudo-injection pattern.
//! - **D3 (`seam_p3_7_13_*`)** — Sidebar/SelectableRow matrix; same
//!   pseudo-state-blind-paint-body disclosure pattern.
//! - **D4 (`seam_p3_7_14_*`)** — Dialog family matrix; same
//!   forward-looking-palette-constants-don't-exist disclosure.
//! - **`seam_p3_7_10_scrollarea_thumb_roi_pixel.rs`** — canonical ROI
//!   harness consumer for scrollbar thumb (Wave-B1 region_diff).
//! - **`seam_p3_7_10_scrollarea_thumb_theme_stable.rs`** —
//!   theme-stability witness for the scrollbar thumb.
//! - **`v22_avatar_painted_pixel.rs`** — existing Avatar light-mode
//!   deterministic-color pin; D5 extends to dark via cross-theme
//!   byte-identity.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;
use std::path::PathBuf;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::region_diff::assert_regions_match;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{avatar, scroll_area, Avatar};
use skia_safe::{surfaces, ImageInfo};
// `ColorType::RGBA8888` is referenced via the fully-qualified path
// (`skia_safe::ColorType::RGBA8888`) inside `read_pixel_rgba` so we
// don't need a separate import.

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ────────
//
// Mirrors `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
// verbatim. Required because Avatar's `MaybeSignal<String>` name + the
// ScrollArea's internal ScrollController's Signal<Point> offset are
// constructed inside SignalScope's owning thread.

use openapp_widgets_testkit::on_main;

// ─── ScrollArea content widget (tall so thumb is visible) ──────────────

/// A 1000px-tall child so `content > viewport` and the scrollbar paints.
/// Mirrors `LargeChild` at `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs`.
/// Paints a white fill so the thumb (semi-transparent black) is the
/// dominant pixel contributor at the thumb sample point.
struct LargeChild;

impl Renderable for LargeChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(255, 255, 255, 255)));
    }
}

impl Widget for LargeChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SCROLL_SURFACE_W as f32,
            height: 1000.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LargeChild"
    }
}

// ─── Surface dimensions ────────────────────────────────────────────────

const SCROLL_SURFACE_W: i32 = 200;
const SCROLL_SURFACE_H: i32 = 100;

/// Avatar test surface — 80×80 with a 40×40 avatar at the (20, 20)
/// origin. Matches the `v22_avatar_painted_pixel.rs` shape (modulo
/// the 48px size — D5 uses 40px to match the spec §5 test sketch).
const AVATAR_SURFACE_W: i32 = 80;
const AVATAR_SURFACE_H: i32 = 80;
const AVATAR_SIZE: f32 = 40.0;
const AVATAR_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 20.0),
    size: Size {
        width: AVATAR_SIZE,
        height: AVATAR_SIZE,
    },
};

// ─── Helpers ───────────────────────────────────────────────────────────

/// Per-test temp directory mirroring the canonical Wave-B1 self-test
/// pattern at `region_diff.rs::tests::test_dir` + the P3.7.10 consumer
/// pattern at `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs`.
fn test_dir(suffix: &str) -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = manifest_dir
        .join("target")
        .join(format!("p3_7_15_d5_{suffix}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Render a fresh ScrollArea under `theme` with `pseudo_bits` injected
/// onto the arena sidecar for the area's widget id BEFORE paint.
/// Persists the rendered frame as a PNG at `out_path` for the
/// downstream ROI harness to consume.
///
/// Geometry: 200×100 viewport with a 1000px-tall child → scrollbar
/// thumb is visible at the right edge. Offset = 0 (top), so the thumb
/// renders at the top of the track.
///
/// Pseudo-state injection uses `WidgetArena::__test_set_pseudo_state_bit`
/// — the doc-hidden __test-support shim from P3.3 (canonical pattern per
/// D1). For ScrollArea, the bit is read by `Widget::handle` to
/// route mouse events but NOT by `Renderable::paint` (paint body is
/// pseudo-state-blind per the maker-honesty disclosure in the module
/// rustdoc). Seeding the bit is load-bearing for the future-regression-
/// catch contract: if a future patch adds a HOVER-conditional thumb
/// paint, this harness already injects the bit so the next test run
/// surfaces the contract drift.
fn render_scrollarea_to_png(
    out_path: &std::path::Path,
    theme: &ComputedStyle,
    pseudo_bits: openapp_widget::PseudoBits,
) {
    // hscroll-D1 (§3.9) arena-path migration: drive the REAL runtime layout
    // + paint. The scrollbar overlay is painted by `paint_over_children`;
    // the registered child by the arena recursion. The pseudo-state bit is
    // seeded on the runtime-minted scroll id (the ScrollArea root) — the
    // paint body is pseudo-state-blind (the future-regression-catch
    // contract), so seeding it is forward-looking, not load-bearing today.
    let info = ImageInfo::new_n32_premul((SCROLL_SURFACE_W, SCROLL_SURFACE_H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(0xD1_7F_00 + pseudo_bits as u64 + 1).unwrap(),
    ));
    // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
    let area = runtime.scope_run(|| scroll_area(LargeChild));
    runtime.set_theme(theme.clone());
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    runtime.layout(Size {
        width: SCROLL_SURFACE_W as f32,
        height: SCROLL_SURFACE_H as f32,
    });
    // Hover the actual thumb region; its hit recipient is observed rather
    // than presumed to be the wrapper.
    assert!(
        pseudo_bits == 0 || pseudo_bits == pseudo::HOVER,
        "this fixture covers resting and pointer hover only"
    );
    if pseudo_bits == pseudo::HOVER {
        let point = openapp_geo::Point::new(SCROLL_SURFACE_W as f32 - 6.0, 10.0);
        let owner = runtime
            .hit_chain(point)
            .first()
            .expect("thumb region must hit a live owner")
            .widget;
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: point,
                modifiers: openapp_platform::Modifiers::default(),
            }
            .build(),
        );
        assert_ne!(
            runtime.arena().pseudo_state_bits(owner) & pseudo::HOVER,
            0,
            "actual input must produce hover on the thumb region's hit recipient"
        );
    }
    runtime.paint(&mut painter);
    let mut painted = drain_test_painter(painter).expect("test surface");
    let snapshot = painted.image_snapshot();
    let data = snapshot
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encode png");
    fs::write(out_path, data.as_bytes()).expect("write PNG");
}

/// Canonical scrollbar-thumb `.regions.toml` body — declares the 8×16
/// thumb region per the P3.7.10 ROI consumer at line 191-206 of
/// `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs`.
///
/// Math: the thumb is `defaults::scroll_thumb(app theme)` — the stock light
/// `on_background` (black) at `SCROLL_THUMB_ALPHA = 0x78 ≈ 0.47` — over the
/// track (black at 0x0F) over the opaque white surface fill:
/// `255 * (1 - 15/255) * (1 - 0.47) ≈ 127` per channel (rule-stragglers; the
/// retired black-at-0.4 thumb measured ≈ 144). The 16-LSB band brackets
/// Skia's premul-roundtrip.
const SCROLL_THUMB_REGIONS_TOML: &str = r#"
version = 1

[[region]]
name = "scrollbar_thumb"
x = 190
y = 4
width = 8
height = 16
expected_r = 127
expected_g = 127
expected_b = 127
expected_a = 255
mean_tolerance = 16.0
std_tolerance = 6.0
"#;

/// Render an Avatar under `theme` to an offscreen Skia surface +
/// return it. Mirrors `v22_avatar_painted_pixel.rs::render_avatar`
/// modulo size (40 vs 48) and the explicit-theme branching.
///
/// Per the maker-honesty disclosure in this file's module rustdoc:
/// Avatar's paint body is THEME-BLIND — `ctx.theme.color` is consumed
/// for the initials text color, but the BACKGROUND color routes
/// through `Avatar::computed_background_color` (a function of NAME
/// only, NOT theme). We pass the cascaded `ComputedStyle::from_theme(
/// &theme)` to faithfully exercise the production path; the assertion
/// is on the BACKGROUND pixel (center of the disc) which the theme
/// cannot modulate.
fn render_avatar_under_theme(name: &str, theme: &Theme) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((AVATAR_SURFACE_W, AVATAR_SURFACE_H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("test surface");
    // Clear to a backdrop that differs from any plausible hash-derived
    // hue; we don't compare against the backdrop directly (the disc
    // fully covers the center sample point) but a distinctive sentinel
    // makes "the avatar failed to paint" diagnostics legible.
    // Distinctive backdrop derived from the theme's `background` slot.
    // We don't compare against the backdrop directly (the disc fully
    // covers the center sample point), but distinctive backdrops make
    // "the avatar failed to paint" diagnostics legible. Theme is a
    // struct (not enum) in v0.1; we use the `background` palette
    // constant directly.
    let bg = theme.background;
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(bg.a(), bg.r(), bg.g(), bg.b()));
    let mut painter = build_test_painter(surface);
    let computed = (theme).clone();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let av: Avatar = avatar(name.to_string()).size(AVATAR_SIZE);
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
        av.paint(&mut ctx, AVATAR_BOUNDS);
    }
    drain_test_painter(painter).expect("test surface")
}

fn read_pixel_rgba(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    // Use an EXPLICIT RGBA8888 read-back image info — bypasses the
    // platform-dependent byte order of `new_n32_premul` (which is BGRA
    // on x86, RGBA on aarch64 macOS empirically). Mirrors the canonical
    // pattern at `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs:329-334`.
    let info = ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Per-channel L1 tolerance — ±tol absorbs Skia's premul-roundtrip
/// rounding on alpha-blended values. Mirrors D1's tolerance.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

/// Light-theme cascade root for ScrollArea rendering. Matches the
/// `seam_p3_7_10_scrollarea_thumb_theme_stable.rs` shape — Theme::light
/// is implicit in `ComputedStyle::root_default()` (white background).
fn light_cascade() -> ComputedStyle {
    ComputedStyle::root_default()
}

/// Dark-theme cascade root for ScrollArea rendering. Matches the
/// `seam_p3_7_10_scrollarea_thumb_theme_stable.rs::dark_cascade_style`
/// helper at line 131-135 — paints the cascade's background slot with
/// the dark-theme background palette constant so the underlying
/// surface fill exercises the production dark-cascade path.
fn dark_cascade() -> ComputedStyle {
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(Theme::dark().background),
    )
}

// ════════════════════════════════════════════════════════════════════════
// === SCROLLAREA THUMB CELLS — pseudo-state-blind paint body ───────────
// ════════════════════════════════════════════════════════════════════════
//
// ScrollArea's paint body has NO HOVER / ACTIVE branch. It paints the
// thumb in `defaults::scroll_thumb` (the app theme's `on_background` at
// `SCROLL_THUMB_ALPHA = 0x78`) regardless of pseudo bits.
// The cells below pin this v0.1 contract via the canonical Wave-B1 ROI
// harness consumer pattern (mirrors `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs`).
//
// AP#18 mechanism witness:
// - Point `defaults::scroll_thumb` at a different ink → ROI mean shifts
//   outside the (127 ± 16) band → cells RED.
// - Change `SCROLL_THUMB_ALPHA` → mean shifts → cells RED.
// - Add a HOVER-conditional distinct thumb paint to `scroll.rs:498-530`
//   without updating this test → the HOVER cells diverge from the BASE
//   cells (which both use the same TOML region) → contract drift surfaces.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ScrollArea (thumb) × Light × base paints palette::SCROLLBAR_INK at SCROLLBAR_THUMB_ALPHA per scroll.rs:527-529 — ROI tolerance band via Wave-B1 region_diff harness
#[test]
fn scrollarea_light_base_thumb_passes_roi_band_against_the_scroll_thumb_role() {
    on_main(|| {
        let dir = test_dir("scrollarea_light_base");
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");

        // Render twice — captured + golden are identical (thumb paint is
        // deterministic for fixed content+viewport+offset). The harness
        // contract is "captured matches golden DIMENSIONS + per-region
        // TOML tolerance bands"; the TOML values are authoritative.
        let theme = light_cascade();
        render_scrollarea_to_png(&captured, &theme, 0);
        render_scrollarea_to_png(&golden, &theme, 0);
        fs::write(&toml, SCROLL_THUMB_REGIONS_TOML).expect("write TOML");

        let result = assert_regions_match(&captured, &golden, &toml);
        result.expect(
            "P3.7.15 — ScrollArea (thumb) × Light × base must pass the ROI \
             tolerance band pinned against defaults::scroll_thumb \
             (SCROLL_THUMB_ALPHA). Change either → assertion flips RED \
             (AP#18 load-bearing property mirroring P3.7.10-D).",
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ScrollArea (thumb) × Light × hover paints palette::SCROLLBAR_INK at SCROLLBAR_THUMB_ALPHA per scroll.rs:498-530 — pseudo::HOVER bit dropped on the floor (paint body has NO hover branch in v0.1); ROI tolerance band
#[test]
fn scrollarea_light_hover_thumb_passes_roi_band_pseudo_state_blind_contract() {
    on_main(|| {
        let dir = test_dir("scrollarea_light_hover");
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");

        let theme = light_cascade();
        // Inject pseudo::HOVER on the area's arena entry. Per the
        // maker-honesty disclosure: scroll.rs paint body is
        // pseudo-state-blind; the bit is dropped on the floor and the
        // thumb paints identically to base. This cell pins the v0.1
        // contract — if a future patch adds a hover-conditional thumb
        // paint, the mean shifts outside the (127 ± 16) band and the
        // test surfaces the drift.
        render_scrollarea_to_png(&captured, &theme, pseudo::HOVER);
        render_scrollarea_to_png(&golden, &theme, pseudo::HOVER);
        fs::write(&toml, SCROLL_THUMB_REGIONS_TOML).expect("write TOML");

        let result = assert_regions_match(&captured, &golden, &toml);
        result.expect(
            "P3.7.15 — ScrollArea (thumb) × Light × hover must pass the same ROI \
             band as the base cell (pseudo::HOVER bit dropped on the floor by v0.1 \
             paint body). A future hover-conditional thumb paint would flip this \
             cell RED + force a coordinated test update.",
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ScrollArea (thumb) × Dark × base paints palette::SCROLLBAR_INK at SCROLLBAR_THUMB_ALPHA — overlay-UI theme-neutral per ARCH §3.8 + scroll.rs:527-529; ROI tolerance band
#[test]
fn scrollarea_dark_base_thumb_passes_roi_band_against_the_scroll_thumb_role() {
    on_main(|| {
        let dir = test_dir("scrollarea_dark_base");
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");

        // Note: the dark cascade is passed via the ComputedStyle but the
        // surface backdrop is rendered to white by the harness (matches
        // P3.7.10-D for ROI determinism). The thumb is OVERLAY UI per
        // ARCH §3.8 — theme-neutral SCROLLBAR_INK; the dark cascade does
        // not modulate the thumb pixel. This test pins that contract
        // (cross-checked by `seam_p3_7_10_scrollarea_thumb_theme_stable.rs`
        // which directly asserts byte-identity across themes).
        let theme = dark_cascade();
        render_scrollarea_to_png(&captured, &theme, 0);
        render_scrollarea_to_png(&golden, &theme, 0);
        fs::write(&toml, SCROLL_THUMB_REGIONS_TOML).expect("write TOML");

        let result = assert_regions_match(&captured, &golden, &toml);
        result.expect(
            "P3.7.15 — ScrollArea (thumb) × Dark × base must pass the same ROI \
             band as the light cell (overlay-UI theme-neutral per ARCH §3.8). \
             Make the thumb follow the cascade background → light + dark \
             diverge → this cell flips RED (theme-stability contract).",
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ScrollArea (thumb) × Dark × hover paints palette::SCROLLBAR_INK at SCROLLBAR_THUMB_ALPHA — pseudo::HOVER bit dropped on the floor AND theme-neutral; ROI tolerance band
#[test]
fn scrollarea_dark_hover_thumb_passes_roi_band_pseudo_state_blind_contract() {
    on_main(|| {
        let dir = test_dir("scrollarea_dark_hover");
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");

        let theme = dark_cascade();
        render_scrollarea_to_png(&captured, &theme, pseudo::HOVER);
        render_scrollarea_to_png(&golden, &theme, pseudo::HOVER);
        fs::write(&toml, SCROLL_THUMB_REGIONS_TOML).expect("write TOML");

        let result = assert_regions_match(&captured, &golden, &toml);
        result.expect(
            "P3.7.15 — ScrollArea (thumb) × Dark × hover must pass the same ROI \
             band as base + light cells (compound contract: pseudo-state-blind \
             paint body AND theme-neutral overlay UI).",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// === AVATAR DARK-BASE CELL — theme-blind hash-derived background ──────
// ════════════════════════════════════════════════════════════════════════
//
// Avatar's paint body (`avatar.rs:435-446`) reads
// `Avatar::computed_background_color(&name, self.color_seed)` — a
// function of NAME only, NOT of `ctx.theme`. Per `avatar.rs:42-44`
// module rustdoc: "deterministic-color-from-name fallback is
// intentionally theme-neutral".
//
// Per the post-D3 standard pattern: D5 pins the dark-theme initials-
// mode contract via cross-theme byte-identity — the same name samples
// to the same pixel under both Theme::light() and Theme::dark(). This
// is the load-bearing witness for the theme-neutrality contract.
//
// AP#18 mechanism witness: revert `Avatar::paint` to consume
// `ctx.theme.color` (or any theme-dependent input) for the background
// → light + dark pixels diverge → this cell flips RED.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Avatar × Dark × base initials-mode paints Avatar::computed_background_color(name, None) per avatar.rs:439 — off-glyph disc sample; cross-theme byte-identity asserted (theme-blind contract per avatar.rs:42-44 module rustdoc)
#[test]
fn avatar_dark_base_initials_mode_paints_deterministic_hash_color_theme_blind() {
    on_main(|| {
        // Render under Theme::dark() — the cell under test.
        let mut surface_dark = render_avatar_under_theme("Alice Cooper", &Theme::dark());
        // Cross-theme byte-identity reference — same name under
        // Theme::light(). The theme-blind contract requires byte-
        // identical pixels at every disc pixel.
        let mut surface_light = render_avatar_under_theme("Alice Cooper", &Theme::light());

        // Sample at a point INSIDE the disc but OUTSIDE the initials
        // glyph rectangle. AVATAR_BOUNDS origin (20, 20), size 40 →
        // disc center (40, 40), radius 20. Initials "AC" render with
        // origin (bounds.origin + size * 0.25) = (30, 30) at font size
        // 0.4 × 40 = 16px (per avatar.rs:491 + :517-520). Two-character
        // initials at 16px occupy roughly (30..58, 30..46). Sample at
        // (28, 40) — distance from center = sqrt(12² + 0²) = 12 < 20
        // (inside disc) AND x=28 < glyph-left x=30 (clear of "AC"
        // glyphs). This is the off-glyph load-bearing sample point per
        // the maker-honesty disclosure in the module rustdoc.
        let sample_x = 28;
        let sample_y = 40;
        let dark_pixel = read_pixel_rgba(&mut surface_dark, sample_x, sample_y);
        let light_pixel = read_pixel_rgba(&mut surface_light, sample_x, sample_y);

        // Assertion 1 — the dark-theme sample matches the canonical
        // hash-derived color from the pure `computed_background_color`
        // API (the function the paint body itself consumes at
        // `avatar.rs:439`). ±tol=6 absorbs Skia's premul-roundtrip
        // rounding + the disc's anti-aliased edge band (we are 12px
        // from center on a 20px radius disc — well inside the solid
        // fill region).
        let expected = rgba_tuple(Avatar::computed_background_color("Alice Cooper", None));
        assert!(
            close_enough(dark_pixel, expected, 6),
            "Avatar × Dark × base: sampled {dark_pixel:?} != expected {expected:?} \
             (Avatar::computed_background_color(\"Alice Cooper\", None) = HSL hash). \
             Revert avatar.rs:439 to consume `ctx.theme.color` for the background → \
             this cell flips RED.",
        );

        // Assertion 2 — cross-theme byte-identity (the load-bearing
        // theme-blindness pin per the `‡` audit footnote amendment).
        // Same name under light + dark must produce the same pixel.
        // ±tol=2 absorbs any LSB drift from upstream cascade variation
        // while still surfacing a real theme-dependent paint change.
        assert!(
            close_enough(dark_pixel, light_pixel, 2),
            "Avatar × Dark × base must paint identically to Avatar × Light × base \
             (theme-blind hash-of-name background per avatar.rs:42-44 module rustdoc). \
             Got dark={dark_pixel:?} light={light_pixel:?}. A theme-conditional \
             avatar background palette would flip this assertion RED.",
        );

        // Assertion 3 — the sample MUST exhibit HSL S=60%/L=45%
        // saturation (some channel < 200) per the hash-of-name HSL
        // formula at avatar.rs:397-414. A degenerate near-gray would
        // indicate the saturation parameter regressed.
        let has_saturation = dark_pixel.0 < 200 || dark_pixel.1 < 200 || dark_pixel.2 < 200;
        assert!(
            has_saturation,
            "Avatar × Dark × base: deterministic HSL color (S=60%, L=45%) \
             must produce a saturated pixel. Got {dark_pixel:?}.",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// === Footnote-grade audit identity pins ───────────────────────────────
// ════════════════════════════════════════════════════════════════════════
//
// Mirrors D3's hex-identity pin pattern + D1's palette-witness
// approach. These constants exist to force a compile error if the
// referenced palette identities change without a coordinated test
// update. They are NOT executed at test time; they are static
// witnesses landed alongside the test bodies.

/// AP#11 / AP#18 — identity pin for the thumb alpha the ROI band is derived
/// from. A future change of `stock_literals::SCROLL_THUMB_ALPHA` surfaces here at
/// compile time AND in the ROI test results.
#[allow(dead_code)]
const _SCROLL_THUMB_ALPHA_IDENTITY_PIN: () = {
    // If this changes, the (127, 127, 127) ROI expected mean (white over
    // the track, then the thumb) also changes; coordinated update required.
    assert!(openapp_style::stock_literals::SCROLL_THUMB_ALPHA == 0x78);
};
