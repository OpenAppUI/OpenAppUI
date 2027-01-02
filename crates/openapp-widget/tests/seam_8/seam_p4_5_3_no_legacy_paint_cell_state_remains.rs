//! **Phase 4.5 P4.5.3 — closing-ceremony structural-absence sweep
//! (band-aid-immune by enumeration).**
//!
//! This is the cross-codebase backstop for Phase 4.5's end-state
//! assertion (`docs/build/phase4.5/INDEX.md` §1): *zero paint-affecting,
//! event-mutated `Cell`/`RefCell` remains in `crates/openapp-widgets/src`*.
//! It is the structural analogue of Phase 4.2's T1/T4 deletion
//! regressions (the `repaint_request` closure + the `needs_redraw`
//! band-aid never coming back) — here, the absence of the legacy-paint
//! `Cell`-state GAP shape, so the silent-break class SA95 indicts cannot
//! silently re-enter.
//!
//! # The shape this sweep forbids
//!
//! A *GAP* field is one that is **paint_affecting** ∧ **mutated_on_event**
//! ∧ ¬**reaches_one_state**: a `Cell<T>` / `RefCell<T>` widget field that,
//! when mutated on an input event, changes what the widget paints but
//! writes NO `openapp_signals::Signal` and calls NO
//! `SignalRuntime::mark_pending_paint()`, so the framework's own
//! dirty-queue (`SignalRuntime::has_pending()`) never flips and the frame
//! is never scheduled. Phase 4.5's two migration cards closed the last two
//! such fields:
//!   * **P4.5.1 (FindBar)** converted `query` / `matches` / `current_index`
//!     / `replace_mode` / `replace_text` from `Cell` / `RefCell` to
//!     `openapp_signals::Signal<T>` — see
//!     `crates/openapp-widgets/tests/seam_9/seam_p4_5_red_findbar_query_state_one_state.rs`.
//!   * **P4.5.2 (Tree)** routed the `model: Rc<RefCell<N>>` drop-reorder
//!     through `SignalRuntime::mark_pending_paint()` (the model stays a
//!     `RefCell` — a *structural* mutation with no value to write — but the
//!     reorder now reaches the one-state pending-paint channel) — see
//!     `crates/openapp-widgets/tests/seam_10/seam_p4_5_red_tree_one_state.rs`.
//!
//! # Why an allowlist, not a blanket `Cell`/`RefCell` ban
//!
//! Benign interior mutability is legal and pervasive (ARCH §3.2): layout /
//! paint caches, decode caches, callback handles, build-time config,
//! never-mutated-post-build fields, animation handles, and *paired*
//! cells whose paint-relevant mutation is already carried by a sibling
//! `Signal` write / `mark_pending_paint`. A blanket ban would false-
//! positive on all of those (INDEX §Survey result is explicit about this
//! both-ways rigor: do not over-report benign interior mutability, do not
//! miss a real GAP). So the sweep is keyed on an **exhaustive curated
//! BENIGN enumeration**: every `Cell`/`RefCell` *field declaration* in the
//! widget tree is parsed and matched against the allowlist below, each
//! entry tagged with its benign-classification rationale. The assertion is
//! the *absence of the GAP shape*, expressed as: every field present is
//! classified benign, and no NEW unclassified `Cell`/`RefCell` field has
//! appeared.
//!
//! # Exhaustive over ALL spellings (fail-closed)
//!
//! The field parser ([`type_is_cell`]) detects a `Cell`/`RefCell`-bearing
//! field in **every spelling a contributor can produce**, so the
//! enumeration cannot be defeated by cosmetic variation:
//!   * **bare** — `Cell<…>` / `RefCell<…>`;
//!   * **qualified / path** — `std::cell::Cell<…>`,
//!     `core::cell::RefCell<…>`, `cell::Cell<…>`;
//!   * **wrapped** — through transparent owners `Rc` / `Arc` / `Box` /
//!     `Option` to any depth (`Rc<RefCell<…>>`, `Arc<Cell<…>>`, …);
//!   * **container / anywhere** — a genuine `Cell<` / `RefCell<` token
//!     nested ANYWHERE, incl. inside `Vec<Cell<…>>` /
//!     `HashMap<K, RefCell<…>>` / a tuple `(Cell<…>, …)`;
//!   * **alias** — resolved through the module-level
//!     `type Name = def;` declarations (1–2 levels) BEFORE detection, so
//!     a Cell hidden behind a `type` alias is visible (e.g.
//!     `ApplyHandlerCell<F>` → `Rc<RefCell<Rc<dyn Fn>>>`,
//!     `SubmitHandler` → `RefCell<Option<Box<dyn FnMut>>>`).
//!
//! The detector preserves an **identifier-trap discipline** (word-boundary
//! checks + the `(std::|core::)?cell::`-or-bare path distinction) so it
//! does NOT false-positive on `MyCell<…>`, `RefCellWrapper`,
//! `ApplyHandlerCell` (the bare ident, pre-alias-resolution), `foo::Cell`
//! (unrelated path), `Signal<…>`, `Rc<dyn Fn()>`, comments, string
//! literals, `::new(` constructor lines, or `type … =` alias-decl lines.
//! See `alias_spelled_cell_fields_are_seen_and_classified`,
//! `alias_and_container_detection_with_trap_discipline`, and
//! `qualified_path_cell_fields_are_seen_and_classified` for the proofs
//! (incl. the fail-closed demonstration that an unclassified alias- or
//! container-wrapped paint-Cell is surfaced).
//!
//! # Band-aid immunity
//!
//! This is a structural/source-level witness; it does not (and cannot) be
//! satisfied by a side flag, a `NextWake::Soon` arm, or the deleted
//! P4.2.0 `needs_redraw` band-aid. It reads the actual ship-state source
//! at compile time (`include_str!`) and fails the build-then-test the
//! instant a new unclassified `Cell`/`RefCell` field lands or a migrated
//! GAP field reverts to `Cell` / `RefCell`. The companion *behavioral*
//! band-aid-immune gates are the two migration witnesses (which assert
//! `SignalRuntime::has_pending() == true` directly); this sweep is the
//! structural backstop that prevents the gap *class* from recurring.
//!
//! DO NOT relax this by deleting an assertion or widening the allowlist
//! without a recorded benign classification — adding a row to the
//! allowlist is a deliberate act that forces a contributor to classify a
//! new `Cell`/`RefCell` field against the GAP rubric (INDEX §Survey).

#![forbid(unsafe_code)]

/// Every widget source module that holds (or could hold) interior-
/// mutability state. Resolved at compile time relative to this test file:
/// `crates/openapp-widget/tests/` → `../../openapp-widgets/src/`.
///
/// The list mirrors `crates/openapp-widgets/src` exhaustively (every
/// non-`mod.rs`-only file plus the nested `tree/`, `chip/`,
/// `segmented_control/`, `number/`, `command_palette/` modules; Phase 4.6
/// added the `checkbox.rs` / `orientation.rs` / `progress.rs` / `radio.rs` /
/// `slider.rs` / `switch.rs` control modules). If a NEW widget source file is
/// added it must be added here too — a missing file would silently shrink the
/// sweep's coverage. The `modules_table_is_an_exact_bijection_with_disk`
/// guard below makes that fail-closed: it walks `crates/openapp-widgets/src`
/// at test-runtime (`read_dir`, recursively) and asserts this list is an
/// EXACT set-equality with the on-disk `*.rs` files, so a future added widget
/// FAILS the sweep until it is enumerated here and its interior-mutability
/// fields classified. (`EXPECTED_MODULE_COUNT` remains a secondary count
/// cross-check.)
const MODULES: &[(&str, &str)] = &[
    // FormDraft stores signals only; no Cell/RefCell fields to classify.
    (
        "form_draft.rs",
        include_str!("../../../openapp-widgets/src/form_draft.rs"),
    ),
    (
        "adjustment_gesture.rs",
        include_str!("../../../openapp-widgets/src/adjustment_gesture.rs"),
    ),
    (
        "button_content.rs",
        include_str!("../../../openapp-widgets/src/button_content.rs"),
    ),
    (
        "control_activation.rs",
        include_str!("../../../openapp-widgets/src/control_activation.rs"),
    ),
    (
        "editor/accessibility.rs",
        include_str!("../../../openapp-widgets/src/editor/accessibility.rs"),
    ),
    (
        "editor/binding.rs",
        include_str!("../../../openapp-widgets/src/editor/binding.rs"),
    ),
    (
        "editor/construction.rs",
        include_str!("../../../openapp-widgets/src/editor/construction.rs"),
    ),
    (
        "editor/input.rs",
        include_str!("../../../openapp-widgets/src/editor/input.rs"),
    ),
    (
        "editor/metrics.rs",
        include_str!("../../../openapp-widgets/src/editor/metrics.rs"),
    ),
    (
        "editor/paint.rs",
        include_str!("../../../openapp-widgets/src/editor/paint.rs"),
    ),
    (
        "form_dialog/field_mount.rs",
        include_str!("../../../openapp-widgets/src/form_dialog/field_mount.rs"),
    ),
    (
        "format_locale.rs",
        include_str!("../../../openapp-widgets/src/format_locale.rs"),
    ),
    (
        "item_choice.rs",
        include_str!("../../../openapp-widgets/src/item_choice.rs"),
    ),
    (
        "rich_doc_area/block_movement.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/block_movement.rs"),
    ),
    (
        "rich_doc_area/cowriter_g276_g285_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_g276_g285_checks.rs"),
    ),
    (
        "rich_doc_area/cowriter_g286_g295_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_g286_g295_checks.rs"),
    ),
    (
        "editor/admission.rs",
        include_str!("../../../openapp-widgets/src/editor/admission.rs"),
    ),
    (
        "row_window.rs",
        include_str!("../../../openapp-widgets/src/row_window.rs"),
    ),
    (
        "gpu_viewport.rs",
        include_str!("../../../openapp-widgets/src/gpu_viewport.rs"),
    ),
    (
        "editor/field_scroll.rs",
        include_str!("../../../openapp-widgets/src/editor/field_scroll.rs"),
    ),
    (
        "editor/ime.rs",
        include_str!("../../../openapp-widgets/src/editor/ime.rs"),
    ),
    (
        "editor/observation.rs",
        include_str!("../../../openapp-widgets/src/editor/observation.rs"),
    ),
    (
        "flex_config.rs",
        include_str!("../../../openapp-widgets/src/flex_config.rs"),
    ),
    (
        "prepared_find_query.rs",
        include_str!("../../../openapp-widgets/src/prepared_find_query.rs"),
    ),
    (
        "rich_doc_area/note_editing.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/note_editing.rs"),
    ),
    (
        "rich_doc_area/note_native_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/note_native_checks.rs"),
    ),
    (
        "rich_doc_area/current_body_overlay.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/current_body_overlay.rs"),
    ),
    // RDA union: enumerate every new source file; runtime disk bijection stays exact.
    (
        "editor/preedit.rs",
        include_str!("../../../openapp-widgets/src/editor/preedit.rs"),
    ),
    (
        "rich_doc_area/content.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content.rs"),
    ),
    (
        "rich_doc_area/content_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content_tests.rs"),
    ),
    (
        "rich_doc_area/gestures.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/gestures.rs"),
    ),
    (
        "rich_doc_area/query_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/query_tests.rs"),
    ),
    (
        "rich_doc_area/typed_text_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/typed_text_tests.rs"),
    ),
    (
        "rich_doc_area/session.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/session.rs"),
    ),
    (
        "rich_doc_area/story_input.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/story_input.rs"),
    ),
    (
        "owner_popup.rs",
        include_str!("../../../openapp-widgets/src/owner_popup.rs"),
    ),
    (
        "editor/spell.rs",
        include_str!("../../../openapp-widgets/src/editor/spell.rs"),
    ),
    (
        "editor/reveal.rs",
        include_str!("../../../openapp-widgets/src/editor/reveal.rs"),
    ),
    (
        "mirror.rs",
        include_str!("../../../openapp-widgets/src/mirror.rs"),
    ),
    (
        "popup_viewport.rs",
        include_str!("../../../openapp-widgets/src/popup_viewport.rs"),
    ),
    (
        "prepared_paint.rs",
        include_str!("../../../openapp-widgets/src/prepared_paint.rs"),
    ),
    (
        "range_style.rs",
        include_str!("../../../openapp-widgets/src/range_style.rs"),
    ),
    (
        "numeric_domain.rs",
        include_str!("../../../openapp-widgets/src/numeric_domain.rs"),
    ),
    (
        "numeric_characterization.rs",
        include_str!("../../../openapp-widgets/src/numeric_characterization.rs"),
    ),
    (
        "typography.rs",
        include_str!("../../../openapp-widgets/src/typography.rs"),
    ),
    (
        "avatar.rs",
        include_str!("../../../openapp-widgets/src/avatar.rs"),
    ),
    (
        "badge.rs",
        include_str!("../../../openapp-widgets/src/badge.rs"),
    ),
    (
        "breadcrumb.rs",
        include_str!("../../../openapp-widgets/src/breadcrumb.rs"),
    ),
    (
        "button.rs",
        include_str!("../../../openapp-widgets/src/button.rs"),
    ),
    (
        "chip/chip_widget.rs",
        include_str!("../../../openapp-widgets/src/chip/chip_widget.rs"),
    ),
    (
        "chip/group.rs",
        include_str!("../../../openapp-widgets/src/chip/group.rs"),
    ),
    (
        "chip/mod.rs",
        include_str!("../../../openapp-widgets/src/chip/mod.rs"),
    ),
    (
        "control_geometry.rs",
        include_str!("../../../openapp-widgets/src/control_geometry.rs"),
    ),
    (
        "checkbox.rs",
        include_str!("../../../openapp-widgets/src/checkbox.rs"),
    ),
    (
        "code_area.rs",
        include_str!("../../../openapp-widgets/src/code_area.rs"),
    ),
    (
        "collection_a11y.rs",
        include_str!("../../../openapp-widgets/src/collection_a11y.rs"),
    ),
    (
        "column.rs",
        include_str!("../../../openapp-widgets/src/column.rs"),
    ),
    (
        "combobox.rs",
        include_str!("../../../openapp-widgets/src/combobox.rs"),
    ),
    (
        "command_palette.rs",
        include_str!("../../../openapp-widgets/src/command_palette.rs"),
    ),
    (
        "command_palette/rank.rs",
        include_str!("../../../openapp-widgets/src/command_palette/rank.rs"),
    ),
    (
        "container.rs",
        include_str!("../../../openapp-widgets/src/container.rs"),
    ),
    (
        "context_menu.rs",
        include_str!("../../../openapp-widgets/src/context_menu.rs"),
    ),
    (
        "dialog.rs",
        include_str!("../../../openapp-widgets/src/dialog.rs"),
    ),
    (
        "disclosure_group.rs",
        include_str!("../../../openapp-widgets/src/disclosure_group.rs"),
    ),
    (
        "divider.rs",
        include_str!("../../../openapp-widgets/src/divider.rs"),
    ),
    (
        "find_bar.rs",
        include_str!("../../../openapp-widgets/src/find_bar.rs"),
    ),
    (
        "findable_impls.rs",
        include_str!("../../../openapp-widgets/src/findable_impls.rs"),
    ),
    (
        "flex_helper.rs",
        include_str!("../../../openapp-widgets/src/flex_helper.rs"),
    ),
    (
        "form_dialog.rs",
        include_str!("../../../openapp-widgets/src/form_dialog.rs"),
    ),
    (
        "modal_card.rs",
        include_str!("../../../openapp-widgets/src/modal_card.rs"),
    ),
    (
        "grid.rs",
        include_str!("../../../openapp-widgets/src/grid.rs"),
    ),
    (
        "image.rs",
        include_str!("../../../openapp-widgets/src/image.rs"),
    ),
    // a11y-default-names Card C added `labeled.rs` (the label+control form
    // row primitive).
    (
        "labeled.rs",
        include_str!("../../../openapp-widgets/src/labeled.rs"),
    ),
    // Owner ruling #1 (audit 2026-09, A6-15) added `lazy_event.rs` — the
    // crate-private lazily-minted `Event<T>` slot behind every widget's
    // one-shot accessor (`clicked()` / `submitted()` / …).
    (
        "lazy_event.rs",
        include_str!("../../../openapp-widgets/src/lazy_event.rs"),
    ),
    (
        "lib.rs",
        include_str!("../../../openapp-widgets/src/lib.rs"),
    ),
    // (`line_height_hint.rs` moved onto `Styled::line_height` in
    // `openapp-widget/src/styled.rs` when the five inherent builders were removed.)
    // P4.15.14-a (Taffy) added `measure_memo.rs` (the per-window measure cache).
    (
        "measure_memo.rs",
        include_str!("../../../openapp-widgets/src/measure_memo.rs"),
    ),
    (
        "menu_bar.rs",
        include_str!("../../../openapp-widgets/src/menu_bar.rs"),
    ),
    // GAPS G95 — `menu_bar_group.rs` (the transparent menu-bar tracking-session
    // enrolment scope). A `Sticky`-shaped single-child wrapper: no Cell/RefCell
    // fields, so no BENIGN allowlist row.
    (
        "menu_bar_group.rs",
        include_str!("../../../openapp-widgets/src/menu_bar_group.rs"),
    ),
    // Popup-arena migration added `menu_button.rs` (the Dropdown-shaped
    // Menu-substrate trigger shell).
    (
        "menu_button.rs",
        include_str!("../../../openapp-widgets/src/menu_button.rs"),
    ),
    (
        "menu_chrome.rs",
        include_str!("../../../openapp-widgets/src/menu_chrome.rs"),
    ),
    (
        "menu_widget.rs",
        include_str!("../../../openapp-widgets/src/menu_widget.rs"),
    ),
    // C8b (p5i18n-16): `number/locale.rs` (the retired 3-variant stand-in enum)
    // is DELETED and replaced by `number/cldr.rs` (CLDR separator/digit shaping
    // over `openapp_i18n::number`). Combined with the Taffy P4.15.14-a
    // `measure_memo.rs` add, EXPECTED_MODULE_COUNT = 54 (−1 locale, +1 cldr,
    // +1 measure_memo) — matches the const below.
    // w5-88: `number/cldr.rs` is DELETED — a locale's number symbols have one
    // home, `openapp_i18n::format::number::symbols`; EXPECTED_MODULE_COUNT −1.
    (
        "number/mod.rs",
        include_str!("../../../openapp-widgets/src/number/mod.rs"),
    ),
    (
        "number/number_trait.rs",
        include_str!("../../../openapp-widgets/src/number/number_trait.rs"),
    ),
    (
        "preedit_underline.rs",
        include_str!("../../../openapp-widgets/src/preedit_underline.rs"),
    ),
    (
        "progress.rs",
        include_str!("../../../openapp-widgets/src/progress.rs"),
    ),
    (
        "pseudo_state_paint.rs",
        include_str!("../../../openapp-widgets/src/pseudo_state_paint.rs"),
    ),
    (
        "radio.rs",
        include_str!("../../../openapp-widgets/src/radio.rs"),
    ),
    (
        "reorderable_column.rs",
        include_str!("../../../openapp-widgets/src/reorderable_column.rs"),
    ),
    (
        "row.rs",
        include_str!("../../../openapp-widgets/src/row.rs"),
    ),
    (
        "row_cursor.rs",
        include_str!("../../../openapp-widgets/src/row_cursor.rs"),
    ),
    (
        "row_keys.rs",
        include_str!("../../../openapp-widgets/src/row_keys.rs"),
    ),
    (
        "scroll.rs",
        include_str!("../../../openapp-widgets/src/scroll.rs"),
    ),
    (
        "segmented_control/mod.rs",
        include_str!("../../../openapp-widgets/src/segmented_control/mod.rs"),
    ),
    (
        "rich_doc_area.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area.rs"),
    ),
    (
        "rich_doc_area/query.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/query.rs"),
    ),
    (
        "rich_doc_area/builders.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/builders.rs"),
    ),
    (
        "rich_doc_area/editing.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/editing.rs"),
    ),
    (
        "rich_doc_area/cell_editor.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_editor.rs"),
    ),
    (
        "rich_doc_area/handle.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/handle.rs"),
    ),
    (
        "rich_doc_area/paint.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/paint.rs"),
    ),
    (
        "rich_doc_area/events.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/events.rs"),
    ),
    (
        "rich_doc_area/accessibility.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/accessibility.rs"),
    ),
    (
        "rich_doc_area/widget.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/widget.rs"),
    ),
    (
        "selectable_row.rs",
        include_str!("../../../openapp-widgets/src/selectable_row.rs"),
    ),
    (
        "sidebar.rs",
        include_str!("../../../openapp-widgets/src/sidebar.rs"),
    ),
    (
        "slider.rs",
        include_str!("../../../openapp-widgets/src/slider.rs"),
    ),
    (
        "split_button.rs",
        include_str!("../../../openapp-widgets/src/split_button.rs"),
    ),
    (
        "spacer.rs",
        include_str!("../../../openapp-widgets/src/spacer.rs"),
    ),
    (
        "spell_runner.rs",
        include_str!("../../../openapp-widgets/src/spell_runner.rs"),
    ),
    (
        "switch.rs",
        include_str!("../../../openapp-widgets/src/switch.rs"),
    ),
    (
        "test_support.rs",
        include_str!("../../../openapp-widgets/src/test_support.rs"),
    ),
    (
        "test_worker.rs",
        include_str!("../../../openapp-widgets/src/test_worker.rs"),
    ),
    (
        "text.rs",
        include_str!("../../../openapp-widgets/src/text.rs"),
    ),
    (
        "text_ax.rs",
        include_str!("../../../openapp-widgets/src/text_ax.rs"),
    ),
    (
        "text_area.rs",
        include_str!("../../../openapp-widgets/src/text_area.rs"),
    ),
    (
        "text_field.rs",
        include_str!("../../../openapp-widgets/src/text_field.rs"),
    ),
    (
        "vertical_align.rs",
        include_str!("../../../openapp-widgets/src/vertical_align.rs"),
    ),
    // with_theme C6/C7 added `theme_scope.rs` (the scoped-theme resolver
    // widget).
    (
        "theme_scope.rs",
        include_str!("../../../openapp-widgets/src/theme_scope.rs"),
    ),
    // w3-38 — `popup_panel.rs` (the panel a popup body paints, as a wrapper).
    (
        "popup_panel.rs",
        include_str!("../../../openapp-widgets/src/popup_panel.rs"),
    ),
    // w5-143 — `window_overlay.rs` (the width rule for overlays that anchor to the window).
    (
        "window_overlay.rs",
        include_str!("../../../openapp-widgets/src/window_overlay.rs"),
    ),
    (
        "toast.rs",
        include_str!("../../../openapp-widgets/src/toast.rs"),
    ),
    (
        "toolbar.rs",
        include_str!("../../../openapp-widgets/src/toolbar.rs"),
    ),
    (
        "tree/mod.rs",
        include_str!("../../../openapp-widgets/src/tree/mod.rs"),
    ),
    (
        "tree/model.rs",
        include_str!("../../../openapp-widgets/src/tree/model.rs"),
    ),
    (
        "tree/widget.rs",
        include_str!("../../../openapp-widgets/src/tree/widget.rs"),
    ),
    // openapp-net (Crate 23) added `url_image_loader.rs` (the URL→Image
    // fetch/decode registry).
    (
        "url_image_loader.rs",
        include_str!("../../../openapp-widgets/src/url_image_loader.rs"),
    ),
    (
        "about_dialog.rs",
        include_str!("../../../openapp-widgets/src/about_dialog.rs"),
    ),
    (
        "action_palette.rs",
        include_str!("../../../openapp-widgets/src/action_palette.rs"),
    ),
    (
        "calendar_view.rs",
        include_str!("../../../openapp-widgets/src/calendar_view.rs"),
    ),
    (
        "editor/selection.rs",
        include_str!("../../../openapp-widgets/src/editor/selection.rs"),
    ),
    (
        "editor/clipboard.rs",
        include_str!("../../../openapp-widgets/src/editor/clipboard.rs"),
    ),
    (
        "editor/caret_edit.rs",
        include_str!("../../../openapp-widgets/src/editor/caret_edit.rs"),
    ),
    (
        "editor/caret.rs",
        include_str!("../../../openapp-widgets/src/editor/caret.rs"),
    ),
    (
        "editor/probe.rs",
        include_str!("../../../openapp-widgets/src/editor/probe.rs"),
    ),
    (
        "editor/mod.rs",
        include_str!("../../../openapp-widgets/src/editor/mod.rs"),
    ),
    (
        "color_picker.rs",
        include_str!("../../../openapp-widgets/src/color_picker.rs"),
    ),
    (
        "column_view.rs",
        include_str!("../../../openapp-widgets/src/column_view.rs"),
    ),
    (
        "correction_menu.rs",
        include_str!("../../../openapp-widgets/src/correction_menu.rs"),
    ),
    (
        "custom_paint.rs",
        include_str!("../../../openapp-widgets/src/custom_paint.rs"),
    ),
    (
        "date_picker.rs",
        include_str!("../../../openapp-widgets/src/date_picker.rs"),
    ),
    (
        "date_time_picker.rs",
        include_str!("../../../openapp-widgets/src/date_time_picker.rs"),
    ),
    (
        "dial.rs",
        include_str!("../../../openapp-widgets/src/dial.rs"),
    ),
    (
        "dock/layout_tree.rs",
        include_str!("../../../openapp-widgets/src/dock/layout_tree.rs"),
    ),
    (
        "chart/mod.rs",
        include_str!("../../../openapp-widgets/src/chart/mod.rs"),
    ),
    (
        "chart/model.rs",
        include_str!("../../../openapp-widgets/src/chart/model.rs"),
    ),
    (
        "chart/ax.rs",
        include_str!("../../../openapp-widgets/src/chart/ax.rs"),
    ),
    (
        "chart/cartesian.rs",
        include_str!("../../../openapp-widgets/src/chart/cartesian.rs"),
    ),
    (
        "chart/data.rs",
        include_str!("../../../openapp-widgets/src/chart/data.rs"),
    ),
    (
        "chart/embed.rs",
        include_str!("../../../openapp-widgets/src/chart/embed.rs"),
    ),
    (
        "chart/interact.rs",
        include_str!("../../../openapp-widgets/src/chart/interact.rs"),
    ),
    (
        "chart/legend.rs",
        include_str!("../../../openapp-widgets/src/chart/legend.rs"),
    ),
    (
        "chart/palette.rs",
        include_str!("../../../openapp-widgets/src/chart/palette.rs"),
    ),
    (
        "chart/pie.rs",
        include_str!("../../../openapp-widgets/src/chart/pie.rs"),
    ),
    (
        "chart/scale.rs",
        include_str!("../../../openapp-widgets/src/chart/scale.rs"),
    ),
    (
        "chart/scatter.rs",
        include_str!("../../../openapp-widgets/src/chart/scatter.rs"),
    ),
    (
        "chart/sparkline.rs",
        include_str!("../../../openapp-widgets/src/chart/sparkline.rs"),
    ),
    (
        "chart/states.rs",
        include_str!("../../../openapp-widgets/src/chart/states.rs"),
    ),
    (
        "chart/ticks.rs",
        include_str!("../../../openapp-widgets/src/chart/ticks.rs"),
    ),
    (
        "chart/trend.rs",
        include_str!("../../../openapp-widgets/src/chart/trend.rs"),
    ),
    (
        "chart/tween.rs",
        include_str!("../../../openapp-widgets/src/chart/tween.rs"),
    ),
    (
        "chart/widget.rs",
        include_str!("../../../openapp-widgets/src/chart/widget.rs"),
    ),
    (
        "dock/mod.rs",
        include_str!("../../../openapp-widgets/src/dock/mod.rs"),
    ),
    (
        "dock/persist.rs",
        include_str!("../../../openapp-widgets/src/dock/persist.rs"),
    ),
    (
        "dropdown.rs",
        include_str!("../../../openapp-widgets/src/dropdown.rs"),
    ),
    (
        "field_chrome.rs",
        include_str!("../../../openapp-widgets/src/field_chrome.rs"),
    ),
    (
        "field_paragraph_cache.rs",
        include_str!("../../../openapp-widgets/src/field_paragraph_cache.rs"),
    ),
    (
        "font_picker.rs",
        include_str!("../../../openapp-widgets/src/font_picker.rs"),
    ),
    (
        "form.rs",
        include_str!("../../../openapp-widgets/src/form.rs"),
    ),
    (
        "glyph_icon.rs",
        include_str!("../../../openapp-widgets/src/glyph_icon.rs"),
    ),
    (
        "group_box.rs",
        include_str!("../../../openapp-widgets/src/group_box.rs"),
    ),
    (
        "icon.rs",
        include_str!("../../../openapp-widgets/src/icon.rs"),
    ),
    (
        "inline_file_picker.rs",
        include_str!("../../../openapp-widgets/src/inline_file_picker.rs"),
    ),
    (
        "lcd_display.rs",
        include_str!("../../../openapp-widgets/src/lcd_display.rs"),
    ),
    (
        "list_view.rs",
        include_str!("../../../openapp-widgets/src/list_view.rs"),
    ),
    (
        "notification_banner.rs",
        include_str!("../../../openapp-widgets/src/notification_banner.rs"),
    ),
    (
        "range_slider.rs",
        include_str!("../../../openapp-widgets/src/range_slider.rs"),
    ),
    (
        "rich_text_area.rs",
        include_str!("../../../openapp-widgets/src/rich_text_area.rs"),
    ),
    (
        "rich_text_field.rs",
        include_str!("../../../openapp-widgets/src/rich_text_field.rs"),
    ),
    (
        "selection_paint.rs",
        include_str!("../../../openapp-widgets/src/selection_paint.rs"),
    ),
    (
        "splash.rs",
        include_str!("../../../openapp-widgets/src/splash.rs"),
    ),
    (
        "splitter.rs",
        include_str!("../../../openapp-widgets/src/splitter.rs"),
    ),
    // Launch-widgets heat Phase 0 — the three new widget files, enrolled up front.
    (
        "alert.rs",
        include_str!("../../../openapp-widgets/src/alert.rs"),
    ),
    (
        "popover.rs",
        include_str!("../../../openapp-widgets/src/popover.rs"),
    ),
    (
        "search_field.rs",
        include_str!("../../../openapp-widgets/src/search_field.rs"),
    ),
    (
        "squiggle.rs",
        include_str!("../../../openapp-widgets/src/squiggle.rs"),
    ),
    (
        "stack.rs",
        include_str!("../../../openapp-widgets/src/stack.rs"),
    ),
    (
        "sticky.rs",
        include_str!("../../../openapp-widgets/src/sticky.rs"),
    ),
    (
        "tab_panel.rs",
        include_str!("../../../openapp-widgets/src/tab_panel.rs"),
    ),
    (
        "table_view.rs",
        include_str!("../../../openapp-widgets/src/table_view.rs"),
    ),
    (
        "time_picker.rs",
        include_str!("../../../openapp-widgets/src/time_picker.rs"),
    ),
    (
        "tooltip.rs",
        include_str!("../../../openapp-widgets/src/tooltip.rs"),
    ),
    (
        "virtual_list/mod.rs",
        include_str!("../../../openapp-widgets/src/virtual_list/mod.rs"),
    ),
    (
        "virtual_list/widget.rs",
        include_str!("../../../openapp-widgets/src/virtual_list/widget.rs"),
    ),
    (
        "wizard.rs",
        include_str!("../../../openapp-widgets/src/wizard.rs"),
    ),
    // +2 (2026-07-13): bundled_i18n.rs (compiled-in widget catalog default,
    // 0af89f217) + surface_fallback.rs (opaque overlay-panel floor,
    // c015f949e) — both landed without enrollment; the bijection guard
    // caught them. Neither declares Cell/RefCell state (pure fn helpers).
    (
        "bundled_i18n.rs",
        include_str!("../../../openapp-widgets/src/bundled_i18n.rs"),
    ),
    (
        "surface_fallback.rs",
        include_str!("../../../openapp-widgets/src/surface_fallback.rs"),
    ),
    // +1 (2026-07-27): memo_eq_impls.rs (the signals-v2 memo-equality tier's
    // declarations for this crate's public value types, c9774c9c5) — landed
    // without enrollment; the bijection guard caught it. Declares no
    // Cell/RefCell state: the file is trait impls + declaration-macro
    // invocations over already-owned value types, so nothing joins the
    // ALLOWLIST.
    (
        "memo_eq_impls.rs",
        include_str!("../../../openapp-widgets/src/memo_eq_impls.rs"),
    ),
    // +3 (Phase 7.7 Wave 4): the GR3/GR6 grid-substrate widget sources landed
    // (grid_cell_editor.rs = the in-cell editor mount/host, GR3; grid_view.rs =
    // the DocTable-tier grid render helper, GR3; sheet_view.rs = the 2D
    // virtualized SheetView, GR6) without bijection enrollment. sheet_view.rs
    // and grid_cell_editor.rs declare Cell/RefCell state (classified below —
    // grid_cell_editor.rs grew the V02-B2 in-cell editor's shared-selection
    // handle); grid_view.rs holds no interior-mutability fields.
    (
        "grid_cell_editor.rs",
        include_str!("../../../openapp-widgets/src/grid_cell_editor.rs"),
    ),
    // w6-05b3b: grid_view.rs retired (GridWidgetHost — widget cells mount
    // through SheetView::widget_cells); EXPECTED_MODULE_COUNT −1.
    (
        "sheet_view.rs",
        include_str!("../../../openapp-widgets/src/sheet_view.rs"),
    ),
    (
        "clipboard_transfer/tests.rs",
        include_str!("../../../openapp-widgets/src/clipboard_transfer/tests.rs"),
    ),
    (
        "editor/caret_edit/history_tests.rs",
        include_str!("../../../openapp-widgets/src/editor/caret_edit/history_tests.rs"),
    ),
    // Completed native document modules: include every source, including test
    // modules, so the exact disk bijection never depends on a scan exemption.
    (
        "editor/styled_selection.rs",
        include_str!("../../../openapp-widgets/src/editor/styled_selection.rs"),
    ),
    (
        "rich_doc_area/page_content.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/page_content.rs"),
    ),
    (
        "rich_doc_area/ax_publication.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/ax_publication.rs"),
    ),
    (
        "rich_doc_area/body_ax_committed.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/body_ax_committed.rs"),
    ),
    (
        "rich_doc_area/cell_ax.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_ax.rs"),
    ),
    (
        "rich_doc_area/cell_piece_object_query.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_piece_object_query.rs"),
    ),
    (
        "rich_doc_area/cell_piece_projection.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_piece_projection.rs"),
    ),
    (
        "rich_doc_area/cell_piece_query.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_piece_query.rs"),
    ),
    (
        "rich_doc_area/cell_row_projection.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cell_row_projection.rs"),
    ),
    (
        "rich_doc_area/content/cell_borders.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content/cell_borders.rs"),
    ),
    (
        "rich_doc_area/content/cell_objects.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content/cell_objects.rs"),
    ),
    (
        "rich_doc_area/content/cell_piece_paint.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content/cell_piece_paint.rs"),
    ),
    (
        "rich_doc_area/content/f9c_piece_native_controls.rs",
        include_str!(
            "../../../openapp-widgets/src/rich_doc_area/content/f9c_piece_native_controls.rs"
        ),
    ),
    (
        "rich_doc_area/content/f9c_piece_resource_originals.rs",
        include_str!(
            "../../../openapp-widgets/src/rich_doc_area/content/f9c_piece_resource_originals.rs"
        ),
    ),
    (
        "rich_doc_area/content/f9d_merged_snapshot_matrix.rs",
        include_str!(
            "../../../openapp-widgets/src/rich_doc_area/content/f9d_merged_snapshot_matrix.rs"
        ),
    ),
    (
        "rich_doc_area/content/f9e_alignment_native_controls.rs",
        include_str!(
            "../../../openapp-widgets/src/rich_doc_area/content/f9e_alignment_native_controls.rs"
        ),
    ),
    (
        "rich_doc_area/content/resources.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content/resources.rs"),
    ),
    (
        "rich_doc_area/content/span_borders.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content/span_borders.rs"),
    ),
    (
        "rich_doc_area/content_object_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/content_object_tests.rs"),
    ),
    (
        "rich_doc_area/cowriter_gap_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_gap_checks.rs"),
    ),
    (
        "rich_doc_area/addressed_find.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/addressed_find.rs"),
    ),
    (
        "rich_doc_area/cowriter_g261_g268_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_g261_g268_checks.rs"),
    ),
    (
        "rich_doc_area/embed_geometry.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/embed_geometry.rs"),
    ),
    (
        "rich_doc_area/cowriter_g242_g252_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_g242_g252_checks.rs"),
    ),
    (
        "rich_doc_area/cowriter_input_source_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_input_source_checks.rs"),
    ),
    (
        "rich_doc_area/embed_accessibility.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/embed_accessibility.rs"),
    ),
    (
        "rich_doc_area/input_read.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/input_read.rs"),
    ),
    (
        "rich_doc_area/cowriter_table_spacing_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/cowriter_table_spacing_checks.rs"),
    ),
    (
        "rich_doc_area/current_body_ax.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/current_body_ax.rs"),
    ),
    (
        "rich_doc_area/current_cell_geometry.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/current_cell_geometry.rs"),
    ),
    (
        "rich_doc_area/current_cell_native_identity.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/current_cell_native_identity.rs"),
    ),
    (
        "rich_doc_area/current_cell_overlay.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/current_cell_overlay.rs"),
    ),
    (
        "rich_doc_area/f6b_continuous_native_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f6b_continuous_native_tests.rs"),
    ),
    (
        "rich_doc_area/f9c_current_callback_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f9c_current_callback_tests.rs"),
    ),
    (
        "rich_doc_area/f9c_current_projection_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f9c_current_projection_tests.rs"),
    ),
    (
        "rich_doc_area/f9c_preparation_reentry_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f9c_preparation_reentry_tests.rs"),
    ),
    (
        "rich_doc_area/f9d_current_span_matrix.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f9d_current_span_matrix.rs"),
    ),
    (
        "rich_doc_area/f9d_partial_header_caret_originals.rs",
        include_str!(
            "../../../openapp-widgets/src/rich_doc_area/f9d_partial_header_caret_originals.rs"
        ),
    ),
    (
        "rich_doc_area/f9f_merged_spill_matrix.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/f9f_merged_spill_matrix.rs"),
    ),
    (
        "rich_doc_area/field_text.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/field_text.rs"),
    ),
    (
        "rich_doc_area/formatting.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/formatting.rs"),
    ),
    (
        "rich_doc_area/handle/field_tests.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/handle/field_tests.rs"),
    ),
    (
        "rich_doc_area/line_insertion.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/line_insertion.rs"),
    ),
    (
        "rich_doc_area/pdf_complex_fidelity_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_complex_fidelity_checks.rs"),
    ),
    (
        "rich_doc_area/pdf_export.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_export.rs"),
    ),
    (
        "rich_doc_area/pdf_fidelity_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_fidelity_checks.rs"),
    ),
    (
        "rich_doc_area/pdf_native_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_native_checks.rs"),
    ),
    (
        "rich_doc_area/pdf_table_rule_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_table_rule_checks.rs"),
    ),
    (
        "rich_doc_area/pdf_physical_scale_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_physical_scale_checks.rs"),
    ),
    (
        "rich_doc_area/pdf_unit_mapping_checks.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_unit_mapping_checks.rs"),
    ),
    (
        "rich_doc_area/style_commands.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/style_commands.rs"),
    ),
    (
        "rich_doc_area/preedit_cache.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/preedit_cache.rs"),
    ),
    (
        "rich_doc_area/preedit_cache_admission.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/preedit_cache_admission.rs"),
    ),
    (
        "rich_doc_area/preedit_resources.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/preedit_resources.rs"),
    ),
    (
        "rich_doc_area/preview.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/preview.rs"),
    ),
    (
        "rich_doc_area/history_checkpoint.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/history_checkpoint.rs"),
    ),
    (
        "rich_doc_area/preview/queue.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/preview/queue.rs"),
    ),
    (
        "rich_doc_area/style_commands/tables.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/style_commands/tables.rs"),
    ),
    (
        "rich_doc_area/reference_navigation.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/reference_navigation.rs"),
    ),
    (
        "rich_doc_area/link_targets.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/link_targets.rs"),
    ),
    (
        "rich_doc_area/prepared_table.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/prepared_table.rs"),
    ),
    (
        "rich_doc_area/region_editing.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/region_editing.rs"),
    ),
    (
        "rich_doc_area/region_geometry.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/region_geometry.rs"),
    ),
    (
        "rich_doc_area/region_pointer.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/region_pointer.rs"),
    ),
    (
        "rich_doc_area/region_source.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/region_source.rs"),
    ),
    (
        "rich_doc_area/table_ax.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/table_ax.rs"),
    ),
    (
        "rich_doc_area/table_sections.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/table_sections.rs"),
    ),
    (
        "rich_doc_area/tests/page_regions.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/tests/page_regions.rs"),
    ),
    (
        "rich_doc_area/transactions.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/transactions.rs"),
    ),
    (
        "menu_widget/menu_width.rs",
        include_str!("../../../openapp-widgets/src/menu_widget/menu_width.rs"),
    ),
    (
        "plain_text_editor.rs",
        include_str!("../../../openapp-widgets/src/plain_text_editor.rs"),
    ),
    (
        "sheet_borders.rs",
        include_str!("../../../openapp-widgets/src/sheet_borders.rs"),
    ),
    (
        "sheet_diagonals.rs",
        include_str!("../../../openapp-widgets/src/sheet_diagonals.rs"),
    ),
    (
        "sheet_view/range_navigation.rs",
        include_str!("../../../openapp-widgets/src/sheet_view/range_navigation.rs"),
    ),
    (
        "sheet_view/sheet_actions.rs",
        include_str!("../../../openapp-widgets/src/sheet_view/sheet_actions.rs"),
    ),
    (
        "sheet_view/sheet_context.rs",
        include_str!("../../../openapp-widgets/src/sheet_view/sheet_context.rs"),
    ),
    (
        "sheet_view/sheet_move.rs",
        include_str!("../../../openapp-widgets/src/sheet_view/sheet_move.rs"),
    ),
    (
        "sheet_view/sheet_overflow.rs",
        include_str!("../../../openapp-widgets/src/sheet_view/sheet_overflow.rs"),
    ),
    (
        "document_session.rs",
        include_str!("../../../openapp-widgets/src/document_session.rs"),
    ),
    (
        "item_move.rs",
        include_str!("../../../openapp-widgets/src/item_move.rs"),
    ),
    (
        "kanban_board/mod.rs",
        include_str!("../../../openapp-widgets/src/kanban_board/mod.rs"),
    ),
    (
        "kanban_board/model.rs",
        include_str!("../../../openapp-widgets/src/kanban_board/model.rs"),
    ),
    (
        "pivot_view.rs",
        include_str!("../../../openapp-widgets/src/pivot_view.rs"),
    ),
    (
        "schedule_model.rs",
        include_str!("../../../openapp-widgets/src/schedule_model.rs"),
    ),
    (
        "scheduler_view/mod.rs",
        include_str!("../../../openapp-widgets/src/scheduler_view/mod.rs"),
    ),
    (
        "scheduler_view/editor.rs",
        include_str!("../../../openapp-widgets/src/scheduler_view/editor.rs"),
    ),
    (
        "scheduler_view/surface.rs",
        include_str!("../../../openapp-widgets/src/scheduler_view/surface.rs"),
    ),
    (
        "token_field.rs",
        include_str!("../../../openapp-widgets/src/token_field.rs"),
    ),
    (
        "collection_heights.rs",
        include_str!("../../../openapp-widgets/src/collection_heights.rs"),
    ),
    (
        "collection_layout.rs",
        include_str!("../../../openapp-widgets/src/collection_layout.rs"),
    ),
    (
        "collection_view.rs",
        include_str!("../../../openapp-widgets/src/collection_view.rs"),
    ),
    (
        "infinite_scroll.rs",
        include_str!("../../../openapp-widgets/src/infinite_scroll.rs"),
    ),
    (
        "paged_collection.rs",
        include_str!("../../../openapp-widgets/src/paged_collection.rs"),
    ),
    // PR #218 widget buildout: the canvas editors (NodeGraph, TimelineView and their
    // shared canvas_editor/edge_scroll/scene_toolbar seams), DiffView, FilterBuilder,
    // PropertyInspector + form_support, PrintPreview, TreeGrid + tree/rows, table_source.
    (
        "canvas_editor.rs",
        include_str!("../../../openapp-widgets/src/canvas_editor.rs"),
    ),
    (
        "diff_view.rs",
        include_str!("../../../openapp-widgets/src/diff_view.rs"),
    ),
    (
        "edge_scroll.rs",
        include_str!("../../../openapp-widgets/src/edge_scroll.rs"),
    ),
    (
        "filter_builder.rs",
        include_str!("../../../openapp-widgets/src/filter_builder.rs"),
    ),
    (
        "form_support.rs",
        include_str!("../../../openapp-widgets/src/form_support.rs"),
    ),
    (
        "node_graph/mod.rs",
        include_str!("../../../openapp-widgets/src/node_graph/mod.rs"),
    ),
    (
        "node_graph/model.rs",
        include_str!("../../../openapp-widgets/src/node_graph/model.rs"),
    ),
    (
        "print_preview/mod.rs",
        include_str!("../../../openapp-widgets/src/print_preview/mod.rs"),
    ),
    (
        "print_preview/setup.rs",
        include_str!("../../../openapp-widgets/src/print_preview/setup.rs"),
    ),
    (
        "print_preview/view.rs",
        include_str!("../../../openapp-widgets/src/print_preview/view.rs"),
    ),
    (
        "property_inspector.rs",
        include_str!("../../../openapp-widgets/src/property_inspector.rs"),
    ),
    (
        "scene_toolbar.rs",
        include_str!("../../../openapp-widgets/src/scene_toolbar.rs"),
    ),
    (
        "table_source.rs",
        include_str!("../../../openapp-widgets/src/table_source.rs"),
    ),
    (
        "timeline_view/mod.rs",
        include_str!("../../../openapp-widgets/src/timeline_view/mod.rs"),
    ),
    (
        "timeline_view/model.rs",
        include_str!("../../../openapp-widgets/src/timeline_view/model.rs"),
    ),
    (
        "tree/rows.rs",
        include_str!("../../../openapp-widgets/src/tree/rows.rs"),
    ),
    (
        "tree_grid.rs",
        include_str!("../../../openapp-widgets/src/tree_grid.rs"),
    ),
    // PR #228: retained content status strip; no Cell/RefCell fields.
    (
        "content_panel.rs",
        include_str!("../../../openapp-widgets/src/content_panel.rs"),
    ),
    // PR #228: read-only validation presentation; no Cell/RefCell fields.
    (
        "form_validation.rs",
        include_str!("../../../openapp-widgets/src/form_validation.rs"),
    ),
    // PR #228: RichDocument lifetime adapter; its shared history is classified below.
    (
        "rich_doc_area/document.rs",
        include_str!("../../../openapp-widgets/src/rich_doc_area/document.rs"),
    ),
    // PR #230: nonvisual live-region announcement; no Cell/RefCell fields.
    (
        "announcement.rs",
        include_str!("../../../openapp-widgets/src/announcement.rs"),
    ),
    // PR #230: composite keyboard memory; its remembered index is classified below.
    (
        "roving_focus.rs",
        include_str!("../../../openapp-widgets/src/roving_focus.rs"),
    ),
    // PR #230: numeric parse/format strategy; no Cell/RefCell fields.
    (
        "number/input_policy.rs",
        include_str!("../../../openapp-widgets/src/number/input_policy.rs"),
    ),
];

