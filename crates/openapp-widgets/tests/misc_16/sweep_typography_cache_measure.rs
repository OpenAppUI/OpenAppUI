//! **The paragraph-cache is a real memo — swept across all four editable
//! widgets.** A cross-widget sweep of the CACHE / MEASURE-PATH correctness
//! invariants the §8-typography-cascade work introduced, framed around the ONE
//! property the [`FieldParagraphCache`](openapp_widgets) exists for and pinned
//! nowhere else at the widget level: **a steady-state repaint (a caret blink)
//! is a cache HIT that does NOT re-shape, and a resolved-size change is a cache
//! MISS that does NOT serve stale ink.**
//!
//! # Why an Arc-identity spy, not just the ink
//!
//! The per-widget typography witnesses (`behav_text_field_typography.rs` et al.)
//! read the `DrawParagraph` intrinsic SIZE, which proves the resolved size
//! reached the shaper but CANNOT tell a cache hit from a miss on unchanged
//! content — a re-shape at the same size yields byte-identical ink. So this file
//! records something the ink cannot express: the **identity of the
//! `Arc<LaidOutParagraph>`** each `draw_paragraph_cached` call carried.
//!
//! All four widgets draw their text through
//! [`Painter::draw_paragraph_cached`](openapp_paint::Painter::draw_paragraph_cached)
//! with the `Arc` the [`FieldParagraphCache::get_or_build`] memo returned. A
//! cache HIT returns `Arc::clone` of the SAME allocation (same data pointer); a
//! MISS builds a fresh `Arc::new` (a different allocation). The [`ParaSpy`]
//! painter captures each `Arc`'s data pointer AND retains a clone of the `Arc`,
//! so a freed allocation's address can never be reused mid-test — making both
//! `id2 == id1` (a hit) and `id3 != id1` (a genuine rebuild, not an
//! address-reuse coincidence) reliable.
//!
//! # What each arm drives (one arm per widget)
//!
//! ONE mounted widget, three real `Runtime::layout` + `Runtime::paint` passes:
//!
//! 1. **Frame 1** — cold cache ⇒ the widget shapes its text (the `Arc` is minted).
//! 2. **Frame 2** — a PURE repaint: no re-layout, no model mutation, no pref
//!    change. This is exactly a focus-gated caret blink (which damages only the
//!    caret sliver and repaints). The cache MUST report a HIT and serve the SAME
//!    `Arc` — `id2 == id1` — so the blink pays a pointer clone, not a re-shape.
//!    This is the property the cache was built for (its module doc: "collapse
//!    [the blink] to a pointer clone on the steady-state frame").
//! 3. **Frame 3** — the user drags the macOS "larger text" slider
//!    (`text_scale = 1.5`) under the ALREADY-MOUNTED widget. The resolved font
//!    size moved while the text, color, version and width did NOT, so ONLY the
//!    `TypographyKey` can distinguish the frames. The cache MUST rebuild — a
//!    DIFFERENT `Arc` (`id3 != id1`) whose ink is `1.5×` as wide. Serving the
//!    stale `Arc` here is the exact accessibility defect the cascade work closed.
//!
//! Both directions matter and neither alone is band-aidable: a cache that always
//! rebuilds passes (3) but fails (2); a cache that never rebuilds passes (2) but
//! fails (3).
//!
//! # This also witnesses "no re-shape on the steady-state paint path"
//!
//! The shape closure (`Self::shape` / the `layout_styled` closure) is where any
//! font-stack work — including any hypothetical `FontMgr::new()` — would live. A
//! cache HIT on frame 2 means that closure is NOT invoked, so the steady-state
//! repaint does no shaping and touches no font manager. (The first-paint shape
//! itself routes through `TextLayoutEngine::new()`, whose default
//! `FontCollection` — and its one `FontMgr::new()` — is a process-lifetime
//! thread-local, not a per-call allocation; that is a source-level invariant,
//! stated here rather than pinned, because a clone of a cached collection has no
//! behavioral signature to observe.)
//!
//! # AP#18 revert-replay (EXECUTED, not reasoned)
//!
//! * Drop `|| c.typography != *typography` from
//!   [`FieldParagraphCache::get_or_build`]'s `needs_rebuild`
//!   (`field_paragraph_cache.rs`) → every arm's MISS half flips RED: frame 3
//!   reports a HIT (`id3 == id1`) and serves the stale 1.0× ink (ratio `1.0`,
//!   not `1.5`). The HIT half (`id2 == id1`) stays GREEN — confirming the two
//!   halves are independent. Verified by executing the revert against this file
//!   and observing all four arms fail on the `id3 != id1` / `ratio ≈ 1.5`
//!   assertions, then restoring.
//! * Force `needs_rebuild = true` unconditionally in the same function → the HIT
//!   half flips RED (frame 2 mints a fresh `Arc`, `id2 != id1`): the memo is
//!   gone and every blink re-shapes.
//!
//! # The correction hit-test rides the painted paragraph (all four widgets)
//!
//! The lower half of this file (behind `--features spellcheck,__test-support`)
//! sweeps the SECOND consumer of each widget's own text geometry — the
//! right-click correction menu's `misspelled_rows_at` — across all four widgets.
//! `TextField` / `TextArea` carry dedicated files
//! (`behav_text_field_correction_hit_test.rs`,
//! `behav_text_area_correction_hit_test.rs`); the two RICH widgets had NO such
//! witness before this sweep. See the `correction` module doc for the mechanism
//! and its own AP#18 revert.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{AccessibilityPreferences, ComputedStyle};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{rich_text_area, rich_text_field, text_area, text_field};

