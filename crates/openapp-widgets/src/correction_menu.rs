//! Spelling-correction menu rows, shared by the editable-text widgets.
//!
//! The right-click handlers on `TextField` / `TextArea` (and their
//! `RichTextField` / `RichTextArea` clones) mount a REAL context menu that is
//! spell-aware: when the right-click lands inside a misspelled word, the menu
//! leads with the spell-check provider's suggestions plus "Add to Dictionary" /
//! "Ignore" above the standard Cut/Copy/Paste/Select-All rows.
//!
//! This module is the shared, model-agnostic composition + mount path so all
//! four widgets carry identical menu-building logic; the per-widget handler does
//! only the geometry-specific hit-test (mapping the window-local click point to a
//! model byte offset against its own padding / font size) and supplies the
//! suggestion-replacement closure (which differs: the rich variants inherit the
//! word's style via `StyledTextModel::replace_styled`; the plain variants use
//! `TextModel::replace`).
//!
//! # No new public symbols
//!
//! Everything here is `pub(crate)`. The menu machinery
//! composes the existing menu entries with the shared typed point presenter.
//! The receiving runtime owns each presentation's activation guard. The spell-check seam
//! ([`openapp_text::SpellCheckProvider`] / [`openapp_text::SpellCheckStore`]) is
//! re-used as-is. No public type or fn is added.
//!
//! # Add / Ignore routing
//!
//! "Add to Dictionary" and "Ignore" delegate to the OS by default (macOS:
//! `NSSpellChecker` `learnWord:` / `ignoreWord:inSpellDocumentWithTag:`). An app
//! MAY install an optional [`openapp_text::SpellCheckStore`] to override that
//! delegate with its own persistence; there is **no required default
//! `SpellCheckStore` impl**. When a store is installed, Add routes to
//! `SpellCheckStore::add` and Ignore to `SpellCheckStore::ignore_in_session`;
//! otherwise the macOS OS delegate is used (and on non-macOS the routing is a
//! documented no-op — `NoOpSpellChecker` never flags a word, so the spell rows
//! never surface anyway).

use std::cell::RefCell;
use std::rc::Rc;

use crate::bundled_i18n::tr;
use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Locale, Point};
use openapp_text::{LaidOutParagraph, MisspelledSpan, SpellCheckStore};
use openapp_widget::EventCtx;

use crate::context_menu::{
    system_clipboard_has_text, ContextMenuCtx, ContextMenuEntry, ContextMenuSource,
};

/// The frozen upper bound on the number of suggestion rows the correction menu
/// shows (the macOS Cocoa convention is a handful). The behavioral witness
/// asserts the mounted item set is the provider's suggestions truncated to this
/// bound plus Add + Ignore.
pub(crate) const MAX_SUGGESTIONS: usize = 5;

/// Shared, app-installed [`SpellCheckStore`] override. `Rc<RefCell<dyn …>>`
/// because `add` / `ignore_in_session` take `&mut self`. `None` on the widget
/// means "no app override" → Add/Ignore use the OS delegate.
pub(crate) type SharedStore = Rc<RefCell<dyn SpellCheckStore>>;

/// The localized "Add to Dictionary" label (resolves to the message KEY when no
/// locale bundle is installed — see the i18n note in the witness).
fn add_label() -> String {
    tr!("context-menu-add-to-dictionary").into_owned()
}

/// The localized "Ignore" label.
fn ignore_label() -> String {
    tr!("context-menu-ignore-spelling").into_owned()
}

/// The active locale to query suggestions / route Add/Ignore against — the
/// process-global active locale (the same source `tr!` resolves against),
/// degrading to [`Locale::EN_US`] when no locale service is installed.
pub(crate) fn active_locale() -> Locale {
    openapp_i18n::strings_locale_signal()
        .map(|s| s.get())
        .unwrap_or(Locale::EN_US)
}

/// Map a committed-space click `point` to a model byte offset against a paragraph
/// the widget already laid out with its OWN geometry (single-line
/// `from_simple_string` for the fields, soft-wrapped `layout_styled` for the
/// areas). Text is drawn at `bounds.origin + (pad_left, pad_top)`, so the click
/// is converted to paragraph-local coordinates before the hit-test.
///
/// Returns `None` when the click misses the text extent (e.g. the padding
/// gutter) or there are no bounds yet (never painted).
pub(crate) fn hit_test_byte_in(
    point: SpacePoint<Committed>,
    bounds: Option<SpaceRect<Committed>>,
    pad_left: f32,
    pad_top: f32,
    para: &LaidOutParagraph,
) -> Option<usize> {
    let bounds = bounds?;
    let text_origin =
        SpacePoint::<Committed>::new(bounds.origin.x + pad_left, bounds.origin.y + pad_top);
    let local = SpacePoint::<Local>::new(point.x - text_origin.x, point.y - text_origin.y);
    para.hit_test(local)
}

// `simple_para` lived here: it re-shaped a field's visible text for the
// hit-test, "matching the field paint path's `from_simple_string(visible_text,
// font_size, …)`" — as its doc said. That premise is void. Paint now resolves
// the §8 cascade (+ the accessibility `text_scale`), so nothing can reproduce
// the painted geometry by re-shaping at a constant; a second shape would
// disagree with the ink by exactly the scale ratio and mismap the click. All
// four editable widgets now hit-test against `FieldParagraphCache::peek()` —
// THE paragraph the painter drew — so the geometry cannot drift by
// construction.

