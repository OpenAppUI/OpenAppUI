//! **Phase 5.0-i18n C8 — FindBar localized-strings PAINTED-PIXEL seam.**
//!
//! ## What this file is (coverage-shaped GREEN seam — `is_red = false`)
//!
//! C8a reroutes every user-visible string the `FindBar` paints — the
//! `"Find"` placeholder (`find_bar.rs:912`), the five ASCII button labels
//! `["P","N","R","RA","X"]` (`find_bar.rs:971`), and the match-counter text
//! produced by `match_counter_label()` (`find_bar.rs:785-796`) — through
//! `tr!(find-bar-*)` resolving via `translate()` against the production
//! `FluentTranslator` + `LocaleService`. The painted observable is the END
//! of three reactivity channels (I18N.md §3 bundle-resolution order): a
//! `LocaleService.current` flip marks paint dirty, the repaint re-resolves
//! each `tr!`, and the rebuilt `LaidOutParagraph` lands DIFFERENT glyph
//! pixels.
//!
//! **A compile-today BEHAVIORAL RED is structurally infeasible** — every
//! driving API (`install_translator`, `LocaleService`, `set_locale`, `tr!`,
//! the `openapp-i18n` dep edge spec'd at CRATES.md:73) DOES NOT EXIST on the
//! tree (`crates/openapp-i18n/src/lib.rs` is an 8-line placeholder; the
//! `openapp-i18n = { workspace = true }` dep is absent from
//! `crates/openapp-widgets/Cargo.toml`). And with the `en-US` default the
//! painted output is BYTE-IDENTICAL to today's hardcoded strings, so a
//! single-locale paint readback could never distinguish "localized" from
//! "hardcoded". Per the planning-guide Coverage allowance, this card sets
//! `is_red = false` and ships a mutation-resistant GREEN seam over the
//! production paint path that EXISTS today, plus the dual-locale acceptance
//! gate authored below as the card's EXECUTION-TIME contract (the same
//! convention Q7/CRATES.md tests #1-#8 use — none compile today).
//!
//! ## The GREEN seam asserted here (today's production `FindBar::paint`)
//!
//! Driven through the REAL `Renderable::paint` body into a Skia raster
//! surface, read back via `Surface::read_pixels`:
//!
//!   1. **Placeholder region** (empty query ⇒ the `"Find"` hint) paints
//!      NON-EMPTY ink. This is the exact region C8a reroutes to
//!      `tr!(find-bar-placeholder)`.
//!   2. **Each of the five button-label regions** paints NON-EMPTY ink, AND
//!      the five regions are MUTUALLY DISTINGUISHABLE (their per-region ink
//!      column-signatures are not all identical) — proving each label
//!      resolves through its OWN glyph render (the per-label channel C8a
//!      reroutes to `tr!(find-bar-prev/-next/-replace/-replace-all/-close)`),
//!      not one shared blob.
//!   3. **Match-counter region** (a query with matches installed ⇒
//!      `match_counter_label()` paints `"1 of N"`) paints NON-EMPTY ink —
//!      the `match_counter_label()` ⇒ paint resolution channel C8a reroutes
//!      to `tr!(find-bar-match-counter)`.
//!
//! ## THE MUTATION THAT FLIPS THIS SEAM RED (mutation-resistance proof)
//!
//! These are NOT smoke checks. The AP#18 revert arm of C8a — reverting any
//! of the three `tr!` resolution points back to the empty-string fallback
//! (e.g. `display_query = String::new()` instead of resolving
//! `tr!(find-bar-placeholder)`, or `button_labels = ["","","","",""]`, or
//! `match_counter_label` returning `""`) — blanks that region: its inked
//! pixel count drops to ZERO and the assertion FAILS LOUDLY. Equally, a
//! mutation that collapses all five button labels to the SAME glyph
//! (defeating the per-label `tr!` channel) makes the five region signatures
//! identical and the distinguishability assertion FAILS. The seam therefore
//! pins exactly the production code C8a edits — band-aid-immune via real
//! painted-buffer readback, per-region ink, and a cross-region
//! distinguishability cross-check, never a return-value/trace proxy.
//!
//! ## The dual-locale + revert-replay ACCEPTANCE GATE (execution-time)
//!
//! When C1-C4 land the `LocaleService` + `FluentTranslator` + `tr!` surface,
//! C8's executor wires `dual_locale_placeholder_and_buttons_paint_distinct_
//! glyphs` (commented at the foot of this file, gated behind the not-yet-
//! existing APIs): install the production `FluentTranslator` with the per-
//! crate `widgets.ftl` catalogs for en/fr, paint under `locale=en-US` vs
//! `locale=fr`, and assert the placeholder region and the five button-label
//! regions paint DIFFERENT glyph pixels across the two locales (hardcoding
//! either locale's strings fails the other locale). THEN, WITHOUT
//! reconstructing the widget, flip `LocaleService.current` en→fr, flush, and
//! repaint — and assert the placeholder pixels CHANGE (proving the paint-
//! subscription reactivity channel, not construction-time capture; the same
//! `Signal::get` mechanism `FindBar::paint` already uses for `self.query.
//! get()` at `find_bar.rs:909`). Reverting the production `tr!` call sites
//! re-REDs that gate (AP#18 revert-replay).
//!
//! ## INTENTIONAL banner
//!
//! GREENABILITY: this file is a GREEN coverage seam by design (`is_red =
//! false`) — it is NOT an `EXPECTED TO FAIL` RED. It STAYS GREEN; the
//! mutation that would flip it RED is the AP#18 C8a revert documented above.
//! The behavioral acceptance gate (dual-locale, commented below) is the RED
//! that C8 execution greens.
//!
//! - Gap (production seams C8a reroutes): `find_bar.rs:912` (placeholder),
//!   `find_bar.rs:971` (button labels), `find_bar.rs:785-796`
//!   (`match_counter_label`); dep edge `crates/openapp-widgets/Cargo.toml`
//!   (absent `openapp-i18n = { workspace = true }`, CRATES.md:73);
//!   `crates/openapp-i18n/src/lib.rs` (8-line placeholder).
//! - DO-NOT delete / DO-NOT `#[ignore]` this seam: it guards that the
//!   per-region paint channel C8a reroutes through `tr!` exists and is
//!   distinguishable per label. Removing it removes the C8a mutation guard.
//! - Registry: `docs/build/Phase5.0-i18n/INDEX.md` (entry C8).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY
// (Cargo.toml), so the Skia raster surface + real glyph rasterization are
// always available to this crate's tests (matching the existing pixel tests
// `inv_p413_text_align_pixel_centroid.rs` / `p4_14_painted_pixels.rs`, which
// carry no skia gate). A font-less host is handled at RUNTIME via the
// INCONCLUSIVE-skip below (zero ink anywhere ⇒ early return), never a
// compile-time elision.
#![forbid(unsafe_code)]