use common::on_main;

/// Wide + tall enough that neither the single-line fields nor the (default
/// no-wrap) areas ever wrap `CONTENT`, even at `text_scale = 1.5`.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line ink width scales linearly with the
/// resolved size, so the `1.5×` ratio is exact.
const CONTENT: &str = "Hello world";

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer sizes; this only
/// absorbs f32 division noise.
const EPS: f32 = 0.02;

/// The `text_scale` the "larger text" slider produces at one notch up — the
/// same 1.5× the accessibility witnesses use.
const SCALE: f32 = 1.5;

// ──────────────────────────────────────────────────────────────────────────
// The Arc-identity spy painter.
// ──────────────────────────────────────────────────────────────────────────

/// One recorded `draw_paragraph_cached` call: the served paragraph's data
/// pointer (its cache identity), its intrinsic ink size, and the draw origin.
#[derive(Clone, Copy, Debug)]
struct ParaRecord {
    /// `Arc::as_ptr` data address — EQUAL across frames iff the SAME cached
    /// `Arc<LaidOutParagraph>` was served (a cache hit).
    id: usize,
    /// `Paragraph::intrinsic_size()` — the real shaped-glyph box.
    ink: Size,
    /// Where the painter drew it (unused by the assertions, kept for diagnostics).
    #[allow(dead_code)]
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
}

/// A [`Painter`] that records the identity + ink of every cached paragraph draw
/// and RETAINS the `Arc`s so a freed allocation's address can never be reused
/// mid-test (which would make a rebuild masquerade as a hit). Every other paint
/// op is a no-op — this file asserts only on the paragraph stream.
struct ParaSpy {
    records: Vec<ParaRecord>,
    /// Keeps every served paragraph alive for the lifetime of the spy so the
    /// allocator cannot hand a rebuild the address a still-compared earlier
    /// paragraph occupies.
    _retained: Vec<Arc<dyn Paragraph>>,
}

impl ParaSpy {
    fn new() -> Self {
        Self {
            records: Vec::new(),
            _retained: Vec::new(),
        }
    }
}