/// Find the misspelled span (and its word string) that CONTAINS `byte` among
/// `spans`, reading the word out of `text`. Returns `None` when the click is not
/// inside any misspelled word (the menu then degrades to exactly the default
/// editable-text menu — a strict superset preserving the existing contract).
///
/// # Boundary semantics (the trailing-edge fix)
///
/// `hit_test` (Skia `get_glyph_position_at_coordinate`) snaps a click to the
/// NEAREST caret boundary: a click on the LEFT half of a glyph maps to that
/// glyph's leading byte, a click on the RIGHT half maps to the glyph's trailing
/// byte. So a right-click on the right half of a misspelled word's LAST glyph
/// maps to `byte == span.end` — even though the click is visually ON the word.
///
/// To surface the correction rows for that everyday click position, a `byte`
/// exactly at a span's exclusive `end` is treated as INSIDE that span — UNLESS
/// some OTHER span starts at exactly `byte`. The exclusive-end boundary is shared
/// between this span's trailing edge and the next token's leading edge; if the
/// next token is ALSO misspelled (a span starts there), the boundary belongs to
/// that following span (its own leading-edge match takes precedence and this
/// trailing-edge fallback skips the shared byte), so we never steal a click from
/// an adjacent misspelled word. When the next token is correctly spelled (the
/// common case), no span starts at `byte`, so the trailing-edge click correctly
/// resolves to THIS misspelled word.
pub(crate) fn misspelled_word_at<'t>(
    spans: &[MisspelledSpan],
    byte: usize,
    text: &'t str,
) -> Option<(&'t str, std::ops::Range<usize>)> {
    // Pass 1 — interior / leading-edge match (`start <= byte < end`). This is the
    // unambiguous case and always wins over a trailing-edge fallback, so a click
    // at the shared boundary between two adjacent misspelled words resolves to
    // the FOLLOWING word (whose leading edge it is) rather than the preceding
    // one's trailing edge.
    for span in spans {
        if byte >= span.start && byte < span.end {
            return slice_span(span, text);
        }
    }
    // Pass 2 — trailing-edge fallback (`byte == end`). Only when no OTHER span
    // claimed `byte` as a leading/interior byte in pass 1 (guaranteed since pass
    // 1 returned `None`). This recovers the right-half-of-last-glyph click.
    for span in spans {
        if byte == span.end {
            return slice_span(span, text);
        }
    }
    None
}

/// Read a span's word slice with char-boundary + in-range guards so a corrupt
/// span can never panic the slice.
fn slice_span<'t>(
    span: &MisspelledSpan,
    text: &'t str,
) -> Option<(&'t str, std::ops::Range<usize>)> {
    // `span.start > span.end` is LOAD-BEARING: a reversed span whose ends are
    // both valid char boundaries AND in-bounds (e.g. 3..1 on "abcde") slips past
    // both the `> text.len()` and the `is_char_boundary` checks, so dropping it
    // would let `&text[3..1]` panic — pinned by
    // `reversed_in_bounds_span_returns_none_no_panic`. The `span.end > text.len()`
    // sub-condition is a cheap fast-path that is SUBSUMED by the char-boundary
    // guard below (an index past `len` is never a char boundary), so a mutant that
    // widens only that bound is EQUIVALENT — see the test note.
    if span.start > span.end || span.end > text.len() {
        return None;
    }
    // The worker produces spans on `unicode-segmentation` word boundaries, so
    // both ends are valid char boundaries; guard anyway.
    if text.is_char_boundary(span.start) && text.is_char_boundary(span.end) {
        return Some((&text[span.start..span.end], span.start..span.end));
    }
    None
}

/// Build the spell-augmented entry vec and mount the context menu at `point`.
///
/// `default_menu` is the widget's standing [`ContextMenu`] (the
/// `DefaultTextContextMenu` by default, or an app-supplied custom one); its rows
/// are appended below the spell rows with a LIVE [`ContextMenuCtx`] (real
/// `has_selection` / `clipboard_has_text` / `content_empty`) so the standard
/// editable-text menu is always present and correct.
///
/// When `misspelled` is `Some((word, suggestions, make_replace))`, the menu
/// leads with one suggestion row per `suggestion` (its action calls
/// `make_replace(suggestion)` — the widget-supplied model-mutation closure that
/// inherits the original span's style for the rich variants) followed by an "Add
/// to Dictionary" and an "Ignore" row routing through `provider_for_os` /
/// `store`. When `misspelled` is `None` the entry vec is EXACTLY the
/// default-menu output (the negative arm).
///
/// # Empty / whitespace suggestion filter (robustness, public seam)
///
/// A third-party [`SpellCheckProvider`] is part of the public seam; a buggy /
/// adversarial provider could return an empty or whitespace-only suggestion
/// string. Such a string would otherwise become an invisible-but-clickable row
/// whose action silently DELETES the misspelled word (replaces it with `""`), so
/// empty/whitespace-only suggestions are dropped before they become rows.
///
/// # Empty-menu suppression
///
/// If the composed entry vec is EMPTY (no spell rows AND the default menu
/// produced no rows — e.g. a right-click on an empty field with an empty
/// clipboard and no selection, where `DefaultTextContextMenu::entries` returns
/// `[]`), NO popup is mounted. A blank zero-row context menu is an observable UX
/// defect; a field with nothing to offer mounts nothing in this
/// state, and this guard keeps it so.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_and_mount(
    ctx: &mut EventCtx<'_>,
    point: SpacePoint<Committed>,
    default_menu: &dyn ContextMenuSource,
    live_ctx: ContextMenuCtx,
    misspelled: Option<SpellRows>,
    binding: Rc<crate::context_menu::ContextMenuBinding>,
    policy: &crate::editor::caret_edit::ContextMenuChoice,
    read_only: bool,
    target: crate::MenuTarget,
) {
    let request = crate::MenuRequest::new(&live_ctx, read_only, ctx.to_window(point), target);
    let entries = compose_entries(default_menu, live_ctx, misspelled);

    // Anchor in WINDOW space (the popup overlay's frame), so the popup lands
    // where the pointer is even when the host sits inside a scroll area.
    let anchor = ctx.to_window(point);
    match policy {
        crate::editor::caret_edit::ContextMenuChoice::Default => {
            present_context_menu_entries(ctx, anchor, entries, binding)
        }
        crate::editor::caret_edit::ContextMenuChoice::Custom(policy) => {
            if let Some(menu) = policy(&request, crate::MenuDefaults::new(entries, binding)) {
                present_context_menu(ctx, anchor, menu);
            }
        }
        crate::editor::caret_edit::ContextMenuChoice::None => {}
    }
}

