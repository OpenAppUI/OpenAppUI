//! dr-03 triage: the original fixed-id defect is superseded by auto-tracking,
//! but this production witness still fails: default_signal_id_from takes the
//! last write from every window, so inspector window_size_registry signals
//! displace the inspected application's 41→42 / 42→43 writes. Kept RED as a
//! product gap; the auto-track projection needs inspected-origin isolation.
//!
//! **P4.7 REDx — AP#15 RED witness: the PRODUCTION-MOUNTED Signal Backtrace
//! pane shows the empty state for the inspected app's REAL (non-#1) write.**
//!
//! Companion to the committed `p4_7_3_signal_backtrace_was_now.rs`. That
//! card proved the §15.3 value payload (`prev`/`new` Debug) and the
//! `#[track_caller]` call-site are rendered — and they are GREEN at HEAD.
//! This witness pins a DISTINCT, still-RED defect: the pane the runtime
//! actually mounts (`SignalBacktracePane::new()`, bound to
//! `DEFAULT_SIGNAL_ID = 1`) never surfaces the inspected app's real writes,
//! because the inspected app's signal of interest is almost never id 1.
//!
//! # Why RED at HEAD (the spec-gap this witness encodes)
//!
//! ARCH §15.5 (docs/ARCHITECTURE.md:6176) — Signal Backtrace: "Filters the
//! ring to `signal::set` events on a chosen signal. Shows recent writes
//! with ... value-before, value-after. Identifies 'who keeps writing this
//! and why.'" The pane must surface the recent writes of the INSPECTED app
//! so ANY real interaction is visible — not a fixed id the inspected app
//! never writes.
//!
//! The production mount is `build_core_split_view()`
//! (`inner/window_widget.rs:159`), which mounts `SignalBacktracePane::new()`
//! — NOT `for_signal(id)`. `new()` sets `signal_id: None`
//! (`inner/panes_widget/signal_backtrace.rs:97-99`), and
//! `resolved_signal_id()` (`:113-115`) falls back to
//! `DEFAULT_SIGNAL_ID = 1` (`:77`). The §15.5 SplitView body is always
//! painted (the 9a five-region simultaneous layout), so this id-1 pane
//! paints every frame.
//!
//! Signals are allocated monotonically from a slotmap
//! (`openapp-signals/src/signal.rs:128-151`); the framework + DevToolsRoot
//! allocate signals first, so the inspected app's signal is NOT id 1. When
//! the pane queries `SignalBacktrace { signal_id: 1 }.entries()` and finds
//! no rows, it paints only the empty-state hint
//! `"(no writes captured for signal #1; try interacting with the app)"`
//! (`signal_backtrace.rs:205-216`) — the inspected write's value-before →
//! value-after NEVER reaches a painted row. The module rustdoc itself
//! (`signal_backtrace.rs:29-41`) flags the id-1 default as
//! "false-in-practice".
//!
//! # The production fix that greens it
//!
//! Auto-track the MOST-RECENTLY-WRITTEN signal when `signal_id` is `None`
//! (the `new()` mount): resolve the target from the ring's most recent
//! `signal::set` `"signal"` id, falling back to the empty state only when
//! the ring has zero writes. (Alternatives: aggregate ALL signals'
//! recent writes; or land the Phase-5 signal-selection affordance — both
//! also green this witness.) `for_signal(id)` stays the explicit Phase-5
//! override, so the AP#11 deferral is preserved.
//!
//! # Pixel-witness BINDING (§15.5 no-feedback-loop honored)
//!
//! The witness (a) drives a **production-shape** producer frame
//! (`install_devtools` → `HeadlessHarness::new` → `openapp_widget::WidgetApp::draw` →
//! `Runtime::tick`) so a REAL `Signal::set` on a non-#1 signal lands a
//! `signal::set` event in the live `DevToolsSubscriber` ring through the
//! real producer, then (b) paints the PRODUCTION-MOUNTED inspector via
//! `App::draw(WindowId::MAIN, &mut TextRecordingPainter, Size{1280,820})`
//! over `openapp_widget::WidgetApp::new_once(Box::new(openapp_widget::build_arena::paint_build(DevToolsRoot::new)))` — the exact
//! `App::draw → Runtime::layout → Runtime::paint → paint_subtree` walk over
//! `build_core_split_view`'s SplitView that reaches `SignalBacktracePane::
//! new()` (id 1) as the runtime paints it. The assertion is on the
//! **rendered row text** (recovered via `Paragraph::cache_key()` Debug, the
//! p4_7_3 mechanism), NOT "the span fired" / "the field is in the ring".
//! The inspector reads the shared ring; it never `set`s the inspected
//! signal — the §15.5 no-feedback-loop binding (ARCHITECTURE.md:6157) holds.
//! NEVER uses `HeadlessHarness::open_secondary_window`.
//!
//! # Why band-aid-immune
//!
//! (i) const rename `DEFAULT_SIGNAL_ID` 1→0 still fails — id 0 is also not
//! the inspected signal's id, so the query stays empty. (ii) Deleting the
//! empty-state hint fails the non-vacuous guard (no rows painted → empty
//! capture). (iii) Color/label tweaks add no value text. (iv) Hardcoding a
//! literal "41 → 42" in the pane fails because the witness DISCOVERS the
//! real `sid` from the live ring and the producer's actual values flow
//! through the full producer → ring → `SignalBacktrace::entries` → pane →
//! paragraph chain. Only a genuine fix that makes the production-mounted
//! pane track the inspected app's real writes flips it GREEN. The §15.3
//! value payload + caller are already GREEN at HEAD (p4_7_3), so this
//! witness is RED ONLY for the signal-id pinning defect.