/// The expected widget-source module count — a SECONDARY cross-check on top
/// of the primary runtime read_dir bijection
/// (`modules_table_is_an_exact_bijection_with_disk` below). Pins coverage: if
/// a new source file is added to `crates/openapp-widgets/src` and NOT added
/// to `MODULES` above, both this count guard AND the runtime bijection make
/// the omission loud rather than letting the sweep silently skip it. (Update
/// both together, deliberately.)
///
/// 51 as of Phase 4.6 (basic-controls / progress widget family): the prior
/// 45 plus the six new control modules — `checkbox.rs`, `orientation.rs`,
/// `progress.rs`, `radio.rs`, `slider.rs`, `switch.rs`.
///
/// 53 as of Phase 4.10 (Entry 14 production Grid widget): the prior 51 plus
/// `grid.rs` + `grid_helper.rs` (the new col/row placement Grid widget and its
/// runtime helper) enrolled into the one-state paint-cell-state sweep.
// +4 (2026-07-12): labeled.rs (a11y Card C), menu_button.rs (popup-arena
// migration), theme_scope.rs (with_theme C6/C7), url_image_loader.rs
// (openapp-net) — the bijection guard caught all four missing at once.
// +2 (2026-07-13): bundled_i18n.rs + surface_fallback.rs (see the table's
// tail comment) — again caught by the bijection guard post-land.
// +1 (2026-07-21): reorderable_column.rs (P2 drag-to-reorder list) — enrolled
// with its two `Rc<Cell<…>>` fields (self_id id-sink + row_height builder
// config) classified `Handle`; caught by the bijection guard post-land.
// 106 = 105 + preedit_underline.rs (IME-rework composition underline overlay).
// 107 = 106 + rich_doc_area.rs (document-tier editor, the rich-doc scaffold).
// 110 = 109 + memo_eq_impls.rs (signals-v2 memo-equality declarations; see the
// table's tail comment) — again caught by the bijection guard post-land.
// 113 = 110 + grid_cell_editor.rs + grid_view.rs + sheet_view.rs (Phase 7.7
// Wave 4 grid substrate: GR3 in-cell editor host + DocTable grid render helper,
// GR6 2D SheetView) — the three landed unenrolled and the bijection guard
// caught them; only sheet_view.rs declares Cell/RefCell state (classified).
// (Merged with the signals-v2 branch: both sides' additions are enrolled.)
// 115 = 114 + spell_runner.rs (the async spell-pass driver the spellcheck-
// reachable wave landed) — caught by the bijection guard post-land; its cells
// are the documented paired-band-damage / coalescer bookkeeping (classified).
// 116 = 115 + menu_chrome.rs (GAPS G83 — the menu family's shared TYPE +
// CHROME resolution point, read by menu_widget / menu_bar / command_palette).
// It declares NO Cell/RefCell state: `MenuRowStyle` / `MenuPanelStyle` are
// plain value structs resolved fresh per paint from `PaintCtx`, so it
// contributes no rows to the BENIGN allowlist below — the sweep scans it and
// finds nothing to classify, which is the point of enrolling it.
// Composite ownership removes inline_buf.rs and grid_helper.rs. The shared
// owner lives in openapp-widget. Editor seams, tree navigation, numeric
// helpers, menu_bar_group and typography are enrolled below; shared surface chrome lives in openapp-widget.
// 123 → 122: `line_height_hint.rs` folded into `Styled::line_height` (styled.rs).
// 122 → 121: `orientation.rs` moved to `openapp-geo` (hairline-parts: the shared
// rule geometry beside `HairlineStyle` names the axis a rule runs along).
// 121 → 122: `glyph_icon.rs` (glyph-icons: the one helper that draws a symbol as a template Icon).
// 122 → 123: `split_view.rs` (SplitView moved out of `sidebar.rs` into its own file).
// Family 3: +1 `field_chrome.rs` (the shared field-box chrome; no fields).
// w5-24: +1 `row_keys.rs` (a collection's rows as selection keys; no fields).
// w3-38: +1 `popup_panel.rs` (the popup panel wrapper; no Cell/RefCell fields).
// w6-04a2a: `caret_edit.rs` moved to `editor/caret_edit.rs`; +1 `editor/mod.rs`
// (the editor substrate's module root; no fields), +1 `editor/caret.rs` (the one
// caret view; no Cell/RefCell fields).
// w6-04a2c: +1 `editor/probe.rs` (the editors' one __test-support caret door; no
// fields).
// PR #218: +17 (canvas_editor, diff_view, edge_scroll, filter_builder, form_support,
// node_graph/{mod,model}, print_preview/{mod,setup,view}, property_inspector,
// scene_toolbar, table_source, timeline_view/{mod,model}, tree/rows, tree_grid).
// Reconciled module count is measured from the exact include/disk bijection below.
// PR #225: +10 modules; the extracted session owns no additional paint cells.
// PR #228: +3 (content_panel, form_validation, rich_doc_area/document); only
// RichDocument's shared DocHistory is a Cell/RefCell field (classified TextModel).
// PR #230: +3 (announcement, roving_focus, number/input_policy); only RovingFocus's
// remembered member index is a Cell field (classified PairedOneState like toolbar's).
// +1 `modal_card.rs` (the card layout the dialogs share; no fields).
const EXPECTED_MODULE_COUNT: usize = 317;

/// Benign classification of an enumerated `Cell`/`RefCell` field.
///
/// Each variant is a documented reason the field is NOT a one-state GAP.
/// The rubric (INDEX §Survey result): a field is benign iff it is NOT
/// (paint_affecting ∧ mutated_on_event ∧ ¬reaches_one_state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Benign {
    /// A private detached export's fresh loop ordinal and checked paint
    /// result. No event/later-frame owner exists; each ordinal explicitly
    /// invokes its one native paint producer and immediately checks success.
    /// Guarded by pdf_page_is_synchronous_export_program below.
    SynchronousExport,
    /// Last value published to external IO, used only to deduplicate outbound
    /// writes. Paint/layout/accessibility never read it; the underlying model
    /// and selection remain reactive. This cell does not govern UI state.
    ExternalPublication,
    /// Layout / paint / decode cache: written from `layout` / `paint` /
    /// a decode backfill, re-derived from already-reactive inputs (a
    /// `Signal` source the paint body subscribes to). Not an *event*
    /// source — the repaint is carried by the upstream `Signal`.
    Cache,
    /// Callback / handle / config / registry: holds a closure, a child
    /// widget/popup instance, an id, options, or accessibility metadata.
    /// Not paint-state in the one-state sense.
    Handle,
    /// Paired one-state: the field IS mutated on an event, but the
    /// paint-relevant repaint is carried by a sibling `Signal::set` /
    /// `mark_pending_paint` on the same event (so it reaches the
    /// one-state channel). e.g. scroll drag-state (paired with
    /// `rearm_scrollbar` + `set_offset_y` Signals), Tree `model`
    /// reorder (paired with `mark_pending_paint`, P4.5.2).
    PairedOneState,
    /// Text-model interior mutability already-one-state per Phase 4.2:
    /// the editable model / caret / token / registration cells. Keystroke
    /// mutations route through the text/caret registries whose own signal
    /// path schedules the repaint; the `RefCell`/`Cell` here is the
    /// shared-ownership / id plumbing, not a paint-trigger.
    TextModel,
    /// `Animated<T>` handle: drives its own animation-frame scheduling
    /// (the animation registry requests frames); not a one-state paint
    /// trigger.
    Animation,
    /// One-shot build/init flag or transition-bookkeeping scratch read
    /// only to *decide* whether to do work; the actual paint-relevant
    /// change it gates is itself carried by a `Signal` / layout pass.
    InitFlag,
    /// Inside `#[cfg(test)]` or `#[cfg(any(test, feature = "__test-support"))]`
    /// — a fixture/mock or test-only work observation, not production state.
    TestFixture,
}

