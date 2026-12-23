//! winit → [`UiEvent`] translation. **`pub(crate)` only** — this module
//! is internal infrastructure. No foreign types appear in public
//! signatures: `winit::event::WindowEvent` never escapes
//! `openapp-platform`'s public API.
//!
//! ## Exhaustive match — version-bump safety
//!
//! [`translate`] matches every `winit::event::WindowEvent` variant
//! explicitly. There is no fall-through `_ =>` arm. When winit ships a
//! new variant, the match becomes a compile error and the maker is
//! forced to extend the translation. An acceptance test greps for
//! the absence of `_ =>`; the structural
//! grep is the belt-and-braces enforcement on top of the compiler-level
//! one.
//!
//! ## Shared modifier state
//!
//! winit reports `ModifiersChanged` separately from press / release
//! events. The runtime keeps a [`ModifierCell`] updated on every
//! `ModifiersChanged` and threads the latest snapshot into every event
//! that carries a `Modifiers` field. `Modifiers::ACCELERATOR` is set
//! alongside the concrete bit: `cmd` on macOS, `ctrl` on every other
//! platform.
//!
//! ## File-drop coalescing
//!
//! winit delivers ONE `HoveredFile(path)` / `DroppedFile(path)` per file in
//! a multi-file drag; OpenApp's [`UiEvent::FileHovered`] / [`UiEvent::FileDrop`]
//! variants carry the whole batch (`Vec<PathBuf>`) plus a position.
//! The translator buffers pending paths in a [`PendingDrops`] cell; the
//! batch is flushed as ONE combined event at the end of the winit event
//! burst by `OpenAppHandler::about_to_wait` (the deterministic flush point —
//! on macOS AppKit suppresses `mouseMoved` during a drag session and winit's
//! `NSDraggingDestination` impl emits NO `CursorMoved` alongside the drag
//! callbacks, so waiting for a cursor move would starve hover feedback and
//! delay the drop until the next post-drop mouse move). That handler flush is
//! the ONLY drain: `translate` itself never drains on `CursorMoved` — it is
//! called per-window, so draining there would let a queued mouse move over a
//! SIBLING window steal the batch and misroute the drop (certification-panel
//! blocker #1). `CursorMoved` only refreshes `last_pos`, improving the flush
//! position when a post-drop move lands in the same burst.
//! `HoveredFileCancelled` clears a pending (unflushed) hover batch silently —
//! the cancel is swallowed because the app never saw the matching
//! `FileHovered`; once the batch HAS been flushed, the cancel surfaces.

#![deny(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use openapp_geo::Point;

use crate::event::{Key, Modifiers, MouseButton, ScrollPhase, UiEvent};
use crate::window::WindowId;

/// Shared modifier-state cell. The runtime owns one per active event
/// loop and updates it on every `WindowEvent::ModifiersChanged`. Every
/// [`translate`] call reads the current snapshot via
/// [`ModifierCell::current`].
pub(crate) struct ModifierCell {
    inner: RefCell<Modifiers>,
}

impl ModifierCell {
    pub(crate) fn new() -> Self {
        Self {
            inner: RefCell::new(Modifiers::NONE),
        }
    }

    pub(crate) fn current(&self) -> Modifiers {
        *self.inner.borrow()
    }

    /// Update the cell from a winit `ModifiersChanged` payload.
    pub(crate) fn update(&self, m: winit::event::Modifiers) {
        *self.inner.borrow_mut() = translate_modifiers(m.state());
    }
}

/// Pending file-drop state. winit delivers one `HoveredFile` / `DroppedFile`
/// per file with NO interleaved `CursorMoved` (macOS suppresses mouse moves
/// during a drag session); we coalesce the batch and the handler flushes it
/// at the end of the event burst (`OpenAppHandler::flush_pending_drops`,
/// called from `about_to_wait`). That handler flush is the SOLE drain — see
/// the module rustdoc for why `translate` must never drain on `CursorMoved`.
pub(crate) struct PendingDrops {
    inner: RefCell<PendingInner>,
}

#[derive(Default)]
struct PendingInner {
    /// Paths the user is hovering. Cleared on `HoveredFileCancelled` or
    /// when the handler's burst-boundary flush emits them as ONE
    /// `FileHovered` event.
    hovering: Vec<PathBuf>,
    /// Paths the user dropped. Cleared when the handler's burst-boundary
    /// flush emits them as ONE `FileDrop` event.
    dropped: Vec<PathBuf>,
    /// Most-recent cursor position, used as the `pos` for the flushed
    /// hover/drop events. NOTE (honest semantics): during
    /// a real macOS drag no `CursorMoved` arrives, so at flush time this is
    /// the last PRE-DRAG cursor position — or `Point::default()` (0,0) if
    /// the pointer never moved over the window before the drag. Accurate
    /// drop-point sampling needs AppKit FFI (winit drops `draggingLocation`)
    /// and is a spec'd follow-up.
    last_pos: Point,
}

impl PendingDrops {
    pub(crate) fn new() -> Self {
        Self {
            inner: RefCell::new(PendingInner::default()),
        }
    }

    /// Buffer a hovering path. Returns nothing — the batch is emitted by
    /// the handler's burst-boundary flush.
    fn push_hover(&self, path: PathBuf) {
        self.inner.borrow_mut().hovering.push(path);
    }

    /// Buffer a dropped path. Returns nothing — the batch is emitted by
    /// the handler's burst-boundary flush.
    fn push_drop(&self, path: PathBuf) {
        self.inner.borrow_mut().dropped.push(path);
    }

    /// Drain pending hover paths into a [`UiEvent::FileHovered`] if any
    /// are buffered.
    pub(crate) fn drain_hover(&self, pos: Point) -> Option<UiEvent> {
        let mut inner = self.inner.borrow_mut();
        if inner.hovering.is_empty() {
            None
        } else {
            let paths = std::mem::take(&mut inner.hovering);
            Some(UiEvent::FileHovered { paths, pos })
        }
    }

    /// Drain pending dropped paths into a [`UiEvent::FileDrop`].
    pub(crate) fn drain_drop(&self, pos: Point) -> Option<UiEvent> {
        let mut inner = self.inner.borrow_mut();
        if inner.dropped.is_empty() {
            None
        } else {
            let paths = std::mem::take(&mut inner.dropped);
            Some(UiEvent::FileDrop { paths, pos })
        }
    }

    /// Update the cached cursor position. winit emits `CursorMoved`
    /// frequently; the cached position is used as a fallback when
    /// `HoveredFile` / `DroppedFile` arrive without a tightly-paired
    /// move.
    fn update_pos(&self, pos: Point) {
        self.inner.borrow_mut().last_pos = pos;
    }

    pub(crate) fn last_pos(&self) -> Point {
        self.inner.borrow().last_pos
    }

    /// Clear hovering paths without emitting an event (used by
    /// `HoveredFileCancelled`). Returns `true` if paths were pending —
    /// i.e. the hover batch was never flushed, so the app never saw a
    /// `FileHovered` and the matching cancel must be swallowed (a
    /// `FileHoveredCancelled` without a preceding `FileHovered` would be
    /// a dangling cancel; certification-panel advisory).
    fn clear_hover(&self) -> bool {
        let mut inner = self.inner.borrow_mut();
        let had_pending = !inner.hovering.is_empty();
        inner.hovering.clear();
        had_pending
    }

    /// Clear dropped paths without emitting (cancel hygiene). AppKit's
    /// callback ordering makes cancel-after-drop unproducible (a session
    /// ends in EITHER `performDragOperation` or `draggingExited`), but if a
    /// stale dropped batch ever survived a cancel it would silently merge
    /// into the NEXT drag's flush — clear structurally rather than depend on
    /// the OS ordering (re-certification follow-up).
    fn clear_dropped(&self) {
        self.inner.borrow_mut().dropped.clear();
    }
}

/// Per-window cache of the last-known logical cursor position.
///
/// **Bug #12 fix (CROSS-WINDOW-POS).** winit reports `MouseInput` /
/// `MouseWheel` / `PinchGesture` / `RotationGesture` with NO position
/// payload, so [`translate`] must stamp them with the most recent cursor
/// position. Before this cache that position came from
/// [`PendingDrops::last_pos`] — a SINGLE instance shared across every
/// window, updated only by `CursorMoved`. A first-touch press on window B
/// (with no fresh `CursorMoved` for B since the pointer last moved over a
/// SIBLING window A) therefore stamped B's click at A's cursor position
/// (or `(0,0)` if no window had ever seen a move). [`PendingDrops::last_pos`]
/// stays the drag-flush position (correctly keyed by `drag_target_window`),
/// but the click / scroll / gesture stamping now reads THIS window's own
/// cached position from here.
///
/// Per-window native observations. Unknown positions are never spatial events.
pub(crate) struct CursorPosCache {
    inner: RefCell<HashMap<WindowId, crate::PointerFacts>>,
    // Event coordinates and physical hover sampling have different provenance.
    // Targeted native input can arrive without moving the hardware pointer.
    event_positions: RefCell<HashMap<WindowId, Point>>,
    #[cfg(target_os = "linux")]
    touches: RefCell<HashMap<WindowId, TouchPointer>>,
}
impl CursorPosCache {
    pub(crate) fn new() -> Self {
        Self {
            inner: RefCell::new(HashMap::new()),
            event_positions: RefCell::new(HashMap::new()),
            #[cfg(target_os = "linux")]
            touches: RefCell::new(HashMap::new()),
        }
    }
    fn set(&self, window: WindowId, pos: Point) {
        if !pos.x.is_finite() || !pos.y.is_finite() {
            self.invalidate(window);
            return;
        }
        self.event_positions.borrow_mut().insert(window, pos);
        self.observe(
            window,
            crate::PointerFacts {
                position: Some(pos),
                present: true,
                authority: true,
                gesture_authority: false,
                generation: 0,
            },
        );
    }
    fn prime(&self, window: WindowId) {
        self.event_positions.borrow_mut().remove(&window);
        self.observe(
            window,
            crate::PointerFacts {
                present: true,
                authority: true,
                ..Default::default()
            },
        );
    }
    pub(crate) fn invalidate(&self, window: WindowId) {
        self.event_positions.borrow_mut().remove(&window);
        self.observe(window, crate::PointerFacts::default());
    }
    pub(crate) fn observe(&self, window: WindowId, mut facts: crate::PointerFacts) {
        let mut map = self.inner.borrow_mut();
        let previous = map.entry(window).or_default();
        facts.generation = previous.generation.wrapping_add(u64::from(
            previous.authority != facts.authority
                || previous.present != facts.present
                || previous.gesture_authority != facts.gesture_authority,
        ));
        *previous = facts;
    }
    pub(crate) fn facts(&self, window: WindowId) -> crate::PointerFacts {
        self.inner
            .borrow()
            .get(&window)
            .copied()
            .unwrap_or_default()
    }
    fn get(&self, window: WindowId) -> Option<Point> {
        self.event_positions
            .borrow()
            .get(&window)
            .copied()
            .or_else(|| self.facts(window).position)
    }
    pub(crate) fn is_touch_active(&self, window: WindowId) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.touches
                .borrow()
                .get(&window)
                .is_some_and(|pointer| !pointer.contacts.is_empty())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = window;
            false
        }
    }
    pub(crate) fn forget(&self, window: WindowId) {
        self.inner.borrow_mut().remove(&window);
        self.event_positions.borrow_mut().remove(&window);
        #[cfg(target_os = "linux")]
        self.touches.borrow_mut().remove(&window);
    }
}

// Single contact only. A second contact cancels the press and blocks pointer
// synthesis until every contact lifts, so pinch/multitouch never clicks.
// Enable on Linux, where winit filters XI2 emulated presses. Windows reuse
// requires a separate emulated-mouse witness before enabling this bridge.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct TouchPointer {
    contacts: std::collections::HashSet<u64>,
    active: Option<u64>,
}
#[cfg(target_os = "linux")]
impl TouchPointer {
    fn translate(
        &mut self,
        touch: &winit::event::Touch,
        scale: f32,
        modifiers: Modifiers,
        window: WindowId,
        clicks: &ClickCounter,
    ) -> TranslateOut {
        use winit::event::TouchPhase;
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let pos = Point::new(
            touch.location.x as f32 / scale,
            touch.location.y as f32 / scale,
        );
        if !pos.x.is_finite() || !pos.y.is_finite() {
            if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.contacts.remove(&touch.id);
                if self.active == Some(touch.id) {
                    self.active = None;
                    return TranslateOut::two(UiEvent::PointerCancelled, UiEvent::MouseLeave);
                }
            }
            return TranslateOut::empty();
        }
        match touch.phase {
            TouchPhase::Started => {
                if !self.contacts.insert(touch.id) {
                    return TranslateOut::empty();
                }
                if self.contacts.len() == 1 {
                    self.active = Some(touch.id);
                    TranslateOut::one(mouse_button_event(
                        window,
                        pos,
                        MouseButton::Left,
                        true,
                        modifiers,
                        clicks,
                    ))
                } else if self.active.take().is_some() {
                    // Cancellation never carries a release point or activates a target.
                    TranslateOut::two(UiEvent::PointerCancelled, UiEvent::MouseLeave)
                } else {
                    TranslateOut::empty()
                }
            }
            TouchPhase::Moved if self.active == Some(touch.id) => {
                TranslateOut::one(UiEvent::MouseMove { pos, modifiers })
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.contacts.remove(&touch.id);
                if self.active != Some(touch.id) {
                    return TranslateOut::empty();
                }
                self.active = None;
                if touch.phase == TouchPhase::Cancelled {
                    TranslateOut::two(UiEvent::PointerCancelled, UiEvent::MouseLeave)
                } else {
                    TranslateOut::two(
                        mouse_button_event(
                            window,
                            pos,
                            MouseButton::Left,
                            false,
                            modifiers,
                            clicks,
                        ),
                        UiEvent::MouseLeave,
                    )
                }
            }
            _ => TranslateOut::empty(),
        }
    }
}

/// Multi-click tracker: synthesizes `UiEvent::MouseDown.click_count`
/// (AppKit `NSEvent.clickCount` semantics) from the raw press stream —
/// winit 0.30 reports no native count.
///
/// A press CONTINUES the running count when it repeats the SAME button in
/// the SAME window within [`Self::INTERVAL`] of the previous press and
/// within [`Self::SLOP`] logical pixels of it (Chebyshev box, the
/// AppKit-style hysteresis); otherwise it starts a fresh count at 1. The
/// count saturates rather than cycling — consumers map `2` → word and
/// `>= 3` → line per the native text gestures, so a rapid 4th click keeps
/// behaving like a triple rather than snapping back to a caret place.
///
/// One instance lives beside [`CursorPosCache`] on the app handler; only
/// the `MouseInput`-pressed arm of [`translate`] feeds it. The clock
/// enters ONLY through [`Self::observe_press`] via [`crate::clock::now`] at
/// the translation edge — so under the headless harness the double-click
/// window advances on the harness's synthetic clock (for example:
/// `HeadlessHarness::raw_mouse` two presses `advance(100 ms)` apart mint
/// `click_count 2`, `900 ms` apart mint `1`), while production reads wall
/// time. The deterministic core [`Self::observe_press_at`] takes the
/// timestamp as a parameter (unit-tested with synthetic clocks — no sleeps).
pub(crate) struct ClickCounter {
    last: RefCell<Option<ClickState>>,
}

struct ClickState {
    window: WindowId,
    button: MouseButton,
    pos: Point,
    at: openapp_clock::Instant,
    count: u8,
}

impl ClickCounter {
    /// Presses further apart than this start a fresh count. Matches the
    /// macOS default `NSEvent.doubleClickInterval` (0.5 s) on every host;
    /// the live user preference is not read. This is
    /// the ONE multi-click tracker: widgets read `MouseDown.click_count`
    /// (the `Splitter` seam collapse included — it keeps no private
    /// detector of its own).
    const INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
    /// Presses further apart than this (per axis, logical px) start a
    /// fresh count — the wobble tolerance between the clicks of a
    /// double/triple-click.
    const SLOP: f32 = 4.0;

    pub(crate) fn new() -> Self {
        Self {
            last: RefCell::new(None),
        }
    }

    /// Feed a press at the translation edge; returns the click count to
    /// stamp on the `MouseDown` (`1` = fresh, `2` = double, ...).
    fn observe_press(&self, window: WindowId, button: MouseButton, pos: Point) -> u8 {
        // `clock::now()` (not `Instant::now()`): production reads wall time,
        // but a headless harness that installed a synthetic clock override
        // makes the double-click window advance on the harness clock (hu-06).
        self.observe_press_at(window, button, pos, crate::clock::now())
    }

    /// Deterministic core of [`Self::observe_press`] (timestamp injected).
    fn observe_press_at(
        &self,
        window: WindowId,
        button: MouseButton,
        pos: Point,
        now: openapp_clock::Instant,
    ) -> u8 {
        let mut slot = self.last.borrow_mut();
        let count = match slot.as_ref() {
            Some(prev)
                if prev.window == window
                    && prev.button == button
                    && now.duration_since(prev.at) <= Self::INTERVAL
                    && (pos.x - prev.pos.x).abs() <= Self::SLOP
                    && (pos.y - prev.pos.y).abs() <= Self::SLOP =>
            {
                prev.count.saturating_add(1)
            }
            _ => 1,
        };
        *slot = Some(ClickState {
            window,
            button,
            pos,
            at: now,
            count,
        });
        count
    }

    /// Drop any pending count for `window` (window teardown — mirrors
    /// [`CursorPosCache::forget`] so a reused id never continues a dead
    /// window's double-click).
    pub(crate) fn forget(&self, window: WindowId) {
        let mut slot = self.last.borrow_mut();
        if slot.as_ref().is_some_and(|s| s.window == window) {
            *slot = None;
        }
    }
}

