//! ===========================================================================
//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB2** (the *replace* input +
//! the replace-text SSOT). Owned by phase6.7-findbar card **p6-7-21**.
//! ===========================================================================
//!
//! EXPECTED TO FAIL until phase6.7-findbar **p6-7-21** embeds the *replace*
//! input as a SECOND real arena-mounted `TextField<EditHistory<openapp_text::GapBuffer>>`
//! inside the find bar's `Popup<FindBarBody>` (the symmetric counterpart of
//! the search field p6-7-20 embedded) AND re-sources the replace-text SSOT to
//! that field's `text_signal()`. DO-NOT delete this file, DO-NOT add
//! `#[ignore]`, DO-NOT weaken/invert the assertions. CI tolerates the
//! project's known-RED backlog. Registry: `docs/build/phase6.7-findbar/INDEX.md`
//! (mandate AC #4 "a working replace field"; card p6-7-21).
//!
//! ## Why a NEW witness for p6-7-21
//! The card's listed own witness (`fb2_embedded_search_field_ime_commit.rs`)
//! greens on p6-7-20's work alone (p6-7-20 embedded the SEARCH field, ⌘F
//! auto-focuses it, and re-sourced `current_search_query()` to its
//! `text_signal()` — so the IME-into-search observable is already satisfied
//! before this card). The genuine deliverable p6-7-21 still owes is the
//! *replace* field embed + the replace-text SSOT (mandate AC #4 / the card's
//! D-FB2-REPLACE-FIELD decision + AP#18 "revert step 1–2 → the replace
//! field's caret/focus disappears from the tab ring"). No on-disk witness
//! exercised that axis, so this file pins it band-aid-immune. (Authored by the
//! p6-7-21 maker per the House rule "Green each card's OWN witness by wiring
//! PRODUCTION code"; the search-field own witness stays green throughout.)
//!
//! ## Band-aid-immune observable A — the replace field is a real focusable widget
//! RIGHT AFTER ⌘F surfaces the bar (which AUTO-FOCUSES the embedded SEARCH
//! field), driving `focus_next()` once must advance focus to a SECOND
//! focusable `TextField` mounted in the arena UNDER the find bar's popup scope
//! — distinct from BOTH the document root AND the search field. This is the
//! native-app "Tab moves from Find to Replace" behavior the mandate's
//! "working replace field" requires. Band-aid-immune: a non-widget cannot
//! appear in the focus ring — the v0.1 replace text is a bespoke
//! `Signal<String>` (`find_bar.rs` `replace_text`), which can NEVER be
//! `focused()` (`focused()` only ever yields an arena `WidgetId`). Only a
//! genuinely arena-mounted, `is_focusable()` replace `TextField` greens this.
//!
//! ## Band-aid-immune observable B — the replace SSOT is the embedded field
//! After ⌘F + search query "o", `focus_next()` to the replace field, a REAL
//! IME commit of "Z" into that focused field, then a Replace-All BUTTON click
//! must write the LIVE document model "hello world" → "hellZ wZrld" (both "o"
//! replaced with the IME-committed "Z"). This drives the production
//! `MouseDown → hit_test_click → apply_pending_action(arena)` button-drain
//! whose Replace-All arm reads the replacement string from the bar. It is
//! band-aid-immune on TWO axes at once: the "Z" can only reach the document
//! model if (1) the IME commit landed in a real focused replace `TextField`
//! (observable A's widget) AND (2) `apply_pending_action` reads THAT field's
//! live `text_signal()` (the replace SSOT this card re-sources). A faux
//! `Signal<String>` driven by no focus path stays empty, so Replace-All would
//! DELETE the o's ("hell wrld") — not insert "Z".
//!
//! ## Why RED today (the gap)
//! p6-7-20 embedded ONLY the search field; there is no replace `TextField`.
//! `FindBar::overlay_register_children` (`find_bar.rs`) drains a single
//! (search) field and `overlay_children` exposes a single id, so the popup
//! scope's tab ring has exactly ONE focusable `TextField` — `focus_next()`
//! after ⌘F cycles back to the search field (observable A fails: the second
//! focusable is not a distinct replace `TextField`). And the Replace-All
//! drain reads the bespoke `replace_text: Signal<String>` (empty + un-IME-able),
//! so observable B's "Z" never reaches the model (the o's are deleted, giving
//! "hell wrld" ≠ "hellZ wZrld"). Both fail at the genuine downstream check,
//! not at compile/setup.
//!
//! ## Production mechanism it greens on (p6-7-21)
//! `FindBar` owns a SECOND `TextField<EditHistory<openapp_text::GapBuffer>>` (the replace
//! input), constructed `.exclude_from_find()` (FB4 / p6-7-22) so it is not
//! `Findable`. `overlay_register_children` drains BOTH fields via
//! `arena.insert_dyn` (the verbatim `Column` register-children pattern,
//! `column.rs:493` — which fires `register_text_model` → live `Caret`);
//! `overlay_children` exposes BOTH ids so `collect_focusable` admits the
//! replace field to the popup-scope tab ring (`TextField::is_focusable() ==
//! true`). `apply_pending_action`'s Replace-All arm re-sources the
//! replacement string from the replace field's `text_signal()` (the SSOT),
//! so an IME commit into the focused replace field is what Replace-All writes.
//!
//! ## AP#18 revert-replay
//! Reverting this card's hunk re-REDs BOTH observables: drop the replace
//! `TextField` / its `overlay_register_children` drain / its `overlay_children`
//! id → no second focusable widget in the popup scope (observable A RED) and
//! the IME has no replace field to land in (observable B RED); OR keep the
//! field but re-point `apply_pending_action` back to the bespoke
//! `replace_text` Signal → the IME-committed "Z" is observable in the focused
//! field but Replace-All ignores it, deleting the o's (observable B RED).
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//! This witness is the band-aid-immune gate for the mandate's "working replace
//! field" (AC #4). Deleting/ignoring it removes the only behavioral proof that
//! the replace input is a genuine arena widget bound to the replace SSOT, not
//! a faux `Signal`.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// find-bar test harnesses).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] with one [`TextField`] (the
/// "document") as the root. Returns the runtime + the field's arena id. A
/// wide 800x600 viewport so the find bar's top-right-anchored popup +
/// right-side button cluster lay out and are hit-testable.
fn make_runtime_with_document(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so the bar's
    // labels/counters resolve to English source (mirrors the sibling harness).
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

/// Open the actual two-row replacement UI before focusing its second editor.
fn cmd_replace() -> UiEvent {
    let mut event = {
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build()
    };
    if let UiEvent::KeyDown { modifiers, .. } = &mut event {
        modifiers.alt = true;
    }
    event
}

/// An IME commit of `text`.
fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

/// Center of a find-bar control `region` on the SURFACED bar, sourced from the
/// LIVE region SSOT (`Runtime::find_bar_region_rect_for_test`) — NOT a mirror of
/// the crate-private layout constants.
///
/// phase6.7 (find-mode-cluster fix): the Replace-All button moved OUT of find
/// mode onto row 2, so the witness drives the real production geometry rather
/// than the retired index grid (whose dead find-mode slot 3 was the invisible
/// destructive hit zone).
fn region_center(runtime: &Runtime, region: FindBarRegion, replace_mode: bool) -> Point {
    let rect = runtime
        .find_bar_region_rect_for_test(region, replace_mode)
        .expect("surfaced find bar must expose the control region from the live geometry");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Returns `true` iff the widget at `id` is an arena-mounted
/// `TextField<EditHistory<openapp_text::GapBuffer>>` (the embedded fields' concrete type),
/// downcast through the `Any` supertrait — the same upcast path the
/// FindableBridge / `live_text_field` helper uses.
fn is_text_field(runtime: &Runtime, id: WidgetId) -> bool {
    let arena_ref = runtime.arena();
    let Some(w) = arena_ref.get(id) else {
        return false;
    };
    let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
    any_ref
        .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
        .is_some()
}

/// Borrow the live document TextField back from the arena by downcasting the
/// `&dyn Widget` through the `Any` supertrait.
fn live_text_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("widget present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded TextField")
    })
}