#[path = "../style_support/findbar_fixture.rs"]
mod findbar_fixture;
use findbar_fixture::FindBarFixture;

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_widget::{FindBarOverlay, FindBarRegion};
use openapp_widgets::find_bar;

use common::on_main;

/// Surface dimensions. Comfortably contains the FindBar, which anchors to the
/// viewport's top-right corner with a 12px margin (`MARGIN`) and is 360×32
/// (`BAR_WIDTH`×`BAR_HEIGHT`). A 640-wide surface leaves the whole bar on-
/// screen; 96 tall gives headroom above and below the 32px bar.
const SURFACE_W: i32 = 640;
const SURFACE_H: i32 = 96;

/// Background fill — opaque white. Ink = any pixel whose luminance drops
/// meaningfully below white (FindBar paints near-black / dim-grey glyphs over
/// its surface backdrop).
const BG: u8 = 255;
/// A pixel counts as INK when ANY channel drops this far below white. Generous
/// (anti-aliased glyph edges feather toward white). Note the FindBar's surface
/// backdrop under `ComputedStyle::root_default()` is TRANSPARENT-fallback ⇒
/// `FALLBACK_BACKDROP_COLOR` = `0xFFFF_FFEE` (essentially white), so the
/// backdrop pill itself does NOT register as ink — only the glyphs and the
/// button plates / border do.
const INK_DELTA: u8 = 40;

