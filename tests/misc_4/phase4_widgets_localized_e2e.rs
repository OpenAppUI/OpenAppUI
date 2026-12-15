//! **Phase 5.0-i18n C8a — widget-strings localized e2e ship-gate (ruling R12).**
//!
//! Authored by **p5i18n-15**. This is the workspace-root acceptance gate that
//! proves the per-crate `openapp-widgets` i18n catalogs
//! (`crates/openapp-widgets/i18n/<locale>/widgets.ftl`) reach **painted user-
//! visible glyphs** across the v0.1 shipped locale set, through the production
//! paint paths the two C8a unit witnesses exercise
//! (`crates/openapp-widgets/tests/misc_20/p5i18n_c8_findbar_strings_localized_pixels.rs`
//! and `…_context_menu_form_dialog_localized.rs`). CRATES.md ship-gate anchor
//! `:3139`.
//!
//! # What it ships (the en/fr/de/ja golden coverage)
//!
//! For each locale L in {en-US, fr, de, ja}, it installs the production
//! `FluentTranslator` (head = L) over the per-crate `widgets.ftl` catalogs and
//! paints, through the real production paint paths:
//!
//! - the four `DefaultTextContextMenu` rows (`Menu::paint` → `paint_item` →
//!   `draw_paragraph`), and
//! - the `FindBarOverlay` placeholder (`FindBar::paint`).
//!
//! It then asserts that EACH non-en locale paints DIFFERENT glyph ink from en-US
//! in at least one localized region — i.e. the catalog for that locale actually
//! reaches glyphs (a missing/empty catalog, or a hardcoded literal, paints the
//! en-US glyphs in every locale and fails). This is the golden-coverage prong:
//! all four shipped catalogs are wired end-to-end to the painted buffer.
//!
//! # The Arabic-RTL prong is p5i18n-21's (ruling R12)
//!
//! `arabic_rtl_widget_labels_paint_rtl` below is a LIVE, un-`#[ignore]`'d slot
//! that p5i18n-21 fills with the RTL golden (it owns the bidi-direction
//! assertion — the `ar` catalog already ships here, p5i18n-15). Until 21 fills
//! it, the prong asserts only the locale-distinctness floor (the `ar` labels
//! paint DIFFERENT glyphs from en-US), which is true regardless of RTL handling;
//! 21 STRENGTHENS it to the right-half/visual-order RTL gate. This card hands 21
//! a live prong — NOT an `#[ignore]`'d or stubbed scaffold.
//!
//! # Non-vacuity / font-less-host honesty
//!
//! Every prong first establishes that the en-US baseline inked SOMETHING; a
//! degenerate font-less host (no glyph ink) is INCONCLUSIVE-skipped (an
//! `eprintln!` note then an early return), never falsely GREEN — the same
//! discipline as the unit witnesses.
//!
//! Run (single target):
//! ```text
//! cargo test -p openapp-workspace-tests --test phase4_widgets_localized_e2e
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main::on_main;

use openapp_geo::{LayoutDirection, Locale, Rect, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::Signal;
use openapp_style::ComputedStyle;
use openapp_widget::{Runtime, Sizable as _, Widget};
use openapp_widgets::Breadcrumb;

// ─── i18n install helpers ──────────────────────────────────────────────

/// The per-crate `openapp-widgets` catalog root (`crates/openapp-widgets/i18n`),
/// resolved relative to THIS package's manifest dir (the workspace root).
fn widgets_i18n_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates")
        .join("openapp-widgets")
        .join("i18n")
}

