//! IME composition state machine.
//!
//! Each runtime owns one [`ImeStateMachine`] for its focused IME-aware widget
//! and feeds it the IME events the platform emits — `UiEvent::ImeComposition`
//! (preedit updates) and `UiEvent::ImeCommit` (commit text), plus an
//! out-of-band "disabled" signal when focus leaves an editable widget or the
//! OS IME service stops. The machine returns a typed [`ImeTransition`] the
//! runtime uses to decide whether to repaint the preedit underline/caret and
//! whether to queue a post-layout `Window::set_ime_cursor_area` call so the
//! macOS / Windows IME candidate window appears at the caret rather than at
//! the screen origin.
//!
//! The state machine is **two-state**:
//! [`ImeState::Idle`] and [`ImeState::Composing`]. "Disabled" is a
//! *transition* (focus loss → return to `Idle`), not a third state. This
//! matches the OS reality — there is no "IME muted but the widget remembers
//! a preedit" mode.
//!
//! **winit owns each host's native text-input-client plumbing**; this module
//! deliberately does not bind to a platform's input-client protocol. The
//! state machine is pure-Rust + std, no `unsafe`, no foreign types in any
//! signature.
//!
//! ## The candidate window follows the caret
//!
//! [`crate::WindowHandle::set_ime_cursor_area`] tells the OS where the caret
//! is, so the IME candidate window appears beside it rather than at the
//! screen origin. The text editors call it after layout, from the caret rect.

#![deny(unsafe_code)]

use crate::event::UiEvent;

/// Hard cap on the byte length of an incoming IME composition (pre-edit)
/// string (IME input is a bounded input).
///
/// Exactly 1 MiB (`1_048_576` bytes). A pre-edit string longer than this is
/// **truncated** to the nearest UTF-8 character boundary ≤ this cap (never an
/// error return, never a split codepoint), a warning is logged, and a
/// [`UiEvent::ImeCompositionTruncated`] event is surfaced. This bounds the
/// memory a hostile or buggy IME backend can drive the runtime to allocate
/// for a single composition.
pub const MAX_IME_COMPOSITION_BYTES: usize = 1_048_576;

/// Truncate `text` to the longest prefix whose byte length is `<= max` and
/// that ends on a UTF-8 character boundary.
///
/// Returns the byte length of that prefix (always `<= max`, always a valid
/// UTF-8 length, i.e. `text.is_char_boundary(returned_len)` is true). A
/// multi-byte codepoint straddling `max` is dropped *whole* — the prefix is
/// cut back to the boundary at or before `max`, never inside a codepoint.
///
/// If `text.len() <= max`, returns `text.len()` unchanged.
pub(crate) fn char_boundary_truncate_len(text: &str, max: usize) -> usize {
    if text.len() <= max {
        return text.len();
    }
    // Walk back from `max` to the nearest char boundary. `max` itself may
    // land inside a multi-byte codepoint; `is_char_boundary` is true at 0
    // and at `text.len()`, so this loop always terminates at a valid index
    // (worst case 0).
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// IME composition state.
///
/// Two variants only — "Disabled" is a transition (returning the machine to
/// [`ImeState::Idle`]), not a third state. See module docs.
///
/// **Cursor range invariants** (`Composing { cursor_range, .. }`):
///
/// - Both `cursor_range.0` and `cursor_range.1` are byte indices into
///   `preedit_text`, **not** char or grapheme indices. Multi-byte UTF-8
///   (Japanese hiragana → 3 bytes per char; combining marks → variable)
///   means a "logical caret after the second hiragana" is byte 6, not
///   char 2.
/// - `cursor_range.0 <= cursor_range.1`.
/// - Both are `<= preedit_text.len()`.
/// - Both fall on UTF-8 character boundaries (`text.is_char_boundary(b)`
///   is true). [`ImeStateMachine::on_preedit`] repairs incoming ranges
///   through [`NormalizedPreedit`], including direct runtime input that
///   bypasses the native backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeState {
    /// Not currently composing. The machine starts here and returns here
    /// on commit / disable / empty-preedit.
    Idle,
    /// Composition in progress. `preedit_text` is the in-flight string the
    /// IME is showing the user (typically rendered with a dotted
    /// underline); `cursor_range` is the IME's caret / selection within
    /// that string in **bytes**.
    Composing {
        /// In-flight preedit string. Empty preedit transitions back to
        /// [`ImeState::Idle`] (see [`ImeStateMachine::on_preedit`]).
        preedit_text: String,
        /// Byte-range caret inside `preedit_text`. `(start, end)` with
        /// `start <= end <= preedit_text.len()`; both must fall on
        /// `is_char_boundary`.
        cursor_range: (usize, usize),
    },
}