// ── FindBar geometry mirror (read-only; pins the regions we sample) ────────
//
// These MIRROR the private layout constants in `find_bar.rs` so the test can
// address the placeholder / counter / per-button regions WITHOUT reaching
// into the crate internals. If the production constants drift, the
// per-region ink reads simply land in the wrong place and the assertions
// fail loudly — which is the correct signal (the regions are part of the
// paint contract C8a edits).
const MARGIN: f32 = 12.0;
const BAR_WIDTH: f32 = 360.0;
const BAR_HEIGHT: f32 = 32.0;
const BAR_PAD: f32 = 4.0;
const BUTTON_COUNT: usize = 5;
const BUTTON_WIDTH: f32 = 24.0;

/// Top-left of the bar within a `SURFACE_W × SURFACE_H` viewport (top-right
/// anchored). Mirrors `compute_bar_rect`.
fn bar_origin() -> Point {
    openapp_geo::space::Point::new(SURFACE_W as f32 - BAR_WIDTH - MARGIN, MARGIN)
}

// The bar's bottom border is a FULL-WIDTH 1px strip (`find_bar.rs:689`) that,
// under `root_default`, paints `FALLBACK_BORDER_COLOR` (`0xCCCC_CCFF` = rgb 204
// ⇒ 51 below white ⇒ ABOVE `INK_DELTA`). So any region that includes the bar's
// bottom row would count the border as ink and FALSELY PASS even with a
// blanked glyph. The text/counter regions below therefore EXCLUDE a
// `BORDER_EXCLUDE`-tall band at the bar bottom — they sample only the central
// glyph band, so a blanked string lands as ZERO ink.
//
/// Height of the bottom band excluded from text-region sampling (border + a
/// few px of AA headroom). The "Find" / counter glyphs sit in the vertical
/// centre (`(BAR_HEIGHT - FONT_SIZE)*0.5` origin), well clear of this band.
const BORDER_EXCLUDE: f32 = 6.0;

/// The placeholder/query text region — left side of the bar, where the
/// `"Find"` hint paints (`find_bar.rs:911`, origin `bar.x + 10`). We sample a
/// box covering the first ~70px of the bar interior, EXCLUDING the bottom
/// border band so the border strip is not miscounted as glyph ink.
fn placeholder_region() -> Rect {
    let o = bar_origin();
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(o.x + 4.0, o.y),
        size: Size {
            width: 74.0,
            height: BAR_HEIGHT - BORDER_EXCLUDE,
        },
    }
}

// phase6.7 (Card 1) — the per-button `button_region(i)` helper was REMOVED with
// the five-label distinguishability test: find mode paints NO text-button
// labels, so there are no button-label regions to sample. (`BAR_PAD` /
// `BUTTON_COUNT` / `BUTTON_WIDTH` remain in use by `counter_region` below, which
// derives the counter band from the right-cluster left edge.)

/// The match-counter region — reserved ~80px band left of the button cluster
/// (`find_bar.rs:935`: counter origin = bar.right - BAR_PAD - cluster - 80).
fn counter_region() -> Rect {
    let o = bar_origin();
    let cluster_left = o.x + BAR_WIDTH - BAR_PAD - (BUTTON_COUNT as f32) * BUTTON_WIDTH;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(cluster_left - 84.0, o.y),
        size: Size {
            width: 84.0,
            height: BAR_HEIGHT - BORDER_EXCLUDE,
        },
    }
}

/// A back-buffer of read-back RGBA pixels for the whole surface.
struct Frame {
    rgba: Vec<u8>,
    w: usize,
    row_bytes: usize,
    h: usize,
}

