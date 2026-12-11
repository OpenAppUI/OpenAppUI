//! ══════════════════════════════════════════════════════════════════════════
//! Card C6 (docs/GAPS.md G78) — `RichDocAreaHandle::paint_page` +
//! `page_content_version`: the seam a Pages-rail thumbnail reads to show a
//! page's OWN painted CONTENT (real scaled glyphs, real tables / images /
//! embeds) instead of greeked ink bars.
//!
//! Band-aid-immune behavioral ship-gate. The content witnesses drive the REAL
//! Skia paint pipeline through a `HeadlessHarness` (a `RichDocArea`'s shaped
//! paragraphs paint through the Skia escape hatch — invisible to a recording
//! `MockPainter` — so only a rasterizing harness observes glyphs, exactly as
//! the CoWriter consumer's `fw_thumbnail_shows_the_page_s_own_glyphs` does
//! (CoWriterOA `tests/rail_repaint_shipgate.rs`)). A tiny `ThumbProbe` root
//! widget paints the editor on the left and replays page 0 into a fixed
//! thumbnail rect on the right, so `framebuffer_rgba` sees both.
//!
//! Witnesses (map to the card):
//!   (1) `paint_page_false_in_continuous_and_before_preparation` — `false`
//!       (paints nothing) in continuous mode, before the first paint, and for
//!       an out-of-range page; `page_content_version` is `None` in continuous.
//!   (2) `thumbnail_has_the_pages_ink` — the replay draws the page's content
//!       into the thumbnail rect (the region is not blank).
//!   (3) `glyph_only_edit_changes_the_thumbnail_but_not_the_geometry` — the
//!       load-bearing discriminator: type a char into page 0's title, assert
//!       NO slice's `(column, height, line_count)` moved, and the thumbnail
//!       PIXELS change anyway. Only a real content replay can pass it (a naive
//!       ink-floor cannot — greek bars are inkier than the truth).
//!   (4) `thumbnail_is_content_only_ignores_selection` — a live selection
//!       repaints the EDITOR but leaves the thumbnail pixels IDENTICAL (content
//!       only: no selection / find band, no caret, no block outline, no
//!       squiggle — all suppressed by the same null-chrome replay path).
//!   (5) `paint_page_does_not_leak_its_transform` — a landmark painted AFTER
//!       the replay lands at its true window position, so the replay restored
//!       the scale/translate it pushed.
//!   (6) `page_content_version_moves_on_a_glyph_edit_stable_on_a_repaint` — the
//!       fingerprint bumps on a glyph-only edit, is stable across a pure
//!       repaint, and an edit to a LATER page leaves page 0's version fixed
//!       (the culled-rail economy G73–G76 bought).
//!
//! The 2×-device-scale crispness ("not a blurry 1× upscale") is proven by the
//! card's required FRAMEDUMP-AND-LOOK (a throwaway bin; headless
//! `with_scale_factor` is flaky under nextest), not by an assertion here.
//!
//! ── Why RED at HEAD (right reason, AP#15 source-presence) ───────────────────
//! At HEAD `RichDocAreaHandle` has no `paint_page` / `page_content_version`, so
//! this file is COMPILE-RED. It greens ONLY when the C6 seam lands. The
//! behavioral assertions additionally refuse a stub: a `paint_page` that
//! returns `true` but paints nothing fails (2)/(3); a geometry-only
//! `page_content_version` fails (6).
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the C6 production diff re-REDs this file (the methods vanish).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the C6 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{BytePos, DocCaret, PageSetup, RichDocModel, RichStyle, SnapshotSource};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

use common::{on_main, MockPainter};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Compact page: 400×260, 20pt margins → 360×220 content, single column — small
/// enough that a handful of short paragraphs carve several pages.
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

/// A multi-page corpus whose block 0 is a SHORT title ("Rail repaint gate") on
/// page 0's first line — a line with room to spare, so appending a character
/// changes the glyphs without moving any line box.
fn corpus() -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.insert_text(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        "Rail repaint gate",
    );
    for i in 0..40 {
        m.push_paragraph(
            &format!("Body paragraph {i:02} with enough words to wrap once."),
            RichStyle::plain(),
        );
    }
    m
}

const WIN: Size = Size {
    width: 520.0,
    height: 800.0,
};

