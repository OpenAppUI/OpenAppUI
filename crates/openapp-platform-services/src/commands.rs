//! Application action registry: the `ActionId` infrastructure.
//!
//! # The problem this solves
//!
//! An app that wants "New Note" in the menu bar, in the command palette,
//! AND on ⌘N previously wired it three times. The registry makes the
//! ACTION the unit: define it once —
//!
//! ```ignore
//! register_action(
//!     ActionDef::new("note.new", "New Note")
//!         .shortcut(Shortcut::new(Modifiers::ACCELERATOR, Key::Character("n".into())))
//!         .enabled_when(can_create),
//! )
//! .listen(|_| { /* app code */ });
//! ```
//!
//! — and surfaces PROJECT it:
//! [`MenuItem::Command`](crate::MenuItem::Command) rows (via
//! `MenuSection::command("note.new")`) resolve their title / shortcut /
//! enabled state THROUGH the registry at render + activation time; the
//! in-canvas accelerator pre-pass and the native menu key equivalents route
//! the shortcut; and the action palette (`openapp::action_palette`) lists
//! every command of its window that can be invoked now: the registered
//! actions and the installed menu rows, a menu row that projects an action
//! listed once ([`crate::command_entries_in`]).
//!
//! # Which command a chord runs
//!
//! A key press in the accelerator tier
//! ([`Shortcut::accelerator_tier`]) runs the first enabled candidate in this
//! order: the window's installed menu rows (in menu order), the window's own
//! actions ([`ActionDef::owner_window`]), then application actions; within
//! each of the last two, in id order. [`crate::resolve_shortcut`] reports that
//! decision without running anything. A shortcut outside the accelerator tier
//! is shown on menu rows and in shortcut help, but no key press runs it.
//!
//! # Semantics
//!
//! - **Replace-by-identity**: id plus optional owning window identify a command.
//!   Replacement is last-write-wins within that identity. Scoped registrations
//!   retire with their owner and release replaced handlers immediately.
//! - **Late binding**: menu rows referencing an id registered LATER
//!   resolve once it exists; an unresolved row renders as a disabled
//!   `⟨id⟩` label and traces (`menu::command::unresolved`) rather than
//!   panicking or vanishing — no silent breakage, visible diagnosis.
//! - **Enabled gate at fire time**: [`run_action`] re-checks
//!   `enabled_when` when invoked, so a stale menu row (or a queued
//!   activation racing a state flip) cannot fire a disabled action.
//! - **Invocation is an event**: running an action fires its
//!   [`ActionDef::invoked`] [`Event`]; the app subscribes to it (the
//!   [`register_action`] return value is that event). Listeners run on the
//!   next signal flush, in the same frame, like every other `Event`.
//! - **Thread-local**, like the menu registry: actions carry signal and
//!   event handles (`!Send`) and menu interaction is main-thread-only.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use openapp_platform::{Shortcut, WindowId};
use openapp_signals::{Event, MaybeSignal, ReadSignal, Signal};

/// Stable, app-chosen action identifier (`"note.new"`, `"view.zoom-in"`).
/// Cheap to clone; `From<&str>`/`From<String>`
/// so call sites can pass literals.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActionId(String);

impl ActionId {
    /// Construct an action identifier from any string.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier string.
    pub const fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl From<&str> for ActionId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}
impl From<String> for ActionId {
    fn from(s: String) -> Self {
        Self(s)
    }
}
impl std::fmt::Display for ActionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A registered application action: identity, presentation and the event it
/// fires when it runs, defined once and projected into menus, the action
/// palette and accelerators.
///
/// `Clone` is cheap: a clone shares the same [`Self::invoked`] event.
#[derive(Clone)]
#[non_exhaustive]
pub struct ActionDef {
    /// Stable identifier menu rows (and later palette entries) reference.
    pub id: ActionId,
    /// Display title (menu row label, the palette line). Reactive:
    /// read where shown, so a live language change re-titles the menu row
    /// and the palette line — the native menu's re-install effect touches it
    /// ([`crate::menu::MenuDef::touch_reactive_state`]).
    pub title: MaybeSignal<String>,
    /// Canonical accelerator — rendered on the row AND routed (AppKit
    /// key equivalent natively; the in-canvas accelerator pre-pass, for a
    /// chord in the accelerator tier: see [`Self::shortcut`]).
    pub shortcut: Option<Shortcut>,
    /// Search aliases shared with the registry-backed palette.
    pub keywords: Vec<String>,
    /// Reactive enabled gate. `None` = always enabled. Read at
    /// render/translation time (subscribing the surrounding reactive
    /// scope) AND re-checked by [`run_action`] at fire time.
    pub enabled_when: Option<ReadSignal<bool>>,
    /// Reactive checkmark state. `None` = the row is NOT checkable (no
    /// mark, and the a11y node publishes `checked: None`). `Some(sig)`
    /// = a checkable row whose mark tracks the signal — `Some(true)`
    /// paints a leading `✓` in-canvas / `NSControlStateValueOn`
    /// natively, `Some(false)` an unchecked-but-checkable row. Read at
    /// render/translation time (subscribing the surrounding reactive
    /// scope), exactly like [`Self::enabled_when`]; the `WidgetApp`
    /// re-install effect re-installs the native menu on a flip.
    pub checked_when: Option<ReadSignal<bool>>,
    /// Fired once each time the action runs (see [`Self::invoked`]).
    invoked: Event<()>,
    generation: u64,
    /// Cross-window isolation — the window this
    /// action belongs to, when it is WINDOW-scoped chrome rather than an
    /// app-global command. `None` (the default) keeps the app-global
    /// semantics every ordinary menu action wants. `Some(w)`:
    ///
    /// - the runtime's global-shortcut fallback fires the
    ///   action only for chords dispatched IN window `w` (so two
    ///   windows each binding ⌘K via `shortcut_palette` toggle their
    ///   OWN palette, not whichever sorts first);
    /// - the registry evicts the action when window `w` closes (the
    ///   platform close-observer fan-out), so a chord can never invoke
    ///   a closed window's disposed signals.
    ///
    /// Widget wrappers that only learn their window at mount time stamp
    /// it post-registration via [`set_action_owner_window`].
    pub owner_window: Option<WindowId>,
}