/// The exhaustive allowlist: `(module, field_name) -> Benign`.
///
/// Every `Cell`/`RefCell` *field declaration* parsed from `MODULES` MUST
/// match a row here. A field that does not match is treated as an
/// unclassified candidate GAP and fails the sweep, forcing a contributor
/// to run it through the rubric and (if benign) record it here.
///
/// NOTE: the FindBar P4.5.1 GAP fields (`query`, `matches`,
/// `current_index`, `replace_mode`, `replace_text`) are deliberately
/// ABSENT — they are now `openapp_signals::Signal<T>`, not `Cell`/`RefCell`
/// (proven positively by `findbar_gap_fields_are_no_longer_cell_or_refcell`
/// below). If a future edit reverted any of them to `Cell`/`RefCell`, the
/// parse would surface an unclassified field and this sweep would fail.
const ALLOWLIST: &[(&str, &str, Benign)] = &[
    (
        "adjustment_gesture.rs",
        "drag_target",
        Benign::PairedOneState,
    ), // Shared drag ownership only: pointer updates call the receiving control's reactive value writer; release/cancel never writes a painted value. Replaces the four removed control-local drag cells.
    ("editor/reveal.rs", "key", Benign::Cache), // Borrow of the area's existing reveal-key cache; gates publication through follow/extent Signals and the one ScrollController, never painted directly.
    ("editor/reveal.rs", "pressed", Benign::InitFlag), // Borrow of existing one-shot press suppression; clears/arms the reactive follow Signal, never an independent paint source.
    ("rich_doc_area/gestures.rs", "live", Benign::Handle), // Terminal foreign-chrome callback lease, disarmed before finish/cancel; no painter reads it, and source/repaint remain in native transactions.
    ("rich_doc_area/input_read.rs", "snapshot", Benign::Handle), // Read token owns one immutable historical result; native completion writes it before the existing reactive status Signal publishes Ready. No paint/layout reader, source mutation, or second revision clock. Body/cell/region cancellation, settlement, historical snapshot and Undo/Redo native controls exercise this path.
    ("sheet_view.rs", "cell_action_regions", Benign::Handle), // Owner-bound PopupRegion attachment registry. Geometry preparation refreshes each requested cell's projection from GeometryBounds; no entry is painted as UI state.
    ("sheet_view.rs", "editor_field", Benign::TextModel), // Canonical TextField/TextArea handle published during editor registration. The same write increments editor_field_version; editing and text remain in GridEditController and the existing native editor.
    ("sheet_view.rs", "field", Benign::TextModel), // SheetEditSession shares that same registered editor handle, not a second buffer. field_version and controller editing signals provide observation/lifetime; handle storage itself is not painted.
    ("sheet_view.rs", "edit_seed", Benign::Cache), // The cell source an Enter/F2 edit started from, written when the edit begins and read only by the commit to skip an unchanged write. Never paint-read; the live text is the edit's buffer Signal.
    ("sheet_view.rs", "edit_selection", Benign::Handle), // The sheet's own selection binding, shared with the listener that keeps a live edit on its cell. Written when an edit begins, beside edit_seed; the listener moves the selection through the binding's signal, which carries the repaint. Never paint-read.
    ("sheet_view.rs", "source", Benign::Cache), // SheetEditSession's shared handle on that same edit_seed; same commit-only read.
    ("grid_cell_editor.rs", "source", Benign::Cache), // The mounted cell editor's shared handle on the sheet's edit_seed; same commit-only read.
    ("sheet_view.rs", "header_measure_cache", Benign::Cache), // Native header metrics keyed by resolved typography, row extent and locale. Both sheet/chrome readers derive it from those existing inputs; events never use it as an appearance source.
    ("sheet_view.rs", "answered", Benign::Cache), // The host's presentation answers for the paint that is running: filled and read only inside that paint, emptied when it ends. No event writes it and no later paint reads it.
    ("sheet_view.rs", "painting", Benign::Cache), // Whether a paint is running, set and cleared by that paint's own guard: it only says whether `answered` may be used.
    ("sheet_view.rs", "paint_placement", Benign::Cache), // The sheet's own bounds and direction for the paint that is running: read once (tracked) when that paint starts, emptied by that paint's guard. No event writes it and no later paint reads it.
    ("sheet_view.rs", "paint_merged", Benign::Cache), // Whether the model has any merged cell, for the paint that is running: set beside `paint_placement` from the model's tracked spans and emptied by the same guard; absent means "may merge".
    ("sheet_view.rs", "measure_context", Benign::Cache), // Last-painted cascade/direction/padding snapshot for the documented measurement handle. Refreshed by paint from current resolved inputs; no event mutates it or derives repaint from it.
    ("sheet_view.rs", "move_commit", Benign::Handle), // Frozen app commit closure for an in-flight move. Only reactive move_drag drives the preview; cancellation/release clear that signal and take the callback, never paint-read this handle.
    ("sheet_view.rs", "resize_bases", Benign::Cache), // Prior model resize metadata used only to reconcile axis overrides. Visible extents remain in the existing reactive axes/model notifications; this scratch map is not paint-read.
    (
        "rich_doc_area/pdf_export.rs",
        "page",
        Benign::SynchronousExport,
    ), // Fresh ordinal set only by encode_pdf before the synchronous detached paint; no UI event writer.
    (
        "rich_doc_area/pdf_export.rs",
        "painted",
        Benign::SynchronousExport,
    ), // Fresh/reset false per ordinal; actual native bool producer then typed RenderFailed readback, never a wake/repaint clock.
    // Mounted pointer-only physical copy hint, never source/model/history.
    // All writers call finish_table_occurrence: it refreshes the shared views
    // and raises ctx.damage_rect. Runtime completion resolves focus first,
    // then drain_content_damage marks AX and this window's caret_needs_redraw,
    // including when unchanged semantic selection leaves Signal caches equal.
    (
        "rich_doc_area.rs",
        "table_occurrence",
        Benign::PairedOneState,
    ),
    ("editor/preedit.rs", "state", Benign::PairedOneState), // One shared off-model composition owner; accepted update/finish/cancel flows publish native IME damage and repaint through the shared bridge, rather than a second widget-local composition holder.
    (
        "rich_doc_area/preedit_cache_admission.rs",
        "cache",
        Benign::Cache,
    ), // Temporary admission capability into the SAME derived native-preedit cache; Busy/Unavailable prevent reentry, never publish paint state or a second prepared owner. Existing producer rejection/recursion and original native preedit witnesses cover this gate.
    ("rich_doc_area/preview.rs", "expected", Benign::Handle), // Preview token's value-only validation checkpoint: actual model/session/history remain their existing owners. Updates publish only via checked native transaction plus commit; checkpoint comparison cannot paint.
    (
        "rich_doc_area/preview.rs",
        "cancel_expected",
        Benign::Handle,
    ), // Strict Drop/navigation validation checkpoint only; paint never reads it. Guarded restoration uses existing model publication plus reactive session, selection/caret signals and repaint. Native stale/borrow/IME/caret/Drop/Undo witnesses cover the actual owner path.
    ("rich_doc_area/preview.rs", "restoration", Benign::Handle), // Exact cancellation checkpoint retained by the same token and weak cancel hook. Explicit review adjusts a valid destination only; actual restoration goes through native model publication and the existing reactive session/repaint. Native review/stale/borrowed/IME/Drop witnesses must pass.
    (
        "rich_doc_area/session.rs",
        "last_story_block",
        Benign::Cache,
    ), // Disposable table-index hint derived while resolving the stable session, used only to choose a body fallback after deletion; canonical selection/session remains the Signal<State>.
    ("rich_doc_area.rs", "ax_published_cell_runs", Benign::Handle), // Last-published accessibility run mapping for inverse AT endpoints; publication metadata, never an event-time paint source.
    ("rich_doc_area.rs", "gesture", Benign::Handle), // One routing and lazy-history carrier for pointer ownership; paint never reads it. Accepted text steps write canonical session, resize steps commit model edits, and app chrome owns its own reactive visuals.
    ("rich_doc_area.rs", "page_radius", Benign::Cache), // Prepared geometry cache derived from SurfaceStyle/theme during prepare_geometry; those reactive inputs own invalidation and both paint/picking consume the prepared radius.
    (
        "rich_doc_area/content_tests.rs",
        "calls",
        Benign::TestFixture,
    ), // Detached cfg(test) renderer invocation counter only.
    (
        "rich_doc_area/content_tests.rs",
        "result",
        Benign::TestFixture,
    ), // Detached cfg(test) raster probe result only.
    // U4-5/U4-8: menu-open policy and callback/subscription ownership, never
    // painted state. Selection invokes the owner's existing reactive edit path;
    // begin_menu releases stale operations and the weak router retains no host.
    ("context_menu.rs", "choice", Benign::Handle),
    ("context_menu.rs", "runs", Benign::Handle),
    ("context_menu.rs", "run_subscription", Benign::Handle),
    // U4-9: weak mounted viewport observations; actual offsets are Signals in
    // ScrollController. The queued reveal is consumed by prepare_geometry into
    // MountedNode::reveal_content, which owns offset/layout wake publication.
    ("column_view.rs", "viewports", Benign::Handle),
    ("column_view.rs", "pending_reveal", Benign::InitFlag),
    // U4-6 A: only the adopted child identity, written by register/forget.
    // PopupWhen/Runtime own live popup state; owner presses write is_open Signal.
    ("owner_popup.rs", "host", Benign::Handle),
    ("code_area.rs", "pressed_caret", Benign::InitFlag), // same one-shot press suppression as the areas.
    ("code_area.rs", "vertical_goal", Benign::Cache), // Where the last vertical caret move landed and the x it aimed at. Only the next vertical move reads it; the caret Signal carries the repaint.
    ("field_paragraph_cache.rs", "vertical_goal", Benign::Cache), // The same column memory for the text and rich-text areas.
    ("rich_doc_area/session.rs", "vertical_goal", Benign::Cache), // The same column memory for the document editor; its session carries the caret and the repaint.
    ("rich_doc_area.rs", "pressed_caret", Benign::InitFlag),
    ("text_field.rs", "pressed_caret", Benign::Handle),
    ("rich_text_field.rs", "pressed_caret", Benign::Handle),
    ("text_field.rs", "mounted", Benign::Handle),
    ("rich_text_field.rs", "mounted", Benign::Handle),
    ("text_area.rs", "mounted", Benign::Handle),
    ("rich_text_area.rs", "mounted", Benign::Handle),
    ("code_area.rs", "spell_rows", Benign::Cache),
    // Permission source handles publish reactive values through the mounted observer.
    ("editor/mod.rs", "read_only", Benign::Handle),
    ("editor/mod.rs", "max_utf8_bytes", Benign::Handle), // Builder-only input admission configuration; paint never reads it. Refusals publish through the existing reactive channel.
    ("editor/mod.rs", "disabled", Benign::Handle), // U4-4: replaceable MaybeSignal source handle; attach_mounted subscribes once and forwards real paint/AX damage, no event-mutated paint truth.
    ("editor/mod.rs", "observer", Benign::Handle), // U4-4: retained root EffectHandle for mounted permission subscriptions; lifetime bookkeeping, never paint state.
    ("editor/mod.rs", "repaint", Benign::Handle),
    ("editor/mod.rs", "document_view", Benign::Handle),
    ("code_area.rs", "document_view", Benign::Handle),
    ("rich_doc_area.rs", "document_view", Benign::Handle),
    ("code_area.rs", "editor_repaint", Benign::Handle),
    ("code_area.rs", "own_decorations", Benign::PairedOneState), // the decorations Signal's value as this editor's own remap last wrote it; paint reads the Signal, never this, and the watch effect repaints for any other value.
    ("rich_doc_area.rs", "editor_repaint", Benign::Handle),
    (
        "rich_doc_area.rs",
        "explicit_reveal",
        Benign::PairedOneState,
    ), // Bounded view request paired with the existing native session/cache publication and editor::caret::repaint in navigate_selection. Preparation consumes/cancels it through the existing caret-follow/reveal geometry channel; set_caret and explicit scroll supersede it through those same owners. It never supplies an independent paint clock.
    ("number/mod.rs", "display_handle", Benign::Handle),
    ("editor/clipboard.rs", "values", Benign::TestFixture), // cfg(test) HistoryWriter's real cell store; never production paint state.
    ("editor/clipboard.rs", "history", Benign::TestFixture), // cfg(test) HistoryWriter's undo snapshots, pinned by one actual rollback.
    ("editor/clipboard.rs", "inside", Benign::TestFixture), // cfg(test) HistoryWriter's bracket state, not a widget property.
    ("reorderable_column.rs", "repaint", Benign::Handle), // W7-16: weak receiving-node/window RepaintHandle, bound at mount; carries requests, never paint state.
    // Linux PRIMARY publication cache: only deduplicates outbound clipboard
    // writes. Paint/layout/accessibility never read these cells; selection and
    // caret rendering continue to read the existing one-state text model.
    (
        "text_field.rs",
        "primary_selection",
        Benign::ExternalPublication,
    ),
    (
        "text_area.rs",
        "primary_selection",
        Benign::ExternalPublication,
    ),
    (
        "rich_text_field.rs",
        "primary_selection",
        Benign::ExternalPublication,
    ),
    (
        "rich_text_area.rs",
        "primary_selection",
        Benign::ExternalPublication,
    ),
    // Rc<RefCell<EmbedRendererRegistry>>: the same registered renderer handle
    // as RichDocArea::embeds, cloned into the fragment; no independent paint state.
    // w6-01b work instrumentation and closed export replay outcome.
    ("breadcrumb.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("chip/group.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("combobox.rs", "viewport_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "disclosure_group.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    ("number/mod.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("radio.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "segmented_control/mod.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    ("rich_doc_area.rs", "result", Benign::Cache), // Fresh synchronous export outcome, written only by actual PageReplay::paint and read once after destination.paint; pinned by page_replay_result_is_only_a_synchronous_local_export_outcome.
    ("slider.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("text.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("text.rs", "paragraph_builds", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "calendar_view.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "color_picker.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "date_time_picker.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    ("dial.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("dropdown.rs", "viewport_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "notification_banner.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "range_slider.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    ("tab_panel.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    ("table_view.rs", "geometry_evaluations", Benign::TestFixture), // cfg(test/__test-support) work observation; no production geometric value.
    (
        "time_picker.rs",
        "geometry_evaluations",
        Benign::TestFixture,
    ), // cfg(test/__test-support) work observation; no production geometric value.
    // Card w3-03: a mount-time handle to the node's pseudo-state SIGNAL (the
    // arena's `pseudo_state_source`). Written once per mount, never on an
    // event; the bit changes arrive through the signal itself, which the
    // layout read subscribes to (a flip re-measures the box).
    ("text_field.rs", "node_states", Benign::Handle),
    ("text_area.rs", "node_states", Benign::Handle),
    // Family 3 — the same mount-time handle, read in PAINT: the runtime marks
    // nothing dirty when FOCUS_WITHIN flips, so the paint read subscribes to
    // the source and the flip repaints the composite's ring.
    ("number/mod.rs", "node_states", Benign::Handle),
    ("combobox.rs", "node_states", Benign::Handle),
    ("dropdown.rs", "node_states", Benign::Handle),
    ("date_picker.rs", "node_states", Benign::Handle),
    ("color_picker.rs", "node_states", Benign::Handle),
    // Builder configuration retains live handles; only the underlying signals
    // change after mounting, so the RefCell is not an event-time paint source.
    ("typography.rs", "source", Benign::Handle),
    ("typography.rs", "label_paragraph", Benign::Cache), // Shared signature-keyed label paragraph; callers subscribe to text and style before resolving it.
    ("dialog.rs", "title_style", Benign::Handle),
    ("form_dialog.rs", "title_style", Benign::Handle),
    // Builder config read by the Apply body at Apply time; never painted.
    ("form_dialog.rs", "reset_on_apply", Benign::Handle),
    // Resolved before placement/shaping; used to invalidate derived geometry.
    ("code_area.rs", "measured_font", Benign::Cache),
    // Uniform row pitch derived in preparation; wheel/reveal share this value.
    ("column_view.rs", "prepared_row_height", Benign::Cache),
    ("find_bar.rs", "typography_cascade", Benign::Cache),
    // The line-based scanner also sees the two field-constructor `cascade`
    // parameters. Both clone typography_cascade, resolved before child layout;
    // neither is separate event-mutated state. Font overrides live in Signals.
    // w3-04: the pane shadow as last PAINTED (the `elevation.floating` token of
    // the painting theme) — written by paint, read only by the theme-less
    // `overlay_paint_overflow` damage hook; the repaint rides the theme.
    ("find_bar.rs", "pane_shadow", Benign::Cache),
    // w3-04: the picked row's lift as last PAINTED (`elevation.drag`) — written
    // by the slot's paint, read only by its `paint_overflow` / `ink_overflow`;
    // the repaint rides the `picked` Signal the paint subscribes to.
    ("reorderable_column.rs", "lift", Benign::Cache),
    ("tree/widget.rs", "prepared_row_height", Benign::Cache),
    // Card `w3-24` — the row pitch (the row type × the density) resolved from
    // the covering cascade in layout / geometry preparation and read back by
    // paint, hit and keys; re-derived every pass, never event-mutated state.
    // `explicit` is the builder's `row_height`, written once before mount.
    (
        "virtual_list/widget.rs",
        "prepared_row_height",
        Benign::Cache,
    ),
    // Card `w5-206` — the fill-width diagnostic's once-per-state latch: it only
    // deduplicates an outbound debug trace event; paint, layout and
    // accessibility never read it.
    (
        "virtual_list/widget.rs",
        "warned",
        Benign::ExternalPublication,
    ),
    ("command_palette.rs", "row_pitch", Benign::Cache),
    ("reorderable_column.rs", "prepared", Benign::Cache),
    ("reorderable_column.rs", "explicit", Benign::Handle),
    ("tree/widget.rs", "prepared_disclosure_width", Benign::Cache),
    // Card `padding-defaults` — a declared spacing-token gap resolved from the
    // covering cascade's ramp in `layout_style_resolved` for the cascade-less
    // taffy contribution. Re-derived every pass; never event-mutated state.
    ("flex_config.rs", "resolved_gap", Benign::Cache), // Row/Column share this cascade-resolved layout cache; it is not event-owned state.
    ("grid.rs", "resolved_gaps", Benign::Cache),
    // Card `padding-defaults` — spacing resolved from the covering cascade's
    // ramp by the cascade-aware hooks (`layout_style_resolved`, layout,
    // measurement, geometry preparation, paint) for the cascade-less readers
    // (taffy contribution, structural placement, hit-test mapping, event and
    // caret resolvers). Re-derived every pass; never event-mutated state.
    ("tree/widget.rs", "prepared_indent", Benign::Cache),
    // w6-05a: the visible rows (expanded-path preorder), re-derived from the
    // model and the `expanded_ids` Signal paint subscribes to — rebuilt when
    // either changed, never on a pointer event; and its __test-support walk
    // counter (never read by paint).
    ("tree/widget.rs", "rows", Benign::Cache),
    ("tree/widget.rs", "rows_builds", Benign::Handle),
    ("code_area.rs", "pad_x", Benign::Cache),
    // w6-04a2b (G3): the theme's `caret_width`, stamped by `prepare_geometry`
    // from `ctx.app_theme` and read by the caret stamp in the same preparation
    // (a theme change re-runs preparation; the field never drives a repaint).
    ("code_area.rs", "caret_width", Benign::Cache),
    ("rich_doc_area.rs", "caret_width", Benign::Cache),
    ("dialog.rs", "content_padding", Benign::Cache),
    ("about_dialog.rs", "content_padding", Benign::Cache),
    ("alert.rs", "answered", Benign::PairedOneState), // launch lane B: Rc<Cell<bool>> — this opening of a confirm has answered; set by an answer button's click beside `open.set(false)` (the Signal that closes it) or by the close-edge effect, cleared when `open` rises; never read by paint (the answer is an Event, not a look).
    ("group_box.rs", "stock_padding", Benign::Cache),
    ("rich_text_area.rs", "stock_padding", Benign::Cache),
    ("rich_text_field.rs", "stock_padding", Benign::Cache),
    ("toolbar.rs", "gap", Benign::Cache),
    ("form_dialog.rs", "wrapper_inset", Benign::Cache),
    ("wizard.rs", "footer_gap", Benign::Cache),
    // Card w7-01b1: the step header's height, stamped beside `footer_gap` from
    // the covering cascade for the cascade-less content floor; placement and
    // paint re-derive it from their cascade.
    ("wizard.rs", "header_height", Benign::Cache),
    ("date_time_picker.rs", "half_gap", Benign::Cache),
    // w3-34 — Rc<Cell<f32>>, the stock time half's width, stamped from the covering cascade's spacing beside `half_gap` (layout_style_resolved / measure_context / layout / prepare / paint), read by the band and the date|time split; a pure function of the spacing ramp, never mutated on an event.
    ("date_time_picker.rs", "time_half_width", Benign::Cache),
    ("menu_widget.rs", "panel_pad_y", Benign::Cache),
    ("dialog.rs", "title_gap", Benign::Cache),
    ("form_dialog.rs", "title_gap", Benign::Cache),
    // w5-62: the form-field band (`defaults::form_field_band_width` over the
    // cascade's type ramp), stamped with `wrapper_inset` and read by the fit
    // placement — a layout-input cache, never event-mutated paint state.
    ("form_dialog.rs", "field_band", Benign::Cache),
    // Current and last-painted overlay ink, derived from reactive badge metrics.
    ("badge.rs", "prepared_overflow", Benign::Cache),
    ("badge.rs", "painted_overflow", Benign::Cache),
    // Builder-only source-handle configuration shared with eager help leaves;
    // post-mount changes are reads of the caller's Signal, not RefCell writes.
    ("form_dialog.rs", "help_style", Benign::Handle),
    // Current and last-painted title ink extents derived from reactive text/style.
    ("group_box.rs", "prepared_title_overflow", Benign::Cache),
    ("group_box.rs", "painted_title_overflow", Benign::Cache),
    // Last-painted ink extents, derived from reactive inputs during paint;
    // retained solely to clear old ink when those inputs shrink or disappear.
    // Shared clipboard helper borrows the process carrier for transport/import;
    // this parameter is detected by the line parser but is not widget paint state.
    // MemoryTransport is compiled only through clipboard_transfer's cfg(test) module.
    ("clipboard_transfer/tests.rs", "text", Benign::TestFixture),
    ("clipboard_transfer/tests.rs", "html", Benign::TestFixture),
    (
        "clipboard_transfer/tests.rs",
        "fail_write",
        Benign::TestFixture,
    ),
    (
        "clipboard_transfer/tests.rs",
        "text_reads",
        Benign::TestFixture,
    ),
    (
        "clipboard_transfer/tests.rs",
        "html_reads",
        Benign::TestFixture,
    ),
    // DirectProbe exercises dynamic find exclusion only inside find_bar's cfg(test).
    ("find_bar.rs", "excluded", Benign::TestFixture),
    // Binding/effect/lifetime ownership; enabled's canonical value is a SignalBinding.
    ("spell_runner.rs", "enabled", Benign::Handle),
    // Password eligibility config; configure_enabled synchronizes session + damage.
    ("spell_runner.rs", "allowed", Benign::Handle),
    ("spell_runner.rs", "enabled_effect", Benign::Handle),
    // Store is the app-installed provider/config handle. UI acceptance filters
    // current candidates through it; the existing session spans/damage owner
    // publishes every resulting paint change, including dictionary epochs.
    ("spell_runner.rs", "store", Benign::Handle),
    // Keeps the optional external epoch subscription alive; contains no ink.
    ("spell_runner.rs", "store_effect", Benign::Handle),
    ("spell_runner.rs", "mount_lifetime", Benign::Handle),
    // ── avatar ──────────────────────────────────────────────────────
    ("avatar.rs", "cached_initials", Benign::Cache),
    ("avatar.rs", "decode_status", Benign::Cache),
    // ── breadcrumb ──────────────────────────────────────────────────
    ("breadcrumb.rs", "items", Benign::Cache), // EllipsisSegmentList visual cache
    ("breadcrumb.rs", "item_bounds", Benign::Cache),
    ("breadcrumb.rs", "popup", Benign::Handle), // in-flight popup instance; visibility carried by popup_visible: Signal
    // ── button (Button + ToggleButton both hold a cached_label; the one
    //    row classifies both occurrences — 4.6 added ToggleButton, whose
    //    toggle mutates `state: Signal<bool>` via `state.set`, not this
    //    cell) ─────────────────────────────────────────────────────────
    ("button.rs", "cached_label", Benign::Cache),
    // w5-62: `self_id` — Rc<Cell<Option<WidgetId>>> written ONCE by the arena
    // through `widget_id_sink` at insert, shared with the button's
    // `ButtonActivation` (a dialog focuses its default action by it when it
    // opens); id plumbing, never paint state (the reorderable_column::self_id
    // precedent). Both decl sites share the one NAME-keyed row.
    // w5-14a: RefCell<Option<EffectHandle>> — the editor's user-scroll watch
    // (re-arms the overlay bar when the runtime applies a wheel to its declared
    // viewport); installed at mount, load-bearing only for its Drop, never read
    // in paint.
    // ── checkbox (4.6 — checked state is `Signal<bool>`, NOT a Cell) ───
    // The `checked` toggle writes `checked: Signal<bool>` (`checked.set`,
    // checkbox.rs:~265) on activation — the one-state channel. The only
    // interior-mutability field is the label paragraph cache, backfilled in
    // `layout`/`paint` from the already-reactive label text. A paint cache,
    // not event-mutated paint-state — same class as `button.rs::cached_label`.
    ("checkbox.rs", "cached_label", Benign::Cache),
    // ── code_area (CodeArea, the editor-tier text surface + its
    //    CodeAreaHandle; same-name fields on both are covered by one row,
    //    the button.rs `cached_label` precedent). Repaint is carried by
    //    Signals (`version`-keyed refresh + `full_damage` subscription) and
    //    the seam-#4 damage hints (`damage_rect`/`damage_caret`/
    //    `damage_selection`); every cell below is cache/plumbing. ────────
    // ── rich_doc_area (RichDocArea scaffold — CodeArea's field discipline) ──
    ("rich_doc_area.rs", "model", Benign::TextModel), // shared RichDocModel (widget + app handle)
    ("rich_doc_area.rs", "index", Benign::Cache), // DocLayoutIndex — per-block shape cache re-derived from the version Signal the layout subscribes
    ("rich_doc_area.rs", "page_layout", Benign::Cache), // Card A3 — cached DocPageLayout pagination engine, repaginated inside sync_layout while PAGED and fingerprinted on (setup, block_gap); re-derived from the already-reactive model/version inputs the layout subscribes, not an event source.
    ("rich_doc_area.rs", "theme_cache", Benign::Cache),
    ("rich_doc_area.rs", "pending_format", Benign::PairedOneState), // collapsed-⌘B pending flips armed for the NEXT insert; consumed by TextInput/ImeCommit whose own commit repaints; stale anchors drop lazily
    ("rich_doc_area.rs", "theme_cache", Benign::Cache), // RichDocAreaTheme slot re-derived every frame from ctx.app_theme() (CodeArea's exact idiom)
    ("rich_doc_area/page_content.rs", "cached", Benign::Cache), // Immutable accepted native page snapshot keyed by actual page/content version; re-derived on mismatch, cleared when unavailable. Repaint follows native model/version signals; never event-mutated source.
    ("rich_doc_area/page_content.rs", "painted", Benign::Cache), // the size last painted into, written by paint; the watch maps a changed stretch of the page onto the view with it and repaints the whole view when it is absent.
    ("rich_doc_area/page_content.rs", "repaint", Benign::Handle), // the mounted node's repaint door, set at mount.
    ("rich_doc_area.rs", "page_layout", Benign::Cache), // P3 paged-presentation carve (DocPageLayout): written ONLY in sync_layout's paginate() over the version-keyed layout index — re-derived from the already-reactive version Signal the paint body subscribes to; never an event source. (Enrolled post-land; the P3 landing raced this sweep.)
    ("rich_doc_area.rs", "ax_text_cache", Benign::Cache), // paged-keystroke perf: per-block AX run text/segmentation/geometry cache keyed by (BlockId, version, joined) + (zoom, layout_width) — pure derived data the publish path re-validates every use; never read by paint; byte-identical output pinned by rich_doc_area_ax_perf_caches.rs
    ("rich_doc_area.rs", "ax_published_runs", Benign::Cache), // w5-165: the document AX run table last PUBLISHED (per block, its row-split run ranges) — written by the publish path, read only by the inbound AT selection to map (run, character) through the carving it was minted on; never read by paint
    ("rich_doc_area.rs", "paged_geom_cache", Benign::Cache), // paged-keystroke perf: frame-keyed PagedGeometry resolve cache (PagedGeomKey fingerprints every input incl. scroll/zoom/version) — re-derived on any mismatch; a stale entry cannot survive a paint-relevant change because the key carries the version/scroll/zoom that change rides on
    ("rich_doc_area.rs", "history", Benign::TextModel), // DocHistory undo snapshot stacks — text-model state, not paint state; restores repaint via commit_edit's version Signal
    ("rich_doc_area.rs", "preedit", Benign::PairedOneState), // live IME composition; the ImeComposition arm pairs a caret-block damage band
    ("rich_doc_area.rs", "preedit_engine", Benign::Cache), // scratch shaping engine for composition frames (kept out of the version-keyed block cache)
    ("rich_doc_area.rs", "last_selection_local", Benign::Cache), // CaretView selection-rect resolver cache (post-dispatch tail publish)
    ("rich_doc_area.rs", "cell_selection", Benign::PairedOneState), // Phase 7.7 GR5 (p7-7-27): the CELL-mode GR2 Selection2D; every write (begin_cell_edit reset, exit_cell_edit_to_cell_mode click, exit_cell_edit clear) pairs a full_damage Signal bump, and the CELL-mode paint reads it alongside the editing_cell Signal (the reactive repaint carrier).
    (
        "rich_doc_area.rs",
        "cell_text_selection",
        Benign::PairedOneState,
    ), // Phase 7.7 GR5 (grid-a11y follow-on A11Y-2): the AT text selection WITHIN the live cell buffer, an a11y-surface concern (read by cell_edit_ax_text on the publish path); every write — the SetTextSelection redirect + the begin/exit-cell-edit resets — pairs a full_damage Signal bump alongside the editing_cell Signal (the repaint carrier).
    // Native history bracket and exact replaced-source identities; no paint
    // reads it. Each accepted edit publishes through the model/commit owner.
    ("rich_doc_area.rs", "find_batch", Benign::Handle),
    // Consuming-builder choice, set before mount; no event-time paint state.
    ("rich_doc_area.rs", "find_mode", Benign::Handle),
    // Only geometry preparation writes this derived native projection. Its
    // inputs are the subscribed match/reveal signals, model/layout and scroll
    // sources. Paint reads frozen rectangles; it never produces another map.
    // Native G251 controls verify pixels, clear, source/refusal and reveal.
    ("rich_doc_area.rs", "prepared_find", Benign::Cache),
    ("rich_doc_area.rs", "object_renderer", Benign::Handle), // Phase 8 IE3/IE4: Rc<RefCell<Option<Rc<dyn DocObjectRenderer>>>> shared builder/widget renderer slot — set once by the `.object_renderer(..)` builder pre-mount, never mutated on event; repaint of object placeholders rides the model version Signal.
    ("rich_doc_area.rs", "object_renderer", Benign::Handle), // second decl site — the widget struct's clone of the SAME shared slot (builder + widget hold the one Rc so a post-ctor builder call stays visible to the context menu); same classification.
    ("rich_doc_area.rs", "presentation", Benign::Handle), // Card K1: Rc<Cell<Presentation>> — the paged/continuous mode + page_gap + page_inset CONFIG, written ONLY by the `.paged` / `.page_gap` / `.page_inset` consuming builders (pre-mount, `self`-by-value), never on an event; read by paint + the paged queries. The A3 mode/config, lifted behind an Rc<Cell> in K1 so the widget and its handle observe the SAME mode (the number/mod.rs "locale" config precedent). Three decl sites (widget struct, handle struct, the borrowed DocQueryCore view) — the sweep keys on the field NAME, so one row covers all three; the repaint of a mode/gap change rides the model version Signal the paint subscribes to, not this cell. (The reactive view-scale that DOES change live is the sibling `zoom: Signal<f32>`, not here.)
    ("rich_doc_area.rs", "embeds", Benign::Handle), // Card K1: Rc<RefCell<EmbedRendererRegistry>> — the embed-renderer REGISTRY, populated ONLY by the `.embed_renderer` / `.embed_renderer_for` consuming builders (pre-mount, `self`-by-value borrow_mut), never mutated on an event; read at layout/paint/resolve to shape+draw embeds. A renderer registry handle, not paint-state — object_renderer's exact story; lifted behind an Rc<RefCell> in K1 so the handle's sync_layout measures embeds with the SAME registry. Three decl sites (widget struct, handle struct, borrowed DocQueryCore view) covered by the one NAME-keyed row.
    ("code_area.rs", "model", Benign::TextModel),   // shared TextModel (widget + handle)
    ("code_area.rs", "seen_max_w", Benign::Cache), // widest-seen-line h-scroll bound, re-learned from painted lines
    ("code_area.rs", "font_size", Benign::Handle), // builder config shared with the handle (grid pitch)
    ("code_area.rs", "doc", Benign::Cache), // the coherent (text, LineIndex) snapshot, re-derived from the model keyed on `version`
    ("code_area.rs", "indexed_version", Benign::Cache), // snapshot cache key
    ("code_area.rs", "gutter_w_memo", Benign::Cache), // gutter width memo keyed (digits, font_size)
    ("code_area.rs", "shapes", Benign::Cache), // per-line shape memo (content+spans keyed)
    ("code_area.rs", "gutter_shapes", Benign::Cache), // line-number shape memo
    ("code_area.rs", "last_caret_local", Benign::Cache), // CaretView-resolver rect cache (paint + post-dispatch tail publish)
    ("code_area.rs", "last_selection_local", Benign::Cache), // CaretView selection-band cache (post-dispatch tail publish)
    ("code_area.rs", "find_highlight", Benign::PairedOneState), // FindBar current-match range; every Findable mutation pairs a full_damage Signal bump
    ("code_area.rs", "preedit", Benign::PairedOneState), // live IME composition; the ImeComposition arm pairs a caret-line damage band
    ("code_area.rs", "theme_cache", Benign::Cache), // CodeAreaTheme slot re-derived from ctx.app_theme() every paint; non-paint geometry sites read it
    ("code_area.rs", "app_theme", Benign::Cache), // card w3-20: the resolved app Theme re-stored from ctx.app_theme every prepare_geometry; the event-time shape sites hand it to the highlighter (geometry only — colour never moves a glyph, pinned in code_area's w320 unit test)
    ("code_area.rs", "family", Benign::Cache), // w5-188: the code family resolved over the live cascade (stock the painting theme's code_font_family), re-stamped with every cascade stamp
    ("code_area.rs", "tab_px_memo", Benign::Cache), // space-advance probe memo keyed on font-size bits; re-derived through the shape cache on miss
    // ── column / row ────────────────────────────────────────────────
    // P4.15.14-b — the `column.rs` / `row.rs` `pre_measure_cache` benign-
    // cache allow-list rows are PRUNED: P4.15.14-a DELETED the
    // `pre_measure_cache` fields (the per-container pre-measure stash is
    // obsolete on the connected tree, which measures each leaf once during
    // the single solve). A stale allow-list entry for a deleted field is
    // dead weight that would mask a future re-introduction of a different
    // `pre_measure_cache` shape, so it is removed.
    // ── chip ────────────────────────────────────────────────────────
    ("chip/group.rs", "keys", Benign::Handle), // Stable item identity book, synchronized from the items Signal at realization and removal; repaint is carried by items, not this lookup table.
    ("chip/group.rs", "measurements", Benign::Cache), // Declared child measurements captured at row creation and pruned during structural placement; measure_revision Signal invalidates measurement when a child recipe is added.
    ("chip/group.rs", "wrap_inputs", Benign::Cache), // Last pure wrap-solver input, written only during structural placement with its PreparedGeometry output; no event writes or independent paint state.
    // ── combobox ────────────────────────────────────────────────────
    ("combobox.rs", "matcher", Benign::Handle),
    ("combobox.rs", "filter_state", Benign::Cache), // recomputed from text/options Signals the paint body subscribes to
    ("combobox.rs", "row_bounds", Benign::Cache),
    // ── command_palette ─────────────────────────────────────────────
    ("command_palette.rs", "filtered", Benign::Cache), // recomputed from query/items/selected_index Signals
    ("command_palette.rs", "last_viewport", Benign::Cache),
    ("command_palette.rs", "last_direction", Benign::Cache), // w5-156: the window direction observed beside last_viewport at geometry preparation (was: at layout, heat 3 / U5-1 c), for the centring point anchor (a popup's start corner); re-derived each preparation.
    // ── dialog ──────────────────────────────────────────────────────
    ("dialog.rs", "mount", Benign::Handle),
    // w5-179: the __test-support hook dialog's liveness flag, shared with the
    // runtime's owner record (cleared by its ending) — a handle, no paint state.
    ("dialog.rs", "live", Benign::Handle),
    ("dialog.rs", "initial_visible_handled", Benign::InitFlag),
    // ── disclosure_group ────────────────────────────────────────────
    ("disclosure_group.rs", "body", Benign::Handle), // canonical shared ChildSlot, owned structurally by the body host
    ("disclosure_group.rs", "body_host", Benign::Handle), // private mounted clipping node's ChildSlot
    ("disclosure_group.rs", "toggle", Benign::Handle), // private mounted AX/input toggle's ChildSlot
    ("disclosure_group.rs", "mounted_id", Benign::Handle), // actual host arena identity used by the existing natural-measure pass
    ("disclosure_group.rs", "content", Benign::Handle), // private host's shared ChildSlot, no painted state
    ("disclosure_group.rs", "ax_effect", Benign::Handle), // owns the toggle's AX subscription lifetime, never paint-read
    ("disclosure_group.rs", "animated_height", Benign::Animation),
    ("disclosure_group.rs", "motion", Benign::Cache), // Card w3-25: the cascade's MotionScale, stamped on the layout pass (`layout_style_resolved`) and read only when a transition STARTS (its length); never painted, re-derived from the cascade each layout.
    ("number/mod.rs", "motion", Benign::Cache), // Card w3-25: the cascade's MotionScale, stamped on the layout pass (`layout_style_resolved`) and read only when a transition STARTS (its length); never painted, re-derived from the cascade each layout.
    ("radio.rs", "motion", Benign::Cache), // Card w3-25: the cascade's MotionScale, stamped on the layout pass (`layout_style_resolved`) and read only when a transition STARTS (its length); never painted, re-derived from the cascade each layout.
    ("sidebar.rs", "motion", Benign::Cache), // Card w3-25: the cascade's MotionScale, stamped on the layout pass (`layout_style_resolved`) and read only when a transition STARTS (its length); never painted, re-derived from the cascade each layout.
    ("menu_widget.rs", "dwell", Benign::Cache), // Card api-tuning-consts: the cascade's DwellScale, stamped in `prepare_geometry` and read only when the submenu close grace is ARMED (its length, `submenu_grace`); never painted, re-derived from the cascade each geometry pass.
    ("switch.rs", "motion", Benign::Cache), // Card w3-25: the cascade's MotionScale, stamped on the layout pass (`layout_style_resolved`) and read only when a transition STARTS (its length); never painted, re-derived from the cascade each layout.
    ("disclosure_group.rs", "measured_body_height", Benign::Cache),
    // P4.15.9/13 per-pass layout staging (old-driver pre-measure → commit
    // walk); re-derived every pass from already-reactive inputs and
    // deleted with the old driver at P4.15.14-a. (P4.15.14-a2
    // classification.)
    (
        "disclosure_group.rs",
        "pending_measured_body_height",
        Benign::Cache,
    ),
    ("disclosure_group.rs", "prior_expanded", Benign::InitFlag), // layout-diff scratch; the visible expand/collapse is driven by expanded: Signal
    // Natural-body-height Signal-registry seam (the
    // `__commit_disclosure_natural_body_height` de-dunder): effect
    // plumbing, never paint-read.
    ("disclosure_group.rs", "effect_installed", Benign::InitFlag), // once-only guard so a re-register never double-installs the natural-body root_effect
    (
        "disclosure_group.rs",
        "_natural_body_effect",
        Benign::Handle,
    ), // RefCell<Option<EffectHandle>> — owns the subscriber effect for exactly the widget's lifetime (drop ⇒ dispose)
    // ── form_dialog ───────────────────────────────────────────────────
    // (`on_apply_cell` / `on_cancel_cell` — the alias-spelled
    // `Rc<RefCell<Rc<dyn Fn…>>>` callback handles — were DELETED by the
    // owner-ruling-#1 callback sweep (W3): the Apply / Cancel one-shots are
    // `LazyEvent` slots now, which hold no RefCell.)
    // (`own_action_close` — the G23b own-action-close latch — was DELETED by
    // the modal-close-Event ruling: the latch lives inside
    // `openapp_widget::ModalCloseNotice` now, a non-paint handle the dialog
    // holds by value, so form_dialog keeps no Cell for it.)
    // ── find_bar (config + a11y + test fixture) ──────────
    // The five P4.5.1 GAP fields (query/matches/current_index/
    // replace_mode/replace_text) are intentionally NOT here — they are
    // Signals now (see `findbar_gap_fields_are_no_longer_cell_or_refcell`).
    // (w5-148: the registry's next_id / entries / by_widget rows left with
    // FindableRegistryImpl — the index is openapp-widget's concrete type now.)
    ("find_bar.rs", "options", Benign::Handle), // FindOptions config (regex/case); recompute reads it, change re-queries via query Signal
    ("find_bar.rs", "dismiss_requested", Benign::InitFlag), // one-shot dismiss latch drained by the runtime
    ("find_bar.rs", "text", Benign::TestFixture),           // BareString mock inside #[cfg(test)]
    // ── image ───────────────────────────────────────────────────────
    // ── mounted menu_bar (U4-1 b) ───────────────────────────────────
    ("menu_bar.rs", "window", Benign::Handle), // Actual receiving window identity, stamped once from arena ownership at child registration; no event mutation or paint-filled hit table.
    ("menu_bar.rs", "alt_pending", Benign::PairedOneState), // KeyDown/Up chord latch only; paint reads the selected/underlines Signals. Every visible Alt transition writes those Signals, pinned by the mounted input and glyph/pixel witnesses.
    // `std::cell::Cell<Option<WidgetId>>` (qualified form, now SEEN).
    // The widget's installed id, set once at registration
    // (`register_children`/lookup) — an id handle, not paint-state.
    // Same class as the allowlisted text_field/text_area `widget_id_cell`.
    // Text shaping memo (the measure-side cache backing both the
    // single-leaf measure path and the connected `measure_context`
    // closure): pure derived shaping results keyed by content/style/width
    // (`table`) + hit/miss diagnostics — re-derived caches, never an
    // event-borne paint source. (P4.15.14-a2 classification.)
    ("measure_memo.rs", "table", Benign::Cache),
    ("measure_memo.rs", "hits", Benign::Cache),
    ("measure_memo.rs", "misses", Benign::Cache),
    // G117/D8: the font-install generation this cache last synchronised against.
    // Read from `openapp_text::font_install_generation()` (never an input
    // event) to drop the `table` when an app-wide font install superseded the
    // face; a cache-invalidation discriminant, not an event-borne paint source.
    ("measure_memo.rs", "install_generation", Benign::Cache),
    // ── menu_button ─────────────────────────────────────────────────
    // P4.8.3: Rc-shared one-shot `FnOnce(&mut EventCtx)` action channel —
    // a callback handle, not paint state. (P4.15.14-a2 classification.)
    // ── number ──────────────────────────────────────────────────────
    // ── progress (4.6 — indeterminate sweep + spinner rotation are
    //    `Animated<f32>` driven by Runtime::advance_animations) ─────────
    // `sweep` (ProgressBar) and `rotation` (ProgressSpinner) each hold a
    // lazily-armed `Animated<f32>` phase, re-armed in `paint` (via
    // `ensure_sweep`/`ensure_rotation`) so the loop runs continuously on the
    // P3.5 tick driver. `Animated<T>` registers on
    // `SignalRuntime::has_pending()` (animation.rs §55/§508), so the frame is
    // scheduled by the same one-state pending-work channel — an animation
    // handle, NOT a one-state paint trigger. Same class as
    // `segmented_control::indicator` / `disclosure_group::animated_height` /
    // `sidebar::animated_width`. Progress has no event-mutated paint-state:
    // the determinate `value` is a caller-owned `Signal<f32>` read in paint.
    ("progress.rs", "sweep", Benign::Animation),
    ("progress.rs", "rotation", Benign::Animation),
    // ── radio (4.6 — selection is `Signal<T>`; cells are hit-test caches) ─
    // Selection writes `selected: Signal<T>` (`selected.set`, radio.rs:~273)
    // on a MouseUp inside an option rect — the one-state channel. The two
    // interior-mutability fields are pure layout/paint caches read by the
    // `&self` hit-test: `cached_bounds` is written in `paint` (radio.rs:~416)
    // and `option_rects` at the end of `paint` (radio.rs:~538); both are read
    // in `handle` only to map a click to an option. Caches, not event-mutated
    // paint-state — same class as `segmented_control::{cached_bounds,
    // segment_rects}`.
    ("radio.rs", "select_pop", Benign::Animation), // RefCell<Option<Animated<f32>>> inner-dot pop-in; Animated schedules its own frames (progress.rs::sweep precedent), selection repaint carried by the bound Signal.
    // `RefCell<Option<Animated<f32>>>` inner-dot pop-in on selection change —
    // the `Animated` handle schedules its own frames (progress.rs::sweep
    // precedent); the selection repaint itself is carried by the bound Signal.
    ("radio.rs", "select_pop", Benign::Animation),
    // ── reorderable_column (P2 drag-to-reorder list) ────────────────
    // Both are `Rc<Cell<…>>` shared with the drag/drop snapshot closures, NOT
    // event-borne paint state: `self_id` is the widget-id sink written once by
    // `widget_id_sink` at insert (identity plumbing for `register_drop_targets`);
    // `row_height` is builder config (uniform row pitch) set only via
    // `.row_height(..)` BEFORE mount, never mutated on an event. Same class as
    // the allowlisted `code_area.rs` `font_size` builder-config `Handle`.
    ("reorderable_column.rs", "row_height", Benign::Handle),
    // ec0d68cc6 (offset Animated outlives per-item scope) — classification
    // rode in after the land, same miss shape as scroll.rs follow_armed.
    ("reorderable_column.rs", "anim_state", Benign::Handle), // Rc<RefCell<AnimState<K>>> shared drag-anim brain (per-key Animated offset registry + change-guard + press anchor), mutated on drag register/deregister; every visible motion rides the Animated<f32> tracks + the picked Signal, which carry the repaint.
    ("reorderable_column.rs", "animated_enabled", Benign::Handle), // Rc<Cell<bool>> .animated(bool) builder gate set before mount (drag-anim hooks early-return on false); never event-mutated.
    ("reorderable_column.rs", "lift_part", Benign::Handle), // w5-65 — Rc<RefCell<SurfaceStyle>> .lift_style(..) builder config set before mount, cloned into each row slot; never event-mutated (the part's own reactive fields carry their repaint).
    // ── scroll (drag-state paired with scrollbar/offset Signals) ────
    // P4.15.10: per-pass cross-axis staging for the connected
    // scroll-content root; consumed by the reconcile, not an event-borne
    // paint source. (P4.15.14-a2 classification.)
    // P4.15.10 `#[cfg(any(test, feature = "__test-support"))]`-gated
    // counters — test-only observability, absent from production builds.
    // (P4.15.14-a2 classification.)
    // ── editable-text typography campaign (2026-07-18) — paint-derived
    // caret/alignment metric caches: written at paint from the shaped
    // paragraph, read by the caret/IME anchor publishers. Classified
    // post-landing (the campaign shipped without sweep entries). ──
    ("text_area.rs", "caret_height", Benign::Cache),
    ("text_field.rs", "caret_height", Benign::Cache),
    ("text_field.rs", "align_offset", Benign::Cache),
    // vertical_align (8451a094d): paint-derived line-origin cache — stamped
    // in paint from the `vertical_align` config + bounds, read by the caret/
    // selection/hit-test/IME-anchor x-sites. Never event-mutated.
    ("text_field.rs", "v_align_offset", Benign::Cache),
    ("text_area.rs", "v_align_offset", Benign::Cache),
    // w5-14b — the `(caret byte, pinned find match)` a capped area last
    // revealed: the reveal fires on a CHANGE of it; the repaint rides the
    // caret / find signals and the offset write.
    ("text_area.rs", "reveal_key", Benign::Cache),
    ("rich_text_area.rs", "reveal_key", Benign::Cache),
    ("rich_text_area.rs", "caret_height", Benign::Cache),
    ("rich_text_field.rs", "caret_height", Benign::Cache),
    ("rich_text_field.rs", "align_offset", Benign::Cache),
    // w5-172 — the one closed-field row / the declared code grid, cascade-
    // derived layout stamps: written at layout (`trigger_row` / `row`) or at
    // the cascade stamp (`line_multiplier`, beside `pad_x`) from the node's
    // cascade + declared slots, read by paint, the press hit-test, the field /
    // list placement and the handle's scroll-to-line. Never event-mutated; a
    // cascade or slot change re-lays out, which re-stamps before paint.
    ("dropdown.rs", "trigger_row", Benign::Cache),
    ("combobox.rs", "trigger_row", Benign::Cache),
    ("menu_button.rs", "trigger_row", Benign::Cache),
    ("number/mod.rs", "row", Benign::Cache),
    ("code_area.rs", "line_multiplier", Benign::Cache),
    // CARD 5 h-scroll (same campaign, classified post-landing): the
    // single-line horizontal scroll-to-caret offset. Written ONLY inside
    // `paint` (`caret_scroll_offset` + the empty-text reset), re-derived
    // incrementally from the shaped paragraph + caret x whose inputs
    // (text/caret Signals) already reach one-state — not an event-borne
    // paint source.
    // ── segmented_control ───────────────────────────────────────────
    ("segmented_control/mod.rs", "indicator", Benign::Animation),
    (
        "segmented_control/mod.rs",
        "last_selected",
        Benign::InitFlag,
    ), // diff vs selected: Signal that drives the animation
    (
        "segmented_control/mod.rs",
        "snapped_initial",
        Benign::InitFlag,
    ),
    // ── sidebar ─────────────────────────────────────────────────────
    ("sidebar.rs", "animated_width", Benign::Animation),
    // P4.15.9 per-pass structural-placement staging (style-mutation half);
    // re-derived every pass, deleted with the old driver at P4.15.14-a.
    // (P4.15.14-a2 classification.)
    ("sidebar.rs", "pending_content_rect", Benign::Cache),
    // ── slider (4.6 — value is `Signal<f32>`; cells are hit-test cache +
    //    drag-ownership scratch) ───────────────────────────────────────
    // Every drag / keyboard write goes through `write_value` →
    // `value: Signal<f32>` (`value.set`, slider.rs:~355) — the one-state
    // channel that carries the thumb-position repaint. `cached_bounds` is a
    // paint-written (slider.rs:~484) hit-test cache read by `handle` to map
    // the cursor to a value. `is_dragging` is drag-ownership scratch: set on
    // MouseDown, cleared on MouseUp, read ONLY to gate MouseMove — the `paint`
    // body does NOT read it (no drag-state visual), so it is not paint-
    // affecting, and the paint-relevant change on each drag event is carried
    // by the paired `value.set`. Same precedent as `scroll::is_dragging`
    // (PairedOneState) and `scroll::last_bounds` (Cache).
    // ── spell_runner (async spell-check pass driver — spellcheck-reachable wave) ──
    ("spell_runner.rs", "NEXT_TOKEN", Benign::Handle), // thread-local monotone runner-token source — id minting, never paint state.
    ("spell_runner.rs", "RUNNERS", Benign::Handle), // thread-local token → Weak<SpellRunner> registry the worker delivery resolves against; self-pruning via Drop.
    ("spell_runner.rs", "authored", Benign::Handle), // Init-installed native source-projection callback, not text/language/result storage. It reads the existing SharedRichDocModel; live metadata/results remain in SpellSession and every result mutation uses change<T> plus the existing damage mapper. No independent paint state is mutated by replacing this construction-time handle.
    ("spell_runner.rs", "session", Benign::PairedOneState), // V6 engine-owned paragraph/result cache + scheduling state. Paint reads spans untracked; EVERY post-construction mutation goes through SpellRunner::change<T>, which compares before/after ranges and requests the mapped changed bands via MountedNode::damage_rect. Unchanged, offscreen, or unmounted spans need no damage. Replaces the former paired spans cell and private provider/generation/coalescer cells.
    ("spell_runner.rs", "kept_spans", Benign::Cache), // The session's flattened spans as of its last change, refreshed by SpellRunner::change (the one place the session is mutated) beside the damage it requests; paint copies it instead of walking every paragraph.
    ("spell_runner.rs", "widget", Benign::Handle), // Cell<Option<WidgetId>> — mount-time liveness key for the mount lifetime; id plumbing.
    ("spell_runner.rs", "node", Benign::Handle), // Cell<Option<MountedNode>> — w5-14c: the mounted node (window + id) the landed pass damages through; handle plumbing.
    ("spell_runner.rs", "damage", Benign::Handle), // RefCell<Option<SquiggleDamageMapper>> — the owning widget's span→rect mapper closure, installed at attach.
    // ── text ────────────────────────────────────────────────────────
    ("chart/mod.rs", "model", Benign::Cache), // chart heat: the last built ChartModel, rebuilt from the source / size / theme the paint reads (the repaint is carried by those Signals)
    ("popup_panel.rs", "holds_form", Benign::Cache), // launch lane D: whether a popover panel's realized content holds a form (a focusable control other than a button or link), computed once when the content mounts (the body is rebuilt per open); read only by the panel's AX role (Group / Dialog).
    ("chart/interact.rs", "seen_selection", Benign::InitFlag), // chart lane C: the `.selection(..)` value the chart last saw, read only to decide whether an app write moves the keyboard cursor; the cursor itself is the `focused` Signal.
    ("chart/interact.rs", "pressed", Benign::InitFlag), // chart lane C: the mark / legend entry a primary press went down on, read only to pair the release (button semantics); paint never reads it, activation writes Signals (`.selection`, `.hidden`, `focused`).
    ("chart/interact.rs", "legend", Benign::Cache), // chart lane C: the LegendLayout `legend::plot_area` builds with the model (from the source / size / theme the model reads); paint and the click hit-test read the same rects.
    ("chart/interact.rs", "tooltip_text", Benign::Handle), // chart lane C: the tooltip text Signal `interact::mount` declared through MountCtx::declare_tooltip, kept to write the hovered mark's name into; the overlay reads the Signal.
    ("chart/tween.rs", "progress", Benign::Animation), // chart lane C: the data-change tween's Animated<f32> (0 old model → 1 new); its ticks carry the repaint.
    ("chart/tween.rs", "from", Benign::Cache), // chart lane C: the model on screen when a data change arrived (the tween's start), re-set only by `retarget` beside the Animated restart.
    ("chart/tween.rs", "to", Benign::Cache), // chart lane C: the model the tween runs to (the last rebuilt model), compared by `retarget` to detect a data change.
    ("chart/cartesian.rs", "slots", Benign::Cache), // chart lane A: the append-only series-key registry (slot = first-seen order); written by the paint's rebuild from the source it reads, so a series the app filters out does not move the survivors' slots (the repaint is carried by the source Signal)
    ("chart/cartesian.rs", "built", Benign::Cache), // chart lane A: the inputs the last ChartModel was built from (the model cache key), written by the paint's rebuild; every input is a value the paint reads through a subscribing Signal / the cascade
    ("chart/cartesian.rs", "generation", Benign::Cache), // chart lane A: bumped on every model rebuild, keys the path cache; never an event source
    ("chart/cartesian.rs", "title_band", Benign::Cache), // chart lane A: the title's band of the last model (the chart's first line, above the legend's reserve), written by the paint's rebuild beside `built` and read by the title paint; derived from the same subscribed inputs (title, area, cascade)
    ("chart/cartesian.rs", "paths", Benign::Cache), // chart lane A: the downsampled (LTTB) line / area paths of one model generation at one origin, written and read by paint only
    ("chart/cartesian.rs", "connected", Benign::Cache), // chart features: a connected scatter's per-series point keys in data order, written by the paint's model rebuild (scatter::build) from the same subscribed source and read by paint only; never set on an event
    ("chart/cartesian.rs", "labels", Benign::Cache), // chart features: the point labels placed for one model generation, written and read by paint only (a tween frame places afresh, uncached); never set on an event
    ("chart/data.rs", "front", Benign::Handle), // chart lane A: Rc<RefCell<Front<T>>> — the typed constructor front's rows handle + accessor closures, shared with the chart's ChartSource closure; written by the builders before mount (and once at hand-over for a ChartDatum row), never by an event; the rows' Signal carries every data repaint
    ("text.rs", "cached_paragraph", Benign::Cache),
    ("text.rs", "painted_ink_overhang", Benign::Cache), // Cell<(f32, f32)> — ink overhang of the paragraph the last paint drew, stamped in paint; only widens paint_overflow (damage extent) so a content change erases the old ink. Never read by paint, never set on an event.
    ("text.rs", "link_ring_reach", Benign::Cache), // Cell<Insets> — launch lane C: the armed reach of the focus ring a link run can paint, stamped in paint; only widens paint_overflow (damage extent) so a run at the box edge rings inside its damage. Never read by paint, never set on an event.
    ("text.rs", "gesture_ends", Benign::PairedOneState), // heat 2 / U6-7: the gesture's DISPLAY (anchor, focus) beside the model-USV range it published; its one writer (publish_ends) pairs `selection.set_if_changed(..)` on the same event, and display_ends() reads it only while the binding still holds that range (stale ⇒ the binding wins).
    ("text.rs", "ax_published_spans", Benign::Cache), // heat 2 / U6-7 (w5-165): the run carving the last PUBLISHED accessibility_text was minted on; written by the publish path, read only by the inbound AT selection to map positions back; never read by paint — rich_doc_area's ax_published_runs row.
    // (hook-removal Card 9: the `findable_id: Cell<Option<FindableId>>`
    // field was DELETED — `Widget::register_findable` now keys the
    // registry by the canonical id directly, so the widget no longer
    // stores its own FindableId. The stale allow-list entry is pruned
    // per the documented "stale entry = dead weight" policy above.)
    // ── text_area (text-model plumbing + v0.2 scaffolding) ──────────
    ("text_area.rs", "model", Benign::TextModel),
    ("text_area.rs", "caret", Benign::TextModel),
    ("text_area.rs", "inner", Benign::TextModel), // shared-model handle structs
    // ── text_field (text-model plumbing + v0.2 scaffolding) ─────────
    ("text_field.rs", "model", Benign::TextModel),
    ("text_field.rs", "caret", Benign::TextModel),
    ("text_field.rs", "inner", Benign::TextModel),
    // `on_submit: SubmitHandler` is a `type` alias resolving to
    // `RefCell<Option<Box<dyn FnMut(&str)>>>` — now SEEN via RESIDUAL-A
    // alias resolution. The `RefCell` holds the submit CALLBACK and is
    // `borrow_mut`'d ONLY to INVOKE the handler on Enter
    // (text_field.rs:~1461), not to store paint state. A callback handle,
    // not a one-state paint trigger.
    // ── wizard (owner ruling #1) ───────────────────────────────────────
    // `chrome_subs: RefCell<Vec<Subscription>>` — the wizard's OWN `clicked()`
    // subscriptions on its Back / primary / Cancel chrome buttons, pushed once
    // at build; a lifetime anchor for listener handles, never paint state.
    ("wizard.rs", "chrome_subs", Benign::Handle),
    // ── switch (4.6 — on/off state is `Signal<bool>`, NOT a Cell) ─────
    // The toggle writes `value: Signal<bool>` (`value.set`, switch.rs:~246)
    // on activation — the one-state channel. The only interior-mutability
    // field is the label paragraph cache, backfilled in the label-paint
    // helpers from the already-reactive label text. A paint cache, not event-
    // mutated paint-state — same class as `checkbox.rs::cached_label`.
    ("switch.rs", "cached_label", Benign::Cache),
    ("switch.rs", "slide", Benign::Animation), // RefCell<Option<Animated<f32>>> thumb slide-between-sides; Animated schedules its own frames (progress.rs::sweep precedent), toggle repaint carried by the bound Signal.
    // `RefCell<Option<Animated<f32>>>` thumb slide-between-sides on toggle —
    // `Animated` handle drives its own frame scheduling (progress.rs::sweep
    // precedent); the toggle repaint is carried by the bound Signal.
    ("switch.rs", "slide", Benign::Animation),
    // ── toast ───────────────────────────────────────────────────────
    // w4-07: one plain queue plus a weak mounted revision sink. Push,
    // dismiss, expiry, hover and viewport/position changes call notify after
    // releasing the queue borrow; the mounted revision Signal drives ForEach,
    // layout and the single mount-owned deadline source.
    ("toast.rs", "inner", Benign::PairedOneState),
    ("toast.rs", "slide_start", Benign::PairedOneState), // Animation seed only; reanchor pairs writes with row-track snap/animate and queue revision. Before mount there is no painted row.
    ("toast.rs", "slide_target", Benign::PairedOneState), // Resting animation endpoint used by placement/Mapping; reanchor writes notify the mounted revision and the Animated track, never a silent event-only paint value.
    ("toast.rs", "pinned_coordinate", Benign::PairedOneState), // Test-support pin snaps the mounted Animated Signal; pre-mount pins seed that track. Production reanchor clears it while updating the same track/revision.
    ("toast.rs", "slide", Benign::Animation), // Weak observation of the one row-owned Animated; installed at row construction, cannot keep the row/registry alive. Live Mapping reads the track's Signal.
    ("toast.rs", "hover_effect", Benign::Handle), // Owns the mounted pseudo-HOVER effect for disposal; the callback updates the stable toast id and notifies the queue's deadline/revision path.
    ("toast.rs", "action", Benign::Cache), // Card w7-01b1: the action part measured in `layout_style_resolved` from the label (read live, a layout edge) and the cascade; hit / AX / paint read it, paint re-measures when absent. Never event-mutated.
    // ── toolbar ─────────────────────────────────────────────────────
    ("adjustment_gesture.rs", "edit", Benign::PairedOneState), // PR #228: RefCell<Option<SignalEdit<V>>> — the open edit of one drag gesture (Slider, RangeSlider, Dial); every value change goes out through SignalEdit::write on the bound signal, which carries the repaint. Paint never reads the cell.
    ("splitter.rs", "orientation_watch", Benign::Handle), // PR #230: RefCell<Option<EffectHandle>> — the mount-time effect that cancels a divider drag when the orientation signal changes; a handle, never read by paint.
    ("table_view.rs", "retained_columns", Benign::Cache), // PR #228: RefCell<(Vec<ColumnId>, u64)> — the column ids last placed and a counter bumped when they differ; written only in structural_placement from the model's reactive columns, read there as the row window's content key.
    ("roving_focus.rs", "index", Benign::PairedOneState), // PR #230 (w5-76's toolbar roving_index, now owned by RovingFocus): remembered keyboard member only, never read by paint; the shared FocusManager signal / runtime pseudo-state transition carries the requested focus repaint.
    ("number/mod.rs", "input_policy", Benign::Handle), // PR #230: build-time NumberInputPolicy strategy (parse/format/retain_invalid), written only by the consuming `input_policy(self, ..)` builder; never paint state.
    ("toolbar.rs", "overflow_style", Benign::Handle), // w5-76: one shared SurfaceChrome part configuration, written only by the consuming overflow_style builder. Reactive property reads subscribe in host/chip paint; no event mutates this RefCell. The shared effect history uses the existing SurfacePaintState protocol.
    ("toolbar.rs", "chrome", Benign::Handle), // Private overflow trigger's clone of that same part handle, read-only after mount; custom radius and surface never diverge.
    ("toolbar.rs", "children", Benign::Handle), // w5-76: one shared ChildList ownership handle; construction appends and the runtime forget_child retirement removes. No event or AX binding mutates it; the arena remains the structural/loan authority.
    ("toolbar.rs", "child_popup_builders", Benign::Handle), // One replica recipe vector, written by consuming builders and runtime child retirement; activation reads it lazily, never replaces it.
    ("toolbar.rs", "offset", Benign::Cache), // Drawer anchor offset derived in Toolbar geometry preparation from its sole pill rect; never written by input or AX and never controls focus.
    ("toolbar.rs", "overflow_state", Benign::Cache), // computed during layout, read by paint
    ("toolbar.rs", "separator_rule", Benign::Handle), // rule-stragglers: Rc<RefCell<HairlineStyle>> — the `separator_style` PART config, written ONLY by the consuming builder (pre-mount, `self`-by-value), never on an event; shared with every `.separator()` placeholder because the builder may run after they were created. Its fields are MaybeSignals: a live change repaints through the subscribing `resolve_*` reads in the placeholder's paint, not through this cell.
    ("toolbar.rs", "rule", Benign::Handle), // rule-stragglers: the `ToolbarSeparator` placeholder's clone of the Toolbar's `separator_rule` Rc (same config handle, read-only in paint).
    // P4.15.9: diagnostic resolve counter (never read by paint) — handle /
    // metadata, not one-state paint state. (P4.15.14-a2 classification.)
    ("toolbar.rs", "overflow_resolve_count", Benign::Handle),
    ("toolbar.rs", "remembered_child_widths", Benign::Cache), // RefCell<Vec<f32>> (nw12/ft3) — layout-time cache of each Regular child's last IN-FLOW intrinsic width, refreshed only from authoritative solves and substituted when a drawer-stripped child reads back ~0, so the overflow decision is stable under popup-mount stripping. Written/read only in structural placement, never event-mutated; the decision's repaint is carried by overflow_state and the caller-visible widen itself.
    ("toolbar.rs", "remembered_type_size", Benign::Cache), // Cell<f32> — the text size that `remembered_child_widths` were measured with. Written and read only in structural placement, where a smaller size drops those widths; never event-mutated or paint-read, and the decision's repaint is carried by overflow_state.
    // Cadence Card C2 + F4 (cb5fa56e4/8412613c9): the CONTAINER-side siblings of
    // `remembered_child_widths` — the same stabiliser pattern, one level up. All
    // four are written/read ONLY inside `structural_placement` (layout), never
    // event-mutated; the overflow decision's repaint is carried by
    // `overflow_state` (classified above). Witness:
    // behav_c2_toolbar_sibling_relayout_no_spurious_overflow.rs.
    ("toolbar.rs", "remembered_available_width", Benign::Cache), // RefCell<f32> — last GENUINE corrected post-gap-fold overflow budget (the decision SSOT), substituted when a re-visited Auto node solves degenerate (~0) so ample-width toolbars never spuriously collapse.
    ("toolbar.rs", "remembered_own_height", Benign::Cache), // RefCell<f32> — last genuine own-box height, substituted on the same degenerate passes so the own_size pin never collapses to ~0.
    (
        "toolbar.rs",
        "remembered_solved_to_bare_content",
        Benign::Cache,
    ), // RefCell<bool> (F4 TASK 1a) — bare-content-vs-parent-constraint classification made while the solve is FRESH and consumed on degenerate passes (replaces a stale cross-moment width equality).
    ("toolbar.rs", "last_placed_child_widths", Benign::Cache), // RefCell<Vec<f32>> — widths stamped at the last placement, read next pass by the reflowed[] discriminant to distinguish a genuine re-flow from the stripped-Absolute readback artifact.
    // ── tree (model reorder reaches one-state via mark_pending_paint) ─
    ("tree/widget.rs", "model", Benign::PairedOneState), // P4.5.2: move_node reorder -> mark_pending_paint
    ("tree/widget.rs", "active_drag", Benign::Handle),   // drag-in-flight scratch
    // Idle-skip hardening: canonical arena id stored by the
    // `__bind_widget_id` override; read by the `DropTarget::on_drop`
    // reorder arm to mark the Tree paint-dirty (PaintOnly pending entry)
    // so the post-drop frame is NOT steady-idle-skipped. The id is a
    // handle (set once at insert, never paint state itself); the paint
    // state lives in the model + the P4.5.2 one-state routing this id
    // feeds. Witness: damage_idle_skip_tree_reorder_paints.rs.
    // §43 `Tree::on_drop` — the installed external-DragPayload drop
    // handler closure (`Rc<RefCell<Option<Rc<dyn Fn(..)>>>>`, the
    // breadcrumb `on_drop` idiom). Set once by the builder; the drop
    // dispatch reads it and mutates NO tree state (pure app
    // notification — the handler mutates the app's domain model, whose
    // own signal writes carry the repaint). Witness:
    // behav_s43_tree_on_drop_payload.rs.
    ("tree/widget.rs", "mounted", Benign::Handle), // card w6-07b: Cell<Option<MountedNode>> the (Copy) handle bound in Widget::mount — a Cell because mount takes &self; every mount, a remount included, overwrites it with the new node's handle, and a request through a handle whose node is gone is dropped by the window's drain (MountedNode's contract). It only QUEUES a reveal (MountedNode::reveal); it is never paint-read and never an event's paint trigger
    ("list_view.rs", "mounted", Benign::Handle), // card w7-15b: Cell<Option<MountedNode>> the (Copy) handle bound in Widget::mount (the tree/widget.rs::mounted shape) — the door `scroll_to_index` reveals its row through (MountedNode::reveal_content); it only QUEUES a reveal, never paint-read
    ("list_view.rs", "anchor_axis", Benign::Cache), // Previous committed columns/pitch for semantic reflow anchoring; layout/viewport publications own repaint.
    ("list_view.rs", "anchor_order", Benign::Cache), // Shared immutable prior key-order snapshot, used only to identify the leading anchor through simultaneous model changes.
    ("list_view.rs", "pending_anchor", Benign::Handle), // One deferred offset command consumed by the existing ScrollViewport commit/clamp owner.
    ("virtual_list/widget.rs", "rtl", Benign::Cache), // Committed layout direction, re-derived during structural placement from the runtime's direction publication.
    ("virtual_list/widget.rs", "tile_width", Benign::Cache), // Solved usable width after the runtime's scrollbar reservation; geometry history, never event state.
    ("infinite_scroll.rs", "observer", Benign::Handle), // Node-owned effect handle; teardown removes demand while the explicit operation scope owns requests.
    ("infinite_scroll.rs", "distance", Benign::Handle), // Build-time prefetch configuration, not paint state.
    ("infinite_scroll.rs", "allowance", Benign::Handle), // Build-time autofill limit; no event mutation or paint reads.
    ("collection_heights.rs", "state", Benign::Cache), // Bounded native measurements; the shared axis Signal publishes geometry changes.
    ("paged_collection.rs", "query", Benign::Handle), // Explicit provider request configuration; accepted data publishes only through the model's canonical channels.
    ("paged_collection.rs", "replace", Benign::Handle), // Last accepted operation's retry policy, not another async phase or paint value.
    ("table_view.rs", "mounted", Benign::Handle), // card w7-15b: Cell<Option<MountedNode>> the mount-bound handle (tree/widget.rs::mounted shape) — the door the row / column follows go through (reveal_content); only QUEUES a reveal, never paint-read
    ("sheet_view.rs", "axes", Benign::Handle), // card w6-05b3b: SheetQuadrant's shared row / column axis handles (the sheet's own Rc<RefCell<AxisMetrics>>) — read in the quadrant's placement and band gate to place its widget cells; written only by the sheet's divider drag, whose model write pairs the repaint
    ("sheet_view.rs", "mounted", Benign::Handle), // card w7-15b: Cell<Option<MountedNode>> the mount-bound handle (tree/widget.rs::mounted shape) — the door the active-cell follow and the edge autoscroll go through (reveal_content); only QUEUES a reveal, never paint-read
    ("column_view.rs", "mounted", Benign::Handle), // card w7-15b: Cell<Option<MountedNode>> the mount-bound handle (tree/widget.rs::mounted shape) — the door the column reveal goes through (reveal_content); only QUEUES a reveal, never paint-read
    ("code_area.rs", "ctx", Benign::Handle), // W6-04b3: stack-local CodeClipboard borrows dispatch EventCtx synchronously, never stored or paint-read; native edit supplies canonical state and damage.
    ("code_area.rs", "mounted", Benign::Handle), // card w7-15c: Rc<Cell<Option<MountedNode>>> the mount-bound handle shared with CodeAreaHandle — the door `scroll_to_line` and the find jump reveal through (reveal_content); only QUEUES a reveal, never paint-read
    ("rich_doc_area.rs", "mounted", Benign::Handle), // card w7-15c: Rc<Cell<Option<MountedNode>>> the mount-bound handle shared with every RichDocAreaHandle / DocQueryCore — the door `scroll_to_page` and the find jump reveal through (reveal_content); only QUEUES a reveal, never paint-read
    ("text_area.rs", "pressed_caret", Benign::InitFlag), // card w7-15c (ruling c): Cell<Option<usize>> the caret byte a press placed; read once by the preparation's follow-key branch to DISARM (`caret_follow` Signal ← None) instead of arming; the gated change is the `caret_follow` Signal, never paint-read
    ("rich_text_area.rs", "pressed_caret", Benign::InitFlag), // card w7-15c (ruling c): Cell<Option<usize>> the caret byte a press placed; read once by the preparation's follow-key branch to DISARM (`caret_follow` Signal ← None) instead of arming; the gated change is the `caret_follow` Signal, never paint-read
    // Card `w6-05b1`: the `("combobox.rs", "pointer_highlight")` row is pruned —
    // the `follow` skips the highlight the pointer rests on, read off the
    // runtime's item pointer state (no Cell remains).
    ("tree/widget.rs", "prepared_visible", Benign::Cache), // card w6-07b: Cell<Option<Option<(f32, f32)>>> the visible band, written ONLY in prepare_geometry from GeometryCtx::visible_rect — the Tree opts into geometry_uses_visible_rect, so the visible rect is part of its prepared-geometry key and a scroll of any viewport around it re-prepares it before paint; read by paint (the rows it fetches) and by the keyboard page; never event-mutated. Staleness is pinned by behav_44 a_tree_partly_scrolled_out_pages_by_its_visible_part_and_never_by_zero (a stale band pages by the old height)
    // ── P4.5.3 sweep reconcile (2026-07-08): classify the fields surfaced when
    //    the 41 previously-unenrolled widget modules joined MODULES + the
    //    interior-mutability fields that accreted on already-enrolled modules.
    //    Each row rubric-checked by a classifier + adversarial verifier pass.
    // ── rich_text_area ──
    ("rich_text_area.rs", "caret", Benign::TextModel), // Caret+selection cell installed by __register_text_model; keystroke edits route through the caret registry, not a paint trigger.
    ("rich_text_area.rs", "inner", Benign::TextModel), // Rc<RefCell<M>> shared-model handle on the RcRefCellModel adapter / handle structs; text-model plumbing, not paint-state (matches text_area::inner).
    ("rich_text_area.rs", "model", Benign::TextModel), // Rc<RefCell<M>> bound styled-text model; keystroke mutations route through the text/caret registries whose signal path schedules repaint (matches text_area::model).
    // ── correction_menu ──
    ("correction_menu.rs", "add_count", Benign::TestFixture), // Field of the RecordingStore mock inside #[cfg(test)] mod tests; not production widget state.
    ("correction_menu.rs", "ignore_count", Benign::TestFixture), // Field of the RecordingStore mock inside #[cfg(test)] mod tests; not production widget state.
    ("correction_menu.rs", "last_locale", Benign::TestFixture), // Field of the RecordingStore mock inside #[cfg(test)] mod tests; not production widget state.
    ("correction_menu.rs", "last_word", Benign::TestFixture), // Field of the RecordingStore mock inside #[cfg(test)] mod tests; not production widget state.
    // ── range_slider ──
    ("range_slider.rs", "focused_thumb", Benign::PairedOneState), // Keyboard thumb-selector set on Arrow/MouseDown; not read by paint; the stepped value repaint is carried by the paired value.set in write_thumb_raw.
    // ── sidebar ──
    ("sidebar.rs", "prior_anim_target", Benign::InitFlag), // Layout-diff scratch: structural_placement re-arms animate_to only on target change; the visible width is driven by visible/width Signals + animated_width (disclosure_g...
    // ── column_view ──
    ("column_view.rs", "last_path", Benign::Cache), // w5-24: the last derived path, read only by reconcile_path to find a vanished node's nearest live ancestor; paint reads the derived path, and the reselection is a write to the selection Signal.
    // ── row_cursor ──
    ("row_cursor.rs", "last_position", Benign::PairedOneState), // w5-24: where the cursor's key last stood, read only when that key vanishes to land on the nearest live row; not read by paint; the move repaints through the paired selection Signal write.
    // ── list_view ──
    // ── command_palette ──
    ("command_palette.rs", "_projection_effect", Benign::Handle), // Rc<RefCell<Option<EffectHandle>>> — holds the palette's registry-projection effect; never read, load-bearing only for its Drop.
    ("command_palette.rs", "item_renderer", Benign::Handle), // RefCell<Option<ItemRendererFn>> — §30 custom row-renderer closure; borrow_mut only in the builder, not on events.
    ("command_palette.rs", "items", Benign::Handle), // Cell<Signal<Vec<I>>> — holds the caller's item Signal handle, rebound only by the .items() builder; reactivity via the Signal.
    ("command_palette.rs", "matcher", Benign::Handle), // RefCell<PaletteMatcherFn> — §30 matcher closure; borrow_mut only in the .matcher() builder, never on an event.
    ("command_palette.rs", "max_results", Benign::Handle), // Cell<usize> — §30 result-cap config, set only by the .max_results() builder; not event-mutated paint-state.
    ("command_palette.rs", "visible_rows", Benign::Handle), // Cell<usize> — the results-viewport cap config (card api-tuning-consts; was MAX_VISIBLE_RESULT_ROWS), set only by the .visible_rows() builder and copied per open; not event-mutated paint-state.
    ("command_palette.rs", "placeholder", Benign::Handle), // RefCell<String> — builder-set placeholder text; borrow_mut only in .placeholder(), never on an event.
    ("command_palette.rs", "row_bounds", Benign::Cache), // RefCell<Vec<Rect>> — per-row screen bounds PUBLISHED BY prepare_geometry (w3-01 item 1 moved them out of paint), read by the MouseUp click + MouseMove hover hit-tests.
    ("command_palette.rs", "viewport_h", Benign::Cache), // Cell<f32> on RowExtents — the results viewport published by prepare_geometry; read by the keyboard page size and the highlight-into-view effect (w5-14a: the wheel clamp is the declared viewport's controller).
    // w7-15b: `command_palette.rs::content_h` retired — the reveal it fed is the engine's `follow`.
    ("command_palette.rs", "scores", Benign::Cache), // RefCell<Vec<MatchScore>> — per-row scores recomputed in recompute_filtered from query/items Signals; sibling of filtered.
    ("command_palette.rs", "shortcut", Benign::Handle), // RefCell<Option<Shortcut>> — the §30 toggle chord config; borrow_mut only in the shortcut builder, not on events.
    // ── IME-rework embedded search field (find_bar FB1 precedent): the
    // palette/combobox query row IS a real TextField child — these slots
    // hold/locate that child, they are not paint-state. The field's own
    // text/caret Signals carry every repaint. ──
    ("command_palette.rs", "search_field", Benign::Handle), // RefCell<Option<TextField<..>>> — pre-drain child slot; taken once by register_children into the arena, None afterward; never event-mutated.
    ("command_palette.rs", "search_field_id", Benign::Handle), // Cell<Option<WidgetId>> — arena id recorded at drain, read to route focus/paint to the child; an id, not paint-state.
    ("command_palette.rs", "results", Benign::Handle), // w6-05b2-ii: RefCell<Option<PaletteRows<I>>> — the results host's pre-drain child slot; taken once by register_children into the arena, None afterward; never event-mutated.
    ("command_palette.rs", "results_id", Benign::Handle), // w6-05b2-ii: Cell<Option<WidgetId>> — the results host's arena id recorded at drain, read by children / structural_placement; an id, not paint-state.
    ("table_view.rs", "pending", Benign::Handle), // w6-05b2-ii: RefCell<Vec<(C, Box<dyn Widget>)>> — a TableRowCells' cells until register_children mounts them (taken once, empty afterward); child widget instances, never event-mutated.
    ("table_view.rs", "cells", Benign::Handle), // w6-05b2-ii: RefCell<Vec<(C, WidgetId)>> — a TableRowCells' mounted cell ids by column (children / structural_placement / forget_child); ids, not paint-state.
    ("command_palette.rs", "_query_reset_effect", Benign::Handle), // Rc<RefCell<Option<EffectHandle>>> — keep-alive for the query→selected_index reset effect; written once at build.
    // ── color_picker ──
    // ── menu_widget ──
    ("menu_widget.rs", "painted_panel_shadow", Benign::Cache), // Cell<Shadow> (w3-02) — the panel drop shadow recorded first-act in paint from the resolved chrome, read ONLY by `paint_overflow` so the next frame's damage margin covers the shadow this menu really casts (theme `elevation.menu`, or a consumer `panel_style.shadow(..)`) instead of the retired palette-derived const. A paint -> damage-reservation cache, the `last_paint_bounds` sibling; never event-mutated, and the repaint it participates in is carried by the panel Signals the paint body already subscribes to.
    ("menu_widget.rs", "open_child_row", Benign::PairedOneState), // Rc<Cell<Option<usize>>> — submenu dedup/swap guard set in open_submenu; never read in paint, repaint rides the child popup mount + dismiss Signal.
    ("menu_widget.rs", "open_child_signal", Benign::Handle), // Rc<Cell<Option<Signal<bool>>>> — holds the live child's dismiss_when_open Signal handle for cascade teardown; not read in paint.
    ("menu_widget.rs", "close_grace", Benign::Handle), // RefCell<Option<TimerHandle>> (G96) — holds the pending submenu close-grace one-shot so it stays armed until it fires/cancels; a pure timer handle, never read in paint. The child teardown + trigger-row repaint the fired action drives ride the open_child_signal / open_child_row Signals, not this cell.
    // ── combobox ──
    // w7-15b: `combobox.rs::last_scrolled_hi` retired — the change guard is the engine's `follow`.
    // ── card w3-33: the trigger IS its field; the list opens through one door ──
    ("combobox.rs", "field_id", Benign::Handle), // Cell<Option<WidgetId>> — the trigger field's arena id, recorded once at register_children (pruned by forget_child); read to report children / place the field. An id, not paint-state (the NumberField field_id shape).
    ("combobox.rs", "list_id", Benign::Handle), // Cell<Option<WidgetId>> — the PopupWhen list host's arena id, recorded once at register_children (pruned by forget_child); an id, not paint-state. Opening/closing rides the `is_open` Signal the host subscribes to.
    ("combobox.rs", "list_effects", Benign::Handle), // RefCell<Vec<EffectHandle>> — owns the list's effects (typing opens it; an open list that filters to empty closes); disposed with the trigger, never read in paint.
    // ── font_picker ──
    ("font_picker.rs", "lazy_families", Benign::Handle), // Rc<RefCell<Option<Box<dyn Fn()->Vec<String>>>>> (via the `LazyFamilies` alias) — the one-shot DEFAULT-source builder closure (`|| available_font_families()`); `take()`n at most once on first open / first accessor read and cleared to None (also cleared by a `.families(..)` override). Holds a config closure, not paint-state; when it realizes, the repaint is carried by the sibling `families: Signal<Vec<String>>` set (G118).
    // ── time_picker ──
    // Card w5-116: `segment_rects` (the fixed H/M/S rects) became the three geometry caches below.
    ("time_picker.rs", "segments", Benign::Cache), // RefCell<Vec<(TimeField, Rect)>> — the format locale's time fields with their rects in visual order, written by prepare_geometry from the committed size, the direction and the format locale (peeked: paint subscribes to it and the geometry pass re-runs before every paint); read by paint and the wheel hit-test. The value ticks via the value Signal.
    ("time_picker.rs", "pending", Benign::PairedOneState), // Cell<Option<(TimeField, u8, Time)>> — card w5-122: a typed digit waiting for its second, mutated on KeyDown; never painted — the same keystroke writes the provisional value through the value Signal, which carries the repaint.
    ("time_picker.rs", "pressed", Benign::PairedOneState), // Cell<Option<TimeField>> — card w5-130: the segment a pointer press landed on, written by MouseDown and taken by the FocusGained it causes; never painted — the cursor Signal it seeds (on a focused picker set on the same press) carries the repaint.
    // ── slider ──
    // ── rich_text_field ──
    ("rich_text_field.rs", "caret", Benign::TextModel), // Rc<RefCell<Option<Caret>>> caret/selection installed by the text-model registry; keystroke mutations route through that registry's signal path (text_field.rs::caret pr...
    ("rich_text_field.rs", "inner", Benign::TextModel), // RichTextFieldHandle's Rc<RefCell<M>> clone of the bound styled-text model — shared-model handle plumbing, not a paint trigger (text_field.rs::inner precedent).
    ("rich_text_field.rs", "model", Benign::TextModel), // Rc<RefCell<M>> bound styled-text model; keystroke edits route through the text/caret registry whose signal path (version bump) schedules the repaint (text_field.rs::mo...
    // ── calendar_view ──
    ("calendar_view.rs", "rtl", Benign::Cache), // Cell<bool> the window's layout direction, prepared in prepare_geometry beside prev_rect/next_rect/day_cells (never written on an event); read in paint (chevron mirror, weekday column) and KeyDown (arrow keys follow the mirrored grid). A direction change re-prepares and repaints.
    // ── dropdown ──
    // w7-15b: `dropdown.rs::last_scrolled_sel` retired — the change guard is the engine's `follow`.
    ("dropdown.rs", "row_bounds", Benign::Cache), // RefCell<Vec<Rect>> per-row rects written in paint; read in MouseUp hit-test (combobox.rs::row_bounds precedent).
    // ── dial ──
    // ── virtual_list/widget ──
    // ── tooltip ──
    // ── theme_scope (with_theme C6/C7) ──────────────────────────────
    ("theme_scope.rs", "resolved", Benign::Cache), // Rc<RefCell<Option<Rc<ScopedTheme>>>> resolved-theme memo; invalidation/repaint carried by scope_layout_rev: Signal<u64> (C6 writes, C7 tracked-read).
    ("theme_scope.rs", "resolve_count", Benign::Handle), // Rc<Cell<u64>> post-dedup resolution counter read only by the #[doc(hidden)] __resolve_count test accessor (pinned by seam_theme_scope_exact_once_resolution); diagnostics, never paint-read (find_bar.rs::next_id precedent).
    // w4-07: the former shared inner handle is split by responsibility.
    ("tooltip.rs", "style", Benign::Handle), // Consuming font_size/bubble_style builders configure this carrier; reactive values inside it retain their normal Signal readers. No event writer.
    ("tooltip.rs", "mount_generation", Benign::InitFlag), // Mount epoch rejects completion from an earlier binding; target binding and due Signal carry visible state, never this counter alone.
    ("tooltip.rs", "request_identity", Benign::PairedOneState), // Derived target identity excludes delay. visible_target (paint/layout) and the deadline callback read it; target Signal changes drive its updates and invalidation, while due/actual delay remain Signals.
    ("tooltip.rs", "request_generation", Benign::PairedOneState), // Changed only with target identity; visible_target reads it to validate due. The same target Signal invalidates paint/layout, the request is reactive, and completion writes the due Signal.
    ("tooltip.rs", "gap", Benign::Cache), // Resolved spacing token copied only in layout_style_resolved and read by structural placement, whose API lacks ComputedStyle; no event writer or second rectangle cache.
    // ── number/mod ──
    // Launch-widgets heat, lane A — the search field (the NumberField §34 host shape).
    ("search_field.rs", "row", Benign::Cache), // Cell<f32> — the closed-field row, stamped from the cascade on every layout / measure pass; never event-written.
    ("search_field.rs", "field_id", Benign::TextModel), // Cell<Option<WidgetId>> — the embedded TextField's arena id, set in register_children, cleared in forget_child; id plumbing.
    ("search_field.rs", "field_handle", Benign::Handle), // Cell<Option<WidgetHandle>> — the embedded field's handle for focus requests, set beside field_id.
    ("search_field.rs", "handle", Benign::Handle), // RefCell<Option<TextFieldHandle>> — the embedded field's model handle (clear), set once at build.
    ("search_field.rs", "binding_effects", Benign::Handle), // RefCell<Vec<EffectHandle>> — owns the debounce bridge effects for disposal; not paint state.
    ("search_field.rs", "node_states", Benign::Handle), // MountBound<PseudoBits> — this node's produced pseudo-state source, bound at mount (the NumberField row).
    ("number/mod.rs", "binding_effects", Benign::Handle), // RefCell<Vec<EffectHandle>> — owns substrate blur/bridge effect handles for disposal; not paint-state.
    ("number/mod.rs", "field_id", Benign::TextModel), // Cell<Option<WidgetId>> — embedded TextField's arena id; substrate-mode discriminator/id plumbing, set in register_children, not an event mutation.
    ("number/mod.rs", "is_disabled", Benign::Handle), // RefCell<MaybeSignal<bool>> — builder-set disabled config carrier (a MaybeSignal); read via peek gate, not event-mutated paint state.
    ("number/mod.rs", "editing", Benign::PairedOneState), // Cell<bool> (w5-88) — the substrate field is being edited: set true on the focus-gain edge and false on the blur edge by the has_focus_signal root_effect, read ONLY by CommitEngine::shown_text to pick grouped (at rest) vs ungrouped (editing) text. Paint never reads it; every text it selects is written through the paired `text` Signal.set on the same edge.
    ("number/mod.rs", "bridged", Benign::PairedOneState), // Cell<Option<Option<T>>> — the value the text was last derived from or committed as: written by a commit (`apply_value`) and by the value→text bridge effect, read ONLY by that bridge to decide whether a read is a change. Paint never reads it; the text it gates is written through the paired `text` Signal.set.
    ("number/mod.rs", "last_valid", Benign::TextModel), // RefCell<String> — §34 parse-failure revert target; commit writes it, on failure the text Signal.set carries repaint; not read by paint.
    ("number/mod.rs", "locale", Benign::Handle), // RefCell<Locale> — builder-set parse/format config; read on commit/paint-format, written only by the locale() builder, not on events.
    ("number/mod.rs", "locale_explicit", Benign::Handle), // Cell<bool> (nw11) — build-time config flag set true ONLY by the .locale() builder; read in effective_locale to DECIDE explicit-static vs locale-REACTIVE (format_locale_signal) resolution. Never event-mutated; the reactive default's repaint is carried by the format_locale_signal it gates. Sibling to `locale` above (min/max/precision precedent).
    ("number/mod.rs", "min", Benign::Handle), // Cell<Option<T>> — builder-set clamp bound; read on commit, written only by the min() builder, never in an event handler.
    ("number/mod.rs", "origin", Benign::Handle), // Cell<Option<T>> — set only by the consuming origin() builder; read when a step establishes an absent value, whose value Signal carries repaint.
    ("number/mod.rs", "max", Benign::Handle), // Cell<T> — builder-set clamp bound; read on commit, written only by the max() builder, never in an event handler.
    ("number/mod.rs", "precision", Benign::Handle), // Cell<Option<u8>> — builder-set format config; read on commit/format, written only by the precision() builder, not on events.
    ("number/mod.rs", "shake", Benign::Animation), // RefCell<Option<ShakeAnim>> — holds an Animated<f32> shake track; paint reads via subscribing .get(), each tick self-schedules through the animation registry.
    ("number/mod.rs", "step", Benign::Handle), // Cell<T> — builder-set step config; read on stepper/scroll commit, written only by the step() builder, not on events.
    // ── text ──
    // ── date_time_picker ──
    // ── breadcrumb ──
    // ── splitter ──
    ("splitter.rs", "focused_seam", Benign::PairedOneState), // Keyboard seam-selector set on Arrow/MouseDown (A3-21); never read by paint (feeds focused_seam_clamped/fraction on the event + a11y paths only); the divider repaint is carried by the paired position Signal set. Mirrors range_slider::focused_thumb.
    ("splitter.rs", "last_seam_press", Benign::InitFlag), // Cell<Option<usize>> — pure event-local seam latch for the click_count collapse pairing (U6-16; was `last_click` with an Instant); never read reactively or by paint (collapse repaint carried by sizes.set).
    // ── disclosure_group ──
    ("disclosure_group.rs", "header_widget", Benign::Handle), // RefCell<ChildSlot> — mounted custom header host; its content owns ordinary interaction and style.
    // ── inline_file_picker ──
    ("inline_file_picker.rs", "children_cache", Benign::Cache), // Rc<RefCell<HashMap>> lazy children cache populated in children() from read_dir; live_watch evict carries enqueue_pending_widget_dirty + mark_pending_paint on the same ...
    ("inline_file_picker.rs", "effects", Benign::Handle), // RefCell<Vec<EffectHandle>> — retains subscribed effect handles alive; not read by paint, pure lifetime plumbing.
    ("inline_file_picker.rs", "next_id", Benign::Handle), // RefCell<u64> monotonic assigned-id counter minted in children(); id-minting plumbing, never paint-read (matches allowlisted find_bar.rs::next_id).
    ("inline_file_picker.rs", "nodes", Benign::Cache), // Rc<RefCell<HashMap>> per-id node data populated in children() from read_dir; paint reads via leaked snapshot, repaint carried by Tree signals; handle() only reads it. ...
    ("inline_file_picker.rs", "read_dir_spy", Benign::TestFixture), // Rc<RefCell<Vec<PathBuf>>> spy log of read_dir calls, read only via the #[cfg(__test-support)] file_system_calls_for_test accessor; never paint-read — a test observable, ...
    ("inline_file_picker.rs", "watch_signals", Benign::Handle), // Rc<RefCell<HashMap<PathBuf,Signal<Option<FsEvent>>>>> — armed-watch events Signals keyed by dir for the test-trigger seam; Copy signal handles, never paint-read.
    ("inline_file_picker.rs", "watches", Benign::Handle), // RefCell<HashMap<PathBuf,FsWatch>> — retains OS watch RAII handles to keep them armed; lifetime plumbing, written only in arm_watch, never paint-read.
    // ── find_bar ──
    ("find_bar.rs", "last_find_inputs", Benign::Cache), // Participant revision/text fingerprint gates recomputation only; published matches/current_index Signals own painted state.
    ("find_bar.rs", "highlighted_owner", Benign::Handle), // Resolver retained solely to retire the old participant highlight; not paint-read. The participant owns highlight damage and matches/current_index Signals own bar damage.
    ("find_bar.rs", "last_recomputed_query", Benign::Cache), // RefCell<Option<String>> caches the query `matches` was last recomputed for; written at the recompute_matches chokepoint, read only to gate re-recompute (never paint-re...
    ("find_bar.rs", "pending_action", Benign::InitFlag), // Cell<Option<PendingFindAction>> one-shot button action set in hit_test_click, drained by runtime apply_pending_action; not paint-read, the op it runs writes matches Si...
    ("find_bar.rs", "replace_field", Benign::TextModel), // RefCell<Option<TextField<EditHistory>>> embedded replace field owned inline until drained into arena; keystrokes route through the field's own text/caret registries, n...
    ("find_bar.rs", "replace_field_id", Benign::TextModel), // Cell<Option<WidgetId>> drained replace-field arena id, written in overlay_register_children (mount hook), read as focus-gate key; id plumbing for the embedded editable...
    ("find_bar.rs", "search_field", Benign::TextModel), // RefCell<Option<TextField<EditHistory>>> embedded search field (query SSOT) owned inline until drained into arena; keystrokes route through the field's text/caret regis...
    ("find_bar.rs", "search_field_id", Benign::TextModel), // Cell<Option<WidgetId>> drained search-field arena id, written in overlay_register_children (mount), read as focus-gate/auto-focus key; id plumbing for the embedded edi...
    // ── find_bar (findable-v2 C3/C4 — page-scope engine) ────────────
    ("find_bar.rs", "scope", Benign::Handle), // Cell<FindScope> search-reach config knob (Page vs FocusedTarget); each recompute reads it, and the recompute's own matches/current_index Signal writes carry the repaint.
    ("find_bar.rs", "match_owners", Benign::Handle), // RefCell<Vec<MatchOwner>> per-flat-match Findable-resolver map rewritten in lock-step with `matches` (a Signal); explicitly NOT paint-read (the painted counter reads matches.len() + current_index only) — resolver registry, not paint-state.
    ("find_bar.rs", "fallback_highlight", Benign::PairedOneState), // Cell<Option<WidgetId>> fallback-match ring-paint SSOT written only inside highlight_current, whose callers (next/prev/recompute) write current_index/matches Signals on the SAME event — the repaint rides the one-state channel (scroll drag-state precedent).
    // ── date_picker ──
    ("date_picker.rs", "popup_sub", Benign::Handle), // RefCell<Option<Subscription>> — the live `CalendarView::day_activated` Event subscription for the currently-open calendar popup (owner ruling #1 replaced the on_change closure); replaced per popup build, dropped with the picker. A subscription handle, not paint-state — the dismiss it drives rides `is_open: Signal`.
    // ── scroll ──
    // w7-15b: `scroll.rs::follow_armed` retired — the stuck state is the engine's `stick_to_end`.
    // ── table_view ──
    // ── grid_cell_editor (Phase 7.7 GR6, V02-B2R genuine in-cell TextField) ──
    ("grid_cell_editor.rs", "selection", Benign::PairedOneState), // Rc<RefCell<Selection2D>> the host's SHARED 2D grid selection, held by the mounted GridCellEditor host so a commit advances the grid `active` cell in the nav direction; the ONLY write (commit_cell's move_active) pairs SignalRuntime::mark_pending_paint_broadcast() on the SAME commit event (sheet_view.rs's selection row's exact discipline). The live edit buffer is a `Signal<String>` (the child TextField's two-way binding) — the one-state channel — so it declares NO Cell/RefCell.
    ("grid_cell_editor.rs", "field", Benign::Handle), // RefCell<Option<TextField<EditHistory<openapp_text::GapBuffer>>>> holds the child TextField instance INLINE until register_children drains it (take once) into the arena; a child-widget instance carrier (the composite inline-children idiom), never event-mutated, never paint-read.
    ("grid_cell_editor.rs", "field_id", Benign::Handle), // Cell<Option<WidgetId>> the child TextField's arena id, stamped once at register_children and read by children() to expose the child to the tree walk; an id sink (the Handle "holds an id" case), never event-mutated.
    // ── sheet_view (Phase 7.7 GR6) ──
    ("sheet_view.rs", "selection", Benign::PairedOneState), // Rc<RefCell<Selection2D>> the 2D PULL selection; the only event write (row-header MouseDown at sheet_view.rs:866) pairs SignalRuntime::mark_pending_paint_broadcast() on the SAME event, so the highlight repaint reaches the one-state channel.
    ("sheet_view.rs", "col_drag", Benign::PairedOneState), // Cell<Option<ColHeaderDrag>> in-flight column-divider resize drag-state (the TableView drag_state shape): set on divider MouseDown, read in MouseMove to route the width into model.set_col_width — which pairs mark_pending_paint_broadcast() — and cleared on MouseUp; never paint-read itself.
    ("sheet_view.rs", "row_drag", Benign::PairedOneState), // Cell<Option<RowHeaderDrag>> the ROW-axis mirror of col_drag (V02-D): set on a row-header-divider MouseDown, read in MouseMove to route the height into model.set_row_height — which pairs mark_pending_paint_broadcast() — and cleared on MouseUp; never paint-read itself.
    ("sheet_view.rs", "body_drag", Benign::PairedOneState), // Cell<Option<GridCell>> in-flight pointer drag-SELECT latch (F1, the col_drag/row_drag shape): set on a body-cell MouseDown, read in MouseMove to route the clamped pointer cell into Selection2D::extend_to — whose selection write pairs mark_pending_paint_broadcast() on the SAME event (the selection row's discipline) — and cleared on MouseUp; never paint-read itself.
    ("sheet_view.rs", "fill_drag", Benign::PairedOneState), // Cell<Option<FillDrag>> the in-flight fill-handle drag (F2): set on a grip MouseDown, target extended in MouseMove — which pairs mark_pending_paint_broadcast() on the SAME event — committed + cleared on MouseUp. Paint DOES read it (the live target-range preview outline), which is exactly why every event write pairs the broadcast: the one-state channel schedules the frame that re-reads the latch.
    ("sheet_view.rs", "cols", Benign::PairedOneState), // RefCell<AxisMetrics> the SHARED paint column axis (cells, gridlines, and header labels all read it in paint); its ONLY event write is the divider-drag MouseMove mirror of model.set_col_width's clamped result (the col_drag path above), which pairs mark_pending_paint_broadcast() on the SAME event — the selection row's exact discipline. FT-10 promoted the axis to RefCell so the p7-7-51 width metadata becomes visible geometry; the model stays the width SSOT (owns clamp/coercion), this axis mirrors its clamped result.
    ("sheet_view.rs", "rows", Benign::PairedOneState), // RefCell<AxisMetrics> the ROW-axis mirror of cols (V02-D): the SHARED paint row axis (cells, gridlines, and row-number labels all read it in paint); its ONLY event write is the row-divider MouseMove mirror of model.set_row_height's clamped result (the row_drag path above), which pairs mark_pending_paint_broadcast() on the SAME event. V02-D promoted the row axis to RefCell (as FT-10 did for cols) so the row-height metadata becomes visible geometry; the model stays the height SSOT (owns clamp/coercion), this axis mirrors its clamped result.
    ("sheet_view.rs", "edit_anchor", Benign::Cache), // Rc<Cell<Option<Rect>>> the last-painted editing-cell screen rect (V02-B2), written ONLY in paint() (frozen-aware, force-pinned), read by the GridEditControl::anchor closure so the runtime commits the mounted editor's overlay bounds; a layout/paint geometry cache (the last_paint_bounds idiom), never event-mutated.
    ("sheet_view.rs", "last_pointer", Benign::PairedOneState), // Rc<Cell<Point>> the last window-local pointer of a latched F1/F2 drag: written on body MouseDown/MouseMove, read ONLY by the edge auto-scroll driver (arm_autoscroll's interval) to keep scrolling toward the still pointer with no further events. Never paint-read itself; the writing MouseMove already pairs mark_pending_paint_broadcast() for its same-event selection extend, and each driver step that consumes it pairs the broadcast on its scroll/selection write — the col_drag/body_drag "never paint-read itself" discipline.
    ("sheet_view.rs", "autoscroll_timer", Benign::Handle), // Rc<RefCell<Option<IntervalHandle>>> the F1/F2 edge auto-scroll repeating-interval back-patch slot (the scrollbar_autohide timer shape): armed when a latched drag's pointer leaves the painted bounds, self-disabled on re-entry / extent-pin / MouseUp, and scope-swept-cancelled at teardown; a timer handle, not paint-state.
    ("sheet_view.rs", "timer", Benign::Handle), // Weak<RefCell<Option<IntervalHandle>>> the AutoScrollTimerCanceller's weak view of autoscroll_timer (the scrollbar_autohide AutohideTimerCanceller shape): homed in the construction scope via a persisted effect, its Drop clears the timer slot at scope teardown so a zombie frame can never fire the driver against a disposed scope. A cancellation handle, not paint-state.
    // ── field_paragraph_cache ──
    ("field_paragraph_cache.rs", "slot", Benign::Cache), // RefCell<CacheState> (tt-3: the stamped display fold + its DisplayMap memo keyed on model revision + fold + the paragraph) — the per-field laid-out-paragraph cache written in get_or_build (from paint/layout), keyed on the full rendering-input fingerprint...
    // ── text_area ──
    // ── text_field ──
    // ── tab_panel ──
    // ── tab_panel tear-off (§A.1.7 `TearState` — the documented drag-
    //    substrate "state convention" (drag.rs:106-113): an Rc-shared cell
    //    between the widget and the 'static arena-registered drag/drop
    //    closures, which cannot borrow the widget. Classified in passing by
    //    the code-area-scaffold branch: the tear-off commit (0548659e4)
    //    landed these unclassified. Repaint during a tear is carried by the
    //    drag substrate's own channel, not these cells.) ─────────────────
    ("tab_panel.rs", "values", Benign::Handle), // tab values in declaration order — registry mirror for the detach body
    ("tab_panel.rs", "armed", Benign::PairedOneState), // press-armed tab value read by the payload-snapshot closure at threshold-cross
    ("tab_panel.rs", "pressed_close", Benign::InitFlag), // Where the press began, set on MouseDown and taken on MouseUp to decide whether the release closes a tab; closed_event and the closed Signal carry the repaint. Never paint-read.
    ("tab_panel.rs", "promoted", Benign::PairedOneState), // Cell<bool> tear-gesture latch (S3 415ca1d72): set by the payload-snapshot closure at threshold-cross, cleared on every fresh press, consumed by the MouseUp arm to refuse a click-select after a refused tear drop; the selection Signal is the one-state carrier; never paint-read.
    ("tab_panel.rs", "pressed_beside", Benign::PairedOneState), // Whether the held press began beside the tabs: set on every press, taken by the release, which then selects through the selection Signal; never read by paint.
    ("tab_panel.rs", "frame", Benign::Cache), // panel frame from the most recent paint — tear-zone geometry, re-derived each paint
    // ── notification_banner ──
    ("notification_banner.rs", "cached_message", Benign::Cache), // Signature-keyed message paragraph cache rebuilt ONLY in paint (nb:337) from message.get()/theme; re-derived from reactive inputs, never event-mutated.
    ("notification_banner.rs", "anim", Benign::Animation), // RefCell<Option<BannerAnim>> (nw7) — lazily paint-minted entrance/exit slide holding an Animated<f32> (Toast ActiveToast idiom); the Animated registers on SignalRuntime::has_pending() (animation registry schedules its own frames), so the slide is NOT a one-state paint trigger. Same class as progress::sweep / number::shake.
    ("notification_banner.rs", "last_band_h", Benign::Cache), // G44a: band height cached at layout (:483) / measure_context (:932) from the band_metrics(theme) SSOT, read ONLY by paint_overflow to un-cull the collapsed hidden slot + cover the slide ink; re-derived every solve from theme inputs, never event-mutated — repaint rides the visible Signal + the anim Animated. (Enrolled post-land; the G44a landing raced this sweep — preexisting-RED at base 205144a4a.)
    // ── caret_edit ──
    ("editor/caret_edit.rs", "model", Benign::TextModel), // EditTarget's borrowed &Rc<RefCell<M>> bound-model view for the shared caret-edit free fns (ce:76); keystroke mutations route through caret/model registries, not a pain...
    ("editor/selection.rs", "active", Benign::PairedOneState), // Shared move/release gate; canonical caret/selection writes carry damage, never read by paint.
    ("editor/selection.rs", "granularity", Benign::PairedOneState), // Press unit; consumed only by the shared selection extension, never paint-read.
    ("editor/selection.rs", "origin", Benign::PairedOneState), // Native-position pivot; consumed only with the canonical selection write and its damage tail.
    ("editor/selection.rs", "press", Benign::InitFlag), // ClickTolerance (w5-88), ONE shared cell for the four drag-extending editors (text_field / text_area / rich_text_field / rich_text_area `click` field): written by each editor's Left MouseDown (`arm`) and latched to None by the extend wrapper (`left_tolerance`, MouseMove-while-held + MouseUp) once the pointer leaves DRAG_THRESHOLD_PX; read ONLY there to decide whether to extend. Paint never reads it; the extend it gates repaints through the caret Signal + damage_caret/damage_selection.
    // ── lcd_display ──
    // ── P4.5.3 reconcile addendum (2026-07-08): fields from the concurrent
    //    G8/G9/G10 landings + two find_highlight scaffolds the first sweep missed.
    (
        "disclosure_group.rs",
        "pending_measured_body_height",
        Benign::Cache,
    ), // Layout-measure scratch: body height staged during measure, moved into the animated-height channel by the commit-walk hook; re-derived each layout.
    ("segmented_control/mod.rs", "last_selected", Benign::Cache), // Paint-time previous-selection diff scratch, re-derived from the selected Signal each paint; the indicator slide repaint is carried by the Animated.
    ("segmented_control/mod.rs", "last_target", Benign::Cache), // G68 twin of `last_selected`: paint-time previous TARGET-RECT diff scratch, re-derived from `target_rect` each paint, used only to tell a pure-layout move (snap_to) from a selection change (animate_to). Paint never reads it as state and no repaint hangs off it — the indicator's own Animated<Rect> carries every frame.
    (
        "segmented_control/mod.rs",
        "snapped_initial",
        Benign::InitFlag,
    ), // One-shot first-paint snap flag: gates snap-to-initial vs animate; the indicator position is driven by the slide Animated, not this flag.
    // ── P4.5.3 reconcile addendum (2026-09-11, card C4): the prepared-
    //    interaction-geometry fields introduced by the geometry-unification
    //    landing (b46801d00 "Unify widget cursor declarations and prepared
    //    interaction geometry"). Per docs/geometry-ownership.md, each is a
    //    DERIVED OUTPUT of the preparation phase — "their sole writer is the
    //    preparation phase; they are derived outputs, not competing owners of
    //    layout bounds", re-derived from the already-reactive bounds/model/
    //    props Signals the paint body subscribes to, and CONSUMED (never
    //    produced) by paint + the regional hit queries. The per-field audit
    //    (card C4) confirmed every mutation site is in
    //    prepare_geometry / prepare_detached_geometry / prepare_text_geometry /
    //    prepare_paint_geometry / structural_placement / layout / paint /
    //    preedit_shape — NONE mutate on an input event — so none is the SA95
    //    one-state GAP shape (paint_affecting ∧ mutated_on_event ∧
    //    ¬reaches_one_state). All are Benign::Cache. (Enrolled post-land; the
    //    b46801d00 landing raced this sweep — preexisting-RED at base
    //    7a3d8eae1.)
    ("chip/chip_widget.rs", "pressed_dismiss", Benign::InitFlag), // Whether the press began on the dismiss glyph, set on MouseDown and taken on MouseUp to decide between dismiss, click and neither. Never paint-read.
    ("chip/chip_widget.rs", "prepared_dismiss", Benign::Cache), // Cell<Rect> standalone dismiss-glyph region, written ONLY in prepare_geometry from dismiss_rect_in(bounds); read by paint (:632) + hit-test (:682). Re-derived each prepare from committed bounds; the enable/label repaint rides the props Signals.
    // w6-05b2-ii: `combobox.rs::prepared_rows` is gone — the custom rows are mounted nodes (`ItemRows`).
    ("combobox.rs", "pitch", Benign::Cache), // w6-05b2-ii: Rc<Cell<f32>> the custom rows' pitch, written ONLY in structural_placement from the cascade's row metrics; read by the rows' window gate (a derived over the scroll offset / viewport). Re-derived each placement, never event-mutated.
    ("rich_doc_area.rs", "preedit_cache", Benign::Cache), // RefCell<Option<(PreeditParagraphKey, Rc<LaidOutParagraph>)>> keyed IME-composition shaped-paragraph cache, written ONLY in preedit_shape (:6631 take / :6666 set — called from paint/prepare_geometry/caret_view_geometry), re-derived on a key mismatch; the composition repaint is carried by the `preedit` PairedOneState arm's caret-block damage. preedit_engine's shaping-cache sibling.
    ("slider.rs", "prepared_track", Benign::Cache), // Cell<SliderGeometry> track/thumb/readout geometry, written ONLY in prepare_geometry (:1126) from the pure track solver over committed bounds; consumed by paint (:594) + drag mapping (:833). Re-derived each prepare; value repaint rides the value Signal.
    ("text_area.rs", "prepared_geometry", Benign::Cache), // RefCell<Option<PreparedTextArea>> shaped-text/caret/scroll geometry, written ONLY in prepare_text_geometry (:1564 — called from paint + prepare_geometry) from the authoritative shaped-text object; consumed by paint + caret/selection/hit queries (:3266). Re-derived from the reactive model/version.
    ("text_field.rs", "prepared_geometry", Benign::Cache), // RefCell<Option<PreparedTextField>> shaped-text/caret/scroll geometry, written ONLY in prepare_text_geometry (:2594 — called from paint + prepare_geometry) from the shaped-text object; consumed by paint (:1726) + caret/selection/hit queries (:3215). text_area's twin.
    ("dial.rs", "prepared_dial", Benign::Cache), // Cell<(Point,f32)> center+radius, written ONLY in prepare_geometry (:728) from Self::geometry(bounds); consumed by paint (:381/:529) + rotary drag (:616). Re-derived each prepare; value repaint rides the value Signal.
    ("notification_banner.rs", "prepared_actions", Benign::Cache), // Cell<(Rect,Rect)> dismiss+action regions, written ONLY in prepare_geometry (:824) from dismiss_rect/action_rect over committed bounds; read by paint (:621/:654) + click routing (:872/:883). Re-derived each prepare.
    (
        "notification_banner.rs",
        "last_prepared_visible",
        Benign::Cache,
    ), // Cell<Option<bool>> visibility bit as of the PREVIOUS prepare, written/read ONLY in prepare_geometry (:835 replace) to detect the show/hide transition edge and kick the slide Animated; re-derived from visible.get(). Exact analogue of the paint-time `last_visible` row (b46801d00 moved the edge-kick into prepare); the transition repaint is carried by the anim Animated + the caller-owned visible Signal, not this cell.
    ("range_slider.rs", "prepared_track", Benign::Cache), // Cell<(f32,f32)> track start+length, written ONLY in prepare_geometry (:814) from Self::horizontal_track(bounds); consumed by paint (:412/:449) + thumb drag (:701). Re-derived each prepare; value repaint rides the low/high value Signals.
    ("rich_text_area.rs", "prepared_geometry", Benign::Cache), // RefCell<Option<PreparedRichTextArea>> shaped-text/caret/scroll geometry, written ONLY in prepare_text_geometry (:1414/:1517) from the authoritative shaped-text object; consumed by paint + caret/selection/hit queries (:2594). Re-derived from the reactive model/version. text_area's rich twin.
    ("rich_text_field.rs", "prepared_geometry", Benign::Cache), // RefCell<Option<PreparedRichTextField>> shaped-text/caret/scroll geometry, written ONLY in prepare_text_geometry (:1229/:1348); consumed by paint + caret/selection/hit queries (:2310). text_field's rich twin.
    // w6-05b2-ii: `table_view.rs::prepared_cells` is gone — a table's rows are mounted nodes (`ItemRows`, one `TableRowCells` per row).
    ("table_view.rs", "band_pitch", Benign::Cache), // w6-05b2-ii: Rc<Cell<f32>> the row pitch, written ONLY in structural_placement from the cascade; read by the band gate (a derived over row count / offset / viewport). Re-derived each placement, never event-mutated.
    // w6-05b2-i: `virtual_list/widget.rs::prepared_rows` is gone — the rows are mounted nodes (`ItemRows`).
    ("sheet_view.rs", "prepared_grid", Benign::Cache), // RefCell<Option<PreparedSheetGeometry>> frozen-viewport layout + editor anchor, written ONLY in prepare_geometry (:3091, change-guarded) from the row/column axes + scroll inputs; consumed by paint (:2577/:2761) + hit queries. Re-derived from the reactive axes/scroll, never event-mutated.
    // w3-08: every writer below is prepare_geometry(ctx.direction), never an
    // event mutation. Runtime::set_direction invalidates mounted layout before
    // these context-free geometry consumers run; the cell owns no repaint state.
    // w5-82: the header type the cascade-carrying passes resolved (layout,
    // prepare_geometry, paint — each through `resolve_bands`, change-guarded),
    // shared with the auto-scroll driver; the context-free hit tests and the
    // AX window read the header bands off it. Paint re-resolves from its own
    // cascade; no event writes it.
    ("chip/group.rs", "targets", Benign::Handle), // Mounted native Chip activation/focus handles; ChipGroup's items Signal owns token values.
    ("chip/group.rs", "requester", Benign::Handle), // Runtime FocusRequester lease for native token navigation.
    ("chip/group.rs", "exit", Benign::Handle), // Host callback to return from the native tokens to the existing query editor.
    ("canvas_editor.rs", "timer", Benign::Handle), // EdgePan owns the shared EdgeScrollTicker lease; steps still publish through SceneView's original camera Signal.
    ("combobox.rs", "input", Benign::Handle), // Shared attachment of the mounted native TextField InputHandle; no second text value or composition state.
    // PR #225: precise native composition, projection and lifecycle cells.
    ("edge_scroll.rs", "timer", Benign::Handle), // The shared runtime IntervalHandle lease, cancelled by the owner; timer steps write the original scroll/camera Signal.
    ("kanban_board/mod.rs", "alive", Benign::InitFlag), // Final-owner teardown latch; retained commands refuse after unmount, never painted.
    ("kanban_board/mod.rs", "focus", Benign::Handle), // Native FocusRequester lease; the runtime remains the focus-state owner.
    ("pivot_view.rs", "alive", Benign::InitFlag), // Final-owner teardown latch; retained commands refuse after unmount, never painted.
    ("pivot_view.rs", "focus", Benign::Handle), // Native FocusRequester lease; the runtime remains the focus-state owner.
    ("scheduler_view/mod.rs", "alive", Benign::InitFlag), // Final-owner teardown latch; retained commands refuse after unmount, never painted.
    ("scheduler_view/mod.rs", "focus", Benign::Handle), // Native FocusRequester lease; the runtime remains the focus-state owner.
    ("token_field.rs", "alive", Benign::InitFlag), // Final-owner teardown latch; retained commands refuse after unmount, never painted.
    ("token_field.rs", "focus", Benign::Handle), // Native FocusRequester lease; the runtime remains the focus-state owner.
    ("kanban_board/mod.rs", "policy", Benign::Handle), // Build-time host validation closure; no paint state.
    ("kanban_board/mod.rs", "targets", Benign::Handle), // Native ButtonActivation handles keyed by semantic occurrence/card; rows own their native controls.
    ("kanban_board/mod.rs", "pending_focus", Benign::Handle), // One deferred native-focus command, consumed when the mounted target is available.
    ("kanban_board/mod.rs", "active", Benign::Handle), // Typed native-drag identity/revision for pinning; drag/drop and scroll publications drive layout.
    ("kanban_board/mod.rs", "mounted", Benign::Handle), // Mounted surface node for reveal requests; the runtime owns the scroll.
    ("scheduler_view/mod.rs", "policy", Benign::Handle), // Build-time host validation closure; no paint state.
    ("scheduler_view/mod.rs", "targets", Benign::Handle), // Native ButtonActivation handles keyed by semantic occurrence/card; rows own their native controls.
    ("scheduler_view/mod.rs", "pending_focus", Benign::Handle), // One deferred native-focus command, consumed when the mounted target is available.
    ("scheduler_view/mod.rs", "active", Benign::Handle), // Typed native-drag identity/revision for pinning; drag/drop and scroll publications drive layout.
    ("scheduler_view/mod.rs", "mounted", Benign::Handle), // Mounted surface node for reveal requests; the runtime owns the scroll.
    ("scheduler_view/mod.rs", "scroll", Benign::Handle), // Viewport controller handle: the scheduler's own or the up-front handle's, replaced only before insert; its Signals carry the scroll state.
    ("scheduler_view/mod.rs", "locale", Benign::Handle), // Build-time format-locale override; read when a label is formatted.
    ("kanban_board/mod.rs", "template", Benign::Handle), // Build-time application card factory.
    ("kanban_board/mod.rs", "width", Benign::Handle),    // Build-time card width configuration.
    ("kanban_board/mod.rs", "height", Benign::Handle),   // Build-time card height configuration.
    ("kanban_board/mod.rs", "metrics", Benign::Cache), // Prepared lane/card geometry, recomputed in layout from document and typography inputs.
    ("pivot_view.rs", "table_id", Benign::Handle), // Attached native TableView identity publication, repointed only for a generated schema replacement.
    ("pivot_view.rs", "pending_focus", Benign::Handle), // Single focus handoff request across a schema replacement, consumed in geometry preparation.
    ("pivot_view.rs", "measures", Benign::PairedOneState), // Offered measure catalog folded from the accepted spec; every change republishes the sibling `measure_options` Signal the editor reads.
    ("scheduler_view/mod.rs", "next_id", Benign::Handle), // Monotonic new-occurrence identity high-water mark; never painted.
    ("scheduler_view/mod.rs", "editor", Benign::Handle), // Existing Property session handle; its draft/error Signals carry UI state.
    ("scheduler_view/mod.rs", "preview", Benign::Handle), // Gesture base and last checked command; DocumentSession draft Signal carries previews.
    ("scheduler_view/mod.rs", "snap", Benign::Handle), // Build-time elapsed gesture snap configuration.
    ("scheduler_view/mod.rs", "hour_height", Benign::Handle), // Build-time elapsed axis configuration.
    ("scheduler_view/mod.rs", "layout", Benign::Cache), // Prepared placement map rederived from reactive occurrence projection, viewport, mode and typography.
    ("scheduler_view/mod.rs", "layout_key", Benign::Cache), // The inputs the cached `layout` was built from; layout passes read the same signals and rebuild on a key change.
    ("token_field.rs", "valid", Benign::Cache), // DependencyStamp-guarded source admission memo; the original selected/options Signals drive invalidation.
    ("pivot_view.rs", "locale", Benign::Handle), // Build-time format-locale override; read when the table is built.
    ("filter_builder.rs", "locale", Benign::Handle), // Build-time format-locale override; read when a choice editor is built.
    ("token_field.rs", "label", Benign::Handle),     // Build-time holder of reactive label input.
    ("token_field.rs", "maximum", Benign::Handle),   // Build-time selection admission bound.
    ("token_field.rs", "resolver", Benign::Handle), // Build-time application free-text resolution closure.
    ("token_field.rs", "fallback", Benign::Handle), // Build-time unavailable-key display closure.
    ("token_field.rs", "input", Benign::Handle), // Mounted Combobox InputHandle attachment; native editor owns text/composition.
    ("token_field.rs", "chips", Benign::Handle), // Mounted ChipGroup native focus handles; no token data copy.
    // PR #218 widget buildout.
    ("number/mod.rs", "rejected", Benign::Handle), // Rejected-edit checkpoint: the raw text a failed commit refused. Read only by NumberField::preparation() at a form's Apply; the shown text is the text Signal the commit re-projects.
    ("number/mod.rs", "rejected_display", Benign::Handle), // The display TextView captured with that refusal, compared by preparation() to tell an uncorrected rejection from a new edit; never painted.
    ("canvas_editor.rs", "pointer", Benign::PairedOneState), // EdgePan's last pointer position, written by the owning editor's pointer update; the timer step reads it only to compute the overshoot it hands to SceneView's pan Signal and the editor's preview, which carry the repaint.
    ("diff_view.rs", "accepted", Benign::Handle), // Revision pair of the last published comparison: a staleness checkpoint for select_hunk. The comparison/decorations Signals carry everything painted.
    ("diff_view.rs", "job", Benign::Handle),      // CancelHandle of the in-flight diff job.
    ("diff_view.rs", "request", Benign::Handle), // Request ordinal that discards superseded async results; publication goes through the comparison Signal.
    ("filter_builder.rs", "baseline", Benign::Handle), // Applied-filter checkpoint for Apply's conflict check; draft/applied/error Signals own everything painted.
    ("filter_builder.rs", "preparations", Benign::Handle), // Weak registry of custom value editors' apply/cancel hooks.
    ("node_graph/mod.rs", "drag", Benign::Handle), // Node-move gesture carrier (base snapshot, id, anchor); previews publish through the DocumentSession's preview Signal, paint never reads it.
    ("node_graph/mod.rs", "last_id", Benign::Handle), // Monotone id allocator high-water mark; never painted.
    ("pivot_view.rs", "scroll", Benign::Handle), // The table's ScrollController, swapped once by the with_handle builder for the up-front handle's; the scroll_epoch Signal bumped beside it rebuilds the table, and the controller's own Signals carry the offset.
    ("pivot_view.rs", "drilled", Benign::Handle), // The drill-through LazyEvent, swapped once by the with_handle builder for the up-front handle's; an event carrier, never painted.
    ("print_preview/mod.rs", "exported", Benign::Handle), // The export LazyEvent, swapped once by the with_handle builder for the up-front handle's; an event carrier, never painted.
    ("property_inspector.rs", "link", Benign::Handle), // HandleEvent's subscription to the attached widget's event, keyed by the control's address; written on attach, relays emissions, never painted.
    ("print_preview/mod.rs", "alive", Benign::InitFlag), // Teardown flag that makes retained commands inert after unmount.
    ("print_preview/mod.rs", "document", Benign::Handle), // Owned RichDoc document handed to page setup; the snapshot/setup/generation Signals carry what is painted.
    ("print_preview/mod.rs", "camera", Benign::Handle), // SceneViewHandle of the page canvas, bound at build.
    ("print_preview/mod.rs", "window", Benign::Handle), // Parent window id for the native print panel, set at build.
    ("print_preview/mod.rs", "metadata", Benign::Handle), // Build-time PDF export metadata; not painted.
    ("print_preview/mod.rs", "options", Benign::Handle), // Build-time PDF export options; not painted.
    ("print_preview/mod.rs", "fonts", Benign::Handle),   // Build-time PDF font policy; not painted.
    ("property_inspector.rs", "version", Benign::Handle), // Host revision reader + last-seen generation for Apply's conflict check; not painted.
    ("property_inspector.rs", "focus", Benign::Handle), // FocusRequester + editor id for focusing the first invalid editor.
    ("property_inspector.rs", "baseline", Benign::Handle), // Loaded source checkpoint for conflict checks; the dirty marker reads the seed/draft Signals, not this.
    ("property_inspector.rs", "prepare", Benign::Handle),  // Custom editor preparation hook.
    ("property_inspector.rs", "default", Benign::Handle),  // Host-owned reset closure.
    ("timeline_view/mod.rs", "drag", Benign::Handle), // Clip/marker gesture carrier; previews publish through the DocumentSession's preview Signal, paint never reads it.
    ("timeline_view/mod.rs", "scrubbing", Benign::PairedOneState), // Ruler scrub routing flag set on press; every scrub step writes the playhead Signal, which carries the repaint.
    ("tree_grid.rs", "expanded", Benign::Handle), // Holder of the expansion Signal, replaced only by the build-time expanded(..) builder; expansion itself is that Signal.
    ("rich_doc_area/document.rs", "history", Benign::TextModel), // PR #228: RichDocument retains the SAME Rc<RefCell<DocHistory>> every rich editor of the shared model uses (no second undo stack); text-model state, not paint state — edits repaint through the model's revision Signal and the saved checkpoint is its own Signal.
    ("tree_grid.rs", "rows", Benign::Cache), // tree::rows::RowCache — visible-row projection memo re-derived from the model and the expansion Signal.
];

/// The FindBar fields that P4.5.1 migrated Cell/RefCell -> Signal. The
/// sweep asserts these names NEVER appear as a `Cell`/`RefCell` field
/// declaration in `find_bar.rs` — the positive proof of the migration's
/// structural end-state (and the AP#18 revert tripwire: reverting any of
/// them to `Cell`/`RefCell` fails this test).
const FINDBAR_MIGRATED_GAP_FIELDS: &[&str] = &[
    "query",
    "matches",
    "current_index",
    "replace_mode",
    "replace_text",
];

/// Returns `true` if `ty` (the field's type text, leading whitespace
/// already stripped) denotes a `Cell`/`RefCell`-bearing interior-
/// mutability field — in **any** spelling the codebase can produce:
///   * **bare**: `Cell<…>` / `RefCell<…>`
///   * **fully-qualified / path**: `std::cell::Cell<…>`,
///     `core::cell::RefCell<…>`, `cell::Cell<…>`
///   * **wrapped (transparent owners)**: peeled through one-or-more
///     benign owning wrappers `Rc<…>` / `Arc<…>` / `Box<…>` /
///     `Option<…>` (e.g. `Rc<RefCell<…>>`, `Arc<Cell<…>>`,
///     `Box<RefCell<…>>`, `Option<Cell<…>>`,
///     `Rc<Cell<Option<WidgetId>>>`).
///   * **container / anywhere** (RESIDUAL B): a GENUINE `Cell<` /
///     `RefCell<` token appearing ANYWHERE in the type — incl. inside a
///     non-transparent container such as `Vec<Cell<…>>`,
///     `HashMap<K, RefCell<…>>`, or a tuple `(Cell<…>, …)`. None exist
///     in the tree today, but a future contributor could write one, and
///     this makes it fail-closed.
///   * **alias** (RESIDUAL A): resolved through the module-level
///     `type Name<…> = def;` declarations (see [`collect_type_aliases`])
///     to 1–2 levels BEFORE the above token search — so an interior-
///     mutability field hidden behind a `type` alias (e.g.
///     `ApplyHandlerCell<F>` = `Rc<RefCell<Rc<dyn Fn>>>`,
///     `SubmitHandler` = `RefCell<Option<Box<dyn FnMut>>>`) is visible.
///
/// Fail-closed by construction: this normalizes away cosmetic/path/
/// wrapper/alias variation so a Cell/RefCell field cannot hide behind a
/// qualified path, an extra wrapper, a non-transparent container, or a
/// type alias and slip the sweep undetected. It does NOT match
/// `Signal<…>` (the migrated one-state form), `Rc<dyn Fn>` callback
/// handles, the trap idents `MyCell<…>` / `RefCellWrapper` /
/// `ApplyHandlerCell` (the bare ident, before alias-resolution), etc.
fn type_is_cell(ty: &str, aliases: &[(String, String)]) -> bool {
    // Normalize NBSP → space so spaced forms (`Rc< Cell<`) collapse the
    // same as ASCII-spaced ones.
    let ty = ty.replace('\u{a0}', " ");

    // (1) ALIAS RESOLUTION (RESIDUAL A). Expand the head alias (and one
    // nested level) so a field whose type is a `type` alias resolving to
    // a Cell/RefCell becomes visible to the token search below. We expand
    // up to 2 levels: enough for `Field: Alias` → `Rc<RefCell<…>>`, and a
    // one-deep alias-of-alias, while staying terminating.
    let resolved = resolve_aliases(&ty, aliases, 2);

    // (2) GENUINE-TOKEN, ANYWHERE detection (RESIDUAL B), preserving the
    // identifier-trap discipline. A field is Cell-bearing iff a real
    // `Cell<` / `RefCell<` token occurs ANYWHERE in the (alias-resolved)
    // type — including nested inside `Vec<…>`, `HashMap<…>`, a tuple, or
    // any depth of wrapper. `type_contains_cell_token` enforces the word-
    // boundary + `(std::|core::)?cell::`-or-bare distinction so trap idents
    // (`MyCell<`, `RefCellWrapper`, `ApplyHandlerCell`) are NOT matched.
    type_contains_cell_token(&resolved)
}

/// Word-boundary-disciplined search for a GENUINE `Cell<` / `RefCell<`
/// token ANYWHERE in `ty`. "Genuine" means the `Cell` / `RefCell`
/// identifier is either bare or reached only through a `cell::` /
/// `std::cell::` / `core::cell::` path — never as the *tail* of a longer
/// identifier (`MyCell`, `RefCellWrapper`, `ApplyHandlerCell`) and never
/// as a path segment that isn't `cell` (`foo::Cell` where `foo != cell`
/// is rejected; the only path that introduces the std interior-mutability
/// types is `cell`).
///
/// This is the RESIDUAL-B "anywhere" generalization of the old prefix-
/// only `head.starts_with("Cell<")`: it scans every ident occurrence so a
/// Cell nested inside `Vec<…>` / `HashMap<…>` / a tuple is seen, while the
/// boundary checks keep the identifier-trap rejections intact.
fn type_contains_cell_token(ty: &str) -> bool {
    let bytes = ty.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    for name in ["Cell", "RefCell"] {
        let n = name.as_bytes();
        let mut from = 0usize;
        while let Some(rel) = ty[from..].find(name) {
            let start = from + rel;
            let end = start + n.len();
            from = start + 1; // advance regardless, to find later hits

            // RIGHT boundary: must be immediately followed by `<` (the
            // generic open). This both confirms it is the type
            // constructor (not `Cell` used as a unit/value) AND rejects
            // longer idents whose *prefix* is `Cell`/`RefCell`
            // (`Cellophane`, `RefCellWrapper`) since their next byte is an
            // ident char, not `<`.
            if bytes.get(end) != Some(&b'<') {
                continue;
            }
            // LEFT boundary: the byte before `start` must NOT be an ident
            // char (else this is the tail of a longer ident such as
            // `MyCell` / `ApplyHandlerCell` / `RefCellish`). A leading
            // `::` (the `cell::Cell` path case) is fine — `:` is not an
            // ident char. A leading `cell::` path is *required* to be
            // exactly `cell` (see below) so `foo::Cell` is rejected.
            if start > 0 && is_ident(bytes[start - 1]) {
                continue;
            }
            // For `Cell` we must additionally ensure it is not the tail of
            // `RefCell` we already matched separately — but that case has
            // a left byte of `f` (ident char) and is already rejected by
            // the LEFT boundary check above, so no extra work needed.

            // PATH discipline: if `Cell`/`RefCell` is reached via a path
            // (`…::Cell<`), the immediately preceding segment must be
            // `cell` — i.e. the spelling is `[std::|core::|alloc::…]cell::`.
            // This rejects a hypothetical `mymod::Cell<…>` whose `Cell`
            // is some unrelated type, while accepting `std::cell::Cell<…>`.
            if start >= 2 && &ty[start - 2..start] == "::" {
                // Walk back over the preceding path segment ident.
                let seg_end = start - 2;
                let mut seg_start = seg_end;
                while seg_start > 0 && is_ident(bytes[seg_start - 1]) {
                    seg_start -= 1;
                }
                if &ty[seg_start..seg_end] != "cell" {
                    continue; // e.g. `foo::Cell<…>` — not the std type
                }
            }
            return true;
        }
    }
    false
}

/// Expand the leading alias (and, recursively, up to `depth` levels of
/// nested aliases) in `ty` using the `alias → definition` map. Only the
/// HEAD type ident is expanded per level; that is sufficient for field
/// types of the shape `Field: Alias<…>` and `Field: Alias`, which is how
/// all three RESIDUAL-A aliases are used. Generic parameters on the alias
/// (`ApplyHandlerCell<F>`) are dropped — we only need to see the Cell-
/// bearing structure of the definition, not substitute the type arg.
fn resolve_aliases(ty: &str, aliases: &[(String, String)], depth: usize) -> String {
    // Expand EVERY alias occurrence ANYWHERE in `ty` (not just the head),
    // iterating to a fixpoint, so a nested / chained alias is fully
    // unfolded — e.g. a field typed `Vec<ApplyHandlerCell<u8>>` where
    // `ApplyHandlerCell` is itself a `type` alias for `Rc<RefCell<…>>`
    // unfolds to `Vec<Rc<RefCell<…>>>` and its RefCell token becomes
    // visible. Capped to stay terminating on any (illegal) cyclic alias.
    let mut cur = ty.trim().to_string();
    let cap = depth.max(16);
    for _ in 0..cap {
        let mut changed = false;
        for (name, def) in aliases {
            let next = replace_alias_everywhere(&cur, name, def);
            if next != cur {
                cur = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    cur
}

/// Replace every GENUINE word-boundary occurrence of alias identifier
/// `name` (optionally followed by a `<…>` generic-arg list, which is
/// dropped) with its definition `def`, anywhere in `s`. Word boundary =
/// the byte before `name` is not an ident char and the byte after `name`
/// is not an ident char — so `ApplyHandlerCell` inside
/// `Vec<ApplyHandlerCell<…>>` is replaced, while a longer ident that merely
/// contains `name` as a substring is left intact. A leading path segment
/// (`mod::Alias`) is preserved (the `::` before the ident is a boundary).
fn replace_alias_everywhere(s: &str, name: &str, def: &str) -> String {
    let bytes = s.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        let Some(rel) = s[i..].find(name) else {
            out.push_str(&s[i..]);
            break;
        };
        let start = i + rel;
        let end = start + name.len();
        let left_ok = start == 0 || !is_ident(bytes[start - 1]);
        let right_ok = end >= s.len() || !is_ident(bytes[end]);
        if left_ok && right_ok {
            out.push_str(&s[i..start]);
            out.push_str(def);
            let after = &s[end..];
            let after_generics = drop_leading_generics(after);
            i = end + (after.len() - after_generics.len());
        } else {
            // false match (e.g. tail of a longer ident); copy through it.
            out.push_str(&s[i..start + 1]);
            i = start + 1;
        }
    }
    out
}

/// If `s` begins with a `<…>` generic-argument list, return the remainder
/// after the balanced closing `>`; otherwise return `s` unchanged.
fn drop_leading_generics(s: &str) -> &str {
    let s = s.trim_start();
    if !s.starts_with('<') {
        return s;
    }
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return &s[i + c.len_utf8()..];
                }
            }
            _ => {}
        }
    }
    s // unbalanced — leave as-is
}

/// Collect every module-level `type Name[<generics>] = definition;`
/// declaration across all scanned sources into an `(name, definition)`
/// map for [`resolve_aliases`]. Handles single-line and continued
/// (next-line) definitions by accumulating source text from `=` to the
/// terminating `;`.
///
/// We DELIBERATELY index by the bare alias NAME (no generic params) so a
/// field type `Alias<F>` matches the `type Alias<F> = …` declaration. The
/// definition text is stored verbatim (path-qualified spellings such as
/// `std::cell::RefCell<…>` are preserved for [`type_contains_cell_token`]
/// to classify with the same path discipline as inline field types).
// The exact disk roster still contains every source. Shipping-state audits
// exclude a file only when every actual non-test Cargo target reaches it
// through a compiler-declared test-only boundary; unknown/orphan/mixed paths stay.
fn test_only_widget_module(module: &str) -> bool {
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
        sync::OnceLock,
    };
    static TEST_ONLY: OnceLock<(PathBuf, BTreeSet<PathBuf>)> = OnceLock::new();
    let (root, excluded) = TEST_ONLY.get_or_init(|| {
        let root = xtask::walk::workspace_root(Path::new(env!("CARGO_MANIFEST_DIR")))
            .expect("widget-state audit workspace");
        let workspace = xtask::roster::load(&root).expect("widget-state audit Cargo targets");
        let excluded = xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("actual compiler-declared module scope")
            .into_iter()
            .collect();
        (root, excluded)
    });
    excluded.contains(
        &root
            .join("crates/openapp-widgets/src")
            .join(module)
            .canonicalize()
            .expect("widget-state source file"),
    )
}

fn collect_type_aliases() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (module, src) in MODULES {
        if test_only_widget_module(module) {
            continue;
        }
        // Join the source so a `type X =\n    def;` decl whose definition
        // sits on the following line(s) is captured. We scan for the
        // `type ` keyword at a line start (module-level alias) and then
        // read forward to the terminating `;`.
        let mut lines = src.lines().peekable();
        while let Some(line) = lines.next() {
            let trimmed = line.trim_start();
            // Module-level alias decls start the line with `type ` (no
            // leading `pub`/`pub(crate)` is also possible — strip vis).
            let after_vis = strip_visibility(trimmed);
            let Some(rest) = after_vis.strip_prefix("type ") else {
                continue;
            };
            // `rest` = `Name[<…>] = def…`. Split on the first `=`.
            let Some(eq) = rest.find('=') else {
                continue; // associated-type bound like `type Node: Clone;`
            };
            let name_part = rest[..eq].trim();
            // Alias name = leading ident before any `<`.
            let name: String = name_part
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name.is_empty() {
                continue;
            }
            // Accumulate the definition from after `=` up to the first `;`,
            // pulling in continuation lines as needed.
            let mut def = rest[eq + 1..].to_string();
            while !def.contains(';') {
                match lines.next() {
                    Some(next) => {
                        def.push(' ');
                        def.push_str(next.trim());
                    }
                    None => break,
                }
            }
            let def = def.split(';').next().unwrap_or("").trim().to_string();
            if def.is_empty() {
                continue;
            }
            out.push((name, def));
        }
    }
    out
}

/// Drop a leading fully-qualified path prefix (`std::cell::`,
/// `core::cell::`, `alloc::rc::`, `cell::`, …) so the caller sees the
/// bare head type ident. Only strips a run of `ident::` segments at the
/// very front; stops at the first segment followed by `<` (or anything
/// that is not another `ident::`).
#[allow(dead_code)] // unused since resolve_aliases was generalized to whole-string substitution; kept for potential reuse
fn strip_path_prefix(ty: &str) -> &str {
    let mut s = ty;
    loop {
        // A path segment is `ident::`. Find the first `:` / `<` / other.
        let seg_end = s
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map(|(i, _)| i)
            .unwrap_or(s.len());
        if seg_end == 0 {
            return s; // no leading ident
        }
        let after = &s[seg_end..];
        if let Some(rest) = after.strip_prefix("::") {
            s = rest; // consumed an `ident::` path segment, keep going
        } else {
            return s; // head ident is not path-qualified further
        }
    }
}

/// Parse a struct-field `Cell`/`RefCell` declaration out of one source
/// line, returning the field name. Matches lines of the shape:
///   `    [pub ][pub(crate) ][pub(super) ][pub(in …) ]name: <ty>` where
///   `<ty>` is any `Cell`/`RefCell`-bearing type per [`type_is_cell`]
///   (bare, qualified-path, benignly-wrapped — `Rc<…>` / `Arc<…>` /
///   `Box<…>` / `Option<…>` — container-nested `Vec<Cell<…>>` /
///   `HashMap<K, RefCell<…>>` / tuple, or hidden behind a `type` alias).
/// `aliases` is the module-level `type Name = def` map from
/// [`collect_type_aliases`], used to resolve alias-spelled field types.
/// Returns `None` for non-field-decl lines (rustdoc, locals, `type`
/// alias *declarations*, `*self.x.borrow_mut()` mutation sites, etc.).
fn parse_cell_field<'a>(line: &'a str, aliases: &[(String, String)]) -> Option<&'a str> {
    let trimmed = line.trim_start();
    // Exclude attribute lines outright. (A comment line needs no test of its
    // own: its "name" starts with `/`, which the identifier check below
    // rejects — heat 3 / U5-4 retired the hand-rolled opener scan.)
    if trimmed.starts_with("#[") {
        return None;
    }
    // Exclude `type Name = …` alias DECLARATION lines: the alias def
    // text contains `RefCell<…>`/`Cell<…>` tokens, but the decl is not a
    // struct field. (`strip_visibility` then a `type ` head identifies it.)
    if strip_visibility(trimmed).starts_with("type ") {
        return None;
    }
    // Strip a leading visibility modifier — including the restricted
    // forms `pub(super)`, `pub(in path)`, `pub(self)` as well as the
    // already-handled `pub` / `pub(crate)`. We do this by recognizing a
    // leading `pub` and, if present, an optional `(…)` scope, then the
    // following space.
    let rest = strip_visibility(trimmed);
    // A field decl is `ident: <type>,`. Split on the first SINGLE colon —
    // NOT a `::` path separator. A continuation line of a multi-line
    // `type` alias (e.g. `    std::rc::Rc<std::cell::RefCell<…>>;`) begins
    // with a path segment, so its first `:` is part of `::`; splitting on
    // it would mis-read `std` as a "field name". Require the byte after
    // the colon to NOT be another `:`.
    let bytes = rest.as_bytes();
    let colon = rest
        .char_indices()
        .find(|(i, c)| *c == ':' && bytes.get(i + 1) != Some(&b':'))
        .map(|(i, _)| i)?;
    let (name, ty) = rest.split_at(colon);
    let name = name.trim();
    // The name must be a plain lowercase identifier (field names are
    // snake_case). This rejects `Self`, generic bounds, `match` arms,
    // turbofish, etc.
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return None;
    }
    let ty = ty[1..].trim_start(); // drop the ':'
    if !type_is_cell(ty, aliases) {
        return None;
    }
    Some(name)
}

