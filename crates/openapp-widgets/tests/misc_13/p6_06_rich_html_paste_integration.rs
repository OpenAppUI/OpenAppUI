//! INTENTIONAL RED — p6-06 paste-integration arm: the rich-text widget paste
//! branch drives `Clipboard::get_html` → `openapp_text::normalize_html` → the
//! model's styled runs.
//!
//! Authored AT EXECUTION (the rich-HTML paste branch + `normalize_html` did not
//! exist before p6-06), so it lands GREEN on the same commit as the production
//! wiring. The pure-normalizer corpus lives in
//! `openapp-text/tests/behavioral_p6_html_normalizer_corpus.rs`; THIS file is
//! the END-TO-END arm the card OWNS — it exercises the production `do_paste`
//! over a `MockClipboardBackend` HTML slot and asserts the WIDGET MODEL's run
//! list (`runs_snapshot_for_test`), not a return value.
//!
//! ## Band-aid immunity (AP#15)
//!
//! The observable is the live widget model's REAL run list after a production
//! `UiEvent::KeyDown { Cmd+V }` dispatch — surfaced through the handle that
//! shares the widget's `Rc<RefCell<StyledString>>`. A paste returns
//! `EventResult::Handled` regardless, so a return-value green is impossible.
//!
//! ## AP#18 revert-replay
//!
//! Revert the rich-HTML branch in `do_paste` (so it falls straight through to
//! the plain `get_text` path, ignoring the HTML slot) → the model carries no
//! recovered styled runs (the HTML payload is dropped) → these tests re-RED.
//! Revert `normalize_html` to a passthrough → the bold run loses its attr →
//! re-RED.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

use openapp_geo::Size;
use openapp_platform::{clipboard::with_mock_backend, Clipboard, Key, Modifiers, WindowId};
use openapp_text::{RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{rich_text_area, rich_text_field, RichTextAreaHandle, RichTextFieldHandle};

mod p6_06_common {

    /// Route `f` onto the singleton worker thread (single-thread-affine signal
    /// runtime — ARCH §4.3). Mirrors the p6-05a witness template. The mock
    /// clipboard backend is thread-local, so installing it INSIDE `f` keeps it
    /// on the same worker thread the widget dispatch runs on.
    pub use openapp_widgets_testkit::on_main;
}

use p6_06_common::on_main;

/// A real Word-shape HTML fragment: Office cruft + a `<b>` bold run + an
/// `<i>` italic run. Pasting this must yield a styled model, not plain text.
const WORD_HTML: &str = "<!--StartFragment--><o:p></o:p>\
<b>Bold</b> mid <i>Ital</i><!--EndFragment-->";

fn mount_field(model: StyledString) -> (Runtime, RichTextFieldHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_field(model);
    let handle = builder.handle();
    let widget_box: Box<dyn Widget> = Box::new(builder.build());
    let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
    runtime.layout(Size {
        width: 600.0,
        height: 40.0,
    });
    (runtime, handle)
}

fn mount_area(model: StyledString) -> (Runtime, RichTextAreaHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_area(model);
    let handle = builder.handle();
    let widget_box: Box<dyn Widget> = Box::new(builder.build());
    let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
    runtime.layout(Size {
        width: 600.0,
        height: 200.0,
    });
    (runtime, handle)
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextField: Cmd+V over an HTML clipboard payload yields STYLED runs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_field_html_paste_recovers_styled_runs() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());

            // The clipboard holds an HTML payload (Word-shape cruft + styling).
            Clipboard::set_html(WORD_HTML).expect("seed clipboard HTML");

            // PRODUCTION Cmd+V → do_paste → get_html → normalize_html → splice.
            let _ = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("v".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });

            // The model text is the cruft-stripped projection.
            let t = handle.text().with(str::to_owned);
            assert!(t.contains("Bold"), "Bold text pasted: {t:?}");
            assert!(t.contains("Ital"), "Italic text pasted: {t:?}");
            assert!(
                !t.contains("o:p"),
                "Office cruft stripped from model: {t:?}"
            );
            assert!(
                !t.contains("StartFragment"),
                "envelope markers stripped from model: {t:?}"
            );

            // The model's REAL run list carries a bold run AND an italic run —
            // the styling SURVIVED the clipboard → normalizer → model path.
            let runs = handle.runs_snapshot_for_test();
            assert!(
                runs.iter().any(|(_, s)| s.bold),
                "the pasted model must carry a BOLD run (from <b>Bold</b>): {runs:?}"
            );
            assert!(
                runs.iter().any(|(_, s)| s.italic),
                "the pasted model must carry an ITALIC run (from <i>Ital</i>): {runs:?}"
            );
            // The bold run covers exactly "Bold".
            let bold_start = t.find("Bold").expect("Bold present");
            assert!(
                runs.iter().any(|(r, s)| s.bold
                    && r.start <= bold_start
                    && r.end >= bold_start + "Bold".len()),
                "the bold run must cover `Bold`: {runs:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// RichTextArea: same end-to-end arm over the multi-line widget.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_area_html_paste_recovers_styled_runs() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            Clipboard::set_html(WORD_HTML).expect("seed clipboard HTML");
            let _ = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("v".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });

            let t = handle.text().with(str::to_owned);
            assert!(
                t.contains("Bold") && t.contains("Ital"),
                "text pasted: {t:?}"
            );
            assert!(!t.contains("o:p"), "cruft stripped: {t:?}");

            let runs = handle.runs_snapshot_for_test();
            assert!(
                runs.iter().any(|(_, s)| s.bold) && runs.iter().any(|(_, s)| s.italic),
                "the pasted model must carry both a bold and an italic run: {runs:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// The PLAIN fallback is preserved: with NO HTML payload (only plain text), the
// paste still works through the unchanged get_text path (no regression).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn plain_text_paste_unaffected_when_no_html_present() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            // Only a plain-text payload is on the clipboard (set_text wipes
            // any HTML slot, mirroring NSPasteboard clearContents).
            Clipboard::set_text("just plain").expect("seed clipboard text");
            let _ = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("v".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });

            assert_eq!(
                handle.text().with(str::to_owned),
                "just plain",
                "the plain-text fallback path still pastes the text verbatim"
            );
            let runs = handle.runs_snapshot_for_test();
            // No HTML → no recovered styling → a single plain run.
            assert!(
                runs.iter().all(|(_, s)| *s == RichStyle::plain()),
                "plain paste yields plain-styled runs only: {runs:?}"
            );
        });
    });
}
