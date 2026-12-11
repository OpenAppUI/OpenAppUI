//! P4.13 coverage probe — REACTIVE `Signal<String>` content drives a
//! re-layout AND a re-paint whose RENDERED GLYPH INK-MASS tracks the
//! string's length, end-to-end through the production `Runtime`.
//!
//! # Seam
//!
//! `Text::paint` reads `self.content.get()` (`crates/openapp-widgets/
//! src/text.rs:562`); for the `MaybeSignal::signal(s)` variant this
//! subscribes the active paint scope to `s`. A subsequent
//! `Signal::set(new)` write therefore dirties the paint scope →
//! `Runtime` schedules a repaint → `Runtime::layout` (the Text
//! `MeasureFunc` re-shapes the new content at the constrained width) →
//! `Runtime::paint` → `Text::paint` → `SkiaPainter::draw_paragraph_cached`
//! → glyph pixels on the harness's owned `skia_safe::Surface`.
//!
//! The full chain, unit → pixel:
//!
//!   `Signal::new("short")`
//!     → `WidgetApp::new_once(Box::new(column().child(text(signal))))`
//!       → `HeadlessHarness::tick()` (App::draw → Runtime::layout + paint)
//!         → record non-background pixel count in the text band
//!     → `signal.set("…much longer…")`
//!       → `HeadlessHarness::tick()` (re-layout + re-paint)
//!         → record non-background pixel count again
//!     → `signal.set("")`
//!       → `HeadlessHarness::tick()`
//!         → record non-background pixel count again
//!
//! # What it pins (the TRUE observable; band-aid-immune)
//!
//! POSITIVE-PATH correctness: a reactive `Signal<String>` write of a
//! DIFFERENT-length string must change the painted glyph mass.
//! Specifically, three distinct contents at the SAME font_size:
//!
//!   1. **Longer ⇒ more ink.** After `set()` to a string with ~6×
//!      more glyphs, the non-background (glyph) pixel count in the text
//!      band must INCREASE materially over the short baseline (more
//!      glyphs paint more ink) — and the right-edge ink extent must
//!      move right (the wider string occupies more horizontal span).
//!   2. **Empty ⇒ ~no ink.** After `set("")`, the text band must
//!      collapse toward background (an empty string paints essentially
//!      no glyphs) — strictly below the short baseline.
//!
//! This is NOT a vacuous assertion: it would FAIL if the reactive
//! content path were severed at any link — if `Text::paint` cached the
//! first content and never re-read the signal, if the paint scope did
//! not subscribe, if the runtime did not schedule a repaint on the
//! write, or if the surface were not re-cleared+re-painted. Each of the
//! three counts is a measured pixel observable on the real framebuffer.
//!
//! # Intended status: GREEN (positive-path — the feature works)
//!
//! The reactive Text path is the framework's headline feature (the
//! counter app). If the pipeline works, longer text paints more ink and
//! empty text paints ~none. If ANY assertion FAILS it has surfaced a NEW
//! reactive-content-repaint defect beyond the known P4.13 set — a valid
//! RED witness to keep honest (do NOT fix, do NOT weaken).
//!
//! # Why this is NOT a duplicate
//!
//! - `crates/openapp-widgets/tests/misc_21/text_reactive.rs` writes a derived
//!   100 times and byte-matches a GOLDEN of the FINAL frame ONLY
//!   (count == 100). It never asserts the ink CHANGES across
//!   distinct-LENGTH `set()`s, and never compares ink mass between
//!   frames.
//! - `tests/sa39_click_updates_displayed_text.rs` asserts a SCHEDULING
//!   contract (`about_to_wait → NextWake::Soon`) + `derived.get() ==
//!   "Count: 1"` against a NO-OP painter — zero pixels.
//! - `tests/v23_p4_13_fix3_*` covers BADGE re-render on signal change,
//!   not `Text` CONTENT length → ink mass.
//!
//! No existing test asserts that `Text` PIXEL mass changes on a
//! content-length-changing `Signal::set()`.
//!
//! # Anchors (re-derived on phase4.13-tests worktree)
//!
//! - `Text::paint` content subscription: `crates/openapp-widgets/
//!   src/text.rs:562` (`let content = self.content.get();`).
//! - `Signal<String>` → `MaybeSignal<String>`: `From<Signal<T>>` at
//!   `crates/openapp-widget/src/maybe_signal.rs:66`.
//! - `text(impl Into<MaybeSignal<String>>)`: `crates/openapp-widgets/
//!   src/text.rs:520`.
//! - HeadlessHarness drive + pixel readback: `crates/openapp-platform/
//!   src/headless.rs` (`new`:259, `tick`:486, `count_non_background_pixels`
//!   :715, `app`:300, clear via `App::clear_color`).
//! - Singleton-worker on_main + SA88 signal-affinity: `tests/common/
//!   on_main.rs`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp::Signal;
use openapp_platform::headless::HeadlessHarness;

/// Window viewport (logical px). Wide enough that the LONG string lays
/// out on one line and its right-edge ink extent clearly exceeds the
/// short string's; tall enough that one row is never crushed.
const WIN_W: f32 = 640.0;
const WIN_H: f32 = 120.0;

/// Body font size. Large enough that each glyph paints a fat, easily
/// counted dark mass.
const FONT_SIZE: f32 = 28.0;

/// The short baseline content (few glyphs).
const SHORT: &str = "Hi";

/// The long content (~6× the glyph count of SHORT, same font_size).
/// Single line at this width.
const LONG: &str = "Hello there, this is a much longer reactive string";

/// "is this pixel the (theme) background?" tolerance — small: the
/// window-clear is a solid fill, text glyphs are a high-contrast color.
const BG_TOLERANCE: u8 = 8;