impl Default for ImeState {
    /// Default state is [`ImeState::Idle`] — the machine starts here and
    /// returns here on commit / disable / empty-preedit.
    fn default() -> Self {
        ImeState::Idle
    }
}

/// A bounded UTF-8 preedit with an optional native cursor range.
/// Construct through `new`; callers cannot invalidate its boundary invariants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NormalizedPreedit<'a> {
    text: &'a str,
    cursor: Option<(usize, usize)>,
    truncation: Option<(usize, usize)>,
}
impl<'a> NormalizedPreedit<'a> {
    /// Cap text and repair cursor endpoints without allocating or logging.
    pub fn new(text: &'a str, cursor: Option<(usize, usize)>) -> Self {
        let len = char_boundary_truncate_len(text, MAX_IME_COMPOSITION_BYTES.min(text.len()));
        let truncation = (len != text.len()).then_some((text.len(), len));
        let text = &text[..len];
        let cursor = cursor.map(|(start, end)| {
            let end = char_boundary_truncate_len(text, end.min(text.len()));
            let start = char_boundary_truncate_len(text, start.min(end));
            (start, end)
        });
        Self {
            text,
            cursor,
            truncation,
        }
    }
    /// Accepted preedit text.
    pub fn text(self) -> &'a str {
        self.text
    }
    /// Native cursor range; None remains distinct from a supplied cursor.
    pub fn cursor(self) -> Option<(usize, usize)> {
        self.cursor
    }
    /// Concrete range for the state machine, defaulting to the end of preedit.
    pub fn cursor_range(self) -> (usize, usize) {
        self.cursor.unwrap_or((self.text.len(), self.text.len()))
    }
    /// The active caret is the end of the normalized native range.
    pub fn caret_byte(self) -> usize {
        self.cursor_range().1
    }
    /// Original and accepted byte lengths, present only when text was capped.
    pub fn truncation(self) -> Option<(usize, usize)> {
        self.truncation
    }
}

/// Transition output from the state machine. The runtime uses this to
/// decide whether to repaint and/or to queue a post-layout
/// `Window::set_ime_cursor_area` call.
///
/// `Commit { text }` carries the **canonical commit text** — the model
/// receives exactly this string. The preedit text is *not* committed
/// implicitly: IMEs frequently commit a *replacement* of the preedit (e.g.,
/// the user typed romaji `"konnichiwa"`, the preedit shows
/// `"konnichiwa"`, the commit text is `"こんにちは"`), so callers MUST use
/// the `text` field rather than reading the prior preedit.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImeTransition {
    /// State entered [`ImeState::Composing`] or the preedit text / cursor
    /// changed inside an existing `Composing` state. The runtime should
    /// repaint the preedit decoration and queue a post-layout
    /// `set_ime_cursor_area` call (the caret may have moved).
    PreeditChanged,
    /// Composition committed `text`; state is now [`ImeState::Idle`]. The
    /// runtime appends `text` to the focused widget's text model and
    /// repaints. The preedit string the IME was showing is dropped.
    Commit {
        /// The string to insert into the model. Distinct from any prior
        /// preedit text — see the type-level docs.
        text: String,
    },
    /// IME disabled (focus left an editable widget, OS IME service
    /// stopped, or the IME emitted an empty preedit while we were
    /// composing). State is now [`ImeState::Idle`]. The runtime clears
    /// any preedit decoration.
    Disabled,
    /// No effective change — typically an idempotent re-feed of the same
    /// preedit, or `on_disabled` while already idle. The runtime can
    /// skip the repaint.
    NoChange,
    /// **The event belongs to a composition the FRAMEWORK already ended.**
    ///
    /// [`ImeStateMachine::end_composition`] ends a live composition from the
    /// framework side (an ordinary edit landed in it — see that method), and
    /// the platform may still deliver the trailing event for it: macOS sends
    /// the `ImeCommit` for the preedit we just committed ourselves. Applying
    /// it would insert the same text twice, and it is otherwise
    /// indistinguishable from a legitimate direct commit (an emoji picker
    /// commits with no preedit at all). The machine therefore remembers that
    /// it ended a composition locally and answers the NEXT commit with this —
    /// the runtime must apply nothing and leave the model alone.
    Superseded,
}