/// **The default context-menu rows, composed once** — the spell-correction
/// rows (when the click landed on a flagged word) followed by the standard
/// editable-text rows under a LIVE context.
///
/// Split out of [`build_and_mount`] so the DOCUMENT tier can hand the very
/// same rows to an installed `.context_menu(..)` policy
/// (the one door's `MenuDefaults`): the policy composes
/// against what the widget WOULD have shown rather than rebuilding rows it
/// cannot reach (the correction rows close over provider/store state). One
/// producer, so the policy's defaults cannot drift from the real default menu.
pub(crate) fn compose_entries(
    default_menu: &dyn ContextMenuSource,
    live_ctx: ContextMenuCtx,
    misspelled: Option<SpellRows>,
) -> Vec<ContextMenuEntry> {
    let mut entries: Vec<ContextMenuEntry> = Vec::new();

    if let Some(rows) = misspelled {
        let SpellRows {
            word,
            suggestions,
            make_replace,
            add_action,
            ignore_action,
        } = rows;

        // W5 (A6-15): the correction rows are crate-INTERNAL synchronous rows
        // (`ContextMenuEntryKind::Internal`) — they perform the tier's edit
        // in-dispatch and THEN fire their id through the host's
        // `context_menu_activated()` like every other row.
        for suggestion in suggestions
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .take(MAX_SUGGESTIONS)
        {
            // Skip blank suggestions defensively: a blank label would be an
            // invisible clickable row whose action would delete the word.
            let run = make_replace(suggestion.clone());
            let id = format!("{SPELLCHECK_REPLACE}:{suggestion}");
            entries.push(ContextMenuEntry::internal(suggestion, None, id, run));
        }

        // "Add to Dictionary" / "Ignore" — localized labels; the word moves
        // into each action so the OS-delegate / store routing has it at fire
        // time.
        if let Some(add_action) = add_action {
            let add_word = word.clone();
            entries.push(ContextMenuEntry::internal(
                add_label(),
                None,
                SPELLCHECK_ADD,
                move || add_action(add_word),
            ));
        }
        if let Some(ignore_action) = ignore_action {
            entries.push(ContextMenuEntry::internal(
                ignore_label(),
                None,
                SPELLCHECK_IGNORE,
                move || ignore_action(word),
            ));
        }
    }

    entries.extend(default_menu.entries(&live_ctx));
    entries
}

/// Prefix of the keyed suggestion identity: `spellcheck.replace:<suggestion>`.
/// Each suggestion owns a distinct one-shot replacement.
pub const SPELLCHECK_REPLACE: &str = "spellcheck.replace";
/// [`ActionId`] fired by the "Add to Dictionary" row.
pub const SPELLCHECK_ADD: &str = "spellcheck.add";
/// [`ActionId`] fired by the "Ignore" row.
pub const SPELLCHECK_IGNORE: &str = "spellcheck.ignore";

/// **Shared context-menu presenter** — given a window-space `anchor` (already
/// `to_window`-mapped) and the entry vec, empty-suppress, then route to the
/// policy-appropriate presentation. Reused by the editable-text default menu
/// ([`build_and_mount`]) AND the [`crate::ContextMenuWrapper`], so both
/// present through ONE path.
///
/// # CM-5 — policy routing
///
/// Lower entries once into canonical keyed [`openapp_platform_services::MenuItem`]
/// rows using the receiving widget's binding. The shared
/// [`openapp_platform_services::native_context_menu`] door selects native
/// presentation on macOS or Windows when the policy and row shape allow it.
/// Other rows and hosts use the same in-canvas presenter.
///
/// Native requests are drained after runtime dispatch unwinds. The request
/// retains the same lowered menu for a headless, pre-create or post-close
/// fallback, so both paths preserve row identity, enabled state, the binding's
/// presentation guard and each internal edit's one-shot operation.
pub(crate) fn present_context_menu_entries(
    ctx: &mut EventCtx<'_>,
    anchor: Point,
    entries: Vec<ContextMenuEntry>,
    binding: Rc<crate::context_menu::ContextMenuBinding>,
) {
    binding.begin_menu();
    let menu = crate::Menu::new(
        entries
            .into_iter()
            .map(|entry| crate::menu_widget::lower_entry(entry, &binding))
            .collect(),
    );
    present_context_menu(ctx, anchor, menu);
}

/// The spell-specific rows for [`build_and_mount`] when the click hit a
/// misspelled word: the word string, its suggestions, and the three boxed
/// action makers/closures the widget supplies (model-type-specific).
pub(crate) struct SpellRows {
    /// The misspelled word string (captured into the Add/Ignore actions).
    pub(crate) word: String,
    /// The provider's suggestions for `word` (already bounded by the caller; the
    /// builder truncates to [`MAX_SUGGESTIONS`] defensively).
    pub(crate) suggestions: Vec<String>,
    /// Per-suggestion action maker — given the chosen suggestion string, returns
    /// the `FnOnce(&mut EventCtx)` that replaces the misspelled word's range with
    /// it (style-preserving on the rich variants).
    #[allow(clippy::type_complexity)]
    pub(crate) make_replace: Box<dyn Fn(String) -> Box<dyn FnOnce()>>,
    /// "Add to Dictionary" routing — receives the misspelled word.
    pub(crate) add_action: Option<Box<dyn FnOnce(String)>>,
    /// "Ignore" routing — receives the misspelled word.
    pub(crate) ignore_action: Option<Box<dyn FnOnce(String)>>,
}

/// Build a LIVE [`ContextMenuCtx`] from the widget's real state: whether the
/// caret has a selection, whether the system clipboard holds text, whether the
/// content is empty, and the modifier keys held at right-click time.
///
/// `modifiers` are threaded from the triggering `MouseDown::Right` (or the
/// macOS `Ctrl+Left` normalization) so a modifier-aware [`ContextMenu`] (e.g.
/// Shift+Right-Click for an alternate menu) can vary its entries.
pub(crate) fn live_ctx(
    has_selection: bool,
    content_empty: bool,
    modifiers: openapp_platform::Modifiers,
) -> ContextMenuCtx {
    ContextMenuCtx::new(has_selection, system_clipboard_has_text(), content_empty)
        .with_modifiers(modifiers)
}

