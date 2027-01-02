//! **Clean caret/editing redesign (C4) — the ONE shared caret-editing core.**
//!
//! Free functions over an [`EditTarget`] the widget assembles inline from its
//! own `Rc`-shared model / caret / paragraph-cache plus its geometry constants.
//! The four editable widgets ([`crate::text_field`], [`crate::text_area`],
//! [`crate::rich_text_field`], [`crate::rich_text_area`]) stop re-implementing
//! click-to-position / arrow-nav / edit-at-caret and delegate here, so there is
//! ONE caret-movement mechanism instead of the three thrashed generations the
//! redesign collapses.
//!
//! ## Why an [`EditTarget`] (not bare params)
//!
//! Caret editing needs FOUR things at once: the model (to map bytes ↔ caret
//! positions and to mutate at the caret), the caret (to read/write the
//! position Signal), the LAST-PAINTED paragraph (to hit-test a click point and,
//! later, to walk visual lines), and the field's geometry (padding + last
//! window bounds — the click's scroll-offset term). Bundling them keeps the
//! free-fn surface stable: every operation (placement, arrow nav, edits)
//! reads the same target.
//!
//! ## C4 surface — `place_at`
//!
//! [`place_at`] is the click-to-position primitive: it maps a window-local
//! click `point` to a model caret position against the CACHED MULTILINE
//! paragraph ([`FieldParagraphCache::peek`]) — NOT
//! [`crate::correction_menu::simple_para`], which re-shapes a single-line,
//! scroll-blind paragraph that mis-maps a click on the second visual line of a
//! soft-wrapped / hard-broken area. After `place_at` moves the caret the caller
//! calls [`openapp_widget::EventCtx::damage_caret`] so the move actually
//! repaints (a pure `Caret::set_position` wakes nothing — paint reads the caret
//! via `.peek()`; see the C3 wake-bridge rustdoc).

use std::borrow::Cow;
use std::ops::Range;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::Platform;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_text::{
    next_boundary, next_word_boundary, prev_boundary, prev_word_boundary, Affinity, BytePos, Caret,
    CaretPos, CursorPos, LaidOutParagraph, TextModel,
};

#[cfg(test)]
use super::selection::{line_range_at, word_range_at};
use crate::field_paragraph_cache::FieldParagraphCache;

/// Input boundaries shared by all four plain/styled text widgets. Modifier
/// keys change how the next character is entered; they do not move the caret
/// or commit a separate edit. The actual shortcut key closes the run.
pub(crate) fn breaks_typing_run<S>(event: &UiEvent<S>) -> bool {
    match event {
        UiEvent::FocusGained
        | UiEvent::FocusLost
        | UiEvent::MouseDown { .. }
        | UiEvent::ImeComposition { .. }
        | UiEvent::ImeCommit { .. } => true,
        UiEvent::KeyDown {
            key:
                Key::Shift
                | Key::Ctrl
                | Key::Alt
                | Key::Meta
                | Key::CapsLock
                | Key::NumLock
                | Key::ScrollLock,
            ..
        } => false,
        UiEvent::KeyDown { key, modifiers, .. } => {
            openapp_platform::Shortcut::accelerator_class(
                *modifiers,
                crate::editor::caret_edit::nav_platform(),
            ) || !matches!(key, Key::Character(_) | Key::Space)
        }
        _ => false,
    }
}

/// Which existing model history stack to restore.
#[derive(Clone, Copy, Debug)]
pub(crate) enum HistoryDirection {
    Undo,
    Redo,
}

/// Restore model history and its optional installed caret as one shared editor
/// operation. Release the model borrow before publishing caret state. Editors
/// retain their read-only, composition, damage and scroll policies.
///
/// The result follows TextModel's returned caret checkpoint, exactly like the
/// previous adapters: None means false even for a model that changed contents
/// without supplying a checkpoint. A missing installed caret does not block undo.
pub(crate) fn restore_text_history<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
    caret: Option<&Caret>,
    direction: HistoryDirection,
) -> bool {
    let (restored, cursors, splices) = {
        let mut model = model.borrow_mut();
        model.abort_composition();
        let cursors = caret.map_or_else(Vec::new, |caret| cursor_bytes(&*model, caret));
        let undone = matches!(direction, HistoryDirection::Undo);
        let restored = if undone {
            model.try_undo()
        } else {
            model.try_redo()
        };
        let several = restored.is_some() && cursors.len() > 1;
        let splices = several.then(|| model.restored_splices(undone));
        (restored, cursors, splices.unwrap_or_default())
    };
    let Some(position) = restored else {
        return false;
    };
    let Some(caret) = caret else {
        return true;
    };
    if cursors.len() > 1 {
        restore_cursors(
            &*model.borrow_untracked(),
            caret,
            position,
            &cursors,
            &splices,
        );
    } else {
        caret.set_position(position);
    }
    true
}

/// Byte offsets of every cursor and its anchor, or nothing for a lone cursor.
fn cursor_bytes(model: &impl TextModel, caret: &Caret) -> Vec<(usize, Option<usize>)> {
    let (cursors, _) = caret.peek_snapshot();
    if cursors.len() < 2 {
        return Vec::new();
    }
    let byte = |at| model.caret_pos_to_byte(CaretPos(at)).0;
    cursors
        .iter()
        .map(|cursor| (byte(cursor.position), cursor.anchor.map(byte)))
        .collect()
}

/// Keep every cursor on its text after undo or redo. The checkpoint in the
/// history is the primary cursor's, except after an edit at every cursor, where
/// it is that of whichever cursor was edited first.
fn restore_cursors(
    model: &impl TextModel,
    caret: &Caret,
    checkpoint: CaretPos,
    cursors: &[(usize, Option<usize>)],
    splices: &[(Range<usize>, usize)],
) {
    let primary = caret.primary_index_value();
    let moved = |at: usize| {
        let at = splices.iter().fold(at, |at, (range, inserted)| {
            openapp_text::position_through_splice(
                at,
                range.start,
                range.len(),
                *inserted,
                openapp_text::AnchorGravity::After,
            )
        });
        model.byte_to_caret_pos(BytePos(at.min(model.len().0))).0
    };
    caret.for_each_cursor(|index, old| {
        let Some(&(position, anchor)) = cursors.get(index) else {
            return old;
        };
        if index == primary && splices.len() < 2 {
            return CursorPos::point(checkpoint.0);
        }
        let position = moved(position);
        match anchor.map(moved).filter(|anchor| *anchor != position) {
            Some(anchor) => CursorPos::range(anchor, position),
            None => CursorPos::point(position),
        }
    });
}

/// Cancel a transient composition before a programmatic mutation interprets bytes.
pub(crate) fn abort_composition<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
) -> bool {
    let active = model.borrow_untracked().composition_range().is_some();
    if active {
        model.borrow_mut().abort_composition();
    }
    active
}

/// Handle edits bypass user-input gates and limits. `None` replaces the whole
/// restored buffer; its length must be read after cancelling the preedit.
pub(crate) fn programmatic_replace<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
    caret: &openapp_signals::Signal<Option<Caret>>,
    range: Option<Range<usize>>,
    text: &str,
    publish: impl FnOnce(),
) -> Result<usize, openapp_text::TextError> {
    abort_composition(model);
    let range = range.unwrap_or_else(|| 0..model.borrow_untracked().len().0);
    let before = caret.peek().as_ref().map_or_else(
        || {
            model
                .borrow_untracked()
                .byte_to_caret_pos(BytePos(range.start))
        },
        Caret::peek_position,
    );
    let chars = {
        let model = model.borrow_untracked();
        let at = |byte: usize| model.byte_to_caret_pos(BytePos(byte.min(model.len().0))).0;
        at(range.start)..at(range.end)
    };
    let result = model.borrow_mut().replace_recording_caret(
        BytePos(range.start)..BytePos(range.end),
        text,
        before,
    );
    if result.is_ok() {
        if let Some(caret) = caret.peek() {
            // The edit's own caret goes after what it inserts there, as the
            // returned position says.
            let inserted = text.chars().count();
            move_cursors(&caret, |position, anchor| {
                if anchor.is_none() && position == chars.start && chars.is_empty() {
                    return (position + inserted, None);
                }
                openapp_text::caret_through_splice(position, anchor, &chars, inserted)
            });
        }
        publish();
    }
    result.map(|byte| byte.0)
}

pub(crate) enum UserEdit<'a> {
    Insert(&'a str),
    Backspace,
    Delete,
}

/// Ordinary single-caret input: gate, budget, mutate, then publish after all
/// model/caret borrows end. Multicursor transactions and styled splices keep
/// their own mutation operations.
pub(crate) fn user_edit<M: TextModel + 'static>(
    editor: &impl super::EditorCore<M>,
    operation: UserEdit<'_>,
    single_line: bool,
    max_length: Option<usize>,
    publish: impl FnOnce(),
) -> bool {
    if !editor.editor_gate().permits_edit() {
        return false;
    }
    let model = editor.editor_model();
    let mutated = {
        let slot = editor.editor_caret().peek();
        let caret = slot.as_ref();
        match operation {
            UserEdit::Insert(text) => {
                if super::admission::selected(
                    editor.editor_gate(),
                    model,
                    editor.editor_caret(),
                    text,
                    single_line,
                )
                .is_err()
                {
                    return false;
                }
                let (current, selected) = if max_length.is_some() {
                    let model = model.borrow_untracked();
                    (
                        grapheme_count(&model.full_text()),
                        caret
                            .and_then(|c| selected_text(&*model, c))
                            .map_or(0, |s| grapheme_count(&s)),
                    )
                } else {
                    (0, 0)
                };
                let text =
                    super::user_replacement(current, selected, text, single_line, max_length);
                if text.is_empty() {
                    return false;
                }
                match caret {
                    Some(caret) => insert_at_caret(&editor.edit_target(caret), &text),
                    None => insert_at_model_end(model, &text),
                }
            }
            UserEdit::Backspace => match caret {
                Some(caret) => backspace_at_caret(&editor.edit_target(caret)),
                None => backspace_at_model_end(model),
            },
            UserEdit::Delete => {
                caret.is_some_and(|caret| delete_at_caret(&editor.edit_target(caret)))
            }
        }
    };
    if mutated {
        publish();
    }
    mutated
}

