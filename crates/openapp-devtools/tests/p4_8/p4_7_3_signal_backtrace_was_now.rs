//! **P4.7.3 — live invariant: Signal Backtrace `was → now` value +
//! `#[track_caller]` call-site through the REAL producer.**
//!
//! Card: `docs/build/phase4.7/cards/p4-7-3-signal-set-was-now.md`.
//! dr-03 follow-up: select the application's write by its caller file rather
//! than the first framework initialization signal, drive dirty frames explicitly,
//! and give the rendered-content probe enough width for the complete row.
//!
//! These witnesses pin the §15.5 (ARCHITECTURE.md:6085) Signal Backtrace
//! contract halves this card delivers:
//!   - the pane renders, per write, the **value-before** and
//!     **value-after** (the §15.3:5948 `prev`/`new` Debug payload), and
//!   - the rendered call-site is the **application code that called
//!     `.set()`** (the `#[track_caller]` caller location), not the
//!     producer-internal `openapp-signals/src/signal.rs` expansion site.
//!
//! # Pixel-witness BINDING
//!
//! Each witness (a) drives a **production-shape** frame
//! (`install_devtools` → `HeadlessHarness::new` → `openapp_widget::WidgetApp::draw` →
//! `Runtime::tick`) so a REAL `Signal::set` lands a `signal::set` event
//! in the live `DevToolsSubscriber` ring through the real producer (NOT a
//! synthesized `TraceRecord` — the F10 anti-pattern the p4_4_6b seam test
//! warns against), and (b) asserts the **rendered row text** the
//! `SignalBacktracePane` lays out during its real `Renderable::paint`
//! body — captured via a recording `Painter` that reads each
//! `draw_paragraph`'s `PaintCacheKey` (which carries the laid-out text).
//! NONE asserts merely "the span fired" / "the field is in the ring":
//! the assertion is on the painted paragraph stack reached through the
//! full **producer → ring → SignalBacktrace::entries → pane → paragraph**
//! chain. NEVER uses `HeadlessHarness::open_secondary_window`.
//!
//! # Why the pane is painted through a hand-built `PaintCtx`
//!
//! The production renderer paints the pane via `Renderable::paint` onto a
//! real Skia surface (raster pixels). Pane *row text* is not recoverable
//! from a raster without OCR, and `MockPainter` records only the
//! paragraph's intrinsic SIZE (mock.rs:60 — the only structural property
//! the object-safe `Paragraph` trait exposes). The text IS recoverable
//! through `Paragraph::cache_key()`: `LaidOutParagraph::from_simple_string`
//! (the constructor the pane uses for every row, signal_backtrace.rs:199)
//! always stamps `Some(PaintCacheKey::new(text, ...))`, and `PaintCacheKey`
//! derives `Debug` over a `ParagraphKey { text, .. }`, so
//! `format!("{key:?}")` yields the full row string. The witness records
//! that text in a recording `Painter` and asserts on it. The PRODUCER
//! drive is fully production-shape (HeadlessHarness → draw → tick); the
//! pane is painted through the SAME `Renderable::paint` entry the runtime
//! calls, over the SAME shared ring `install_devtools` wired (the
//! `with_current_subscriber` read inside the pane body sees the
//! producer-driven ring — flame_witness.rs Risk-2 note).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalBacktracePane,
};
use openapp_geo::Size;
use openapp_paint::{Color, Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget};

// ════════════════════════════════════════════════════════════════════════
//  A production-shape root that performs a REAL Signal::set during paint.
// ════════════════════════════════════════════════════════════════════════
//
// The root owns a `Signal<i32>` (a `Debug` value type) and, during its
// `paint` body, reads the current value and `set`s value+1 — exactly the
// p4_4_6b in-frame `signal::set` shape (CrossPaneRoot, end_to_end_seam.rs:
// 176-185). So the `signal::set` event's parent is the live `widget::paint`
// span under the frame, and across ≥2 frames the second write has a genuine
// before-value (41) and after-value (42). The set is THIS file's source
// line — the `#[track_caller]` caller site W2 asserts.

struct SetDuringPaintRoot {
    /// Written during paint (peek+set, no subscription → no feedback loop).
    sig: Signal<i32>,
}