// SEAM-TEST-TAXONOMY: cell=C11/C16×L5; kind=ap15-red-witness; mechanism=production-mounted SignalBacktracePane (id-1 new()) fails to render the inspected app's non-#1 real Signal::set value-before→after; drives install_devtools → producer HeadlessHarness frames → DevToolsRoot App::draw over the same shared ring and asserts a painted row carries the actual before/after values, NOT a span firing

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::Size;
use openapp_paint::{Color, Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{App as _, WindowId};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget};

// ════════════════════════════════════════════════════════════════════════
//  A production-shape root that performs a REAL Signal::set during paint.
//  (Reused verbatim from p4_7_3_signal_backtrace_was_now.rs.)
// ════════════════════════════════════════════════════════════════════════
//
// The root owns a `Signal<i32>` (a `Debug` value type) and, during its
// `paint` body, reads the current value and `set`s value+1 — the in-frame
// `signal::set` shape. So the `signal::set` event's parent is the live
// `widget::paint` span, and across ≥2 frames the writes have genuine
// before→after pairs (41→42, 42→43) with `prev`/`new` Debug payload (the
// §15.3 payload is GREEN at HEAD). CRITICAL for THIS witness: the signal is
// constructed AFTER a throwaway signal (and after install_devtools +
// DevToolsRoot wiring), so its slotmap id is NOT 1 — exactly the case the
// id-1-pinned production mount cannot surface.

struct SetDuringPaintRoot {
    /// Written during paint (peek+set, no subscription → no feedback loop).
    sig: Signal<i32>,
}