/// Strip a leading visibility modifier from a field decl line:
/// `pub `, `pub(crate) `, `pub(super) `, `pub(self) `, `pub(in path) `.
/// Returns the remainder after the modifier (or the input unchanged if
/// there is no visibility modifier).
fn strip_visibility(s: &str) -> &str {
    let after_pub = match s.strip_prefix("pub") {
        Some(a) => a,
        None => return s,
    };
    // `pub` must be a whole token: next char is space or `(`.
    if let Some(rest) = after_pub.strip_prefix(' ') {
        return rest.trim_start();
    }
    if let Some(after_paren) = after_pub.strip_prefix('(') {
        // Consume up to the matching `)` (scopes do not nest `(` here).
        if let Some(close) = after_paren.find(')') {
            return after_paren[close + 1..].trim_start();
        }
    }
    s
}

/// Collect every `(module, field_name)` `Cell`/`RefCell` field
/// declaration across all widget sources — in any spelling (bare,
/// qualified, wrapped, container-nested, or `type`-alias-hidden). The
/// module-level alias map is built ONCE up front and threaded into the
/// per-line parser so alias-spelled field types are resolved before
/// Cell-detection.
fn collect_cell_fields() -> Vec<(&'static str, String)> {
    collect_cell_fields_of(|_| true)
}