/// A live editing target — the caret-editing free functions operate over this.
///
/// The widget assembles it inline inside its `Widget::handle` body from
/// its own `Rc`-shared state and its geometry constants; everything is borrowed
/// (no clones, no ownership transfer) so the target is a cheap per-event view.
///
/// **`single_line` / `styled`** describe the field's flavor so the shared core
/// can branch the few places they differ (single-line vs multi-line nav). The
/// model↔display mapping and the secure-field policy key come from
/// `paragraph_cache` ([`FieldParagraphCache::display_map`] /
/// [`FieldParagraphCache::masks`]) — the one owner, never a loose flag copied
/// into the target. **`pad_left` / `pad_top`** + the
/// `last_bounds` the caller passes per-call to [`place_at`] are the window→
/// paragraph-local transform the hit-test inverts; together with the
/// (ScrollArea-applied) `bounds.origin` they ARE the scroll-offset term — the
/// enclosing scroll viewport translates the field's `bounds`, which
/// `last_bounds` already captures, so no separate scroll signal is read here.
pub(crate) struct EditTarget<'a, M: TextModel> {
    /// The bound text model (byte ↔ caret-position mapping, edits).
    pub(crate) model: &'a openapp_text::SharedTextModel<M>,
    /// The installed caret (position Signal + selection).
    pub(crate) caret: &'a Caret,
    /// The LAST-PAINTED paragraph cache — `peek()` is the multiline paragraph
    /// the painter drew this frame, the SAME geometry the click must hit-test.
    pub(crate) paragraph_cache: &'a FieldParagraphCache,
    /// `true` for the single-line fields (`TextField` / `RichTextField`).
    /// Reserved for line-aware navigation (Home/End doc-vs-line, ArrowUp/Down); unused
    /// by `place_at` (the multiline hit-test is line-agnostic) but part of the
    /// target's identity so callers build ONE value for all operations.
    #[allow(dead_code)]
    pub(crate) single_line: bool,
    /// `true` for the rich (styled) variants. Reserved for style-aware edits.
    #[allow(dead_code)]
    pub(crate) styled: bool,
    /// Text-origin inset from the field's `bounds.origin` — the painter draws at
    /// `bounds.origin + (pad_left, pad_top)`, so the hit-test subtracts it.
    pub(crate) pad_left: f32,
    /// Vertical text-origin inset (see `pad_left`).
    pub(crate) pad_top: f32,
}

/// **Click-to-position.** Map a window-local `point` to a model caret position
/// and move the caret there. Returns `true` when the caret position was set
/// (the caller then calls [`openapp_widget::EventCtx::damage_caret`]), `false`
/// when the click could not be resolved (cold cache / no bounds / click in the
/// padding gutter — the caller leaves the caret where it was).
///
/// ## Hit-test against the MULTILINE cached paragraph
///
/// Reads [`FieldParagraphCache::peek`] — the EXACT paragraph the painter drew
/// this frame, which for the areas is the soft-wrapped / hard-broken MULTILINE
/// layout. The window-local `point` is converted to paragraph-local coordinates
/// by subtracting `bounds.origin + (pad_left, pad_top)` (the
/// scroll-offset-aware text origin — the enclosing ScrollArea has already
/// translated `bounds`), then [`openapp_text::LaidOutParagraph::hit_test`] maps
/// it to a UTF-8 byte (line-aware: it picks the line whose vertical extent
/// contains the y, then the glyph within that line). This is why a click on
/// visual line 3 lands on a byte in line 3 — unlike a single-line `simple_para`
/// hit-test, which has no line-3 geometry to find.
///
/// ## Password fields → end
///
/// A secure field's cached paragraph is the bullet string, whose byte scale
/// differs from the model's, so a model byte cannot be recovered from a click.
/// Native secure text fields place the caret at the END on click; `place_at`
/// does the same (no inverse bullet→model mapping).
pub(crate) fn place_at<M: TextModel>(
    target: &EditTarget<'_, M>,
    point: Point<Committed>,
    bounds: Option<Rect<Committed>>,
) -> bool {
    let Some((position, affinity)) = hit_at(target, point, bounds) else {
        return false;
    };
    target.paragraph_cache.vertical_goal.set(None);
    target.caret.set_placement(position, affinity);
    true
}

/// Resolve the shared painted-paragraph hit without moving the primary caret.
/// Additive cursor placement uses the same padding, display map and model units.
pub(crate) fn hit_at<M: TextModel>(
    target: &EditTarget<'_, M>,
    point: Point<Committed>,
    bounds: Option<Rect<Committed>>,
) -> Option<(CaretPos, Affinity)> {
    let model = target.model.borrow();

    // Password: native secure-field behavior — click places the caret at the
    // model END (no inverse bullet-x → model-byte mapping). Done before the
    // hit-test so we never index the bullet paragraph with a model byte.
    if target.paragraph_cache.masks() {
        let end_byte = model.len();
        let caret_pos = model.byte_to_caret_pos(end_byte);
        // w5-141b1: the bullets have no second place at their end.
        return Some((caret_pos, Affinity::Downstream));
    }

    let Some(bounds) = bounds else {
        // Never painted — no geometry to hit-test against.
        return None;
    };
    let Some(para) = target.paragraph_cache.peek() else {
        // Cold cache (focused but not yet laid out): leave the caret put.
        return None;
    };

    // Committed editor allocation → paragraph-local. The text is drawn at
    // `bounds.origin + (pad_left, pad_top)`; `bounds.origin` already carries the
    // enclosing scroll viewport's translation (the scroll-offset term).
    let local = Point::<Local>::new(
        point.x - (bounds.origin.x + target.pad_left),
        point.y - (bounds.origin.y + target.pad_top),
    );

    // Multiline-aware, ALWAYS-CLAMPING hit-test (`hit_test_paragraph`, the §9.7
    // free fn whose rustdoc names the TextField/TextArea click handlers as its
    // production callers): it picks the line containing `local.y`, then the glyph
    // boundary nearest `local.x` within that line, and CLAMPS a click that lands
    // off the text to the nearest valid byte — left of the glyphs → that line's
    // start (a click in the left padding gutter places the caret at line start,
    // native parity), right of the glyphs → that line's end, above/below → doc
    // start/end. So a click anywhere over a laid-out field resolves to a byte.
    //
    // w5-141b1: the PLACED hit — the offset and which of its two places the
    // click is nearer (a direction boundary, a soft wrap), so the caret stands
    // where the user clicked.
    let (display_byte, affinity) = openapp_text::hit_test_paragraph_placed(&para, local);
    // `hit_test_paragraph` resolves a byte in the DISPLAY paragraph; under a
    // case fold its byte scale differs from the model's, so map it back to the
    // MODEL byte before `byte_to_caret_pos` (identity for a plain field).
    let model_byte = target
        .paragraph_cache
        .display_map(target.model)
        .to_model(display_byte);

    let caret_pos = model.byte_to_caret_pos(openapp_text::BytePos(model_byte));
    Some((caret_pos, affinity))
}

/// **Normalise `affinity` at MODEL byte `b`** against the painted
/// paragraph: [`Affinity::Upstream`] only where it names a different place
/// than `Downstream` (a direction boundary, a soft wrap). A cold cache or a
/// masked field has no second place: `Downstream`.
fn placed_at<M: TextModel>(target: &EditTarget<'_, M>, b: BytePos, affinity: Affinity) -> Affinity {
    if affinity == Affinity::Downstream || target.paragraph_cache.masks() {
        return Affinity::Downstream;
    }
    let Some(para) = target.paragraph_cache.peek() else {
        return Affinity::Downstream;
    };
    let display = target
        .paragraph_cache
        .display_map(target.model)
        .to_display(b.0);
    para.placed_affinity(BytePos(display), affinity)
}

/// **C5 — keyboard caret navigation direction** (the abstract move, resolved
/// against [`Modifiers`] by [`move_caret`]). Each variant maps one navigation
/// keystroke; the `Granularity` the modifiers select (grapheme / word / line)
/// is applied inside `move_caret`, not encoded here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavDir {
    /// `ArrowLeft` — toward the document start.
    Left,
    /// `ArrowRight` — toward the document end.
    Right,
    /// `ArrowUp` — previous visual line (areas only; `single_line` clamps to
    /// the doc start, matching native single-line fields).
    Up,
    /// `ArrowDown` — next visual line (areas only; `single_line` clamps to the
    /// doc end).
    Down,
    /// `Home` — line start (areas) / doc start (single-line fields).
    Home,
    /// `End` — line end (areas) / doc end (single-line fields).
    End,
}

/// The granularity a horizontal [`NavDir::Left`] / [`NavDir::Right`] move steps
/// by, selected from the keystroke's modifiers (mirrors native macOS): plain →
/// one grapheme, `Alt`/Option → one word, `Cmd` → the line boundary
/// (Home/End).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HMove {
    Grapheme,
    Word,
    LineBound,
}

/// The horizontal caret step a modifier set asks for on `platform`.
/// macOS: ⌘ = line bound, ⌥ = word.
/// Windows / Linux: the accelerator (Ctrl) = word; there is no line-bound
/// chord (Home / End are the line bounds there). Alt alone is nothing off
/// macOS (it is the menu-mnemonic key).
pub(crate) fn horizontal_granularity(mods: Modifiers, platform: Platform) -> HMove {
    if platform.accelerator_is_command() {
        if openapp_platform::Shortcut::modifiers_match(
            Modifiers::ACCELERATOR,
            mods,
            platform,
            openapp_platform::ModifierMatch::Superset,
        ) {
            HMove::LineBound
        } else if mods.alt {
            HMove::Word
        } else {
            HMove::Grapheme
        }
    } else if mods.accelerator || mods.ctrl {
        HMove::Word
    } else {
        HMove::Grapheme
    }
}

/// Whether `mods` is the platform's word-navigation chord (⌥ on macOS,
/// Ctrl elsewhere) with no other primary key held — the guard for the
/// widget-local word-motion arms (CodeArea) that do not go through
/// [`move_caret`].
pub(crate) fn word_nav_chord(mods: Modifiers, platform: Platform) -> bool {
    let wanted = if platform.accelerator_is_command() {
        Modifiers::ALT
    } else {
        Modifiers::ACCELERATOR
    };
    openapp_platform::Shortcut::modifiers_match(
        wanted | (mods & Modifiers::SHIFT),
        mods,
        platform,
        openapp_platform::ModifierMatch::Exact,
    )
}

thread_local! {
    #[cfg(any(test, feature = "__test-support"))]
    static NAV_PLATFORM_OVERRIDE: std::cell::Cell<Option<Platform>> =
        const { std::cell::Cell::new(None) };
}