/// The editor occupies the left band; the thumbnail replay lands in a fixed rect
/// on the right, aspect-matched to the 400×260 page (×0.3).
const EDITOR_W: f32 = 300.0;
const DST: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(330.0, 40.0),
    size: Size {
        width: 120.0,
        height: 78.0,
    },
};
/// A landmark painted AFTER the replay, to catch a leaked transform.
const LANDMARK: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(470.0, 500.0),
        size: Size {
            width: 24.0,
            height: 24.0,
        },
    };
const LANDMARK_COLOR: Color = Color::from_rgba_u32(0xFF00_FFFF); // opaque magenta

/// The test root: paints the editor, then replays page `page` into `DST`, then
/// stamps `LANDMARK` — all into one real Skia framebuffer.
struct ThumbProbe {
    area: RichDocArea,
    handle: RichDocAreaHandle,
    page: usize,
}

impl Renderable for ThumbProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Editor on the left (this establishes the handle's last_bounds + the
        // shaped layout the replay reads).
        let eb = openapp_geo::space::Rect {
            origin: bounds.origin,
            size: Size {
                width: EDITOR_W,
                height: bounds.size.height,
            },
        };
        ctx.paint_explicit_allocation(&self.area, eb);
        // The content-only thumbnail replay.
        let _ = self
            .handle
            .paint_page(ctx, self.page, &export_destination());
        // Landmark stamped AFTER the replay in the SAME frame — a leaked
        // transform would move/shrink it.
        ctx.painter
            .fill_rect(LANDMARK, &Paint::Solid(LANDMARK_COLOR));
    }
}
impl Widget for ThumbProbe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let child = self.area.geometry()?;
        Some(openapp_widget::GeometryMount::bind_with(move |bounds| {
            child.bind(bounds.map_bounds(|bounds| {
                openapp_signals::derived(move || {
                    bounds.get().map(|mut rect| {
                        rect.size.width = EDITOR_W;
                        rect
                    })
                })
            }))
        }))
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        mut bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        bounds.size.width = EDITOR_W;
        ctx.prepare_detached(&self.area, bounds);
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Mount a paged `ThumbProbe` over a fresh corpus; return the harness and a
/// handle sharing the area's state (grabbed before the area moves into root).
fn mount() -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle) {
    let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(corpus())).paged(true);
    let handle = area.handle();
    let probe_handle = area.handle();
    let probe = ThumbProbe {
        area,
        handle: probe_handle,
        page: 0,
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(probe));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}

