//! ===========================================================================
//! Adversarial-conformance **Card S — Cell 3/3**: FindBar / Findable × C2 + C3
//! (live target text mutated while matches are enumerated; Findable target
//! unmounted mid-search).
//! ===========================================================================
//!
//! # The adversarial conditions
//!
//!   > *FindBar / Findable impls × C2 + C3 — live target text mutated while
//!   > matches are enumerated; Findable target unmounted mid-search.*
//!
//! card witness idiom:
//!
//!   > *FindBar/Findable: mutate the live target text while matches are
//!   > enumerated, and unmount the Findable target mid-search (C3).*
//!
//! # Documented oracles
//!
//! - **C2 — stale byte anchor (Findable seam).** A `FindMatch` is a byte-range
//!   anchor a widget's `find()` mints against its CURRENT content; the engine
//!   threads it back verbatim. If the content is mutated after enumeration, the
//!   anchor is stale. `Findable::replace`'s contract (findable.rs +
//!   `findable_impls::text_field_findable_replace_propagates_text_error_as_false`)
//!   is: an out-of-range replace returns **`false`** (`TextModel::replace` →
//!   `InvalidByteRange` → `is_ok()` == false) and leaves the model UNCHANGED.
//!   No panic, no corruption.
//!
//! - **C2 — engine re-enumeration.** The FindBar resolves its target and
//!   re-runs `find()` against the LIVE content on every recompute (Design A
//!   per-call resolution, `recompute_matches`) and on every `replace_all`
//!   (which re-`find`s live, `find_bar.rs`). So after the target text mutates,
//!   the next search / replace reflects the LIVE content — the stale cache is
//!   never used to over-count or to corrupt.
//!
//! - **C3 — target unmounted mid-search.** The `FindScope::Page` walk resolves
//!   findable widgets LIVE from the arena; once the target is removed, the walk
//!   no longer includes it and the bound-target fallback resolves `None` — so a
//!   recompute yields ZERO matches with no panic (zombie-tolerant, mirroring the
//!   registry `surface_find_bar` "removed from the arena ⇒ no-target" contract).
//!
//! # Band-aid-immune observables
//!
//! The real `Findable::{find,replace}` round-trip on a live `TextField`, and the
//! production `Runtime::find_bar_view()` engine's `match_count_for_test()` /
//! `replace_all()` / `match_counter_label()` — plus the concrete model text read
//! back through the widget handle (no internal-field proxy).
//!
//! Verdict: **GREEN** across C2 (seam + engine) and C3 — the documented
//! staleness/unmount safety holds.
//!
//! DO NOT delete / `#[ignore]` / weaken this witness.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::{EditHistory, FindMatch, FindOptions, Findable};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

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

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

// ─────────────────────────────────────────────────────────────────────────
// C2 — stale byte anchor at the Findable seam (real TextField).
// ─────────────────────────────────────────────────────────────────────────

/// A `FindMatch` minted over the ORIGINAL content, then applied after the
/// target text is mutated to a SHORTER string, must fail cleanly (`replace`
/// returns `false`) and MUST NOT corrupt the model.
#[test]
fn stale_byte_anchor_replace_returns_false_and_does_not_corrupt_the_model() {
    on_main(|| {
        install_defaults();
        // Build the widget + a handle that SHARES the same model (out-of-band
        // mutation channel — the adversary editing the document under find).
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "foo foo foo".to_string(),
        )));
        let handle = builder.handle();
        let widget: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        // Enumerate matches over the ORIGINAL content: 3 × "foo".
        let matches = widget.find("foo", FindOptions::default());
        assert_eq!(matches.len(), 3, "three 'foo' occurrences enumerated");
        assert_eq!(matches[2], FindMatch::bytes(8..11));
        let stale = matches[2].clone(); // anchors bytes 8..11

        // ── ADVERSITY: the live target text shrinks to a single byte while the
        // anchor (8..11) is held. ──────────────────────────────────────────────
        handle.set_text("x");
        assert_eq!(handle.text(), "x", "target text mutated out of band");

        // Apply the STALE anchor: documented → false, model untouched.
        let ok = widget.replace(stale, "REPLACED");
        assert!(
            !ok,
            "a stale FindMatch anchor (8..11) applied after the content shrank \
             to 1 byte must make Findable::replace return false \
             (TextModel::replace → InvalidByteRange), not corrupt or panic"
        );
        assert_eq!(
            handle.text(),
            "x",
            "the model must be byte-for-byte unchanged after a rejected stale \
             replace — no partial/corrupting write"
        );

        // A FRESH find over the live content reflects it (no stale results).
        let fresh = widget.find("foo", FindOptions::default());
        assert!(
            fresh.is_empty(),
            "a fresh find over the mutated content 'x' yields no 'foo' matches"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Mount helper for the engine (Runtime) legs.
// ─────────────────────────────────────────────────────────────────────────

/// Mount `build`'s widget as the window root; return `(runtime, root_id, kids)`.
fn mount<W: Widget + 'static>(
    window: WindowId,
    build: impl FnOnce() -> W,
) -> (Runtime, WidgetId, Vec<WidgetId>) {
    install_defaults();
    let mut runtime = Runtime::new(window);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let root = runtime.scope_run(build);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 400.0,
    });
    let mut kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present")
        .children(&mut kids);
    (runtime, root_id, kids)
}