/// The platform the caret-navigation modifier map uses: the host, unless a
/// test pinned another arm with [`caret_nav_platform_for_test`].
pub(crate) fn nav_platform() -> Platform {
    #[cfg(any(test, feature = "__test-support"))]
    {
        if let Some(p) = NAV_PLATFORM_OVERRIDE.with(|c| c.get()) {
            return p;
        }
    }
    Platform::current()
}

/// Pin (or with `None` release) the platform the caret-navigation modifier
/// map resolves against on this thread, so both arms are driven on every
/// host.
#[cfg(any(test, feature = "__test-support"))]
pub fn caret_nav_platform_for_test(platform: Option<Platform>) {
    NAV_PLATFORM_OVERRIDE.with(|c| c.set(platform));
}

/// **C5 — the ONE keyboard caret-navigation primitive.** Move the bound caret
/// per `dir` + `mods` over the widget's OWN model (and, for vertical / line
/// navigation, the LAST-painted paragraph in the cache). Returns `true` when
/// the caret position actually changed (the caller then calls
/// [`openapp_widget::EventCtx::damage_caret`] so the move repaints the sliver);
/// `false` on a no-op (already at the boundary, or no caret/cache available),
/// in which case the caller skips the wake.
///
/// ## Why this lives below the four widgets
///
/// Caret navigation is identical across `TextField` / `TextArea` /
/// `RichTextField` / `RichTextArea` once the per-widget model, caret, and
/// last-painted paragraph are supplied — only the `single_line` flag branches
/// (Home/End and Up/Down are line-aware for areas, doc-bound for fields). The
/// four widgets stop re-implementing navigation (the redesign collapses the
/// three thrashed generations into this one path).
///
/// ## Horizontal granularity (native macOS parity)
///
/// `Left` / `Right` step by **one grapheme** (plain) via
/// [`openapp_text::prev_boundary`] / [`openapp_text::next_boundary`], by **one
/// word** (`Alt`/Option) via the Unicode word walker, or to the **line
/// boundary** (`Cmd`) — exactly `Home` / `End`. `Caret::move_visual_*` /
/// `move_word_*` are deliberately NOT used: they require a
/// `&TextModelRegistryImpl` that `EventCtx` does not carry, so navigation runs
/// over the widget's own `openapp_text::SharedTextModel<M>` (the same idiom the caret-anchored
/// Backspace already proves).
///
/// ## Vertical / line navigation (LOGICAL lines)
///
/// `Up` / `Down` / (area) `Home` / `End` navigate over LOGICAL lines — the
/// `\n`-delimited line structure of the MODEL text — preserving the caret's
/// COLUMN (grapheme offset within the line) for Up/Down. This is model-only (no
/// paragraph) and deliberately so. The base `TextArea` now RENDERS multi-line
/// (hard `\n` + soft wrap, via `TextLayoutEngine::layout` at the well width),
/// but vertical navigation stays LOGICAL-line: it is the correct native
/// semantic for hard-wrapped text and is independent of the visual wrap width.
/// VISUAL-line Up/Down over soft-wrapped rows (stepping between wrapped visual
/// lines of one logical line) is a declared FOLLOW-UP — not built here. The seam
/// test pins the `\n`-delimited logical-line bounds. Single-line fields have no
/// vertical navigation (Up/Down is a no-op) and Home/End are doc bounds.
pub(crate) fn move_caret<M: TextModel>(
    target: &EditTarget<'_, M>,
    dir: NavDir,
    mods: Modifiers,
) -> bool {
    let model = target.model.borrow();
    // **C7 — shift-extend caret reference.** Plain navigation steps from the
    // caret POSITION. A Shift-held move steps from the caret POSITION (the
    // selection's active end) and grows the selection by `extend_selection`,
    // matching native macOS shift+arrow. The reference byte is the same in both
    // cases (`Caret::position_signal` is always the active/moving end), so the only
    // difference is the apply (collapse vs extend) below.
    let cur = target.caret.peek_placement();
    let cur_byte = model.caret_pos_to_byte(CaretPos(cur.usv));
    let len = model.len();
    // The selection that a plain move ends. A single-line field has no row to
    // move to, so there an Up or Down leaves the selection to its host.
    let vertical_key = matches!(dir, NavDir::Up | NavDir::Down);
    let ended = target
        .caret
        .peek_selection()
        .filter(|range| !range.is_empty() && !mods.shift)
        .filter(|_| !(vertical_key && target.single_line))
        .map(|range| {
            model.caret_pos_to_byte(CaretPos(range.start))
                ..model.caret_pos_to_byte(CaretPos(range.end))
        });

    if !vertical_key {
        target.paragraph_cache.vertical_goal.set(None);
    }
    // w5-141b1 — the affinity by rule: a FORWARD step stands after the
    // character it crossed (Upstream), a backward step before it
    // (Downstream); Home stands at the line's start (Downstream), End at its
    // end (Upstream); ↑ / ↓ land where the row hit lands. Each is normalised
    // below (Upstream only where it is a different place).
    let placed = match dir {
        NavDir::Left | NavDir::Right => {
            let gran = horizontal_granularity(mods, nav_platform());
            let affinity = if matches!(dir, NavDir::Right) {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            };
            match (&ended, gran, dir) {
                // One step out of a selection only goes to that end of it.
                (Some(range), HMove::Grapheme, NavDir::Left) => Some((range.start, affinity)),
                (Some(range), HMove::Grapheme, _) => Some((range.end, affinity)),
                _ => horizontal(&*model, target, cur_byte, len, dir, gran).map(|b| (b, affinity)),
            }
        }
        NavDir::Home => {
            line_or_doc_start(&*model, target, cur_byte).map(|b| (b, Affinity::Downstream))
        }
        NavDir::End => {
            line_or_doc_end(&*model, target, cur_byte, len).map(|b| (b, Affinity::Upstream))
        }
        NavDir::Up => vertical(&*model, target, cur_byte, cur.affinity, true),
        NavDir::Down => vertical(&*model, target, cur_byte, cur.affinity, false),
    };

    let Some((new_byte, affinity)) = placed else {
        return false;
    };
    let affinity = placed_at(target, new_byte, affinity);
    // "Nothing moved" is the placement: one offset, the other place, is a move,
    // and so is the end of a selection.
    if new_byte == cur_byte && affinity == cur.affinity && ended.is_none() {
        return false;
    }
    let new_pos = model.byte_to_caret_pos(new_byte);
    drop(model);
    if mods.shift {
        // Grow (or start) the selection: the first shift-move sets the anchor to
        // the current position, then moves the active end to `new_pos`.
        target.caret.extend_selection_placed(new_pos, affinity);
    } else {
        // Plain move collapses any selection and places the caret at `new_pos`.
        target.caret.set_placement(new_pos, affinity);
    }
    true
}

/// **C7 — drag/shift-click selection extend.** Map a window-local `point` to a
/// model caret position (the SAME hit-test [`place_at`] uses) and EXTEND the
/// bound caret's selection to it via [`Caret::extend_selection`]: the first
/// extend after a collapsed caret anchors at the caret's current position, then
/// every subsequent extend moves only the active end — so a MouseDown (which
/// `place_at`s a collapsed caret = the anchor) followed by MouseMove/MouseUp
/// `select_to` calls grows the selection `[anchor, point]`. Returns `true` when
/// the active end actually moved (the caller then calls
/// [`openapp_widget::EventCtx::damage_caret`]); `false` on a no-op (cold cache /
/// no bounds / password field / the active end already at `point`).
///
/// ## Password fields
///
/// A secure field's cached paragraph is the bullet string (a different byte
/// scale from the model), so a `point` cannot be hit-tested into a model byte —
/// native secure fields do not support drag-selection into hidden text. So
/// `select_to` is a no-op for password fields (returns `false`), exactly as
/// [`place_at`] places the caret at the end rather than hit-testing.
pub(crate) fn select_to<M: TextModel>(
    target: &EditTarget<'_, M>,
    point: Point<Committed>,
    bounds: Option<Rect<Committed>>,
) -> bool {
    if target.paragraph_cache.masks() {
        // No drag-select into bulleted secure text (no inverse bullet→model map).
        return false;
    }

    let model = target.model.borrow();
    let Some(bounds) = bounds else {
        return false; // never painted — no geometry to hit-test against.
    };
    let Some(para) = target.paragraph_cache.peek() else {
        return false; // cold cache (focused but not yet laid out).
    };

    // Window-local → paragraph-local (identical transform to `place_at`).
    let local = Point::<Local>::new(
        point.x - (bounds.origin.x + target.pad_left),
        point.y - (bounds.origin.y + target.pad_top),
    );
    // w5-141b1: the PLACED hit, as `place_at` (the active end stands where
    // the pointer is).
    let (display_byte, affinity) = openapp_text::hit_test_paragraph_placed(&para, local);
    let model_byte = target
        .paragraph_cache
        .display_map(target.model)
        .to_model(display_byte);
    let new_pos = model.byte_to_caret_pos(openapp_text::BytePos(model_byte));

    // No-op when the active end does not actually move past the current position.
    // Two cases collapse to "nothing to extend":
    //   * The caret is COLLAPSED at `new_pos` (e.g. a MouseUp at the same place a
    //     plain MouseDown just placed the collapsed caret — a simple click, NOT a
    //     drag). Extending here would mint a DEGENERATE `Some(new_pos..new_pos)`
    //     selection (`CursorPos::selection` returns `Some` for anchor==position),
    //     which would regress the "a click creates no selection" contract. Leave
    //     the caret collapsed.
    //   * A selection is already established with its active end at `new_pos`
    //     (a MouseMove that did not cross a glyph boundary) — no repaint needed.
    let active_end = target.caret.peek_position();
    if active_end == new_pos {
        let collapsed = target.caret.peek_selection().is_none();
        let already_extended_here = target
            .caret
            .peek_selection()
            .map(|s| s.start == new_pos.0 || s.end == new_pos.0)
            .unwrap_or(false);
        if collapsed || already_extended_here {
            return false;
        }
    }
    drop(model);
    target.caret.extend_selection_placed(new_pos, affinity);
    true
}