/// FB2 (observable A) — the embedded REPLACE field is a second focusable
/// `TextField` in the find-bar popup scope.
///
/// After ⌘⌥F opens replacement mode and focuses search, `focus_next()` advances to a
/// SECOND focusable `TextField` (the replace field) under the popup scope,
/// distinct from BOTH the document root AND the search field. RED today: only
/// the search field is embedded, so the popup-scope tab ring has one
/// focusable and `focus_next()` cycles back to it.
#[test]
fn replace_field_is_second_focusable_textfield_in_popup_scope() {
    on_main(|| {
        let (mut runtime, doc_root_id) = make_runtime_with_document(wid(211), "hello world");

        // Surface replace mode via REAL ⌘⌥F — auto-focuses the embedded
        // search field (p6-7-20). No manual focus step.
        let _ = runtime.dispatch_event(&cmd_replace());
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });

        // The auto-focused widget is the SEARCH field (p6-7-20's guarantee,
        // re-confirmed here so observable A's "distinct from the search field"
        // is anchored to a real id).
        let search_field_id = runtime
            .focus()
            .focused()
            .map(|h| h.id())
            .expect("⌘F auto-focuses the embedded search field");
        assert_ne!(
            search_field_id, doc_root_id,
            "precondition: ⌘F auto-focuses the embedded search field, not the document root"
        );
        assert!(
            is_text_field(&runtime, search_field_id),
            "precondition: the auto-focused search input is a real arena TextField"
        );

        // Tab forward inside the find-bar popup scope. With a SECOND embedded
        // focusable (the replace field) this advances to it; with only the
        // search field it cycles back to the search field.
        runtime.focus_mut().focus_next();

        let replace_field_id =
            runtime.focus().focused().map(|h| h.id()).expect(
                "focus_next inside the find-bar popup scope must land on a focusable widget",
            );

        // The replace field must be a SECOND, distinct focusable TextField —
        // not the search field, not the document root.
        assert_ne!(
            replace_field_id, search_field_id,
            "focus_next after ⌘F must advance to a SECOND focusable input (the embedded REPLACE \
             field) — today only the search field is embedded, so focus cycles back to it (RED)"
        );
        assert_ne!(
            replace_field_id, doc_root_id,
            "the popup-scope tab ring must NOT include the document root (it is filtered to the \
             find-bar scope) — the second focusable must be the embedded replace field"
        );
        assert!(
            is_text_field(&runtime, replace_field_id),
            "the embedded REPLACE input must be a real arena-mounted TextField (band-aid-immune: \
             a bespoke replace `Signal<String>` can never be `focused()`)"
        );
        assert!(
            runtime
                .arena()
                .get(replace_field_id)
                .expect("focused replace field present in arena")
                .is_focusable(),
            "the embedded replace field must be is_focusable() so it joins the popup-scope tab ring"
        );
    });
}

