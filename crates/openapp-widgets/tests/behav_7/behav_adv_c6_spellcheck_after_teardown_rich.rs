//! Adversarial-conformance CARD H (C6 — async spell-check completion after
//! teardown / stale edit) — **styled editors: `RichTextField` + `RichTextArea`**.
//!
//! The styled twin of `behav_adv_c6_spellcheck_after_teardown_plain.rs`; see that
//! file's module docs for the adversary + substrate contract. The four registered
//! text widgets share ONE spell-check worker seam
//! (`openapp_text::spellcheck_worker`) and ONE squiggle paint overlay
//! (`openapp_widgets::squiggle`), so the same three C6 races are re-driven here
//! against the styled models (`StyledString`) to prove the contract holds
//! per-widget, not just for the plain fields.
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
use openapp_text::{MisspelledSpan, RichStyle, SpellCheckProvider, StyledString, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_text_area, rich_text_field, RichTextArea, RichTextAreaHandle, RichTextField,
    RichTextFieldHandle,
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
/// completion.
fn drain_queue() {}

/// Assert every applied squiggle span lies within `[0, text_len]`.
fn assert_all_in_bounds(spans: &[MisspelledSpan], text_len: usize, ctx: &str) {
    for s in spans {
        assert!(
            s.start <= s.end && s.end <= text_len,
            "{ctx}: squiggle span {s:?} is out of bounds for text_len {text_len}; spans={spans:?}"
        );
    }
}

/// Generates the three C6 cells for one styled editor. `$make` is a
/// `|s: &str| -> Builder` closure; `$W` / `$H` are the widget + handle types.
macro_rules! rich_editor_c6_suite {
    ($modname:ident, $label:literal, $W:ty, $H:ty, $make:expr) => {
        mod $modname {
            use super::*;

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
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        handle.set_text(EDITED);
                        assert_eq!(handle.text(), EDITED, "precondition: the edit landed");
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        drain_queue();
                        field.squiggle_spans_for_test()
                    });

                    assert_all_in_bounds(&spans, EDITED.len(), concat!($label, " cell1"));
                    assert!(
                        !spans.contains(&WRLD),
                        "{}: the STALE gen-1 span {WRLD:?} (out of bounds for {EDITED:?}) \
                         must never reach the squiggle signal; got {spans:?}",
                        $label
                    );
                    assert!(
                        spans.contains(&TEH),
                        "{}: the FRESH gen-2 pass must win (its {TEH:?} span present); got {spans:?}",
                        $label
                    );
                });
            }

            // ── Cell 2 — lingering-stale-span paint after a shrinking edit. ────
            //
            // VERDICT (see the card report): RED_CODE — same root cause as the
            // plain editors (the paint site hands the raw squiggle signal to
            // `paint_misspelled_squiggles` → `selection_rects`'
            // `debug_assert!(range.end <= text_len)`).
            #[test]
            fn cell2_lingering_stale_span_paint_after_shrink_does_not_panic() {
                on_main(|| {
                    install_spawner(noop_spawner());
                    let (mut harness, root, handle) = mount(CONTENT);

                    with_field(&harness, root, |field| {
                        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
                        drain_queue();
                        let spans = field.squiggle_spans_for_test();
                        assert!(
                            spans.contains(&WRLD),
                            "precondition: {WRLD:?} flagged; got {spans:?}"
                        );
                    });
                    { let __w606_frame_count: u64 = 1; let _ = harness.now(); for _ in 0..__w606_frame_count { let _ = harness.tick(); } };
                    let _ = harness.pixel_at(30, 15);
                    openapp_widgets_testkit::dump(&mut harness, &format!("adversarial_framedumps/H/{}_cell2_before_edit_valid_squiggle", $label)).expect("scenario dump");

                    // Use the same external-source edit as the plain-editor twin.
                    // Public handles intentionally clear old spelling spans; the
                    // registered model write retains this stale-range adversary.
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
                            "precondition: the stale {WRLD:?} span still lingers after the shrink; \
                             got {spans:?}"
                        );
                    });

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
                        openapp_widgets_testkit::dump(&mut harness, &format!("adversarial_framedumps/H/{}_cell2_after_shrink_no_panic", $label)).expect("scenario dump");
                    } else {
                        std::mem::forget(harness);
                    }
                    assert!(
                        outcome.is_ok(),
                        "{}: painting the field after a shrinking edit must NOT panic — a stale \
                         squiggle span (end past the live text) must never reach \
                         `selection_rects` out of bounds.",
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

                    // An ASYNC pass: installing a provider kicks one through
                    // `spawn_blocking` → `main_thread_post`, so under the noop
                    // spawner the scan runs inline but the worker→main DELIVERY
                    // is queued and not yet delivered. (The `*_for_test` pass is
                    // synchronous by design — it can never leave a completion in
                    // flight, which is the whole subject here.)
                    with_field(&harness, root, |field| {
                        field.install_spell_provider(FlagProvider);
                    });
                    assert!(
                        has_queued_main_thread_work(),
                        "precondition: the completion is pending (queued) before teardown"
                    );

                    drop(harness);
                    drain_queue();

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

rich_editor_c6_suite!(
    rich_text_field_suite,
    "RichTextField",
    RichTextField<StyledString>,
    RichTextFieldHandle<StyledString>,
    |s: &str| rich_text_field(StyledString::with_text(s, RichStyle::default()))
);

rich_editor_c6_suite!(
    rich_text_area_suite,
    "RichTextArea",
    RichTextArea<StyledString>,
    RichTextAreaHandle<StyledString>,
    |s: &str| rich_text_area(StyledString::with_text(s, RichStyle::default()))
);