impl SetDuringPaintRoot {
    /// Construct the producer root, forcing the owned signal's slotmap id
    /// AWAY from 1 by first consuming one or more slotmap keys.
    fn new(initial: i32) -> Self {
        // Consume the first slotmap key(s) with a throwaway signal so the
        // INSPECTED signal below is allocated at id != 1. (The framework +
        // DevToolsRoot also allocate signals, so id 1 is taken long before
        // this in practice; this throwaway makes the non-#1 invariant
        // robust even in isolation.)
        let _decoy: Signal<i32> = Signal::new(0);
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
        // `signal::set` parent is the live `widget::paint` span.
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
//  (Reused verbatim from p4_7_3_signal_backtrace_was_now.rs.)
// ════════════════════════════════════════════════════════════════════════
//
// The text is recovered via `Paragraph::cache_key()` → Debug. The pane
// builds every row via `LaidOutParagraph::from_simple_string` which stamps
// a `PaintCacheKey` carrying the row text; the Debug of that key contains
// the literal string the pane laid out.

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
        // the inner `text` field. A None key records an empty marker so the
        // count stays honest.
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

/// Drive ≥3 real producer frames through the production-shape path so the
/// root's in-paint `Signal::set` lands `signal::set` events in the shared
/// ring with genuine before→after pairs (41→42, 42→43). Returns the signal
/// id read from its owning Signal handle, with a real ring write verified
/// through `SignalGraph`; framework publication order cannot select the id.
fn drive_producer_frames(initial: i32) -> u64 {
    let _ = install_devtools_with(DevToolsConfig::default());
    let mut actual_id = None;
    let app = openapp_widget::WidgetApp::new_once(|| {
        let producer = SetDuringPaintRoot::new(initial);
        actual_id = Some(producer.sig.id().as_u64());
        openapp_widget::WidgetApp::root(producer)
    });
    let actual_id = actual_id.expect("the actual inspected producer was constructed");
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // ≥3 ticks: warmup write, then ≥2 measured before→after pairs.
    for _ in 0..3 {
        let _ = harness.tick();
    }
    let wrote_actual = with_current_subscriber(|sub| {
        SignalGraph
            .writes(sub)
            .iter()
            .any(|write| write.signal_id == actual_id)
    })
    .expect("install_devtools wired the shared subscriber");
    assert!(
        wrote_actual,
        "the actual inspected Signal must have a real recorded write"
    );
    actual_id
}

/// Paint the PRODUCTION-MOUNTED inspector through the runtime's real
/// `App::draw → Runtime::tick → paint_subtree` walk over
/// `build_core_split_view`'s SplitView (which mounts
/// `SignalBacktracePane::new()`, id 1). Capture the laid-out row text.
///
/// CRITICAL: this drives `openapp_widget::WidgetApp::new_once(Box::new(openapp_widget::build_arena::paint_build(DevToolsRoot::new)))`
/// — NOT `SignalBacktracePane::for_signal(sid)`. Using `for_signal(sid)`
/// would BIND the real id and bypass the RED reason (the production mount
/// uses the id-1 `new()`).
fn paint_production_mount_capture_text() -> TextRecordingPainter {
    // Match the production inspector window's construction/draw isolation.
    let _inspector = openapp_trace::DevToolsScopeGuard::new();
    let mut painter = TextRecordingPainter::default();
    let mut app =
        openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new_once(|| {
            openapp_widget::WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        }));
    // The production paint entry: App::draw drives Runtime::tick over the
    // MAIN runtime (eagerly seeded by openapp_widget::WidgetApp::new), painting the whole
    // DevToolsRoot subtree — including the id-1 SignalBacktracePane — over
    // the SAME shared ring install_devtools wired.
    app.draw(
        WindowId::MAIN,
        &mut painter as &mut dyn Painter,
        Size {
            width: 1280.0,
            height: 820.0,
        },
    );
    painter
}

// ════════════════════════════════════════════════════════════════════════
//  RED witness — the production mount surfaces the inspected app's write
// ════════════════════════════════════════════════════════════════════════

#[test]
fn production_mounted_signal_backtrace_renders_inspected_apps_real_write() {
    on_main(|| {
        // 1. Drive the real producer (initial=41 → writes 41→42, 42→43) and
        //    retain the producer's REAL signal id and verify its live ring write.
        let sid = drive_producer_frames(41);

        // 2. Guard: the test genuinely exercises the NON-default case. If
        //    the env ever made the inspected signal id 1, the witness is
        //    INCONCLUSIVE (not falsely green) — fail loudly so a spurious
        //    green can never slip through.
        assert_ne!(
            sid, 1,
            "[P4.7 REDx] precondition: the inspected producer signal must be \
             id != 1 so the test exercises the id-1-pinning defect. The \
             producer constructs a throwaway signal first (and runs after \
             install_devtools + the framework's own signals), so the \
             inspected id should never be 1. Got sid=1 — witness inconclusive."
        );

        // 3. Paint the PRODUCTION-MOUNTED inspector (id-1 `new()` mount)
        //    through its real App::draw paint walk over the shared ring.
        let painter = paint_production_mount_capture_text();
        assert!(
            painter.any_paragraph_contains(&format!("Signal #{sid} — backtrace")),
            "the production selector must retain the actual inspected producer after teardown: {}",
            painter.dump()
        );

        // (a) Non-vacuous guard: the production inspector painted SOMETHING
        //     (chrome + the Signal Backtrace header + region content). An
        //     empty capture can't pass silently — and rules out a broken
        //     harness as the RED cause. GREEN at HEAD (the inspector paints
        //     the id-1 pane's header + empty-state hint every frame).
        assert!(
            !painter.paragraph_texts.is_empty(),
            "[P4.7 REDx] the production-mounted inspector must paint ≥1 \
             paragraph (chrome + the Signal Backtrace header/region) through \
             its App::draw walk. An empty capture means the harness/painter \
             is broken, not the id-1 pinning. Recorded: {}",
            painter.dump()
        );

        // (b) RED FACT: a painted Signal Backtrace ROW renders the ACTUAL
        //     value-before → value-after of the inspected app's real write
        //     (41→42 or 42→43) joined by the `→` separator.
        //
        //     RED at HEAD: the production mount is `SignalBacktracePane::
        //     new()` bound to DEFAULT_SIGNAL_ID=1 (window_widget.rs:159 →
        //     signal_backtrace.rs:97-99,113-115,77). The inspected signal is
        //     `sid != 1`, so `SignalBacktrace { signal_id: 1 }.entries()`
        //     returns empty and the pane paints ONLY the empty-state hint
        //     (signal_backtrace.rs:205-216) — NO painted row carries
        //     "41"/"42"/"43" or the value-before → value-after pair.
        let renders_inspected_write = painter.any_paragraph_contains_all(&["41", "42", "→"])
            || painter.any_paragraph_contains_all(&["42", "43", "→"]);
        assert!(
            renders_inspected_write,
            "[P4.7 REDx — ARCH §15.5 docs/ARCHITECTURE.md:6176] the \
             PRODUCTION-MOUNTED Signal Backtrace pane must surface the \
             INSPECTED app's recent writes so any real interaction is \
             visible — a painted ROW must render the ACTUAL value-before → \
             value-after of the inspected write (sid={sid}, values 41→42 / \
             42→43) joined by the `→` separator. \
             RED at HEAD: the runtime mounts `SignalBacktracePane::new()` \
             (window_widget.rs:159) bound to DEFAULT_SIGNAL_ID=1; the \
             inspected signal is id {sid} != 1, so the id-1 query returns \
             empty and the pane paints only \
             \"(no writes captured for signal #1; ...)\" \
             (signal_backtrace.rs:205-216) — no row carries the write's \
             values. GREEN when the production mount tracks the inspected \
             app's real writes (auto-track most-recently-written signal / \
             aggregate / Phase-5 selection affordance). \
             Painted paragraphs: {}",
            painter.dump()
        );

        // (c) Reinforcement: once the real write surfaces, the empty-state
        //     hint for the unwritten id-1 signal must be GONE. (Band-aid
        //     check: deleting the hint alone fails (a); this asserts the
        //     POSITIVE replacement, not merely the hint's absence.)
        assert!(
            !painter.any_paragraph_contains("no writes captured"),
            "[P4.7 REDx] the Signal Backtrace empty-state hint \
             \"(no writes captured for signal #...; ...)\" must be GONE once \
             the inspected app's real write surfaces in the pane. \
             RED at HEAD: the id-1-pinned pane finds no rows for the \
             non-#1 inspected signal and paints exactly this hint. \
             Painted paragraphs: {}",
            painter.dump()
        );
    });
}
