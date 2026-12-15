//! ===========================================================================
//! **Card Y5 / A4-22** — RichTextField is a first-class `Findable`.
//! ===========================================================================
//!
//! ARCH §9.9 promised `TextField`, `TextArea`, `RichTextArea`, `Text` (and, in
//! v0.2, `RichTextField`) a `Findable` impl so ⌘F reaches their content. Before
//! Y5 `RichTextField` had NO `Findable` impl and NO `as_findable` override, so
//! the find bar could only reach its text through the accessible-text FALLBACK
//! path — which COUNTS occurrences but has no `&dyn Findable` to resolve, so
//! `highlight_match` / `scroll_to` / `replace` are all silent no-ops on it
//! (`FindBar::with_findable_for` returns `false` for a `Fallback` owner). A
//! ⌘F Replace over a RichTextField therefore changed NOTHING.
//!
//! Y5 gives RichTextField the same first-class `Findable` impl `TextField` has
//! (single-line: `scroll_to` is a no-op), so it is enumerated as a PRECISE find
//! participant and Replace rewrites its live model.
//!
//! ## Band-aid-immune observables (AP#15)
//!
//! Both assertions read a REAL observable through the production ⌘F path:
//!
//!   * `arena.get(id).as_findable().is_some()` — the Widget-trait resolution
//!     reach the FindBar's page walk uses to tag a widget PRECISE;
//!   * the RichTextField's live model plaintext (via a shared
//!     [`RichTextFieldHandle`]) AFTER driving `FindBarView::replace_all` through
//!     `Runtime::dispatch_event(Cmd+F)` — the same model the user's field shows.
//!
//! A band-aid that only makes the fallback count non-zero cannot satisfy either
//! arm: the fallback owner has no `Findable` (so `as_findable` stays `None`) and
//! its replace is a hard no-op (so the model text never changes).
//!
//! ## Why RED before Y5
//!
//!   * `as_findable()` returns `None` (RichTextField has no override / impl);
//!   * `replace_all` resolves the RichTextField's match owner to a `Fallback`,
//!     whose replace is skipped — the model keeps its original text and the
//!     replace count is 0.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `Findable for RichTextField` impl + the `as_findable` /
//! `register_findable` overrides re-REDs both arms: `as_findable` is `None`
//! again and the ⌘F Replace no-ops over the fallback owner.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::{RichStyle, StyledString};
use openapp_widget::{FindParticipation, Runtime};
use openapp_widgets::{column, rich_text_field, RichTextFieldHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// `behav_c3_page_scope_cross_widget_find` harness).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Build a `Runtime` whose root `Column` holds a single default (Findable)
/// `RichTextField` seeded with `content`. Returns `(runtime, rtf_id, handle)` —
/// the handle shares the field's bound model, so it reflects ⌘F Replace edits.
fn make_rich_text_field_page(
    window_id: WindowId,
    content: &str,
) -> (Runtime, WidgetId, RichTextFieldHandle<StyledString>) {
    install_defaults();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let builder = rich_text_field(StyledString::with_text(content, RichStyle::plain()));
    let handle = builder.handle();
    let root = runtime.scope_run(|| column().child(builder.build()));
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });

    let mut child_ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root Column present in arena")
        .children(&mut child_ids);
    assert_eq!(
        child_ids.len(),
        1,
        "the root Column must have mounted exactly one RichTextField child"
    );
    (runtime, child_ids[0], handle)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// `arena.get(id).as_findable()` — the precise-participant resolution reach.
fn is_first_class_findable(runtime: &Runtime, id: WidgetId) -> bool {
    runtime
        .arena()
        .get(id)
        .and_then(|w| w.as_findable())
        .is_some()
}

/// A mounted, default `RichTextField` resolves a live `&dyn Findable` off the
/// arena — the first-class reach the FindBar's Page walk tags PRECISE (A4-22).
#[test]
fn rich_text_field_resolves_a_first_class_findable() {
    on_main(|| {
        let (runtime, rtf_id, _handle) = make_rich_text_field_page(wid(9401), "hello");
        assert!(
            is_first_class_findable(&runtime, rtf_id),
            "a mounted RichTextField must return Some(&dyn Findable) from \
             Widget::as_findable — ARCH §9.9's first-class find reach (A4-22)"
        );
    });
}

/// Driving ⌘F Replace All over a page whose only field is a RichTextField
/// REWRITES the field's live model — the precise-path replace, not the silent
/// fallback no-op (A4-22).
#[test]
fn cmd_f_replace_all_rewrites_rich_text_field_content() {
    on_main(|| {
        let (mut runtime, _rtf_id, handle) = make_rich_text_field_page(wid(9402), "banana banana");
        assert_eq!(
            handle.text(),
            "banana banana",
            "precondition: seeded content"
        );

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            // Populate the match list + current index so Replace All has a
            // resolved owner (the RichTextField).
            view.set_search_query("banana");
        }
        let replaced = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .replace_all("banana", "cherry");

        assert_eq!(
            replaced, 2,
            "⌘F Replace All must rewrite BOTH 'banana' occurrences in the \
             RichTextField (precise replace) — a fallback owner would replace 0"
        );
        assert_eq!(
            handle.text(),
            "cherry cherry",
            "the RichTextField's live model must reflect the ⌘F Replace All — \
             before A4-22 the field's content was silently skipped"
        );
    });
}

/// **A4-21 opt-out (edge arm).** A RichTextField built with
/// `.exclude_from_find()` resolves NO `Findable`, reports `Excluded`
/// participation, and a ⌘F Replace All over it is a no-op — parity with the
/// `TextField` / `RichTextArea` opt-out.
#[test]
fn exclude_from_find_makes_rich_text_field_unreachable_by_cmd_f() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9403));
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let builder = rich_text_field(StyledString::with_text("banana banana", RichStyle::plain()))
            .exclude_from_find();
        let handle = builder.handle();
        let root = runtime.scope_run(|| column().child(builder.build()));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 400.0,
            height: 200.0,
        });
        let mut child_ids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root Column present")
            .children(&mut child_ids);
        let rtf_id = child_ids[0];

        // No first-class Findable, and Excluded from the page walk entirely.
        assert!(
            !is_first_class_findable(&runtime, rtf_id),
            "an exclude_from_find() RichTextField must return None from as_findable"
        );
        assert_eq!(
            runtime
                .arena()
                .get(rtf_id)
                .expect("field present")
                .find_participation(),
            FindParticipation::Excluded,
            "an exclude_from_find() RichTextField must report Excluded participation"
        );

        // ⌘F Replace All cannot touch it.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("banana");
        }
        let replaced = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .replace_all("banana", "cherry");
        assert_eq!(replaced, 0, "an excluded field must not be replaced");
        assert_eq!(
            handle.text(),
            "banana banana",
            "an exclude_from_find() field's content must be untouched by ⌘F"
        );
    });
}
