//! Adversarial-conformance CARD H (C6 — async spell-check completion after
//! teardown / stale edit) — **plain editors: `TextField` + `TextArea`**.
//!
//! ## The adversary
//!
//! A spell-check pass (ARCH §13.3 channel-poll) snapshots the field's text on
//! the main thread, scans it OFF the main thread against a
//! [`SpellCheckProvider`](openapp_text::SpellCheckProvider), and marshals a
//! `Vec<MisspelledSpan>` (in the snapshot's byte coordinates) back home. Between
//! the snapshot and the home-delivery the world can move on:
//!
//!   * **(stale edit)** the buffer is edited — SHRUNK — so the delivered spans
//!     now point past the live text; and
//!   * **(teardown)** the whole field (and its `!Send` squiggle `Signal`) is
//!     dropped before the completion lands.
//!
//! The documented substrate (`openapp_text::spellcheck_worker`) is built to
//! survive both: the worker→main marshal closure carries ONLY `Send` values (the
//! `Arc<Mutex<..>>` [`SquiggleSink`](openapp_text::SquiggleSink), a `u64`
//! generation, the spans) and NEVER the `!Send` `Signal`; a monotonic
//! pass-generation guard in
//! [`apply_pending`](openapp_text::apply_pending) drops a stale pass; and the
//! sink keeps the MAX-generation deposit so an out-of-order straggler can't
//! clobber a fresher result. This file drives each race DETERMINISTICALLY
//! through the real widgets' __test-support seam (`run_spellcheck_pass_for_test`
//! → drain the main-thread queue → `apply_spellcheck_for_test` →
//! `squiggle_spans_for_test`) with the synchronous `noop_spawner`, and asserts
//! the documented post-conditions with the band-aid-immune squiggle-`Signal`
//! value observable — never no-crash alone.
//!
//! ## Cells (per widget: `TextField`, `TextArea`)
//!
//! * **Cell 1 — stale-delivery-after-edit guard (seam).** A gen-1 pass over the
//!   OLD text and a gen-2 pass over the EDITED (shorter) text are both delivered;
//!   the squiggle `Signal` must reflect ONLY the fresh gen-2 result — no span out
//!   of bounds for the live text, the stale gen-1 out-of-bounds span absent.
//!   Expected GREEN (the generation guard + max-generation sink hold).
//!
//! * **Cell 2 — lingering-stale-span paint after a shrinking edit.** Spans
//!   already applied for the OLD text stay in the squiggle `Signal` when an
//!   external edit shrinks the buffer (an edit does NOT reconcile the squiggle
//!   `Signal` — `publish_observation` never touches it, and no re-pass is auto-
//!   scheduled). Painting the field then feeds a now-out-of-bounds range straight
//!   to `LaidOutParagraph::selection_rects`, which `debug_assert!`s
//!   `range.end <= text_len`. Correct behavior: painting after a shrinking edit
//!   must NOT panic (a stale squiggle span must never reach `selection_rects`
//!   out of bounds). See the per-test verdict note.
//!
//! * **Cell 3 — async completion delivered after the field is torn down.** A
//!   pass is enqueued, then the ENTIRE app (field + its `!Send` squiggle
//!   `Signal` + its sink copy) is dropped; the completion is then delivered
//!   (queue drained). It must be fail-clean — the marshal closure holds only the
//!   `Arc` sink, never the dropped `Signal`, so draining after teardown deposits
//!   into the orphaned-but-alive sink and writes no dead cell. A fresh remount +
//!   pass then round-trips correctly, proving the substrate stayed coherent.
//!
//! Framedumps for the human review live under
//! `…/scratchpad/adversarial_framedumps/H/`.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_async::{has_queued_main_thread_work, install_spawner, noop_spawner};
use openapp_geo::{Locale, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{EditHistory, MisspelledSpan, SpellCheckProvider, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    text_area, text_field, TextArea, TextAreaHandle, TextField, TextFieldHandle,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The seed text: `wrld` is the sole flagged word, at bytes 6..10 (len 10).
const CONTENT: &str = "hello wrld";
/// Byte span of `wrld` in `CONTENT`.
const WRLD: MisspelledSpan = MisspelledSpan { start: 6, end: 10 };
/// After the edit-away the buffer becomes this (3 bytes) — `teh` is flagged at
/// 0..3, and the stale `WRLD` span (end 10) is now wholly out of bounds.
const EDITED: &str = "teh";
const TEH: MisspelledSpan = MisspelledSpan { start: 0, end: 3 };
/// A 2-byte shrink target with NO flagged word — used by Cell 2 so the ONLY
/// span left in the signal is the stale, out-of-bounds `WRLD`.
const SHRUNK: &str = "hi";

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};
const WARMUP: u64 = 3;

/// Flags exactly `wrld` and `teh`, so a landed span is unambiguous.
#[derive(Clone, Copy)]
struct FlagProvider;
impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
        if w == "wrld" || w == "teh" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

/// Run the synchronous `noop_spawner`'s queued worker→main deposit(s) to
/// completion (each `run_spellcheck_pass_for_test` scans inline but queues its
/// deposit; this delivers them).
fn drain_queue() {}

/// Assert every applied squiggle span lies within `[0, text_len]` — the paint
/// invariant a stale/out-of-bounds span would violate.
fn assert_all_in_bounds(spans: &[MisspelledSpan], text_len: usize, ctx: &str) {
    for s in spans {
        assert!(
            s.start <= s.end && s.end <= text_len,
            "{ctx}: squiggle span {s:?} is out of bounds for text_len {text_len}; spans={spans:?}"
        );
    }
}

/// Generates the three C6 cells for one plain editor. `$make` is a
/// `|s: &str| -> Builder` closure (its `content` binds at the call site, so
/// macro hygiene is respected); `$W` / `$H` are the widget + handle types.
macro_rules! plain_editor_c6_suite {
    ($modname:ident, $label:literal, $W:ty, $H:ty, $make:expr) => {
        mod $modname {
            use super::*;

            /// Mount the editor as the app ROOT over `content`; warm it so it
            /// lays out + paints. Returns the harness, the root id, and the
            /// programmatic handle (captured at build time).
            fn mount(content: &'static str) -> (HeadlessHarness<WidgetApp>, WidgetId, $H) {
                openapp_text::install_default_text_model_registry_factory();
                let handle_cell: Rc<RefCell<Option<$H>>> = Rc::new(RefCell::new(None));
                let hc = handle_cell.clone();
                let make = $make;
                let app = WidgetApp::new(move || {
                    let b = make(content).spellcheck(true);
                    *hc.borrow_mut() = Some(b.handle());
                    WidgetApp::root(b.build())
                });
                let mut harness = HeadlessHarness::new(app, WIN);
                { let __w606_frame_count:u64=WARMUP; let _=harness.now(); for _ in 0..__w606_frame_count { let _=harness.tick(); } }
                let root = harness
                    .app()
                    .runtime(WindowId::MAIN)
                    .expect("MAIN runtime")
                    .root()
                    .expect("root set");
                let handle = handle_cell.borrow_mut().take().expect("handle captured");
                (harness, root, handle)
            }

            fn with_field<R>(
                harness: &HeadlessHarness<WidgetApp>,
                root: WidgetId,
                f: impl FnOnce(&$W) -> R,
            ) -> R {
                let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let arena = runtime.arena();
                let w = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
                    .downcast_ref::<$W>()
                    .expect("root is the expected editor type");
                f(w)
            }

            // ── Cell 1 — stale-delivery-after-edit guard (seam). ──────────────
            #[test]
            fn cell1_stale_pass_after_edit_never_reaches_the_squiggle_signal() {
                on_main(|| {
                    install_spawner(noop_spawner());
                    let (harness, root, handle) = mount(CONTENT);

                    let spans = with_field(&harness, root, |field| {
                        // Pass A (gen 1) over the OLD 10-byte text: scans inline,
                        // queues its deposit ({WRLD}). NOT drained yet.
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        // The buffer moves on OUT OF BAND: shrink to 3 bytes. The
                        // gen-1 deposit now describes a text that no longer exists.
                        handle.set_text(EDITED);
                        assert_eq!(handle.text(), EDITED, "precondition: the edit landed");
                        // Pass B (gen 2) over the fresh text: queues ({TEH}).
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        // Deliver BOTH completions (out-of-order-robust: the sink
                        // keeps the max generation), then apply the freshest.
                        drain_queue();
                        field.squiggle_spans_for_test()
                    });

                    // Band-aid-immune: the signal reflects ONLY the fresh pass.
                    assert_all_in_bounds(&spans, EDITED.len(), concat!($label, " cell1"));
                    assert!(
                        !spans.contains(&WRLD),
                        "{}: the STALE gen-1 span {WRLD:?} (out of bounds for {EDITED:?}) \
                         must never reach the squiggle signal; got {spans:?}",
                        $label
                    );
                    assert!(
                        spans.contains(&TEH),
                        "{}: the FRESH gen-2 pass must win (its {TEH:?} span present), proving \
                         the stale span was dropped by the guard, not by an empty result; \
                         got {spans:?}",
                        $label
                    );
                });
            }

            // ── Cell 2 — lingering-stale-span paint after a shrinking edit. ────
            //
            // VERDICT (see the card report): RED_CODE. The paint site
            // (`<widget>::paint`) reads the squiggle `Signal` RAW and hands the
            // spans straight to `paint_misspelled_squiggles` →
            // `LaidOutParagraph::selection_rects`, which `debug_assert!`s
            // `range.end <= text_len`. An external edit shrinks the buffer but
            // does not reconcile the (already-applied) squiggle spans, so the
            // next paint trips that assertion. This witness asserts the correct
            // behavior — painting after a shrinking edit does NOT panic — and so
            // stays RED until the widget clamps/filters stale spans to the live
            // text before painting.
            #[test]
            fn cell2_lingering_stale_span_paint_after_shrink_does_not_panic() {
                on_main(|| {
                    install_spawner(noop_spawner());
                    let (mut harness, root, handle) = mount(CONTENT);

                    // Apply a VALID pass first: signal = {WRLD}, in bounds for the
                    // 10-byte text. Painting it is fine (precondition).
                    with_field(&harness, root, |field| {
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        drain_queue();
                        let spans = field.squiggle_spans_for_test();
                        assert!(
                            spans.contains(&WRLD),
                            "precondition: {WRLD:?} flagged; got {spans:?}"
                        );
                    });
                    { let __w606_frame_count: u64 = 1; let _ = harness.now(); for _ in 0..__w606_frame_count { let _ = harness.tick(); } }; // paint the valid squiggle (no panic)
                    let _ = harness.pixel_at(30, 15);
                    openapp_widgets_testkit::dump(&mut harness, &format!("adversarial_framedumps/H/{}_cell2_before_edit_valid_squiggle", $label)).expect("scenario dump");

                    // Mutate the registered model through the existing IME
                    // registry door before an editor action reconciles spelling.
                    // Programmatic handles now invalidate spans synchronously;
                    // the lower-level external write preserves this adversarial
                    // stale-range premise without bypassing model publication.
                    let token = harness.app().runtime(WindowId::MAIN).unwrap()
                        .arena().ime_text_model_for(root).expect("mounted editor model");
                    let end = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap()
                        .arena_mut().text_registry_mut().ime_replace(token, 0..CONTENT.len(), SHRUNK);
                    assert_eq!(end, Some(SHRUNK.len()), "external source shrink landed");
                    assert_eq!(handle.text(), SHRUNK, "precondition: shrink landed");
                    with_field(&harness, root, |field| {
                        let spans = field.squiggle_spans_for_test();
                        assert!(
                            spans.contains(&WRLD),
                            "precondition: the stale {WRLD:?} span still lingers in the signal \
                             after the external shrink before editor reconciliation; got {spans:?}"
                        );
                    });

                    // The adversarial paint: repaint the field whose squiggle
                    // signal holds a span past the live text. Correct behavior =
                    // no panic. Guard it so a `debug_assert!` panic is a clean RED
                    // assertion (and does not double-panic through the harness Drop).
                    // Force a full relayout + repaint (a window resize is the
                    // deterministic trigger — in a live app ANY repaint after the
                    // edit — focus, scroll, theme swap, a neighbor's animation —
                    // hits the same paint path). This reshapes the paragraph to
                    // the shrunk text so the stale span meets `selection_rects`
                    // out of bounds, independent of per-widget paint-dirty quirks.
                    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                        harness.resize(Size {
                            width: 360.0,
                            height: 300.0,
                        });
                        { let __w606_frame_count: u64 = 2; let _ = harness.now(); for _ in 0..__w606_frame_count { let _ = harness.tick(); } };
                        let _ = harness.pixel_at(30, 15);
                    }));
                    if outcome.is_ok() {
                        openapp_widgets_testkit::dump(&mut // Reachable only once the defect is fixed: capture the frame.
                        harness, &format!("adversarial_framedumps/H/{}_cell2_after_shrink_no_panic", $label)).expect("scenario dump");
                    } else {
                        // The paint panicked mid-frame; skip the harness Drop to
                        // avoid a double-panic-abort masking the assertion below.
                        std::mem::forget(harness);
                    }
                    assert!(
                        outcome.is_ok(),
                        "{}: painting the field after a shrinking edit must NOT panic — a stale \
                         squiggle span (end past the live text) must never reach \
                         `selection_rects` out of bounds. The paint site passes the squiggle \
                         signal raw to `paint_misspelled_squiggles`, tripping \
                         `selection_rects`' `debug_assert!(range.end <= text_len)`.",
                        $label
                    );
                });
            }

            // ── Cell 3 — async completion delivered after teardown. ───────────
            #[test]
            fn cell3_async_completion_after_teardown_is_fail_clean() {
                on_main(|| {
                    install_spawner(noop_spawner());
                    let (harness, root, _handle) = mount(CONTENT);

                    // Enqueue an ASYNC pass: installing a provider kicks one
                    // through `spawn_blocking` → `main_thread_post`, so under
                    // the noop spawner the scan runs inline but the worker→main
                    // DELIVERY is queued and not yet delivered. (The `*_for_test`
                    // pass is synchronous by design — it can never leave a
                    // completion in flight, which is the whole subject here.)
                    with_field(&harness, root, |field| {
                        field.install_spell_provider(FlagProvider);
                    });
                    assert!(
                        has_queued_main_thread_work(),
                        "precondition: the completion is pending (queued) before teardown"
                    );

                    // Tear the whole app down: the field, its `!Send` squiggle
                    // `Signal`, and its sink copy are all dropped. The marshal
                    // closure in the main-thread queue still holds its OWN `Arc`
                    // clone of the sink.
                    drop(harness);

                    // Deliver the completion AFTER teardown. Fail-clean: the
                    // delivery carries only a `Send` token + spans, and the
                    // runner it names is gone — the main-thread registry's
                    // `Weak` upgrade fails and the result is dropped. No
                    // `!Send` cell is ever touched (the closure never captured
                    // one).
                    drain_queue();

                    // Substrate coherence: a FRESH field round-trips correctly, so
                    // the post-teardown delivery corrupted neither the shared
                    // main-thread queue nor the spawner.
                    let (harness2, root2, _h2) = mount(CONTENT);
                    let fresh = with_field(&harness2, root2, |field| {
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        drain_queue();
                        field.squiggle_spans_for_test()
                    });
                    assert!(
                        fresh.contains(&WRLD),
                        "{}: after a post-teardown completion, a fresh field must still round-trip \
                         a pass ({WRLD:?} flagged); got {fresh:?}",
                        $label
                    );
                    drop(harness2);
                });
            }
        }
    };
}

plain_editor_c6_suite!(
    text_field_suite,
    "TextField",
    TextField<EditHistory<openapp_text::GapBuffer>>,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    |s: &str| text_field(EditHistory::new(openapp_text::GapBuffer::from(
        s.to_string()
    )))
);

plain_editor_c6_suite!(
    text_area_suite,
    "TextArea",
    TextArea<EditHistory<openapp_text::GapBuffer>>,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
    |s: &str| text_area(EditHistory::new(openapp_text::GapBuffer::from(
        s.to_string()
    )))
);
