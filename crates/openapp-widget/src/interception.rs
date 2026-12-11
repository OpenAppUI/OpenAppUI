//! The per-window event interception stack.
//!
//! Modal dialogs, popups and third-party global routers push interceptors
//! onto a per-window stack. Before the capture/target/bubble walk, dispatch
//! consults the stack top first (through [`EventFilter::matches`]) and routes
//! a matching event to the registered widget, which gets the first chance at
//! it. A matching interceptor that returns [`crate::EventResult::Handled`]
//! consumes the event and the three-phase walk is skipped; `Ignored` passes
//! it to the next interceptor and then on to the normal walk.
//!
//! The stack lives on the window's runtime. App code registers through
//! [`crate::EventCtx::push_interceptor`], from inside a widget's own
//! [`crate::Widget::handle`], and pops with
//! [`crate::EventCtx::pop_interceptor`] and the returned
//! [`InterceptorHandle`]. The stack itself is framework-internal: a stack
//! built outside a runtime is never consulted.
//!
//! # Precedence
//!
//! **Framework handling → user interceptors → three-phase walk.** The
//! runtime's own handling — menu accelerators, the popup and dialog stacks,
//! the find bar's chords (Cmd/Ctrl+F, G, Shift+G) and Escape, Tab focus
//! cycling, input-method composition and file drops — runs before the
//! interceptors, so a user interceptor sits below it (it cannot take Cmd+F
//! from the find bar) and above the focused widget. Register an interceptor
//! for a third-party global concern (a command-palette router, a rich-text
//! editor's key-router).
//!
//! # Storage shape
//!
//! Internally a `Vec<Entry>` where each entry carries an opaque
//! [`InterceptorHandle`], the [`WidgetId`] that registered it, and the
//! [`EventFilter`] predicate. Handles are minted from a monotonic counter
//! so popping a stale handle is trivially detected (no entry with that
//! handle id remains in the vec).

use openapp_geo::WidgetId;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};

/// Filter predicate matched against [`crate::UiEvent`] variants for the
/// interception stack (modals, popups, global routers). Dispatch evaluates
/// it against each incoming event and routes a match to the registered
/// interceptor widget before the three-phase walk.
///
/// Coarse family filters ([`Self::All`] / [`Self::MouseOnly`] /
/// [`Self::KeyboardOnly`]) intercept a whole event family; the expressive
/// filters ([`Self::KeyChord`] / [`Self::MouseButtonOnly`]) intercept a
/// SPECIFIC chord or button without swallowing every keystroke — the shape
/// a real global router uses.
///
/// `#[non_exhaustive]` — finer-grained variants can be added without
/// breaking downstream `match` arms.
///
/// # Example
///
/// ```
/// use openapp_widget::{EventFilter, ModifierMatch};
/// use openapp_platform::{Key, Modifiers};
///
/// // A command-palette router that wants only Cmd-K (and nothing else). An
/// // exact match: Cmd-K must NOT fire on Cmd-Shift-K.
/// let cmd_k = EventFilter::key_chord(
///     Key::Character("k".to_string()), Modifiers::CMD, ModifierMatch::Exact);
///
/// // A power router that takes Cmd-Enter with any other modifier held too:
/// let cmd_enter = EventFilter::key_chord(Key::Enter, Modifiers::CMD, ModifierMatch::Superset);
///
/// // A popup that wants every event:
/// let everything = EventFilter::All;
/// # let _ = (cmd_k, cmd_enter, everything);
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum EventFilter {
    /// Match every event.
    All,
    /// Match only pointer events
    /// (`MouseDown` / `MouseUp` / `MouseMove` / `MouseEnter` / `MouseLeave` /
    /// `Scroll` / `Magnify` / `Rotate`).
    MouseOnly,
    /// Match only keyboard events
    /// (`KeyDown` / `KeyUp` / `TextInput`).
    KeyboardOnly,
    /// Match a specific keyboard CHORD (key + modifiers). `match_mode`
    /// selects [`ModifierMatch::Exact`] (the event modifiers must EQUAL the
    /// chord's) vs [`ModifierMatch::Superset`] (the event modifiers must
    /// CONTAIN all of the chord's). This is the expressive filter a real
    /// global router uses — e.g. a spreadsheet's `Cmd-Enter` commit or a
    /// rich-text `Cmd-B` — WITHOUT swallowing every keystroke the way the
    /// coarse [`Self::KeyboardOnly`] would.
    ///
    /// `KeyChord` only ever matches [`UiEvent::KeyDown`]. Built with
    /// [`EventFilter::key_chord`].
    #[non_exhaustive]
    KeyChord {
        /// The chord's key (owned by value — `Key::Character(String)` is not
        /// `Copy`; the predicate compares by `==`).
        key: Key,
        /// The chord's modifier set; compared per `match_mode`.
        modifiers: Modifiers,
        /// Exact-equality vs superset modifier matching, chosen when the
        /// chord is built.
        match_mode: ModifierMatch,
    },
    /// Match only a SPECIFIC mouse button's press / release
    /// ([`UiEvent::MouseDown`] / [`UiEvent::MouseUp`]). The expressive
    /// per-button counterpart of the coarse [`Self::MouseOnly`] — a popup
    /// that captures only the right-button release, say, without
    /// intercepting every click.
    MouseButtonOnly(MouseButton),
}