/// [`collect_cell_fields`] of the modules `wanted` names: a check about one
/// module does not parse the rest.
fn collect_cell_fields_of(wanted: impl Fn(&str) -> bool) -> Vec<(&'static str, String)> {
    let aliases = collect_type_aliases();
    // A field's type can only be a cell in a file that names one, or that names
    // an alias of one.
    let cell_names: Vec<&str> = ["Cell", "RefCell"]
        .into_iter()
        .chain(
            aliases
                .iter()
                .filter(|(_, def)| type_is_cell(def, &aliases))
                .map(|(name, _)| name.as_str()),
        )
        .collect();
    let mut out = Vec::new();
    for (module, src) in MODULES {
        if !wanted(module)
            || test_only_widget_module(module)
            || !cell_names
                .iter()
                .any(|name| xtask::walk::has_word(src, name))
        {
            continue;
        }
        for name in collect_mutable_field_names(src, &aliases) {
            out.push((*module, name));
        }
    }
    out
}

/// **P4.5.3 STRUCTURAL SWEEP — every `Cell`/`RefCell` field is classified
/// benign; no unclassified (candidate-GAP) field remains.**
///
/// Band-aid-immune by construction: it reads ship-state source at compile
/// time and fails if any interior-mutability field is not on the curated
/// BENIGN allowlist. A new unclassified field — or a migrated GAP field
/// reverted to `Cell`/`RefCell` — surfaces here as an unclassified
/// candidate and fails the build-then-test.
#[test]
fn no_unclassified_paint_cell_state_remains() {
    assert!(
        pdf_page_is_synchronous_export_program(include_str!(
            "../../../openapp-widgets/src/rich_doc_area/pdf_export.rs"
        )),
        "local export rows require the actual private checked PDF program"
    );
    let fields = collect_cell_fields();
    assert!(
        !fields.is_empty(),
        "[sweep premise] the parser found ZERO Cell/RefCell fields across \
         the widget tree — the include_str! paths or the parser regressed. \
         The widget crate is known to hold benign interior mutability \
         (caches/handles), so an empty parse means the sweep is inert and \
         would never catch a GAP. Investigate parse_cell_field / MODULES."
    );

    let mut unclassified: Vec<String> = Vec::new();
    for (module, name) in &fields {
        let classified = ALLOWLIST
            .iter()
            .any(|(m, f, _)| *m == *module && *f == name.as_str());
        if !classified {
            unclassified.push(format!("{module}::{name}"));
        }
    }

    assert!(
        unclassified.is_empty(),
        "P4.5.3 STRUCTURAL SWEEP: found {} UNCLASSIFIED Cell/RefCell field(s) \
         in crates/openapp-widgets/src that are NOT on the BENIGN allowlist:\n  {}\n\n\
         Each is a candidate one-state paint GAP (the SA95 silent-break shape \
         Phase 4.5 eradicated). Run it through the rubric \
         (paint_affecting ∧ mutated_on_event ∧ ¬reaches_one_state):\n\
           - If it is a real GAP, migrate it to openapp_signals::Signal<T> \
             (or route its repaint through SignalRuntime::mark_pending_paint), \
             exactly like P4.5.1 (FindBar) / P4.5.2 (Tree), and add a RED \
             witness.\n\
           - If it is benign (cache/handle/config/paired-one-state/text-model/\
             animation/init-flag/v0.2-scaffolding), add a classified row to \
             ALLOWLIST with the rationale.\n\
         Do NOT silence this by widening the allowlist without classifying.",
        unclassified.len(),
        unclassified.join("\n  ")
    );
}