impl std::fmt::Debug for ActionDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionDef")
            .field("id", &self.id)
            .field("title", &self.title.peek())
            .field("shortcut", &self.shortcut)
            .field("enabled_when", &self.enabled_when.is_some())
            .field("checked_when", &self.checked_when.is_some())
            .field("invoked_subscribers", &self.invoked.subscriber_count())
            .field("owner_window", &self.owner_window)
            .finish()
    }
}

impl ActionDef {
    /// Construct an action from its id and title; chain
    /// [`Self::shortcut`] / [`Self::enabled_when`] for the rest, and
    /// subscribe to [`Self::invoked`] (or the event [`register_action`]
    /// returns) for what it does.
    #[track_caller]
    pub fn new(id: impl Into<ActionId>, title: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            shortcut: None,
            keywords: Vec::new(),
            enabled_when: None,
            checked_when: None,
            invoked: Event::new(),
            generation: 0,
            owner_window: None,
        }
    }

    /// The event this action fires once each time it runs ([`run_action`]:
    /// a menu row, the action palette, its accelerator). Subscribe to it for
    /// what the action does; listeners run on the next signal flush, in the
    /// same frame. Every clone of this definition shares the one event.
    pub fn invoked(&self) -> Event<()> {
        self.invoked.clone()
    }

    /// The definition of the stock palette opener: an action titled
    /// "Command Palette" whose default chord is Accelerator+K and whose run
    /// toggles `visible`. Override the chord through [`Self::shortcut`] and
    /// scope it with [`Self::owner_window`].
    ///
    /// This only builds the definition. Nothing is registered until the app
    /// hands it to [`register_action`] or [`scoped_action`], and until then no
    /// chord, menu row or palette row exists for it.
    ///
    /// The toggle itself is wired here, at construction: it listens to
    /// [`Self::invoked`] in the signal scope that is current when this is
    /// called. That scope owns the toggle, not the scope that later registers
    /// the definition: once the building scope ends, running the action no
    /// longer toggles `visible`, even while the action is still registered.
    /// Build the definition in the scope that should own the palette (the
    /// view that mounts it).
    #[track_caller]
    pub fn palette(
        id: impl Into<ActionId>,
        visible: impl Into<openapp_signals::SignalBinding<bool>>,
    ) -> Self {
        let visible = visible.into();
        let def = Self::new(id, "Command Palette").shortcut(Shortcut::new(
            openapp_platform::Modifiers::ACCELERATOR,
            openapp_platform::Key::Character("k".into()),
        ));
        def.invoked.listen(move |_| {
            visible.update_if_changed(|v| *v = !*v);
        });
        def
    }

    /// Add search aliases without another command table.
    pub fn keywords(mut self, keywords: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// Scope the action to one window (see the [`Self::owner_window`]
    /// field docs) — chord routing filters on it and the
    /// registry evicts it when that window closes.
    pub fn owner_window(mut self, window: WindowId) -> Self {
        self.owner_window = Some(window);
        self
    }

    /// Attach the canonical accelerator: shown on the action's menu rows, in
    /// shortcut help and on its palette row, and run by a key press.
    ///
    /// Any chord is accepted, but a key press runs the action only for a chord
    /// in the accelerator tier ([`Shortcut::accelerator_tier`]): one with an
    /// accelerator-class modifier (the portable accelerator, Ctrl, Cmd or
    /// Super), or a function-row key. Any other chord (`Alt+J`, a plain
    /// letter) stays with the focused widget; shortcut help then lists it as
    /// [`ShortcutDisposition::NotAccelerator`](crate::ShortcutDisposition::NotAccelerator).
    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Gate the action on a reactive signal (see the field docs).
    pub fn enabled_when(mut self, signal: impl Into<ReadSignal<bool>>) -> Self {
        self.enabled_when = Some(signal.into());
        self
    }

    /// Mark the action as a checkable menu row whose `✓` tracks a
    /// reactive signal (see the [`Self::checked_when`] field docs) —
    /// the checkmark twin of [`Self::enabled_when`]. Every surface that
    /// projects this action (the in-header dropdown, the native menu
    /// bar) reads the signal at render/translation time, so a flip
    /// propagates reactively: the in-canvas row through its paint
    /// subscription, the native menu through `WidgetApp`'s re-install
    /// effect.
    pub fn checked_when(mut self, signal: impl Into<ReadSignal<bool>>) -> Self {
        self.checked_when = Some(signal.into());
        self
    }

    /// The action's EFFECTIVE enabled state (reads the signal —
    /// subscribing an active reactive scope).
    pub fn is_enabled(&self) -> bool {
        self.enabled_when.as_ref().is_none_or(|s| s.get())
    }

    /// Whether the action's checkmark is currently ON — `false` when no
    /// `checked_when` signal is attached (an uncheckable row). Reads
    /// the signal, subscribing an active reactive scope, exactly as
    /// [`Self::is_enabled`] reads `enabled_when`. For the a11y
    /// tri-state (checkable-but-off vs uncheckable), read
    /// [`Self::checked_when`] directly.
    pub fn is_checked(&self) -> bool {
        self.checked_when.as_ref().is_some_and(|s| s.get())
    }
}