impl SetDuringPaintRoot {
    fn new(initial: i32) -> Self {
        Self {
            sig: Signal::new(initial),
        }
    }
}

impl Renderable for SetDuringPaintRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // REAL in-frame write: prev = current value, new = prev + 1. The
        // `signal::set` parent is the live `widget::paint` span. This is
        // the application call-site `#[track_caller]` must capture (W2).
        let prev = self.sig.peek();
        self.sig.set(prev + 1);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for SetDuringPaintRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SetDuringPaintRoot"
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Recording painter — captures each draw_paragraph's laid-out text.
// ════════════════════════════════════════════════════════════════════════
//
// The text is recovered via `Paragraph::cache_key()` → Debug. The pane
// builds every row via `LaidOutParagraph::from_simple_string` which stamps
// a `PaintCacheKey` carrying the row text; the Debug of that key contains
// the literal string the pane laid out. This is RENDERED STRUCTURE (the
// exact paragraphs the pane submitted to the painter during its real
// paint body), not a ring read.

#[derive(Default)]
struct TextRecordingPainter {
    /// Debug-rendered cache keys for every drawn paragraph (carry the text).
    paragraph_texts: Vec<String>,
}

impl TextRecordingPainter {
    /// True iff some recorded paragraph's text contains all needles.
    fn any_paragraph_contains_all(&self, needles: &[&str]) -> bool {
        self.paragraph_texts
            .iter()
            .any(|t| needles.iter().all(|n| t.contains(n)))
    }

    /// True iff some recorded paragraph's text contains `needle`.
    fn any_paragraph_contains(&self, needle: &str) -> bool {
        self.paragraph_texts.iter().any(|t| t.contains(needle))
    }

    /// All recorded paragraph texts joined (for assertion messages).
    fn dump(&self) -> String {
        self.paragraph_texts.join(" | ")
    }
}