/// Horizontal step (`Left` / `Right`) at the selected granularity. Returns the
/// new byte (clamped to `[0, len]`).
fn horizontal<M: TextModel>(
    model: &M,
    target: &EditTarget<'_, M>,
    cur: BytePos,
    len: BytePos,
    dir: NavDir,
    gran: HMove,
) -> Option<BytePos> {
    let going_left = matches!(dir, NavDir::Left);
    let byte = match gran {
        HMove::Grapheme => {
            if going_left {
                if cur == BytePos(0) {
                    BytePos(0)
                } else {
                    model.prev_boundary(cur)
                }
            } else if cur >= len {
                len
            } else {
                model.next_boundary(cur)
            }
        }
        HMove::Word => {
            let text = text_of(model, len);
            let p = if going_left {
                prev_word_boundary(&text, cur.0)
            } else {
                next_word_boundary(&text, cur.0)
            };
            BytePos(p)
        }
        HMove::LineBound => {
            // Cmd+Left/Right == Home/End: line bounds for areas, doc bounds for
            // single-line fields.
            return if going_left {
                line_or_doc_start(model, target, cur)
            } else {
                line_or_doc_end(model, target, cur, len)
            };
        }
    };
    Some(byte)
}

/// `Home` (or `Cmd+Left` on macOS; Ctrl+Left moves by word): the LINE start for an area, the doc start (0) for a
/// single-line field.
///
/// **Logical-line navigation.** Areas hard-wrap on `\n`; the line a caret is on
/// is delimited by the previous and next `\n` in the MODEL text. The base
/// `TextArea` now renders multi-line (hard `\n` + soft wrap), but Home/End nav
/// stays LOGICAL-line — the `\n`-delimited model line — which is the correct
/// native semantic for hard-wrapped text and independent of the visual wrap.
/// (Home/End to a soft-wrapped VISUAL row boundary is a declared follow-up.)
fn line_or_doc_start<M: TextModel>(
    model: &M,
    target: &EditTarget<'_, M>,
    cur: BytePos,
) -> Option<BytePos> {
    if target.single_line {
        return Some(BytePos(0));
    }
    let text = text_of(model, model.len());
    let (start, _end) = logical_line_bounds(&text, cur.0);
    Some(BytePos(start))
}

/// `End` (or `Cmd+Right` on macOS; Ctrl+Right moves by word): the LINE end (before the terminating `\n`) for an
/// area, the doc end (`len`) for a single-line field. See [`line_or_doc_start`]
/// for the logical-line rationale.
fn line_or_doc_end<M: TextModel>(
    model: &M,
    target: &EditTarget<'_, M>,
    cur: BytePos,
    len: BytePos,
) -> Option<BytePos> {
    if target.single_line {
        return Some(len);
    }
    let text = text_of(model, len);
    let (_start, end) = logical_line_bounds(&text, cur.0);
    Some(BytePos(end))
}

/// `Up` (`up == true`) / `Down`: move to the adjacent **visual** row of the
/// last-painted (soft-wrap + hard-`\n`) paragraph, preserving the caret's pixel
/// x. Single-line fields have no vertical geometry (no-op).
///
/// The base `TextArea` / `RichTextArea` render soft-wrapped multi-
/// line, so ArrowUp/Down must walk the WRAPPED visual rows (the same algorithm
/// the paint-time [`LaidOutParagraph`] gives the pointer hit-test), not the
/// `\n`-delimited logical lines. When the paragraph cache is warm this delegates
/// to [`visual_line_move`] over the cached layout (mapping the caret through the
/// field's display map); when the cache is COLD (focused but
/// not yet laid out) it falls back to [`vertical_logical`] — the `\n`-delimited
/// logical-line move — so navigation still works before the first paint.
fn vertical<M: TextModel>(
    model: &M,
    target: &EditTarget<'_, M>,
    cur: BytePos,
    affinity: Affinity,
    up: bool,
) -> Option<(BytePos, Affinity)> {
    if target.single_line {
        return Some((cur, affinity)); // no vertical geometry on a single-line field
    }
    if let Some(placed) = vertical_visual(target, cur, affinity, up) {
        return Some(placed);
    }
    // Cold paragraph cache (never painted): logical-line fallback (no
    // geometry, no second place).
    vertical_logical(model, target, cur, up).map(|b| (b, Affinity::Downstream))
}

/// Visual-row Up/Down against the warm paragraph cache. Returns `None` when the
/// cache is cold (or empty) so [`vertical`] falls back to the logical-line move.
///
/// The cached paragraph is laid out over the DISPLAY text, so the MODEL caret
/// byte is mapped into display space before the pixel walk and the landing
/// display byte is mapped back, both through the cache's [`DisplayMap`]
/// (identity for a plain field: no table, no walk).
///
/// [`DisplayMap`]: openapp_text::DisplayMap
fn vertical_visual<M: TextModel>(
    target: &EditTarget<'_, M>,
    cur: BytePos,
    affinity: Affinity,
    up: bool,
) -> Option<(BytePos, Affinity)> {
    let para = target.paragraph_cache.peek()?;
    if para.line_count() == 0 {
        return None;
    }
    let map = target.paragraph_cache.display_map(target.model);
    let goal = &target.paragraph_cache.vertical_goal;
    let kept = goal.get().filter(|(landed, _)| *landed == cur.0);
    let moved = visual_line_move(
        &para,
        map.display(),
        map.to_display(cur.0),
        affinity,
        up,
        kept.map(|(_, x)| x),
    );
    let new = map.to_model(moved.pos);
    goal.set(moved.goal_x.map(|x| (new, x)));
    Some((BytePos(new), moved.affinity))
}

/// Where [`visual_line_move`] lands.
pub(crate) struct VisualLineMove {
    /// The byte offset in the text the paragraph was laid out over.
    pub(crate) pos: usize,
    /// The side of a soft wrap the caret stands on.
    pub(crate) affinity: Affinity,
    /// The x the move aimed at, for the next move of the run; `None` for a move
    /// to the document's start or end.
    goal_x: Option<f32>,
}

/// The pixel-accurate visual-row caret move over a laid-out paragraph, shared by
/// the production [`vertical_visual`] and the `TextArea::__test_move_caret_down_
/// with_layout` shim. `pos` and the return are byte offsets into
/// `text` — the DISPLAY text the paragraph `para` was laid out over.
///
/// Finds the visual row containing `pos`, takes the x the previous vertical move
/// aimed at (`goal_x`), else the caret's own pixel x
/// ([`LaidOutParagraph::caret_rect`]), and hit-tests that same x across the
/// grapheme boundaries of the adjacent row (`up == false` is Down), landing on
/// the nearest-x boundary — this preserves the caret's column across rows of
/// differing width. Boundary rows follow native macOS: Down on the LAST visual
/// row jumps to the document end, Up on the FIRST row jumps to the start. The
/// result is snapped to the nearest UAX-29 grapheme boundary.
///
/// **Placed.** The caret's `affinity` decides its row (an
/// Upstream caret at a soft wrap stands on the row ABOVE) and its x
/// ([`LaidOutParagraph::caret_rect_at`]); the landing on the target row's
/// soft-wrapped END stands on that row (Upstream), normalised.
pub(crate) fn visual_line_move(
    para: &LaidOutParagraph,
    text: &str,
    pos: usize,
    affinity: Affinity,
    up: bool,
    goal_x: Option<f32>,
) -> VisualLineMove {
    let stay = |pos, affinity| VisualLineMove {
        pos,
        affinity,
        goal_x: None,
    };
    let line_count = para.line_count();
    if line_count == 0 {
        return stay(pos, affinity);
    }
    let pos = snap_char_boundary_floor(text, pos);
    let upstream = para.placed_affinity(BytePos(pos), affinity) == Affinity::Upstream;
    let current_line = (0..line_count)
        .find(|&i| {
            let r = para.line_range(i);
            // An Upstream caret at a soft wrap ends the row above.
            if upstream && pos == r.end {
                return true;
            }
            (r.start <= pos && pos < r.end && !(upstream && pos == r.start))
                || (i + 1 == line_count && pos == r.end)
        })
        // A caret byte sitting on a hard `\n` lands in the GAP between two
        // content-only line ranges (`line i.end < line i+1.start`), matched by
        // neither clause above. Attribute it to the line it TERMINATES (`pos ==
        // line i.end`) — otherwise it falls through to the last line and Up/Down
        // oscillate instead of walking. Soft-wrap boundaries (`line i.end ==
        // line i+1.start`) are already claimed by the first clause (start of the
        // next line), so this only catches the hard-break gap.
        .or_else(|| (0..line_count).find(|&i| pos == para.line_range(i).end))
        .unwrap_or(line_count.saturating_sub(1));

    let target_line = if up {
        if current_line == 0 {
            return stay(0, Affinity::Downstream); // first visual row → document start
        }
        current_line - 1
    } else {
        if current_line + 1 >= line_count {
            return stay(text.len(), Affinity::Downstream); // last visual row → document end
        }
        current_line + 1
    };

    let caret_x = goal_x.unwrap_or_else(|| {
        para.caret_rect_at(
            BytePos(pos),
            if upstream {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            },
        )
        .origin
        .x
    });
    let line = para.line_range(target_line);
    let start = snap_char_boundary_floor(text, line.start);
    let end = snap_char_boundary_floor(text, line.end);
    // Each candidate stands ON the target row: its soft-wrapped end
    // Upstream (normalised), every other boundary Downstream.
    let on_row = |b: usize| -> Affinity {
        if b == end {
            para.placed_affinity(BytePos(b), Affinity::Upstream)
        } else {
            Affinity::Downstream
        }
    };
    let mut best = start;
    let mut best_dx = (para.caret_rect_at(BytePos(best), on_row(best)).origin.x - caret_x).abs();
    let mut p = start;
    loop {
        let np = next_boundary(text, p);
        if np == p || np > end {
            break;
        }
        let dx = (para.caret_rect_at(BytePos(np), on_row(np)).origin.x - caret_x).abs();
        if dx < best_dx {
            best_dx = dx;
            best = np;
        }
        p = np;
    }

    // Snap the landing byte to the nearest UAX-29 grapheme boundary (a Skia
    // line-range endpoint can be a char boundary mid-grapheme).
    let best = snap_char_boundary_floor(text, best);
    let prev_b = prev_boundary(text, best);
    let next_b = next_boundary(text, prev_b);
    let landed = if best.saturating_sub(prev_b) <= next_b.saturating_sub(best) {
        prev_b
    } else {
        next_b
    };
    VisualLineMove {
        pos: landed,
        affinity: on_row(landed),
        goal_x: Some(caret_x),
    }
}

/// Floor `byte` to the nearest UTF-8 char boundary at or below it (and clamp to
/// `text.len()`), so a `text[..byte]` slice never panics on a mid-scalar offset.
use openapp_text::grapheme::floor_char_boundary as snap_char_boundary_floor;