thread_local! {
    /// The per-thread action registry (main-thread-only, like
    /// the menu registry — see the module docs).
    static HANDLERS: RefCell<HashMap<u64, openapp_signals::EventSubscription>> = RefCell::new(HashMap::new());
    static ACTION_WINDOW: Cell<Option<WindowId>> = const { Cell::new(None) };
    static REVISION: Signal<u64> = Signal::new(0);
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static ACTIONS: RefCell<HashMap<(ActionId, Option<WindowId>), ActionDef>> = RefCell::new(HashMap::new());
}

/// Manually register an application action, or replace the same id/window pair.
/// Prefer [`scoped_action`] for application/view ownership. This lower-level door
/// requires explicit removal or window-close cleanup. It returns its invocation event.
///
/// Replacement is last-write-wins within that identity. The returned [`Event`]
/// fires when the action runs ([`ActionDef::invoked`]).
///
/// Define the action ONCE here, then project it into every surface — a menu
/// row (`MenuSection::command(id)`), the command palette, and its accelerator
/// — instead of wiring it three times. Rows that reference an id registered
/// LATER resolve once it exists (late binding); until then they render as a
/// disabled `⟨id⟩` label rather than vanishing. A replaced registration's
/// event stops firing; its listeners stay subscribed to nothing.
///
/// ```ignore
/// use openapp::{register_action, ActionDef};
///
/// register_action(
///     ActionDef::new("note.new", "New Note")
///         .shortcut(Shortcut::new(Modifiers::ACCELERATOR, Key::Character("n".into()))),
/// )
/// .listen(|_| { /* create a note */ });
/// ```
///
/// See [`run_action`] (fire by id — re-checks the `enabled_when` gate at
/// invocation), [`unregister_action`], and [`registered_actions`]. The
/// registry is thread-local (main-thread-only, like the menu registry).
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_action(def: ActionDef) -> Event<()> {
    register_action_generation(def).0
}

/// [`register_action`], also handing back the generation it assigned.
#[cfg_attr(debug_assertions, inline(never))]
fn register_action_generation(mut def: ActionDef) -> (Event<()>, u64) {
    let generation = GENERATION.with(|g| {
        let next = g
            .get()
            .checked_add(1)
            .expect("action generations exhausted");
        g.set(next);
        next
    });
    def.generation = generation;
    let owned = def.owner_window.is_some();
    let invoked = def.invoked();
    let replaced = ACTIONS.with(|a| {
        let mut map = a.borrow_mut();
        // Accelerator-collision guard. A chord runs the first eligible
        // candidate of the shared resolver (`resolve_shortcut`: menu rows,
        // then window-owned actions, then application actions, each in id
        // order), so a DIFFERENT action bound to the SAME accelerator in the
        // SAME routing scope is a latent bug: while both are enabled only the
        // first of the two in id order ever runs. Flag it at registration
        // (debug: panic; release: trace, then register the new action too —
        // the chord still runs only the first in id order, but the collision
        // is never silent). Computed against an immutable view of the map,
        // then dropped before the insert below.
        if let Some((existing_id, chord)) = detect_accelerator_collision(&map, &def) {
            let new_id = def.id.clone();
            let chord_str = chord.to_string();
            openapp_trace::event!(
                "action::register::accelerator_collision",
                "chord" => chord_str.as_str(),
                "existing_id" => existing_id.0.as_str(),
                "new_id" => new_id.0.as_str(),
            );
            // `debug_assert`-equivalent: loud in debug, trace-only (above) in
            // release. Written as a `cfg(debug_assertions)` panic rather than
            // `debug_assert!(false, …)` so the rich message is not a
            // constant-assertion clippy hazard, and so the trace fires in BOTH
            // profiles before the debug panic.
            #[cfg(debug_assertions)]
            panic!(
                "accelerator collision: {chord} is already bound to action '{existing_id}' \
                 in the same scope; also binding '{new_id}' on the same chord means a \
                 key press runs only the first of the two in id order (after any menu \
                 row on that chord) and never the other. Give one a distinct chord, or \
                 scope them to different windows (ActionDef::owner_window)."
            );
        }
        map.insert((def.id.clone(), def.owner_window), def)
    });
    if let Some(old) = &replaced {
        drop_handler(old.generation);
    }
    drop(replaced);
    changed();
    // An action scoped with `ActionDef::owner_window` is evicted when that
    // window closes: subscribe the registry to the close fan-out here, at the
    // door every scoped action passes through (idempotent per fn pointer).
    if owned {
        openapp_platform::__private::register_window_close_hook(
            evict_actions_owned_by_closed_window,
        );
    }
    (invoked, generation)
}

/// Two actions share a routing SCOPE iff they carry the same
/// [`ActionDef::owner_window`]: both `None` = the app-global scope; both
/// `Some(w)` = window `w`'s scope; `None` vs `Some` = distinct scopes
/// (the menu-accelerator dispatch offers a window-scoped action only to
/// its own window, so its chord never clashes with another window's or the
/// global set).
fn same_scope(a: Option<WindowId>, b: Option<WindowId>) -> bool {
    a == b
}

/// NORMALIZED accelerator equality for the collision guard — the
/// registration-time (shortcut-vs-shortcut) twin of the chord match the
/// menu-accelerator dispatch runs on a key press (event-vs-shortcut).
/// A portable `Shortcut` may be authored with ONLY the virtual
/// `accelerator` bit ("cmd on macOS, ctrl elsewhere"); resolve it to the
/// platform's primary modifier on both sides before comparing concrete
/// bits, and compare `Character` keys case-insensitively, so `⌘S`
/// authored three different ways still counts as one chord.
fn accelerators_collide(a: &Shortcut, b: &Shortcut) -> bool {
    a.matches(
        &b.key,
        b.modifiers,
        openapp_geo::Platform::current(),
        openapp_platform::ModifierMatch::Exact,
    )
}