/// Owns and transitions the [`ImeState`].
///
/// One instance per focusable IME-aware widget; typically held by the
/// framework's focus manager and reset across focus transitions. The
/// machine is `!Send` only by virtue of holding `String` data — there is
/// no thread-affinity contract, but in practice the runtime drives it on
/// the main thread (the same thread winit's event loop runs on).
///
/// ## Transition rules
///
/// | Current state | Method | New state | Transition |
/// |---|---|---|---|
/// | `Idle` | `on_preedit("", _)` | `Idle` | `NoChange` |
/// | `Idle` | `on_preedit(t, _)` (t non-empty) | `Composing { t, .. }` | `PreeditChanged` |
/// | `Composing { ≠ }` | `on_preedit(t, c)` | `Composing { t, c }` | `PreeditChanged` |
/// | `Composing { = }` | `on_preedit(t, c)` | `Composing { t, c }` | `NoChange` |
/// | `Composing` | `on_preedit("", _)` | `Idle` | `Disabled` |
/// | `Idle` | `on_commit("")` | `Idle` | `NoChange` |
/// | any | `on_commit(t)` (t non-empty) | `Idle` | `Commit { t }` |
/// | `Composing` | `end_composition()` | `Idle` | (returns the preedit) |
/// | after `end_composition` | `on_commit(_)` | `Idle` | `Superseded` |
/// | `Idle` | `on_disabled()` | `Idle` | `NoChange` |
/// | `Composing` | `on_disabled()` | `Idle` | `Disabled` |
/// | any | `reset()` | `Idle` | (no return value) |
#[derive(Clone, Debug, Default)]
pub struct ImeStateMachine {
    state: ImeState,
    /// `true` between [`ImeStateMachine::end_composition`] and the next
    /// composition-family event: the framework ended a composition the
    /// PLATFORM may still think is live, so exactly one trailing commit for
    /// it is expected and must be discarded
    /// ([`ImeTransition::Superseded`]). Cleared by that commit, by any
    /// preedit (the platform moved on to a new composition, or reset), and by
    /// `on_disabled` / `reset`.
    ended_locally: bool,
    /// `Some((original_len, truncated_len))` when the most recent
    /// [`on_preedit`](ImeStateMachine::on_preedit) call truncated an
    /// over-cap composition string; cleared (drained) by
    /// [`take_truncation_event`](ImeStateMachine::take_truncation_event).
    /// `None` when the last preedit was within the cap.
    last_truncation: Option<(usize, usize)>,
}

impl ImeStateMachine {
    /// Construct a new machine in [`ImeState::Idle`].
    pub fn new() -> Self {
        Self {
            state: ImeState::Idle,
            ended_locally: false,
            last_truncation: None,
        }
    }