/// Output of [`translate`]: zero, one, or two [`UiEvent`]s to dispatch in
/// order. Two-event cases: `KeyboardInput` with text (KeyDown + TextInput)
/// and an oversize `Ime::Preedit` (capped ImeComposition +
/// ImeCompositionTruncated).
pub(crate) struct TranslateOut {
    pub(crate) first: Option<UiEvent>,
    pub(crate) second: Option<UiEvent>,
    pub(crate) shortcut_fallback: Option<UiEvent>,
}

impl TranslateOut {
    fn empty() -> Self {
        Self {
            first: None,
            second: None,
            shortcut_fallback: None,
        }
    }
    fn one(e: UiEvent) -> Self {
        Self {
            first: Some(e),
            second: None,
            shortcut_fallback: None,
        }
    }
    fn two(a: UiEvent, b: UiEvent) -> Self {
        Self {
            first: Some(a),
            second: Some(b),
            shortcut_fallback: None,
        }
    }
    /// Iterate over the produced events in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &UiEvent> {
        self.first.iter().chain(self.second.iter())
    }
    /// Consume into the produced events in order (the ime_trace replay
    /// surface hands these across the crate boundary by value).
    // Callers are the test-support-gated ime_trace replay surface and the
    // hu-06 `TranslateState::feed` key arm.
    #[cfg_attr(not(any(test, feature = "__test-support")), allow(dead_code))]
    pub(crate) fn into_events(self) -> Vec<UiEvent> {
        self.first.into_iter().chain(self.second).collect()
    }
}

/// Translate a winit window event to zero or more [`UiEvent`]s.
///
/// `Resized` is intentionally unhandled here — the runtime's
/// `window_event` callback handles it directly so it can also re-size
/// the softbuffer surface before dispatch. Same for `RedrawRequested`
/// and `CloseRequested`.
/// Decide the `TextInput` payload for a key press: `Some(text)` to forward as
/// a `UiEvent::TextInput`, `None` to suppress. Split out of the
/// `W::KeyboardInput` arm so it is unit-testable — winit's `KeyEvent` is not
/// headless-constructible in 0.30, so the gate logic is verified through this
/// pure function.
///
/// TWO suppressions:
///
/// 1. **Command modifiers.** `Cmd`/`Ctrl`+key is a SHORTCUT (Cmd+A select-all,
///    Cmd+C copy, Cmd+V paste, …), not text — yet winit still populates
///    `event.text` with the bare letter ("a", "c", …). Forwarding that as a
///    `TextInput` inserts the letter into the model: since typing REPLACES the
///    active selection, `Cmd+A` then immediately overwrites the just-selected
///    document with "a". So no accelerator-modified keystroke produces text
///    (macOS itself yields no characters for `Cmd`+letter). `Alt`/Option is
///    DELIBERATELY excluded — Option+key is a legitimate text producer
///    (Option+e → ´, accented/typographic characters); Shift is uppercase.
///
/// 2. **Control characters.** Command/editing keys (Backspace, Enter, Tab,
///    Escape) populate `event.text` with CONTROL characters (Backspace→U+0008,
///    Enter→U+000D, Tab→U+0009); those keys are dispatched as COMMANDS via
///    `KeyDown` (the field's Backspace handler deletes; the multiline Enter
///    handler inserts a real `\n`). Forwarding their control text ALSO inserts
///    the raw control char — the observed pollution where one Backspace both
///    deleted a char AND appended an invisible U+0008. Real text (letters,
///    space U+0020, CJK commits) is non-control and still flows.
pub(crate) fn physical_shortcut_fallback(
    logical: &Key,
    physical: winit::keyboard::PhysicalKey,
    mods: Modifiers,
) -> Option<Key> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    if !(mods.ctrl || mods.accelerator || mods.alt || mods.cmd) {
        return None;
    }
    let Key::Character(text) = logical else {
        return None;
    };
    if text.is_ascii() {
        return None;
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let character = match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    };
    Some(Key::Character(character.to_string()))
}

/// The text a key press types, if it types any. A command chord types nothing.
/// Alt belongs to one off macOS, where Alt+F opens a menu and winit still
/// reports the text `f`; a character typed with AltGr comes without the Alt
/// modifier there. On macOS Option is how such a character is typed.
fn text_input_payload(
    text: Option<&str>,
    mods: Modifiers,
    platform: openapp_geo::Platform,
) -> Option<String> {
    let alt_chord = mods.alt && !platform.accelerator_is_command();
    let command_chord = mods.cmd || mods.ctrl || mods.accelerator || alt_chord;
    match text {
        Some(t) if !command_chord && !t.is_empty() && !t.chars().all(char::is_control) => {
            Some(t.to_string())
        }
        _ => None,
    }
}