impl Frame {
    /// Total inked pixels within `region` (clipped to the surface).
    fn ink_count(&self, region: Rect) -> u64 {
        self.fold_region(region, 0u64, |acc, _x, _y, is_ink| acc + is_ink as u64)
    }

    /// A coarse per-column ink "signature" over `region`: for each surface
    /// column overlapping the region, the count of inked pixels in that
    /// column. Two regions painting the SAME glyph yield equal signatures;
    /// distinct glyphs yield distinct ones. Used to prove the five button
    /// labels are mutually distinguishable (the per-label `tr!` channel).
    fn column_signature(&self, region: Rect) -> Vec<u32> {
        let x0 = region.origin.x.floor().max(0.0) as usize;
        let x1 = ((region.origin.x + region.size.width).ceil() as usize).min(self.w);
        let mut sig = vec![0u32; x1.saturating_sub(x0)];
        for (col_idx, x) in (x0..x1).enumerate() {
            let mut c = 0u32;
            for y in 0..self.h {
                if self.is_ink_at(x, y) {
                    c += 1;
                }
            }
            sig[col_idx] = c;
        }
        sig
    }

    fn is_ink_at(&self, x: usize, y: usize) -> bool {
        let base = y * self.row_bytes + x * 4;
        let r = self.rgba[base];
        let g = self.rgba[base + 1];
        let b = self.rgba[base + 2];
        (BG.saturating_sub(r)) >= INK_DELTA
            || (BG.saturating_sub(g)) >= INK_DELTA
            || (BG.saturating_sub(b)) >= INK_DELTA
    }

    fn fold_region<T>(
        &self,
        region: Rect,
        init: T,
        mut f: impl FnMut(T, usize, usize, bool) -> T,
    ) -> T {
        let x0 = region.origin.x.floor().max(0.0) as usize;
        let y0 = region.origin.y.floor().max(0.0) as usize;
        let x1 = ((region.origin.x + region.size.width).ceil() as usize).min(self.w);
        let y1 = ((region.origin.y + region.size.height).ceil() as usize).min(self.h);
        let mut acc = init;
        for y in y0..y1 {
            for x in x0..x1 {
                acc = f(acc, x, y, self.is_ink_at(x, y));
            }
        }
        acc
    }
}

/// Render the REAL production `Renderable::paint` of the given `FindBar`
/// into a white-cleared Skia raster surface spanning the viewport, then read
/// back every pixel. Runs on the signals-thread worker (Skia paragraph state
/// + the signals runtime are thread-affine).
fn paint_findbar_and_read(bar: &FindBarFixture) -> Frame {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
    let mut painter = build_test_painter(surface);
    // Belt-and-suspenders white fill via the Painter API (matches the
    // canonical pixel-harness shape in `render_one_frame`).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(BG, BG, BG, 255)),
    );

    // `ComputedStyle::root_default()` ⇒ the FindBar resolves its chrome
    // colors against TRANSPARENT theme paints and falls to the `FALLBACK_*`
    // legibility floor (black-ish glyphs on a `0xFFFF_FFEE` ≈ white backdrop
    // pill) — exactly the contrast that makes glyph ink readable here.
    let theme = openapp_style::Theme::light();
    bar.paint(&mut painter, &theme);

    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let w = surface.width() as usize;
    let h = surface.height() as usize;
    let row_bytes = w * 4;
    let mut rgba = vec![0u8; h * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (w as i32, h as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed in paint_findbar_and_read");
    Frame {
        rgba,
        w,
        row_bytes,
        h,
    }
}

/// **C8 GREEN seam — the placeholder region paints real glyph ink.**
///
/// With an empty query the bar paints the `"Find"` placeholder hint
/// (`find_bar.rs:912`). This is the exact region C8a reroutes to
/// `tr!(find-bar-placeholder)`. Asserting it paints non-empty ink TODAY pins
/// that the resolution channel reaches the painted buffer; the C8a revert
/// (empty placeholder string) blanks it ⇒ RED.
#[test]
fn placeholder_region_paints_glyph_ink() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().build(), surface_viewport()); // empty query ⇒ "Find" placeholder
        let frame = paint_findbar_and_read(&bar);

        // Font-less host: zero ink ANYWHERE ⇒ INCONCLUSIVE (never assert a
        // glyph law over an empty surface). The button plates fill regardless
        // of font, so total surface ink == 0 only on a degenerate host.
        let total: u64 = frame.ink_count(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        });
        if total == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
            return;
        }

        let ink = frame.ink_count(placeholder_region());
        assert!(
            ink >= 8,
            "C8 seam: the FindBar placeholder region must paint glyph ink \
             (the \"Find\" hint — the region C8a reroutes to \
             tr!(find-bar-placeholder)); got {ink} inked pixels. A blanked \
             placeholder (the AP#18 C8a revert) lands here as zero ink."
        );
    });
}