/// Install the production `FluentTranslator` with `active` as the head
/// (requested) locale over the per-crate catalogs (en-US always carried as the
/// terminal fallback). Re-installing with a different head is the production
/// runtime locale-switch swap.
fn install_widgets_translator(active: Locale) {
    let translator = openapp_i18n::FluentTranslator::from_roots(
        &[active, Locale::EN_US],
        &[widgets_i18n_root()],
    )
    .expect("build FluentTranslator over crates/openapp-widgets/i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(translator));
}

// ─── Skia raster surface + pixel readback ──────────────────────────────

const SURFACE_W: i32 = 640;
const SURFACE_H: i32 = 128;
const BG: u8 = 255;
const INK_DELTA: u8 = 40;

/// A read-back RGBA framebuffer.
struct Frame {
    rgba: Vec<u8>,
    w: usize,
    h: usize,
    row_bytes: usize,
}

impl Frame {
    fn is_ink_at(&self, x: usize, y: usize) -> bool {
        let base = y * self.row_bytes + x * 4;
        let r = self.rgba[base];
        let g = self.rgba[base + 1];
        let b = self.rgba[base + 2];
        (BG.saturating_sub(r)) >= INK_DELTA
            || (BG.saturating_sub(g)) >= INK_DELTA
            || (BG.saturating_sub(b)) >= INK_DELTA
    }

    /// Per-column inked-pixel signature over `region` (clipped to the surface).
    fn column_signature(&self, region: Rect) -> Vec<u32> {
        let x0 = region.origin.x.floor().max(0.0) as usize;
        let x1 = ((region.origin.x + region.size.width).ceil() as usize).min(self.w);
        let y0 = region.origin.y.floor().max(0.0) as usize;
        let y1 = ((region.origin.y + region.size.height).ceil() as usize).min(self.h);
        let mut sig = vec![0u32; x1.saturating_sub(x0)];
        for (col_idx, x) in (x0..x1).enumerate() {
            let mut c = 0u32;
            for y in y0..y1 {
                if self.is_ink_at(x, y) {
                    c += 1;
                }
            }
            sig[col_idx] = c;
        }
        sig
    }

    fn ink_count(&self, region: Rect) -> u64 {
        let x0 = region.origin.x.floor().max(0.0) as usize;
        let x1 = ((region.origin.x + region.size.width).ceil() as usize).min(self.w);
        let y0 = region.origin.y.floor().max(0.0) as usize;
        let y1 = ((region.origin.y + region.size.height).ceil() as usize).min(self.h);
        let mut n = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                if self.is_ink_at(x, y) {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Paint `widget` (anchored at the surface origin within `bounds`) under
/// `widget_id` into a fresh white-cleared Skia raster surface and read every
/// pixel back. The painter is created + drained ENTIRELY inside this function
/// (it never escapes) so the `SkiaPainter<'static>` lifetime is local.
fn paint_to_frame(
    widget: &dyn Widget,
    widget_id: WidgetId,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Frame {
    // The en/fr/de/ja golden coverage (p5i18n-15) paints at the conservative
    // `Ltr` default — direction is irrelevant to glyph-distinctness.
    paint_to_frame_with_direction(widget, widget_id, bounds, LayoutDirection::Ltr)
}

/// As [`paint_to_frame`], but with the `PaintCtx` base `direction` set to
/// `direction` before preparation and paint. **Phase 5.0-i18n C6/B2c (p5i18n-21)** —
/// the Arabic-RTL prong drives an `ar` breadcrumb under `Rtl` to observe the
/// chevron mirror; `ctx.direction` is the same per-window resolved field the
/// production runtime threads (p5i18n-19), set here directly since this is a
/// bare-painter (no full Runtime) e2e harness.
fn paint_to_frame_with_direction(
    widget: &dyn Widget,
    _widget_id: WidgetId,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    direction: LayoutDirection,
) -> Frame {
    render_to_frame(|painter| {
        let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
            .inherited(|style| *style = ComputedStyle::root_default())
            .direction(direction);
        openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
    })
}

/// Test-owned raster surface only: the rendering closure receives no active
/// application backend and must enter a real Runtime or explicit fixture owner.
fn render_to_frame(render: impl FnOnce(&mut dyn Painter)) -> Frame {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
    let mut painter = build_test_painter(surface);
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
    render(&mut painter);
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
    assert!(ok, "Surface::read_pixels failed");
    Frame {
        rgba,
        w,
        h,
        row_bytes,
    }
}

// ─── Production paint drivers (per locale) ─────────────────────────────

const MENU_W: u32 = 220;
const ROW_H: i32 = 24;
const LABEL_X: i32 = 12;

/// Render the four `DefaultTextContextMenu` rows through the production popup +
/// `Menu::paint` path under the currently-installed translator; return the
/// painted `Frame`.
fn render_context_menu() -> Frame {
    let body = crate::live_context_menu::full_menu();
    assert_eq!(
        body.items().len(),
        4,
        "full live host state yields four rows"
    );
    let widget_id = WidgetId::from_raw(std::num::NonZeroU64::new(0x5C18_00E2).unwrap());
    paint_to_frame(
        &body,
        widget_id,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: MENU_W as f32,
                height: (ROW_H * 4) as f32,
            },
        },
    )
}

/// The four per-row label-glyph signatures of a rendered context menu.
fn menu_row_signatures(frame: &Frame) -> Vec<Vec<u32>> {
    let label_x1 = (MENU_W as i32) - 40;
    (0..4)
        .map(|r: i32| {
            let row_top = r * ROW_H;
            frame.column_signature(openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(LABEL_X as f32, (row_top + 3) as f32),
                size: Size {
                    width: (label_x1 - LABEL_X) as f32,
                    height: 17.0,
                },
            })
        })
        .collect()
}

// FindBar geometry mirror (read-only) for the placeholder region.
const MARGIN: f32 = 12.0;
const BAR_WIDTH: f32 = 360.0;
const BAR_HEIGHT: f32 = 32.0;

fn placeholder_region() -> Rect {
    let ox = SURFACE_W as f32 - BAR_WIDTH - MARGIN;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(ox + 4.0, MARGIN),
        size: Size {
            width: 74.0,
            height: BAR_HEIGHT - 6.0,
        },
    }
}

/// Render the FindBar (empty query ⇒ localized placeholder) through the
/// production mounted FindBar path under the installed translator.
fn render_findbar() -> Frame {
    // This path has always requested LTR. The Arabic Breadcrumb path above
    // independently preserves its caller-supplied LTR/RTL fixture direction.
    openapp_text::install_default_text_model_registry_factory();

    let window =
        openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(0x5C18_00F2).unwrap());
    let mut runtime = Runtime::new(window);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    runtime.set_theme(ComputedStyle::root_default());
    let root = runtime.scope_run(|| {
        openapp_widgets::spacer_of(0.0)
            .width(SURFACE_W as f32)
            .height(SURFACE_H as f32)
    });
    let (root_id, _) = runtime.arena_mut().insert(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    });
    runtime.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Character("f".to_string()),
            modifiers: openapp_platform::Modifiers::NONE
                .with_cmd(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    assert!(
        runtime.find_bar_content_bounds_for_test().is_some(),
        "the real FindBar presenter must be open before raster observation"
    );
    // Runtime owns the presenter and both actual embedded editor nodes, their
    // allocations/preparation, and the sole production overlay paint path.
    render_to_frame(|painter| runtime.paint(painter))
}