pub(crate) fn translate(
    event: &winit::event::WindowEvent,
    window: WindowId,
    modifiers: &ModifierCell,
    drops: &PendingDrops,
    cursor: &CursorPosCache,
    clicks: &ClickCounter,
    scale_factor: f32,
) -> TranslateOut {
    use winit::event::WindowEvent as W;

    // Exhaustive — no `_ =>` fall-through. Per the Phase-0 contract
    // (CRATES.md:411) winit version bumps that add variants force a
    // compile error (winit's `WindowEvent` is `#[non_exhaustive]`,
    // so a missing arm without a wildcard fails to compile when the
    // enum grows). The structural grep in the card AC is belt-and-
    // braces. The `non_exhaustive_omitted_patterns` lint that would
    // catch wildcard-arm regressions is unstable in Rust 1.96; the
    // visible enforcement is the absence of the `_ =>` arm itself.
    match event {
        // ── Mouse ────────────────────────────────────────────────────
        W::CursorMoved { position, .. } => {
            // X11 emits a cursor move before each first-contact touch update.
            // The contact event owns position while touching; deliver it once.
            if cursor.is_touch_active(window) {
                return TranslateOut::empty();
            }
            // SA34 fix: winit emits PhysicalPosition; OpenApp dispatches in
            // window-LOGICAL pixels (matching widget bounds populated by
            // layout_subtree). On retina (scale_factor=2.0), unconverted
            // physical coords arrive 2× too large; clicks at the right half
            // of any visible widget miss its logical bounds → silent dispatch
            // miss → users see widgets render but not respond. Divide by
            // scale_factor so the dispatch path uses logical coordinates.
            //
            // Pre-SA34 the comment here said "the runtime adjusts before
            // dispatch when a scale factor is available" — but no such
            // adjustment ever existed in the runtime; WidgetApp never
            // calls Runtime::set_scale_factor. SA34 routes the conversion
            // at the single point where physical coords enter the system.
            let inv_scale = if scale_factor > 0.0 {
                1.0 / scale_factor
            } else {
                1.0
            };
            let pos = Point::new(
                (position.x as f32) * inv_scale,
                (position.y as f32) * inv_scale,
            );
            if !pos.x.is_finite() || !pos.y.is_finite() {
                cursor.invalidate(window);
                return TranslateOut::empty();
            }
            drops.update_pos(pos);
            // Bug #12 (CROSS-WINDOW-POS): record this position under THIS
            // window's id so a subsequent position-less MouseInput / MouseWheel
            // / PinchGesture / RotationGesture for this window stamps its OWN
            // last cursor position, never a sibling window's (or a stale (0,0)).
            cursor.set(window, pos);
            // Deliberately NO pending-drop drain here. `translate` is called
            // per-window, but the pending batch belongs to the window that
            // received the drag callbacks — a queued mouseMoved over a
            // SIBLING window between `performDragOperation` and
            // `about_to_wait` would steal the batch and deliver FileDrop to
            // the wrong window (certification-panel blocker #1; the first
            // Rank-1 fix drained here). The sole flush is
            // `OpenAppHandler::flush_pending_drops` at the event-burst
            // boundary, which dispatches to the recorded target window.
            // `update_pos` above still improves the flush position when a
            // post-drop mouse move lands in the same burst.
            TranslateOut::one(UiEvent::MouseMove {
                pos,
                modifiers: modifiers.current(),
            })
        }
        W::CursorEntered { .. } => {
            // Positionless entry requires fresh native sampling or movement.
            cursor.prime(window);
            TranslateOut::one(UiEvent::MouseEnter)
        }
        W::CursorLeft { .. } => {
            cursor.invalidate(window);
            TranslateOut::one(UiEvent::MouseLeave)
        }
        W::MouseInput { state, button, .. } => {
            // Bug #12 (CROSS-WINDOW-POS): stamp THIS window's last cursor
            // position, not the cross-window-shared `drops.last_pos()`.
            let Some(pos) = cursor.get(window) else {
                return TranslateOut::empty();
            };
            let button = translate_mouse_button(*button);
            let mods = modifiers.current();
            let pressed = matches!(state, winit::event::ElementState::Pressed);
            // Multi-click synthesis (NSEvent.clickCount semantics) lives in the
            // winit-independent core so the headless `TranslateState::feed`
            // drives the SAME `ClickCounter` (hu-06).
            TranslateOut::one(mouse_button_event(
                window, pos, button, pressed, mods, clicks,
            ))
        }
        W::MouseWheel { delta, phase, .. } => {
            // Normalize line-vs-pixel: winit's `LineDelta` reports
            // notch-counts (typically integer); `PixelDelta` reports
            // smooth-scroll pixels (often fractional). OpenApp's `Scroll`
            // event carries `delta_x` / `delta_y` in logical pixels, so
            // we multiply line-deltas by a conventional pixels-per-line
            // value (16) to get a comparable scale. Real apps may want
            // higher granularity; the conversion here is the framework's
            // best-effort default.
            const PIXELS_PER_LINE: f32 = 16.0;
            let (delta_x, delta_y) = match delta {
                winit::event::MouseScrollDelta::LineDelta(x, y) => {
                    // Notch-counts → logical px. Scale-independent: a notch
                    // is a notch on any display, so no `inv_scale` here.
                    (x * PIXELS_PER_LINE, y * PIXELS_PER_LINE)
                }
                winit::event::MouseScrollDelta::PixelDelta(p) => {
                    // winit reports `PixelDelta` in PHYSICAL pixels, but
                    // `UiEvent::Scroll` carries LOGICAL px (the unit the
                    // `LineDelta` arm above produces and the unit the rest
                    // of the dispatch pipeline + widget bounds use after the
                    // `CursorMoved` SA34 conversion). On retina
                    // (scale_factor=2.0) an unconverted passthrough scrolls
                    // 2× too fast. Divide by scale_factor (multiply by
                    // `inv_scale`) so the emitted delta is logical px —
                    // mirroring the `CursorMoved` position conversion above,
                    // including its zero-scale identity fallback.
                    let inv_scale = if scale_factor > 0.0 {
                        1.0 / scale_factor
                    } else {
                        1.0
                    };
                    ((p.x as f32) * inv_scale, (p.y as f32) * inv_scale)
                }
            };
            // Direction normalization (the two-finger-scroll fix). winit reports
            // scroll deltas in ITS convention: a POSITIVE value means the CONTENT
            // should move right / down (revealing content to the left / above),
            // i.e. the viewport offset should DECREASE. OpenApp's `UiEvent::Scroll`
            // convention (event.rs) is the OPPOSITE — positive = scroll DOWN /
            // RIGHT, advancing the offset via `ScrollController::scroll_by`. Passing
            // winit's sign through verbatim (the pre-fix behavior) therefore read as
            // REVERSED on the trackpad. Negate both axes so a natural two-finger
            // swipe / wheel roll moves the content the direction the user pushed.
            // macOS folds the user's "natural scrolling" preference into the NSEvent
            // sign before winit sees it, so this single unconditional adaptation is
            // correct for either setting.
            let (delta_x, delta_y) = (-delta_x, -delta_y);
            // Gesture phase (the scroll-latch ingredient): forward winit's
            // `TouchPhase` — Started/Moved/Ended straight from AppKit's
            // trackpad phases, with `Cancelled` folded into `Ended` (both
            // close the gesture; the latch must not survive either).
            // Legacy discrete wheels report `Moved` for every notch (winit
            // cannot distinguish them from mid-gesture trackpad events),
            // which the dispatcher treats as un-latched per-event chaining.
            let phase = match phase {
                winit::event::TouchPhase::Started => ScrollPhase::Started,
                winit::event::TouchPhase::Moved => ScrollPhase::Moved,
                winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                    ScrollPhase::Ended
                }
            };
            // Event construction lives in the winit-independent core (shared
            // with the headless `TranslateState::feed`, hu-06); the line/pixel,
            // scale and sign normalization above is winit-specific and stays
            // here. Bug #12 (CROSS-WINDOW-POS): this window's own cursor pos.
            TranslateOut::one(scroll_event(
                match cursor.get(window) {
                    Some(pos) => pos,
                    None => return TranslateOut::empty(),
                },
                delta_x,
                delta_y,
                modifiers.current(),
                phase,
            ))
        }

        // ── Keyboard / IME ───────────────────────────────────────────
        W::KeyboardInput { event, .. } => {
            let key = translate_key(&event.logical_key);
            let mods = modifiers.current();
            let pressed = matches!(event.state, winit::event::ElementState::Pressed);
            // The KeyDown/KeyUp + `TextInput` gate lives in the winit-independent
            // core so the headless `TranslateState::feed` runs the IDENTICAL
            // text-suppression path (hu-06).
            let fallback = if pressed {
                physical_shortcut_fallback(&key, event.physical_key, mods)
            } else {
                None
            };
            let mut out = key_events(key, pressed, event.repeat, mods, event.text.as_deref());
            out.shortcut_fallback = fallback.map(|key| UiEvent::KeyDown {
                key,
                modifiers: mods,
                repeat: event.repeat,
            });
            out
        }
        W::ModifiersChanged(m) => {
            modifiers.update(*m);
            TranslateOut::one(UiEvent::ModifiersChanged {
                modifiers: modifiers.current(),
            })
        }
        W::Ime(ime) => translate_ime(ime),

        // ── Focus ────────────────────────────────────────────────────
        W::Focused(true) => {
            cursor.invalidate(window);
            TranslateOut::one(UiEvent::FocusGained)
        }
        W::Focused(false) => {
            cursor.invalidate(window);
            TranslateOut::one(UiEvent::FocusLost)
        }

        // ── External drag-and-drop ───────────────────────────────────
        W::HoveredFile(path) => {
            // Push-only. winit delivers ONE `HoveredFile(path)` per file in a
            // multi-file drag — with NO `CursorMoved` during the drag session
            // (macOS suppresses mouseMoved; see the module rustdoc). Accumulate
            // every path; `OpenAppHandler::flush_pending_drops` drains the
            // batch as a SINGLE `UiEvent::FileHovered { paths: Vec<PathBuf> }`
            // at the end of the event burst (about_to_wait) — the batched
            // coalescing contract (ARCH §5.1 L1693). That handler flush is
            // the SOLE drain: a `CursorMoved` never drains (it has no window
            // identity — see the CursorMoved arm). Eager per-path flushing
            // here emitted N events for an N-file drag (the P4.8 conformance
            // guard, now
            // `translate_per_path_file_events_buffer_and_cursor_moved_never_drains`).
            drops.push_hover(path.clone());
            TranslateOut::empty()
        }
        W::HoveredFileCancelled => {
            // A cancelled drag must leave NO pending batch: clear any
            // (AppKit-ordering-unproducible) stale dropped paths too, so
            // they can never merge into the next drag's flush.
            drops.clear_dropped();
            // If the hover batch is still pending (never flushed), the app
            // never saw a FileHovered — swallow the cancel rather than emit
            // a dangling FileHoveredCancelled. If the batch already flushed
            // (pending empty), the app DID see the hover and must see the
            // cancel.
            if drops.clear_hover() {
                TranslateOut::empty()
            } else {
                TranslateOut::one(UiEvent::FileHoveredCancelled)
            }
        }
        W::DroppedFile(path) => {
            // Push-only, same coalescing contract as `HoveredFile`: N dropped
            // files accumulate and drain as ONE `UiEvent::FileDrop { paths }`
            // at the end of the event burst (`flush_pending_drops` — the sole
            // drain, dispatched to the recorded target window).
            drops.push_drop(path.clone());
            TranslateOut::empty()
        }

        // ── Lifecycle / handled-elsewhere ────────────────────────────
        // IGNORED: handled directly by `OpenAppHandler::window_event`
        // (so it can resize the softbuffer surface before dispatching
        // `UiEvent::Resize` to the App).
        W::Resized(_) => TranslateOut::empty(),
        // IGNORED: `OpenAppHandler::window_event` handles `CloseRequested`
        // directly — a user close asks the window's `ClosePolicy` (and, for
        // the last window, the app's `QuitPolicy`) before anything is torn
        // down; `Destroyed` follows a close the handler already performed.
        // The other lifecycle signals have their own doors
        // (`Theme::system_signal`, the accessibility preferences,
        // `LocaleSource`, `PowerService::state_signal`), not the `UiEvent`
        // channel.
        W::CloseRequested | W::Destroyed => TranslateOut::empty(),
        // IGNORED: scale_factor is read on demand via `Window::scale_factor`;
        // ARCHITECTURE.md does not declare a `ScaleFactorChanged` UiEvent
        // variant in v0.1.
        W::ScaleFactorChanged { .. } => {
            cursor.invalidate(window);
            TranslateOut::empty()
        }
        // IGNORED: handled by the wake-policy state machine (ARCH §12.2);
        // pause animations on `Occluded(true)`. Phase 1 wiring.
        W::Occluded(_) => TranslateOut::empty(),
        // IGNORED: window position is not yet exposed in `UiEvent` (no
        // user-visible widget consumes it in v0.1).
        W::Moved(_) => {
            cursor.invalidate(window);
            TranslateOut::empty()
        }
        // IGNORED: theme changes flow through `openapp-style` (Phase 2).
        W::ThemeChanged(_) => TranslateOut::empty(),
        // IGNORED: activation tokens are wayland/x11 startup-notify
        // protocol; v0.1 (macOS) doesn't surface them.
        W::ActivationTokenDone { .. } => TranslateOut::empty(),
        // Trackpad PINCH (magnify) → `Magnify` (v0.1, macOS). winit's `delta`
        // is an incremental scale change (f64); cast to the framework's f32.
        // A non-finite delta (winit can report NaN) DROPS the gesture rather
        // than poisoning a downstream viewport (defence-in-depth with the
        // `Viewport` finiteness guard).
        W::PinchGesture { delta, .. } => {
            let delta = *delta as f32;
            if delta.is_finite() {
                TranslateOut::one(UiEvent::Magnify {
                    // Bug #12 (CROSS-WINDOW-POS): this window's own cursor pos.
                    pos: match cursor.get(window) {
                        Some(pos) => pos,
                        None => return TranslateOut::empty(),
                    },
                    delta,
                    modifiers: modifiers.current(),
                })
            } else {
                TranslateOut::empty()
            }
        }
        // Trackpad two-finger ROTATION → `Rotate` (v0.1, macOS). winit reports
        // `delta` in DEGREES; convert to radians so the framework speaks one
        // rotation unit. Non-finite deltas drop the gesture (as for pinch).
        W::RotationGesture { delta, phase, .. } => {
            let radians = delta.to_radians();
            if radians.is_finite() {
                TranslateOut::one(UiEvent::Rotate {
                    // Bug #12 (CROSS-WINDOW-POS): this window's own cursor pos.
                    pos: match cursor.get(window) {
                        Some(pos) => pos,
                        None => return TranslateOut::empty(),
                    },
                    delta: radians,
                    modifiers: modifiers.current(),
                    phase: match phase {
                        winit::event::TouchPhase::Started => ScrollPhase::Started,
                        winit::event::TouchPhase::Moved => ScrollPhase::Moved,
                        _ => ScrollPhase::Ended,
                    },
                })
            } else {
                TranslateOut::empty()
            }
        }
        #[cfg(target_os = "linux")]
        W::Touch(touch) => {
            let mut touches = cursor.touches.borrow_mut();
            let pointer = touches.entry(window).or_default();
            let out = pointer.translate(touch, scale_factor, modifiers.current(), window, clicks);
            if out
                .iter()
                .any(|event| matches!(event, UiEvent::PointerCancelled))
            {
                clicks.forget(window);
            }
            if out.iter().next().is_some() {
                if let Some(pos) = out.iter().find_map(|event| match event {
                    UiEvent::MouseDown { pos, .. }
                    | UiEvent::MouseMove { pos, .. }
                    | UiEvent::MouseUp { pos, .. } => Some(*pos),
                    _ => None,
                }) {
                    cursor.set(window, pos);
                } else {
                    cursor.invalidate(window);
                }
            }
            out
        }
        #[cfg(not(target_os = "linux"))]
        W::Touch(_) => TranslateOut::empty(),
        W::PanGesture { .. } | W::DoubleTapGesture { .. } | W::TouchpadPressure { .. } => {
            TranslateOut::empty()
        }
        // IGNORED: high-frequency analog axis motion not surfaced in v0.1.
        W::AxisMotion { .. } => TranslateOut::empty(),
        // IGNORED: handled directly by `OpenAppHandler::window_event`
        // which calls `App::draw` rather than dispatching as `UiEvent`.
        W::RedrawRequested => TranslateOut::empty(),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// winit-independent arm cores
//
// The stateful / gated logic of the mouse-button, keyboard and wheel arms,
// factored out of [`translate`] so the headless [`TranslateState::feed`]
// (hu-06) drives the IDENTICAL production path — the same `ClickCounter`
// multi-click synthesis and the same `text_input_payload` text-suppression —
// instead of a hand-rolled parallel implementation. The winit-specific decode
// (element-state → bool, button/key mapping, line/pixel + scale + sign
// normalization) stays in the arms; these take only framework types.
// ─────────────────────────────────────────────────────────────────────────

/// A host input convention is classified once before events reach widgets.
fn pointer_button_for_host(
    button: MouseButton,
    mods: Modifiers,
    ctrl_secondary: bool,
) -> MouseButton {
    if ctrl_secondary && mods.ctrl && button == MouseButton::Left {
        MouseButton::Right
    } else {
        button
    }
}
pub(crate) fn classify_pointer_button(button: MouseButton, mods: Modifiers) -> MouseButton {
    pointer_button_for_host(button, mods, cfg!(target_os = "macos"))
}

/// Core of the `MouseInput` arm: a press mints a `MouseDown` whose
/// `click_count` is synthesized by `clicks` ([`ClickCounter::observe_press`],
/// NSEvent.clickCount semantics — the ONE place presses mint a count > 1); a
/// release mints a `MouseUp`.
fn mouse_button_event(
    window: WindowId,
    pos: Point,
    button: MouseButton,
    pressed: bool,
    mods: Modifiers,
    clicks: &ClickCounter,
) -> UiEvent {
    let button = classify_pointer_button(button, mods);
    if pressed {
        UiEvent::MouseDown {
            pos,
            button,
            modifiers: mods,
            click_count: clicks.observe_press(window, button, pos),
        }
    } else {
        UiEvent::MouseUp {
            pos,
            button,
            modifiers: mods,
        }
    }
}

/// Core of the `KeyboardInput` arm: a press emits `KeyDown` and — for genuine
/// text only ([`text_input_payload`] suppresses command chords and control
/// chars) — a following `TextInput`; a release emits `KeyUp`.
fn key_events(
    key: Key,
    pressed: bool,
    repeat: bool,
    mods: Modifiers,
    text: Option<&str>,
) -> TranslateOut {
    if pressed {
        let key_event = UiEvent::KeyDown {
            key,
            modifiers: mods,
            repeat,
        };
        match text_input_payload(text, mods, openapp_geo::Platform::current()) {
            Some(text) => TranslateOut::two(key_event, UiEvent::TextInput { text }),
            None => TranslateOut::one(key_event),
        }
    } else {
        TranslateOut::one(UiEvent::KeyUp {
            key,
            modifiers: mods,
        })
    }
}

/// Core of the `MouseWheel` arm's event construction: build the `Scroll` from
/// already-normalized LOGICAL deltas and gesture phase. The arm feeds the
/// negated, scale-converted deltas; the headless `raw_scroll` feeds final
/// logical deltas directly.
fn scroll_event(
    pos: Point,
    delta_x: f32,
    delta_y: f32,
    mods: Modifiers,
    phase: ScrollPhase,
) -> UiEvent {
    UiEvent::Scroll {
        pos,
        delta_x,
        delta_y,
        modifiers: mods,
        phase,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Headless translator-path input (hu-06)
// ─────────────────────────────────────────────────────────────────────────

/// A raw input decoded to the winit-independent primitives the per-arm cores
/// consume, fed to [`TranslateState::feed`]. The harness's `raw_mouse` /
/// `raw_key` / `raw_scroll` build these so a test exercises the translator's
/// STATEFUL machinery (double-click counting on the harness clock, the text
/// gate) rather than hand-stamping `UiEvent`s. Test-support only; production
/// translation enters through [`translate`] with real winit events.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) enum RawInput {
    /// A mouse-button edge at `pos` (already logical). `pressed` mints a
    /// `MouseDown` with a synthesized `click_count`; otherwise a `MouseUp`.
    MouseButton {
        button: MouseButton,
        pressed: bool,
        pos: Point,
        mods: Modifiers,
    },
    /// A key edge. `pressed` emits `KeyDown` (+ `TextInput` when `text` is
    /// genuine and un-gated); otherwise `KeyUp`.
    Key {
        key: Key,
        pressed: bool,
        repeat: bool,
        mods: Modifiers,
        text: Option<String>,
    },
    /// One wheel/trackpad step with final LOGICAL deltas and gesture phase.
    Scroll {
        phase: ScrollPhase,
        dx: f32,
        dy: f32,
        pos: Point,
        mods: Modifiers,
    },
}

/// The headless-facing translator state: owns the SAME stateful
/// [`ClickCounter`] production keeps beside the app handler, scoped to one
/// window, so a fed press stream synthesizes multi-click counts on the harness
/// clock ([`crate::clock::now`]). [`Self::feed`] routes each [`RawInput`]
/// through the production arm cores. Test-support only.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) struct TranslateState {
    clicks: ClickCounter,
    window: WindowId,
}

#[cfg(any(test, feature = "__test-support"))]
impl TranslateState {
    /// A fresh translator state scoped to `window` (the harness passes
    /// [`WindowId::MAIN`]).
    pub(crate) fn new(window: WindowId) -> Self {
        Self {
            clicks: ClickCounter::new(),
            window,
        }
    }

    /// Feed one raw input through the production cores; returns the `UiEvent`s
    /// to dispatch in order (a key press with text yields two). The
    /// `MouseButton` arm drives the multi-click counter (its double-click
    /// window read from [`crate::clock::now`]); the `Key` arm applies the
    /// `text_input_payload` gate; `Scroll` builds the event from final logical
    /// deltas.
    pub(crate) fn feed(&mut self, input: RawInput) -> Vec<UiEvent> {
        match input {
            RawInput::MouseButton {
                button,
                pressed,
                pos,
                mods,
            } => vec![mouse_button_event(
                self.window,
                pos,
                button,
                pressed,
                mods.with_platform_accelerator(openapp_geo::Platform::current()),
                &self.clicks,
            )],
            RawInput::Key {
                key,
                pressed,
                repeat,
                mods,
                text,
            } => key_events(
                key,
                pressed,
                repeat,
                mods.with_platform_accelerator(openapp_geo::Platform::current()),
                text.as_deref(),
            )
            .into_events(),
            RawInput::Scroll {
                phase,
                dx,
                dy,
                pos,
                mods,
            } => vec![scroll_event(
                pos,
                dx,
                dy,
                mods.with_platform_accelerator(openapp_geo::Platform::current()),
                phase,
            )],
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Helper translations
// ─────────────────────────────────────────────────────────────────────────

/// Translate one raw winit IME event into `UiEvent`s — the 1 MiB preedit
/// cap, char-boundary cursor snap, `Enabled` drop, and `Disabled`
/// surfacing. Extracted from `translate` so the `ime_trace` replay surface
/// drives the IDENTICAL production path a live window takes; also hosts the
/// capture hook (the RAW event is recorded before any transformation).
pub(crate) fn translate_ime(ime: &winit::event::Ime) -> TranslateOut {
    crate::ime_trace::record(ime);
    match ime {
        winit::event::Ime::Preedit(s, range) => {
            let normalized = crate::ime::NormalizedPreedit::new(s, *range);
            let preedit = normalized.text().to_owned();
            let cursor = normalized.cursor();
            let truncation = normalized.truncation();
            if let Some((original, accepted)) = truncation {
                log::warn!("IME preedit capped from {original} to {accepted} UTF-8 bytes");
            }
            let composition = UiEvent::ImeComposition { preedit, cursor };
            match truncation {
                Some((original_len, truncated_len)) => TranslateOut::two(
                    composition,
                    UiEvent::ImeCompositionTruncated {
                        original_len,
                        truncated_len,
                    },
                ),
                None => TranslateOut::one(composition),
            }
        }
        winit::event::Ime::Commit(s) => TranslateOut::one(UiEvent::ImeCommit { text: s.clone() }),
        // Ime::Enabled is the OS "IME context activated" ack. The
        // framework already drove `set_ime_allowed(true)` on the
        // editable-focus edge (Card EN-ime-enablement-lifecycle), so
        // there is no further UiEvent to surface — the enablement leg is
        // the runtime's focus-managed request, not this notification.
        winit::event::Ime::Enabled => TranslateOut::empty(),
        // Ime::Disabled — the OS IME context was DEACTIVATED (focus left
        // the editable region at the OS level, the IME service stopped,
        // or the OS tore down an in-flight composition). Surface it as
        // `UiEvent::ImeDisabled` so the runtime settles its
        // `ImeStateMachine` (`on_disabled()`) + cancels any in-flight
        // marked preedit. Dropping it (the pre-fix `TranslateOut::empty()`)
        // stranded a mid-composition machine/model — Card
        // EN-ime-enablement-lifecycle defect #3.
        winit::event::Ime::Disabled => TranslateOut::one(UiEvent::ImeDisabled),
    }
}
/// Translate winit's `Modifiers` snapshot into OpenApp's bitflags.
///
/// `ACCELERATOR` is the platform-conventional shortcut key (Cmd on
/// macOS, Ctrl elsewhere) — this is the **only** place a `cfg(target_os)`
/// check appears in the runtime.
///
/// `pub(crate)` so the headless harness can derive synthetic-event modifiers
/// through this same production path rather than hand-building them (which
/// dropped the virtual ACCELERATOR bit — audit Rank 5).
pub(crate) fn translate_modifiers(state: winit::keyboard::ModifiersState) -> Modifiers {
    let mut out = Modifiers::NONE;
    if state.shift_key() {
        out |= Modifiers::SHIFT;
    }
    if state.control_key() {
        out |= Modifiers::CTRL;
    }
    if state.alt_key() {
        out |= Modifiers::ALT;
    }
    if state.super_key() {
        out |= Modifiers::CMD;
    }
    // Raw harness input uses this same stamp.
    out.with_platform_accelerator(openapp_geo::Platform::current())
}

/// Translate a winit `MouseButton` into OpenApp's enum.
pub(crate) fn translate_mouse_button(button: winit::event::MouseButton) -> MouseButton {
    match button {
        winit::event::MouseButton::Left => MouseButton::Left,
        winit::event::MouseButton::Right => MouseButton::Right,
        winit::event::MouseButton::Middle => MouseButton::Middle,
        winit::event::MouseButton::Back => MouseButton::Back,
        winit::event::MouseButton::Forward => MouseButton::Forward,
        winit::event::MouseButton::Other(c) => MouseButton::Other(c),
    }
}

/// Translate a winit logical key into OpenApp's [`Key`] enum.
///
/// The translation maps every [`Key`] variant present in the OpenApp
/// enum (see `event.rs`). winit `NamedKey`s without an OpenApp counterpart
/// fall through to [`Key::Named`] carrying the winit `NamedKey` debug
/// string. `Character(SmolStr)` becomes `Key::Character(String)`.
/// `Key::Dead(_)` produces text via the IME path and has no `Key`
/// variant, so it maps to `Key::Named("Dead")`. `Key::Unidentified(_)`
/// maps to `Key::Named("Unidentified")`.
fn translate_key(k: &winit::keyboard::Key) -> Key {
    use winit::keyboard::{Key as Wk, NamedKey as Nk};
    match k {
        Wk::Character(s) => Key::Character(s.as_str().to_string()),
        Wk::Named(n) => match n {
            Nk::Space => Key::Space,
            Nk::Tab => Key::Tab,
            Nk::Enter => Key::Enter,
            Nk::Backspace => Key::Backspace,
            Nk::Delete => Key::Delete,
            Nk::ArrowLeft => Key::ArrowLeft,
            Nk::ArrowRight => Key::ArrowRight,
            Nk::ArrowUp => Key::ArrowUp,
            Nk::ArrowDown => Key::ArrowDown,
            Nk::Home => Key::Home,
            Nk::End => Key::End,
            Nk::PageUp => Key::PageUp,
            Nk::PageDown => Key::PageDown,
            Nk::Escape => Key::Escape,
            Nk::Insert => Key::Insert,
            Nk::F1 => Key::F1,
            Nk::F2 => Key::F2,
            Nk::F3 => Key::F3,
            Nk::F4 => Key::F4,
            Nk::F5 => Key::F5,
            Nk::F6 => Key::F6,
            Nk::F7 => Key::F7,
            Nk::F8 => Key::F8,
            Nk::F9 => Key::F9,
            Nk::F10 => Key::F10,
            Nk::F11 => Key::F11,
            Nk::F12 => Key::F12,
            Nk::F13 => Key::F13,
            Nk::F14 => Key::F14,
            Nk::F15 => Key::F15,
            Nk::F16 => Key::F16,
            Nk::F17 => Key::F17,
            Nk::F18 => Key::F18,
            Nk::F19 => Key::F19,
            Nk::F20 => Key::F20,
            Nk::F21 => Key::F21,
            Nk::F22 => Key::F22,
            Nk::F23 => Key::F23,
            Nk::F24 => Key::F24,
            Nk::Shift => Key::Shift,
            Nk::Control => Key::Ctrl,
            Nk::Alt => Key::Alt,
            // winit's `Super` is the macOS `Cmd` / Windows-Logo key.
            Nk::Super => Key::Meta,
            Nk::Meta => Key::Meta,
            Nk::CapsLock => Key::CapsLock,
            Nk::NumLock => Key::NumLock,
            Nk::ScrollLock => Key::ScrollLock,
            Nk::PrintScreen => Key::PrintScreen,
            Nk::Pause => Key::Pause,
            Nk::ContextMenu => Key::ContextMenu,
            // Anything else — media keys, app launchers, dead-key flavors,
            // etc. — gets the platform-defined name as a string. winit's
            // `NamedKey` is `#[non_exhaustive]`; using its `Debug` form is
            // the closest stable cross-version label available without
            // pulling in winit's serde feature.
            other => Key::Named(format!("{other:?}")),
        },
        // winit's `Dead` keystrokes produce text via the IME path; we
        // surface them as a named key so reorderable shortcut tables still
        // see the keystroke but normal apps ignore it.
        Wk::Dead(_) => Key::Named("Dead".into()),
        Wk::Unidentified(_) => Key::Named("Unidentified".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_event_positions_are_window_local_and_expire_with_lifecycle() {
        use super::*;
        let cursor = CursorPosCache::new();
        let a = WindowId::MAIN;
        let b = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        cursor.set(a, Point::new(10.0, 20.0));
        cursor.set(b, Point::new(300.0, 400.0));
        cursor.observe(
            a,
            crate::PointerFacts {
                position: Some(Point::new(90.0, 80.0)),
                ..Default::default()
            },
        );
        assert_eq!(cursor.get(a), Some(Point::new(10.0, 20.0)));
        assert_eq!(cursor.get(b), Some(Point::new(300.0, 400.0)));
        cursor.invalidate(a);
        assert_eq!(cursor.get(a), None);
        // A first-touch press with no delivered move still uses a fresh sample.
        cursor.observe(
            a,
            crate::PointerFacts {
                position: Some(Point::new(5.0, 6.0)),
                ..Default::default()
            },
        );
        assert_eq!(cursor.get(a), Some(Point::new(5.0, 6.0)));
        cursor.set(a, Point::new(f32::NAN, 0.0));
        assert_eq!(cursor.get(a), None);
        cursor.forget(b);
        assert_eq!(cursor.get(b), None);
    }

    #[test]
    fn native_event_position_survives_independent_physical_cursor_sampling() {
        use super::*;
        use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
        let cursor = CursorPosCache::new();
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let clicks = ClickCounter::new();
        let window = WindowId::MAIN;
        translate(
            &WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(236.0, 478.0),
            },
            window,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            2.0,
        );
        // Actual macOS trace: a targeted accessibility click moves to A1,
        // while NSEvent.mouseLocation still reports a different physical point.
        cursor.observe(
            window,
            crate::PointerFacts {
                position: Some(Point::new(684.27344, 480.67188)),
                present: true,
                authority: true,
                ..Default::default()
            },
        );
        for state in [ElementState::Pressed, ElementState::Released] {
            let out = translate(
                &WindowEvent::MouseInput {
                    device_id: DeviceId::dummy(),
                    state,
                    button: MouseButton::Left,
                },
                window,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                2.0,
            );
            let position = out
                .iter()
                .find_map(|event| match event {
                    UiEvent::MouseDown { pos, .. } | UiEvent::MouseUp { pos, .. } => Some(*pos),
                    _ => None,
                })
                .unwrap();
            assert_eq!(position, Point::new(118.0, 239.0));
        }
        // Hover/cursor presentation still observes the physical pointer.
        assert_eq!(
            cursor.facts(window).position,
            Some(Point::new(684.27344, 480.67188))
        );
    }

    use super::*;

    #[test]
    fn non_latin_chords_have_physical_fallback_but_latin_and_altgr_text_do_not() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let c = PhysicalKey::Code(KeyCode::KeyC);
        assert_eq!(
            physical_shortcut_fallback(&Key::Character("с".into()), c, Modifiers::CTRL),
            Some(Key::Character("c".into()))
        );
        assert_eq!(
            physical_shortcut_fallback(
                &Key::Character("c".into()),
                PhysicalKey::Code(KeyCode::KeyJ),
                Modifiers::CTRL
            ),
            None
        );
        assert_eq!(
            physical_shortcut_fallback(&Key::Character("с".into()), c, Modifiers::NONE),
            None
        );
        assert_eq!(
            text_input_payload(Some("@"), Modifiers::ALT, openapp_geo::Platform::MacOs),
            Some("@".into())
        );
    }

    #[test]
    fn modifier_cell_round_trips() {
        // `ModifiersChanged` arrives via winit::event::Modifiers but we
        // can't construct one directly (private fields). Test the cell's
        // public surface instead — it starts at NONE and stays at NONE
        // until update is called from inside translate.
        let cell = ModifierCell::new();
        assert_eq!(cell.current(), Modifiers::NONE);
    }

    /// Boundary test: winit emits PhysicalPosition; OpenApp
    /// dispatch path requires window-LOGICAL pixels to match widget
    /// bounds. `translate()` MUST divide cursor coordinates by the
    /// supplied scale_factor.
    ///
    /// User-observable bug without the divide: clicks on retina (2× scale) hit
    /// the right half of any widget at physical x ≥ logical_width,
    /// missing the widget's logical bounds entirely. Counter button
    /// clicks "did nothing" — clicks landed past the button's logical
    /// bounds and reached no widget.
    ///
    /// This unit test exercises the seam at the conversion site itself
    /// (the integration test `tests/sa34_click_with_text_sibling.rs`
    /// uses synthetic events that bypass winit and arrive pre-converted;
    /// it proves the click→handler→signal path but NOT the platform-
    /// layer scaling).
    #[test]
    fn translate_cursor_moved_divides_position_by_scale_factor() {
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let event = winit::event::WindowEvent::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(200.0, 100.0),
        };
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            2.0,
        );
        // Find the MouseMove emitted (translate may emit drag-coalesced
        // events alongside; for a clean CursorMoved with no pending
        // drops, exactly one MouseMove is produced).
        let move_event = out.iter().find_map(|e| match e {
            UiEvent::MouseMove { pos, .. } => Some(*pos),
            _ => None,
        });
        let pos = move_event.expect("CursorMoved should emit a MouseMove");
        assert!(
            (pos.x - 100.0).abs() < 0.001,
            "physical x=200, scale=2.0 → expected logical x=100, got {}",
            pos.x
        );
        assert!(
            (pos.y - 50.0).abs() < 0.001,
            "physical y=100, scale=2.0 → expected logical y=50, got {}",
            pos.y
        );
    }

    /// Sibling: at scale_factor=1.0, physical and logical match.
    #[test]
    fn translate_cursor_moved_passthrough_at_scale_one() {
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let event = winit::event::WindowEvent::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(200.0, 100.0),
        };
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let move_event = out.iter().find_map(|e| match e {
            UiEvent::MouseMove { pos, .. } => Some(*pos),
            _ => None,
        });
        let pos = move_event.expect("CursorMoved should emit a MouseMove");
        assert!((pos.x - 200.0).abs() < 0.001);
        assert!((pos.y - 100.0).abs() < 0.001);
    }

    /// winit `Ime::Disabled` MUST translate
    /// to exactly one [`UiEvent::ImeDisabled`] so the runtime can settle its
    /// `ImeStateMachine` (`on_disabled()`) + cancel any in-flight preedit. The
    /// pre-fix arm dropped it (`TranslateOut::empty()`), stranding a
    /// mid-composition machine/model.
    ///
    /// Band-aid-immune: asserts on the translated `UiEvent` variant (the real
    /// observable at the platform→runtime seam), not a source string. Mutation:
    /// reverting the arm to `TranslateOut::empty()` yields zero events → RED.
    #[test]
    fn translate_ime_disabled_emits_ime_disabled_event() {
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let event = winit::event::WindowEvent::Ime(winit::event::Ime::Disabled);
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let events: Vec<&UiEvent> = out.iter().collect();
        assert_eq!(
            events.len(),
            1,
            "Ime::Disabled must translate to exactly one UiEvent; got {events:?}"
        );
        assert!(
            matches!(events[0], UiEvent::ImeDisabled),
            "Ime::Disabled must become UiEvent::ImeDisabled; got {:?}",
            events[0]
        );
    }

    /// Sibling: winit `Ime::Enabled` stays
    /// a no-op (`TranslateOut::empty()`). Enablement is the runtime's
    /// focus-managed `set_ime_allowed` request, NOT this OS ack — so the arm
    /// must NOT accidentally start surfacing `Enabled` as a UiEvent when the
    /// `Disabled` sibling was split off from the shared arm.
    #[test]
    fn translate_ime_enabled_emits_nothing() {
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let event = winit::event::WindowEvent::Ime(winit::event::Ime::Enabled);
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(
            out.iter().count(),
            0,
            "Ime::Enabled must translate to nothing (enablement is the \
             runtime's focus-managed set_ime_allowed request)"
        );
    }

    /// Audit Rank 14a — defensive guard: the `W::CursorMoved` arm
    /// (`event_translate.rs:236`) computes `inv_scale` as
    /// `if scale_factor > 0.0 { 1.0 / scale_factor } else { 1.0 }`. A
    /// zero (or negative) `scale_factor` MUST fall back to `inv_scale =
    /// 1.0` — passing the physical position through unchanged — rather
    /// than dividing by zero and emitting `inf`/`NaN` coordinates that
    /// would poison every downstream hit-test (a `NaN` compares false to
    /// all bounds, silently dropping every dispatch). winit should never
    /// report a non-positive scale, but the translator is the single
    /// point where physical coords enter the system, so the guard is the
    /// defensive seam. This pins the fallback branch the
    /// scale-divides tests above never reach (they pass 2.0 / 1.0).
    #[test]
    fn translate_cursor_moved_zero_scale_falls_back_to_identity() {
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let event = winit::event::WindowEvent::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(200.0, 100.0),
        };
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            0.0,
        );
        let pos = out
            .iter()
            .find_map(|e| match e {
                UiEvent::MouseMove { pos, .. } => Some(*pos),
                _ => None,
            })
            .expect("CursorMoved should emit a MouseMove even at scale 0");
        // inv_scale fell back to 1.0 — coords pass through, no divide-by-zero.
        assert!(
            (pos.x - 200.0).abs() < 0.001,
            "scale_factor=0 must fall back to inv_scale=1.0 → x passes through \
             as 200.0, got {} (a divide-by-zero would yield inf/NaN)",
            pos.x
        );
        assert!(
            (pos.y - 100.0).abs() < 0.001,
            "scale_factor=0 must fall back to inv_scale=1.0 → y passes through \
             as 100.0, got {}",
            pos.y
        );
        // Belt-and-braces: neither coordinate is NaN/inf (the failure mode
        // an unguarded `1.0 / 0.0` would produce).
        assert!(
            pos.x.is_finite() && pos.y.is_finite(),
            "fallback coords must be finite, got ({}, {})",
            pos.x,
            pos.y
        );
    }

    /// Unit test of the `PendingDrops` push/drain BUFFERING primitive in
    /// isolation. NOTE: this pins only the primitive — it does NOT exercise
    /// `translate()`, which owns the flush-TIMING decision (the
    /// `W::HoveredFile` / `W::DroppedFile` arms). The coalescing-through-
    /// `translate()` invariant (rustdoc `event_translate.rs:25-32`;
    /// the `Vec<PathBuf>` payload) is guarded by
    /// [`translate_per_path_file_events_buffer_and_cursor_moved_never_drains`]
    /// plus the handler-level flush witness in `app.rs`, which are the actual
    /// contract guards. This primitive test cannot catch the translate arms'
    /// flush-timing decisions.
    #[test]
    fn pending_drops_buffer_then_drain() {
        let pd = PendingDrops::new();
        pd.push_hover(PathBuf::from("/tmp/a"));
        pd.push_hover(PathBuf::from("/tmp/b"));
        let pos = Point::new(10.0, 20.0);
        match pd.drain_hover(pos) {
            Some(UiEvent::FileHovered { paths, pos: p }) => {
                assert_eq!(paths.len(), 2);
                assert_eq!(p, pos);
            }
            other => panic!("expected FileHovered, got {other:?}"),
        }
        // Subsequent drain returns None.
        assert!(pd.drain_hover(pos).is_none());
    }

    #[test]
    fn pending_drops_clear_hover_drops_them_silently() {
        let pd = PendingDrops::new();
        pd.push_hover(PathBuf::from("/tmp/a"));
        pd.clear_hover();
        assert!(pd.drain_hover(Point::new(0.0, 0.0)).is_none());
    }

    #[test]
    fn pending_drops_drop_path_emits_filedrop() {
        let pd = PendingDrops::new();
        pd.push_drop(PathBuf::from("/tmp/x"));
        let pos = Point::new(100.0, 200.0);
        match pd.drain_drop(pos) {
            Some(UiEvent::FileDrop { paths, pos: p }) => {
                assert_eq!(paths, vec![PathBuf::from("/tmp/x")]);
                assert_eq!(p, pos);
            }
            other => panic!("expected FileDrop, got {other:?}"),
        }
    }

    /// Multi-path batch coalescing.
    /// winit delivers ONE `HoveredFile(path)` per file in a
    /// multi-path drag; `PendingDrops` accumulates all paths into ONE
    /// `UiEvent::FileHovered` and ONE `UiEvent::FileDrop`. Pins the
    /// coalescing contract the module rustdoc states
    /// (`event_translate.rs:25-32`).
    // SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=PendingDrops accumulates multiple push_hover/push_drop into a single drain_hover/drain_drop emission with paths.len()==N
    #[test]
    fn pending_drops_multi_path_batch_coalesces_into_single_emission() {
        let pd = PendingDrops::new();
        // Hover phase: three paths arrive one-at-a-time per winit's
        // per-path `HoveredFile(path)` semantic.
        pd.push_hover(PathBuf::from("/tmp/a"));
        pd.push_hover(PathBuf::from("/tmp/b"));
        pd.push_hover(PathBuf::from("/tmp/c"));
        let hover_pos = Point::new(50.0, 50.0);
        match pd.drain_hover(hover_pos) {
            Some(UiEvent::FileHovered { paths, pos }) => {
                assert_eq!(
                    paths.len(),
                    3,
                    "multi-path hover should coalesce into ONE FileHovered \
                     with paths.len() == 3 (got {})",
                    paths.len()
                );
                assert_eq!(paths[0], PathBuf::from("/tmp/a"));
                assert_eq!(paths[1], PathBuf::from("/tmp/b"));
                assert_eq!(paths[2], PathBuf::from("/tmp/c"));
                assert_eq!(pos, hover_pos);
            }
            other => panic!("expected single FileHovered with 3 paths, got {other:?}"),
        }
        // After drain, the buffer is empty (no double-emission).
        assert!(
            pd.drain_hover(hover_pos).is_none(),
            "second drain_hover should return None — the buffer drained \
             on the first call (double-emission would break PLAN §8.5 #14)"
        );

        // Drop phase: same coalescing contract.
        pd.push_drop(PathBuf::from("/tmp/a"));
        pd.push_drop(PathBuf::from("/tmp/b"));
        pd.push_drop(PathBuf::from("/tmp/c"));
        let drop_pos = Point::new(100.0, 200.0);
        match pd.drain_drop(drop_pos) {
            Some(UiEvent::FileDrop { paths, pos }) => {
                assert_eq!(
                    paths.len(),
                    3,
                    "multi-path drop should coalesce into ONE FileDrop \
                     with paths.len() == 3 (got {})",
                    paths.len()
                );
                assert_eq!(paths[0], PathBuf::from("/tmp/a"));
                assert_eq!(paths[1], PathBuf::from("/tmp/b"));
                assert_eq!(paths[2], PathBuf::from("/tmp/c"));
                assert_eq!(pos, drop_pos);
            }
            other => panic!("expected single FileDrop with 3 paths, got {other:?}"),
        }
        assert!(
            pd.drain_drop(drop_pos).is_none(),
            "second drain_drop should return None"
        );
    }

    /// **Per-path buffering THROUGH `translate()`** — `FileHovered` and
    /// `FileDrop` carry
    /// `Vec<PathBuf>`. A single user drag of N files surfaces from winit as
    /// N per-path `HoveredFile(path)` events; `translate()` must BUFFER every
    /// path without emitting (push-only), and — per the certification-panel
    /// blocker #1 fix — a `CursorMoved` with paths pending must NOT drain
    /// them either: `translate` is called per-window, so a queued mouseMoved
    /// over a SIBLING window would steal the batch and misroute FileDrop.
    /// The SOLE flush is `OpenAppHandler::flush_pending_drops` at the
    /// event-burst boundary (window-correct by construction; its
    /// coalescing/ordering/payload witness lives in `app.rs`). The buffered
    /// batch is verified here via a direct drain: all N paths, arrival order.
    // SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=translate() buffers N per-path winit HoveredFile/DroppedFile push-only and CursorMoved never drains them (sole flush = handler burst-boundary flush_pending_drops, witnessed in app.rs)
    #[test]
    fn translate_per_path_file_events_buffer_and_cursor_moved_never_drains() {
        use winit::event::WindowEvent as W;

        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();

        let cursor_moved = || W::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(50.0, 50.0),
        };

        // Hover phase: three per-path HoveredFile events emit NOTHING.
        for p in ["/tmp/a", "/tmp/b", "/tmp/c"] {
            let out = translate(
                &W::HoveredFile(PathBuf::from(p)),
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            );
            assert_eq!(
                out.iter().count(),
                0,
                "per-path HoveredFile must be push-only (no emission)"
            );
        }

        // A CursorMoved with the hover batch pending emits ONLY MouseMove —
        // no FileHovered (the no-drain rule that kills the cross-window
        // misroute). It still updates last_pos for the handler flush.
        let moved: Vec<UiEvent> = translate(
            &cursor_moved(),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert_eq!(moved.len(), 1, "CursorMoved emits exactly one event");
        assert!(
            matches!(moved[0], UiEvent::MouseMove { .. }),
            "CursorMoved with paths pending must emit ONLY MouseMove \
             (no drain — translate has no window identity); got {moved:?}"
        );

        // The buffered batch survives intact, in arrival order, and drains
        // exactly once.
        let pos = drops.last_pos();
        assert_eq!(pos, Point::new(50.0, 50.0), "CursorMoved updated last_pos");
        match drops.drain_hover(pos) {
            Some(UiEvent::FileHovered { paths, pos: p }) => {
                assert_eq!(
                    paths,
                    vec![
                        PathBuf::from("/tmp/a"),
                        PathBuf::from("/tmp/b"),
                        PathBuf::from("/tmp/c"),
                    ],
                    "all three paths buffered in arrival order"
                );
                assert_eq!(p, pos);
            }
            other => panic!("expected the full buffered FileHovered batch, got {other:?}"),
        }
        assert!(drops.drain_hover(pos).is_none(), "no double drain");

        // Drop phase: same push-only + no-drain contract.
        for p in ["/tmp/x", "/tmp/y"] {
            let out = translate(
                &W::DroppedFile(PathBuf::from(p)),
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            );
            assert_eq!(out.iter().count(), 0, "per-path DroppedFile is push-only");
        }
        let moved2: Vec<UiEvent> = translate(
            &cursor_moved(),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            moved2.len() == 1 && matches!(moved2[0], UiEvent::MouseMove { .. }),
            "CursorMoved with a drop batch pending must emit ONLY MouseMove; got {moved2:?}"
        );
        match drops.drain_drop(drops.last_pos()) {
            Some(UiEvent::FileDrop { paths, .. }) => assert_eq!(
                paths,
                vec![PathBuf::from("/tmp/x"), PathBuf::from("/tmp/y")],
                "both dropped paths buffered in arrival order"
            ),
            other => panic!("expected the full buffered FileDrop batch, got {other:?}"),
        }
    }

    /// Cancel hygiene (certification-panel advisory): a `HoveredFileCancelled`
    /// arriving while the hover batch is still PENDING (never flushed — the
    /// app never saw a `FileHovered`) must be SWALLOWED, not emitted as a
    /// dangling `FileHoveredCancelled`. Once the batch HAS been flushed
    /// (drained), the cancel must surface — the app saw the hover and needs
    /// the cancel to clear its feedback.
    // SEAM-TEST-TAXONOMY: cell=D8 x L7; kind=mechanism-witness; mechanism=HoveredFileCancelled is swallowed while the hover batch is pending-unflushed and emitted once the batch was drained (no dangling cancel)
    #[test]
    fn translate_cancel_swallowed_while_pending_emitted_after_flush() {
        use winit::event::WindowEvent as W;

        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();

        // Enter → cancel in the same burst: the hover batch never flushed,
        // so the cancel is swallowed (and the batch is cleared silently).
        let _ = translate(
            &W::HoveredFile(PathBuf::from("/tmp/a")),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        // (Unproducible under AppKit ordering, pinned structurally:) a stale
        // dropped path pending at cancel time must be cleared too — it must
        // never merge into the NEXT drag's flush.
        let _ = translate(
            &W::DroppedFile(PathBuf::from("/tmp/stale")),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let cancel_out = translate(
            &W::HoveredFileCancelled,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(
            cancel_out.iter().count(),
            0,
            "cancel with a pending-unflushed hover batch must be swallowed \
             (the app never saw FileHovered)"
        );
        assert!(
            drops.drain_hover(drops.last_pos()).is_none(),
            "the swallowed cancel must still clear the pending hover batch"
        );
        assert!(
            drops.drain_drop(drops.last_pos()).is_none(),
            "cancel clears any stale dropped batch (no merge into the next drag)"
        );

        // Enter → flush → cancel: the app saw FileHovered, so the cancel
        // must surface.
        let _ = translate(
            &W::HoveredFile(PathBuf::from("/tmp/b")),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert!(
            drops.drain_hover(drops.last_pos()).is_some(),
            "batch flushed (as the handler's burst-boundary flush would)"
        );
        let cancel_out2: Vec<UiEvent> = translate(
            &W::HoveredFileCancelled,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            cancel_out2.len() == 1 && matches!(cancel_out2[0], UiEvent::FileHoveredCancelled),
            "cancel after the hover was delivered must emit FileHoveredCancelled; \
             got {cancel_out2:?}"
        );
    }

    /// Security boundary (untrusted IME input): the
    /// 1 MiB composition cap must hold on the RAW `UiEvent::ImeComposition`
    /// payload — the string consumers actually feed into the text model —
    /// not just on the `ImeStateMachine`'s shadow copy. An oversize winit
    /// preedit must surface as [capped ImeComposition, ImeCompositionTruncated]
    /// with the cap landing on a UTF-8 char boundary.
    // SEAM-TEST-TAXONOMY: cell=D12 x L6; kind=mechanism-witness; mechanism=translate() enforces MAX_IME_COMPOSITION_BYTES on the raw Ime::Preedit payload at the winit→UiEvent boundary and emits the truncation event
    #[test]
    fn translate_preedit_caps_oversize_composition_at_boundary() {
        use crate::ime::MAX_IME_COMPOSITION_BYTES;
        use winit::event::WindowEvent as W;

        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();

        // Multi-byte payload straddling the cap: 'あ' is 3 bytes, so the cap
        // (a multiple of 1024, not of 3) falls mid-codepoint — the truncation
        // must snap DOWN to a char boundary, never split a codepoint.
        let oversize = "あ".repeat(MAX_IME_COMPOSITION_BYTES / 3 + 10);
        assert!(oversize.len() > MAX_IME_COMPOSITION_BYTES);

        let out: Vec<UiEvent> = translate(
            &W::Ime(winit::event::Ime::Preedit(oversize.clone(), Some((1, 1)))),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();

        assert_eq!(
            out.len(),
            2,
            "oversize preedit emits composition + truncation"
        );
        match &out[0] {
            UiEvent::ImeComposition { preedit, cursor } => {
                assert!(
                    preedit.len() <= MAX_IME_COMPOSITION_BYTES,
                    "preedit capped at {} bytes (got {})",
                    MAX_IME_COMPOSITION_BYTES,
                    preedit.len()
                );
                assert!(
                    preedit.is_char_boundary(preedit.len()),
                    "cap lands on a UTF-8 char boundary"
                );
                assert!(
                    std::str::from_utf8(preedit.as_bytes()).is_ok(),
                    "capped preedit stays valid UTF-8"
                );
                // The raw (1,1) cursor is mid-codepoint in 'あ…' — must be
                // snapped within the capped string.
                let (a, b) = cursor.expect("cursor preserved");
                assert!(
                    a <= b && b <= preedit.len(),
                    "cursor ordered + in-bounds after cap"
                );
                assert!(
                    preedit.is_char_boundary(a) && preedit.is_char_boundary(b),
                    "cursor endpoints snapped to char boundaries"
                );
            }
            other => panic!("first event must be the capped ImeComposition, got {other:?}"),
        }
        match &out[1] {
            UiEvent::ImeCompositionTruncated {
                original_len,
                truncated_len,
            } => {
                assert_eq!(*original_len, oversize.len());
                assert!(*truncated_len <= MAX_IME_COMPOSITION_BYTES);
                assert!(oversize.is_char_boundary(*truncated_len));
            }
            other => panic!("second event must be ImeCompositionTruncated, got {other:?}"),
        }

        // An in-cap preedit emits exactly one event, payload verbatim.
        let small: Vec<UiEvent> = translate(
            &W::Ime(winit::event::Ime::Preedit("こん".to_string(), Some((6, 6)))),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &small[..] {
            [UiEvent::ImeComposition { preedit, cursor }] => {
                assert_eq!(preedit, "こん", "in-cap preedit passes through verbatim");
                assert_eq!(*cursor, Some((6, 6)), "aligned in-bounds cursor untouched");
            }
            other => panic!("in-cap preedit must emit exactly one ImeComposition, got {other:?}"),
        }
    }

    /// Audit Rank 3, in-crate hardening (certification-panel blocker #5):
    /// the raw winit preedit cursor must be snapped to UTF-8 char boundaries
    /// and clamped in-bounds BEFORE entering `UiEvent::ImeComposition` —
    /// consumers (the widget runtime's caret placement) read this cursor RAW,
    /// and previously relied solely on openapp-text's defensive clamp, which
    /// teleports an over-range caret to end-of-model.
    // SEAM-TEST-TAXONOMY: cell=D12 x L6; kind=mechanism-witness; mechanism=translate() snaps the raw Ime::Preedit cursor to char boundaries and clamps it within the preedit before it enters the UiEvent
    #[test]
    fn translate_preedit_snaps_raw_cursor_to_char_boundary() {
        use winit::event::WindowEvent as W;

        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();

        // (preedit, raw cursor) → expected snapped cursor. "あ" = 3 bytes.
        type Case = (&'static str, (usize, usize), (usize, usize));
        let cases: &[Case] = &[
            ("あ", (1, 1), (0, 0)),   // mid-codepoint → snap down
            ("あ", (99, 99), (3, 3)), // over-range → clamp to len
            ("あい", (3, 4), (3, 3)), // end mid-codepoint → snap
            ("あい", (4, 1), (0, 0)), // reversed + misaligned → ordered + snapped
            ("ab", (1, 2), (1, 2)),   // already aligned → verbatim
        ];
        for &(preedit, raw, expected) in cases {
            let out: Vec<UiEvent> = translate(
                &W::Ime(winit::event::Ime::Preedit(preedit.to_string(), Some(raw))),
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::ImeComposition { cursor, .. }] => assert_eq!(
                    *cursor,
                    Some(expected),
                    "{preedit:?} raw cursor {raw:?} must snap to {expected:?}"
                ),
                other => panic!("expected one ImeComposition, got {other:?}"),
            }
        }

        // cursor: None passes through as None (no synthetic cursor).
        let none_out: Vec<UiEvent> = translate(
            &W::Ime(winit::event::Ime::Preedit("あ".to_string(), None)),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &none_out[..] {
            [UiEvent::ImeComposition { cursor, .. }] => {
                assert_eq!(*cursor, None, "absent cursor stays absent");
            }
            other => panic!("expected one ImeComposition, got {other:?}"),
        }
    }

    #[test]
    fn w5195_pointer_tables_pin_macos_linux_and_windows() {
        for (host, ctrl_secondary, expected) in [
            ("macos", true, MouseButton::Right),
            ("linux", false, MouseButton::Left),
            ("windows", false, MouseButton::Left),
        ] {
            assert_eq!(
                pointer_button_for_host(MouseButton::Left, Modifiers::CTRL, ctrl_secondary),
                expected,
                "{host}"
            );
            assert_eq!(
                pointer_button_for_host(MouseButton::Left, Modifiers::NONE, ctrl_secondary),
                MouseButton::Left,
                "{host}"
            );
            for button in [MouseButton::Right, MouseButton::Middle] {
                assert_eq!(
                    pointer_button_for_host(button, Modifiers::CTRL, ctrl_secondary),
                    button,
                    "{host}"
                );
            }
        }
    }

    #[test]
    fn w5195_ctrl_primary_is_classified_at_the_translation_edge() {
        let clicks = ClickCounter::new();
        let event = mouse_button_event(
            WindowId::MAIN,
            Point::new(10.0, 10.0),
            MouseButton::Left,
            true,
            Modifiers::CTRL,
            &clicks,
        );
        let expected = if cfg!(target_os = "macos") {
            MouseButton::Right
        } else {
            MouseButton::Left
        };
        assert!(
            matches!(event, UiEvent::MouseDown { button, .. } if button == expected),
            "the host translation must classify Ctrl-primary before any widget reads the press"
        );
    }

    #[test]
    fn translate_mouse_button_round_trips() {
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Left),
            MouseButton::Left
        );
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Right),
            MouseButton::Right
        );
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Middle),
            MouseButton::Middle
        );
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Back),
            MouseButton::Back
        );
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Forward),
            MouseButton::Forward
        );
        assert_eq!(
            translate_mouse_button(winit::event::MouseButton::Other(7)),
            MouseButton::Other(7)
        );
    }

    /// Audit Rank 6: `translate_modifiers` is the sole `cfg(target_os)` branch
    /// in the runtime and every cross-platform shortcut
    /// depends on it, yet it had no direct test. Concrete bits map 1:1; the
    /// virtual ACCELERATOR bit tracks the platform shortcut key (⌘ on macOS,
    /// ⌃ elsewhere).
    #[test]
    fn translate_modifiers_maps_concrete_bits_and_platform_accelerator() {
        use winit::keyboard::ModifiersState as M;

        // Concrete bits map 1:1.
        let all = translate_modifiers(M::SHIFT | M::CONTROL | M::ALT | M::SUPER);
        assert!(
            all.shift && all.ctrl && all.alt && all.cmd,
            "every concrete winit modifier must map to its OpenApp bit"
        );

        // Empty → all clear (incl. accelerator).
        let none = translate_modifiers(M::empty());
        assert!(
            !none.shift && !none.ctrl && !none.alt && !none.cmd && !none.accelerator,
            "no modifiers → all bits clear"
        );

        // The ONE cfg(target_os) branch: which concrete key is the accelerator.
        #[cfg(target_os = "macos")]
        {
            let sup = translate_modifiers(M::SUPER);
            assert!(
                sup.cmd && sup.accelerator && !sup.ctrl,
                "macOS: ⌘ (SUPER) sets the ACCELERATOR bit"
            );
            let ctl = translate_modifiers(M::CONTROL);
            assert!(
                ctl.ctrl && !ctl.accelerator,
                "macOS: ⌃ (CONTROL) must NOT set ACCELERATOR — ⌘ is the accelerator"
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            let ctl = translate_modifiers(M::CONTROL);
            assert!(
                ctl.ctrl && ctl.accelerator && !ctl.cmd,
                "non-macOS: ⌃ (CONTROL) sets the ACCELERATOR bit"
            );
            let sup = translate_modifiers(M::SUPER);
            assert!(
                sup.cmd && !sup.accelerator,
                "non-macOS: ⌘ (SUPER) must NOT set ACCELERATOR"
            );
        }
    }

    #[test]
    fn translate_key_named_to_openapp_named() {
        use winit::keyboard::{Key as Wk, NamedKey as Nk};
        assert_eq!(translate_key(&Wk::Named(Nk::Enter)), Key::Enter);
        assert_eq!(translate_key(&Wk::Named(Nk::Tab)), Key::Tab);
        assert_eq!(translate_key(&Wk::Named(Nk::Escape)), Key::Escape);
        assert_eq!(translate_key(&Wk::Named(Nk::F12)), Key::F12);
        assert_eq!(translate_key(&Wk::Named(Nk::ArrowLeft)), Key::ArrowLeft);
        // winit's `Super` (Cmd / Windows key) maps to OpenApp's `Meta`.
        assert_eq!(translate_key(&Wk::Named(Nk::Super)), Key::Meta);
    }

    #[test]
    fn translate_key_character_round_trips() {
        let key = translate_key(&winit::keyboard::Key::Character("a".into()));
        match key {
            Key::Character(s) => assert_eq!(s, "a"),
            other => panic!("expected Character, got {other:?}"),
        }
    }

    #[test]
    fn translate_key_dead_and_unidentified_named() {
        use winit::keyboard::Key as Wk;
        match translate_key(&Wk::Dead(None)) {
            Key::Named(s) => assert_eq!(s, "Dead"),
            other => panic!("expected Named(Dead), got {other:?}"),
        }
        match translate_key(&Wk::Unidentified(winit::keyboard::NativeKey::Unidentified)) {
            Key::Named(s) => assert_eq!(s, "Unidentified"),
            other => panic!("expected Named(Unidentified), got {other:?}"),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // K6 — headless-constructible arms previously untested.
    //
    // For the IGNORED arms, asserting `translate` returns `empty()` IS real
    // execution: it pins the v0.1 contract that the winit variant is
    // intentionally NOT surfaced through the `UiEvent` channel (each arm's
    // comment in `translate` names where the event is handled instead, or
    // why it is dropped). A future maker who wires one of these variants
    // into `UiEvent` must consciously flip the matching `*_is_ignored_v01`
    // test.
    //
    // NOT constructible headless in winit 0.30.13 (verified against the
    // crate source) and therefore NOT covered here:
    //   - `W::KeyboardInput` — `KeyEvent` has `pub(crate) platform_specific`
    //     (event.rs:655); the KeyDown/KeyUp/TextInput arms are exercised
    //     through `translate_key` directly + the pumped real-loop seam.
    //   - `W::ScaleFactorChanged` — `InnerSizeWriter` has a `pub(crate)`
    //     field and `pub(crate) fn new` (event.rs:980-988).
    //   - `W::ActivationTokenDone` — `AsyncRequestSerial` has a private
    //     field and `pub(crate) fn get` (event_loop.rs:617-624).
    // ─────────────────────────────────────────────────────────────────────

    /// Build the standard translate-call context (fresh modifier cell +
    /// empty pending-drop buffer + per-window cursor cache) used by the K6 arm
    /// tests below.
    fn fresh_ctx() -> (ModifierCell, PendingDrops, CursorPosCache, ClickCounter) {
        (
            ModifierCell::new(),
            PendingDrops::new(),
            CursorPosCache::new(),
            ClickCounter::new(),
        )
    }

    /// Assert a winit event translates to NOTHING (the ignored-arm
    /// contract) and report which event broke it.
    fn assert_ignored(event: winit::event::WindowEvent, why: &str) {
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let out = translate(
            &event,
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(
            out.iter().count(),
            0,
            "{event:?} must translate to no UiEvent in v0.1 ({why})"
        );
    }

    /// `CursorEntered` / `CursorLeft` map 1:1 onto `MouseEnter` /
    /// `MouseLeave` — the only two payload-free pointer-crossing events.
    #[test]
    fn translate_cursor_entered_and_left_map_to_mouse_enter_and_leave() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();

        let entered: Vec<UiEvent> = translate(
            &W::CursorEntered {
                device_id: winit::event::DeviceId::dummy(),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            matches!(&entered[..], [UiEvent::MouseEnter]),
            "CursorEntered must emit exactly MouseEnter, got {entered:?}"
        );

        let left: Vec<UiEvent> = translate(
            &W::CursorLeft {
                device_id: winit::event::DeviceId::dummy(),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            matches!(&left[..], [UiEvent::MouseLeave]),
            "CursorLeft must emit exactly MouseLeave, got {left:?}"
        );
    }

    /// The `MouseInput` arm: winit reports press/release with NO position,
    /// so `translate` must stamp the event with the last cursor position
    /// cached by `CursorMoved` (via `PendingDrops::last_pos`) plus the
    /// current modifier snapshot, and map Pressed→MouseDown /
    /// Released→MouseUp with the translated button.
    #[test]
    fn translate_mouse_input_stamps_last_cursor_pos_and_maps_press_release() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();

        // Prime the cached position through the production CursorMoved arm
        // (physical 80,60 at scale 2.0 → logical 40,30).
        let _ = translate(
            &W::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(80.0, 60.0),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            2.0,
        );

        let down: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            2.0,
        )
        .iter()
        .cloned()
        .collect();
        match &down[..] {
            [UiEvent::MouseDown {
                pos,
                button,
                modifiers: m,
                ..
            }] => {
                assert_eq!(*button, MouseButton::Left);
                assert_eq!(*m, Modifiers::NONE, "no ModifiersChanged seen yet");
                assert!(
                    (pos.x - 40.0).abs() < 0.001 && (pos.y - 30.0).abs() < 0.001,
                    "MouseDown must carry the LOGICAL cached cursor pos \
                     (40,30), got ({}, {})",
                    pos.x,
                    pos.y
                );
            }
            other => panic!("Pressed must emit exactly one MouseDown, got {other:?}"),
        }

        let up: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Released,
                button: winit::event::MouseButton::Right,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            2.0,
        )
        .iter()
        .cloned()
        .collect();
        match &up[..] {
            [UiEvent::MouseUp { pos, button, .. }] => {
                assert_eq!(*button, MouseButton::Right);
                assert!(
                    (pos.x - 40.0).abs() < 0.001 && (pos.y - 30.0).abs() < 0.001,
                    "MouseUp reuses the cached cursor pos"
                );
            }
            other => panic!("Released must emit exactly one MouseUp, got {other:?}"),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Bug #12 (CROSS-WINDOW-POS) witnesses.
    //
    // winit reports MouseInput / MouseWheel / PinchGesture / RotationGesture
    // with NO position. Before the per-window `CursorPosCache`, all four arms
    // stamped the event with `PendingDrops::last_pos()` — a SINGLE shared
    // instance updated only by `CursorMoved`. A position-less press / scroll /
    // gesture on window B with no fresh `CursorMoved` for B therefore stamped
    // it at window A's cursor position (or (0,0) if no window had ever moved).
    //
    // These witnesses drive the production `translate()` arms directly (the
    // event-translate seam the card names at :1453) with TWO window ids sharing
    // ONE cache, and assert each arm reads the TARGET window's own cached
    // position — never a sibling's, never a stale (0,0) when the window has its
    // own prior move.
    // ─────────────────────────────────────────────────────────────────────

    /// A second, non-MAIN window id for the cross-window witnesses.
    fn window_b() -> WindowId {
        WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap())
    }

    /// Prime a window's cached cursor position through the production
    /// `CursorMoved` arm (scale 1.0 → logical == physical).
    fn prime_cursor(
        window: WindowId,
        modifiers: &ModifierCell,
        drops: &PendingDrops,
        cursor: &CursorPosCache,
        x: f64,
        y: f64,
    ) {
        // CursorMoved never consults the click tracker — a throwaway is fine.
        let clicks = ClickCounter::new();
        let _ = translate(
            &winit::event::WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(x, y),
            },
            window,
            modifiers,
            drops,
            cursor,
            &clicks,
            1.0,
        );
    }

    /// **Bug #12 — MouseInput stamps the TARGET window's cached position, not a
    /// sibling's.** Move the cursor over window A (priming A's cache), then send
    /// a position-less `MouseInput` to window B with NO fresh `CursorMoved` for
    /// B. The `MouseDown` must carry B's OWN last-known position (here B's
    /// prior move), never A's.
    ///
    /// RED before the fix: the arm reads the shared `PendingDrops::last_pos()`,
    /// which holds A's (300,400) — so B's press is stamped at A's position.
    #[test]
    fn translate_mouse_input_uses_target_window_cursor_not_sibling() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let a = WindowId::MAIN;
        let b = window_b();

        // Give B its own earlier position, THEN move over A. The shared
        // last_pos now holds A's — but B's press must use B's (10,20).
        prime_cursor(b, &modifiers, &drops, &cursor, 10.0, 20.0);
        prime_cursor(a, &modifiers, &drops, &cursor, 300.0, 400.0);

        let down: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &down[..] {
            [UiEvent::MouseDown { pos, .. }] => {
                assert!(
                    (pos.x - 10.0).abs() < 0.001 && (pos.y - 20.0).abs() < 0.001,
                    "MouseDown on window B must carry B's own cached pos (10,20), \
                     NOT sibling A's (300,400); got ({}, {})",
                    pos.x,
                    pos.y
                );
            }
            other => panic!("expected one MouseDown, got {other:?}"),
        }

        // Sibling-unaffected: a press on A still uses A's (300,400).
        let down_a: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            a,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &down_a[..] {
            [UiEvent::MouseDown { pos, .. }] => assert!(
                (pos.x - 300.0).abs() < 0.001 && (pos.y - 400.0).abs() < 0.001,
                "A's press still uses A's own pos (300,400), got ({}, {})",
                pos.x,
                pos.y
            ),
            other => panic!("expected one MouseDown, got {other:?}"),
        }
    }

    /// Unknown first-touch presses cannot borrow a sibling position.
    #[test]
    fn translate_mouse_input_first_touch_is_unknown_not_sibling() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let a = WindowId::MAIN;
        let b = window_b();

        prime_cursor(a, &modifiers, &drops, &cursor, 300.0, 400.0);

        let down: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(down.is_empty(), "entry requires fresh native coordinates");
    }

    /// Entry invalidates stale coordinates and never borrows a sibling.
    #[test]
    fn translate_cursor_entered_requires_fresh_position_without_leaking() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let a = WindowId::MAIN;
        let b = window_b();

        // Entry requires fresh evidence even if A had an earlier position.
        prime_cursor(a, &modifiers, &drops, &cursor, 55.0, 66.0);
        let _ = translate(
            &W::CursorEntered {
                device_id: winit::event::DeviceId::dummy(),
            },
            a,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let down_a: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            a,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(down_a.is_empty(), "entry requires fresh native coordinates");

        // Entering B leaves coordinates unknown; no sibling inheritance.
        let _ = translate(
            &W::CursorEntered {
                device_id: winit::event::DeviceId::dummy(),
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let down_b: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(down_b.is_empty(), "a sibling must not supply coordinates");
    }

    /// **Bug #12 — the OTHER three position-less arms (Scroll/Magnify/Rotate)
    /// mirror the MouseInput fix.** paint↔hit-test↔damage↔cursor is a contract:
    /// every arm that stamps a position must read the SAME per-window cache, or
    /// the divergence re-appears on whichever arm was left behind. Drives all
    /// three against window B with sibling A primed to a different position.
    #[test]
    fn translate_wheel_pinch_rotate_use_target_window_cursor_not_sibling() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let a = WindowId::MAIN;
        let b = window_b();

        prime_cursor(b, &modifiers, &drops, &cursor, 11.0, 22.0);
        prime_cursor(a, &modifiers, &drops, &cursor, 900.0, 800.0);

        // MouseWheel → Scroll.
        let scroll: Vec<UiEvent> = translate(
            &W::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
                phase: winit::event::TouchPhase::Moved,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &scroll[..] {
            [UiEvent::Scroll { pos, .. }] => assert!(
                (pos.x - 11.0).abs() < 0.001 && (pos.y - 22.0).abs() < 0.001,
                "Scroll on B must use B's pos (11,22), not A's (900,800); got ({}, {})",
                pos.x,
                pos.y
            ),
            other => panic!("expected one Scroll, got {other:?}"),
        }

        // PinchGesture → Magnify.
        let mag: Vec<UiEvent> = translate(
            &W::PinchGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: 0.25,
                phase: winit::event::TouchPhase::Moved,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &mag[..] {
            [UiEvent::Magnify { pos, .. }] => assert!(
                (pos.x - 11.0).abs() < 0.001 && (pos.y - 22.0).abs() < 0.001,
                "Magnify on B must use B's pos (11,22), not A's; got ({}, {})",
                pos.x,
                pos.y
            ),
            other => panic!("expected one Magnify, got {other:?}"),
        }

        // RotationGesture → Rotate.
        let rot: Vec<UiEvent> = translate(
            &W::RotationGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: 90.0,
                phase: winit::event::TouchPhase::Moved,
            },
            b,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &rot[..] {
            [UiEvent::Rotate { pos, .. }] => assert!(
                (pos.x - 11.0).abs() < 0.001 && (pos.y - 22.0).abs() < 0.001,
                "Rotate on B must use B's pos (11,22), not A's; got ({}, {})",
                pos.x,
                pos.y
            ),
            other => panic!("expected one Rotate, got {other:?}"),
        }
    }

    /// **Bug #12 — single-window apps are unchanged.** With only `WindowId::MAIN`
    /// in play, the per-window cache must behave exactly like the old shared
    /// `last_pos`: a press after a move stamps the moved position. Guards
    /// against a regression that scopes too narrowly and breaks the common case.
    #[test]
    fn translate_single_window_cursor_pos_unchanged() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let a = WindowId::MAIN;

        prime_cursor(a, &modifiers, &drops, &cursor, 42.0, 84.0);
        let down: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            a,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &down[..] {
            [UiEvent::MouseDown { pos, .. }] => assert!(
                (pos.x - 42.0).abs() < 0.001 && (pos.y - 84.0).abs() < 0.001,
                "single-window press uses the last move (42,84), got ({}, {})",
                pos.x,
                pos.y
            ),
            other => panic!("expected one MouseDown, got {other:?}"),
        }
    }

    /// **Bug #12 — `CursorPosCache::forget` drops a torn-down window's entry.**
    /// A forgotten window has unknown coordinates and cannot inherit the
    /// dead window's last position (mirrors native teardown).
    #[test]
    fn cursor_pos_cache_forget_drops_window_entry() {
        let cursor = CursorPosCache::new();
        let _clicks = ClickCounter::new();
        let a = WindowId::MAIN;
        let b = window_b();
        cursor.set(a, Point::new(7.0, 8.0));
        cursor.set(b, Point::new(100.0, 200.0));
        assert_eq!(cursor.get(a), Some(Point::new(7.0, 8.0)));

        cursor.forget(a);
        assert_eq!(
            cursor.get(a),
            None,
            "a forgotten window reports unknown coordinates"
        );
        // Forgetting A must not disturb B.
        assert_eq!(
            cursor.get(b),
            Some(Point::new(100.0, 200.0)),
            "forgetting A leaves B's cached position intact"
        );
    }

    /// `MouseWheel` line-delta normalization: winit `LineDelta` notch
    /// counts are converted to logical pixels at the conventional 16
    /// px/line; the event is stamped with the cached cursor position.
    #[test]
    fn translate_mouse_wheel_line_delta_converts_to_pixels() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();

        // Prime last_pos so the Scroll pos is non-default.
        let _ = translate(
            &W::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(12.0, 34.0),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );

        let out: Vec<UiEvent> = translate(
            &W::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(2.0, -1.5),
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            }] => {
                assert!(
                    (delta_x - (-32.0)).abs() < 0.001,
                    "2 notches × 16 px/line, winit-sign negated → -32 px, got {delta_x}"
                );
                assert!(
                    (delta_y - 24.0).abs() < 0.001,
                    "-1.5 notches × 16 px/line, winit-sign negated → +24 px, got {delta_y}"
                );
                assert!(
                    (pos.x - 12.0).abs() < 0.001 && (pos.y - 34.0).abs() < 0.001,
                    "Scroll is stamped with the cached cursor pos"
                );
            }
            other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
        }
    }

    /// GESTURE-PHASE CONTRACT (the scroll-latch ingredient): the translation
    /// forwards winit's `TouchPhase` onto `UiEvent::Scroll::phase` —
    /// `Started`/`Moved`/`Ended` verbatim, `Cancelled` folded into `Ended`
    /// (both close a gesture; the dispatcher's latch must survive neither).
    /// RED before the wiring: the `MouseWheel` arm destructured `phase` away
    /// with `..`, so the dispatcher had no gesture boundaries to latch on.
    #[test]
    fn translate_mouse_wheel_forwards_gesture_phase() {
        use winit::event::WindowEvent as W;

        for (winit_phase, want) in [
            (winit::event::TouchPhase::Started, ScrollPhase::Started),
            (winit::event::TouchPhase::Moved, ScrollPhase::Moved),
            (winit::event::TouchPhase::Ended, ScrollPhase::Ended),
            (winit::event::TouchPhase::Cancelled, ScrollPhase::Ended),
        ] {
            let (modifiers, drops, cursor, clicks) = fresh_ctx();
            // This test exercises spatial event payloads with a real prior move.
            prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
            let out: Vec<UiEvent> = translate(
                &W::MouseWheel {
                    device_id: winit::event::DeviceId::dummy(),
                    delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
                    phase: winit_phase,
                },
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::Scroll { phase, .. }] => assert_eq!(
                    *phase, want,
                    "winit {winit_phase:?} must forward as ScrollPhase::{want:?}"
                ),
                other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
            }
        }
    }

    /// DIRECTION CONTRACT (the two-finger-scroll fix). winit's scroll sign is
    /// the OPPOSITE of OpenApp's `UiEvent::Scroll` convention (winit positive =
    /// content-up / offset-decrease; OpenApp positive = scroll-DOWN / offset-
    /// advance). The translation MUST negate both axes so a natural swipe moves
    /// the content the way the user pushed. RED before the fix: winit `(_, -1.0)`
    /// (a downward wheel/swipe) would emit `delta_y = -16` (scroll UP — reversed).
    #[test]
    fn translate_mouse_wheel_negates_winit_sign_to_openapp_convention() {
        use winit::event::WindowEvent as W;

        // winit LineDelta y = -1.0 (a "downward" wheel roll in winit's sign) MUST
        // become OpenApp delta_y = +16 (scroll DOWN — offset advances). And winit
        // y = +1.0 MUST become OpenApp delta_y = -16 (scroll UP).
        for (winit_y, want_openapp_y) in [(-1.0_f32, 16.0_f32), (1.0_f32, -16.0_f32)] {
            let (modifiers, drops, cursor, clicks) = fresh_ctx();
            // This test exercises spatial event payloads with a real prior move.
            prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
            let out: Vec<UiEvent> = translate(
                &W::MouseWheel {
                    device_id: winit::event::DeviceId::dummy(),
                    delta: winit::event::MouseScrollDelta::LineDelta(0.0, winit_y),
                    phase: winit::event::TouchPhase::Moved,
                },
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::Scroll { delta_y, .. }] => assert!(
                    (delta_y - want_openapp_y).abs() < 0.001,
                    "winit y={winit_y} must normalize to OpenApp delta_y={want_openapp_y} \
                     (positive = scroll down); got {delta_y}"
                ),
                other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
            }
        }
    }

    /// `MouseWheel` pixel-delta passthrough: smooth-scroll `PixelDelta`
    /// values are already pixels and must NOT be multiplied by the
    /// px-per-line constant.
    #[test]
    fn translate_mouse_wheel_pixel_delta_passes_through_unscaled() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        // This test exercises spatial event payloads with a real prior move.
        prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);

        let out: Vec<UiEvent> = translate(
            &W::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::PixelDelta(
                    winit::dpi::PhysicalPosition::new(3.5, -7.25),
                ),
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::Scroll {
                delta_x, delta_y, ..
            }] => {
                assert!(
                    (delta_x - (-3.5)).abs() < 0.001 && (delta_y - 7.25).abs() < 0.001,
                    "PixelDelta is unscaled (no ×16) but winit-sign negated, got \
                     ({delta_x}, {delta_y})"
                );
            }
            other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
        }
    }

    /// `MouseWheel` pixel-delta is reported by winit in PHYSICAL pixels, but
    /// `UiEvent::Scroll` carries LOGICAL pixels (the same unit the `LineDelta`
    /// path produces via `× PIXELS_PER_LINE`, and the same unit the rest of
    /// the dispatch pipeline + widget bounds use after the `CursorMoved`
    /// logical-pixel conversion). On a retina display (`scale_factor = 2.0`) an
    /// unconverted passthrough scrolls 2× too fast. The arm MUST divide the
    /// physical delta by `scale_factor` (multiply by `inv_scale`) so the
    /// emitted `Scroll` delta is logical px.
    ///
    /// RED before the fix: the `PixelDelta(p) => (p.x as f32, p.y as f32)`
    /// arm applies NO scale conversion, so at scale 2.0 the delta arrives
    /// doubled (physical, not logical).
    #[test]
    fn translate_mouse_wheel_pixel_delta_is_logical_under_retina_scale() {
        use winit::event::WindowEvent as W;

        // ── Retina (scale 2.0): physical 8.0 / -16.0 → logical 4.0 / -8.0 ──
        {
            let (modifiers, drops, cursor, clicks) = fresh_ctx();
            // This test exercises spatial event payloads with a real prior move.
            prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
            let out: Vec<UiEvent> = translate(
                &W::MouseWheel {
                    device_id: winit::event::DeviceId::dummy(),
                    delta: winit::event::MouseScrollDelta::PixelDelta(
                        winit::dpi::PhysicalPosition::new(8.0, -16.0),
                    ),
                    phase: winit::event::TouchPhase::Moved,
                },
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                2.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::Scroll {
                    delta_x, delta_y, ..
                }] => {
                    assert!(
                        (delta_x - (-4.0)).abs() < 0.001 && (delta_y - 8.0).abs() < 0.001,
                        "PixelDelta is physical px; at scale 2.0 the Scroll delta \
                         must be logical (physical / 2), winit-sign negated = (-4.0, 8.0), got \
                         ({delta_x}, {delta_y})"
                    );
                }
                other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
            }
        }

        // ── Non-retina (scale 1.0): physical == logical, passthrough holds ──
        {
            let (modifiers, drops, cursor, clicks) = fresh_ctx();
            // This test exercises spatial event payloads with a real prior move.
            prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
            let out: Vec<UiEvent> = translate(
                &W::MouseWheel {
                    device_id: winit::event::DeviceId::dummy(),
                    delta: winit::event::MouseScrollDelta::PixelDelta(
                        winit::dpi::PhysicalPosition::new(3.5, -7.25),
                    ),
                    phase: winit::event::TouchPhase::Moved,
                },
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                1.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::Scroll {
                    delta_x, delta_y, ..
                }] => {
                    assert!(
                        (delta_x - (-3.5)).abs() < 0.001 && (delta_y - 7.25).abs() < 0.001,
                        "at scale 1.0 logical == physical (magnitude), winit-sign negated, got ({delta_x}, {delta_y})"
                    );
                }
                other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
            }
        }

        // ── LineDelta path unaffected by scale: 2 notches × 16 = 32 logical ──
        {
            let (modifiers, drops, cursor, clicks) = fresh_ctx();
            // This test exercises spatial event payloads with a real prior move.
            prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
            let out: Vec<UiEvent> = translate(
                &W::MouseWheel {
                    device_id: winit::event::DeviceId::dummy(),
                    delta: winit::event::MouseScrollDelta::LineDelta(2.0, -1.0),
                    phase: winit::event::TouchPhase::Moved,
                },
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                2.0,
            )
            .iter()
            .cloned()
            .collect();
            match &out[..] {
                [UiEvent::Scroll {
                    delta_x, delta_y, ..
                }] => {
                    assert!(
                        (delta_x - (-32.0)).abs() < 0.001 && (delta_y - 16.0).abs() < 0.001,
                        "LineDelta already produces logical px (× 16) and must NOT \
                         be re-scaled; winit-sign negated → (-32.0, 16.0), got ({delta_x}, {delta_y})"
                    );
                }
                other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
            }
        }
    }

    /// `MouseWheel` stamps the live modifier snapshot onto `Scroll`, exactly
    /// like the `MouseDown`/`MouseMove`/`KeyDown` arms — so a widget can tell
    /// plain scroll from accelerator-scroll (`Cmd`/`Ctrl`+scroll) without a
    /// side channel. Binding `modifiers: m` (no `..`) also pins that `Scroll`
    /// carries the field. RED if the arm stamps `Modifiers::NONE` instead of
    /// `modifiers.current()`.
    #[test]
    fn translate_mouse_wheel_stamps_held_modifiers() {
        use winit::event::WindowEvent as W;
        use winit::keyboard::ModifiersState;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        // This test exercises spatial event payloads with a real prior move.
        prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);

        // Hold SHIFT (a platform-independent bit), then scroll.
        let _ = translate(
            &W::ModifiersChanged(winit::event::Modifiers::from(ModifiersState::SHIFT)),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let out: Vec<UiEvent> = translate(
            &W::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::Scroll { modifiers: m, .. }] => {
                assert!(
                    m.shift,
                    "Scroll must carry the held SHIFT modifier, got {m:?}"
                );
            }
            other => panic!("MouseWheel must emit exactly one Scroll, got {other:?}"),
        }
    }

    /// The `ModifiersChanged` arm — constructible after all:
    /// `winit::event::Modifiers` implements `From<ModifiersState>`
    /// (winit-0.30.13 event.rs:724). The real state change updates the one
    /// shared cell and emits its matching nonspatial event. Subsequent input
    /// must carry exactly the same snapshot; no pointer motion is fabricated.
    #[test]
    fn translate_modifiers_changed_emits_exact_snapshot_and_next_event_carries_it() {
        use winit::event::WindowEvent as W;
        use winit::keyboard::ModifiersState;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        // This test exercises spatial event payloads with a real prior move.
        prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
        assert_eq!(modifiers.current(), Modifiers::NONE);

        let out = translate(
            &W::ModifiersChanged(winit::event::Modifiers::from(ModifiersState::SHIFT)),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert!(matches!(out.iter().collect::<Vec<_>>().as_slice(),
            [UiEvent::ModifiersChanged { modifiers: m }] if *m == Modifiers::SHIFT));
        assert!(
            modifiers.current().shift,
            "the shared cell must hold the new snapshot"
        );

        // The next event threads the snapshot through `modifiers.current()`.
        let down: Vec<UiEvent> = translate(
            &W::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &down[..] {
            [UiEvent::MouseDown { modifiers: m, .. }] => {
                assert!(m.shift, "MouseDown after ModifiersChanged carries SHIFT");
            }
            other => panic!("expected one MouseDown, got {other:?}"),
        }

        // Releasing all modifiers clears the cell again.
        let _ = translate(
            &W::ModifiersChanged(winit::event::Modifiers::from(ModifiersState::empty())),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(
            modifiers.current(),
            Modifiers::NONE,
            "an empty ModifiersChanged snapshot resets the cell"
        );
    }

    /// `Ime::Commit` carries the committed text verbatim into
    /// `UiEvent::ImeCommit` (no cap on this path — the cap is a
    /// preedit-boundary contract; commits are final OS-vetted strings).
    #[test]
    fn translate_ime_commit_carries_text_verbatim() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();

        let out: Vec<UiEvent> = translate(
            &W::Ime(winit::event::Ime::Commit("日本語".to_string())),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::ImeCommit { text }] => assert_eq!(text, "日本語"),
            other => panic!("Ime::Commit must emit exactly one ImeCommit, got {other:?}"),
        }
    }

    /// **The Enabled/Disabled split.**
    ///
    /// `Ime::Enabled` stays a no-op: enablement is the runtime's
    /// focus-managed `set_ime_allowed` request, not this OS ack. `Ime::Disabled`
    /// is now SURFACED as [`UiEvent::ImeDisabled`] so the runtime can settle
    /// its `ImeStateMachine` (`on_disabled()`) + cancel any in-flight preedit —
    /// dropping it would skip both (state-machine work would never run on an
    /// OS disable, stranding a mid-composition machine/model).
    #[test]
    fn translate_ime_enabled_ignored_disabled_emits_event() {
        use winit::event::WindowEvent as W;
        // Enabled — still a no-op.
        assert_ignored(
            W::Ime(winit::event::Ime::Enabled),
            "IME enable is the runtime's focus-managed set_ime_allowed request, \
             not a UiEvent",
        );
        // Disabled — now exactly one UiEvent::ImeDisabled.
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        let out: Vec<UiEvent> = translate(
            &W::Ime(winit::event::Ime::Disabled),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            matches!(&out[..], [UiEvent::ImeDisabled]),
            "Ime::Disabled → exactly one UiEvent::ImeDisabled, got {out:?}"
        );
    }

    /// `Focused(bool)` maps onto the FocusGained / FocusLost pair.
    #[test]
    fn translate_focused_maps_to_focus_gained_and_lost() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();

        let gained: Vec<UiEvent> = translate(
            &W::Focused(true),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            matches!(&gained[..], [UiEvent::FocusGained]),
            "Focused(true) → FocusGained, got {gained:?}"
        );

        let lost: Vec<UiEvent> = translate(
            &W::Focused(false),
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            matches!(&lost[..], [UiEvent::FocusLost]),
            "Focused(false) → FocusLost, got {lost:?}"
        );
    }

    /// `Resized` is handled by `OpenAppHandler::window_event` directly (it
    /// must resize the softbuffer surface before dispatching
    /// `UiEvent::Resize`), so the translator drops it.
    #[test]
    fn translate_resized_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::Resized(winit::dpi::PhysicalSize::new(800, 600)),
            "handled by OpenAppHandler::window_event, not the translator",
        );
    }

    /// `CloseRequested` is handled by `OpenAppHandler::window_event` (the
    /// window's `ClosePolicy`, then the app's `QuitPolicy` for the last
    /// window) and `Destroyed` follows that close; neither reaches the
    /// `UiEvent` channel.
    #[test]
    fn translate_close_requested_and_destroyed_are_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::CloseRequested,
            "handled by OpenAppHandler::window_event through ClosePolicy / QuitPolicy",
        );
        assert_ignored(
            winit::event::WindowEvent::Destroyed,
            "follows a close OpenAppHandler::window_event already performed",
        );
    }

    /// `Occluded` feeds the wake-policy state machine, not
    /// the `UiEvent` channel — both polarities are dropped here.
    #[test]
    fn translate_occluded_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::Occluded(true),
            "wake-policy input, not a UiEvent",
        );
        assert_ignored(
            winit::event::WindowEvent::Occluded(false),
            "wake-policy input, not a UiEvent",
        );
    }

    /// `Moved`: window position has no `UiEvent` consumer.
    #[test]
    fn translate_moved_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::Moved(winit::dpi::PhysicalPosition::new(10, 20)),
            "window position is not exposed in UiEvent v0.1",
        );
    }

    /// `ThemeChanged`: theme flows through `openapp-style`, not `UiEvent`.
    #[test]
    fn translate_theme_changed_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Light),
            "theme changes flow through openapp-style",
        );
        assert_ignored(
            winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Dark),
            "theme changes flow through openapp-style",
        );
    }

    /// `Touch`: the `UiEvent` enum has no touch variants. Every phase is
    /// dropped.
    #[test]
    #[cfg(not(target_os = "linux"))]
    fn translate_touch_is_ignored_v01() {
        use winit::event::TouchPhase as P;
        for phase in [P::Started, P::Moved, P::Ended, P::Cancelled] {
            assert_ignored(
                winit::event::WindowEvent::Touch(winit::event::Touch {
                    device_id: winit::event::DeviceId::dummy(),
                    phase,
                    location: winit::dpi::PhysicalPosition::new(5.0, 6.0),
                    force: Some(winit::event::Force::Normalized(0.5)),
                    id: 1,
                }),
                "touch is v0.2+ per ARCH §5.1",
            );
        }
    }

    /// Trackpad PAN / double-tap / pressure are ignored. (Pinch +
    /// rotation were PROMOTED to `Magnify` / `Rotate` — see the two tests
    /// below; `Touch` is covered by the touch-ignored test above.)
    #[test]
    fn translate_pan_doubletap_pressure_ignored_v01() {
        use winit::event::WindowEvent as W;
        let did = winit::event::DeviceId::dummy();
        let why = "pan / double-tap / pressure are v0.2+ per ARCH §5.1";
        assert_ignored(
            W::PanGesture {
                device_id: did,
                delta: winit::dpi::PhysicalPosition::new(1.0f32, -2.0f32),
                phase: winit::event::TouchPhase::Moved,
            },
            why,
        );
        assert_ignored(W::DoubleTapGesture { device_id: did }, why);
        assert_ignored(
            W::TouchpadPressure {
                device_id: did,
                pressure: 0.8,
                stage: 2,
            },
            why,
        );
    }

    /// Trackpad PINCH → `Magnify`: the scale delta is carried (cast to
    /// f32), the gesture is stamped with the cached cursor pos + live
    /// modifiers, and a non-finite winit delta DROPS the gesture rather than
    /// poisoning a downstream viewport.
    #[test]
    fn translate_pinch_promoted_to_magnify_v01() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        // Prime last_pos so Magnify carries a non-default focal point.
        let _ = translate(
            &W::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(40.0, 25.0),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let out: Vec<UiEvent> = translate(
            &W::PinchGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: 0.25,
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::Magnify { pos, delta, .. }] => {
                assert!(
                    (delta - 0.25).abs() < 1e-6,
                    "scale delta carried, got {delta}"
                );
                assert!(
                    (pos.x - 40.0).abs() < 0.001 && (pos.y - 25.0).abs() < 0.001,
                    "Magnify stamped with the cached cursor pos, got {pos:?}"
                );
            }
            other => panic!("PinchGesture must emit exactly one Magnify, got {other:?}"),
        }
        // A non-finite winit delta is dropped (no event).
        let nan_out = translate(
            &W::PinchGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: f64::NAN,
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(nan_out.iter().count(), 0, "a NaN pinch delta is dropped");
    }

    /// Trackpad ROTATION → `Rotate`: winit's DEGREES delta is converted
    /// to radians so the framework speaks one rotation unit; pos + modifiers
    /// stamped; a non-finite delta is dropped.
    #[test]
    fn translate_rotation_promoted_to_rotate_v01() {
        use winit::event::WindowEvent as W;
        let (modifiers, drops, cursor, clicks) = fresh_ctx();
        // This test exercises spatial event payloads with a real prior move.
        prime_cursor(WindowId::MAIN, &modifiers, &drops, &cursor, 12.0, 34.0);
        let out: Vec<UiEvent> = translate(
            &W::RotationGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: 90.0, // degrees
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        match &out[..] {
            [UiEvent::Rotate { delta, .. }] => {
                assert!(
                    (delta - std::f32::consts::FRAC_PI_2).abs() < 1e-5,
                    "90° converts to π/2 radians, got {delta}"
                );
            }
            other => panic!("RotationGesture must emit exactly one Rotate, got {other:?}"),
        }
        let inf_out = translate(
            &W::RotationGesture {
                device_id: winit::event::DeviceId::dummy(),
                delta: f32::INFINITY,
                phase: winit::event::TouchPhase::Moved,
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        assert_eq!(
            inf_out.iter().count(),
            0,
            "a non-finite rotation delta is dropped"
        );
    }

    /// `AxisMotion`: high-frequency analog axis data is not surfaced.
    #[test]
    fn translate_axis_motion_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::AxisMotion {
                device_id: winit::event::DeviceId::dummy(),
                axis: 0,
                value: 0.7,
            },
            "analog axis motion is not surfaced in v0.1",
        );
    }

    /// `RedrawRequested` is handled by `OpenAppHandler::window_event`
    /// (calls `App::draw`), never dispatched as a `UiEvent`.
    #[test]
    fn translate_redraw_requested_is_ignored_v01() {
        assert_ignored(
            winit::event::WindowEvent::RedrawRequested,
            "handled by OpenAppHandler::window_event via App::draw",
        );
    }

    /// K6 — the `translate_key` named-key arms the earlier spot-check
    /// tests don't reach: every remaining explicit 1:1 mapping in the
    /// match. (Enter/Tab/Escape/F12/ArrowLeft/Super are pinned by
    /// `translate_key_named_to_openapp_named` above.)
    #[test]
    fn translate_key_maps_every_remaining_explicit_named_variant() {
        use winit::keyboard::{Key as Wk, NamedKey as Nk};
        let cases: &[(Nk, Key)] = &[
            (Nk::Space, Key::Space),
            (Nk::Backspace, Key::Backspace),
            (Nk::Delete, Key::Delete),
            (Nk::ArrowRight, Key::ArrowRight),
            (Nk::ArrowUp, Key::ArrowUp),
            (Nk::ArrowDown, Key::ArrowDown),
            (Nk::Home, Key::Home),
            (Nk::End, Key::End),
            (Nk::PageUp, Key::PageUp),
            (Nk::PageDown, Key::PageDown),
            (Nk::Insert, Key::Insert),
            (Nk::F1, Key::F1),
            (Nk::F2, Key::F2),
            (Nk::F3, Key::F3),
            (Nk::F4, Key::F4),
            (Nk::F5, Key::F5),
            (Nk::F6, Key::F6),
            (Nk::F7, Key::F7),
            (Nk::F8, Key::F8),
            (Nk::F9, Key::F9),
            (Nk::F10, Key::F10),
            (Nk::F11, Key::F11),
            (Nk::F13, Key::F13),
            (Nk::F14, Key::F14),
            (Nk::F15, Key::F15),
            (Nk::F16, Key::F16),
            (Nk::F17, Key::F17),
            (Nk::F18, Key::F18),
            (Nk::F19, Key::F19),
            (Nk::F20, Key::F20),
            (Nk::F21, Key::F21),
            (Nk::F22, Key::F22),
            (Nk::F23, Key::F23),
            (Nk::F24, Key::F24),
            (Nk::Shift, Key::Shift),
            (Nk::Control, Key::Ctrl),
            (Nk::Alt, Key::Alt),
            (Nk::Meta, Key::Meta),
            (Nk::CapsLock, Key::CapsLock),
            (Nk::NumLock, Key::NumLock),
            (Nk::ScrollLock, Key::ScrollLock),
            (Nk::PrintScreen, Key::PrintScreen),
            (Nk::Pause, Key::Pause),
            (Nk::ContextMenu, Key::ContextMenu),
        ];
        for (winit_key, expected) in cases {
            assert_eq!(
                translate_key(&Wk::Named(*winit_key)),
                *expected,
                "Named({winit_key:?}) must map 1:1"
            );
        }
    }

    /// The `translate_key` fall-through: winit `NamedKey`s with no
    /// OpenApp counterpart (media keys etc.) surface as `Key::Named`
    /// carrying the variant's Debug label.
    #[test]
    fn translate_key_unmapped_named_falls_back_to_debug_label() {
        use winit::keyboard::{Key as Wk, NamedKey as Nk};
        match translate_key(&Wk::Named(Nk::MediaPlayPause)) {
            Key::Named(s) => assert_eq!(s, "MediaPlayPause"),
            other => panic!("expected Named(MediaPlayPause), got {other:?}"),
        }
        match translate_key(&Wk::Named(Nk::Copy)) {
            Key::Named(s) => assert_eq!(s, "Copy"),
            other => panic!("expected Named(Copy), got {other:?}"),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ClickCounter unit tests — deterministic (synthetic Instants, no sleeps).
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod text_input_payload_tests {
    use super::text_input_payload;
    use crate::Modifiers;
    use openapp_geo::Platform;

    /// What the press types, for a rule every platform shares.
    fn typed(text: Option<&str>, mods: Modifiers) -> Option<String> {
        let [mac, windows, linux] = [Platform::MacOs, Platform::Windows, Platform::Linux]
            .map(|platform| text_input_payload(text, mods, platform));
        assert_eq!((&mac, &mac), (&windows, &linux));
        mac
    }

    #[test]
    fn plain_letter_forwards() {
        assert_eq!(
            typed(Some("a"), Modifiers::NONE),
            Some("a".to_string()),
            "a bare printable keystroke is text"
        );
    }

    #[test]
    fn shift_uppercase_forwards() {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            typed(Some("A"), shift),
            Some("A".to_string()),
            "Shift produces uppercase text, not a shortcut"
        );
    }

    #[test]
    fn option_accented_char_forwards() {
        // macOS Option+e then e → "é": Alt/Option is a text producer.
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            text_input_payload(Some("é"), alt, Platform::MacOs),
            Some("é".to_string()),
            "Option-composed characters are legitimate text"
        );
    }

    #[test]
    fn alt_letter_types_nothing_off_macos() {
        // Alt+F opens the File menu. winit reports the text "f" with it, which
        // must not land in the field that has the focus. An AltGr character
        // comes without the Alt modifier there.
        for platform in [Platform::Windows, Platform::Linux] {
            assert_eq!(
                text_input_payload(Some("f"), Modifiers::ALT, platform),
                None
            );
            let shift_alt = Modifiers {
                shift: true,
                ..Modifiers::ALT
            };
            assert_eq!(text_input_payload(Some("F"), shift_alt, platform), None);
            assert_eq!(
                text_input_payload(Some("@"), Modifiers::NONE, platform),
                Some("@".to_string())
            );
        }
    }

    #[test]
    fn cmd_letter_suppressed() {
        // The headline fix: Cmd+A (winit still reports text "a") must NOT
        // become a TextInput, or it overwrites the just-select-all'd document.
        let cmd = Modifiers {
            cmd: true,
            accelerator: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            typed(Some("a"), cmd),
            None,
            "Cmd+letter is a shortcut, never text"
        );
    }

    #[test]
    fn ctrl_letter_suppressed() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            typed(Some("c"), ctrl),
            None,
            "Ctrl+letter is a shortcut/control, never text"
        );
    }

    #[test]
    fn accelerator_only_suppressed() {
        // The platform sets `accelerator` alongside the concrete bit; guard on
        // it too so the suppression holds even if only the virtual bit is set.
        let accel = Modifiers {
            accelerator: true,
            ..Modifiers::NONE
        };
        assert_eq!(typed(Some("v"), accel), None);
    }

    #[test]
    fn control_chars_suppressed() {
        // Backspace / Enter / Tab arrive with control text; never forward it.
        assert_eq!(typed(Some("\u{8}"), Modifiers::NONE), None);
        assert_eq!(typed(Some("\r"), Modifiers::NONE), None);
        assert_eq!(typed(Some("\t"), Modifiers::NONE), None);
    }

    #[test]
    fn empty_and_absent_suppressed() {
        assert_eq!(typed(Some(""), Modifiers::NONE), None);
        assert_eq!(typed(None, Modifiers::NONE), None);
    }
}