/// Modifier-match policy for [`EventFilter::KeyChord`], an argument of
/// [`EventFilter::key_chord`].
///
/// `Exact` is the least-surprising choice (a `Cmd-F` chord does NOT fire on
/// `Cmd-Shift-F`), the same exact match the framework's own find-bar chord
/// uses. `Superset` supports "Cmd held plus anything" power-router cases.
pub use openapp_platform::ModifierMatch;

impl EventFilter {
    /// A [`EventFilter::KeyChord`] for `key` with `modifiers`, compared per
    /// `match_mode`: [`ModifierMatch::Exact`] (the event's modifiers equal
    /// `modifiers`) or [`ModifierMatch::Superset`] (they contain them). The
    /// policy is part of the chord, so no other filter can be handed one.
    pub fn key_chord(key: Key, modifiers: Modifiers, match_mode: ModifierMatch) -> Self {
        Self::KeyChord {
            key,
            modifiers,
            match_mode,
        }
    }

    /// True iff this filter matches `event` — the predicate dispatch
    /// evaluates against each incoming event before routing it to the
    /// registered interceptor widget.
    ///
    /// The three coarse family variants:
    /// - [`Self::All`] always matches.
    /// - [`Self::MouseOnly`] matches the pointer family listed on the
    ///   variant.
    /// - [`Self::KeyboardOnly`] matches the keyboard family
    ///   (`KeyDown` / `KeyUp` / `TextInput`).
    ///
    /// The two EXPRESSIVE variants:
    /// - [`Self::KeyChord`] matches a SPECIFIC `KeyDown` chord (key + modifiers)
    ///   under [`ModifierMatch::Exact`] (modifiers must equal) or
    ///   [`ModifierMatch::Superset`] (event modifiers must contain the chord's).
    /// - [`Self::MouseButtonOnly`] matches a SPECIFIC button's `MouseDown` /
    ///   `MouseUp`.
    ///
    /// The inner `_` arms (one per expressive variant) catch every event a
    /// chord / per-button interceptor did NOT register for (a `KeyChord` never
    /// matches a mouse event; a `MouseButtonOnly` never matches a key event),
    /// so they do NOT match.
    pub(crate) fn matches(&self, event: &UiEvent) -> bool {
        match self {
            EventFilter::All => true,
            EventFilter::MouseOnly => matches!(
                event,
                UiEvent::MouseDown { .. }
                    | UiEvent::MouseUp { .. }
                    | UiEvent::MouseMove { .. }
                    | UiEvent::MouseEnter
                    | UiEvent::MouseLeave
                    | UiEvent::Scroll { .. }
                    | UiEvent::Magnify { .. }
                    | UiEvent::Rotate { .. }
            ),
            EventFilter::KeyboardOnly => matches!(
                event,
                UiEvent::KeyDown { .. } | UiEvent::KeyUp { .. } | UiEvent::TextInput { .. }
            ),
            // The expressive arms. KeyChord uses the same platform matcher as stored shortcuts;
            // physical/virtual twins, case folding and extra bits agree.
            EventFilter::KeyChord {
                key,
                modifiers,
                match_mode,
            } => match event {
                UiEvent::KeyDown {
                    key: k,
                    modifiers: m,
                    ..
                } => openapp_platform::Shortcut::new(*modifiers, key.clone()).matches(
                    k,
                    *m,
                    openapp_geo::Platform::current(),
                    *match_mode,
                ),
                // KeyChord only matches KeyDown.
                _ => false,
            },
            // `MouseButtonOnly` matches a specific button's press / release;
            // non-mouse-button events never match.
            EventFilter::MouseButtonOnly(want) => match event {
                UiEvent::MouseDown { button, .. } | UiEvent::MouseUp { button, .. } => {
                    button == want
                }
                _ => false,
            },
        }
    }
}