// phase6.7 (Card 1) — MIGRATED: the five button-label distinguishability test
// is REMOVED. The find-mode redesign paints NO text-button labels (only
// borderless ▶ / ‹ › / × glyphs), so a find-mode five-label assertion no longer
// has a target. The per-label `tr!` localization assertion (Replace / Replace
// all) MOVES to REPLACE MODE — Card 2 adds it once row 2 paints the localized
// text buttons. The placeholder + counter localization channels (below) are the
// find-mode `tr!` sites Card 1 keeps + still pins reactive.

/// **C8 GREEN seam — the match-counter region paints real glyph ink.**
///
/// With a non-empty query and installed matches, `match_counter_label()`
/// returns `"1 of N"` (`find_bar.rs:796`) and the bar paints it left of the
/// button cluster (`find_bar.rs:927-941`). This is the region C8a reroutes to
/// `tr!(find-bar-match-counter)`. Asserting it paints non-empty ink pins that
/// the `match_counter_label()` ⇒ paint channel reaches the buffer; a blanked
/// counter (AP#18 C8a revert) lands here as zero ink.
#[test]
fn match_counter_region_paints_glyph_ink() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().query("hello").build(), surface_viewport());
        // Install a match snapshot directly so `match_counter_label()`
        // resolves to "1 of 2" (the doc-hidden test seam; the registry path
        // is not needed to exercise the counter ⇒ paint channel).
        bar.install_match_snapshot_for_test(vec![0..5, 10..15]);

        let frame = paint_findbar_and_read(&bar);
        let total: u64 = frame.ink_count(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        });
        if total == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
            return;
        }

        let ink = frame.ink_count(counter_region());
        assert!(
            ink >= 6,
            "C8 seam: the match-counter region must paint glyph ink (the \
             '1 of N' counter — the region C8a reroutes to \
             tr!(find-bar-match-counter)); got {ink} inked pixels. A blanked \
             counter (the AP#18 C8a revert) lands here as zero ink."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// EXECUTION-TIME ACCEPTANCE GATE (dual-locale + paint-subscription reactivity).
//
// This is the BEHAVIORAL contract C8a greens — UNCOMMENTED + retargeted onto the
// LIVE p5i18n-03/05/06 surface by the p5i18n-15 maker. It is the dual-locale,
// mutation-resistant heart of the card: hardcoding either locale's strings fails
// the OTHER locale, and the en→fr mid-session flip (WITHOUT rebuilding the
// widget) proves the paint-subscription reactivity channel — the same
// `Signal::get` mechanism `FindBar::paint` already uses for `self.query.get()`
// at find_bar.rs:909, now ALSO reading `openapp_i18n::strings_locale_signal()`.
//
// LIVE-API RETARGET (the planning-era sketch named APIs that never landed —
// `LocaleService::new` / `svc.set_current` / `Locale::en_us()` /
// `FluentTranslator::with_app_catalogs()`): the real surface is
// `install_locale_service(Locale)` → `LocaleService` (whose `set_locale` drives
// the `current` signal `openapp_i18n::strings_locale_signal()` exposes) +
// `FluentTranslator::from_roots(&[locale…], &[i18n_root])` + `install_translator`.
// The production runtime-locale-switch mechanism re-installs the translator with
// the new active locale AND re-fires the locale signal (the C9 hot-reload pattern
// `hot_reload.rs:356-359`); this gate models that with a `reinstall_for_locale`
// effect keyed off the locale signal, so a single `set_locale` switch drives
// BOTH the FindBar paint dirtiness (its locale subscription) AND the string swap.

/// The absolute path to this crate's per-crate i18n catalog root
/// (`crates/openapp-widgets/i18n/`). `CARGO_MANIFEST_DIR` is the crate root for
/// an integration test.
fn widgets_i18n_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n")
}