/// The RGBA bytes of a logical window rect (scale 1.0 → physical == logical),
/// inset 2px past the edges to dodge the clip seam.
// This fixture paints at the untransformed root origin; these canonical canvas
// coordinates directly address framebuffer pixels (the assertion tests CTM restoration).
fn region_pixels(
    h: &mut HeadlessHarness<WidgetApp>,
    r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<u8> {
    let (pw, ph) = h.physical_size();
    let px = h.framebuffer_rgba();
    let x0 = (r.origin.x as u32) + 2;
    let y0 = (r.origin.y as u32) + 2;
    let x1 = ((r.origin.x + r.size.width) as u32).saturating_sub(2);
    let y1 = ((r.origin.y + r.size.height) as u32).saturating_sub(2);
    let mut out = Vec::new();
    for y in y0..y1.min(ph) {
        for x in x0..x1.min(pw) {
            let i = ((y * pw + x) * 4) as usize;
            out.extend_from_slice(&px[i..i + 4]);
        }
    }
    out
}

fn thumbnail_pixels(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    region_pixels(h, DST)
}

/// The count of differing bytes between two equal-length captures.
fn changed(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len(), "captures must be the same size");
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

/// Distinct RGBA quads in a capture (a blank region has exactly one).
fn distinct_colors(px: &[u8]) -> usize {
    let mut set = std::collections::HashSet::new();
    for q in px.chunks_exact(4) {
        set.insert([q[0], q[1], q[2], q[3]]);
    }
    set.len()
}

/// Append one character at the end of block 0 (the title) via the sanctioned
/// history-bracketed handle mutator — the SAME commit path a keystroke takes.
fn type_into_block0(handle: &RichDocAreaHandle, ch: &str) {
    handle.with_history(SnapshotSource::Structural, |m| {
        let end = DocCaret {
            block: 0,
            pos: BytePos(usize::MAX),
        };
        m.insert_text(end, ch);
    });
}

/// Page 0's slice geometry — the whole of what the rail's ink bars can express.
fn page0_geometry(handle: &RichDocAreaHandle) -> Vec<(u32, u32, usize)> {
    handle
        .with_page_layout(|pl| {
            pl.pages()
                .first()
                .map(|a| {
                    a.slices
                        .iter()
                        .map(|s| (s.column, s.height.to_bits(), s.line_count))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

// ── (1) inert cases — no real painter needed ────────────────────────────────
#[test]
fn paint_page_false_in_continuous_and_before_preparation() {
    on_main(|| {
        let arena = WidgetArena::new();
        let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());

        // Helper: run paint_page against a throwaway MockPainter, return the bool.
        let call = |handle: &RichDocAreaHandle, page: usize, arena: &WidgetArena| -> bool {
            let mut painter = MockPainter::new();
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &openapp_style::Theme::light(),
                1.0,
                widget_id,
                arena,
            );
            handle.paint_page(&mut ctx, page, &export_destination())
        };

        // Continuous (default): no pages.
        let mut cont = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(corpus()));
        let cont_handle = cont.handle();
        {
            let mut p = MockPainter::new();
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut p as &mut dyn Painter,
                &openapp_style::Theme::light(),
                1.0,
                widget_id,
                &arena,
            );
            let _bounds_source = common::prepare_widget_geometry(
                &mut cont,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: WIN,
                },
            );
            cont.paint(
                &mut ctx,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: WIN,
                },
            );
        }
        assert!(!call(&cont_handle, 0, &arena), "continuous returns false");
        assert_eq!(
            cont_handle.page_content_version(0),
            None,
            "continuous → None"
        );

        // Paged but never painted: no carve yet.
        let fresh =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(corpus())).paged(true);
        let fresh_handle = fresh.handle();
        assert!(
            !call(&fresh_handle, 0, &arena),
            "before geometry preparation there is no carve to replay"
        );

        // Paged + painted, out-of-range page.
        let mut paged =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(corpus())).paged(true);
        let paged_handle = paged.handle();
        {
            let mut p = MockPainter::new();
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut p as &mut dyn Painter,
                &openapp_style::Theme::light(),
                1.0,
                widget_id,
                &arena,
            );
            let _bounds_source = common::prepare_widget_geometry(
                &mut paged,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: WIN,
                },
            );
            paged.paint(
                &mut ctx,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: WIN,
                },
            );
        }
        let n = paged_handle.page_count().unwrap();
        assert!(n >= 2, "corpus carves >= 2 pages");
        assert!(!call(&paged_handle, n, &arena), "out-of-range page → false");
        assert_eq!(paged_handle.page_content_version(n), None);
    });
}

// ── (2) the replay puts the page's ink into the thumbnail rect ──────────────
#[test]
fn thumbnail_has_the_pages_ink() {
    on_main(|| {
        let (mut h, _handle) = mount();
        let thumb = thumbnail_pixels(&mut h);
        assert!(
            distinct_colors(&thumb) > 1,
            "the thumbnail rect is blank — paint_page drew no content into it"
        );
        // Sanity: the post-replay landmark actually painted (proves the frame
        // reached ThumbProbe's paint at all).
        let lm = region_pixels(&mut h, LANDMARK);
        assert!(lm.chunks_exact(4).any(|q| q == [0xFF, 0x00, 0xFF, 0xFF]));
    });
}

// ── (3) THE discriminator: content changes, geometry does not ───────────────
#[test]
fn glyph_only_edit_changes_the_thumbnail_but_not_the_geometry() {
    on_main(|| {
        let (mut h, handle) = mount();

        let before_geom = page0_geometry(&handle);
        assert!(!before_geom.is_empty(), "page 0 has placed slices");
        let before = thumbnail_pixels(&mut h);

        // One character at the end of the short title line — no wrap moves.
        type_into_block0(&handle, "Z");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let after_geom = page0_geometry(&handle);
        assert_eq!(
            before_geom, after_geom,
            "premise broken: the edit moved a line box, so this is no longer a \
             glyph-ONLY change and the ink bars would legitimately move"
        );

        let after = thumbnail_pixels(&mut h);
        assert!(
            changed(&before, &after) > 0,
            "page 0's slice geometry is UNCHANGED yet a word on the page changed, \
             and the thumbnail's pixels did not move — the rail is drawing line \
             GEOMETRY, not content (docs/GAPS.md G78)."
        );
    });
}