// ─────────────────────────────────────────────────────────────────────────
// C2 — engine re-enumerates against the LIVE content after a mutation.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn findbar_re_enumerates_live_after_target_content_mutation() {
    on_main(|| {
        // Root TextField whose model we can mutate out of band via a handle.
        install_defaults();
        let mut runtime = Runtime::new(wid(7201));
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let handle_cell: std::cell::RefCell<Option<_>> = std::cell::RefCell::new(None);
        let field = runtime.scope_run(|| {
            let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "foo foo foo".to_string(),
            )));
            *handle_cell.borrow_mut() = Some(b.handle());
            b.build()
        });
        let handle = handle_cell.into_inner().expect("handle captured");
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 400.0,
            height: 400.0,
        });

        // Surface the bar + search: 3 live matches over "foo foo foo".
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
            view.set_search_query("foo");
            assert_eq!(
                view.match_count_for_test(),
                3,
                "three live 'foo' matches before the content mutation"
            );
        }

        // ── ADVERSITY: shrink the document to ONE 'foo' while the bar holds the
        // 3-match cache. ──────────────────────────────────────────────────────
        handle.set_text("foo");

        // Re-run the same query: the engine re-enumerates against the LIVE
        // content (Design A per-call resolution) → exactly ONE match, NOT the
        // stale 3.
        {
            let mut view = runtime.find_bar_view().expect("bar still surfaced");
            view.set_search_query("foo");
            assert_eq!(
                view.match_count_for_test(),
                1,
                "after the target shrank to one 'foo', the re-run must report 1 \
                 live match, not the stale cached 3"
            );

            // Replace-All re-finds live and edits the real model coherently.
            let replaced = view.replace_all("foo", "Z");
            assert_eq!(
                replaced, 1,
                "Replace-All re-enumerates the LIVE content and replaces exactly \
                 the one remaining 'foo'"
            );
        }
        assert_eq!(
            handle.text(),
            "Z",
            "the document is exactly 'Z' after the single live replacement — no \
             stale-anchor over-replace or corruption"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// C3 — Findable target unmounted mid-search.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn findbar_target_unmounted_mid_search_yields_no_matches_without_panic() {
    on_main(|| {
        // A findable TextField inside a column (the column stays as the root so
        // removing the field is a genuine mid-tree unmount).
        let (mut runtime, _root, kids) = mount(wid(7301), || {
            column().child(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "foo foo".to_string(),
                )))
                .build(),
            )
        });
        let field_id = kids[0];

        // Surface + search: two live matches.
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
            view.set_search_query("foo");
            assert_eq!(
                view.match_count_for_test(),
                2,
                "two live 'foo' matches before the target unmounts"
            );
        }

        // ── ADVERSITY: unmount the Findable target mid-search. ────────────────
        let removed = runtime.arena_mut().remove(field_id);
        assert!(removed.is_some(), "the target widget was present + removed");

        // Re-run the SAME query against the now-target-less page: the walk
        // resolves the removed widget to nothing → zero matches, no panic.
        {
            let mut view = runtime.find_bar_view().expect("bar survives the unmount");
            view.set_search_query("foo");
            assert_eq!(
                view.match_count_for_test(),
                0,
                "after the Findable target is unmounted, a recompute must yield \
                 zero matches (zombie-tolerant live resolution), not serve stale \
                 anchors or panic"
            );
            assert_eq!(
                view.current_match_index_for_test(),
                None,
                "no current match after the target unmounts"
            );
        }
    });
}