/// Opaque handle returned when an interceptor is registered.
///
/// Returned by [`crate::EventCtx::push_interceptor`] and
/// [`crate::EventCtx::push_self_interceptor`] (and by
/// [`InterceptionStack::push`]). Pass it to [`crate::EventCtx::pop_interceptor`]
/// (or [`InterceptionStack::pop`]) to remove the interceptor while its widget
/// lives (a modal that closes, a router that turns off). The removal of the
/// widget ends its interceptor with it — no unmount hook is needed, and a
/// stale entry can never outlive the widget it routes to.
///
/// Handles are unique in the whole process, not per window: every stack
/// mints from one counter, and user code cannot fabricate a handle. A stale
/// handle (already popped, or issued by another window's stack) matches
/// nothing, so popping it is a no-op (double-pop is harmless).
///
/// # Example
///
/// ```
/// use openapp_geo::WidgetId;
/// use openapp_widget::{EventFilter, InterceptionStack, InterceptorHandle};
///
/// // `widget` is the arena-minted id of the mounting widget.
/// fn mount_and_unmount(stack: &mut InterceptionStack, widget: WidgetId) {
///     // Push-on-mount: store the handle for the matching pop-on-unmount.
///     let handle: InterceptorHandle = stack.push(widget, EventFilter::All);
///     assert_eq!(stack.len(), 1);
///
///     // Pop-on-unmount.
///     stack.pop(handle);
///     assert_eq!(stack.len(), 0);
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InterceptorHandle(pub(crate) u64);

/// Single entry in the interception stack: handle + registered widget +
/// filter predicate. Crate-private — never escapes the crate.
///
/// The consultation branch in `crate::dispatch::dispatch` reads the
/// `widget` / `filter` fields via [`InterceptionStack::entries_top_first`]
/// to route matching
/// events to the registered interceptor widget before the three-phase
/// walk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Priority {
    DetachedKeyboard,
    User,
}

pub(crate) struct Entry {
    handle: InterceptorHandle,
    /// Widget that registered the interceptor. The consultation branch
    /// routes matching events to this widget via `dispatch::invoke_handle`.
    pub(crate) widget: WidgetId,
    /// Filter predicate matched against incoming events; gates routing.
    pub(crate) filter: EventFilter,
    priority: Priority,
    active: bool,
}

impl Entry {
    pub(crate) fn matches(&self, event: &UiEvent) -> bool {
        self.active
            && (self.priority != Priority::DetachedKeyboard
                || matches!(event, UiEvent::KeyDown { .. }))
            && self.filter.matches(event)
    }
}

/// The per-window global event interceptor stack.
///
/// Modal dialogs, popups, and third-party global routers push interceptors
/// that get FIRST crack at matching events before three-phase dispatch.
/// `crate::dispatch::dispatch` consults this stack top-of-stack-first (via
/// [`Self::entries_top_first`] + [`EventFilter::matches`]) before the
/// capture/target/bubble walk and routes a matching event to the
/// registered widget; a matching interceptor that returns
/// [`crate::EventResult::Handled`] consumes the event.
///
/// One stack lives per window; a widget reaches it from its event handler
/// through [`crate::EventCtx::push_interceptor`] /
/// [`crate::EventCtx::push_self_interceptor`] and
/// [`crate::EventCtx::pop_interceptor`]. Only the window's own stack is
/// consulted; a stack built elsewhere is test apparatus.
///
/// **Precedence:** framework handling → user interceptors → three-phase
/// walk. User interceptors sit below the runtime's own handling (they cannot
/// take Cmd+F from the find bar) and above the focused widget.
///
/// # Example
///
/// ```
/// use openapp_geo::WidgetId;
/// use openapp_widget::{EventFilter, InterceptionStack};
///
/// // `widget` is the arena-minted id of the intercepting widget.
/// fn intercept_mouse(widget: WidgetId) {
///     let mut stack = InterceptionStack::new();
///     assert!(stack.is_empty());
///
///     let handle = stack.push(widget, EventFilter::MouseOnly);
///     assert_eq!(stack.len(), 1);
///
///     stack.pop(handle);
///     assert!(stack.is_empty());
/// }
/// ```
#[derive(Default)]
pub struct InterceptionStack {
    entries: Vec<Entry>,
}