impl openapp_paint::PainterSealForTest for ParaSpy {}
impl Painter for ParaSpy {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        // Defensive: the four editable widgets all draw through
        // `draw_paragraph_cached`, so this non-cache path should never fire for
        // their text. If it ever does, record the reference address so the arm
        // still sees SOMETHING (and the `records.len() == 3` sanity catches a
        // divergence) rather than silently dropping the draw.
        let id = paragraph as *const dyn Paragraph as *const () as usize;
        self.records.push(ParaRecord {
            id,
            ink: paragraph.intrinsic_size(),
            origin,
        });
    }
    fn draw_paragraph_cached(
        &mut self,
        paragraph: Arc<dyn Paragraph>,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let id = Arc::as_ptr(&paragraph) as *const () as usize;
        let ink = paragraph.intrinsic_size();
        self.records.push(ParaRecord { id, ink, origin });
        // Retain so this allocation's address stays occupied for the whole test.
        self._retained.push(paragraph);
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ──────────────────────────────────────────────────────────────────────────
// The three-frame drive.
// ──────────────────────────────────────────────────────────────────────────

/// Mount `build()`'s widget as the `Runtime` root, then run the three passes the
/// module doc describes (cold shape → pure repaint → post-`text_scale` repaint)
/// against ONE [`ParaSpy`], and return it. The prefs signal is reset to `1.0×`
/// before and after so a sibling test on the shared worker cannot inherit the
/// scale.
fn drive_three_frames(seed: u64, build: impl FnOnce() -> Box<dyn Widget>) -> ParaSpy {
    openapp_text::install_default_text_model_registry_factory();
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root: Box<dyn Widget> = runtime.scope_run(build);
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    let mut spy = ParaSpy::new();

    // Frame 1 — cold cache: the widget shapes its text (mints the Arc).
    runtime.layout(VIEWPORT);
    runtime.paint(&mut spy as &mut dyn Painter);

    // Frame 2 — a caret-blink-equivalent repaint. A real blink DAMAGES the caret
    // sliver, which flips the widget's paint-dirty bit and drives a repaint with
    // the content UNCHANGED; `Runtime::paint` is damage-gated, so a bare second
    // paint of a clean tree would draw nothing at all. `mark_root_paint_dirty_
    // window_scoped` flips exactly that bit (the same bit the blink-damage path
    // flips), so the widget repaints — through `get_or_build` — WITHOUT any
    // change to the text, typography, color, version or width. The cache must
    // therefore serve the SAME Arc.
    assert!(
        runtime.mark_root_paint_dirty_window_scoped(),
        "harness: the mounted root must exist to be marked paint-dirty"
    );
    runtime.paint(&mut spy as &mut dyn Painter);

    // The user drags the "larger text" slider under the mounted widget.
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = SCALE;
    AccessibilityPreferences::set_system_for_test(prefs);

    // Frame 3 — the SAME mounted widget, resolved size moved: the cache must
    // rebuild (a different Arc, 1.5× ink).
    runtime.layout(VIEWPORT);
    runtime.paint(&mut spy as &mut dyn Painter);

    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    drop(runtime);
    spy
}

/// The shared assertion body: exactly three paragraph draws; frame 2 is a HIT
/// (same Arc as frame 1); frame 3 is a MISS (different Arc, 1.5× ink).
fn assert_hit_then_scale_miss(widget: &str, spy: &ParaSpy) {
    assert_eq!(
        spy.records.len(),
        3,
        "{widget}: expected exactly one cached paragraph draw per paint × 3 \
         paints; got {} records ({:?}). More than one draw per frame would mean \
         an extra paragraph (placeholder/selection/squiggle) leaked into the \
         steady-state paint and the frame→record mapping is not 1:1.",
        spy.records.len(),
        spy.records
    );
    let f1 = spy.records[0];
    let f2 = spy.records[1];
    let f3 = spy.records[2];

    eprintln!(
        "[cache-sweep {widget}] ids {:#x}/{:#x}/{:#x}  inks {:?}/{:?}/{:?}",
        f1.id, f2.id, f3.id, f1.ink, f2.ink, f3.ink
    );

    assert!(
        f1.ink.width > 1.0,
        "{widget}: degenerate frame-1 ink {:?} — the widget never shaped; the \
         ratio assertion below would be vacuous",
        f1.ink
    );

    // ── THE HIT — a pure repaint (blink) serves the SAME cached Arc, no re-shape.
    assert_eq!(
        f2.id, f1.id,
        "{widget}: a PURE repaint (no re-layout, no mutation — a caret blink) \
         must be a cache HIT that serves the SAME Arc<LaidOutParagraph> \
         (id {:#x} vs {:#x}). A different id means the blink re-shaped the whole \
         field's text — the exact cost the FieldParagraphCache exists to \
         collapse to a pointer clone.",
        f2.id, f1.id
    );
    // Belt-and-braces: a hit necessarily reports byte-identical ink.
    assert_eq!(
        f2.ink.width, f1.ink.width,
        "{widget}: the cache-hit frame must report byte-identical ink; got {} vs {}",
        f2.ink.width, f1.ink.width
    );

    // ── THE MISS — a text_scale bump busts the cache: a different Arc, 1.5× ink.
    assert_ne!(
        f3.id, f1.id,
        "{widget}: a text_scale 1.0 -> 1.5 write under the ALREADY-MOUNTED widget \
         must REBUILD the paragraph (a NEW Arc), not serve the one cached at the \
         old scale; got the same id {:#x}. The text, color, version and width did \
         not move, so only the TypographyKey can invalidate this entry — an equal \
         id is the stale-serve accessibility defect.",
        f3.id
    );
    let r = f3.ink.width / f1.ink.width;
    assert!(
        (r - SCALE).abs() < EPS,
        "{widget}: the rebuilt paragraph must shape {SCALE}× as wide as the 1.0× \
         one; got ratio {r} ({} vs {}). Exactly 1.0 means the rebuild re-shaped \
         at the stale size (or served the stale Arc) — the Arc-id check alone \
         would not have caught a rebuild-at-wrong-size.",
        f3.ink.width,
        f1.ink.width
    );
}

// ──────────────────────────────────────────────────────────────────────────
// One arm per widget. Distinct window seeds keep the per-window runtimes apart.
// ──────────────────────────────────────────────────────────────────────────

#[test]
fn text_field_blink_hits_then_scale_busts_the_cache() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let spy = drive_three_frames(0xCA01, || {
                Box::new(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT))).build(),
                )
            });
            assert_hit_then_scale_miss("TextField", &spy);
        });
    });
}