    /// Drain the pending [`UiEvent::ImeCompositionTruncated`] event, if the
    /// most recent [`on_preedit`](ImeStateMachine::on_preedit) call truncated
    /// an over-cap composition string.
    ///
    /// The runtime calls this immediately after `on_preedit` to surface the
    /// breach to the dispatch pipeline. Returns `None` when the last preedit
    /// was within [`MAX_IME_COMPOSITION_BYTES`]. Draining clears the pending
    /// state, so a second call returns `None` until the next truncation.
    pub fn take_truncation_event(&mut self) -> Option<UiEvent> {
        self.last_truncation
            .take()
            .map(
                |(original_len, truncated_len)| UiEvent::ImeCompositionTruncated {
                    original_len,
                    truncated_len,
                },
            )
    }

    /// Read-only view of the current state. Callers wanting to render the
    /// preedit decoration match on `Composing { preedit_text, cursor_range }`.
    pub fn state(&self) -> &ImeState {
        &self.state
    }

    /// Whether a locally ended session is awaiting a possible trailing commit.
    /// Runtime must drain that commit even after focus leaves text input;
    /// otherwise a later identity-less direct commit would be discarded instead.
    pub fn has_superseded_composition(&self) -> bool {
        self.ended_locally
    }

    /// Feed a preedit update.
    ///
    /// `cursor` is `(start_byte, end_byte)` into `text`. `None` means "the
    /// IME chose not to surface a caret" and the machine substitutes
    /// `(text.len(), text.len())` (caret at end of preedit).
    ///
    /// An empty `text` transitions back to [`ImeState::Idle`] —
    /// "candidates cleared" is the OS's signal that composition ended
    /// without a commit (e.g., user pressed Escape inside the candidate
    /// window). Returns [`ImeTransition::Disabled`] if the prior state
    /// was [`ImeState::Composing`], else [`ImeTransition::NoChange`].
    ///
    /// Otherwise, if the new `Composing { preedit_text, cursor_range }`
    /// equals the current state, returns [`ImeTransition::NoChange`].
    /// If anything differs (text or cursor), the machine transitions and
    /// returns [`ImeTransition::PreeditChanged`].
    ///
    /// On `debug_assertions`, panics if `cursor` is out of range or does
    /// not fall on UTF-8 character boundaries — this catches integration
    /// bugs in the platform translation layer rather than silently
    /// producing malformed state. Production builds skip the check (the
    /// IME backend is the source of truth).
    pub fn on_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> ImeTransition {
        // Each call reflects only its own truncation outcome; clear any
        // stale pending event up front so `take_truncation_event` cannot
        // observe a breach from a prior call.
        self.last_truncation = None;
        // A preedit means the platform has moved ON from the composition
        // `end_composition` ended — it is starting a new one, or resetting.
        // Either way the trailing-commit guard no longer applies.
        self.ended_locally = false;

        if text.is_empty() {
            // Empty preedit means "candidates cleared." Transition to Idle.
            let was_composing = matches!(self.state, ImeState::Composing { .. });
            self.state = ImeState::Idle;
            return if was_composing {
                ImeTransition::Disabled
            } else {
                ImeTransition::NoChange
            };
        }

        // SECURITY.md §2.2 Boundary 1 + §4.1: bound the composition string at
        // a 1 MB hard cap. A hostile/buggy IME backend cannot drive unbounded
        // allocation. On breach, truncate to the nearest UTF-8 char boundary
        // ≤ cap (never split a codepoint), log a warning, and record the
        // breach so the runtime can surface `UiEvent::ImeCompositionTruncated`
        // via `take_truncation_event`. This is *not* an error return — the
        // composition continues with the truncated text.
        let normalized = NormalizedPreedit::new(text, cursor);
        self.last_truncation = normalized.truncation();
        if let Some((original, accepted)) = self.last_truncation {
            log::warn!("IME preedit capped from {original} to {accepted} UTF-8 bytes");
        }
        let text = normalized.text();
        let new_cursor = normalized.cursor_range();

        let new_state = ImeState::Composing {
            preedit_text: text.to_owned(),
            cursor_range: new_cursor,
        };

        if self.state == new_state {
            return ImeTransition::NoChange;
        }

        self.state = new_state;
        ImeTransition::PreeditChanged
    }