/// FB2 (observable B) — the replace-text SSOT is the embedded replace field's
/// live model.
///
/// After ⌘⌥F + search "o", focus the visible replace field, IME-commit "Z" into it,
/// then click Replace-All. The production button-drain
/// (`MouseDown → hit_test_click → apply_pending_action(arena)`) must read the
/// replacement string from the replace field's live `text_signal()` and write
/// the document model "hello world" → "hellZ wZrld".
///
/// RED today: the replace value is a bespoke empty `Signal<String>` with no
/// focus path, so the IME commit reaches no replace field and Replace-All
/// reads "" — DELETING the o's ("hell wrld" ≠ "hellZ wZrld").
#[test]
fn replace_text_ssot_routes_through_embedded_replace_field() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_document(wid(212), "hello world");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // Surface replacement mode (auto-focuses search) + set the query.
        let _ = runtime.dispatch_event(&cmd_replace());
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        {
            let mut view = runtime.find_bar_view().expect("⌘F surfaced a bar");
            view.set_search_query("o");
            assert_eq!(view.match_count_for_test(), 2, "two 'o' before replace");
        }

        // Tab from the search field to the embedded replace field, then drive
        // a REAL IME commit of "Z" into that focused replace field.
        runtime.focus_mut().focus_next();
        let _ = runtime.dispatch_event(&ime_commit("Z"));

        // Cmd+Alt+F already opened row 2 before the focus/IME sequence. Paint
        // that visible mode, then activate its real Replace-All region. A late
        // disclosure toggle here would hide the field that just received input.
        // The drain still reads the replacement from the embedded live model.
        {
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.paint(&mut painter);
        }
        let c = region_center(&runtime, FindBarRegion::ReplaceAllBtn, true);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = c.x;
            let __w606_input_1 = c.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "hellZ wZrld",
            "Replace-All must read the replacement from the embedded replace field's live \
             text_signal() (the SSOT) — the IME-committed 'Z' replaces both 'o' (RED today: the \
             replace value is a bespoke empty Signal with no focus path, so the o's are deleted)"
        );
    });
}