/// The collision `def` would introduce against the CURRENT registry, or
/// `None`. `Some((existing_id, chord))` = a DIFFERENT action in the SAME
/// scope already holds this accelerator. Widget adapters supply their receiving
/// window at mount; there are no namespace-based exemptions.
fn detect_accelerator_collision(
    map: &HashMap<(ActionId, Option<WindowId>), ActionDef>,
    def: &ActionDef,
) -> Option<(ActionId, Shortcut)> {
    let sc = def.shortcut.as_ref()?;
    map.values()
        .find(|existing| {
            existing.id != def.id
                && same_scope(existing.owner_window, def.owner_window)
                && existing
                    .shortcut
                    .as_ref()
                    .is_some_and(|es| accelerators_collide(es, sc))
        })
        .map(|existing| (existing.id.clone(), sc.clone()))
}

/// Cross-window isolation — stamp a registered action's
/// [`ActionDef::owner_window`] AFTER registration. The seam for widget
/// wrappers (e.g. `shortcut_palette`) that register at build time but
/// only learn their window at first mount/paint. Idempotent; a missing
/// id is a no-op (the action may have been evicted by a window close
/// racing the stamp). Scoped actions declare their window before registration;
/// attempting to move their identity with this low-level seam panics.
///
/// Also (idempotently) subscribes the registry to the platform's
/// window-close fan-out so owned actions are EVICTED when their window
/// closes — a stale chord can then never fire a closed window's
/// disposed signals.
///
/// A scope-owned registration ([`scoped_action`]) has a fixed identity: the
/// stamp is refused and changes nothing, and the call returns `false` (traced
/// as `action::owner_window::refused`). Declare the window up front with
/// [`ActionDef::owner_window`] instead. Every other call returns `true`.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_action_owner_window(id: &ActionId, window: WindowId) -> bool {
    // A typed scoped reference has immutable identity; stamping is the legacy
    // widget-wrapper seam. Window-owned scoped actions declare it up front.
    let generation = ACTIONS.with(|a| {
        a.borrow()
            .get(&(id.clone(), None))
            .map(|def| def.generation)
    });
    if generation.is_some_and(|generation| {
        HANDLERS.with(|handlers| handlers.borrow().contains_key(&generation))
    }) {
        openapp_trace::event!(
            "action::owner_window::refused",
            "id" => id.as_str(),
        );
        return false;
    }

    openapp_platform::__private::register_window_close_hook(evict_actions_owned_by_closed_window);
    let moved = ACTIONS.with(|a| {
        let mut map = a.borrow_mut();
        let mut def = map.remove(&(id.clone(), None))?;
        def.owner_window = Some(window);
        Some(map.insert((id.clone(), Some(window)), def))
    });
    if let Some(old) = moved {
        if let Some(old) = &old {
            drop_handler(old.generation);
        }
        drop(old);
        changed();
    }
    true
}

/// Window-close observer: drop every action owned by the closed window
/// (see [`ActionDef::owner_window`]). App-global actions
/// (`owner_window == None`) are untouched.
#[cfg_attr(debug_assertions, inline(never))]
fn evict_actions_owned_by_closed_window(closed: WindowId) {
    remove_matching(&|def| def.owner_window == Some(closed));
}

#[cfg_attr(debug_assertions, inline(never))]
fn drop_handler(generation: u64) {
    let handler = HANDLERS.with(|handlers| handlers.borrow_mut().remove(&generation));
    drop(handler);
}
#[cfg_attr(debug_assertions, inline(never))]
fn changed() {
    REVISION.with(|revision| revision.update(|v| *v = v.wrapping_add(1)));
}
#[cfg_attr(debug_assertions, inline(never))]
fn track_registry() {
    REVISION.with(|revision| {
        revision.get();
    });
}

// Drop definitions and callbacks outside the registry borrow: captures may
// themselves unregister commands or retire another owner.
#[cfg_attr(debug_assertions, inline(never))]
fn remove_matching(predicate: &dyn Fn(&ActionDef) -> bool) {
    let removed = ACTIONS.with(|a| {
        let mut map = a.borrow_mut();
        let keys: Vec<_> = map
            .iter()
            .filter(|(_, def)| predicate(def))
            .map(|(key, _)| key.clone())
            .collect();
        keys.into_iter()
            .filter_map(|key| map.remove(&key))
            .collect::<Vec<_>>()
    });
    if !removed.is_empty() {
        for def in &removed {
            drop_handler(def.generation);
        }
        drop(removed);
        changed();
    }
}

/// Remove this command in the current window (or its application registration).
///
/// [`unregister_action_in`] names the owning window explicitly instead.
pub fn unregister_action(id: &ActionId) {
    if let Some(def) = action(id) {
        remove_matching(&|entry| entry.generation == def.generation);
    }
}

/// Remove only the registration owned by this exact window.
///
/// The application's registration and other windows' commands of the same id stay registered; see [`unregister_action`].
pub fn unregister_action_in(id: &ActionId, window: WindowId) {
    remove_matching(&|def| def.id == *id && def.owner_window == Some(window));
}

/// Resolve a command for the focused window, falling back to MAIN headlessly.
/// Reads track registration, replacement and removal as well as presentation.
#[cfg_attr(debug_assertions, inline(never))]
pub fn action(id: &ActionId) -> Option<ActionDef> {
    action_in(id, current_action_window())
}