/// Warmup ticks: the first tick carries registration-time side effects;
/// the second is the steady-state paint.
const SETTLE_TICKS: u64 = 2;

#[test]
fn text_reactive_content_length_changes_painted_ink_mass() {
    on_main(|| {
        // ── Reactive content. Auto-scope absorbs the signal per
        //    P1.5.3 (mirrors the production counter body). SA88: the
        //    signal is constructed on this on_main worker thread, so the
        //    SignalRuntime thread-affinity assert holds for the write
        //    side too.
        let content: Signal<String> = Signal::new(SHORT.to_string());

        // ── Production-shape body: a Column with a single reactive
        //    Text. `Signal<String>` → `MaybeSignal<String>` via
        //    `From<Signal<T>>`.
        let body = || WidgetApp::root(column().child(text(content.clone()).font_size(FONT_SIZE)));
        let app = WidgetApp::new_once(body);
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

        // ── Frame 1: paint the SHORT baseline.
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size(); // scale_factor 1.0 → logical == physical

        // Theme background, sampled from the App's window-clear color
        // (NOT a corner pixel — robust even if text reached a corner).
        let bg = harness.app().clear_color(openapp_platform::WindowId::MAIN);
        let background = [bg.r(), bg.g(), bg.b(), bg.a()];

        // Text band: the full surface (the single Text row lives within
        // it; the rest is background and contributes 0 to the count).
        let count_ink = |h: &mut HeadlessHarness<_>| {
            h.count_non_background_pixels(0, 0, pw, ph, background, BG_TOLERANCE)
        };

        // Right-edge ink extent: the largest x (physical) that carries a
        // glyph pixel anywhere in its column. Wider strings push this
        // right.
        let right_ink_extent = |h: &mut HeadlessHarness<_>| -> u32 {
            let mut max_x = 0u32;
            for x in (0..pw).rev() {
                if h.region_has_non_background_pixel(x, 0, x + 1, ph, background, BG_TOLERANCE) {
                    max_x = x;
                    break;
                }
            }
            max_x
        };

        let short_ink = count_ink(&mut harness);
        let short_right = right_ink_extent(&mut harness);

        // PRECONDITION (setup invariant, not the witnessed observable):
        // the SHORT baseline must paint SOME glyph ink, else the band /
        // background sampling is wrong and the deltas below are
        // meaningless.
        assert!(
            short_ink > 50,
            "[probe cov reactive-text PRECONDITION] the SHORT baseline content {SHORT:?} \
             must paint a measurable glyph mass (got {short_ink} non-background pixels at \
             font_size {FONT_SIZE} in a {pw}x{ph} surface). If this is ~0 the band/background \
             sampling is mis-set — this is a setup invariant, not the reactive observable."
        );

        // ── Frame 2: reactive write to the LONGER content.
        content.set(LONG.to_string());
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let long_ink = count_ink(&mut harness);
        let long_right = right_ink_extent(&mut harness);

        // CORE ASSERTION 1 — longer content paints MATERIALLY more ink.
        // LONG has ~6× the glyphs of SHORT; the painted dark-pixel mass
        // must grow well beyond AA noise. We require at least a doubling
        // (a conservative, band-aid-immune margin: a severed reactive
        // path would leave the count UNCHANGED at ~short_ink).
        assert!(
            long_ink > short_ink * 2,
            "[probe cov reactive-text] after Signal::set() to the longer content {LONG:?}, \
             the painted glyph ink-mass must INCREASE materially (more glyphs ⇒ more ink). \
             Expected long_ink > 2 × short_ink; got short_ink={short_ink}, long_ink={long_ink}. \
             If long_ink ≈ short_ink the reactive content path is SEVERED — Text::paint did \
             not re-read the signal, OR the paint scope didn't subscribe, OR the runtime \
             didn't schedule a repaint on the write (text.rs:562 content.get() → repaint → \
             Runtime::layout/paint chain broken). NEW reactive-repaint defect → keep RED honest."
        );

        // CORE ASSERTION 2 — the wider string pushes the right-edge ink
        // extent RIGHT. (Independent observable: ink could in principle
        // grow vertically; this pins the HORIZONTAL re-layout too —
        // proving the new content re-FLOWED to a wider box, not just
        // re-painted in place.)
        assert!(
            long_right > short_right,
            "[probe cov reactive-text] after Signal::set() to {LONG:?}, the right-edge ink \
             extent must move RIGHT (the longer string occupies more horizontal span — proving \
             re-LAYOUT, not just re-paint). Got short_right={short_right}px, \
             long_right={long_right}px. Equal/lesser ⇒ the new content did not re-flow to its \
             wider box. NEW defect → keep RED honest."
        );

        // ── Frame 3: reactive write to EMPTY content.
        content.set(String::new());
        {
            let __w606_frame_count: u64 = SETTLE_TICKS;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let empty_ink = count_ink(&mut harness);

        // CORE ASSERTION 3 — empty content collapses ink toward
        // background. An empty string paints essentially no glyphs, so
        // the band must fall STRICTLY below the SHORT baseline (and far
        // below the LONG mass). This proves the surface is re-cleared
        // and re-painted from the new (empty) content each frame — a
        // stale-cached paragraph would keep the LONG ink on screen.
        assert!(
            empty_ink < short_ink,
            "[probe cov reactive-text] after Signal::set(\"\"), the painted glyph ink-mass \
             must collapse toward background (an empty string paints ~no glyphs) — strictly \
             below the SHORT baseline. Got empty_ink={empty_ink}, short_ink={short_ink}, \
             long_ink={long_ink}. If empty_ink ≈ long_ink the surface kept a STALE paragraph \
             (no re-clear / no re-read of the now-empty signal). NEW defect → keep RED honest."
        );
    });
}