#[cfg(test)]
mod click_counter_tests {
    use super::*;
    use openapp_clock::Instant;
    use openapp_geo::Point;
    use std::time::Duration;

    const P: Point = Point::new(100.0, 50.0);

    fn now() -> Instant {
        Instant::now()
    }

    #[test]
    fn rapid_same_spot_presses_count_1_2_3() {
        let c = ClickCounter::new();
        let t0 = now();
        assert_eq!(
            c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t0),
            1
        );
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Left,
                P,
                t0 + Duration::from_millis(120)
            ),
            2,
            "second press within the interval + slop continues the count"
        );
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Left,
                P,
                t0 + Duration::from_millis(240)
            ),
            3,
            "third press keeps continuing (triple-click)"
        );
    }

    #[test]
    fn interval_expiry_resets_to_1() {
        let c = ClickCounter::new();
        let t0 = now();
        assert_eq!(
            c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t0),
            1
        );
        // 1 ms past the interval — a fresh count. The gap is measured from the
        // PREVIOUS press, not the gesture start.
        let late = t0 + ClickCounter::INTERVAL + Duration::from_millis(1);
        assert_eq!(
            c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, late),
            1,
            "a press past the double-click interval starts over"
        );
    }

    #[test]
    fn slop_breach_resets_to_1() {
        let c = ClickCounter::new();
        let t0 = now();
        assert_eq!(
            c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t0),
            1
        );
        let moved = Point::new(P.x + ClickCounter::SLOP + 0.5, P.y);
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Left,
                moved,
                t0 + Duration::from_millis(100)
            ),
            1,
            "a press outside the slop box starts over (it's a click elsewhere, \
             not the second click of a double-click)"
        );
        // ...and wobble WITHIN the slop continues from the moved point.
        let wobble = Point::new(moved.x + 1.0, moved.y - 1.0);
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Left,
                wobble,
                t0 + Duration::from_millis(200)
            ),
            2
        );
    }

    #[test]
    fn different_button_or_window_resets_to_1() {
        let c = ClickCounter::new();
        let t0 = now();
        assert_eq!(
            c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t0),
            1
        );
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Right,
                P,
                t0 + Duration::from_millis(50)
            ),
            1,
            "a different button never continues the count"
        );
        assert_eq!(
            c.observe_press_at(
                WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap()),
                MouseButton::Left,
                P,
                t0 + Duration::from_millis(100)
            ),
            1,
            "a different window never continues the count"
        );
    }

    #[test]
    fn forget_clears_only_that_window() {
        let c = ClickCounter::new();
        let t0 = now();
        let _ = c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t0);
        c.forget(WindowId::MAIN);
        assert_eq!(
            c.observe_press_at(
                WindowId::MAIN,
                MouseButton::Left,
                P,
                t0 + Duration::from_millis(50)
            ),
            1,
            "forget() drops the pending count — a reused window id never \
             continues a dead window's double-click"
        );
    }

    #[test]
    fn count_saturates_never_wraps() {
        let c = ClickCounter::new();
        let mut t = now();
        let mut last = 0;
        for _ in 0..300 {
            t += Duration::from_millis(10);
            last = c.observe_press_at(WindowId::MAIN, MouseButton::Left, P, t);
        }
        assert_eq!(
            last,
            u8::MAX,
            "the count saturates at u8::MAX (no wrap to 0/1)"
        );
    }

    #[test]
    fn translate_stamps_click_count_through_the_mouse_input_arm() {
        // End-to-end through `translate`: two immediate presses at the cached
        // cursor position mint counts 1 then 2 (same wall-clock instant family;
        // no sleeps — both presses land far inside the 500 ms interval).
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let cursor = CursorPosCache::new();
        let clicks = ClickCounter::new();
        let _ = translate(
            &winit::event::WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(12.0, 34.0),
            },
            WindowId::MAIN,
            &modifiers,
            &drops,
            &cursor,
            &clicks,
            1.0,
        );
        let press = winit::event::WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state: winit::event::ElementState::Pressed,
            button: winit::event::MouseButton::Left,
        };
        let counts: Vec<u8> = (0..2)
            .map(|_| {
                let out = translate(
                    &press,
                    WindowId::MAIN,
                    &modifiers,
                    &drops,
                    &cursor,
                    &clicks,
                    1.0,
                );
                match out.first {
                    Some(UiEvent::MouseDown { click_count, .. }) => click_count,
                    other => panic!("expected MouseDown, got {other:?}"),
                }
            })
            .collect();
        assert_eq!(counts, vec![1, 2]);
    }

    /// **IME cap + cursor-snap CROSS-LAYER differential fuzz** (the
    /// end-to-end stateful IME fuzz capstone).
    ///
    /// The 1 MiB composition cap and the char-boundary cursor snap are each
    /// implemented TWICE — once in [`translate`] at the winit→`UiEvent`
    /// boundary (`event_translate.rs`, the consuming path) and once in
    /// [`crate::ime::ImeStateMachine::on_preedit`] (`ime.rs`, the shadow copy).
    /// These proptests drive the REAL `translate` and the REAL `on_preedit`
    /// against a shared adversarial-Unicode corpus and assert the two layers
    /// AGREE — the cap is applied exactly once (never double-counted) and both
    /// cursor-snap implementations produce byte-identical results.
    ///
    /// `translate` is `pub(crate)`, so this differential can only live in-crate
    /// (an integration test in `tests/` cannot reach it); it is the sole place
    /// that can exercise both real implementations side by side. Run density
    /// honours `PROPTEST_CASES` (repo default 32; the hardening run prefixes
    /// `PROPTEST_CASES=2048`).
    mod ime_cross_layer_differential_fuzz {
        use super::*;
        use crate::ime::{ImeState, ImeStateMachine, MAX_IME_COMPOSITION_BYTES};
        use proptest::prelude::*;
        use winit::event::Ime;
        use winit::event::WindowEvent as W;

        // Adversarial-Unicode fragments (the historical IME bug triggers):
        // astral emoji (surrogate pairs in UTF-16), ZWJ families, flag pairs,
        // combining marks, CJK, RTL, ASCII.
        const FRAGS: &[&str] = &[
            "a",
            "ab",
            "\u{3042}",                           // あ  3-byte CJK
            "\u{65e5}\u{672c}",                   // 日本 CJK
            "e\u{301}",                           // e + combining acute
            "\u{1f389}",                          // 🎉 astral 4-byte
            "\u{1f1ef}\u{1f1f5}",                 // 🇯🇵 regional-indicator flag
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}", // 🏳️‍🌈 ZWJ + VS16
            "\u{0645}\u{0631}\u{062d}",           // مرح Arabic RTL
        ];

        fn preedit_strategy() -> impl Strategy<Value = String> {
            prop::collection::vec(0..FRAGS.len(), 0..8)
                .prop_map(|idxs| idxs.into_iter().map(|i| FRAGS[i]).collect::<String>())
        }

        /// Run the REAL `translate` on `Ime::Preedit(preedit, cursor)` and
        /// collect the emitted `UiEvent`s.
        fn run_translate(preedit: &str, cursor: Option<(usize, usize)>) -> Vec<UiEvent> {
            let modifiers = ModifierCell::new();
            let drops = PendingDrops::new();
            let cursor_cache = CursorPosCache::new();
            let clicks = ClickCounter::new();
            translate(
                &W::Ime(Ime::Preedit(preedit.to_string(), cursor)),
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor_cache,
                &clicks,
                1.0,
            )
            .iter()
            .cloned()
            .collect()
        }

        proptest! {
            #![proptest_config(ProptestConfig::default())]

            /// **`cap_applied_exactly_once_across_layers`.** For an OVER-cap
            /// preedit (multibyte, so the cap falls mid-codepoint), `translate`
            /// truncates at the winit→`UiEvent` boundary and emits the capped
            /// `ImeComposition` + an `ImeCompositionTruncated`. Feeding that
            /// ALREADY-CAPPED preedit into a fresh `ImeStateMachine::on_preedit`
            /// must NOT truncate again — the cap is applied ONCE, not
            /// double-counted, and the state machine stores exactly the capped
            /// layer-1 preedit with the same snapped cursor.
            #[test]
            fn cap_applied_exactly_once_across_layers(
                base in preedit_strategy(),
                extra in 0usize..96,
                a in 0usize..(MAX_IME_COMPOSITION_BYTES + 8),
                b in 0usize..(MAX_IME_COMPOSITION_BYTES + 8),
            ) {
                // 'あ' is 3 bytes; the 1 MiB cap is not a multiple of 3, so the
                // cap boundary falls mid-codepoint and MUST snap down.
                let filler = "\u{3042}".repeat(MAX_IME_COMPOSITION_BYTES / 3 + 4 + extra);
                let preedit = format!("{base}{filler}");
                prop_assume!(preedit.len() > MAX_IME_COMPOSITION_BYTES);

                // Layer 1 — translate() at the winit→UiEvent boundary.
                let out = run_translate(&preedit, Some((a, b)));
                prop_assert_eq!(out.len(), 2, "over-cap preedit emits composition + truncation");

                let (l1_preedit, l1_cursor) = match &out[0] {
                    UiEvent::ImeComposition { preedit, cursor } => (preedit.clone(), *cursor),
                    other => {
                        return Err(TestCaseError::fail(format!("out[0] not ImeComposition: {other:?}")));
                    }
                };
                // Cap applied at layer 1: capped, on a char boundary, valid UTF-8.
                prop_assert!(l1_preedit.len() <= MAX_IME_COMPOSITION_BYTES, "layer-1 capped");
                prop_assert!(l1_preedit.is_char_boundary(l1_preedit.len()), "layer-1 boundary");
                match &out[1] {
                    UiEvent::ImeCompositionTruncated { original_len, truncated_len } => {
                        prop_assert_eq!(*original_len, preedit.len(), "reports original len");
                        prop_assert_eq!(*truncated_len, l1_preedit.len(), "reports capped len");
                        prop_assert!(preedit.is_char_boundary(*truncated_len), "cap on a boundary");
                    }
                    other => {
                        return Err(TestCaseError::fail(format!("out[1] not truncation: {other:?}")));
                    }
                }

                // Layer 2 — feed the ALREADY-CAPPED layer-1 preedit into the
                // state machine. It must NOT re-truncate (no double counting).
                let mut sm = ImeStateMachine::new();
                let _ = sm.on_preedit(&l1_preedit, l1_cursor);
                prop_assert!(
                    sm.take_truncation_event().is_none(),
                    "state machine re-truncated an already-capped preedit (cap double-counted)"
                );
                match sm.state() {
                    ImeState::Composing { preedit_text, cursor_range } => {
                        prop_assert_eq!(preedit_text, &l1_preedit, "machine stores the capped preedit verbatim");
                        if let Some(l1c) = l1_cursor {
                            prop_assert_eq!(*cursor_range, l1c, "layer-2 cursor equals the layer-1 snapped cursor");
                        }
                    }
                    other => {
                        return Err(TestCaseError::fail(format!("machine not Composing: {other:?}")));
                    }
                }
            }

            /// **`translate_vs_state_machine_cursor_snap_equivalence`.** For any
            /// IN-cap preedit and ANY raw `(a, b)` byte pair, the two independent
            /// char-boundary cursor-snap implementations — `translate`
            /// (`event_translate.rs:655`) and `on_preedit` (`ime.rs:306`) — must
            /// produce byte-IDENTICAL snapped cursors, and the agreed cursor is
            /// well-formed (ordered, in-bounds, both endpoints on char
            /// boundaries).
            #[test]
            fn translate_vs_state_machine_cursor_snap_equivalence(
                preedit in preedit_strategy(),
                a in 0usize..40,
                b in 0usize..40,
            ) {
                prop_assume!(!preedit.is_empty());
                // Corpus is always in-cap; assert so the differential is over the
                // pure snap path (no truncation splitting the comparison).
                prop_assert!(preedit.len() <= MAX_IME_COMPOSITION_BYTES);

                // Layer 1 — translate's cursor snap (single in-cap event).
                let out = run_translate(&preedit, Some((a, b)));
                prop_assert_eq!(out.len(), 1, "in-cap preedit emits exactly one event");
                let l1_cursor = match &out[0] {
                    UiEvent::ImeComposition { preedit: p, cursor } => {
                        prop_assert_eq!(p, &preedit, "in-cap preedit passes through verbatim");
                        match cursor {
                            Some(c) => *c,
                            None => {
                                return Err(TestCaseError::fail("translate dropped the cursor".to_string()));
                            }
                        }
                    }
                    other => {
                        return Err(TestCaseError::fail(format!("not ImeComposition: {other:?}")));
                    }
                };

                // Layer 2 — the state machine's cursor snap.
                let mut sm = ImeStateMachine::new();
                let _ = sm.on_preedit(&preedit, Some((a, b)));
                let l2_cursor = match sm.state() {
                    ImeState::Composing { cursor_range, .. } => *cursor_range,
                    other => {
                        return Err(TestCaseError::fail(format!("machine not Composing: {other:?}")));
                    }
                };

                // The two independent implementations MUST agree.
                prop_assert_eq!(
                    l1_cursor, l2_cursor,
                    "translate (event_translate.rs:655) and on_preedit (ime.rs:306) cursor snaps diverged"
                );
                // …and the agreed cursor is well-formed.
                let (c0, c1) = l1_cursor;
                prop_assert!(c0 <= c1 && c1 <= preedit.len(), "ordered + in-bounds");
                prop_assert!(
                    preedit.is_char_boundary(c0) && preedit.is_char_boundary(c1),
                    "both endpoints on char boundaries"
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "event_translate/pointer_readiness_tests.rs"]
mod pointer_readiness_tests;

/// Native releases without a coordinate must still end capture bookkeeping.
pub(crate) fn release_without_position(
    event: &winit::event::WindowEvent,
    facts: crate::PointerFacts,
) -> Option<MouseButton> {
    if facts.position.is_some() {
        return None;
    }
    match event {
        winit::event::WindowEvent::MouseInput {
            state: winit::event::ElementState::Released,
            button,
            ..
        } => Some(translate_mouse_button(*button)),
        _ => None,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod touch_tests {
    #[cfg(target_os = "linux")]
    use super::*;
    #[test]
    fn touch_pointer_scales_tracks_and_cancels_multitouch_without_release() {
        use winit::event::TouchPhase as P;
        let cursor = CursorPosCache::new();
        let modifiers = ModifierCell::new();
        let drops = PendingDrops::new();
        let clicks = ClickCounter::new();
        let contact = |id, phase| {
            translate(
                &winit::event::WindowEvent::Touch(winit::event::Touch {
                    device_id: winit::event::DeviceId::dummy(),
                    id,
                    phase,
                    force: None,
                    location: winit::dpi::PhysicalPosition::new(20.0, 30.0),
                }),
                WindowId::MAIN,
                &modifiers,
                &drops,
                &cursor,
                &clicks,
                2.0,
            )
            .iter()
            .cloned()
            .collect::<Vec<_>>()
        };
        assert!(
            matches!(&contact(1, P::Started)[..], [UiEvent::MouseDown { pos, .. }] if *pos == Point::new(10.0, 15.0))
        );
        assert_eq!(
            cursor.facts(WindowId::MAIN).position,
            Some(Point::new(10.0, 15.0))
        );
        assert!(cursor.is_touch_active(WindowId::MAIN));
        assert!(matches!(
            &contact(1, P::Moved)[..],
            [UiEvent::MouseMove { .. }]
        ));
        assert!(matches!(
            &contact(2, P::Started)[..],
            [UiEvent::PointerCancelled, UiEvent::MouseLeave]
        ));
        assert!(!cursor.facts(WindowId::MAIN).authority);
        assert!(contact(1, P::Ended).is_empty());
        assert!(contact(2, P::Moved).is_empty());
        assert!(contact(2, P::Ended).is_empty());
        assert!(!cursor.is_touch_active(WindowId::MAIN));
        assert!(matches!(
            &contact(3, P::Started)[..],
            [UiEvent::MouseDown { .. }]
        ));
        assert!(matches!(
            &contact(3, P::Ended)[..],
            [UiEvent::MouseUp { .. }, UiEvent::MouseLeave]
        ));
        contact(4, P::Started);
        assert!(matches!(
            &contact(4, P::Cancelled)[..],
            [UiEvent::PointerCancelled, UiEvent::MouseLeave]
        ));
        cursor.forget(WindowId::MAIN);
        assert!(!cursor.is_touch_active(WindowId::MAIN));
    }
}