/// `Up` (`up == true`) / `Down` over LOGICAL (`\n`-delimited) lines preserving
/// the caret's COLUMN (grapheme offset within the line) — the cold-cache
/// fallback for [`vertical`] before the first paint lays out the visual rows.
/// Single-line fields have no adjacent line (no-op). At the first/last line the
/// move is a no-op (`Some(cur)`), so the caller does not request a spurious
/// repaint.
///
/// Column is the grapheme count from the line start to the caret. Landing on the
/// target line walks that many graphemes from its start, clamped to the line's
/// end (a shorter target line lands the caret at its end — native behavior).
fn vertical_logical<M: TextModel>(
    model: &M,
    target: &EditTarget<'_, M>,
    cur: BytePos,
    up: bool,
) -> Option<BytePos> {
    if target.single_line {
        return Some(cur); // no vertical geometry on a single-line field
    }
    let text = text_of(model, model.len());
    let (line_start, line_end) = logical_line_bounds(&text, cur.0);

    // The caret's column = number of graphemes from `line_start` to `cur`.
    let column = grapheme_count(&text[line_start..cur.0.min(text.len()).max(line_start)]);

    // The adjacent logical line's [start, end).
    let target_line = if up {
        if line_start == 0 {
            return Some(cur); // already on the first line
        }
        // The previous line ends just before the `\n` that begins our line
        // (`line_start - 1` is that `\n`); its start is the `\n` before THAT.
        let prev_nl = line_start - 1; // index of the '\n' ending the previous line
        let prev_start = text[..prev_nl].rfind('\n').map(|i| i + 1).unwrap_or(0);
        (prev_start, prev_nl)
    } else {
        if line_end >= text.len() {
            return Some(cur); // already on the last line (no trailing `\n`)
        }
        // `line_end` indexes the terminating `\n`; the next line starts after it.
        let next_start = line_end + 1;
        let next_end = text[next_start..]
            .find('\n')
            .map(|i| next_start + i)
            .unwrap_or(text.len());
        (next_start, next_end)
    };

    // Walk `column` graphemes from the target line's start, clamped to its end.
    let new_byte = advance_graphemes(&text, target_line.0, target_line.1, column);
    Some(BytePos(new_byte))
}

/// The `[start, end)` byte range of the LOGICAL line (delimited by `\n`)
/// containing `byte`. `start` is the byte after the preceding `\n` (or 0);
/// `end` is the index of the terminating `\n` (or `text.len()` for the last
/// line — `end` therefore sits BEFORE the newline, the native line-End target).
pub(super) fn logical_line_bounds(text: &str, byte: usize) -> (usize, usize) {
    // api-harden3 (text-offsets): snap `byte` down to the nearest char boundary
    // BEFORE slicing. `byte.min(text.len())` sanitizes only the LENGTH — a
    // mid-scalar `byte` (a hit-test offset from a drifted display/model byte
    // scale, or any caller passing a non-boundary offset) makes `text[..byte]` /
    // `text[byte..]` panic ("byte index N is not a char boundary"). `word_range_at`
    // already absorbs a mid-scalar step-back (see `code_area.rs`'s note); this
    // makes the logical-line helper consistently mid-scalar-total. Flooring a
    // real boundary is the identity, so all char-boundary callers are unchanged.
    let mut byte = byte.min(text.len());
    byte = openapp_text::grapheme::floor_char_boundary(text, byte);
    let start = text[..byte].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = text[byte..]
        .find('\n')
        .map(|i| byte + i)
        .unwrap_or(text.len());
    (start, end)
}

/// Number of grapheme clusters in `s` — the `max_length` counting unit (so an
/// emoji / flag / ZWJ / combining sequence counts as exactly one). Uses the same
/// `unicode-segmentation` boundaries as the caret's word/line navigation.
/// THE one copy: the four text editors import it (each carried a
/// byte-identical private copy before).
pub(crate) fn grapheme_count(s: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    s.graphemes(true).count()
}

/// The largest whole-grapheme prefix of `s` containing at most `n` grapheme
/// clusters — the `max_length` truncation primitive. Never splits a cluster
/// mid-way (a byte-count truncation could land inside a multi-byte emoji and
/// produce invalid UTF-8 / a broken glyph). `n == 0` ⇒ `""`; `n >=` the cluster
/// count of `s` ⇒ all of `s`. — THE one copy (four editors carried
/// it byte-identical).
pub(crate) fn truncate_to_graphemes(s: &str, n: usize) -> &str {
    use unicode_segmentation::UnicodeSegmentation;
    match s.grapheme_indices(true).nth(n) {
        Some((byte_idx, _)) => &s[..byte_idx],
        None => s, // fewer than `n` clusters — take all of it
    }
}

/// **The text editors' context-menu choice, ONE copy** (shared by TextField,
/// TextArea, RichTextField and RichTextArea). Carried by an editor's
/// builder for its `.context_menu(..)`:
/// 1. `Default` — install the editor's default text context menu at `build()`.
/// 2. `Custom(menu)` — install the user-supplied trait object.
/// 3. `None` — opt out of the right-click menu entirely.
#[derive(Clone)]
pub(crate) enum ContextMenuChoice {
    Default,
    Custom(std::rc::Rc<crate::context_menu::MenuPolicy>),
    None,
}

/// Walk `column` grapheme clusters forward from `start`, clamped to `end`.
/// Returns the resulting byte offset (≤ `end`).
fn advance_graphemes(text: &str, start: usize, end: usize, column: usize) -> usize {
    let mut p = start;
    for _ in 0..column {
        if p >= end {
            break;
        }
        let np = next_boundary(text, p);
        if np == p || np > end {
            break;
        }
        p = np;
    }
    p
}

/// The model text over `0..len`, BORROWED where the model can lend it.
///
/// Every word / line / vertical arrow keystroke calls this once (each nav
/// free fn), so it must not copy the ENTIRE model text. The production
/// model is `EditHistory<openapp_text::GapBuffer>`, whose
/// `TextModel::text_slice` returns a `Cow::Borrowed` — so returning the
/// `Cow` unchanged (no `into_owned`) makes the whole nav path allocation
/// -free on a `String`-backed model rather than O(text) per keystroke.
/// (A `GapBuffer` whose gap straddles the range still materializes that
/// window, but the production areas are `String`-backed.) `len == 0` →
/// an empty borrowed slice.
pub(super) fn text_of<M: TextModel>(model: &M, len: BytePos) -> Cow<'_, str> {
    if len == BytePos(0) {
        return Cow::Borrowed("");
    }
    // PRODUCTION HUNK (A4-23): borrow — do NOT `.into_owned()`. On the
    // production `EditHistory<openapp_text::GapBuffer>` model `text_slice` lends its buffer as
    // `Cow::Borrowed`, so this is zero-copy.
    let text = model.text_slice(BytePos(0)..len);
    // Witness hook (__test-support only; absent — zero cost — in release):
    // tallies the bytes `text_of` MATERIALIZES (a `Cow::Owned`). The borrow
    // above never owns, so a `String`-backed nav tallies 0; the pre-fix
    // `.into_owned()` tallied the whole buffer per keystroke. See the
    // `a4_23_*` witness.
    #[cfg(any(test, feature = "__test-support"))]
    if let Cow::Owned(owned) = &text {
        TEXT_OF_COPIED_BYTES.fetch_add(owned.len(), std::sync::atomic::Ordering::Relaxed);
    }
    text
}

/// Test-support tally of bytes `text_of` copies (materializes as `Cow::Owned`).
/// The borrow's witness accessor — see [`text_of`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) static TEXT_OF_COPIED_BYTES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

// ─────────────────────────────────────────────────────────────────────────
// C6 — caret-anchored editing (insert / backspace / delete)
//
// The four widgets stop re-implementing END-anchored (`len..len`) edits and
// delegate here. Every edit happens AT the caret (or replaces the active
// selection, collapsing to the caret), keeping the model text and the caret
// mutually consistent — the native-desktop contract. Every model edit uses
// TextModel::replace_recording_caret: all history owners record the actual
// pre-edit caret, including EditHistory<GapBuffer> and StyledString. Models
// without history use the trait's plain replace fallback.
// ─────────────────────────────────────────────────────────────────────────

/// The byte range the next edit acts over. Computed under a single model borrow
/// so the byte offsets are coherent with the pre-edit model.
struct EditSpan {
    /// The `[start, end)` BYTE range to replace.
    range: Range<BytePos>,
}

/// The caret's active selection as a BYTE range (`min..max`), or `None` for a
/// collapsed caret. The `Caret` stores selection endpoints in USV space; this
/// maps both endpoints through the model so the returned bytes index the model
/// text directly. The range is already normalized (`start <= end`) by
/// [`Caret::selection`].
pub(crate) fn selection_byte_range<M: TextModel>(
    model: &M,
    caret: &Caret,
) -> Option<Range<BytePos>> {
    let sel = caret.peek_selection()?;
    if sel.start == sel.end {
        return None; // degenerate (anchor == position) — treat as collapsed.
    }
    let start = model.caret_pos_to_byte(CaretPos(sel.start));
    let end = model.caret_pos_to_byte(CaretPos(sel.end));
    Some(start..end)
}

/// **The selected substring of the model** (the active selection's plaintext),
/// or `None` for a collapsed/degenerate selection. The Cmd/Ctrl+C/Cmd+X payload —
/// native copy/cut operate on the SELECTION, not the whole document.
pub(crate) fn selected_text<M: TextModel>(model: &M, caret: &Caret) -> Option<String> {
    let r = selection_byte_range(model, caret)?;
    Some(model.text_slice(r).into_owned())
}

/// **Delete the active selection**, collapsing the caret to its start (the
/// Cmd/Ctrl+X mutation half; the caller has already copied [`selected_text`]).
/// Returns `false` (no mutation) when the selection is collapsed. Routes
/// through the caret-aware [`TextModel::replace_recording_caret`] when the model
/// is the production history (undo restores the pre-cut caret), else the
/// trait `replace` — the same [`apply_edit`] path every C6 edit uses.
pub(crate) fn delete_selection<M: TextModel + 'static>(target: &EditTarget<'_, M>) -> bool {
    // Undo checkpoint = the PRE-cut caret (the selection's active end), so a
    // Cmd+Z after a cut restores the caret onto the reappearing text — the same
    // native contract as `backspace_at_caret`.
    let caret_before = target.caret.peek_position();
    let caret_after = {
        let mut model = target.model.borrow_mut();
        let Some(sel) = selection_byte_range(&*model, target.caret) else {
            return false;
        };
        apply_edit(&mut model, sel, "", caret_before)
    };
    let Some(caret_after) = caret_after else {
        return false;
    };
    target.caret.set_position(caret_after);
    true
}