#[test]
fn text_area_blink_hits_then_scale_busts_the_cache() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let spy = drive_three_frames(0xCA02, || {
                Box::new(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(CONTENT))).build(),
                )
            });
            assert_hit_then_scale_miss("TextArea", &spy);
        });
    });
}

#[test]
fn rich_text_field_blink_hits_then_scale_busts_the_cache() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let spy = drive_three_frames(0xCA03, || {
                Box::new(
                    rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain())).build(),
                )
            });
            assert_hit_then_scale_miss("RichTextField", &spy);
        });
    });
}

#[test]
fn rich_text_area_blink_hits_then_scale_busts_the_cache() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let spy = drive_three_frames(0xCA04, || {
                Box::new(
                    rich_text_area(StyledString::with_text(CONTENT, RichStyle::plain())).build(),
                )
            });
            assert_hit_then_scale_miss("RichTextArea", &spy);
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════
// The correction-menu hit-test rides the PAINTED paragraph — swept across all
// four widgets.
// ══════════════════════════════════════════════════════════════════════════
//
// The §8-cascade work moved every widget's `paint` off the hardcoded
// `DEFAULT_FONT_SIZE` onto the resolved size, but each widget has a SECOND
// consumer of its own text geometry: the right-click correction menu's
// `misspelled_rows_at`. That consumer used to RE-SHAPE the model text at the
// constant 14.0 and hit-test against THAT paragraph, so at any cascade-resolved
// (non-default) size the correction hit-test disagreed with paint by exactly the
// resolved ratio — a right-click on the visual centre of a squiggled word
// resolved into a DIFFERENT word (wrong-word corrections, or none). The fix makes
// all four read `paragraph_cache.peek()` — THE paragraph the painter drew.
//
// `TextField` / `TextArea` carry dedicated witnesses
// (`behav_text_field_correction_hit_test.rs`,
// `behav_text_area_correction_hit_test.rs`); the two RICH widgets had NO such
// test before this sweep. All four are pinned here so the class is witnessed in
// one place across the whole family.
//
// # The band-aid-immune observable (identical to the dedicated files)
//
// Never a hardcoded x. Each arm DISCOVERS the click point through production
// geometry: a left-click scan across the laid-out line keeps the x's whose caret
// (`place_at`, which peeks the painter's cache) lands strictly INSIDE the
// misspelled word — so "the caret landed in `foxx`" means "this x is over the
// painted `foxx` ink", at whatever size paint resolved. The RIGHT-click then goes
// to the median such x and the arm reads the REAL mounted `Popup<Menu>`'s row
// labels. The `EchoProvider`'s suggestion ECHOES the word it was asked about
// (`PICKED:<word>`), so the menu's own leading row NAMES which word the hit-test
// chose: `PICKED:foxx` (right), `PICKED:jumped` (a positive wrong-word pick —
// both words are flagged), or no `PICKED:` row (resolved off every span).
//
// # AP#18 revert-replay
//
// In any widget's `misspelled_rows_at`, replace `self.paragraph_cache.peek()?`
// with a fresh re-shape at the constant — e.g.
// `std::sync::Arc::new(openapp_text::LaidOutParagraph::from_simple_string(
//   &self.plaintext(), 14.0, openapp_paint::Color(0)))` — so the hit-test shapes
// at 14.0 while paint shapes at 21.0. The `_at_font_size` arm flips RED
// (`PICKED:jumped` / no pick); the `_at_default` control stays GREEN (both agree
// at 14.0). Verified by executing that swap in `rich_text_field.rs::
// misspelled_rows_at` and observing this file's `rich_text_field::
// corrects_clicked_word_at_font_size` fail (and only it, alongside the default
// control passing), then restoring.
//
// ## DO NOT delete / ignore / weaken these arms.