/// The one counter every stack mints its handles from, so a handle is unique
/// in the process and a handle from another window's stack matches nothing.
/// Starts at `1` so a `0`-valued handle is recognizably invalid in debugging
/// contexts; otherwise the value is opaque to callers.
static NEXT_HANDLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl InterceptionStack {
    /// Construct an empty stack.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Push an interceptor onto the stack and return its handle.
    ///
    /// The registered `widget` gets first crack at events for which `filter`
    /// matches, before the three-phase walk. The returned handle is opaque —
    /// pass it to
    /// [`Self::pop`] to remove the interceptor.
    pub fn push(&mut self, widget: WidgetId, filter: EventFilter) -> InterceptorHandle {
        self.push_with_priority(widget, filter, Priority::User)
    }

    /// Ordinary detached roots retain the former chrome-key priority, while
    /// dispatch still invokes the same Widget::handle path as user interceptors.
    pub(crate) fn push_detached_keyboard(&mut self, widget: WidgetId) -> InterceptorHandle {
        self.push_with_priority(
            widget,
            EventFilter::KeyboardOnly,
            Priority::DetachedKeyboard,
        )
    }

    fn push_with_priority(
        &mut self,
        widget: WidgetId,
        filter: EventFilter,
        priority: Priority,
    ) -> InterceptorHandle {
        // ~10^19 pushes before a wrap: not a realistic surface.
        let handle =
            InterceptorHandle(NEXT_HANDLE.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        self.entries.push(Entry {
            handle,
            widget,
            filter,
            priority,
            active: true,
        });
        handle
    }

    /// Update only a detached entry's derived eligibility, retaining install order.
    /// The canonical mounted-root origin remains owned by Runtime.
    pub(crate) fn set_detached_keyboard_active(&mut self, handle: InterceptorHandle, active: bool) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.handle == handle && entry.priority == Priority::DetachedKeyboard)
        {
            entry.active = active;
        }
    }

    /// End every user interceptor whose widget is in `removed` (the
    /// teardown's backstop: no interceptor outlives its widget). Detached
    /// keyboard entries keep their own owner record and are left alone.
    pub(crate) fn end_for_removed(&mut self, removed: &std::collections::HashSet<WidgetId>) {
        self.entries
            .retain(|e| e.priority != Priority::User || !removed.contains(&e.widget));
    }

    /// Pop the interceptor with the given handle.
    ///
    /// No-op if the handle is stale (already popped, or issued by another
    /// stack). The lookup is O(N); the stack is expected to hold at
    /// most a handful of entries (a typical app has 0–3 modals and
    /// popups concurrently).
    pub fn pop(&mut self, handle: InterceptorHandle) {
        if let Some(idx) = self.entries.iter().position(|e| e.handle == handle) {
            self.entries.remove(idx);
        }
    }

    /// Number of interceptors currently active.
    ///
    /// Public for testing and devtools introspection only.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True iff the stack is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate the active interceptors **top-of-stack first** (most
    /// recently pushed → oldest within each priority). Detached presentation
    /// keyboard roots precede user entries even when users register later.
    ///
    /// This is the order the `crate::dispatch::dispatch` consultation
    /// branch walks: the most-recently-registered
    /// interceptor (e.g. the topmost modal / popup) gets first crack. The
    /// underlying `entries` vec is push-ordered (oldest first), so this
    /// reverses it. Crate-internal — `Entry` never escapes the crate.
    pub(crate) fn entries_top_first(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .rev()
            .filter(|entry| entry.priority == Priority::DetachedKeyboard)
            .chain(
                self.entries
                    .iter()
                    .rev()
                    .filter(|entry| entry.priority == Priority::User),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU64;

    /// Helper: mint a `WidgetId` for tests without going through the
    /// arena, through the `cfg(test)` / `__test-support` fixture door
    /// `WidgetId::from_raw` (api-h3 lane P, A35).
    fn fake_widget_id(n: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(n).expect("non-zero widget id"))
    }

    #[test]
    fn detached_keyboard_priority_preserves_both_lifo_orders() {
        let mut stack = InterceptionStack::new();
        stack.push(fake_widget_id(1), EventFilter::All);
        let first = stack.push_detached_keyboard(fake_widget_id(2));
        stack.push(fake_widget_id(3), EventFilter::All);
        let last = stack.push_detached_keyboard(fake_widget_id(4));
        stack.push(fake_widget_id(5), EventFilter::All);
        let ids = |stack: &InterceptionStack| {
            stack
                .entries_top_first()
                .map(|entry| entry.widget.raw().get())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&stack), [4, 2, 5, 3, 1]);
        stack.pop(last);
        assert_eq!(ids(&stack), [2, 5, 3, 1]);
        stack.pop(first);
        stack.pop(first);
        assert_eq!(ids(&stack), [5, 3, 1]);
    }

    #[test]
    fn detached_eligibility_does_not_reorder_or_modify_user_entries() {
        let mut stack = InterceptionStack::new();
        let first = stack.push_detached_keyboard(fake_widget_id(1));
        let last = stack.push_detached_keyboard(fake_widget_id(2));
        let user = stack.push(fake_widget_id(3), EventFilter::KeyboardOnly);
        let key = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        let targets = |stack: &InterceptionStack| {
            stack
                .entries_top_first()
                .filter(|entry| entry.matches(&key))
                .map(|entry| entry.widget.raw().get())
                .collect::<Vec<_>>()
        };
        stack.set_detached_keyboard_active(last, false);
        assert_eq!(targets(&stack), [1, 3]);
        stack.set_detached_keyboard_active(user, false);
        assert_eq!(
            targets(&stack),
            [1, 3],
            "private detached updates cannot disable user handlers"
        );
        stack.set_detached_keyboard_active(last, true);
        assert_eq!(targets(&stack), [2, 1, 3]);
        stack.pop(first);
        stack.set_detached_keyboard_active(first, true);
        assert_eq!(
            targets(&stack),
            [2, 3],
            "stale activation cannot resurrect a retired entry"
        );
    }

    #[test]
    fn detached_filter_is_keydown_only_while_user_keyboard_filter_is_unchanged() {
        let mut stack = InterceptionStack::new();
        stack.push_detached_keyboard(fake_widget_id(2));
        stack.push(fake_widget_id(1), EventFilter::KeyboardOnly);
        let targets = |event: UiEvent| {
            stack
                .entries_top_first()
                .filter(|entry| entry.matches(&event))
                .map(|entry| entry.widget.raw().get())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            targets(
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false
                }
                .build()
            ),
            [2, 1]
        );
        assert_eq!(
            targets(
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::SHIFT,
                    repeat: true
                }
                .build()
            ),
            [2, 1]
        );
        assert_eq!(
            targets(
                openapp_platform::input_recipe::KeyUp {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE
                }
                .build()
            ),
            [1]
        );
        assert_eq!(
            targets(openapp_platform::input_recipe::TextInput { text: "x".into() }.build()),
            [1]
        );
        assert!(targets(UiEvent::MouseLeave).is_empty());
    }

    /// Pushing two interceptors yields distinct handles, popping one
    /// leaves the other, popping the second empties the stack.
    #[test]
    fn push_pop_lifecycle_round_trips() {
        let mut stack = InterceptionStack::new();
        assert!(stack.is_empty());
        assert_eq!(stack.len(), 0);

        let h1 = stack.push(fake_widget_id(1), EventFilter::All);
        assert_eq!(stack.len(), 1);
        assert!(!stack.is_empty());

        let h2 = stack.push(fake_widget_id(2), EventFilter::MouseOnly);
        assert_eq!(stack.len(), 2);
        assert_ne!(h1, h2, "distinct pushes must yield distinct handles");

        stack.pop(h1);
        assert_eq!(stack.len(), 1, "pop(h1) leaves one entry");

        stack.pop(h2);
        assert_eq!(stack.len(), 0);
        assert!(stack.is_empty());
    }

    /// Popping a handle that's never been issued (or already popped) is
    /// a no-op rather than a panic. Real-world: if the same modal closes
    /// twice via different code paths, the second pop must not crash.
    #[test]
    fn pop_with_stale_handle_is_noop() {
        let mut stack = InterceptionStack::new();
        let h1 = stack.push(fake_widget_id(1), EventFilter::All);
        assert_eq!(stack.len(), 1);

        // Pop once: the entry is removed.
        stack.pop(h1);
        assert!(stack.is_empty());

        // Pop again with the same handle: no-op.
        stack.pop(h1);
        assert!(stack.is_empty(), "stale-handle pop must be a no-op");

        // Pop a handle that was never minted by this stack: also a
        // no-op.
        let bogus = InterceptorHandle(99_999);
        stack.pop(bogus);
        assert!(stack.is_empty());
    }
}