/// Rich editors also accept HTML-only clipboard payloads.
pub(crate) fn live_rich_ctx(
    has_selection: bool,
    content_empty: bool,
    modifiers: openapp_platform::Modifiers,
) -> ContextMenuCtx {
    ContextMenuCtx::new(
        has_selection,
        crate::editor::clipboard::has_styled(),
        content_empty,
    )
    .with_modifiers(modifiers)
}

/// Resolve the typed host answer and app override once when composing rows.
/// Deferred callbacks still route through the owner at fire time.
#[allow(clippy::type_complexity)]
pub(crate) fn dictionary_row_actions(
    store: Option<SharedStore>,
    locale: Locale,
    native: Option<openapp_platform_services::spellcheck::SpellDictionaryActions>,
) -> (
    Option<Box<dyn FnOnce(String)>>,
    Option<Box<dyn FnOnce(String)>>,
) {
    if store.is_none() && native.is_none() {
        return (None, None);
    }
    let ignore_store = store.clone();
    let add_locale = locale.clone();
    (
        Some(Box::new(move |word| route_add(store, &word, &add_locale))),
        Some(Box::new(move |word| {
            route_ignore(ignore_store, &word, &locale)
        })),
    )
}

/// Route "Add to Dictionary" through the app store (if installed) else the macOS
/// OS delegate (`NSSpellChecker.learnWord:`); a no-op on non-macOS with no store
/// (the OS-delegate default).
pub(crate) fn route_add(store: Option<SharedStore>, word: &str, locale: &Locale) {
    if let Some(store) = store {
        store.borrow_mut().add(word, locale);
        return;
    }
    if let Some(actions) = openapp_platform_services::spellcheck::spell_dictionary_actions() {
        (actions.add)(word, locale);
    }
}