/// Resolve a window command first, then the application's command of that name.
///
/// `None` when neither registration exists; [`run_action_in`] invokes what this resolves.
#[cfg_attr(debug_assertions, inline(never))]
pub fn action_in(id: &ActionId, window: WindowId) -> Option<ActionDef> {
    track_registry();
    ACTIONS.with(|a| {
        let map = a.borrow();
        map.get(&(id.clone(), Some(window)))
            .or_else(|| map.get(&(id.clone(), None)))
            .cloned()
    })
}

/// All registrations. Reading tracks membership; each window can have the same id.
///
/// One [`ActionDef`] per registration, so an id registered for two windows is listed twice.
#[cfg_attr(debug_assertions, inline(never))]
pub fn registered_actions() -> Vec<ActionDef> {
    track_registry();
    ACTIONS.with(|a| a.borrow().values().cloned().collect())
}

/// Effective commands for one window. A local command shadows an application
/// command with the same id, even when the local command is disabled.
#[cfg_attr(debug_assertions, inline(never))]
pub fn registered_actions_in(window: WindowId) -> Vec<ActionDef> {
    track_registry();
    ACTIONS.with(|a| {
        let map = a.borrow();
        map.values()
            .filter(|def| {
                def.owner_window == Some(window)
                    || (def.owner_window.is_none()
                        && !map.contains_key(&(def.id.clone(), Some(window))))
            })
            .cloned()
            .collect()
    })
}

/// Receiving-window context used by framework projections and menu dispatch.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn current_action_window() -> WindowId {
    ACTION_WINDOW
        .with(Cell::get)
        .or_else(openapp_platform::focused_window)
        .unwrap_or(WindowId::MAIN)
}
/// Framework-only RAII context: restores the previous window on unwind.
#[doc(hidden)]
pub struct ActionWindowContext(Option<WindowId>, std::marker::PhantomData<*const ()>);
impl ActionWindowContext {
    /// Enter a receiving window without changing OS focus.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn enter(window: WindowId) -> Self {
        Self(
            ACTION_WINDOW.with(|cell| cell.replace(Some(window))),
            std::marker::PhantomData,
        )
    }
}
impl Drop for ActionWindowContext {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // `try_with`: a guard dropped during thread teardown must not abort.
        let _ = ACTION_WINDOW.try_with(|cell| cell.set(self.0));
    }
}

/// Invoke in the focused window (MAIN when running headlessly).
///
/// Answers whether a command ran; [`run_action_in`] names the receiving window explicitly.
pub fn run_action(id: &ActionId) -> bool {
    run_action_in(id, current_action_window())
}

/// Invoke with explicit receiving-window context, rechecking enabled state.
///
/// Answers `false` when the window has no such command or the command is disabled; [`run_action`] is the focused-window form.
pub fn run_action_in(id: &ActionId, window: WindowId) -> bool {
    let Some(def) = action_in(id, window) else {
        openapp_trace::event!("action::run::unresolved", "id" => id.as_str());
        return false;
    };
    invoke_definition(def, window)
}
fn invoke_definition(def: ActionDef, window: WindowId) -> bool {
    if def.owner_window.is_some_and(|owner| owner != window) {
        return false;
    }
    if !def.is_enabled() {
        openapp_trace::event!("action::run::disabled", "id" => def.id.as_str());
        return false;
    }
    def.invoked.fire(());
    true
}

/// A non-owning command reference. Clones never extend registration lifetime.
/// It follows replacements of the same identity, but never a different window.
///
/// An identity is the id plus the owner: the application ([`Self::new`]) or
/// one window ([`Self::for_window`]). A handle addresses exactly that
/// registration. It does not fall back the way [`action_in`] and
/// [`run_action_in`] do (window first, then application): a handle made with
/// [`Self::new`] reads `None` from [`Self::definition`] while the id is
/// registered only as a window's own action, and a control built over it
/// (`action_button`) stays disabled. Name the window with [`Self::for_window`],
/// or keep the handle the registration returned.
///
/// Dropping a handle changes nothing. The registration belongs to the scope
/// that made it ([`scoped_action`]) or stays until it is removed
/// ([`register_action`]), so a caller that needs no reference may ignore the
/// handle a registration returns.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActionHandle {
    _thread: std::marker::PhantomData<*const ()>,
    id: ActionId,
    window: Option<WindowId>,
}
impl ActionHandle {
    /// Reference the application's command of this id (the one registered
    /// without an [`ActionDef::owner_window`]), including one registered later.
    /// A window's own command of the same id is a different identity: see
    /// [`Self::for_window`].
    pub fn new(id: impl Into<ActionId>) -> Self {
        Self {
            _thread: std::marker::PhantomData,
            id: id.into(),
            window: None,
        }
    }
    /// Reference the command of this id that `window` owns
    /// ([`ActionDef::owner_window`]), including one registered later. It never
    /// resolves to the application's command of the same id.
    pub fn for_window(id: impl Into<ActionId>, window: WindowId) -> Self {
        Self {
            _thread: std::marker::PhantomData,
            id: id.into(),
            window: Some(window),
        }
    }
    /// Stable command id.
    pub fn id(&self) -> &ActionId {
        &self.id
    }
    /// Owning window; None denotes application identity.
    pub fn owner_window(&self) -> Option<WindowId> {
        self.window
    }
    /// Tracked live metadata of exactly this identity; `None` after retirement
    /// or before registration, and also while the id is registered only under
    /// the other kind of owner (a window's command for a [`Self::new`] handle,
    /// the application's for a [`Self::for_window`] handle).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn definition(&self) -> Option<ActionDef> {
        track_registry();
        ACTIONS.with(|a| a.borrow().get(&(self.id.clone(), self.window)).cloned())
    }
    /// Invoke from a receiving window; cross-window activation is refused.
    pub fn invoke_in(&self, window: WindowId) -> bool {
        self.definition()
            .is_some_and(|def| invoke_definition(def, window))
    }
}