/// **Insert `text` at the caret** (or replace the active selection with it),
/// then advance the caret PAST the inserted text. Returns `true` when the model
/// was mutated (the caller then calls
/// [`openapp_widget::EventCtx::damage_caret`]); `false` on a no-op (e.g. an
/// empty insert with no selection, or a failed `replace`).
///
/// With an active selection the selection range is replaced (collapse-to-caret
/// semantics); otherwise the text is spliced in at the caret byte. The post-edit
/// caret is `range.start + text.len()` bytes — for the `EditHistory<openapp_text::GapBuffer>`
/// path this comes back from [`TextModel::replace_recording_caret`]; for the
/// fallback it is computed via [`TextModel::byte_to_caret_pos`].
pub(crate) fn insert_at_caret<M: TextModel + 'static>(
    target: &EditTarget<'_, M>,
    text: &str,
) -> bool {
    let caret_before = target.caret.peek_position();
    let caret_after = {
        let mut model = target.model.borrow_mut();
        let span = edit_span_for_insert(&*model, target.caret, caret_before);
        // A degenerate empty insert at a collapsed caret is a no-op.
        if text.is_empty() && span.range.start == span.range.end {
            return false;
        }
        apply_edit(&mut model, span.range, text, caret_before)
    };
    let Some(caret_after) = caret_after else {
        return false;
    };
    target.caret.set_position(caret_after);
    true
}

/// **Backspace — delete the grapheme BEFORE the caret** (or delete the active
/// selection), moving the caret to the deletion point. Returns `true` when the
/// model was mutated. A backspace at byte 0 with no selection is a no-op
/// (`false`) — no underflow.
///
/// ADVERSARY: this REPLACES the old END-anchored `prev_boundary(len)..len`
/// delete + the trailing caret-end-clamp. The caret moves BACK to
/// `prev_boundary(caret_byte)`, which is always `<= the new model len`, so the
/// next paint's `caret_rect(caret_byte)` stays within the (this-frame-shaped)
/// paragraph — the `paragraph.rs` `caret_rect` debug-assert is satisfied by
/// construction, with no separate clamp.
pub(crate) fn backspace_at_caret<M: TextModel + 'static>(target: &EditTarget<'_, M>) -> bool {
    let caret_before = target.caret.peek_position();
    let caret_after = {
        let mut model = target.model.borrow_mut();
        let span = match edit_span_for_backspace(&*model, target.caret, caret_before) {
            Some(s) => s,
            None => return false, // at byte 0, no selection — nothing to delete.
        };
        // Undo checkpoint = the PRE-delete caret (`caret_before`), NOT the
        // post-delete collapse point. Undo of a deletion restores the caret to
        // where it was BEFORE the delete — for a selection-delete that is the
        // end of the restored text (the selection's active end), so the caret
        // visibly moves back onto the reappearing text (native parity). The
        // post-delete FORWARD caret still collapses to `range.start` (computed
        // inside `apply_edit`), unaffected by this checkpoint.
        apply_edit(&mut model, span.range, "", caret_before)
    };
    let Some(caret_after) = caret_after else {
        return false;
    };
    target.caret.set_position(caret_after);
    true
}

/// **Delete (forward) — delete the grapheme AFTER the caret** (or delete the
/// active selection), leaving the caret put. Returns `true` when the model was
/// mutated. A forward-delete at the model end with no selection is a no-op
/// (`false`).
pub(crate) fn delete_at_caret<M: TextModel + 'static>(target: &EditTarget<'_, M>) -> bool {
    let caret_before = target.caret.peek_position();
    let caret_after = {
        let mut model = target.model.borrow_mut();
        let span = match edit_span_for_delete(&*model, target.caret, caret_before) {
            Some(s) => s,
            None => return false, // at model end, no selection — nothing to delete.
        };
        // Undo checkpoint = the PRE-delete caret (`caret_before`); see
        // `backspace_at_caret`. A forward-delete's `caret_before` equals
        // `range.start`, so undo leaves the caret put (native forward-delete
        // undo); a selection forward-delete restores to the active end.
        apply_edit(&mut model, span.range, "", caret_before)
    };
    let Some(caret_after) = caret_after else {
        return false;
    };
    target.caret.set_position(caret_after);
    true
}

/// Resolve the byte range an insert acts over: the active selection (replace),
/// else a zero-width range at the caret byte (splice).
fn edit_span_for_insert<M: TextModel>(
    model: &M,
    caret: &Caret,
    caret_before: CaretPos,
) -> EditSpan {
    if let Some(sel) = selection_byte_range(model, caret) {
        EditSpan { range: sel }
    } else {
        let b = model.caret_pos_to_byte(caret_before);
        EditSpan { range: b..b }
    }
}

/// Resolve the byte range a Backspace acts over: the active selection, else the
/// grapheme `[prev_boundary(caret), caret)`. `None` at byte 0 with no selection.
fn edit_span_for_backspace<M: TextModel>(
    model: &M,
    caret: &Caret,
    caret_before: CaretPos,
) -> Option<EditSpan> {
    if let Some(sel) = selection_byte_range(model, caret) {
        return Some(EditSpan { range: sel });
    }
    let caret_byte = model.caret_pos_to_byte(caret_before);
    if caret_byte == BytePos(0) {
        return None;
    }
    let prev = model.prev_boundary(caret_byte);
    Some(EditSpan {
        range: prev..caret_byte,
    })
}

/// Resolve the byte range a forward Delete acts over: the active selection, else
/// the grapheme `[caret, next_boundary(caret))`. `None` at the model end with no
/// selection.
fn edit_span_for_delete<M: TextModel>(
    model: &M,
    caret: &Caret,
    caret_before: CaretPos,
) -> Option<EditSpan> {
    if let Some(sel) = selection_byte_range(model, caret) {
        return Some(EditSpan { range: sel });
    }
    let caret_byte = model.caret_pos_to_byte(caret_before);
    let len = model.len();
    if caret_byte >= len {
        return None;
    }
    let next = model.next_boundary(caret_byte);
    Some(EditSpan {
        range: caret_byte..next,
    })
}

/// **No-caret fallback — insert at the model END.** Used when the widget has no
/// `Caret` installed yet (the pre-registration race, or a standalone widget
/// driven directly in a unit test): there is no caret position to anchor to, so
/// the only meaningful insertion point is the model end — exactly the pre-C6
/// `replace(len..len, …)` behavior. Returns `true` when the model mutated.
///
/// Mirrors the caret-anchored path's `EditHistory<openapp_text::GapBuffer>` routing (so undo
/// still records a transaction) but records the END as the caret checkpoint.
pub(crate) fn insert_at_model_end<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
    text: &str,
) -> bool {
    if text.is_empty() {
        return false;
    }
    let mut model = model.borrow_mut();
    let len = model.len();
    let end_caret = model.byte_to_caret_pos(len);
    apply_edit(&mut model, len..len, text, end_caret).is_some()
}

/// **No-caret fallback — Backspace the model's LAST grapheme.** The pre-C6
/// END-anchored behavior, used only when no `Caret` is installed. Returns `true`
/// when the model mutated; `false` on an empty model.
pub(crate) fn backspace_at_model_end<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
) -> bool {
    let mut model = model.borrow_mut();
    let len = model.len();
    if len == BytePos(0) {
        return false;
    }
    let prev = model.prev_boundary(len);
    let prev_caret = model.byte_to_caret_pos(prev);
    apply_edit(&mut model, prev..len, "", prev_caret).is_some()
}

/// Apply an edit through the model's caret-recording hook, so every history
/// engine retains the actual pre-edit caret. Models without history use the
/// trait's plain replace fallback. Returns the post-edit caret or `None` on error.
///
/// `caret_checkpoint` is the `caret_before` recorded in the undo transaction —
/// for an insert this is the pre-insert caret; for a delete it is the
/// collapse-to point (so a subsequent undo restores the caret to the deletion
/// site). The returned post-edit `CaretPos` is the USV position at `range.start
/// + with.len()` in the POST-edit model.
fn apply_edit<M: TextModel>(
    model: &mut M,
    range: Range<BytePos>,
    with: &str,
    caret_checkpoint: CaretPos,
) -> Option<CaretPos> {
    let end = model
        .replace_recording_caret(range, with, caret_checkpoint)
        .ok()?;
    Some(model.byte_to_caret_pos(end))
}

// ─────────────────────────────────────────────────────────────────────────
// api-harden3 (text-offsets region) — offset-safety totality proptests for the
// crate-private byte-range helpers `word_range_at` / `line_range_at` /
// `logical_line_bounds`. These drive double/triple-click word/line selection and
// Cmd+arrow line navigation; a hit-test byte can, under a drifted display/model
// byte scale (attributed spans, a length-changing text-transform), land on a
// non-char-boundary offset. The invariant: for ANY (text, byte) — multibyte,
// emoji, ZWJ, RTL, empty, byte>=len, mid-scalar — the helpers never panic and
// return a range whose endpoints are valid char boundaries within the text.
//
// Band-aid-immune: asserts computed-range structural invariants (char-boundary
// endpoints, ordering, containment), not source strings. These are pure compute
// over `unicode-segmentation` with no skia/objc2 dependency, so the whole module
// is miri-viable (`cargo miri test -p openapp-widgets --lib apih3_offset`).
#[cfg(test)]
mod apih3_offset_totality {
    use super::{line_range_at, logical_line_bounds, word_range_at};
    use proptest::prelude::*;

    /// apih4 OG-13 — the `byte.min(text.len())` clamp in
    /// `logical_line_bounds` is not just a return-value nicety: it is the
    /// BOUND of the snap-down loop. Without it, `byte = usize::MAX`
    /// decrements one index at a time from 2^64 and the call never returns
    /// (a UI hang), even though the eventual return value would be
    /// identical. Terminates instantly with the clamp; hangs without it.
    #[test]
    fn logical_line_bounds_terminates_for_usize_max_byte() {
        assert_eq!(logical_line_bounds("abc", usize::MAX), (0, 3));
        assert_eq!(logical_line_bounds("ab\ncd", usize::MAX), (3, 5));
    }