/// Route "Ignore" through the app store (if installed) else the macOS OS
/// delegate (`NSSpellChecker.ignoreWord:inSpellDocumentWithTag:`).
pub(crate) fn route_ignore(store: Option<SharedStore>, word: &str, locale: &Locale) {
    if let Some(store) = store {
        store.borrow_mut().ignore_in_session(word, locale);
        return;
    }
    if let Some(actions) = openapp_platform_services::spellcheck::spell_dictionary_actions() {
        (actions.ignore)(word, locale);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Inline unit tests — Phase 6 hardening. `misspelled_word_at` is `pub(crate)`
// so it is unit-testable here directly (the behavioral end-to-end coverage of
// the same boundary fix lives in
// `tests/spec_red_p6_correction_menu_mounts.rs`). Every assertion is a REAL
// observable: the exact `(word, range)` the lookup returns, byte-range checked
// against an INDEPENDENT `unicode-segmentation` grapheme oracle for the
// multi-byte cases.
// ─────────────────────────────────────────────────────────────────────────
/// Present a policy's ordinary Menu through the same native/in-canvas policy.
/// Its row callbacks are lowered once, so native and fallback share actions.
pub(crate) fn present_context_menu(ctx: &mut EventCtx<'_>, anchor: Point, menu: crate::Menu) {
    if menu.items().is_empty() {
        return;
    }
    if let Some(items) = openapp_platform_services::native_context_menu(menu.items()) {
        let origin = ctx.overlay_origin();
        openapp_widget::queue_native_context_menu_request(
            openapp_widget::NativeContextMenuRequest {
                at: anchor,
                items,
                fallback: Box::new(move |runtime| {
                    runtime.present_context_popup(
                        crate::menu_widget::context_popup(menu, anchor),
                        origin,
                    );
                }),
            },
        );
        return;
    }
    ctx.present_context_popup(crate::menu_widget::context_popup(menu, anchor));
}

#[cfg(test)]
mod tests {
    #[test]
    fn html_only_clipboard_enables_rich_paste_without_decoding() {
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_platform::Clipboard::set_html("<b>rich</b>").unwrap();
            let _ = openapp_platform::clipboard::take_mock_decode_calls();
            assert!(
                !super::live_ctx(false, false, openapp_platform::Modifiers::NONE)
                    .clipboard_has_text
            );
            assert!(
                super::live_rich_ctx(false, false, openapp_platform::Modifiers::NONE)
                    .clipboard_has_text
            );
            assert_eq!(openapp_platform::clipboard::mock_decode_calls(), 0);
        });
    }

    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    fn span(start: usize, end: usize) -> MisspelledSpan {
        MisspelledSpan { start, end }
    }

    /// The independent oracle: the byte range of the `n`-th grapheme cluster in
    /// `text` (used to confirm a multi-byte word's range without re-deriving it
    /// from the function under test).
    fn cluster_byte_range(text: &str, n: usize) -> std::ops::Range<usize> {
        let (start, g) = text
            .grapheme_indices(true)
            .nth(n)
            .expect("cluster n exists");
        start..start + g.len()
    }

    // ── Bug #1 — boundary semantics ──────────────────────────────────────

    #[test]
    fn interior_click_resolves_the_word() {
        // "teh cat", "teh" = 0..3. Interior byte 1 (the 'e').
        let spans = [span(0, 3)];
        assert_eq!(
            misspelled_word_at(&spans, 1, "teh cat"),
            Some(("teh", 0..3)),
            "an interior click must resolve the word"
        );
    }

    #[test]
    fn leading_edge_click_resolves_the_word() {
        let spans = [span(0, 3)];
        assert_eq!(
            misspelled_word_at(&spans, 0, "teh cat"),
            Some(("teh", 0..3)),
            "a click at the inclusive start must resolve the word"
        );
    }

    #[test]
    fn one_before_end_resolves_the_word() {
        // byte 2 (the 'h', the LAST glyph's leading byte) — interior, in-bounds.
        let spans = [span(0, 3)];
        assert_eq!(
            misspelled_word_at(&spans, 2, "teh cat"),
            Some(("teh", 0..3))
        );
    }

    #[test]
    fn trailing_edge_click_on_last_glyph_resolves_the_word_bug1() {
        // THE BUG #1 CASE. A click on the RIGHT half of the last glyph ('h')
        // snaps to byte 3 == span.end. The PRE-FIX code returned None here
        // (3 >= 0 && 3 < 3 == false) and the menu dropped the spell rows.
        // The fix's trailing-edge fallback must resolve the word.
        let spans = [span(0, 3)];
        assert_eq!(
            misspelled_word_at(&spans, 3, "teh cat"),
            Some(("teh", 0..3)),
            "a click on the trailing half of the last glyph (byte == span.end) \
             must STILL surface the misspelled word (bug #1)"
        );
    }

    #[test]
    fn shared_boundary_between_two_misspelled_words_resolves_the_following_one() {
        // "teh cot" with BOTH "teh" (0..3) and "cot" (4..7) flagged, plus a
        // (degenerate) span starting at 3 to model an adjacency. We model
        // adjacency tightly with "tehcot": "teh"=0..3, "cot"=3..6. A click at
        // byte 3 is the trailing edge of "teh" AND the leading edge of "cot":
        // the LEADING-edge match must win (pass 1), resolving to "cot".
        let spans = [span(0, 3), span(3, 6)];
        assert_eq!(
            misspelled_word_at(&spans, 3, "tehcot"),
            Some(("cot", 3..6)),
            "at a boundary shared by two misspelled spans, the FOLLOWING span's \
             leading-edge match wins — never steal the click for the preceding word"
        );
    }

    #[test]
    fn trailing_edge_does_not_resolve_when_a_following_misspelled_word_starts_there() {
        // Mirror of the above, but assert the preceding word is NOT returned:
        // the trailing-edge fallback for span(0,3) at byte 3 must be skipped
        // because span(3,6) claims byte 3 as a leading byte in pass 1.
        let spans = [span(0, 3), span(3, 6)];
        let got = misspelled_word_at(&spans, 3, "tehcot");
        assert_ne!(
            got,
            Some(("teh", 0..3)),
            "byte 3 must NOT resolve to the preceding 'teh' when 'cot' starts there"
        );
    }

    #[test]
    fn click_past_end_with_no_span_returns_none() {
        // "teh cat": byte 4 is the leading edge of "cat" (correct, no span);
        // no span has start<=4<end and no span has end==4 → None (default menu).
        let spans = [span(0, 3)];
        assert_eq!(misspelled_word_at(&spans, 4, "teh cat"), None);
    }

    #[test]
    fn click_in_a_correct_gap_returns_none() {
        // The space at byte 3 of "te xx" (span "te"=0..2): byte 3 has no
        // interior match and is not any span's end → None.
        let spans = [span(0, 2)];
        assert_eq!(misspelled_word_at(&spans, 3, "te xx"), None);
    }

    #[test]
    fn empty_spans_returns_none() {
        assert_eq!(misspelled_word_at(&[], 0, "anything"), None);
    }

    // ── Multi-byte / grapheme correctness (gap: emoji/CJK word maps to the
    //    correct cluster) ──────────────────────────────────────────────────

    #[test]
    fn multibyte_word_trailing_edge_maps_to_the_cluster_bug1() {
        // "café" — 'é' is 2 bytes, so "café" spans bytes 0..5. The trailing
        // edge is byte 5 (== span.end). Verify the resolved range equals the
        // independent grapheme oracle's coverage of all four clusters.
        let text = "café";
        let end = text.len(); // 5
        let spans = [span(0, end)];
        let got = misspelled_word_at(&spans, end, text);
        assert_eq!(got, Some(("café", 0..end)));
        // Oracle: the word covers clusters 0..=3, ending exactly at byte 5.
        let last = cluster_byte_range(text, 3);
        assert_eq!(last.end, end, "oracle: last cluster ends at the word end");
    }

    #[test]
    fn emoji_zwj_word_resolves_at_its_trailing_edge_bug1() {
        // A family emoji (ZWJ sequence) is one grapheme but many bytes. A word
        // "👨‍👩‍👧 x" with the emoji-word flagged: the trailing-edge click at the
        // emoji word's end must resolve the whole multi-byte word.
        let family = "👨\u{200D}👩\u{200D}👧";
        let text = format!("{family} x");
        let end = family.len();
        let spans = [span(0, end)];
        let got = misspelled_word_at(&spans, end, &text);
        assert_eq!(got, Some((family, 0..end)));
        // Oracle: the family emoji is a SINGLE grapheme cluster covering 0..end.
        assert_eq!(cluster_byte_range(&text, 0), 0..end);
    }

    #[test]
    fn corrupt_span_out_of_range_returns_none_no_panic() {
        // A span whose end exceeds text.len() must degrade to None, never panic
        // the slice (defensive guard in slice_span).
        let spans = [span(0, 99)];
        assert_eq!(misspelled_word_at(&spans, 0, "ab"), None);
    }

    #[test]
    fn reversed_in_bounds_span_returns_none_no_panic() {
        // A REVERSED span (start 3 > end 1) whose ends are BOTH valid char
        // boundaries and BOTH in-bounds (1 <= 5). Neither the `end > len` guard
        // (1 <= 5) nor `is_char_boundary` (true for 3 and 1) catches it — ONLY the
        // `span.start > span.end` guard prevents `&text[3..1]` from panicking.
        // Place `byte` AT the reversed span's `end` so pass-2's `byte == span.end`
        // (1 == 1) reaches slice_span. Pins that guard load-bearing.
        let text = "abcde";
        let spans = [span(3, 1)];
        assert_eq!(
            misspelled_word_at(&spans, 1, text),
            None,
            "a reversed in-bounds span must degrade to None, never panic the slice"
        );
    }

    #[test]
    fn non_char_boundary_span_returns_none_no_panic() {
        // A span whose end lands mid-scalar (byte 1 inside 'é' of "é") must
        // degrade to None rather than panic on the slice.
        let text = "é"; // 2 bytes
        let spans = [span(0, 1)];
        assert_eq!(misspelled_word_at(&spans, 0, text), None);
    }

    // ── proptest fuzz — the resolved range is ALWAYS a valid sub-slice of the
    //    text, and resolving never panics, over arbitrary spans + byte offsets
    //    (including raw, un-snapped offsets). Exercises the trailing-edge arm
    //    that the existing suite missed. ──────────────────────────────────
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn resolved_range_is_always_a_valid_subslice(
            // ASCII + a few multi-byte scalars so byte offsets can land mid-scalar.
            text in "[a-z é😀]{0,24}",
            raw_spans in proptest::collection::vec((0usize..30, 0usize..30), 0..5),
            byte in 0usize..30,
        ) {
            let spans: Vec<MisspelledSpan> = raw_spans
                .into_iter()
                .map(|(a, b)| span(a.min(b), a.max(b)))
                .collect();
            // Must never panic regardless of garbage spans / out-of-range byte.
            let got = misspelled_word_at(&spans, byte, &text);
            if let Some((word, range)) = got {
                // The returned range is a real, in-bounds, char-boundary sub-slice.
                prop_assert!(range.start <= range.end);
                prop_assert!(range.end <= text.len());
                prop_assert!(text.is_char_boundary(range.start));
                prop_assert!(text.is_char_boundary(range.end));
                prop_assert_eq!(&text[range.clone()], word);
                // The byte was either interior/leading (start<=byte<end) or the
                // trailing edge (byte==end) of the returned span.
                prop_assert!(
                    (byte >= range.start && byte < range.end) || byte == range.end,
                    "byte {} not in range {:?} nor its end", byte, range
                );
            }
        }

        #[test]
        fn interior_match_always_preferred_over_trailing_edge(
            // Two adjacent spans [0..k) and [k..n): a click at k must resolve
            // the SECOND span (leading edge), never the first (trailing edge).
            k in 1usize..8,
            extra in 1usize..8,
        ) {
            let n = k + extra;
            let text: String = "x".repeat(n);
            let spans = [span(0, k), span(k, n)];
            let got = misspelled_word_at(&spans, k, &text);
            prop_assert_eq!(got, Some((&text[k..n], k..n)));
        }
    }

    // ── D6 routing (route_add / route_ignore) — coverage gap-close. The
    //    integration witness asserts routing only through an INSTALLED store; the
    //    free functions' OS-delegate branch (no store) was uncovered. These drive
    //    BOTH arms directly. ──

    use std::cell::Cell;

    /// A counting `SpellCheckStore` double that records add / ignore calls AND the
    /// word + locale it was handed, so the store-branch routing is observable.
    #[derive(Default)]
    struct RecordingStore {
        add_count: Cell<usize>,
        ignore_count: Cell<usize>,
        last_word: RefCell<String>,
        last_locale: RefCell<Option<Locale>>,
    }
    impl SpellCheckStore for RecordingStore {
        fn add(&mut self, word: &str, locale: &Locale) {
            self.add_count.set(self.add_count.get() + 1);
            *self.last_word.borrow_mut() = word.to_string();
            *self.last_locale.borrow_mut() = Some(locale.clone());
        }
        fn ignore_in_session(&mut self, word: &str, locale: &Locale) {
            self.ignore_count.set(self.ignore_count.get() + 1);
            *self.last_word.borrow_mut() = word.to_string();
            *self.last_locale.borrow_mut() = Some(locale.clone());
        }
        fn contains(&self, _word: &str, _locale: &Locale) -> bool {
            false
        }
        fn ignored_in_session(&self, _word: &str, _locale: &Locale) -> bool {
            false
        }
    }

    #[test]
    fn route_add_with_store_routes_to_store_add_with_word_and_locale() {
        // An INSTALLED store: route_add must call store.add(word, locale) and NOT
        // fall through to the OS delegate. Observable: the recorded word + locale.
        let store = Rc::new(RefCell::new(RecordingStore::default()));
        let shared: SharedStore = store.clone();
        route_add(Some(shared), "kwyjibo", &Locale::EN_US);
        let s = store.borrow();
        assert_eq!(s.add_count.get(), 1, "store.add must fire exactly once");
        assert_eq!(s.ignore_count.get(), 0, "Add must not touch ignore");
        assert_eq!(
            *s.last_word.borrow(),
            "kwyjibo",
            "the word must be forwarded"
        );
        assert_eq!(
            *s.last_locale.borrow(),
            Some(Locale::EN_US),
            "the locale must be forwarded to the store"
        );
    }

    #[test]
    fn route_ignore_with_store_routes_to_store_ignore_with_word_and_locale() {
        let store = Rc::new(RefCell::new(RecordingStore::default()));
        let shared: SharedStore = store.clone();
        route_ignore(Some(shared), "embiggen", &Locale::EN_US);
        let s = store.borrow();
        assert_eq!(
            s.ignore_count.get(),
            1,
            "store.ignore must fire exactly once"
        );
        assert_eq!(s.add_count.get(), 0, "Ignore must not touch add");
        assert_eq!(*s.last_word.borrow(), "embiggen");
        assert_eq!(*s.last_locale.borrow(), Some(Locale::EN_US));
    }

    #[test]
    fn route_add_without_store_uses_os_delegate_no_panic() {
        // No store → the OS-delegate branch (os_add). On macOS this calls the live
        // process-shared NSSpellChecker.learnWord:; on other platforms it is a
        // documented no-op (D6). The observable here is "no panic / no double-free"
        // — the live FFI path's correctness is separately pinned in openapp-text's
        // p6_08_spellcheck_macos_ffi suite; this drives the WIDGET-side routing
        // through os_add so the no-store arm is exercised, not faked.
        route_add(None, "zzqwruntime", &Locale::EN_US);
    }

    #[test]
    fn route_ignore_without_store_uses_os_delegate_no_panic() {
        route_ignore(None, "zzqwruntime", &Locale::EN_US);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// CM-5 — native context-menu ENTRY-CONVERSION witness (macOS).
//
// Witness (c) of the CM-5 card: `native_item_and_fallback_from_entry`
// (`pub(crate)`, so it is exercised HERE inline rather than from a `tests/`
// integration binary) must:
//   1. carry label / accelerator / enabled VERBATIM onto BOTH the native
//      `NativeContextItem` and the in-canvas fallback `ContextMenuEntry`;
//   2. wrap the entry's `FnOnce(&mut EventCtx)` so the native item's
//      `on_select` (fired inside AppKit's tracking loop) routes the work
//      through CM-3's queue and runs it EXACTLY ONCE with a LIVE production
//      `EventCtx` on the next dispatch tick — proven by a `mount_popup` from
//      inside the action taking effect (a silent no-op on the legacy
//      queue-less `EventCtx`, so an observable mount proves the drain built
//      the production ctx — the SAME liveness proof CM-3's own witness uses).
//
// macOS-only: the platform-services door `native_context_menu` answers
// `Some` only on a host with a native context menu (w5-193; the conversion
// itself is unit-tested on every host in openapp-platform-services). Routes runtime work through a singleton on_main worker
// (the `openapp-signals` single-thread contract — mirrors the `openapp-widget`
// CM-3 witness).
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod cm5_native_conversion_tests {
    use super::*;
    use openapp_platform_services::{ActionId, MenuItem};
    use std::cell::RefCell;

    use std::num::NonZeroU64;

    use openapp_geo::Size;
    use openapp_platform::{Key, Modifiers, Shortcut, UiEvent, WindowId};
    use openapp_signals::SignalScope;
    use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

    // ─── singleton worker thread (openapp-signals main-thread contract) ──────
    use openapp_widgets_testkit::on_main;

    // ─── minimal leaf root + tick event (mirrors the CM-3 witness) ───────────
    struct LeafRoot {
        sizing: openapp_widget::LayoutStyle,
    }
    impl LeafRoot {
        fn new() -> Self {
            Self {
                sizing: openapp_widget::LayoutStyle::default(),
            }
        }
    }
    impl openapp_widget::Sizable for LeafRoot {
        fn sizing(&self) -> &openapp_widget::LayoutStyle {
            &self.sizing
        }
        fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
            &mut self.sizing
        }
    }
    impl Renderable for LeafRoot {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for LeafRoot {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 100.0,
                height: 100.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }

    fn tick_event() -> UiEvent {
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(5.0, 5.0),
            modifiers: Modifiers::default(),
        }
        .build()
    }
    fn build_runtime(raw: u64) -> Runtime {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(LeafRoot::new()));
        runtime.set_root(root_id);
        runtime
    }

    struct NoDictionaryRoot {
        sizing: openapp_widget::LayoutStyle,
        binding: Rc<crate::context_menu::ContextMenuBinding>,
    }
    impl openapp_widget::Sizable for NoDictionaryRoot {
        fn sizing(&self) -> &openapp_widget::LayoutStyle {
            &self.sizing
        }
        fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
            &mut self.sizing
        }
    }
    impl Renderable for NoDictionaryRoot {
        fn paint(&self, _: &mut PaintCtx<'_>, _: openapp_geo::space::Rect<Committed>) {}
    }
    impl Widget for NoDictionaryRoot {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 200.0,
                height: 80.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn handle(
            &self,
            ctx: &mut EventCtx<'_>,
            event: &UiEvent<Committed>,
        ) -> openapp_widget::EventResult {
            if let UiEvent::MouseDown {
                button: openapp_platform::MouseButton::Right,
                pos,
                ..
            } = event
            {
                let (add_action, ignore_action) = dictionary_row_actions(None, Locale::EN_US, None);
                build_and_mount(
                    ctx,
                    *pos,
                    &crate::DefaultTextContextMenu::new(),
                    ContextMenuCtx::new(false, false, false),
                    Some(SpellRows {
                        word: "helo".into(),
                        suggestions: Vec::new(),
                        make_replace: Box::new(|_| panic!("no suggestion was offered")),
                        add_action,
                        ignore_action,
                    }),
                    Rc::clone(&self.binding),
                    &crate::editor::caret_edit::ContextMenuChoice::Default,
                    false,
                    crate::MenuTarget::Host,
                );
                return openapp_widget::EventResult::Handled;
            }
            openapp_widget::EventResult::Ignored
        }
    }
    #[test]
    fn no_dictionary_omits_its_actions_and_the_real_menu_still_opens() {
        on_main(|| {
            use openapp_platform::query::Query;
            crate::install_bundled_widget_catalog_if_absent();
            let app = openapp_widget::WidgetApp::new(|| {
                openapp_widget::WidgetApp::root(NoDictionaryRoot {
                    sizing: Default::default(),
                    binding: crate::context_menu::ContextMenuBinding::new(
                        crate::editor::caret_edit::ContextMenuChoice::Default,
                    ),
                })
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 360.0,
                height: 240.0,
            })
            .unpainted()
            .install(app);
            h.tick();
            h.right_click_at(Point::new(25.0, 25.0));
            for _ in 0..3 {
                h.tick();
            }
            assert!(
                h.find(Query::label("Select All")).unique_ax().is_some(),
                "the default menu must remain visible without a selection"
            );
            assert!(
                h.find(Query::label(&add_label())).is_empty(),
                "no Add row without a dictionary"
            );
            assert!(
                h.find(Query::label(&ignore_label())).is_empty(),
                "no Ignore row without a dictionary"
            );
        });
    }

    #[test]
    fn u48_fresh_defaults_release_unselected_edit_captures() {
        on_main(|| {
            let binding = crate::context_menu::ContextMenuBinding::new(
                crate::editor::caret_edit::ContextMenuChoice::Default,
            );
            let capture = Rc::new(());
            let weak = Rc::downgrade(&capture);
            let entry = ContextMenuEntry::internal("Old edit", None, "test.old-edit", move || {
                drop(capture)
            });
            let old_row = crate::menu_widget::lower_entry(entry, &binding);
            assert!(
                weak.upgrade().is_some(),
                "the unselected edit is retained by this open"
            );
            let _fresh = crate::MenuDefaults::new(Vec::new(), binding.clone());
            assert!(
                weak.upgrade().is_none(),
                "a fresh open must release its predecessor's unselected edits"
            );
            assert!(old_row.activate());
            openapp_signals::SignalRuntime::flush();
        });
    }

    #[test]
    fn u48_suggestion_ids_dispatch_distinct_one_shot_edits() {
        on_main(|| {
            let operations = Rc::new(RefCell::new(Vec::new()));
            let recorded = operations.clone();
            let entries = compose_entries(
                &crate::DefaultTextContextMenu::new(),
                ContextMenuCtx::new(false, false, true),
                Some(SpellRows {
                    word: "helo".into(),
                    suggestions: vec!["hello".into(), "help".into()],
                    make_replace: Box::new(move |replacement| {
                        let recorded = recorded.clone();
                        Box::new(move || recorded.borrow_mut().push(replacement))
                    }),
                    add_action: None,
                    ignore_action: None,
                }),
            );
            let binding = crate::context_menu::ContextMenuBinding::new(
                crate::editor::caret_edit::ContextMenuChoice::Default,
            );
            let rows: Vec<_> = entries
                .into_iter()
                .map(|row| crate::menu_widget::lower_entry(row, &binding))
                .collect();
            assert!(rows[0].activate());
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                operations.borrow().as_slice(),
                ["hello"],
                "the first suggestion must own its own edit"
            );
            assert!(rows[0].clone().activate());
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                operations.borrow().as_slice(),
                ["hello"],
                "the edit must remain one-shot across row clones"
            );
            assert!(rows[1].activate());
            openapp_signals::SignalRuntime::flush();
            assert_eq!(operations.borrow().as_slice(), ["hello", "help"]);
        });
    }

    #[test]
    fn conversion_preserves_fields_and_fires_the_row_id_via_cm3_queue() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let accel = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("K".to_string()));

                // W5 (A6-15): a row is DATA (label / accelerator / enabled /
                // `ActionId`); choosing it fires the surface's ONE event.
                let mut entry = ContextMenuEntry::command_with_shortcut(
                    "Frobnicate",
                    accel.clone(),
                    "test.frob",
                );
                entry.enabled = false;
                let binding = crate::context_menu::ContextMenuBinding::new(
                    crate::editor::caret_edit::ContextMenuChoice::Default,
                );
                let sink = binding.observe_activated();
                let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
                let _sub = sink.get().subscribe({
                    let fired = Rc::clone(&fired);
                    move |id| fired.borrow_mut().push(id.clone())
                });

                let fallback = crate::menu_widget::lower_entry(entry, &binding);
                let item =
                    openapp_platform_services::native_context_menu(std::slice::from_ref(&fallback))
                        .and_then(|items| items.into_iter().next());

                if let Some(item) = &item {
                    assert_eq!(item.label, "Frobnicate", "native item label preserved");
                    assert!(!item.enabled, "native item enabled preserved (false)");
                    assert_eq!(
                        item.shortcut,
                        Some(accel.clone()),
                        "native item accelerator preserved"
                    );
                }
                let MenuItem::Action {
                    label,
                    shortcut,
                    enabled,
                    ..
                } = &fallback
                else {
                    panic!("fallback row lowers to MenuItem::Action, got a different variant");
                };
                assert_eq!(label.peek(), "Frobnicate", "fallback label preserved");
                assert!(!enabled, "fallback enabled preserved (false)");
                assert_eq!(shortcut, &Some(accel), "fallback accelerator preserved");

                let mut runtime = build_runtime(51001);
                let mut row = item
                    .map(|item| item.item)
                    .unwrap_or_else(|| fallback.clone());
                assert!(
                    !row.activate(),
                    "disabled translated data must suppress activation"
                );
                assert!(fired.borrow().is_empty());
                if let MenuItem::Action { enabled, .. } = &mut row {
                    *enabled = true;
                }
                // The kernel boundary is enqueue-only; the native realizer's typed queue
                // has its own route witness.
                openapp_widget::queue_native_context_menu_action(move |_ctx| {
                    row.activate();
                });
                assert!(
                    fired.borrow().is_empty(),
                    "the native target-action only ENQUEUES — nothing fires inside the \
                     nested tracking loop"
                );
                runtime.dispatch_event(&tick_event()); // CM-3 drain runs it
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    fired.borrow().as_slice(),
                    &[ActionId::from("test.frob")],
                    "the CM-3 drain fires the row's ActionId exactly once through the \
                     shared activation sink"
                );
            });
        });
    }
}