struct Registration(u64);
impl Drop for Registration {
    fn drop(&mut self) {
        remove_matching(&|def| def.generation == self.0);
    }
}

/// Why [`scoped_action`] registered nothing: there was no live owner. Either no
/// explicit [`SignalScope`](openapp_signals::SignalScope) was current, or the
/// current one retired before the registration completed (for example while the
/// replaced registration's handler was released). Nothing stays registered.
///
/// The refusal carries the handle the call would have returned. That handle is
/// a valid non-owning reference: [`ActionHandle::definition`] reads `None` until
/// some owner registers the identity, so controls built over it render disabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedActionRefused {
    handle: ActionHandle,
}
impl ScopedActionRefused {
    /// The non-owning reference to the identity that was not registered.
    pub fn handle(&self) -> &ActionHandle {
        &self.handle
    }
    /// Take the non-owning reference, for callers that build controls over it
    /// whether or not the registration happened.
    pub fn into_handle(self) -> ActionHandle {
        self.handle
    }
}
impl std::fmt::Display for ScopedActionRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "action `{}` was not registered: no live SignalScope owns it",
            self.handle.id
        )
    }
}
impl std::error::Error for ScopedActionRefused {}

/// Register metadata and its handler in the current explicit SignalScope.
/// Retirement removes only this registration generation. Retained references
/// become unavailable; replacement cannot be removed by an older owner's cleanup.
///
/// The scope owns the registration, not the returned [`ActionHandle`]: the
/// handle is a reference for controls and direct invocation, and dropping or
/// ignoring it leaves the action registered until the scope ends.
///
/// Refused, with nothing registered, when no live explicit scope is current or
/// the scope retires during registration. [`SignalScope::action`]
/// ([`ActionScopeExt`]) always has an owner and never needs to handle this.
///
/// [`SignalScope::action`]: ActionScopeExt::action
pub fn scoped_action(
    def: ActionDef,
    handler: impl Fn() + 'static,
) -> Result<ActionHandle, ScopedActionRefused> {
    scoped_action_boxed(def, Box::new(handler))
}

/// [`scoped_action`] for callers that build controls over the handle whether or
/// not a live scope owned the registration: a refusal yields the inert handle
/// ([`ScopedActionRefused::into_handle`]), whose
/// [`ActionHandle::definition`] reads `None`, so controls built over it render
/// disabled. Call [`scoped_action`] instead to see the refusal.
///
/// The returned handle may be ignored: the current scope owns the registration
/// (when there was one), and dropping the handle changes nothing.
pub fn scoped_action_or_inert(def: ActionDef, handler: impl Fn() + 'static) -> ActionHandle {
    scoped_action_boxed(def, Box::new(handler)).unwrap_or_else(ScopedActionRefused::into_handle)
}

#[cfg_attr(debug_assertions, inline(never))]
fn scoped_action_boxed(
    def: ActionDef,
    handler: Box<dyn Fn()>,
) -> Result<ActionHandle, ScopedActionRefused> {
    let handle = handle_for(&def);
    // Check liveness BEFORE touching the registry: a missing or retired owner
    // registers nothing.
    let Some(owner) = openapp_signals::ScopeContext::current() else {
        return Err(ScopedActionRefused { handle });
    };
    let (event, generation) = register_action_generation(def);
    // Registration releases the replaced handler, which may hold the last
    // reference to `owner`; check this generation is still registered rather
    // than assume.
    if !is_registered_generation(&handle, generation) {
        return Err(ScopedActionRefused { handle });
    }
    let owned = owner.try_run(|| {
        attach_handler(&handle, &event, generation, handler);
        scope_owned_guard(Registration(generation));
    });
    if owned.is_none() {
        // The owner retired mid-registration: roll back this generation so no
        // definition outlives its owner without a handler or retirement guard.
        remove_matching(&|def| def.generation == generation);
        return Err(ScopedActionRefused { handle });
    }
    Ok(handle)
}

/// Hand `guard` to the current scope: an effect that reads nothing and owns
/// the value, so the guard's `Drop` runs when the scope retires. This crate
/// sits below the widget runtime, so it carries its own copy of that crate's
/// helper of the same name.
fn scope_owned_guard<G: 'static>(guard: G) {
    openapp_signals::effect(move || {
        let _ = &guard;
    });
}

/// [`scope_owned_guard`] whose guard ALSO retires when the returned handle
/// drops — the widget-held registration of [`owned_action`].
fn guarded_scope_owned_guard<G: 'static>(guard: G) -> openapp_signals::EffectHandle {
    openapp_signals::guarded_effect(move || {
        let _ = &guard;
    })
}

/// Framework adapter for registrations that end with either a widget or its scope.
/// Uses the same generation guard and handler delivery as scoped actions. Retain
/// the effect handle on the widget; dropping it unregisters only this generation.
///
/// Never panics: a registration that is already gone when `register_action`
/// returns (its replaced handler retired it) gets no handler, and the returned
/// effect then guards nothing.
#[doc(hidden)]
pub fn owned_action(
    def: ActionDef,
    handler: impl Fn() + 'static,
) -> (ActionHandle, openapp_signals::EffectHandle) {
    let handle = handle_for(&def);
    let (event, generation) = register_action_generation(def);
    if is_registered_generation(&handle, generation) {
        attach_handler(&handle, &event, generation, Box::new(handler));
    }
    (handle, guarded_scope_owned_guard(Registration(generation)))
}