    /// A diverse grapheme alphabet: ASCII, multibyte Latin, an emoji, a
    /// ZWJ-joined family sequence, a base+combining pair, RTL Arabic/Hebrew, a
    /// length-changing ligature, and hard newlines. Concatenating a random
    /// selection of these produces byte offsets that land mid-scalar and
    /// mid-cluster all over the string.
    fn corpus_text() -> impl Strategy<Value = String> {
        let alphabet: Vec<&'static str> = vec![
            "a",
            "Z",
            " ",
            ".",
            "é",
            "ü",
            "ß",
            "\u{fb00}", // ﬀ ligature (3 bytes)
            "😀",
            "👩\u{200d}👩\u{200d}👧", // ZWJ family cluster
            "e\u{0301}",              // e + combining acute
            "م",
            "ا",
            "ש",
            "ל", // Arabic + Hebrew (RTL)
            "\n",
            "\t",
            "1",
        ];
        prop::collection::vec(prop::sample::select(alphabet), 0..14)
            .prop_map(|parts| parts.concat())
    }

    /// Turn an arbitrary seed into a byte offset in `0..=len+3` — deliberately
    /// includes offsets that fall INSIDE a multibyte scalar (non-char-boundary)
    /// and offsets PAST the end of the text.
    fn byte_for(text: &str, seed: u32) -> usize {
        (seed as usize) % (text.len() + 4)
    }

    fn assert_valid_range(text: &str, start: usize, end: usize, label: &str) {
        assert!(start <= end, "{label}: start {start} > end {end}");
        assert!(
            end <= text.len(),
            "{label}: end {end} past len {}",
            text.len()
        );
        assert!(
            text.is_char_boundary(start),
            "{label}: start {start} is not a char boundary of {text:?}"
        );
        assert!(
            text.is_char_boundary(end),
            "{label}: end {end} is not a char boundary of {text:?}"
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// `word_range_at` is total and boundary-safe for any byte (it already
        /// absorbs a mid-scalar offset — this pins that guarantee).
        #[test]
        fn word_range_at_is_total_and_char_boundary(text in corpus_text(), seed in any::<u32>()) {
            let byte = byte_for(&text, seed);
            let r = word_range_at(&text, byte);
            assert_valid_range(&text, r.start, r.end, "word_range_at");
            // `content.get(range)` (the exact index site in `text.rs`) must be
            // Some — a valid UTF-8 slice — for the returned range.
            prop_assert!(text.get(r.clone()).is_some());
        }

        /// `line_range_at` (multi-line) is total and boundary-safe for any byte,
        /// INCLUDING a non-char-boundary offset. Pre-fix this panicked inside
        /// `logical_line_bounds`' `text[..byte]` slice for a mid-scalar `byte`.
        #[test]
        fn line_range_at_multiline_is_total_and_char_boundary(
            text in corpus_text(),
            seed in any::<u32>(),
        ) {
            let byte = byte_for(&text, seed);
            let r = line_range_at(&text, byte, false);
            assert_valid_range(&text, r.start, r.end, "line_range_at(multiline)");
            prop_assert!(text.get(r.clone()).is_some());
        }

        /// Single-line fields collapse to the whole document (native: triple-click
        /// in a one-line field selects all) — total and full-range for any byte.
        #[test]
        fn line_range_at_singleline_is_whole_document(
            text in corpus_text(),
            seed in any::<u32>(),
        ) {
            let byte = byte_for(&text, seed);
            let r = line_range_at(&text, byte, true);
            prop_assert_eq!(r.start, 0);
            prop_assert_eq!(r.end, text.len());
        }

        /// `logical_line_bounds` directly: total, boundary-safe endpoints, and the
        /// snapped byte lies within the returned line span.
        #[test]
        fn logical_line_bounds_is_total_and_char_boundary(
            text in corpus_text(),
            seed in any::<u32>(),
        ) {
            let byte = byte_for(&text, seed);
            let (start, end) = logical_line_bounds(&text, byte);
            assert_valid_range(&text, start, end, "logical_line_bounds");
            // `end` points at a `\n` or the text end — never mid-line before one.
            if end < text.len() {
                prop_assert_eq!(&text[end..end + 1], "\n");
            }
            // `start` is the doc start or immediately AFTER a `\n`.
            if start > 0 {
                prop_assert_eq!(&text[start - 1..start], "\n");
            }
        }
    }

    /// The double-click word range (TextField / TextArea)
    /// never cuts a grapheme cluster: `𑵆{` (a Prepend letter binding the
    /// bracket after it) is ONE cluster, where the UAX-29 word walk cuts at
    /// byte 4. Oracle: grapheme boundaries straight from unicode-segmentation.
    #[test]
    fn a_double_click_word_range_never_splits_a_grapheme() {
        use unicode_segmentation::UnicodeSegmentation;
        for text in ["\u{11D46}{", "ab\u{11D46}{cd", " \u{11D46}{ ", "\u{0D4E}{"] {
            let mut bounds: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).collect();
            bounds.push(text.len());
            for byte in 0..=text.len() {
                let r = word_range_at(text, byte);
                assert!(
                    bounds.contains(&r.start) && bounds.contains(&r.end),
                    "word_range_at({text:?}, {byte}) = {r:?} cuts a grapheme cluster \
                     (boundaries {bounds:?})"
                );
            }
        }
    }

    /// Explicit regression pins for the exact mid-scalar / edge inputs the
    /// property covers stochastically — a mid-scalar byte inside 'é', inside an
    /// emoji, inside an RTL scalar, plus empty text and byte>=len. Pre-fix, the
    /// mid-scalar `line_range_at`/`logical_line_bounds` cases panicked.
    #[test]
    fn mid_scalar_and_edge_bytes_never_panic() {
        // "aé": 'é' occupies bytes 1..3, so byte 2 is mid-scalar.
        for byte in [0usize, 1, 2, 3, 99] {
            let r = word_range_at("aé", byte);
            assert_valid_range("aé", r.start, r.end, "word aé");
            let l = line_range_at("aé", byte, false);
            assert_valid_range("aé", l.start, l.end, "line aé");
            let (s, e) = logical_line_bounds("aé", byte);
            assert_valid_range("aé", s, e, "llb aé");
        }
        // Emoji + RTL + newline, every interior byte (many mid-scalar).
        let s = "😀\nمa";
        for byte in 0..=s.len() + 2 {
            let r = word_range_at(s, byte);
            assert_valid_range(s, r.start, r.end, "word emoji");
            let l = line_range_at(s, byte, false);
            assert_valid_range(s, l.start, l.end, "line emoji");
            let (ls, le) = logical_line_bounds(s, byte);
            assert_valid_range(s, ls, le, "llb emoji");
        }
        // Empty text degenerates to 0..0 for every helper.
        assert_eq!(word_range_at("", 0), 0..0);
        assert_eq!(word_range_at("", 5), 0..0);
        assert_eq!(line_range_at("", 3, false), 0..0);
        assert_eq!(logical_line_bounds("", 7), (0, 0));
    }

    /// **apih4 mutation-kill — `word_range_at` must return the segment
    /// CONTAINING `byte`, never a shifted neighbour.**
    ///
    /// Every witness above (here and in `text.rs`'s `apih3_spans_offsets`) only
    /// asserts that the returned range is a valid char-boundary slice, so an
    /// off-by-one on the byte fed to the segment walk —
    /// `byte.min(text.len()).saturating_sub(1)` instead of
    /// `byte.min(text.len())`, exactly the clamp `code_area.rs` applies at ITS
    /// call site and that a maintainer could plausibly hoist into the helper —
    /// keeps returning perfectly valid ranges and SURVIVED the entire
    /// `openapp-widgets` suite (4750 tests). The behavioural
    /// `behav_text_selectable_multiclick` double-click witness clicks at x=2
    /// (hit byte 0, where `saturating_sub` is a no-op), so it is blind to it too.
    ///
    /// The defect it hides is user-visible: a double-click whose hit byte lands
    /// exactly on a word's leading glyph selects the PRECEDING whitespace /
    /// punctuation run instead of the word, and every drag-extend unit
    /// (`select_to_granular`, `text.rs`'s granular MouseMove) inherits the shift.
    ///
    /// Pinned by the selected TEXT (`&text[range]`), not by the numeric range, so
    /// the only way to satisfy it is to genuinely return the containing segment.
    /// DO NOT WEAKEN: the word-start bytes (5, 6) and the `byte == len` /
    /// past-the-end arms are the load-bearing cases.
    #[test]
    fn word_range_at_selects_the_segment_containing_the_byte() {
        // Segments of "hello world": "hello" (0..5), " " (5..6), "world" (6..11).
        let text = "hello world";
        let expect: &[(usize, &str)] = &[
            (0, "hello"), // the first byte selects the first word, not the doc
            (1, "hello"),
            (4, "hello"),
            (5, " "),     // on the whitespace run → THAT run
            (6, "world"), // exactly at a word START → that word, not the space
            (7, "world"),
            (10, "world"),
            (11, "world"), // byte == len → the last segment
            (99, "world"), // past the end clamps to len
        ];
        for &(byte, want) in expect {
            let r = word_range_at(text, byte);
            let got = &text[r];
            assert_eq!(
                got, want,
                "word_range_at({text:?}, {byte}) selected {got:?} — expected the \
                 segment CONTAINING that byte ({want:?})"
            );
        }

        // Multi-byte words: the same containment must hold when a word's start
        // byte is not its index in chars.
        let uni = "héllo wörld";
        let first = word_range_at(uni, 0);
        assert_eq!(&uni[first.clone()], "héllo");
        assert!(
            first.end < uni.len(),
            "byte 0 selected {first:?} — the whole document instead of the first word"
        );
        let second_start = uni.find("wörld").expect("second word present");
        assert_eq!(
            &uni[word_range_at(uni, second_start)],
            "wörld",
            "the byte at the second word's START must select that word"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// A4-23 — a word / line / vertical caret nav must NOT copy the whole model
// text per keystroke.
//
// A byte-copied counter (`TEXT_OF_COPIED_BYTES`, tallied inside `text_of`)
// witnesses that navigating a ~1 MB `EditHistory<openapp_text::GapBuffer>` area — the
// production model — copies NO model text per keystroke. Five word / line /
// vertical moves each call `text_of`; pre-fix (`.into_owned()`) each copies
// the whole ~1 MB buffer, so the tally reaches ~5 MB; post-fix (`text_of`
// returns the model's `Cow::Borrowed`) the tally stays 0. (`openapp-widgets`
// is `#![forbid(unsafe_code)]`, so a global counting allocator is impossible
// in-crate — the copied-byte counter is the sanctioned end-to-end witness.)
// Runs on the shared signals worker thread (Caret owns Signals —
// thread-affinity) via `test_worker::on_main`.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod a4_23_no_whole_text_copy_per_nav {
    use super::{move_caret, EditTarget, NavDir, TEXT_OF_COPIED_BYTES};
    use crate::field_paragraph_cache::FieldParagraphCache;
    use openapp_platform::Modifiers;
    use openapp_text::{Caret, CaretPos, EditHistory, TextModelId};
    use openapp_widget::TextModelToken;
    use std::sync::atomic::Ordering;

    #[test]
    fn word_line_vertical_nav_does_not_copy_the_whole_model_text() {
        crate::test_worker::on_main(|| {
            // ~1 MB of ASCII with spaces (word breaks) and no newlines — the
            // logical line is the whole buffer, so Home/End/Up/Down all still
            // route through `text_of`.
            let unit = "lorem ipsum dolor sit amet ";
            let text = unit.repeat(40_000);
            let text_len = text.len();
            assert!(text_len > 900_000, "witness needs a big buffer");
            let model = openapp_text::SharedTextModel::new(EditHistory::new(
                openapp_text::GapBuffer::from(text),
            ));
            let caret = Caret::new(TextModelId::from_token(TextModelToken::new(1)));
            let cache = FieldParagraphCache::default();
            // Place the caret mid-buffer on a char boundary (ASCII ⇒ USV==byte).
            let mid = text_len / 2;
            caret.set_position(CaretPos(mid));

            let target = EditTarget {
                model: &model,
                caret: &caret,
                paragraph_cache: &cache,
                single_line: false,
                styled: false,
                pad_left: 0.0,
                pad_top: 0.0,
            };

            // Warm any lazy state OUTSIDE the measured window.
            let _ = move_caret(&target, NavDir::Right, Modifiers::ALT);
            caret.set_position(CaretPos(mid));

            TEXT_OF_COPIED_BYTES.store(0, Ordering::Relaxed);
            let mut moved = false;
            moved |= move_caret(&target, NavDir::Right, Modifiers::ALT); // word → horizontal(Word)
            caret.set_position(CaretPos(mid));
            moved |= move_caret(&target, NavDir::Home, Modifiers::NONE); // line_or_doc_start
            moved |= move_caret(&target, NavDir::End, Modifiers::NONE); // line_or_doc_end
            moved |= move_caret(&target, NavDir::Down, Modifiers::NONE); // vertical
            moved |= move_caret(&target, NavDir::Up, Modifiers::NONE); // vertical
            let copied = TEXT_OF_COPIED_BYTES.load(Ordering::Relaxed);

            assert!(
                moved,
                "no nav moved the caret — the measured path never reached `text_of`"
            );
            // Pre-fix each of the five navs copies the whole ~1 MB buffer
            // (~5 MB total); the borrowed path copies nothing. Any non-zero
            // tally means a whole-text copy crept back into the nav path.
            assert_eq!(
                copied, 0,
                "word/line/vertical nav over a {text_len}-byte model copied \
                 {copied} bytes of model text — `text_of` is materializing the \
                 whole buffer per keystroke (A4-23)"
            );
        });
    }
}

/// Keep a view's carets and selections on their own text after another
/// connection edits the model. Local edits retain the caller's precise
/// caret/selection handling.
pub(crate) fn observe_shared_text<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
    binding: openapp_signals::Signal<Option<Caret>>,
) -> openapp_signals::EventSubscription {
    let owner = model.weak_reader();
    let binding = binding.downgrade();
    let origin = model.origin();
    model.changes().subscribe(move |change| {
        if change.origin == origin {
            return;
        }
        let Some(binding) = binding.upgrade() else {
            return;
        };
        let Some(caret) = binding.peek() else {
            return;
        };
        let Some(owner) = owner() else {
            return;
        };
        let model = owner.borrow_untracked();
        let len = model.byte_to_caret_pos(model.len()).0;
        drop(model);
        move_cursors(&caret, |position, anchor| {
            let (position, anchor) =
                change
                    .splices
                    .iter()
                    .fold((position, anchor), |(position, anchor), splice| {
                        let (range, inserted) = &splice.chars;
                        openapp_text::caret_through_splice(position, anchor, range, *inserted)
                    });
            (position.min(len), anchor.map(|anchor| anchor.min(len)))
        });
    })
}