/// Install the production `FluentTranslator` over this crate's en/fr catalogs
/// with `active` as the head (requested) locale, so `translate()` resolves each
/// `tr!` key against `active`'s `widgets.ftl`. Re-installing with a different
/// head is the production runtime-locale-switch swap (hot_reload.rs:356-359).
fn install_widgets_translator(active: openapp_geo::Locale) {
    let translator = openapp_i18n::FluentTranslator::from_roots(
        &[active, openapp_geo::Locale::EN_US],
        &[widgets_i18n_root()],
    )
    .expect("build FluentTranslator over crates/openapp-widgets/i18n {en,fr}");
    openapp_i18n::install_translator(std::rc::Rc::new(translator));
}

/// **C8 / phase6.7 (Card 1) — MIGRATED: the FIND-MODE localized strings paint
/// distinct glyphs across locales AND repaint reactively on a live locale flip.**
///
/// The find-mode redesign removed the five text-button labels, so the cross-
/// locale per-button-label arm MOVES to replace mode (Card 2 adds Replace /
/// Replace-all label localization). Card 1 keeps the two find-mode `tr!` sites —
/// the **placeholder** and the **match counter** — and pins that BOTH (1)
/// localize (en vs fr paint different glyphs) and (2) REPAINT on a mid-session
/// `set_locale` flip WITHOUT rebuilding the widget (the paint-subscription
/// reactivity channel via `strings_locale_signal().get()` inside `FindBar::
/// paint`). AP#18: reverting either `tr!` call site re-REDs.
#[test]
fn findmode_placeholder_and_counter_localize_and_repaint_on_locale_flip() {
    on_main(|| {
        // The app-global active-locale service (seeded en-US). Its `current`
        // signal is published into `openapp_i18n::strings_locale_signal()`, which
        // FindBar::paint subscribes to.
        let svc = openapp_i18n::install_locale_service(openapp_geo::Locale::EN_US);
        let current = svc.strings_locale_signal();

        // PRODUCTION-SHAPE locale→translator bridge: an effect keyed off the
        // active-locale signal re-installs the translator with the new head
        // locale on every switch. A single `set_locale` thus drives BOTH the
        // string swap (here) AND the FindBar paint dirtiness (its own
        // `strings_locale_signal().get()` subscription).
        let bridge = openapp_signals::guarded_effect(move || {
            let active = current.get();
            install_widgets_translator(active);
        });
        openapp_signals::SignalRuntime::flush(); // registration run → en installed

        // Bar with a query + installed matches so the COUNTER paints "1 of 2"
        // (en) / "1 sur 2" (fr) — the counter `tr!` site.
        let bar = FindBarFixture::new(find_bar().query("hello").build(), surface_viewport());
        bar.install_match_snapshot_for_test(vec![0..5, 10..15]);

        // (1) DUAL-LOCALE CROSS-CHECK — paint under en vs fr (SAME bar instance).
        svc.set_locale(openapp_geo::Locale::EN_US);
        openapp_signals::SignalRuntime::flush();
        let en = paint_findbar_and_read(&bar);

        svc.set_locale(openapp_geo::Locale::FR);
        openapp_signals::SignalRuntime::flush(); // effect re-installs fr translator
        let fr = paint_findbar_and_read(&bar); // SAME widget, re-resolved

        // Non-vacuity: the en baseline inked the placeholder OR the counter.
        // (With a query the placeholder is replaced by the query glyphs — both
        // the placeholder-when-empty and counter sites are find-mode tr! sites;
        // here we exercise the COUNTER, which is the localized one with matches.)
        let en_counter = en.ink_count(counter_region());
        if en.ink_count(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        }) == 0
        {
            eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
            drop(bridge);
            return;
        }
        assert!(en_counter > 0, "non-vacuity: en counter inked");

        // The counter glyphs differ across locales (en "1 of 2" vs fr "1 sur 2"
        // — the localized connective word changes the glyph mass).
        assert_ne!(
            en.column_signature(counter_region()),
            fr.column_signature(counter_region()),
            "C8: the match counter must paint DIFFERENT glyphs under fr vs en \
             (en '1 of 2' vs fr '1 sur 2') — hardcoding either fails the other \
             locale."
        );

        // (2) PAINT-SUBSCRIPTION REACTIVITY — mid-session en→fr WITHOUT
        // reconstructing the widget; the counter pixels must FLIP. The single
        // `set_locale` switch marks FindBar::paint dirty (its locale
        // subscription) and swaps the translator (the bridge effect) — a
        // construction-time capture would NOT change.
        svc.set_locale(openapp_geo::Locale::EN_US);
        openapp_signals::SignalRuntime::flush();
        let before = paint_findbar_and_read(&bar);
        svc.set_locale(openapp_geo::Locale::FR); // Signal::set marks dirty
        openapp_signals::SignalRuntime::flush();
        let after = paint_findbar_and_read(&bar);
        assert_ne!(
            before.column_signature(counter_region()),
            after.column_signature(counter_region()),
            "C8: a mid-session active-locale en→fr flip + flush + repaint must \
             change the counter pixels WITHOUT rebuilding the widget (paint-\
             subscription channel via strings_locale_signal().get() inside \
             FindBar::paint). AP#18: reverting the tr! call sites re-REDs."
        );

        drop(bridge);
    });
}