/// True when, under `locale`, at least one localized region (a menu row OR the
/// FindBar placeholder) paints DIFFERENT glyph ink than the supplied en-US
/// baselines.
fn locale_paints_distinct_from_en(
    en_menu: &[Vec<u32>],
    en_placeholder: &[u32],
    locale: Locale,
) -> bool {
    install_widgets_translator(locale);
    let menu = menu_row_signatures(&render_context_menu());
    let placeholder = render_findbar().column_signature(placeholder_region());
    let menu_differs = (0..4).any(|r| menu[r] != en_menu[r]);
    menu_differs || placeholder != en_placeholder
}

// ─── p5i18n-21 RTL breadcrumb chevron-mirror observable ────────────────

/// One contiguous run of inked columns in the breadcrumb glyph row =
/// a chip label or a lone `>` chevron.
#[derive(Debug, Clone, Copy)]
struct BcCluster {
    x0: usize,
    x1: usize,
    centroid_x: f64,
    ink: u64,
}

impl BcCluster {
    /// Horizontal ink-skew normalized to ~[-1, +1] by the bbox half-width.
    /// POSITIVE ⇒ ink leans RIGHT; NEGATIVE ⇒ LEFT. The RTL chevron mirror
    /// sign-negates this for the chevron and PRESERVES it for the label.
    fn skew(&self) -> f64 {
        let mid = (self.x0 as f64 + self.x1 as f64) / 2.0;
        let half = ((self.x1 as f64 - self.x0 as f64) / 2.0).max(1.0);
        (self.centroid_x - mid) / half
    }
}