fn handle_for(def: &ActionDef) -> ActionHandle {
    ActionHandle {
        _thread: std::marker::PhantomData,
        id: def.id.clone(),
        window: def.owner_window,
    }
}

/// Whether `generation` is still the registration behind `handle`'s identity.
#[cfg_attr(debug_assertions, inline(never))]
fn is_registered_generation(handle: &ActionHandle, generation: u64) -> bool {
    ACTIONS.with(|a| {
        a.borrow()
            .get(&(handle.id.clone(), handle.window))
            .is_some_and(|def| def.generation == generation)
    })
}

/// Deliver `generation`'s invocations to `handler` while that generation is
/// registered and enabled; released with the registration (`drop_handler`).
#[cfg_attr(debug_assertions, inline(never))]
fn attach_handler(
    handle: &ActionHandle,
    event: &Event<()>,
    generation: u64,
    handler: Box<dyn Fn()>,
) {
    let reference = handle.clone();
    let subscription = event.subscribe(move |_| {
        if reference
            .definition()
            .is_some_and(|def| def.generation == generation && def.is_enabled())
        {
            handler();
        }
    });
    HANDLERS.with(|handlers| {
        handlers.borrow_mut().insert(generation, subscription);
    });
}

/// Explicit-owner registration, matching resources and mutations.
///
/// The scope that registers a command owns it: `scope.action(def, handler)` registers an [`ActionDef`], and the command is unregistered when that scope ends.
pub trait ActionScopeExt: scope_ext_sealed::Sealed {
    /// Own both the registration and invocation handler in this scope.
    fn action(&self, def: ActionDef, handler: impl Fn() + 'static) -> ActionHandle;
}
mod scope_ext_sealed {
    pub trait Sealed {}
    impl Sealed for openapp_signals::SignalScope {}
}
impl ActionScopeExt for openapp_signals::SignalScope {
    fn action(&self, def: ActionDef, handler: impl Fn() + 'static) -> ActionHandle {
        // `self` is a live owner, so a refusal can only come from this scope
        // retiring during registration; the handle is then an inert reference.
        self.run(|| scoped_action_or_inert(def, handler))
    }
}

/// Test-support — clear the whole registry (thread-local, so this only
/// affects the calling thread's view).
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn clear_actions_for_test() {
    remove_matching(&|_| true);
    ACTION_WINDOW.with(|window| window.set(None));
    REVISION.with(|revision| revision.set(0));
}

// Registry-semantics tests live in
// `openapp-widget/tests/behav_menu_tier3a_action_registry.rs` (signal
// thread-affinity requires the file-local singleton-worker pin, which
// in-module libtest tests — scheduled on arbitrary worker threads —
// cannot provide).

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform_services::commands::actions",
        Affinity::OwnerThread,
        &[
            "openapp_platform_services::commands::ACTIONS",
            "openapp_platform_services::commands::HANDLERS",
            "openapp_platform_services::commands::ACTION_WINDOW",
            "openapp_platform_services::commands::REVISION",
        ],
        clear_actions_for_test,
    ))?;
    Ok(())
}