impl openapp_paint::PainterSealForTest for TextRecordingPainter {}
impl Painter for TextRecordingPainter {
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
        _origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        // The laid-out text is carried in the PaintCacheKey
        // (LaidOutParagraph::from_simple_string stamps it). Debug renders
        // the inner `text` field. A None key (never the case for the
        // pane's rows) records an empty marker so the count stays honest.
        let text = paragraph
            .cache_key()
            .map(|k: PaintCacheKey| format!("{k:?}"))
            .unwrap_or_else(|| "<no-cache-key>".to_string());
        self.paragraph_texts.push(text);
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

// ════════════════════════════════════════════════════════════════════════
//  harness helpers
// ════════════════════════════════════════════════════════════════════════

/// Drive ≥2 real producer frames through the production-shape path so the
/// root's in-paint `Signal::set` lands `signal::set` events in the shared
/// ring with a genuine before→after pair (e.g. 41 → 42 on the 2nd write).
fn drive_producer_frames(initial: i32) -> u64 {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = openapp_widget::WidgetApp::new_once(|| {
        openapp_widget::WidgetApp::root(SetDuringPaintRoot::new(initial))
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // ≥2 ticks: first warmup write (initial → initial+1), second the
    // measured before→after pair.
    for _ in 0..3 {
        harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("producer runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();
    }
    // Discover the signal id the producer actually wrote (read from the
    // ring via SignalGraph, the same way p4_4_6b SC-7 keys the per-signal
    // backtrace) so the pane binds the REAL signal, not the default id.
    with_current_subscriber(|sub| {
        SignalGraph
            .writes(sub)
            .iter()
            .find(|w| {
                w.file
                    .as_deref()
                    .is_some_and(|file| file.ends_with("p4_7_3_signal_backtrace_was_now.rs"))
            })
            .map(|w| w.signal_id)
            .expect("the application paint must emit a signal::set with its caller site")
    })
    .expect("install_devtools wired the shared subscriber")
}

/// Paint `SignalBacktracePane::for_signal(sid)` MOUNTED (its runtime's paint
/// walk, the same one a window runs) over the shared producer-driven ring,
/// capturing the laid-out row text.
///
/// w6-05b2-i — the pane's rows are its list child's mounted nodes, painted by
/// the runtime's walk.
fn paint_pane_capture_text(sid: u64) -> TextRecordingPainter {
    let mut painter = TextRecordingPainter::default();
    // Fit the full caller path and small before/after values. Narrow cards
    // deliberately elide row text (dr-00); this pins its content.
    let mut harness = crate::mounted_pane::mount(
        move || SignalBacktracePane::for_signal(sid),
        Size {
            width: 1100.0,
            height: 340.0,
        },
    );
    crate::mounted_pane::paint(&mut harness, &mut painter);
    painter
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — renders `was → now` value through the real producer (AC-1, AC-2)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=C11/C16 × L5; kind=mechanism-witness; mechanism=signal_backtrace_pane_renders_was_now_value_through_real_producer via production-shape drive (install_devtools → HeadlessHarness::new → openapp_widget::WidgetApp::draw → Runtime::tick) of a root that performs a REAL Signal::set during paint, then paints SignalBacktracePane through its real Renderable::paint over the same shared ring and asserts a laid-out ROW PARAGRAPH carries the actual value-before AND value-after in `was → now` order, NOT a span firing
#[test]
fn signal_backtrace_renders_was_now_value_through_real_producer() {
    on_main(|| {
        // Drive the real producer: initial=41 → 1st write 41→42, 2nd 42→43.
        // Either completed write gives a concrete before→after pair.
        let sid = drive_producer_frames(41);

        let painter = paint_pane_capture_text(sid);

        // The pane painted SOMETHING (header + ≥1 row, not just the empty
        // hint) — the row paragraphs are present. This rules out a vacuous
        // pass: the pane DOES render rows today, just without value text.
        assert!(
            !painter.paragraph_texts.is_empty(),
            "[P4.7.3 W1] the pane must paint ≥1 paragraph (header + rows). \
             Recorded: {}",
            painter.dump()
        );

        // RENDERED FACT (AC-1 + AC-2): a painted ROW carries the documented
        // `file:line — was → now` shape with the ACTUAL before/after values.
        // The producer wrote 41→42 (and 42→43); a row must render the
        // value-before AND value-after joined by the `→` separator the
        // §15.5 contract + signal_backtrace.rs:5 rustdoc mandate.
        let renders_was_now = painter.any_paragraph_contains_all(&["41", "42", "→"])
            || painter.any_paragraph_contains_all(&["42", "43", "→"]);
        assert!(
            renders_was_now,
            "[P4.7.3 W1] a painted Signal Backtrace row must render the documented \
             `file:line — was → now` shape carrying the ACTUAL value-before and value-after \
             of the write (the §15.3:5948 `prev`/`new` Debug payload the REAL producer emitted), \
             e.g. \"41\" and \"42\" joined by the `→` separator. Painted paragraphs: {}",
            painter.dump()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — renders the CALLER site, not signal.rs (AC-3, C16-track_caller)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=C16-track_caller × L5; kind=mechanism-witness; mechanism=signal_backtrace_pane_renders_caller_site_not_signals_internals via production-shape drive of a root whose paint calls Signal::set from THIS test file, then paints SignalBacktracePane over the same ring and asserts the laid-out ROW file:line is the application call-site (this test file) AND does NOT contain the producer-internal signal.rs expansion site, NOT a span firing
#[test]
fn signal_backtrace_renders_caller_site_not_signals_internals() {
    on_main(|| {
        let sid = drive_producer_frames(41);

        let painter = paint_pane_capture_text(sid);

        assert!(
            !painter.paragraph_texts.is_empty(),
            "[P4.7.3 W2] the pane must paint ≥1 paragraph. Recorded: {}",
            painter.dump()
        );

        // RENDERED FACT (AC-3): the row's call-site is the APPLICATION code
        // that called `.set()` — this test file (the `#[track_caller]`
        // caller location) — NOT the producer-internal `signal.rs`.
        let renders_caller = painter.any_paragraph_contains("p4_7_3_signal_backtrace_was_now");
        let leaks_signals_internal = painter.any_paragraph_contains("signal.rs");
        assert!(
            renders_caller && !leaks_signals_internal,
            "[P4.7.3 W2] a painted Signal Backtrace row must render the APPLICATION call-site \
             (this test file, captured via `#[track_caller]` + `Location::caller()`) and must \
             NOT render the producer-internal `signal.rs` expansion site. \
             renders_caller={renders_caller}, leaks_signals_internal={leaks_signals_internal}. \
             Painted paragraphs: {}",
            painter.dump()
        );
    });
}