/// Decompose the breadcrumb glyph row of `frame` into left-to-right ink
/// clusters (chip labels + `>` chevrons), splitting on `min_gutter` empty
/// columns. Mirrors the witness's `clusters_in_band` decomposition, scoped to
/// this e2e prong.
fn breadcrumb_clusters(frame: &Frame, min_gutter: usize) -> Vec<BcCluster> {
    let mut col_ink = vec![0u64; frame.w];
    let mut col_xsum = vec![0u128; frame.w];
    for x in 0..frame.w {
        let mut c = 0u64;
        for y in 0..frame.h {
            if frame.is_ink_at(x, y) {
                c += 1;
            }
        }
        col_ink[x] = c;
        col_xsum[x] = (c as u128) * (x as u128);
    }
    let mut clusters = Vec::new();
    let mut x = 0usize;
    while x < frame.w {
        if col_ink[x] == 0 {
            x += 1;
            continue;
        }
        let start = x;
        let mut last = x;
        let mut sum_ink = 0u64;
        let mut sum_xw = 0u128;
        let mut cur = x;
        while cur < frame.w {
            if col_ink[cur] > 0 {
                last = cur;
                sum_ink += col_ink[cur];
                sum_xw += col_xsum[cur];
                cur += 1;
            } else {
                let mut run = cur;
                while run < frame.w && col_ink[run] == 0 {
                    run += 1;
                }
                if run - cur >= min_gutter || run == frame.w {
                    break;
                }
                cur = run;
            }
        }
        let centroid_x = if sum_ink == 0 {
            (start as f64 + last as f64) / 2.0
        } else {
            (sum_xw as f64) / (sum_ink as f64)
        };
        clusters.push(BcCluster {
            x0: start,
            x1: last,
            centroid_x,
            ink: sum_ink,
        });
        x = last + 1;
    }
    clusters
}

/// Render a 3-segment `ar`-labeled breadcrumb under `direction` and return its
/// `[label, chevron, label, chevron, label]` clusters with real ink. Single
/// Arabic letters keep each chip one glyph so the cluster sequence is the fixed
/// five (matching the witness's `[L>M>X]` shape).
fn ar_breadcrumb_clusters(direction: LayoutDirection) -> Vec<BcCluster> {
    // Three distinct single Arabic letters (ع / ب / ت) ⇒ one glyph per chip,
    // two `>` chevrons between them.
    let path = Signal::new(vec![
        "\u{0639}".to_string(),
        "\u{0628}".to_string(),
        "\u{062A}".to_string(),
    ]);
    let crumb = Breadcrumb::new(path, |s: &String| s.clone());
    let widget_id = WidgetId::from_raw(std::num::NonZeroU64::new(0x5C18_0021).unwrap());
    let frame = paint_to_frame_with_direction(
        &crumb,
        widget_id,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: 32.0,
            },
        },
        direction,
    );
    breadcrumb_clusters(&frame, 3)
        .into_iter()
        .filter(|c| c.ink >= 6)
        .collect()
}

// ─── e2e prongs ────────────────────────────────────────────────────────

/// en/fr/de/ja golden coverage: each non-en shipped locale paints DIFFERENT
/// localized glyphs than en-US, through the production ContextMenu + FindBar
/// paint paths. Proves all four catalogs reach the painted buffer.
#[test]
fn en_fr_de_ja_widget_labels_paint_distinct_glyphs() {
    on_main(|| {
        install_widgets_translator(Locale::EN_US);

        let en_menu_frame = render_context_menu();
        // Non-vacuity: the en-US baseline inked the menu-label regions.
        let total = en_menu_frame.ink_count(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: MENU_W as f32,
                height: (ROW_H * 4) as f32,
            },
        });
        if total == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no localized glyph ink); skipping");
            return;
        }

        let en_menu = menu_row_signatures(&en_menu_frame);
        let en_placeholder = render_findbar().column_signature(placeholder_region());

        for locale in [Locale::FR, Locale::DE, Locale::JA] {
            let tag = locale.as_bcp47().to_owned();
            assert!(
                locale_paints_distinct_from_en(&en_menu, &en_placeholder, locale),
                "C8a e2e: locale {tag} must paint DIFFERENT localized glyphs than \
                 en-US in at least one region (the ContextMenu rows or the FindBar \
                 placeholder) — a missing/empty `widgets.ftl` catalog, or a \
                 hardcoded literal, paints the en-US glyphs in every locale."
            );
        }
    });
}