/// **P4.5.1 end-state proof (structural) — the FindBar GAP fields are no
/// longer `Cell`/`RefCell`.**
///
/// The five fields P4.5.1 migrated (`query` / `matches` / `current_index`
/// / `replace_mode` / `replace_text`) must NOT appear as `Cell`/`RefCell`
/// field declarations in `find_bar.rs` — they are `openapp_signals::
/// Signal<T>` now. This is the positive structural complement to the
/// behavioral `seam_p4_5_red_findbar_query_state_one_state.rs` witness, and
/// the AP#18 revert tripwire: reverting any of them to `Cell`/`RefCell`
/// fails here.
#[test]
fn findbar_gap_fields_are_no_longer_cell_or_refcell() {
    let fields = collect_cell_fields_of(|module| module == "find_bar.rs");
    let mut regressed: Vec<&str> = Vec::new();
    for (module, name) in &fields {
        if *module == "find_bar.rs" && FINDBAR_MIGRATED_GAP_FIELDS.contains(&name.as_str()) {
            regressed.push(
                *FINDBAR_MIGRATED_GAP_FIELDS
                    .iter()
                    .find(|f| **f == name.as_str())
                    .unwrap(),
            );
        }
    }
    assert!(
        regressed.is_empty(),
        "P4.5.1 STRUCTURAL REGRESSION: FindBar field(s) {regressed:?} are back \
         to Cell/RefCell in find_bar.rs. P4.5.1 migrated query/matches/\
         current_index/replace_mode/replace_text to openapp_signals::Signal<T> \
         so their event-driven mutations enqueue onto the dirty-signals queue \
         and SignalRuntime::has_pending() flips true (the one-state contract). \
         A revert to Cell/RefCell reopens the silent-break GAP — restore the \
         Signal<T> conversion."
    );

    // Belt-and-braces: confirm those names ARE present as `Signal<` decls
    // in find_bar.rs (they didn't simply get deleted).
    let fb = MODULES
        .iter()
        .find(|(m, _)| *m == "find_bar.rs")
        .map(|(_, s)| *s)
        .expect("find_bar.rs in MODULES");
    for field in FINDBAR_MIGRATED_GAP_FIELDS {
        let decl = format!("{field}: Signal<");
        assert!(
            fb.contains(&decl),
            "P4.5.1 end-state: expected `{field}: Signal<...>` field \
             declaration in find_bar.rs (the migrated one-state form), but \
             it is absent. Either the field was renamed/removed or the \
             migration regressed."
        );
    }
}