    /// Feed a commit. State unconditionally transitions to
    /// [`ImeState::Idle`]; any in-flight preedit is dropped.
    ///
    /// Returns [`ImeTransition::Commit`] with the supplied `text` if
    /// non-empty, else [`ImeTransition::NoChange`] (the OS occasionally
    /// emits empty commits — e.g., a Cmd+key combo cancels composition
    /// with nothing to insert).
    pub fn on_commit(&mut self, text: &str) -> ImeTransition {
        // The trailing commit for a composition `end_composition` already
        // ended. One, and only one: the flag is consumed here.
        if std::mem::take(&mut self.ended_locally) {
            self.state = ImeState::Idle;
            return ImeTransition::Superseded;
        }
        self.state = ImeState::Idle;
        if text.is_empty() {
            return ImeTransition::NoChange;
        }
        ImeTransition::Commit {
            text: text.to_owned(),
        }
    }

    /// Feed a "disabled" notification — focus left an editable widget or
    /// the OS IME service stopped. State unconditionally transitions to
    /// [`ImeState::Idle`].
    ///
    /// Returns [`ImeTransition::Disabled`] if the prior state was
    /// [`ImeState::Composing`] (the runtime must clear the preedit
    /// decoration), else [`ImeTransition::NoChange`].
    pub fn on_disabled(&mut self) -> ImeTransition {
        self.ended_locally = false;
        let was_composing = matches!(self.state, ImeState::Composing { .. });
        self.state = ImeState::Idle;
        if was_composing {
            ImeTransition::Disabled
        } else {
            ImeTransition::NoChange
        }
    }

    /// Reset to [`ImeState::Idle`] unconditionally. Used by the runtime
    /// on widget destruction; returns no transition because the caller
    /// has discarded the widget and will not be repainting.
    pub fn reset(&mut self) {
        self.state = ImeState::Idle;
        self.ended_locally = false;
        self.last_truncation = None;
    }