/// Find mode retains the replacement model but its hidden row must not enter
/// the focus ring. Opening replace mode above is a real protocol requirement.
#[test]
fn hidden_replace_field_is_not_a_find_mode_tab_recipient() {
    on_main(|| {
        let (mut runtime, _) = make_runtime_with_document(wid(213), "hello world");
        runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let hidden_replace = runtime
            .find_bar_mut()
            .expect("actual find presenter")
            .overlay_replace_field_id()
            .expect("actual retained replacement editor");
        assert!(
            runtime.native_bounds_for_test(hidden_replace).is_none(),
            "plain find mode must publish no visible replacement field bounds"
        );
        let search = runtime
            .focus()
            .focused()
            .map(|handle| handle.id())
            .expect("search focused");
        assert_ne!(search, hidden_replace);
        runtime.focus_mut().focus_next();
        let next = runtime
            .focus()
            .focused()
            .map(|handle| handle.id())
            .expect("find-mode tab target");
        assert_ne!(
            next, hidden_replace,
            "hidden replacement editor must not be focusable"
        );
    });
}

/// Final detached visibility and the focus ring agree in the same layout frame.
#[test]
fn replace_visibility_reconciles_focus_without_a_second_layout_or_other_window_change() {
    on_main(|| {
        let (mut a, _) = make_runtime_with_document(wid(214), "first document");
        let (mut b, _) = make_runtime_with_document(wid(215), "second document");
        b.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        b.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let b_focus = b
            .focus()
            .focused()
            .map(|handle| handle.id())
            .expect("B search focus");
        a.dispatch_event(&cmd_replace());
        a.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let replace = a
            .find_bar_mut()
            .unwrap()
            .overlay_replace_field_id()
            .unwrap();
        assert!(
            !a.arena()
                .visibility(replace)
                .eq(&openapp_widget::Visibility::HiddenSubtree),
            "replacement editor is committed visible in this frame"
        );
        assert!(a
            .bounds_for_test_support()
            .get(replace)
            .is_some_and(|rect| rect.size.width > 0.0 && rect.size.height > 0.0));
        a.focus_mut().focus_next();
        assert_eq!(
            a.focus().focused().map(|handle| handle.id()),
            Some(replace),
            "one layout is sufficient to focus the newly revealed editor"
        );
        assert_eq!(b.focus().focused().map(|handle| handle.id()), Some(b_focus));
        a.find_bar_mut().unwrap().toggle_replace_mode();
        a.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        assert!(a
            .arena()
            .visibility(replace)
            .eq(&openapp_widget::Visibility::HiddenSubtree));
        assert_ne!(
            a.focus().focused().map(|handle| handle.id()),
            Some(replace),
            "hiding the focused editor retires it in this frame"
        );
        for _ in 0..3 {
            a.focus_mut().focus_next();
            assert_ne!(a.focus().focused().map(|handle| handle.id()), Some(replace));
        }
        assert_eq!(
            b.focus().focused().map(|handle| handle.id()),
            Some(b_focus),
            "A cannot reconcile another window's focus"
        );
    });
}