/// The four editor matches must stay subscribed paint-affecting state.
#[test]
fn find_highlight_is_a_subscribed_editing_layer() {
    let shared = MODULES
        .iter()
        .find(|(m, _)| *m == "editor/paint.rs")
        .unwrap()
        .1;
    assert!(shared.contains("super::paint_find_highlight(ctx, para, find, &map, origin, find_ink);"),
        "the shared content painter must retain the passed find range and canonical editing geometry");
    for module in [
        "text_field.rs",
        "text_area.rs",
        "rich_text_field.rs",
        "rich_text_area.rs",
    ] {
        let src = MODULES.iter().find(|(m, _)| *m == module).unwrap().1;
        assert!(
            src.contains("find_highlight: Signal<Option<"),
            "{module}: find range must own subscribed paint damage"
        );
        let start = src.find("fn paint(").unwrap();
        let after = &src[start + "fn paint(".len()..];
        let end = after
            .find("\n    fn ")
            .map_or(src.len(), |n| start + "fn paint(".len() + n);
        let body = &src[start..end];
        assert!(body.contains("find: self.find_highlight.get()") && body.contains("crate::editor::paint::paint_content("), "{module}: find band must read in the receiving paint scope and use shared editing geometry");
        assert!(
            src.contains("self.find_highlight.set_if_changed(range)"),
            "{module}: redundant matches must not damage"
        );
    }
}

/// **Parser-hardening proof (Council 2 option 1).**
///
/// The original `parse_cell_field` matched only BARE-form `Cell<` /
/// `RefCell<` / `Rc<Cell<` / `Rc<RefCell<`, so a paint-affecting Cell
/// written with a fully-qualified path (`std::cell::Cell<…>`) would slip
/// the sweep undetected. Four real interior-mutability fields in COVERED
/// modules use that qualified form. This test pins that the hardened
/// parser now SEES them (they are parsed) AND that each is classified on
/// the BENIGN allowlist — so the sweep's "every Cell/RefCell field"
/// claim is genuinely exhaustive, not blind to the qualified spelling.
#[test]
fn qualified_path_cell_fields_are_seen_and_classified() {
    // (module, field) pairs that are written `std::cell::…` in source —
    // invisible to the pre-hardening bare-form parser.
    // P4.15.14-a2 — exemplars restricted to qualified-spelled fields that
    // SURVIVE the P4.15.14-a old-driver deletion (`column.rs`/`row.rs`
    // `pre_measure_cache` are deleted with the bridge; the leg's meaning —
    // the hardened parser SEES `std::cell::…` spellings — is proven by any
    // genuine exemplar set).
    let qualified: &[(&str, &str)] = &[("measure_memo.rs", "table")];
    let fields = collect_cell_fields_of(|module| qualified.iter().any(|(m, _)| *m == module));
    for (module, name) in qualified {
        let seen = fields
            .iter()
            .any(|(m, f)| m == module && f.as_str() == *name);
        assert!(
            seen,
            "parser-hardening regression: the qualified-path field \
             `{module}::{name}` (written `std::cell::…`) is NOT parsed by \
             the hardened `parse_cell_field`. If it stops being seen, a \
             future paint-affecting `std::cell::Cell<…>` could slip the \
             sweep — restore the qualified-path detection."
        );
        let classified = ALLOWLIST.iter().any(|(m, f, _)| m == module && f == name);
        assert!(
            classified,
            "`{module}::{name}` is parsed but NOT on the BENIGN allowlist — \
             it would (correctly) fail the main sweep. Classify it."
        );
    }
}

/// **RESIDUAL-A proof — `type`-alias-spelled Cell fields are SEEN and
/// classified.**
///
/// Three real fields hide a `RefCell` behind a `type` alias, so the
/// pre-hardening parser (which only inspected the literal field-type text)
/// could not see them:
///   * `rich_doc_area.rs::object_renderer : ObjectRendererCell`
///     (= `Rc<RefCell<Option<Rc<dyn DocObjectRenderer>>>>`)
///   * `rich_doc_area.rs::paged_geom_cache : PagedGeomCache`
///     (= `Rc<RefCell<Option<(PagedGeomKey, Rc<PagedGeometry>)>>>`)
///   * `rich_doc_area.rs::preedit_cache : SharedPreeditParagraphCache`
///     (= `Rc<RefCell<Option<(PreeditParagraphKey, Rc<LaidOutParagraph>)>>>`)
///     (The original fixtures — `form_dialog.rs::on_apply_cell` /
///     `on_cancel_cell` / `text_field.rs::on_submit`, all callback handles —
///     were DELETED by the owner-ruling-#1 callback sweep; these three are
///     the same alias-spelled `Rc<RefCell<..>>` shape.)
///     This pins that alias resolution makes each visible to the sweep AND
///     that each is on the BENIGN allowlist.
///     If alias resolution regressed, these would silently drop out of the
///     parse and a future alias-hidden paint-Cell could slip the sweep.
#[test]
fn alias_spelled_cell_fields_are_seen_and_classified() {
    let alias_fields: &[(&str, &str)] = &[
        // (The original fixtures — `form_dialog.rs::on_apply_cell` /
        // `on_cancel_cell` / `text_field.rs::on_submit` — were DELETED by the
        // owner-ruling-#1 callback sweep (W2 + W3); these are the same
        // alias-spelled `Rc<RefCell<..>>` shape.)
        ("rich_doc_area.rs", "object_renderer"),
        ("rich_doc_area.rs", "paged_geom_cache"),
        ("rich_doc_area.rs", "preedit_cache"),
    ];
    let fields = collect_cell_fields_of(|module| alias_fields.iter().any(|(m, _)| *m == module));

    for (module, name) in alias_fields {
        let seen = fields
            .iter()
            .any(|(m, f)| m == module && f.as_str() == *name);
        assert!(
            seen,
            "RESIDUAL-A regression: alias-spelled field `{module}::{name}` \
             is NOT seen by the sweep. Its type is a `type` alias resolving \
             to a RefCell; alias resolution (collect_type_aliases / \
             resolve_aliases) must expand it so the Cell becomes visible. \
             If it stops being seen, a future paint-affecting alias-hidden \
             RefCell could slip the sweep — restore alias resolution."
        );
        let classified = ALLOWLIST.iter().any(|(m, f, _)| m == module && f == name);
        assert!(
            classified,
            "`{module}::{name}` is parsed but NOT on the BENIGN allowlist — \
             it would (correctly) fail the main sweep. Classify it."
        );
    }
}

/// **RESIDUAL-A + RESIDUAL-B mechanism proof + identifier-trap discipline
/// + fail-closed demonstration (unit-level over `parse_cell_field` /
///   `type_is_cell`).**
///
/// This exercises the detection machinery directly with synthetic field-
/// decl lines and types, asserting four properties hold simultaneously:
///   1. **ALIAS (RESIDUAL A)**: a field whose type is a `type` alias
///      resolving to a Cell/RefCell is SEEN.
///   2. **CONTAINER / ANYWHERE (RESIDUAL B)**: a Cell/RefCell nested
///      inside a non-transparent container (`Vec<…>`, `HashMap<…>`,
///      tuple) — or any depth — is SEEN.
///   3. **TRAP DISCIPLINE PRESERVED**: longer idents (`MyCell<…>`,
///      `RefCellWrapper`, the bare `ApplyHandlerCell` ident WITHOUT an
///      alias entry), unrelated path `foo::Cell<…>`, `Signal<…>`,
///      `Rc<dyn Fn()>` handles, comments, string literals, `::new(`
///      constructor lines, and `type … =` alias-decl lines are NOT
///      matched (no new false-positives).
///   4. **FAIL-CLOSED**: a synthetic UNCLASSIFIED alias-wrapped AND a
///      container-wrapped paint-Cell field WOULD be surfaced (i.e. the
///      sweep would fail), proving the guarantee is fail-closed in both
///      new spellings.
#[test]
fn alias_and_container_detection_with_trap_discipline() {
    // A small synthetic alias map mirroring the codebase's real aliases
    // plus a trap alias that does NOT resolve to a Cell.
    let aliases: Vec<(String, String)> = vec![
        (
            "ApplyHandlerCell".into(),
            "Rc<RefCell<Rc<dyn Fn(&F) + 'static>>>".into(),
        ),
        (
            "SubmitHandler".into(),
            "RefCell<Option<Box<dyn FnMut(&str)>>>".into(),
        ),
        ("NotACell".into(), "Rc<dyn Fn()>".into()),
        // alias-of-alias: resolves in two levels to a RefCell.
        ("OuterAlias".into(), "Vec<ApplyHandlerCell<u8>>".into()),
    ];

    // ── (1) ALIAS: alias-spelled field types are SEEN ──────────────
    assert_eq!(
        parse_cell_field("    on_apply_cell: ApplyHandlerCell<F>,", &aliases),
        Some("on_apply_cell"),
        "alias-spelled field must resolve to its RefCell-bearing def and be seen"
    );
    assert_eq!(
        parse_cell_field("    on_submit: SubmitHandler,", &aliases),
        Some("on_submit"),
        "alias resolving to a bare RefCell must be seen"
    );
    // alias-of-alias (2 levels): Vec<ApplyHandlerCell<u8>> -> Vec<Rc<RefCell<…>>>
    assert_eq!(
        parse_cell_field("    nested: OuterAlias,", &aliases),
        Some("nested"),
        "two-level alias chain ending in RefCell must be seen"
    );

    // ── (2) CONTAINER / ANYWHERE: nested Cell/RefCell is SEEN ───────
    for (line, want) in [
        ("    v: Vec<Cell<u32>>,", Some("v")),
        (
            "    m: std::collections::HashMap<u32, RefCell<String>>,",
            Some("m"),
        ),
        ("    t: (Cell<u8>, bool),", Some("t")),
        ("    deep: Vec<Option<Rc<RefCell<u8>>>>,", Some("deep")),
        // qualified-path nested anywhere
        ("    q: Vec<std::cell::Cell<u8>>,", Some("q")),
    ] {
        assert_eq!(
            parse_cell_field(line, &aliases),
            want,
            "container/anywhere-nested Cell must be seen: `{line}`"
        );
    }

    // ── (3) TRAP DISCIPLINE: NOT matched (no false-positives) ──────
    let non_matches = [
        // longer idents whose prefix/suffix is Cell/RefCell
        "    a: MyCell<u32>,",
        "    b: RefCellWrapper,",
        "    c: CellPhone<u8>,",
        // bare alias ident with NO alias-map entry (pre-resolution trap):
        // `ApplyHandlerCell` is in the map, so use an UNKNOWN one here.
        "    d: UnknownHandlerCell<F>,",
        // unrelated path segment (not `cell::`)
        "    e: foo::Cell<u8>,",
        "    g: mymod::RefCell<u8>,",
        // the migrated one-state form + handles
        "    h: Signal<bool>,",
        "    i: Rc<dyn Fn()>,",
        "    j: Box<dyn FnMut(&str)>,",
        // alias that does NOT resolve to a Cell
        "    k: NotACell,",
        // comment / string-literal / constructor / alias-decl lines
        "    // RefCell<u8> in a comment",
        "    let s = \"RefCell<u8>\";",
        "    let x = RefCell::new(0);",
        "    type SubmitHandler = RefCell<Option<Box<dyn FnMut(&str)>>>;",
        "    pub type ApplyHandlerCell<F> = Rc<RefCell<Rc<dyn Fn(&F)>>>;",
    ];
    for line in non_matches {
        assert_eq!(
            parse_cell_field(line, &aliases),
            None,
            "trap discipline violated — this should NOT match as a Cell field: `{line}`"
        );
    }

    // Direct token-search trap assertions (the boundary discipline that
    // backs the above): genuine vs. trap idents.
    assert!(type_contains_cell_token("Vec<Cell<u8>>"));
    assert!(type_contains_cell_token("Rc<RefCell<Rc<dyn Fn()>>>"));
    assert!(type_contains_cell_token("std::cell::Cell<u8>"));
    assert!(!type_contains_cell_token("MyCell<u8>"));
    assert!(!type_contains_cell_token("RefCellWrapper"));
    assert!(!type_contains_cell_token("ApplyHandlerCell<F>"));
    assert!(!type_contains_cell_token("foo::Cell<u8>"));
    assert!(!type_contains_cell_token("Signal<bool>"));
    assert!(!type_contains_cell_token("Rc<dyn Fn()>"));

    // ── (4) FAIL-CLOSED: a synthetic UNCLASSIFIED alias-wrapped AND a
    // container-wrapped paint-Cell WOULD be surfaced by the sweep. We
    // model the sweep's classification step: a parsed field not on the
    // ALLOWLIST is unclassified (→ the main test fails). Here the
    // synthetic fields are deliberately NOT on the allowlist.
    let alias_paint_field = parse_cell_field(
        "    paint_dirty: ApplyHandlerCell<u8>,", // alias → RefCell, unclassified
        &aliases,
    );
    assert_eq!(
        alias_paint_field,
        Some("paint_dirty"),
        "fail-closed (alias): a paint-Cell hidden behind a `type` alias \
         MUST be parsed so the sweep can flag it as unclassified"
    );
    let container_paint_field = parse_cell_field(
        "    paint_dirty: Vec<Cell<bool>>,", // container → Cell, unclassified
        &aliases,
    );
    assert_eq!(
        container_paint_field,
        Some("paint_dirty"),
        "fail-closed (container): a paint-Cell nested in a Vec MUST be \
         parsed so the sweep can flag it as unclassified"
    );
    // Both parse to a field name that is absent from ALLOWLIST → the main
    // `no_unclassified_paint_cell_state_remains` sweep would report them.
    {
        let fname = "paint_dirty";
        let on_allowlist = ALLOWLIST.iter().any(|(_, f, _)| *f == fname);
        assert!(
            !on_allowlist,
            "test scaffolding invariant: the synthetic `{fname}` must NOT \
             be on the real ALLOWLIST (else the fail-closed demo is vacuous)"
        );
    }
}

/// Both drop paths delegate to the publishing model. The old two-site repaint
/// compensation must not return: it misses programmatic edits and other views.
/// Behavioral coverage lives in tree_publication_readiness and the reorder
/// idle-damage witnesses; this guard checks architectural completeness.
#[test]
fn tree_move_node_sites_delegate_to_model_publication() {
    let source = |name| {
        MODULES
            .iter()
            .find(|(m, _)| *m == name)
            .map(|(_, source)| {
                xtask::walk::lex(source)
                    .expect("source-presence input must lex")
                    .without_comments()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .expect("tree source in MODULES")
    };
    let widget = source("tree/widget.rs");
    // Native and programmatic dispatch share one mounted callback/commit.
    struct Commits(usize);
    impl<'a> syn::visit::Visit<'a> for Commits {
        fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
            if matches!(&*c.func,syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="commit_row_drop"))
            {
                self.0 += 1;
            }
            syn::visit::visit_expr_call(self, c);
        }
    }
    let parsed = syn::parse_file(&widget).unwrap();
    let mut commits = Commits(0);
    syn::visit::Visit::visit_file(&mut commits, &parsed);
    assert_eq!(
        commits.0, 1,
        "one mounted drop callback reaches the model publication commit"
    );
    assert_eq!(
        parsed
            .items
            .iter()
            .filter(|i| matches!(i,syn::Item::Fn(f) if f.sig.ident=="commit_row_drop"))
            .count(),
        1
    );

    assert!(
        !widget.contains("mark_pending_paint("),
        "Tree must not compensate for model publication with a global wake"
    );
    assert!(
        !widget.contains("enqueue_pending_widget_dirty("),
        "Tree must not restrict model invalidation to a single widget"
    );
    let model = include_str!("../../../openapp-model/src/tree.rs");
    assert!(model.contains("pub trait TreeModel: crate::TreeNavigation"));
    let navigation = include_str!("../../../openapp-model/src/tree_navigation.rs");
    // w6-13a: the contract REQUIRES the model's one publisher (`ModelPublisher::
    // notifier()`, no default) and provides `reactivity()` from it.
    assert!(
        navigation
            .contains("crate::ModelPublisher<Change = crate::TreeChange> + crate::ModelChannels")
            && include_str!("../../../openapp-model/src/publisher.rs")
                .contains("fn notifier(&self) -> Notifier<Self::Change>;"),
        "every model must supply its own stable publisher; no inert default"
    );
    assert!(model.contains("self.reactivity().track_geometry();"));
    assert!(model.contains("self.reactivity().track_content();"));
    assert!(navigation.contains("self.reactivity().track_geometry();"));
    assert!(navigation.contains("fn children_untracked(&self"));
}

/// Recursively collect every `*.rs` source file under
/// `crates/openapp-widgets/src`, returned as forward-slash paths RELATIVE to
/// that `src/` root (e.g. `tree/widget.rs`, `checkbox.rs`) — the exact key
/// shape used in the `MODULES` table. Walks nested module directories
/// (`tree/`, `chip/`, `segmented_control/`, `number/`, `command_palette/`,
/// and any future ones) so a widget added inside a submodule is seen too.
///
/// This reads the ACTUAL on-disk tree at test-runtime (`std::fs::read_dir`),
/// which is what makes the bijection guard below fail-closed against a FUTURE
/// added file: `include_str!`/`MODULES` is the compile-time-frozen snapshot,
/// and this is the live ground truth it must exactly equal.
fn disk_widget_sources() -> Vec<String> {
    // `CARGO_MANIFEST_DIR` for the `openapp-widget` crate is
    // `crates/openapp-widget`; the widgets sources live in the sibling
    // `crates/openapp-widgets/src`.
    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("openapp-widgets")
        .join("src");
    let mut out = Vec::new();
    let mut stack = vec![src_root.clone()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| {
            panic!(
                "P4.5.3 bijection: failed to read_dir {} ({e}). The sweep's \
                 runtime coverage check cannot enumerate the widget sources \
                 — verify crates/openapp-widgets/src exists and is readable.",
                dir.display()
            )
        });
        for entry in entries {
            let entry = entry.expect("read_dir entry");
            let path = entry.path();
            let file_type = entry.file_type().expect("file_type");
            if file_type.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let rel = path
                    .strip_prefix(&src_root)
                    .expect("path under src_root")
                    .to_string_lossy()
                    .replace('\\', "/"); // normalize Windows separators
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

/// **Coverage guard (PRIMARY, fail-closed against future widgets) — the
/// `MODULES` table is an EXACT bijection with the on-disk widget sources.**
///
/// The legacy `MODULES.len() == EXPECTED_MODULE_COUNT` count check was BLIND
/// to an added file that merely changed the count (or to an add+remove that
/// kept the count the same): it pinned cardinality, not identity. This
/// replaces it with a runtime set-equality between (a) the `*.rs` files that
/// actually exist under `crates/openapp-widgets/src` (walked recursively at
/// test time by [`disk_widget_sources`]) and (b) the module keys enumerated
/// in `MODULES`. Either direction failing is loud:
///   * a disk file MISSING from `MODULES` → a new widget landed and was not
///     wired into the sweep (its `Cell`/`RefCell` fields would be silently
///     un-swept) — this is the Phase 4.6 added-file blindspot this closes;
///   * a `MODULES` entry MISSING from disk → a stale `include_str!` row for a
///     renamed/deleted file.
///
/// Net effect: a FUTURE added widget source FAILS this test until it is added
/// to `MODULES` (and its interior-mutability fields classified on the
/// allowlist) — the "for good" robustness the closing ceremony requires.
/// `EXPECTED_MODULE_COUNT` is kept as a cheap SECONDARY cross-check
/// (`modules_table_count_cross_check`).
#[test]
fn modules_table_is_an_exact_bijection_with_disk() {
    let disk: std::collections::BTreeSet<String> = disk_widget_sources().into_iter().collect();
    let listed: std::collections::BTreeSet<String> =
        MODULES.iter().map(|(m, _)| (*m).to_string()).collect();

    let missing_from_modules: Vec<&String> = disk.difference(&listed).collect();
    let missing_from_disk: Vec<&String> = listed.difference(&disk).collect();

    assert!(
        missing_from_modules.is_empty(),
        "P4.5.3 COVERAGE BLINDSPOT: {} widget source file(s) exist on disk \
         under crates/openapp-widgets/src but are NOT in the MODULES table, so \
         the structural sweep does NOT scan them:\n  {}\n\n\
         A new widget (e.g. a Phase 4.6 control) landed without being wired \
         into the sweep — its Cell/RefCell fields would slip the GAP check \
         silently. Add each to MODULES (with an include_str! row), bump \
         EXPECTED_MODULE_COUNT, and classify any Cell/RefCell field it \
         declares on the BENIGN allowlist (or migrate a real GAP to a Signal).",
        missing_from_modules.len(),
        missing_from_modules
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n  ")
    );
    assert!(
        missing_from_disk.is_empty(),
        "P4.5.3 STALE MODULES ENTRY: {} MODULES entry(ies) have no \
         corresponding *.rs file on disk under crates/openapp-widgets/src:\n  \
         {}\n\nA file was renamed/deleted but its MODULES include_str! row \
         remained (this would normally be a compile error via include_str!, so \
         if you see this the path resolved to something unexpected). Remove or \
         fix the stale row and adjust EXPECTED_MODULE_COUNT.",
        missing_from_disk.len(),
        missing_from_disk
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

/// Secondary cross-check on `MODULES` cardinality. The primary, identity-
/// level guard is `modules_table_is_an_exact_bijection_with_disk`; this pins
/// the expected absolute count (51 as of Phase 4.6) so a deliberate add to
/// `MODULES` is accompanied by a deliberate `EXPECTED_MODULE_COUNT` bump.
#[test]
fn modules_table_count_cross_check() {
    assert_eq!(
        MODULES.len(),
        EXPECTED_MODULE_COUNT,
        "MODULES has {} entries but EXPECTED_MODULE_COUNT is {}. If a widget \
         source file was added to crates/openapp-widgets/src, add it to \
         MODULES and bump EXPECTED_MODULE_COUNT (deliberately, together) so \
         the structural sweep keeps full coverage. (The runtime bijection \
         `modules_table_is_an_exact_bijection_with_disk` is the primary, \
         identity-level coverage guard.)",
        MODULES.len(),
        EXPECTED_MODULE_COUNT
    );
}

// This classification is narrower than a persistent paint cache: the result
// must remain one synchronous local export outcome, never an event source.
// The fourth field is only the default transient sizing declaration consumed
// by the existing checked detached Widget entry; it cannot carry cached geometry.
mod local_export_syntax {
    use syn::{Expr, Stmt};
    pub(super) fn path(expr: &Expr, expected: &str) -> bool {
        matches!(expr, Expr::Path(p) if p.qself.is_none() && p.path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::") == expected)
    }
    pub(super) fn call<'a>(
        expr: &'a Expr,
        expected: &str,
    ) -> Option<&'a syn::punctuated::Punctuated<Expr, syn::token::Comma>> {
        match expr {
            Expr::Call(c) if path(&c.func, expected) => Some(&c.args),
            _ => None,
        }
    }
    pub(super) fn method<'a>(expr: &'a Expr, expected: &str) -> Option<&'a syn::ExprMethodCall> {
        match expr {
            Expr::MethodCall(m) if m.method == expected => Some(m),
            _ => None,
        }
    }
    pub(super) fn field(expr: &Expr, owner: &str, name: &str) -> bool {
        matches!(expr, Expr::Field(f) if path(&f.base, owner) && matches!(&f.member, syn::Member::Named(n) if n == name))
    }
    pub(super) fn local<'a>(stmt: &'a Stmt, name: &str) -> Option<&'a Expr> {
        match stmt {
            Stmt::Local(l) if matches!(&l.pat, syn::Pat::Ident(p) if p.ident == name && p.by_ref.is_none() && p.mutability.is_none()) => {
                l.init
                    .as_ref()
                    .filter(|i| i.diverge.is_none())
                    .map(|i| i.expr.as_ref())
            }
            _ => None,
        }
    }
    pub(super) fn cloned(expr: &Expr, owner: &str) -> bool {
        method(expr, "clone").is_some_and(|m| path(&m.receiver, owner) && m.args.is_empty())
    }
}

fn page_replay_is_synchronous_outcome(src: &str) -> bool {
    use local_export_syntax::*;
    use syn::{Expr, ImplItem, Item, Stmt};
    fn export(block: &syn::Block) -> bool {
        if block.stmts.len() != 4 {
            return false;
        }
        let Some(result) = local(&block.stmts[0], "result") else {
            return false;
        };
        let Some(rc) = call(result, "Rc::new").filter(|a| a.len() == 1) else {
            return false;
        };
        let Some(cell) = call(&rc[0], "Cell::new").filter(|a| a.len() == 1) else {
            return false;
        };
        if !matches!(&cell[0],Expr::Lit(l) if matches!(&l.lit,syn::Lit::Bool(b) if !b.value)) {
            return false;
        }
        let Some(Expr::Struct(replay)) = local(&block.stmts[1], "replay") else {
            return false;
        };
        if !replay.path.is_ident("PageReplay") || replay.rest.is_some() || replay.fields.len() != 4
        {
            return false;
        }
        for f in &replay.fields {
            let okay = match &f.member {
                syn::Member::Named(n) if n == "sizing" => {
                    call(&f.expr, "openapp_widget::LayoutStyle::default")
                        .is_some_and(|args| args.is_empty())
                }
                syn::Member::Named(n) if n == "handle" => cloned(&f.expr, "self"),
                syn::Member::Named(n) if n == "page" => path(&f.expr, "page"),
                syn::Member::Named(n) if n == "result" => cloned(&f.expr, "result"),
                _ => false,
            };
            if !okay {
                return false;
            }
        }
        let Stmt::Expr(paint, Some(_)) = &block.stmts[2] else {
            return false;
        };
        let Some(paint) = method(paint, "paint_leaf") else {
            return false;
        };
        if !path(&paint.receiver, "destination")
            || paint.args.len() != 2
            || !path(&paint.args[0], "ctx")
            || !matches!(&paint.args[1],Expr::Reference(r) if r.mutability.is_none() && path(&r.expr,"replay"))
        {
            return false;
        }
        let Stmt::Expr(read, None) = &block.stmts[3] else {
            return false;
        };
        method(read, "get").is_some_and(|m| path(&m.receiver, "result") && m.args.is_empty())
    }
    fn paint(block: &syn::Block) -> bool {
        if block.stmts.len() != 1 {
            return false;
        }
        let Stmt::Expr(write, Some(_)) = &block.stmts[0] else {
            return false;
        };
        let Some(write) = method(write, "set") else {
            return false;
        };
        if !field(&write.receiver, "self", "result") || write.args.len() != 1 {
            return false;
        }
        let Some(fallback) = method(&write.args[0], "unwrap_or") else {
            return false;
        };
        if fallback.args.len() != 1
            || !matches!(&fallback.args[0],Expr::Lit(l) if matches!(&l.lit,syn::Lit::Bool(b) if !b.value))
        {
            return false;
        }
        let Some(query) = method(&fallback.receiver, "with_page_query") else {
            return false;
        };
        if !field(&query.receiver, "self", "handle") || query.args.len() != 1 {
            return false;
        }
        let Expr::Closure(body) = &query.args[0] else {
            return false;
        };
        if body.asyncness.is_some()
            || body.inputs.len() != 1
            || !matches!(&body.inputs[0],syn::Pat::Ident(p) if p.ident=="core" && p.by_ref.is_none() && p.mutability.is_none())
        {
            return false;
        }
        let Some(result) = call(&body.body, "Some").filter(|args| args.len() == 1) else {
            return false;
        };
        let Some(core_paint) = method(&result[0], "paint_page") else {
            return false;
        };
        path(&core_paint.receiver, "core")
            && core_paint.args.len() == 3
            && path(&core_paint.args[0], "ctx")
            && field(&core_paint.args[1], "self", "page")
            && path(&core_paint.args[2], "bounds")
    }
    let Ok(file) = syn::parse_file(src) else {
        return false;
    };
    let (mut exports, mut paints, mut replay_impls, mut replay_types) = (0, 0, 0, 0);
    for item in &file.items {
        if let Item::Struct(s) = item {
            if s.ident == "PageReplay" {
                replay_types += 1;
                if !matches!(s.vis, syn::Visibility::Inherited) || s.fields.len() != 4 {
                    return false;
                }
                let fields = s
                    .fields
                    .iter()
                    .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
                    .collect::<std::collections::HashSet<_>>();
                if fields
                    != ["sizing", "handle", "page", "result"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                {
                    return false;
                }
                let sizing = s
                    .fields
                    .iter()
                    .find(|field| field.ident.as_ref().is_some_and(|name| name == "sizing"))
                    .unwrap();
                if !matches!(&sizing.ty,syn::Type::Path(ty) if ty.qself.is_none()
                    && ty.path.segments.iter().map(|segment|segment.ident.to_string()).collect::<Vec<_>>()==["openapp_widget","LayoutStyle"])
                    || !matches!(sizing.vis, syn::Visibility::Inherited)
                {
                    return false;
                }
            }
        }
        let Item::Impl(i) = item else {
            continue;
        };
        let syn::Type::Path(owner) = i.self_ty.as_ref() else {
            continue;
        };
        if owner.path.is_ident("RichDocAreaHandle") && i.trait_.is_none() {
            for item in &i.items {
                if let ImplItem::Fn(f) = item {
                    if f.sig.ident == "paint_page" {
                        exports += 1;
                        if !export(&f.block) {
                            return false;
                        }
                    }
                }
            }
        }
        if owner.path.is_ident("PageReplay") {
            replay_impls += 1;
            let Some((_, trait_path, _)) = &i.trait_ else {
                return false;
            };
            let is_sizable = trait_path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect::<Vec<_>>()
                == ["openapp_widget", "Sizable"];
            let allowed = if trait_path.is_ident("Renderable") {
                &["paint"][..]
            } else if trait_path.is_ident("Widget") {
                &["style_properties", "layout_style"][..]
            } else if is_sizable {
                &["sizing", "sizing_mut"][..]
            } else {
                return false;
            };
            if i.items.len() != allowed.len() {
                return false;
            }
            for item in &i.items {
                let ImplItem::Fn(f) = item else {
                    return false;
                };
                if !allowed.iter().any(|name| f.sig.ident == *name) {
                    return false;
                }
                if f.sig.ident == "paint" {
                    paints += 1;
                    if !paint(&f.block) {
                        return false;
                    }
                }
                if f.sig.ident == "layout_style" {
                    if f.block.stmts.len() != 1 {
                        return false;
                    }
                    let Stmt::Expr(expr, None) = &f.block.stmts[0] else {
                        return false;
                    };
                    if !call(expr, "openapp_widget::Sizable::into_layout_style")
                        .is_some_and(|args| args.len() == 1 && path(&args[0], "self"))
                    {
                        return false;
                    }
                }
                if is_sizable {
                    if f.block.stmts.len() != 1 {
                        return false;
                    }
                    let Stmt::Expr(Expr::Reference(reference), None) = &f.block.stmts[0] else {
                        return false;
                    };
                    if !field(&reference.expr, "self", "sizing")
                        || reference.mutability.is_some() != (f.sig.ident == "sizing_mut")
                    {
                        return false;
                    }
                }
                // Non-paint hooks must not read or write the result channel.
                if f.sig.ident != "paint" {
                    struct ResultUse(bool);
                    impl<'ast> syn::visit::Visit<'ast> for ResultUse {
                        fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
                            if matches!(&f.member,syn::Member::Named(n) if n=="result") {
                                self.0 = true;
                            }
                            syn::visit::visit_expr_field(self, f);
                        }
                    }
                    let mut use_check = ResultUse(false);
                    syn::visit::Visit::visit_block(&mut use_check, &f.block);
                    if use_check.0 {
                        return false;
                    }
                }
            }
        }
    }
    struct ReplayConstructions {
        creations: usize,
        result_fields: usize,
    }
    impl<'ast> syn::visit::Visit<'ast> for ReplayConstructions {
        fn visit_expr_struct(&mut self, e: &'ast syn::ExprStruct) {
            if e.path.is_ident("PageReplay") {
                self.creations += 1;
            }
            syn::visit::visit_expr_struct(self, e);
        }
        fn visit_expr_field(&mut self, e: &'ast syn::ExprField) {
            if matches!(&e.member,syn::Member::Named(n) if n=="result") {
                self.result_fields += 1;
            }
            syn::visit::visit_expr_field(self, e);
        }
    }
    let mut creations = ReplayConstructions {
        creations: 0,
        result_fields: 0,
    };
    syn::visit::Visit::visit_file(&mut creations, &file);
    exports == 1
        && paints == 1
        && replay_impls == 3
        && replay_types == 1
        && creations.creations == 1
        && creations.result_fields == 1
}