/// What typing replaces at each cursor: the index of the cursor and its
/// selection, in characters. In text order; a selection that runs into the next
/// cursor's gives up the shared part.
pub(crate) fn cursor_places(cursors: &[CursorPos]) -> Vec<(usize, Range<usize>)> {
    let mut places: Vec<(usize, Range<usize>)> = cursors
        .iter()
        .map(|cursor| {
            let anchor = cursor.anchor.unwrap_or(cursor.position);
            anchor.min(cursor.position)..anchor.max(cursor.position)
        })
        .enumerate()
        .collect();
    places.sort_by_key(|(_, range)| (range.start, range.end));
    let mut end = 0;
    for (_, range) in &mut places {
        range.start = range.start.max(end);
        range.end = range.end.max(range.start);
        end = range.end;
    }
    places
}

/// Where each cursor, by its index, stands once every place of
/// [`cursor_places`] holds `inserted` characters instead.
pub(crate) fn cursors_after_insert(
    places: &[(usize, Range<usize>)],
    inserted: usize,
) -> Vec<usize> {
    let mut after = vec![0; places.len()];
    let (mut added, mut removed) = (0, 0);
    for (index, range) in places {
        added += inserted;
        after[*index] = range.start + added - removed;
        removed += range.len();
    }
    after
}

/// Map every cursor of `caret`, leaving an unmoved caret untouched and never
/// leaving an empty selection behind: a Backspace would only clear it.
fn move_cursors(caret: &Caret, map: impl Fn(usize, Option<usize>) -> (usize, Option<usize>)) {
    let moved = |c: &openapp_text::CursorPos| {
        let anchor = c.anchor.filter(|anchor| *anchor != c.position);
        let (position, anchor) = map(c.position, anchor);
        (position, anchor.filter(|anchor| *anchor != position))
    };
    if caret
        .peek_snapshot()
        .0
        .iter()
        .any(|c| moved(c) != (c.position, c.anchor))
    {
        caret.for_each_cursor(|_, mut c| {
            (c.position, c.anchor) = moved(&c);
            c
        });
    }
}

/// What a single-line field reports for a navigation key it handled: a key
/// it did nothing with is not `Handled`. A single-line field
/// has no line above or below its caret, so a vertical arrow that moved
/// nothing is `Ignored` and bubbles — to an enclosing pane's key hook, or to
/// the combobox whose field it is (which opens its list). Every other
/// navigation key stays the field's (`Handled`), moved or not:
/// Left at the start or End at the end is still the field's own business.
pub(crate) fn single_line_nav_result(dir: NavDir, moved: bool) -> openapp_platform::EventResult {
    match dir {
        NavDir::Up | NavDir::Down if !moved => openapp_platform::EventResult::Ignored,
        _ => openapp_platform::EventResult::Handled,
    }
}

/// Whether an Enter keystroke SUBMITS a single-line field under `policy`
/// ([`openapp_widget::SubmitKey`]): Shift+Enter always submits; a plain Enter
/// submits only under the [`openapp_widget::SubmitKey::Enter`] opt-in and is
/// otherwise NOT the field's business (returned `Ignored`, so an enclosing
/// default action may take it).
pub(crate) fn field_enter_submits(policy: openapp_widget::SubmitKey, shift: bool) -> bool {
    policy.submits_field(shift)
}

/// Whether an Enter keystroke SUBMITS a multi-line area under `policy`; when it
/// does not, the keystroke inserts a newline. Default: Shift+Enter submits,
/// Enter breaks the line; under the `Enter` opt-in the two swap.
pub(crate) fn area_enter_submits(policy: openapp_widget::SubmitKey, shift: bool) -> bool {
    policy.submits_area(shift)
}

/// The multi-line editors' Tab contract: only a plain Tab (no modifier held) is
/// an editing key. Shift+Tab, Ctrl+Tab and Ctrl+Shift+Tab are focus keys, so an
/// editor that takes Tab leaves them `Ignored` and the runtime moves focus.
pub(crate) fn plain_tab(modifiers: openapp_platform::Modifiers) -> bool {
    modifiers == openapp_platform::Modifiers::NONE
}

/// Submit a captured value through the same one-shot and focus policy for fields
/// and areas. The caller chooses the keyboard trigger and performs internal
/// commit hooks before entering here; no user listener runs during dispatch.
pub(crate) fn submit(
    ctx: &mut openapp_widget::EventCtx<'_>,
    event: &crate::lazy_event::LazyEvent<String>,
    text: String,
    caret: Option<&openapp_text::Caret>,
    focus: openapp_widget::SubmitFocus,
) {
    event.fire(text);
    if focus != openapp_widget::SubmitFocus::Keep {
        if let Some(caret) = caret {
            caret.collapse_selection();
        }
        ctx.damage_selection();
    }
    ctx.apply_submit_focus(focus);
}

#[cfg(test)]
#[path = "caret_edit/history_tests.rs"]
mod history_tests;

/// Paint a mounted editor's canonical prepared caret. Inline editors without
/// their own arena identity retain their host's direct preparation path.
pub(crate) fn paint_published_caret(
    ctx: &mut openapp_widget::PaintCtx<'_>,
    editor: Option<openapp_geo::WidgetId>,
    bounds: Rect<Committed>,
    color: openapp_paint::Color,
) -> bool {
    if editor != Some(ctx.widget_id()) {
        return false;
    }
    let Some(rect) = ctx
        .arena
        .caret_view_for(ctx.widget_id(), |view| view.local_rect())
    else {
        return false;
    };
    if let Some(rect) = rect {
        // The registry supplies owner-local geometry. Add the committed owner
        // origin exactly once before passing the rectangle to the painter.
        let rect: Rect<Local> = rect;
        let rect = Rect::<Committed>::new(
            bounds.origin.x + rect.origin.x,
            bounds.origin.y + rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        ctx.painter
            .fill_rect(rect, &openapp_paint::Paint::Solid(color));
    }
    true
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_nav_platform_for_test() {
    NAV_PLATFORM_OVERRIDE.with(|c| c.set(None));
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widgets::editor::caret_edit::platform",
        Affinity::OwnerThread,
        &["openapp_widgets::editor::caret_edit::NAV_PLATFORM_OVERRIDE"],
        reset_nav_platform_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_navigation_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        NAV_PLATFORM_OVERRIDE.with(|c| c.set(Some(Platform::current())));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_widgets::editor::caret_edit::platform"])
            .unwrap();
        assert_eq!(NAV_PLATFORM_OVERRIDE.with(|c| c.get()), None);
    });
}