#[cfg(test)]
#[test]
fn w606_registered_action_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        register_action(ActionDef::new("w606.fixture", "Fixture"));
        assert!(!registered_actions().is_empty());
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .unwrap();
        assert!(registered_actions().is_empty());
    });
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    use openapp_signals::{ReadObserver, SignalRuntime, SignalScope};
    use std::rc::Rc;

    /// A registration whose owner retires while `register_action` replaces
    /// the previous holder of the identity (the old handler was the owner's
    /// last holder) must leave nothing behind: no orphaned definition
    /// without a handler or a retirement guard.
    #[test]
    fn a_scope_retired_during_registration_leaves_no_registration_behind() {
        openapp_test_worker::on_main(|| {
            let owner = SignalScope::new();
            let ctx = owner
                .run(openapp_signals::ScopeContext::current)
                .expect("owner is live");
            let old = SignalScope::new();
            old.action(ActionDef::new("owned.retired", "Old"), move || {
                let _ = &owner;
            });
            let outcome = ctx
                .try_run(|| scoped_action(ActionDef::new("owned.retired", "New"), || {}))
                .expect("the owner is alive when the call starts");
            let handle = ActionHandle::new("owned.retired");
            assert!(
                handle.definition().is_none(),
                "a registration whose owner retired mid-call must be rolled back"
            );
            assert_eq!(
                outcome.map_err(ScopedActionRefused::into_handle),
                Err(handle.clone()),
                "the caller is told that nothing was registered"
            );
            drop(old);
            assert!(registered_actions().iter().all(|d| d.id != *handle.id()));
        });
    }

    #[test]
    fn scoped_action_after_its_scope_dropped_registers_nothing() {
        openapp_test_worker::on_main(|| {
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let scope = SignalScope::new();
            drop(scope);
            // No explicit scope is current any more (the dropped one, or none).
            let refused = scoped_action(ActionDef::new("owned.no_scope", "Orphan"), move || {
                count.set(count.get() + 1)
            })
            .expect_err("no live owner, so nothing may register");
            assert_eq!(refused.handle().id().as_str(), "owned.no_scope");
            let handle = refused.into_handle();
            assert!(handle.definition().is_none());
            assert!(!handle.invoke_in(WindowId::MAIN));
            assert!(!run_action(&"owned.no_scope".into()));
            assert!(registered_actions().iter().all(|d| d.id != *handle.id()));
            SignalRuntime::flush();
            assert_eq!(calls.get(), 0);
        });
    }

    #[test]
    fn stamping_a_window_onto_a_scope_owned_action_is_refused_without_change() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let handle = scope.action(ActionDef::new("owned.stamp", "Stamp"), || {});
            assert!(!set_action_owner_window(handle.id(), WindowId::MAIN));
            assert!(
                handle.definition().is_some(),
                "the registration is untouched"
            );
            assert!(ActionHandle::for_window("owned.stamp", WindowId::MAIN)
                .definition()
                .is_none());
            register_action(ActionDef::new("owned.unscoped", "Unscoped"));
            assert!(set_action_owner_window(
                &"owned.unscoped".into(),
                WindowId::MAIN
            ));
            assert!(ActionHandle::for_window("owned.unscoped", WindowId::MAIN)
                .definition()
                .is_some());
        });
    }

    #[test]
    fn replacement_retirement_and_queued_invocations_follow_generations() {
        openapp_test_worker::on_main(|| {
            let old = SignalScope::new();
            let next = SignalScope::new();
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let handle = old.action(ActionDef::new("owned.replace", "Old"), move || {
                count.set(count.get() + 1)
            });
            assert!(handle.invoke_in(WindowId::MAIN));
            let count = calls.clone();
            next.action(ActionDef::new("owned.replace", "New"), move || {
                count.set(count.get() + 10)
            });
            SignalRuntime::flush();
            assert_eq!(
                calls.get(),
                0,
                "queued old-generation delivery must be discarded"
            );
            drop(old);
            assert_eq!(handle.definition().unwrap().title.peek(), "New");
            assert!(handle.invoke_in(WindowId::MAIN));
            SignalRuntime::flush();
            assert_eq!(calls.get(), 10);
            drop(next);
            assert!(handle.definition().is_none());
            assert!(!handle.invoke_in(WindowId::MAIN));
        });
    }

    #[test]
    fn membership_is_reactive_and_handles_do_not_keep_the_owner_alive() {
        openapp_test_worker::on_main(|| {
            let reference = ActionHandle::new("owned.late");
            let observer = ReadObserver::new();
            observer.track(|| assert!(reference.definition().is_none()));
            observer.acknowledge(observer.revision());
            let scope = SignalScope::new();
            scope.action(ActionDef::new("owned.late", "Here"), || {});
            assert!(observer.is_dirty());
            observer.acknowledge(observer.revision());
            drop(scope);
            assert!(observer.is_dirty());
            assert!(reference.definition().is_none());
        });
    }

    #[test]
    fn same_command_in_two_windows_is_isolated_and_close_retires_only_its_owner() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let first = WindowId::MAIN;
            let second = WindowId::from_raw(std::num::NonZeroU64::new(991).unwrap());
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let a = scope.action(
                ActionDef::new("owned.window", "First").owner_window(first),
                move || count.set(count.get() + 1),
            );
            let count = calls.clone();
            let b = scope.action(
                ActionDef::new("owned.window", "Second").owner_window(second),
                move || count.set(count.get() + 10),
            );
            assert!(!a.invoke_in(second));
            assert!(!b.invoke_in(first));
            assert!(run_action_in(a.id(), first));
            assert!(run_action_in(b.id(), second));
            SignalRuntime::flush();
            assert_eq!(calls.get(), 11);
            evict_actions_owned_by_closed_window(first);
            assert!(a.definition().is_none());
            assert!(b.definition().is_some());
        });
    }

    #[test]
    fn disabled_local_command_shadows_global_and_cannot_fire_after_gate_changes() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let enabled = Signal::new(false);
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            scope.action(ActionDef::new("owned.shadow", "Global"), move || {
                count.set(count.get() + 100)
            });
            let count = calls.clone();
            let local = scope.action(
                ActionDef::new("owned.shadow", "Local")
                    .owner_window(WindowId::MAIN)
                    .enabled_when(enabled.clone()),
                move || count.set(count.get() + 1),
            );
            assert!(!run_action_in(local.id(), WindowId::MAIN));
            assert_eq!(
                registered_actions_in(WindowId::MAIN)
                    .into_iter()
                    .filter(|d| d.id == *local.id())
                    .count(),
                1
            );
            enabled.set(true);
            assert!(local.invoke_in(WindowId::MAIN));
            enabled.set(false);
            SignalRuntime::flush();
            assert_eq!(calls.get(), 0);
        });
    }
    #[test]
    fn replacement_releases_the_old_callback_before_its_scope_retires() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let captured = Rc::new(());
            let weak = Rc::downgrade(&captured);
            scope.action(ActionDef::new("owned.capture", "Old"), move || {
                let _ = Rc::strong_count(&captured);
            });
            assert!(weak.upgrade().is_some());
            scope.action(ActionDef::new("owned.capture", "New"), || {});
            assert!(
                weak.upgrade().is_none(),
                "replacement must release obsolete callbacks immediately"
            );
        });
    }
    #[test]
    fn menu_metadata_and_activation_use_receiving_context_without_changing_focus() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            let second = WindowId::from_raw(std::num::NonZeroU64::new(995).unwrap());
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            scope.action(
                ActionDef::new("owned.menu", "First").owner_window(WindowId::MAIN),
                move || count.set(count.get() + 1),
            );
            let count = calls.clone();
            scope.action(
                ActionDef::new("owned.menu", "Second").owner_window(second),
                move || count.set(count.get() + 10),
            );
            let row = crate::MenuItem::command("owned.menu");
            let _first = ActionWindowContext::enter(WindowId::MAIN);
            assert_eq!(row.label().as_deref(), Some("First"));
            {
                let _second = ActionWindowContext::enter(second);
                assert_eq!(row.label().as_deref(), Some("Second"));
                assert!(row.activate());
            }
            assert_eq!(row.label().as_deref(), Some("First"));
            assert!(row.activate());
            SignalRuntime::flush();
            assert_eq!(calls.get(), 11);
        });
    }
}