#[test]
fn page_replay_result_is_only_a_synchronous_local_export_outcome() {
    assert!(page_replay_is_synchronous_outcome(concat!(include_str!("../../../openapp-widgets/src/rich_doc_area.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/query.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/builders.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/editing.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/cell_editor.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/handle.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/paint.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/events.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/accessibility.rs"), "\n", include_str!("../../../openapp-widgets/src/rich_doc_area/widget.rs"))),
        "PageReplay result classification requires a fresh local cell, one real detached export, its actual bool producer, and immediate readback; no event/later-frame producer");
}

#[test]
fn page_replay_outcome_control_rejects_event_writers_retained_result_and_wrong_order() {
    let good = r#"
struct PageReplay { sizing: openapp_widget::LayoutStyle, handle: RichDocAreaHandle, page: usize, result: Rc<Cell<bool>> }
impl RichDocAreaHandle {
    pub fn paint_page(&self, ctx: &mut PaintCtx<'_>, page: usize, destination: &DetachedPaintFixture) -> bool {
        let result = Rc::new(Cell::new(false));
        let replay = PageReplay { sizing: openapp_widget::LayoutStyle::default(), handle: self.clone(), page, result: result.clone() };
        destination.paint_leaf(ctx, &replay);
        result.get()
    }
}
impl Renderable for PageReplay {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.result.set(self.handle.with_page_query(|core|Some(core.paint_page(ctx,self.page,bounds))).unwrap_or(false));
    }
}
impl openapp_widget::Sizable for PageReplay {
    fn sizing(&self) -> &openapp_widget::LayoutStyle { &self.sizing }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle { &mut self.sizing }
}
impl Widget for PageReplay {
    fn style_properties(&self) -> Option<&StyleProps> { None }
    fn layout_style(&self) -> LayoutStyle { openapp_widget::Sizable::into_layout_style(self) }
}
"#;
    assert!(page_replay_is_synchronous_outcome(good));
    for bad in [
        good.replace("sizing: openapp_widget::LayoutStyle,", "sizing: Cell<openapp_widget::LayoutStyle>,"),
        good.replace("sizing: openapp_widget::LayoutStyle,", "sizing: openapp_widget::LayoutStyle, extra: Cell<bool>,"),
        good.replace("sizing: openapp_widget::LayoutStyle::default(),", "sizing: self.saved_sizing.clone(),"),
        good.replace("openapp_widget::Sizable::into_layout_style(self)", "LayoutStyle::default()"),
        good.replace("&self.sizing }", "&self.saved_sizing }"),
        good.replace("&mut self.sizing }", "self.result.set(true); &mut self.sizing }"),
        good.replace("let result = Rc::new(Cell::new(false));", "let result = self.saved_result.clone();"),
        good.replace("destination.paint_leaf(ctx, &replay);\n        result.get()", "let early = result.get(); destination.paint_leaf(ctx, &replay); early"),
        good.replace("destination.paint_leaf(ctx, &replay);", ""),
        good.replace("destination.paint_leaf(ctx, &replay);", "destination.paint(ctx, &replay);"),
        good.replace("self.handle.with_page_query(|core|Some(core.paint_page(ctx,self.page,bounds))).unwrap_or(false)", "true"),
        good.replace("self.handle.with_page_query", "self.other.with_page_query"),
        good.replace("Some(core.paint_page", "Some(other.paint_page"),
        good.replace("|core|Some", "|other|Some"),
        good.replace("unwrap_or(false)", "unwrap_or(true)"),
        good.replace("with_page_query", "with_geometry_query"),
        good.replace("Some(core.paint_page(ctx,self.page,bounds))", "Some(true)"),
        good.replace("result.get()", "true"),
        good.replace("impl Widget for PageReplay {", "impl Widget for PageReplay { fn handle(&mut self) { self.result.set(true); }"),
        format!("{good}\nimpl PageReplay {{ fn retain(&self) {{ self.result.set(true); }} }}"),
        format!("{good}\nfn event_writer(replay: &PageReplay) {{ replay.result.set(true); }}"),
        good.replace("None }", "self.result.set(true); None }"),
        format!("// {good}").lines().map(|line|format!("// {line}\n")).collect::<String>(),
    ] {
        assert!(!page_replay_is_synchronous_outcome(&bad), "synchronous-result negative control escaped");
    }
}

// w5-126: reverse census over declared fields and explicitly classified TLS
// statics. The roster also contains model/animation owners, not only Cell types.
fn declared_fields(
    source: &str,
    aliases: Option<&[(String, String)]>,
) -> std::collections::BTreeSet<String> {
    use syn::visit::{self, Visit};
    struct CellType<'a> {
        aliases: &'a [(String, String)],
        seen: bool,
    }
    impl<'ast> Visit<'ast> for CellType<'_> {
        fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
            let mut path = node
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            if node
                .path
                .segments
                .last()
                .is_some_and(|s| matches!(s.arguments, syn::PathArguments::AngleBracketed(_)))
            {
                path.push('<');
            }
            self.seen |= type_is_cell(&path, self.aliases);
            visit::visit_type_path(self, node);
        }
    }
    struct Fields<'a> {
        aliases: Option<&'a [(String, String)]>,
        found: std::collections::BTreeSet<String>,
    }
    impl<'ast> Visit<'ast> for Fields<'_> {
        fn visit_item(&mut self, node: &'ast syn::Item) {
            // Reverse declaration coverage still includes every live fixture
            // named by an existing TestFixture row. Only the production-state
            // forward census omits proven inline test scopes.
            if self.aliases.is_some() {
                let attrs: &[syn::Attribute] = match node {
                    syn::Item::Const(x) => &x.attrs,
                    syn::Item::Enum(x) => &x.attrs,
                    syn::Item::ExternCrate(x) => &x.attrs,
                    syn::Item::Fn(x) => &x.attrs,
                    syn::Item::ForeignMod(x) => &x.attrs,
                    syn::Item::Impl(x) => &x.attrs,
                    syn::Item::Macro(x) => &x.attrs,
                    syn::Item::Mod(x) => &x.attrs,
                    syn::Item::Static(x) => &x.attrs,
                    syn::Item::Struct(x) => &x.attrs,
                    syn::Item::Trait(x) => &x.attrs,
                    syn::Item::TraitAlias(x) => &x.attrs,
                    syn::Item::Type(x) => &x.attrs,
                    syn::Item::Union(x) => &x.attrs,
                    syn::Item::Use(x) => &x.attrs,
                    _ => &[][..],
                };
                let implicit_test = matches!(node,syn::Item::Fn(x)if x.attrs.iter().any(|a|a.path().is_ident("test")));
                let mut effective = attrs.to_vec();
                if implicit_test {
                    effective.push(syn::parse_quote!(#[cfg(test)]));
                }
                if xtask::feature_test_inventory::test_only_attributes(&effective)
                    .expect("actual compiler cfg")
                {
                    return;
                }
            }
            visit::visit_item(self, node);
        }
        fn visit_field(&mut self, node: &'ast syn::Field) {
            if self.aliases.is_some()
                && xtask::feature_test_inventory::test_only_attributes(&node.attrs)
                    .expect("field compiler cfg")
            {
                return;
            }

            let include = self.aliases.is_none_or(|aliases| {
                let mut ty = CellType {
                    aliases,
                    seen: false,
                };
                ty.visit_type(&node.ty);
                ty.seen
            });
            if include {
                if let Some(name) = &node.ident {
                    self.found.insert(name.to_string());
                }
            }
            visit::visit_field(self, node);
        }
        fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
            // The original forward sweep concerns fields; the reverse roster
            // also explicitly classifies the spell-runner TLS statics.
            if self.aliases.is_none() {
                self.found.insert(node.ident.to_string());
            }
            visit::visit_item_static(self, node);
        }
        fn visit_macro(&mut self, node: &'ast syn::Macro) {
            if node
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "thread_local")
            {
                let parsed = syn::parse2::<syn::File>(node.tokens.clone())
                    .expect("classified TLS declarations");
                self.visit_file(&parsed);
            }
            visit::visit_macro(self, node);
        }
    }
    let parsed = syn::parse_file(source).expect("valid classified widget source");
    let mut fields = Fields {
        aliases,
        found: Default::default(),
    };
    fields.visit_file(&parsed);
    fields.found
}
fn declared_classification_fields(source: &str) -> std::collections::BTreeSet<String> {
    declared_fields(source, None)
}
fn stale_classification_rows<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
    fields: &std::collections::BTreeSet<(String, String)>,
) -> Vec<String> {
    let mut stale = rows
        .into_iter()
        .filter(|(module, field)| !fields.contains(&(module.to_string(), field.to_string())))
        .map(|(module, field)| format!("{module}::{field}"))
        .collect::<Vec<_>>();
    stale.sort();
    stale.dedup();
    stale
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=every classification row resolves to an actual field or classified TLS static; deleted declarations are surfaced by module and name
#[test]
fn every_paint_cell_classification_resolves_to_a_live_declaration() {
    let mut fields = std::collections::BTreeSet::new();
    for (module, source) in MODULES {
        for field in declared_classification_fields(source) {
            fields.insert((module.to_string(), field));
        }
    }
    assert!(!fields.is_empty(), "empty reverse field census");
    let stale = stale_classification_rows(
        ALLOWLIST.iter().map(|(module, field, _)| (*module, *field)),
        &fields,
    );
    assert!(
        stale.is_empty(),
        "stale paint-cell classifications:\n{}",
        stale.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the reverse detector names a removed or wrong-module row while retaining inline, nested, aliased, migrated and TLS declarations and rejecting docs
#[test]
fn stale_row_detector_names_removed_fields_and_keeps_live_declarations() {
    let source = r#"
        // absent: Cell<u32>
        struct Probe { kept: Cell<u32>, wrapped: Option<std::cell::RefCell<u32>>, alias: Cached, migrated: Signal<u32>, trap: MyCell<u32> }
        mod tests { struct Inline { counter: Cell<u32> } }
        thread_local! { static TOKEN: Cell<u32> = const {Cell::new(0)}; }
    "#;
    let names = declared_classification_fields(source);
    assert_eq!(
        names,
        std::collections::BTreeSet::from(
            ["kept", "wrapped", "alias", "counter", "migrated", "trap", "TOKEN"].map(str::to_owned)
        )
    );
    let fields = names
        .into_iter()
        .map(|name| ("probe.rs".to_owned(), name))
        .collect();
    let rows = [
        ("probe.rs", "kept"),
        ("probe.rs", "alias"),
        ("probe.rs", "absent"),
        ("probe.rs", "ghost"),
        ("wrong.rs", "kept"),
    ];
    assert_eq!(
        stale_classification_rows(rows, &fields),
        ["probe.rs::absent", "probe.rs::ghost", "wrong.rs::kept"]
    );
}

// w5-126 forward grammar control, before re-pointing to the declaration parser.
fn collect_mutable_field_names(
    source: &str,
    aliases: &[(String, String)],
) -> std::collections::BTreeSet<String> {
    declared_fields(source, Some(aliases))
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the forward census accepts real mutable fields but rejects function parameters and raw-string fixture declarations
#[test]
fn forward_cell_census_reads_fields_not_parameters_or_literal_fixtures() {
    let source = r##"
        struct Real {
            actual: Cell<u32>,
        }
        fn callback(
            parameter: Rc<RefCell<u32>>,
        ) {}
        const FIXTURE:&str=r#"
            struct Fake {
                imaginary: Cell<u32>,
            }
        "#;
    "##;
    assert_eq!(
        collect_mutable_field_names(source, &[]),
        std::collections::BTreeSet::from(["actual".to_owned()])
    );
}

// SEAM-TEST-TAXONOMY: cell=D10×ProductionSourceScope; kind=structural; mechanism=compiler-proven inline test fixtures leave only the forward shipping-state census while reverse fixture declarations stay covered
#[test]
fn forward_cell_census_skips_proven_inline_tests_but_keeps_mixed_and_unknown_scopes() {
    let source = r#"
        struct Shipping{actual:Cell<u32>}
        #[cfg(test)] mod tests{struct Fixture{counter:Cell<u32>}}
        #[cfg(all(test,feature="extra"))] struct NativeFixture{native:RefCell<u32>}
        #[test] fn fixture(){struct Local{local:Cell<u32>}}
        #[cfg(not(test))] #[test] fn unreachable(){struct DeadTest{dead_test:Cell<u32>}}
        #[cfg(any(test,feature="extra"))] struct Mixed{mixed:Cell<u32>}
        #[cfg(any())] struct Dead{dead:Cell<u32>}
        struct Fields{#[cfg(test)] test_field:Cell<u32>,ordinary:Cell<u32>}
    "#;
    assert_eq!(
        collect_mutable_field_names(source, &[]),
        ["actual", "dead", "dead_test", "mixed", "ordinary"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    let reverse = declared_classification_fields(source);
    for name in ["counter", "native", "local", "test_field"] {
        assert!(
            reverse.contains(name),
            "reverse fixture roster must retain {name}"
        );
    }
}

// The whole program, rather than the names of its two cells, justifies these
// local-export rows. Extra hooks, aliases that escape the fresh cells, changed
// bool producers or unconditional success all invalidate the classification.
fn pdf_page_is_synchronous_export_program(source: &str) -> bool {
    use local_export_syntax::*;
    use syn::{
        visit::{self, Visit},
        Expr, ImplItem, Item, Stmt,
    };
    fn number(e: &Expr, value: f32) -> bool {
        matches!(e,Expr::Lit(l)if match &l.lit{syn::Lit::Int(n)=>matches!(n.base10_parse::<f32>(),Ok(actual)if actual==value),syn::Lit::Float(n)=>matches!(n.base10_parse::<f32>(),Ok(actual)if actual==value),_=>false})
    }
    fn boolean(e: &Expr, value: bool) -> bool {
        matches!(e,Expr::Lit(l)if matches!(&l.lit,syn::Lit::Bool(b)if b.value==value))
    }
    fn statement(s: &Stmt) -> Option<&Expr> {
        match s {
            Stmt::Expr(e, Some(_)) => Some(e),
            _ => None,
        }
    }
    fn setter(e: &Expr, owner: &str, value: impl FnOnce(&Expr) -> bool) -> bool {
        method(e, "set")
            .is_some_and(|m| path(&m.receiver, owner) && m.args.len() == 1 && value(&m.args[0]))
    }
    fn inputs(c: &syn::ExprClosure, names: &[&str]) -> bool {
        c.asyncness.is_none()&&c.inputs.len()==names.len()&&c.inputs.iter().zip(names).all(|(p,name)|matches!(p,syn::Pat::Ident(i)if i.ident==*name&&i.by_ref.is_none()&&i.mutability.is_none()))
    }
    fn fresh(e: &Expr, value: impl FnOnce(&Expr) -> bool) -> bool {
        call(e, "Rc::new")
            .filter(|a| a.len() == 1)
            .and_then(|a| call(&a[0], "Cell::new"))
            .is_some_and(|a| a.len() == 1 && value(&a[0]))
    }
    fn wrapped_type<'a>(ty: &'a syn::Type, name: &str) -> Option<&'a syn::Type> {
        let syn::Type::Path(p) = ty else {
            return None;
        };
        if p.qself.is_some() || p.path.segments.len() != 1 || p.path.segments[0].ident != name {
            return None;
        }
        let syn::PathArguments::AngleBracketed(a) = &p.path.segments[0].arguments else {
            return None;
        };
        if a.args.len() != 1 {
            return None;
        }
        match &a.args[0] {
            syn::GenericArgument::Type(t) => Some(t),
            _ => None,
        }
    }
    fn scalar_type(ty: &syn::Type, name: &str) -> bool {
        matches!(ty,syn::Type::Path(p)if p.qself.is_none()&&p.path.is_ident(name))
    }
    fn write(block: &syn::Block) -> bool {
        let find = |name: &str| {
            let values = block
                .stmts
                .iter()
                .filter_map(|s| local(s, name))
                .collect::<Vec<_>>();
            (values.len() == 1).then(|| values[0])
        };
        let Some(page) = find("page") else {
            return false;
        };
        let Some(painted) = find("painted") else {
            return false;
        };
        if !fresh(page, |e| number(e, 0.0)) || !fresh(painted, |e| boolean(e, false)) {
            return false;
        }
        let Some(Expr::Struct(root)) = find("root") else {
            return false;
        };
        if !root.path.is_ident("PdfPage") || root.rest.is_some() || root.fields.len() != 4 {
            return false;
        }
        for f in &root.fields {
            let good = match &f.member {
                syn::Member::Named(n) if n == "sizing" => {
                    call(&f.expr, "openapp_widget::LayoutStyle::default")
                        .is_some_and(|a| a.is_empty())
                }
                syn::Member::Named(n) if n == "content" => method(&f.expr, "clone")
                    .is_some_and(|m| field(&m.receiver, "self", "content") && m.args.is_empty()),
                syn::Member::Named(n) if n == "page" => cloned(&f.expr, "page"),
                syn::Member::Named(n) if n == "painted" => cloned(&f.expr, "painted"),
                _ => false,
            };
            if !good {
                return false;
            }
        }
        let Some(Stmt::Expr(tail, None)) = block.stmts.last() else {
            return false;
        };
        let Some(mapped) = method(tail, "map_err") else {
            return false;
        };
        if mapped.args.len() != 1 || !path(&mapped.args[0], "RichDocPdfError::Output") {
            return false;
        }
        let Some(arena) = call(
            &mapped.receiver,
            "openapp_widget::WidgetArena::with_isolated_widget",
        )
        .filter(|a| a.len() == 2) else {
            return false;
        };
        if !call(&arena[0], "Box::new").is_some_and(|a| a.len() == 1 && path(&a[0], "root")) {
            return false;
        }
        let Expr::Closure(scope) = &arena[1] else {
            return false;
        };
        if !inputs(scope, &["arena", "id", "widget"]) {
            return false;
        }
        let Expr::Block(scope) = scope.body.as_ref() else {
            return false;
        };
        let Some(Stmt::Expr(encode, None)) = scope.block.stmts.last() else {
            return false;
        };
        let Some(args) = call(encode, "pdf::encode_pdf").filter(|a| a.len() == 5) else {
            return false;
        };
        if !path(&args[0], "writer")
            || !matches!(&args[1],Expr::Reference(r)if r.mutability.is_none()&&path(&r.expr,"pages"))
            || !path(&args[2], "metadata")
            || !path(&args[3], "options")
        {
            return false;
        }
        let Expr::Closure(draw) = &args[4] else {
            return false;
        };
        if !inputs(draw, &["ordinal", "painter"]) {
            return false;
        }
        let Expr::Block(draw) = draw.body.as_ref() else {
            return false;
        };
        let s = &draw.block.stmts;
        if s.len() != 9 {
            return false;
        }
        fn dimension(e: &Expr, axis: &str) -> bool {
            let Expr::Field(f) = e else {
                return false;
            };
            if !matches!(&f.member,syn::Member::Named(n)if n==axis) {
                return false;
            }
            let Expr::Index(index) = f.base.as_ref() else {
                return false;
            };
            path(&index.expr, "pages") && path(&index.index, "ordinal")
        }
        if !statement(&s[1]).is_some_and(|e| {
            setter(e, "page_bounds", |v| {
                call(v, "Some")
                    .filter(|a| a.len() == 1)
                    .and_then(|a| call(&a[0], "Rect::new"))
                    .is_some_and(|a| {
                        a.len() == 4
                            && number(&a[0], 0.0)
                            && number(&a[1], 0.0)
                            && dimension(&a[2], "width")
                            && dimension(&a[3], "height")
                    })
            })
        }) {
            return false;
        }
        if !statement(&s[0]).is_some_and(|e| setter(e, "page", |v| path(v, "ordinal")))
            || !statement(&s[2]).is_some_and(|e| setter(e, "painted", |v| boolean(v, false)))
        {
            return false;
        }
        let Stmt::Local(ctx) = &s[3] else {
            return false;
        };
        if !matches!(&ctx.pat,syn::Pat::Ident(p)if p.ident=="ctx"&&p.mutability.is_some()&&p.by_ref.is_none())
        {
            return false;
        }
        let Some(init) = ctx.init.as_ref().filter(|i| i.diverge.is_none()) else {
            return false;
        };
        let Some(args) = call(&init.expr, "PaintCtx::new").filter(|a| a.len() == 5) else {
            return false;
        };
        if !path(&args[0], "painter")
            || !method(&args[1], "clone")
                .is_some_and(|m| field(&m.receiver, "style", "computed") && m.args.is_empty())
            || !number(&args[2], 1.0)
            || !path(&args[3], "id")
            || !path(&args[4], "arena")
        {
            return false;
        }
        if !matches!(statement(&s[4]),Some(Expr::Assign(a))if field(&a.left,"ctx","target")&&path(&a.right,"openapp_widget::PaintTarget::Print"))
        {
            return false;
        }
        if !matches!(statement(&s[5]),Some(Expr::Assign(a))if field(&a.left,"ctx","direction")&&call(&a.right,"direction").is_some_and(|args|args.len()==1&&field(&args[0],"style","direction")))
        {
            return false;
        }
        if !matches!(statement(&s[6]),Some(Expr::Assign(a))if path(&a.left,"ctx")&&method(&a.right,"with_app_theme").is_some_and(|w|path(&w.receiver,"ctx")&&w.args.len()==1&&call(&w.args[0],"Rc::new").is_some_and(|args|args.len()==1&&method(&args[0],"clone").is_some_and(|m|field(&m.receiver,"style","theme")&&m.args.is_empty()))))
        {
            return false;
        }
        if !statement(&s[7]).and_then(|e|method(e,"paint_leaf")).is_some_and(|m|path(&m.receiver,"fixture")&&m.args.len()==2&&matches!(&m.args[0],Expr::Reference(r)if r.mutability.is_some()&&path(&r.expr,"ctx"))&&path(&m.args[1],"widget")){return false;}
        let Stmt::Expr(Expr::If(result), None) = &s[8] else {
            return false;
        };
        if !method(&result.cond, "get")
            .is_some_and(|m| path(&m.receiver, "painted") && m.args.is_empty())
            || result.then_branch.stmts.len() != 1
        {
            return false;
        }
        if !matches!(&result.then_branch.stmts[0],Stmt::Expr(e,None)if call(e,"Ok").is_some_and(|a|a.len()==1&&matches!(&a[0],Expr::Tuple(t)if t.elems.is_empty())))
        {
            return false;
        }
        let Some((_, branch)) = &result.else_branch else {
            return false;
        };
        let Expr::Block(branch) = branch.as_ref() else {
            return false;
        };
        matches!(&branch.block.stmts[..],[Stmt::Expr(e,None)]if call(e,"Err").is_some_and(|a|a.len()==1&&call(&a[0],"PdfError::RenderFailed").is_some_and(|a|a.len()==1&&path(&a[0],"ordinal"))))
    }
    fn paint(block: &syn::Block) -> bool {
        let [Stmt::Expr(e, Some(_))] = &block.stmts[..] else {
            return false;
        };
        let Some(set) = method(e, "set") else {
            return false;
        };
        if !field(&set.receiver, "self", "painted") || set.args.len() != 1 {
            return false;
        }
        let Some(paint) = method(&set.args[0], "paint_page") else {
            return false;
        };
        field(&paint.receiver, "self", "content")
            && paint.args.len() == 3
            && path(&paint.args[0], "ctx")
            && path(&paint.args[2], "bounds")
            && method(&paint.args[1], "get")
                .is_some_and(|m| field(&m.receiver, "self", "page") && m.args.is_empty())
    }
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    let (mut types, mut writers, mut paints, mut implementations) = (0, 0, 0, 0);
    for item in &file.items {
        match item {
            Item::Struct(s) if s.ident == "PdfPage" => {
                types += 1;
                if !matches!(s.vis, syn::Visibility::Inherited) || s.fields.len() != 4 {
                    return false;
                }
                for f in &s.fields {
                    if !matches!(f.vis, syn::Visibility::Inherited) {
                        return false;
                    }
                    let Some(name) = &f.ident else {
                        return false;
                    };
                    let good = match name.to_string().as_str() {
                        "page" => wrapped_type(&f.ty, "Rc")
                            .and_then(|t| wrapped_type(t, "Cell"))
                            .is_some_and(|t| scalar_type(t, "usize")),
                        "painted" => wrapped_type(&f.ty, "Rc")
                            .and_then(|t| wrapped_type(t, "Cell"))
                            .is_some_and(|t| scalar_type(t, "bool")),
                        "content" => wrapped_type(&f.ty, "Rc")
                            .is_some_and(|t| scalar_type(t, "DocContentSnapshot")),
                        "sizing" => {
                            matches!(&f.ty,syn::Type::Path(p)if p.qself.is_none()&&p.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>()==["openapp_widget","LayoutStyle"])
                        }
                        _ => false,
                    };
                    if !good {
                        return false;
                    }
                }
            }
            Item::Impl(i) => {
                let syn::Type::Path(owner) = i.self_ty.as_ref() else {
                    continue;
                };
                if owner.path.is_ident("RichDocPdfSnapshot") && i.trait_.is_none() {
                    for item in &i.items {
                        if let ImplItem::Fn(f) = item {
                            if f.sig.ident == "write" {
                                writers += 1;
                                if !write(&f.block) {
                                    return false;
                                }
                            }
                        }
                    }
                }
                if owner.path.is_ident("PdfPage") {
                    implementations += 1;
                    let Some((_, tr, _)) = &i.trait_ else {
                        return false;
                    };
                    let tr = tr
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect::<Vec<_>>()
                        .join("::");
                    let allowed = match tr.as_str() {
                        "Renderable" => &["paint"][..],
                        "Widget" => &["style_properties", "layout_style"][..],
                        "openapp_widget::Sizable" => &["sizing", "sizing_mut"][..],
                        _ => return false,
                    };
                    if i.items.len() != allowed.len() {
                        return false;
                    }
                    for item in &i.items {
                        let ImplItem::Fn(f) = item else {
                            return false;
                        };
                        if !allowed.iter().any(|n| f.sig.ident == *n) {
                            return false;
                        }
                        if f.sig.ident == "paint" {
                            paints += 1;
                            if !paint(&f.block) {
                                return false;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    struct Uses {
        writer: bool,
        creations: usize,
        page_fields: usize,
        painted_fields: usize,
        page_paths: usize,
        painted_paths: usize,
    }
    impl<'ast> Visit<'ast> for Uses {
        // `page` parameters in immutable geometry readers are distinct bindings.
        // Count uses of the raw local cells only inside their checked writer;
        // all field reads/writes and PdfPage implementations remain global guards.
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            let previous = self.writer;
            self.writer = f.sig.ident == "write";
            visit::visit_impl_item_fn(self, f);
            self.writer = previous;
        }
        fn visit_item(&mut self, i: &'ast Item) {
            let attrs = match i {
                Item::Mod(m) => Some(&m.attrs),
                Item::Fn(f) => Some(&f.attrs),
                _ => None,
            };
            if attrs.is_some_and(|a| {
                xtask::feature_test_inventory::test_only_attributes(a)
                    .expect("native PDF source cfg")
            }) {
                return;
            }
            visit::visit_item(self, i);
        }
        fn visit_expr_struct(&mut self, s: &'ast syn::ExprStruct) {
            if s.path.is_ident("PdfPage") {
                self.creations += 1;
            }
            visit::visit_expr_struct(self, s);
        }
        fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
            if let syn::Member::Named(n) = &f.member {
                if n == "page" {
                    self.page_fields += 1;
                }
                if n == "painted" {
                    self.painted_fields += 1;
                }
            }
            visit::visit_expr_field(self, f);
        }
        fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
            if self.writer && p.path.is_ident("page") {
                self.page_paths += 1;
            }
            if self.writer && p.path.is_ident("painted") {
                self.painted_paths += 1;
            }
            visit::visit_expr_path(self, p);
        }
    }
    let mut uses = Uses {
        writer: false,
        creations: 0,
        page_fields: 0,
        painted_fields: 0,
        page_paths: 0,
        painted_paths: 0,
    };
    uses.visit_file(&file);
    types == 1
        && writers == 1
        && paints == 1
        && implementations == 3
        && uses.creations == 1
        && uses.page_fields == 1
        && uses.painted_fields == 1
        && uses.page_paths == 3
        && uses.painted_paths == 3
}
// SEAM-TEST-TAXONOMY: cell=D10×DetachedPdfProgram; kind=structural; mechanism=the actual private PDF leaf's only raw cells belong to a synchronous ordinal/reset/native-paint/typed-outcome program with no event or retained writer
#[test]
fn pdf_page_cells_are_only_a_synchronous_checked_export_program() {
    assert!(pdf_page_is_synchronous_export_program(include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_export.rs")),"PDF page/result rows require fresh local cells, explicit native paint per ordinal and typed failure readback");
}
// SEAM-TEST-TAXONOMY: cell=D10×DetachedPdfProgram; kind=structural; mechanism=real current-source countercontrols reject escaping cells, wrong ordinal, false-success result, public owner, event writer and fake paint producer
#[test]
fn pdf_export_classification_rejects_event_retention_and_false_success() {
    let source = include_str!("../../../openapp-widgets/src/rich_doc_area/pdf_export.rs");
    assert!(pdf_page_is_synchronous_export_program(source));
    for bad in [
        source.replace("struct PdfPage {", "pub struct PdfPage {"),
        source.replace("page.set(ordinal);", "page.set(ordinal + 1);"),
        source.replace("pages[ordinal].width", "pages[0].width"),
        source.replace("pages[ordinal].height", "pages[0].height"),
        source.replace("page_bounds.set(", "wrong_bounds.set("),
        source.replace(
            "let size = self.page_size();",
            "let retained = page.clone(); let size = self.page_size();",
        ),
        source.replace(
            "let size = self.page_size();",
            "let retained = painted.clone(); let size = self.page_size();",
        ),
        source.replace("painted.set(false);", "painted.set(true);"),
        source.replace("if painted.get() {", "if true {"),
        source.replace(
            "self.content.paint_page(ctx, self.page.get(), bounds)",
            "true",
        ),
        source.replace("Box::new(root)", "Box::new(retain(root))"),
        source.replace("page: page.clone()", "page: escape(&page)"),
        format!("{source}\nimpl PdfPage {{ fn event(&self) {{ self.painted.set(true); }} }}"),
        format!("{source}\nfn retained_writer(p:&PdfPage) {{ p.page.set(4); }}"),
    ] {
        assert_ne!(
            bad, source,
            "countercontrol must really edit production source"
        );
        assert!(
            !pdf_page_is_synchronous_export_program(&bad),
            "changed export program cannot keep this benign classification"
        );
    }
}