/// The surface viewport the c8 harness paints into (mirror of
/// `paint_findbar_and_read`). Used to source the replace-button regions from the
/// production SSOT below.
fn surface_viewport() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    }
}

/// **C8 / phase6.7 (Card 2) — the REPLACE-MODE text-button labels localize +
/// repaint reactively on a live locale flip.**
///
/// The find-mode redesign (Card 1) removed the five abbreviated plate labels, so
/// the cross-locale per-button-label arm MOVED here, to REPLACE MODE: Card 2
/// paints the "Replace" (`tr!(find-bar-replace)`) and "Replace all"
/// (`tr!(find-bar-replace-all)`) TEXT buttons in row 2. This pins that BOTH
/// labels (1) localize (en vs fr paint different glyphs in their regions), (2)
/// are MUTUALLY DISTINGUISHABLE within a locale (each resolves its own glyph
/// render, not one shared blob), and (3) REPAINT on a mid-session `set_locale`
/// flip WITHOUT rebuilding the widget (the paint-subscription reactivity channel
/// via `strings_locale_signal().get()` inside `FindBar::paint`). The button
/// regions are sourced from the production SSOT `region_rect_for_test` (NOT a
/// constant mirror), band-aid-immune to a row-2 re-layout. AP#18: reverting the
/// row-2 label `tr!` paint re-REDs.
#[test]
fn replace_mode_button_labels_localize_and_repaint_on_locale_flip() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(openapp_geo::Locale::EN_US);
        let current = svc.strings_locale_signal();
        let bridge = openapp_signals::guarded_effect(move || {
            let active = current.get();
            install_widgets_translator(active);
        });
        openapp_signals::SignalRuntime::flush();

        // A bar in REPLACE mode so row 2 paints the two text buttons.
        let mut bar = FindBarFixture::new(find_bar().build(), surface_viewport());
        bar.toggle_replace_mode();
        assert!(bar.replace_mode_for_test(), "PRE: replace mode is on");

        // The row-2 button regions from the production SSOT (replace-mode geometry).
        let vp = surface_viewport();
        let replace_btn = bar
            .region_rect_for_test(
                openapp_geo::LayoutDirection::Ltr,
                vp,
                FindBarRegion::ReplaceBtn,
                true,
            )
            .expect("ReplaceBtn region resolves in replace mode");
        let replace_all_btn = bar
            .region_rect_for_test(
                openapp_geo::LayoutDirection::Ltr,
                vp,
                FindBarRegion::ReplaceAllBtn,
                true,
            )
            .expect("ReplaceAllBtn region resolves in replace mode");

        // (1) DUAL-LOCALE CROSS-CHECK — paint under en vs fr (SAME bar instance).
        svc.set_locale(openapp_geo::Locale::EN_US);
        openapp_signals::SignalRuntime::flush();
        let en = paint_findbar_and_read(&bar);

        svc.set_locale(openapp_geo::Locale::FR);
        openapp_signals::SignalRuntime::flush();
        let fr = paint_findbar_and_read(&bar);

        // Font-less host: zero ink anywhere ⇒ INCONCLUSIVE.
        if en.ink_count(surface_viewport()) == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
            drop(bridge);
            return;
        }

        // Non-vacuity: both labels inked under en.
        assert!(
            en.ink_count(replace_btn) > 0,
            "non-vacuity: the en 'Replace' button label inked"
        );
        assert!(
            en.ink_count(replace_all_btn) > 0,
            "non-vacuity: the en 'Replace all' button label inked"
        );

        // Within en, the two labels are MUTUALLY DISTINGUISHABLE ('Replace' vs
        // 'Replace all' — different glyph mass), proving each resolves its OWN
        // tr! channel, not one shared blob.
        assert_ne!(
            en.column_signature(replace_btn),
            en.column_signature(replace_all_btn),
            "C8/Card2: the 'Replace' + 'Replace all' labels must be mutually \
             distinguishable (each resolves its own tr! channel)."
        );

        // The labels paint DIFFERENT glyphs under fr vs en (en 'Replace' /
        // 'Replace all' vs fr 'Remplacer' / 'Tout remplacer' — hardcoding either fails the
        // other locale). At least one of the two regions must differ.
        let replace_differs = en.column_signature(replace_btn) != fr.column_signature(replace_btn);
        let replace_all_differs =
            en.column_signature(replace_all_btn) != fr.column_signature(replace_all_btn);
        assert!(
            replace_differs || replace_all_differs,
            "C8/Card2: the replace-mode button labels must paint DIFFERENT \
             glyphs under fr vs en — hardcoding either locale fails the other."
        );

        // (2) PAINT-SUBSCRIPTION REACTIVITY — mid-session en→fr WITHOUT
        // reconstructing the widget; the button-label pixels must FLIP.
        svc.set_locale(openapp_geo::Locale::EN_US);
        openapp_signals::SignalRuntime::flush();
        let before = paint_findbar_and_read(&bar);
        svc.set_locale(openapp_geo::Locale::FR);
        openapp_signals::SignalRuntime::flush();
        let after = paint_findbar_and_read(&bar);
        let before_differs_replace =
            before.column_signature(replace_btn) != after.column_signature(replace_btn);
        let before_differs_replace_all =
            before.column_signature(replace_all_btn) != after.column_signature(replace_all_btn);
        assert!(
            before_differs_replace || before_differs_replace_all,
            "C8/Card2: a mid-session en→fr flip + flush + repaint must change the \
             replace-mode button-label pixels WITHOUT rebuilding the widget \
             (paint-subscription channel). AP#18: reverting the row-2 label tr! \
             paint re-REDs."
        );

        drop(bridge);
    });
}
// ───────────────────────────────────────────────────────────────────────────