#[cfg(all(feature = "spellcheck", feature = "__test-support"))]
mod correction {

    use openapp_async::{install_spawner, noop_spawner};
    use openapp_geo::{Locale, Point, Size, WidgetId};
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{MouseButton, WindowId};
    use openapp_text::{EditHistory, RichStyle, SpellCheckProvider, StyledString, WordVerdict};
    use openapp_widget::{Runtime, WidgetApp};
    use openapp_widgets::{
        rich_text_area, rich_text_field, text_area, text_field, RichTextArea, RichTextField,
        TextArea, TextField,
    };

    use crate::common::on_main;

    /// ASCII by construction, so a `CaretPos` (a USV index) IS the byte offset and
    /// the scan can compare its caret readings against `str::find` byte positions.
    const CONTENT: &str = "the quick brown foxx jumped";
    /// The squiggled word the right-click targets.
    const TARGET: &str = "foxx";
    /// A SECOND flagged word, so a hit that lands off `TARGET` reports a positive
    /// wrong-word pick rather than a silent miss.
    const DECOY: &str = "jumped";
    /// Wide enough that no widget wraps `CONTENT` even at 21pt; tall enough for a
    /// single-line field root's one line.
    const WINDOW: Size = Size {
        width: 600.0,
        height: 120.0,
    };
    const WARMUP_FRAMES: u64 = 3;
    /// 1.5× the 14.0 default — the ratio the macOS "larger text" pref produces.
    const OVERRIDE_FONT_SIZE: f32 = 21.0;