    /// **End a live composition from the FRAMEWORK side, keeping its text.**
    ///
    /// An ordinary edit — a typed character, a deletion, a caret move — that
    /// reaches a composing target must not leave the composition marked: the
    /// marked range then describes a caret that has moved on, and the
    /// platform's trailing commit replaces that range and drags the caret
    /// back behind everything typed since (openapp-65's "FIX" + composed "Y"
    /// → "FYIX"). The composition ends FIRST, and — AppKit's convention —
    /// it ends by keeping what the user already saw, never by discarding it.
    ///
    /// Returns the preedit text the caller must commit in place (the model
    /// already holds it as marked text, so committing it is clearing the
    /// marker and placing the caret after it), or `None` when nothing was
    /// composing.
    ///
    /// The caller must also tell the PLATFORM the composition is over. Until
    /// it does — and on any platform where it cannot — the platform keeps
    /// delivering for the composition it still believes in; the machine
    /// therefore answers the next commit with [`ImeTransition::Superseded`]
    /// so the same text cannot land twice.
    pub fn end_composition(&mut self) -> Option<String> {
        let ImeState::Composing { preedit_text, .. } = std::mem::take(&mut self.state) else {
            return None;
        };
        self.ended_locally = true;
        Some(preedit_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises the
    /// canonical Japanese-hiragana flow plus the `Disabled`-while-Idle vs
    /// `Disabled`-while-Composing distinction and the
    /// empty-preedit-while-Composing edge case.
    #[test]
    fn ime_preedit_then_commit_returns_clean_state() {
        let mut sm = ImeStateMachine::new();
        assert_eq!(sm.state(), &ImeState::Idle);

        // Start composing Japanese hiragana "こ" (3 bytes UTF-8).
        let t1 = sm.on_preedit("こ", Some((3, 3)));
        assert_eq!(t1, ImeTransition::PreeditChanged);
        match sm.state() {
            ImeState::Composing {
                preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, "こ");
                assert_eq!(*cursor_range, (3, 3));
            }
            _ => panic!("expected Composing after first preedit"),
        }

        // Continue composing — "こん" (6 bytes).
        let t2 = sm.on_preedit("こん", Some((6, 6)));
        assert_eq!(t2, ImeTransition::PreeditChanged);

        // Same preedit fed again — NoChange (idempotency).
        let t3 = sm.on_preedit("こん", Some((6, 6)));
        assert_eq!(t3, ImeTransition::NoChange);

        // Cursor-only change — PreeditChanged (caret moves; render must update).
        let t4 = sm.on_preedit("こん", Some((3, 3)));
        assert_eq!(t4, ImeTransition::PreeditChanged);

        // Commit the full word "こんにちは" (15 bytes).
        let t5 = sm.on_commit("こんにちは");
        match t5 {
            ImeTransition::Commit { ref text } => assert_eq!(text, "こんにちは"),
            _ => panic!("expected Commit transition; got {:?}", t5),
        }
        assert_eq!(
            sm.state(),
            &ImeState::Idle,
            "Commit must return state to Idle"
        );

        // Disabled when already idle — NoChange.
        let t6 = sm.on_disabled();
        assert_eq!(t6, ImeTransition::NoChange);

        // Re-open composition then disable mid-flight.
        let _ = sm.on_preedit("a", Some((1, 1)));
        let t7 = sm.on_disabled();
        assert_eq!(t7, ImeTransition::Disabled);
        assert_eq!(sm.state(), &ImeState::Idle);

        // Empty preedit while composing means "candidates cleared" → Disabled.
        let _ = sm.on_preedit("ab", Some((2, 2)));
        let t8 = sm.on_preedit("", None);
        assert_eq!(t8, ImeTransition::Disabled);
        assert_eq!(sm.state(), &ImeState::Idle);

        // Final assertion: state is Idle at the end of the documented flow.
        let _ = sm.on_preedit("こ", Some((3, 3)));
        let _ = sm.on_preedit("こん", Some((6, 6)));
        let _ = sm.on_commit("こんにちは");
        let _ = sm.on_disabled();
        assert_eq!(sm.state(), &ImeState::Idle);
    }

    #[test]
    fn default_is_idle() {
        let sm = ImeStateMachine::default();
        assert_eq!(sm.state(), &ImeState::Idle);
        assert_eq!(ImeState::default(), ImeState::Idle);
    }

    #[test]
    fn cursor_defaults_to_end_when_none() {
        // `on_preedit` with `cursor: None` must treat the caret as "after
        // the entire preedit" — `(text.len(), text.len())`. "あ" is 3
        // bytes UTF-8, so cursor must be (3, 3).
        let mut sm = ImeStateMachine::new();
        let t = sm.on_preedit("あ", None);
        assert_eq!(t, ImeTransition::PreeditChanged);
        match sm.state() {
            ImeState::Composing {
                preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, "あ");
                assert_eq!(*cursor_range, (3, 3), "cursor=None → end of preedit");
            }
            _ => panic!("expected Composing"),
        }
    }

    #[test]
    fn empty_commit_is_no_change() {
        // The OS occasionally emits empty commits when a Cmd+key combo
        // cancels composition — the state must still return to Idle but
        // the runtime has nothing to insert into the model.
        let mut sm = ImeStateMachine::new();
        let _ = sm.on_preedit("a", Some((1, 1)));
        let t = sm.on_commit("");
        assert_eq!(t, ImeTransition::NoChange);
        assert_eq!(sm.state(), &ImeState::Idle);
    }

    #[test]
    fn reset_clears_composing_state() {
        let mut sm = ImeStateMachine::new();
        let _ = sm.on_preedit("こ", Some((3, 3)));
        assert!(matches!(sm.state(), ImeState::Composing { .. }));
        sm.reset();
        assert_eq!(sm.state(), &ImeState::Idle);
        // Reset is idempotent.
        sm.reset();
        assert_eq!(sm.state(), &ImeState::Idle);
    }