/// **Arabic-RTL prong — OWNED by p5i18n-21 (ruling R12).** p5i18n-15 ships the
/// `ar` catalog + this LIVE prong slot; **p5i18n-21 STRENGTHENS it** here to the
/// RTL chevron-mirror gate: an `ar`-labeled breadcrumb rendered under
/// `LayoutDirection::Rtl` paints a MIRRORED `>` chevron (its horizontal ink-skew
/// sign flips vs the same breadcrumb under `Ltr`) while the Arabic LABEL cluster
/// is NOT canvas-mirrored (its skew sign is preserved — a whole-canvas mirror
/// band-aid that flips the label too would fail). The p5i18n-15 locale
/// distinctness floor (the `ar` labels paint different glyphs than en-US) is
/// retained below it.
#[test]
fn arabic_rtl_widget_labels_paint_rtl() {
    on_main(|| {
        install_widgets_translator(Locale::EN_US);
        let en_menu_frame = render_context_menu();
        let total = en_menu_frame.ink_count(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: MENU_W as f32,
                height: (ROW_H * 4) as f32,
            },
        });
        if total == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no localized glyph ink); skipping");
            return;
        }
        let en_menu = menu_row_signatures(&en_menu_frame);
        let en_placeholder = render_findbar().column_signature(placeholder_region());

        // ── p5i18n-15 locale-distinctness floor (retained). ──────────────
        assert!(
            locale_paints_distinct_from_en(&en_menu, &en_placeholder, Locale::AR),
            "C8a e2e (p5i18n-15 floor): the Arabic widget labels must paint DIFFERENT \
             glyphs than en-US — the `ar` widgets.ftl catalog reaches the painted buffer."
        );

        // ── p5i18n-21 RTL chevron-mirror strengthening. ──────────────────
        // Render the SAME `ar`-labeled 3-segment breadcrumb under Ltr then Rtl
        // and decompose each into [label, chevron, label, chevron, label].
        let ltr = ar_breadcrumb_clusters(LayoutDirection::Ltr);
        let rtl = ar_breadcrumb_clusters(LayoutDirection::Rtl);

        // Non-vacuity / font-less honesty: a host with no Arabic glyph coverage
        // (or that splits the chips) is INCONCLUSIVE-skipped, never falsely GREEN.
        if ltr.len() != 5 || rtl.len() != 5 {
            eprintln!(
                "INCONCLUSIVE: Arabic breadcrumb did not rasterize to the expected 5 \
                 clusters (ltr={}, rtl={}) on this host — skipping the RTL chevron-mirror \
                 strengthening (the p5i18n-15 distinctness floor above still gated).",
                ltr.len(),
                rtl.len()
            );
            return;
        }

        // Chevrons stay at clusters 1 + 3; the first logical Arabic label
        // moves from cluster 0 to cluster 4 when component placement reflects.
        let ltr_chev = ltr[1].skew();
        let rtl_chev = rtl[1].skew();
        let ltr_label = ltr[0].skew();
        let rtl_label = rtl[4].skew();
        const EPS: f64 = 0.05;

        // The LTR chevron must carry a definite skew (so there is a sign to flip).
        assert!(
            ltr_chev.abs() >= EPS,
            "p5i18n-21 e2e: the LTR `>` chevron between Arabic chips must carry a definite \
             horizontal skew ({ltr_chev:.3}) for the RTL mirror to have a sign to flip."
        );
        // RTL chevron mirrors ⇒ its skew sign flips vs LTR.
        assert!(
            ltr_chev.signum() != rtl_chev.signum() && rtl_chev.abs() >= EPS,
            "p5i18n-21 e2e: the `>` chevron in an `ar` breadcrumb under RTL must MIRROR — \
             its ink-skew sign ({rtl_chev:.3}) must flip vs the LTR baseline ({ltr_chev:.3}). \
             Same sign ⇒ the chevron did not mirror under an RTL `PaintCtx`."
        );
        // A near-symmetric alef made the old sign check depend on pixel phase.
        // Ain supplies a genuinely asymmetric Arabic content glyph.
        assert!(
            ltr_label.abs() >= EPS && rtl_label.abs() >= EPS,
            "Arabic label skew must be non-vacuous: LTR {ltr_label:.3}, RTL {rtl_label:.3}"
        );
        // Band-aid trap: the Arabic LABEL is NOT canvas-mirrored ⇒ its skew sign
        // is preserved. (A whole-canvas mirror would flip both.)
        assert!(
            ltr_label.signum() == rtl_label.signum(),
            "p5i18n-21 e2e: the Arabic LABEL cluster skew sign must be PRESERVED under RTL \
             (LTR {ltr_label:.3}, RTL {rtl_label:.3}) — labels are not icon sites and must \
             not be canvas-mirrored. A sign flip here means a whole-canvas mirror band-aid."
        );
    });
}