/// Shared text-menu preparation. Hit resolution and document-specific rows stay
/// with the host; suppression is checked before querying the clipboard/spelling.
pub(crate) struct TextMenuState<'a> {
    pub(crate) binding: &'a Rc<crate::context_menu::ContextMenuBinding>,
    pub(crate) target: crate::MenuTarget,
    pub(crate) default: Option<&'a dyn ContextMenuSource>,
    pub(crate) has_selection: bool,
    pub(crate) content_empty: bool,
    pub(crate) gate: &'a crate::editor::EditGate,
    pub(crate) spelling: bool,
    pub(crate) clipboard: fn(bool, bool, openapp_platform::Modifiers) -> ContextMenuCtx,
}
pub(crate) fn text_menu(
    ctx: &mut EventCtx<'_>,
    point: SpacePoint<Committed>,
    modifiers: openapp_platform::Modifiers,
    state: TextMenuState<'_>,
    spelling: impl FnOnce() -> Option<SpellRows>,
) -> openapp_platform::EventResult {
    let read_only = state.gate.is_read_only();
    let policy = state.binding.choice();
    if matches!(policy, crate::editor::caret_edit::ContextMenuChoice::None) {
        return openapp_platform::EventResult::Ignored;
    }
    let Some(default) = state.default else {
        return openapp_platform::EventResult::Ignored;
    };
    let live = (state.clipboard)(state.has_selection, state.content_empty, modifiers);
    let rows = if state.spelling && !read_only {
        spelling()
    } else {
        None
    };
    build_and_mount(
        ctx,
        point,
        default,
        live,
        rows,
        Rc::clone(state.binding),
        &policy,
        read_only,
        state.target,
    );
    openapp_platform::EventResult::Handled
}