    /// Regression (SA-IME-snap, openapp-platform audit Rank 2): an
    /// *in-range* but mid-codepoint preedit cursor must be snapped to a
    /// UTF-8 char boundary. winit/macOS report the caret as a byte offset
    /// into the preedit; a CJK composition can land that offset *inside* a
    /// multi-byte codepoint (e.g. byte 1 of the 3-byte "あ"). Before the
    /// fix the clamp only handled `cursor > text.len()`, so `(1, 1)` on
    /// "あ" survived to `debug_assert!(text.is_char_boundary(..))` and
    /// panicked in debug / stored a malformed `Composing { cursor_range }`
    /// (a non-boundary byte index) in release — corrupting every downstream
    /// preedit-render / commit path that slices on the range. This pins the
    /// totality contract: for ANY in-range cursor both endpoints land on a
    /// char boundary, `c0 <= c1 <= len`, and `on_preedit` never panics.
    #[test]
    fn preedit_in_range_mid_codepoint_cursor_snaps_to_char_boundary() {
        // Each case: (preedit, raw cursor) → the expected snapped range.
        // "あ" = 3 bytes (boundaries 0,3); "あい" = 6 bytes (0,3,6).
        type Case = (&'static str, (usize, usize), (usize, usize));
        let cases: &[Case] = &[
            ("あ", (1, 1), (0, 0)),   // mid first codepoint → start
            ("あ", (2, 2), (0, 0)),   // still mid first codepoint
            ("あ", (1, 3), (0, 3)),   // start mid-codepoint, end on boundary
            ("あい", (1, 3), (0, 3)), // start snaps back, end already aligned
            ("あい", (4, 5), (3, 3)), // both mid second codepoint → boundary 3
            ("あい", (3, 4), (3, 3)), // start aligned, end mid → 3
        ];
        for &(text, raw, expected) in cases {
            let mut sm = ImeStateMachine::new();
            // Must not panic in debug (the is_char_boundary debug_asserts in
            // `on_preedit` are the live tripwire for this regression).
            let t = sm.on_preedit(text, Some(raw));
            assert_eq!(t, ImeTransition::PreeditChanged, "{text:?} {raw:?}");
            match sm.state() {
                ImeState::Composing {
                    preedit_text,
                    cursor_range,
                } => {
                    assert_eq!(preedit_text, text);
                    assert_eq!(
                        *cursor_range, expected,
                        "{text:?} cursor {raw:?} must snap to {expected:?}, got {cursor_range:?}",
                    );
                    let (c0, c1) = *cursor_range;
                    assert!(c0 <= c1 && c1 <= text.len(), "ordered + in-bounds");
                    assert!(
                        text.is_char_boundary(c0) && text.is_char_boundary(c1),
                        "both endpoints must land on UTF-8 char boundaries",
                    );
                }
                other => panic!("expected Composing, got {other:?}"),
            }
        }
    }
}

#[cfg(test)]
mod normalization_tests {
    use super::*;
    #[test]
    fn normalization_is_idempotent_and_keeps_absent_cursor_distinct() {
        for text in ["", "é🙂x", "a\nb"] {
            for cursor in [
                None,
                Some((1, 4)),
                Some((usize::MAX, 2)),
                Some((0, usize::MAX)),
            ] {
                let a = NormalizedPreedit::new(text, cursor);
                let b = NormalizedPreedit::new(a.text(), a.cursor());
                assert_eq!(a, b);
                assert_eq!(a.cursor().is_none(), cursor.is_none());
                assert!(text.is_char_boundary(a.caret_byte()));
            }
        }
        let text = "🙂".repeat(MAX_IME_COMPOSITION_BYTES / 4 + 1);
        let a = NormalizedPreedit::new(&text, Some((usize::MAX, usize::MAX)));
        assert_eq!(a.text().len(), MAX_IME_COMPOSITION_BYTES);
        assert_eq!(
            a.truncation(),
            Some((text.len(), MAX_IME_COMPOSITION_BYTES))
        );
        assert_eq!(
            NormalizedPreedit::new(a.text(), a.cursor()).truncation(),
            None
        );
    }
}