    /// Flags TARGET + DECOY; its suggestion NAMES the word it was asked about, so
    /// the mounted menu's rows identify which word the hit-test chose.
    struct EchoProvider;
    impl SpellCheckProvider for EchoProvider {
        fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
            if w == TARGET || w == DECOY {
                WordVerdict::MisSpelled
            } else {
                WordVerdict::Correct
            }
        }
        fn suggestions(&self, w: &str, _l: &Locale, _m: usize) -> Vec<String> {
            vec![format!("PICKED:{w}")]
        }
        fn supports_locale(&self, _l: &Locale) -> bool {
            true
        }
    }

    /// The `(start, end)` byte range of `word` in `CONTENT` (ASCII → byte == USV).
    fn word_range(word: &str) -> (usize, usize) {
        let start = CONTENT.find(word).expect("word present in CONTENT");
        (start, start + word.len())
    }

    /// The laid-out widget's window rect — the largest rect in the bounds snapshot
    /// (the root widget is the only large laid-out box).
    fn widget_rect(runtime: &Runtime) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        runtime
            .bounds_snapshot_for_test()
            .iter()
            .map(|(_, r)| *r)
            .filter(|r| r.size.width > 1.0 && r.size.height > 1.0)
            .max_by(|a, b| {
                let aa = a.size.width * a.size.height;
                let bb = b.size.width * b.size.height;
                aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("widget rect present after warmup")
    }

    // w5-198: the local `left_click` (down + up, click_count 1) is gone — the harness's `click_at` is the same fresh press, plus one frame.

    /// Every arm's shared assertion: the menu must LEAD with the echoed suggestion
    /// for the word the click was visually over.
    fn assert_picked_target(labels: &[String], what: &str) {
        assert_eq!(
            labels.first().map(String::as_str),
            Some(format!("PICKED:{TARGET}").as_str()),
            "{what}: the correction menu must LEAD with the suggestion for the word \
             the click was visually over ({TARGET:?}). `PICKED:{DECOY}` means the \
             hit-test resolved the WRONG word (shaping at DEFAULT_FONT_SIZE=14.0 \
             while paint shapes at the cascade-resolved size); no `PICKED:` row \
             means it resolved off every squiggled span. Got: {labels:?}"
        );
    }

    /// Generate the per-widget correction-hit-test harness + two arms
    /// (`_at_font_size` witness, `_at_default` control).
    ///
    /// * `$Widget` — concrete type for the arena downcast.
    /// * `$ctor`   — the builder expression (a fresh builder per mount).
    /// * `$pad_top`— the widget's top text inset (`PADDING.top`, or `0` for the
    ///   base `TextArea` which paints at `bounds.origin`), so the scan's y lands
    ///   on the one text line.
    macro_rules! correction_suite {
        ($name:ident, $Widget:ty, $ctor:expr, $pad_top:expr) => {
            mod $name {
                use super::*;
                use openapp_widgets_testkit::EditorProbeExt as _;

                // CARD A7 (land-rebase) — the text-family `font_size` builder
                // is now the `Styled` trait method; bring it into macro scope.
                use openapp_widget::Styled as _;

                fn mount(font_size: Option<f32>) -> (HeadlessHarness<WidgetApp>, WidgetId) {
                    openapp_text::install_default_text_model_registry_factory();
                    let app = WidgetApp::new(move || {
                        let mut b = $ctor;
                        if let Some(size) = font_size {
                            b = b.font_size(size);
                        }
                        WidgetApp::root(b.build())
                    });
                    let mut harness = HeadlessHarness::new(app, WINDOW);
                    { let __w606_frame_count:u64=WARMUP_FRAMES; let _=harness.now(); for _ in 0..__w606_frame_count { let _=harness.tick(); } }
                    let root = harness
                        .app()
                        .runtime(WindowId::MAIN)
                        .expect("MAIN runtime after WidgetApp::new")
                        .root()
                        .expect("root set to the widget id");
                    (harness, root)
                }

                fn with_widget<R>(
                    harness: &HeadlessHarness<WidgetApp>,
                    root: WidgetId,
                    f: impl FnOnce(&$Widget) -> R,
                ) -> R {
                    let runtime =
                        harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                    let arena = runtime.arena();
                    let w = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
                        .downcast_ref::<$Widget>()
                        .expect("root downcasts to the widget type");
                    f(w)
                }

                fn seed_spellcheck(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) {
                    with_widget(harness, root, |w| {
                        w.install_spell_provider(EchoProvider);
                        w.run_spellcheck_pass_for_test(EchoProvider, Locale::EN_US);
                        // The noop spawner runs the scan synchronously but the
                        // worker→main deposit is queued — drain before applying.
                        let spans = w.squiggle_spans_for_test();
                        let target = word_range(TARGET);
                        assert!(
                            spans.iter().any(|s| s.start == target.0 && s.end == target.1),
                            "precondition: {TARGET:?} must be flagged at {target:?}; spans = {spans:?}"
                        );
                    });
                }

                fn caret_byte_after_click(
                    harness: &mut HeadlessHarness<WidgetApp>,
                    root: WidgetId,
                    pos: Point,
                ) -> Option<usize> {
                    debug_assert!(CONTENT.is_ascii());
                    let _ = harness.click_at(pos);
                    // ASCII CONTENT ⇒ the USV `CaretPos` index equals the byte
                    // offset `word_range` (from `str::find`) speaks in.
                    with_widget(harness, root, |w| w.probe().caret().map(|c| c.position_signal().get().0))
                }

                fn xs_over_word(
                    harness: &mut HeadlessHarness<WidgetApp>,
                    root: WidgetId,
                    word: &str,
                    y: f32,
                    x0: f32,
                    x1: f32,
                ) -> Vec<f32> {
                    let (start, end) = word_range(word);
                    let mut out = Vec::new();
                    let mut x = x0;
                    while x < x1 {
                        if let Some(byte) = caret_byte_after_click(harness, root, Point::new ( x, y )) {
                            if byte > start && byte < end {
                                out.push(x);
                            }
                        }
                        x += 1.0;
                    }
                    out
                }

                fn labels_from_right_click_on_target(font_size: Option<f32>) -> Vec<String> {
                    let (mut harness, root) = mount(font_size);
                    seed_spellcheck(&harness, root);

                    let rect = {
                        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
                        widget_rect(rt)
                    };
                    // Scan the actual prepared line, including its border/padding.
                    let caret = harness.app().runtime(WindowId::MAIN).unwrap()
                        .arena().caret_view_for(root, |v| v.local_rect()).flatten()
                        .expect("prepared editor caret");
                    let y = rect.origin.y + caret.origin.y + caret.size.height * 0.5;
                    let xs = xs_over_word(
                        &mut harness,
                        root,
                        TARGET,
                        y,
                        rect.origin.x,
                        rect.origin.x + rect.size.width,
                    );
                    assert!(
                        !xs.is_empty(),
                        "harness precondition: no x on the painted line resolves \
                         strictly inside {TARGET:?}. font_size={font_size:?}, rect={rect:?}"
                    );
                    // The median such x — the visual centre of the painted word.
                    let x = xs[xs.len() / 2];

                    assert_eq!(
                        harness
                            .app()
                            .runtime(WindowId::MAIN)
                            .expect("rt")
                            .popup_stack_depth(),
                        0,
                        "no popup before the right-click"
                    );

                    let right = openapp_platform::input_recipe::MouseDown {
                        pos: Point::new ( x, y ),
                        button: MouseButton::Right,
                        modifiers: Default::default(),
                        click_count: 1,
                    }.build();
                    let _ = harness.dispatch_event(&right);
                    { let __w606_frame_count: u64 = 1; let _ = harness.now(); for _ in 0..__w606_frame_count { let _ = harness.tick(); } };

                    let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
                    assert_eq!(
                        rt.popup_stack_depth(),
                        1,
                        "a right-click inside must mount exactly one context-menu popup"
                    );
                    crate::common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
                }

                /// The witness: at a cascade-resolved (non-default) size, a
                /// right-click on the painted centre of the squiggled word offers
                /// THAT word's corrections.
                #[test]
                fn corrects_clicked_word_at_font_size() {
                    on_main(|| {
                        install_spawner(noop_spawner());
                        let labels = labels_from_right_click_on_target(Some(OVERRIDE_FONT_SIZE));
                        eprintln!(
                            "[correction {} @{OVERRIDE_FONT_SIZE}] {labels:?}",
                            stringify!($name)
                        );
                        assert_picked_target(
                            &labels,
                            concat!(stringify!($name), " @font_size"),
                        );
                    });
                }

                /// The control: at the default cascade (14.0) the old re-shape and
                /// paint AGREED, so this passes on both sides of the fix — proving
                /// the scan genuinely resolves the clicked word, so the witness's
                /// RED at 21pt is the size divergence and not a broken scan.
                #[test]
                fn corrects_clicked_word_at_default() {
                    on_main(|| {
                        install_spawner(noop_spawner());
                        let labels = labels_from_right_click_on_target(None);
                        eprintln!("[correction {} @default] {labels:?}", stringify!($name));
                        assert_picked_target(&labels, concat!(stringify!($name), " @default"));
                    });
                }
            }
        };
    }

    correction_suite!(
        text_field_arm,
        TextField<EditHistory<openapp_text::GapBuffer>>,
        text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT))),
        4.0
    );
    correction_suite!(
        text_area_arm,
        TextArea<EditHistory<openapp_text::GapBuffer>>,
        text_area(EditHistory::new(openapp_text::GapBuffer::from(CONTENT))),
        0.0
    );
    correction_suite!(
        rich_text_field_arm,
        RichTextField<StyledString>,
        rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain())),
        4.0
    );
    correction_suite!(
        rich_text_area_arm,
        RichTextArea<StyledString>,
        rich_text_area(StyledString::with_text(CONTENT, RichStyle::plain())),
        4.0
    );
}