// ── (4) content only — a selection repaints the editor, not the thumbnail ───
#[test]
fn thumbnail_is_content_only_ignores_selection() {
    on_main(|| {
        let (mut h, handle) = mount();

        let editor_rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: EDITOR_W,
                height: WIN.height,
            },
        };
        let editor_before = region_pixels(&mut h, editor_rect);
        let thumb_before = thumbnail_pixels(&mut h);

        // A live selection over the title on page 0 (the top of BOTH the editor
        // and the thumbnail).
        handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            }..DocCaret {
                block: 0,
                pos: BytePos(9),
            },
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let editor_after = region_pixels(&mut h, editor_rect);
        let thumb_after = thumbnail_pixels(&mut h);

        // Calibration: the selection really did repaint the editor.
        assert!(
            changed(&editor_before, &editor_after) > 0,
            "the editor did not show the selection band — witness miscalibrated"
        );
        // The content-only invariant: the thumbnail is byte-identical.
        assert_eq!(
            changed(&thumb_before, &thumb_after),
            0,
            "the thumbnail changed when only the SELECTION did — paint_page must \
             be CONTENT ONLY (no selection / find band, no caret, no block \
             outline)"
        );
    });
}

// ── (5) transform hygiene — the replay restores what it pushed ──────────────
#[test]
fn paint_page_does_not_leak_its_transform() {
    on_main(|| {
        let (mut h, _handle) = mount();
        let lm = region_pixels(&mut h, LANDMARK);
        // Every inset pixel of the landmark must be the exact magenta — if
        // paint_page leaked its (≈0.3×) scale + DST translate, the fill stamped
        // AFTER it would be shrunk/displaced and these pixels would not be solid.
        assert!(
            lm.chunks_exact(4).all(|q| q == [0xFF, 0x00, 0xFF, 0xFF]),
            "the post-replay landmark is not solid magenta — paint_page leaked \
             its transform (missing save/restore bracket)"
        );
    });
}

// ── (6) content-version fingerprint ─────────────────────────────────────────
#[test]
fn page_content_version_moves_on_a_glyph_edit_stable_on_a_repaint() {
    on_main(|| {
        let (mut h, handle) = mount();

        let v0 = handle.page_content_version(0).expect("paged version");
        assert_eq!(
            handle.page_content_version(0),
            Some(v0),
            "stable on re-query"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.page_content_version(0),
            Some(v0),
            "stable across a pure repaint with no edit"
        );

        // An edit to a LATER page must not move page 0's version.
        let n = handle.page_count().unwrap();
        assert!(n >= 2);
        handle.with_history(SnapshotSource::Structural, |m| {
            let last_block = m.block_count() - 1;
            m.insert_text(
                DocCaret {
                    block: last_block,
                    pos: BytePos(usize::MAX),
                },
                "q",
            );
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.page_content_version(0),
            Some(v0),
            "an edit on a later page changed page 0's content version — the \
             per-page fingerprint is too coarse and the rail would repaint an \
             unchanged thumbnail"
        );

        // A glyph-only edit ON page 0 must move it.
        type_into_block0(&handle, "Z");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let v1 = handle.page_content_version(0).expect("paged version");
        assert_ne!(
            v1, v0,
            "a glyph-only edit on page 0 left its content version unchanged — \
             the rail's real thumbnail would go stale (docs/GAPS.md G78)"
        );
    });
}

fn export_destination() -> openapp_widget::DetachedPaintFixture {
    // The explicit export capability owns this destination independently of
    // the mounted editor source. No mounted owner key is borrowed or forged.
    openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
        openapp_signals::Signal::new(Some(DST)).read_only(),
        openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
    ))
}

/// RDA-0 compares a mounted content replay and its edited-content operation stream.
#[test]
fn rda0_capture_page_replay_frames_and_operation_streams() {
    on_main(|| {
        let output = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT").map(std::path::PathBuf::from);
        if let Some(path) = &output {
            std::fs::create_dir_all(path).unwrap();
        }
        let (mut h, handle) = mount();
        for state in ["initial", "edited"] {
            if state == "edited" {
                type_into_block0(&handle, "Z");
                for _ in 0..3 {
                    h.tick();
                }
            }
            assert!(distinct_colors(&thumbnail_pixels(&mut h)) > 1);
            if let Some(output) = &output {
                let stem = format!("replay-{state}");
                std::fs::write(output.join(format!("{stem}.rgba")), h.framebuffer_rgba()).unwrap();
                openapp_widgets_testkit::dump::dump_with_traces(&mut h, &output.join(&stem), None)
                    .expect("reference dump");
                std::fs::write(
                    output.join(format!("{stem}.txt")),
                    format!(
                        "page0_geometry={:?}\ncaret={:?}\nformat={:?}\n",
                        page0_geometry(&handle),
                        handle.caret(),
                        handle.caret_format()
                    ),
                )
                .unwrap();
            }
        }
    });
}
