//! UI event vocabulary — the public types every downstream crate uses to
//! talk about user input and lifecycle events.
//!
//! This module defines:
//!
//! - [`UiEvent`] — flat, exhaustive enum carrying every input /
//!   lifecycle event the runtime dispatches to widgets. Mouse, keyboard, IME,
//!   focus, file drag-and-drop, and internal widget-to-widget drag-and-drop
//!   variants all live in this single enum (no nested `KeyEvent` /
//!   `MouseEvent` substructs).
//! - [`Key`] — flat, exhaustive enum aligned to winit's `NamedKey`
//!   plus a `Character(String)` variant for layout-translated single
//!   keystrokes.
//! - [`MouseButton`] — exhaustive enum with the standard five
//!   buttons plus an `Other(u16)` escape hatch for HID button codes.
//! - [`Modifiers`] — hand-rolled bitflags-style struct (no `bitflags`
//!   dependency). Carries
//!   `shift` / `ctrl` / `alt` / `cmd` / `accelerator` boolean fields and
//!   five `pub const` named values plus `BitOr` / `BitAnd` family ops.
//! - [`EventResult`] — two-variant dispatch primitive
//!   (`Handled` / `Ignored`): a handler consumes the event or lets it
//!   continue along the dispatch path.
//! - [`WidgetId`] — the opaque widget identity the `UiEvent::InternalDrag*`
//!   variants carry.
//!
//! No `unsafe` — this is a pure-types module; the backends translate their
//! native events into `UiEvent`.

#![deny(unsafe_code)]

use openapp_geo::{
    space::{Point, Window},
    Size,
};
use std::any::TypeId;
use std::path::PathBuf;

// ─────────────────────────────────────────────────────────────────────────
// UiEvent — the flat input / lifecycle vocabulary
// ─────────────────────────────────────────────────────────────────────────

/// Top-level UI event, a flat-variant enum.
///
/// Exhaustive: a variant a 0.x release adds (touch, gamepad, IME
/// mode changes) is a compile error in an exhaustive `match` in user code; a
/// handler that ends in a default arm keeps compiling.
///
/// The variants carry plain owned payloads — no foreign types from `winit`,
/// `objc2`, or any other backend appear in any field; the backends translate
/// their native events (e.g. `winit::event::WindowEvent`) into `UiEvent`.
///
/// # Coordinate space of the spatial `pos` fields
///
/// The `pos` on the pointer variants (`MouseDown` / `MouseUp` / `MouseMove` /
/// `Scroll` / `Magnify` / `Rotate`) is **window-local logical pixels at the
/// platform boundary** — that is what the backend translation produces and
/// what an interceptor-less / raw consumer (the runtime's own hit-test,
/// pointer-capture bookkeeping, DevTools Hit-Test Replay) reads.
///
/// When the widget layer DELIVERS one of these events to
/// `openapp_widget::Widget::handle`, the dispatcher re-expresses `pos` in the
/// **recipient widget's committed-bounds coordinate space**: it folds in the
/// recipient's accumulated enclosing scroll offset and sticky pin so a
/// handler's `pos − committed_bounds` math is correct under an external
/// `ScrollArea` (`DESIGN_EVENT_SPACE.md`). For a widget with no scroll/sticky
/// ancestor the two spaces coincide (delta = 0). A handler that needs the
/// original window point back uses `EventCtx::to_window`. Every `pos` carries
/// the event's marker, including file/drop/internal-drag variants: raw platform
/// routing uses `UiEvent<Window>`, and any delivery through Widget::handle uses
/// `UiEvent<Committed>`. GeometryBounds localizes that event to `UiEvent<Local>`.
/// Per-variant references to window coordinates describe the platform edge.
#[derive(Clone, Debug)]
pub enum UiEvent<S = Window> {
    // ── Mouse ────────────────────────────────────────────────────────────
    /// A mouse button was pressed at `pos` (in window-local logical pixels)
    /// while `modifiers` were held.
    MouseDown {
        /// Pointer position in window-local logical pixels.
        pos: Point<S>,
        /// The button that was pressed.
        button: MouseButton,
        /// Modifier keys held at press time.
        modifiers: Modifiers,
        /// Consecutive-click count for THIS press, mirroring AppKit's
        /// `NSEvent.clickCount`: `1` for a fresh press, `2` for the second
        /// press of a double-click, `3` for a triple, and so on (saturating).
        /// Synthesized at translation time by the per-window multi-click
        /// tracker (same button, within the double-click interval, within
        /// the position slop — see `event_translate::ClickCounter`); winit
        /// 0.30 does not report a native count. Synthetic/test events that
        /// don't care use `1`. Consumers wanting the native macOS text
        /// gesture mapping treat `2` as select-word and `>= 3` as
        /// select-line/paragraph.
        click_count: u8,
    },
    /// A mouse button was released at `pos` while `modifiers` were held.
    MouseUp {
        /// Pointer position in window-local logical pixels.
        pos: Point<S>,
        /// The button that was released.
        button: MouseButton,
        /// Modifier keys held at release time.
        modifiers: Modifiers,
    },
    /// The pointer moved to `pos` while `modifiers` were held.
    MouseMove {
        /// Pointer position in window-local logical pixels.
        pos: Point<S>,
        /// Modifier keys held while the move was reported.
        modifiers: Modifiers,
    },
    /// Native modifier-state change without pointer motion. The widget runtime
    /// delivers this to the live pointer-gesture owner, rather than inventing a
    /// mouse move or treating a modifier key as an activation shortcut.
    ModifiersChanged {
        /// The same authoritative snapshot carried by subsequent native input.
        modifiers: Modifiers,
    },
    /// The pointer entered the window's client area.
    MouseEnter,
    /// The pointer left the window's client area.
    MouseLeave,
    /// Cancel an outstanding pointer press without release activation.
    /// Used when a touch contact is cancelled or becomes a multitouch gesture.
    PointerCancelled,
    /// A scroll-wheel / trackpad scroll event at `pos`. Both axes are
    /// reported in logical pixels per second; backends that report
    /// notch-counted wheels convert to logical pixels at translation time.
    Scroll {
        /// Pointer position at the time of the scroll.
        pos: Point<S>,
        /// Horizontal scroll delta in logical pixels (positive = right).
        delta_x: f32,
        /// Vertical scroll delta in logical pixels (positive = down).
        delta_y: f32,
        /// Modifier keys held while the scroll was reported. Carried so
        /// widgets can distinguish (e.g.) plain-scroll from accelerator-scroll
        /// (`Cmd`/`Ctrl`+scroll) without a side channel — matching the
        /// `modifiers` the other pointer/key variants already carry.
        modifiers: Modifiers,
        /// Trackpad gesture phase (see [`ScrollPhase`]). Drives the
        /// dispatcher's macOS scroll-gesture LATCH: a continuous swipe
        /// stays with the viewport that first consumed it and stops dead
        /// at its boundary; chaining to an outer viewport happens only
        /// between gestures. Legacy discrete wheels arrive as bare
        /// [`ScrollPhase::Moved`] (no surrounding `Started`/`Ended`) and
        /// chain per-event.
        phase: ScrollPhase,
    },

    // ── Trackpad gestures (v0.1, macOS) ──────────────────────────────────
    /// A trackpad **pinch / magnify** gesture at `pos`. `delta` is the
    /// incremental change in scale this frame — positive magnifies (zoom
    /// in), negative shrinks — matching AppKit's `magnify:` / winit's
    /// `PinchGesture` semantics. Always finite: a non-finite winit delta
    /// (`NaN`/±∞) drops the gesture at translation, never reaching here.
    /// `pos` is the gesture focal point (zoom toward the cursor).
    Magnify {
        /// Pointer position at the time of the gesture (the zoom focal point).
        pos: Point<S>,
        /// Incremental scale change this frame (positive = zoom in). Finite.
        delta: f32,
        /// Modifier keys held during the gesture.
        modifiers: Modifiers,
    },
    /// A trackpad **two-finger rotation** gesture at `pos`. `delta` is the
    /// incremental rotation this frame, **in radians** (winit reports
    /// degrees; the translation layer converts so the framework speaks one
    /// rotation unit). Positive follows [`openapp_geo::Affine::rotate`]
    /// (clockwise in y-down screen space). Always finite (see [`Self::Magnify`]).
    /// `pos` is the gesture focal point (rotate about the cursor).
    Rotate {
        /// Pointer position at the time of the gesture (the rotation focal point).
        pos: Point<S>,
        /// Incremental rotation this frame, in radians. Finite.
        delta: f32,
        /// Modifier keys held during the gesture.
        modifiers: Modifiers,
        /// Gesture boundary; legacy synthetic increments use Moved.
        phase: ScrollPhase,
    },

    // ── Keyboard ─────────────────────────────────────────────────────────
    /// A key was pressed. `repeat` is `true` when the OS auto-repeat is
    /// firing the same key down again.
    KeyDown {
        /// The logical key identity (post layout translation).
        key: Key,
        /// Modifier keys held at press time.
        modifiers: Modifiers,
        /// `true` when this is an OS-driven auto-repeat fire.
        repeat: bool,
    },
    /// A key was released.
    KeyUp {
        /// The logical key identity.
        key: Key,
        /// Modifier keys held at release time.
        modifiers: Modifiers,
    },
    /// Layout-translated text produced by one or more keystrokes (including
    /// dead-key composition, Vietnamese telex, etc.). Distinct from
    /// [`UiEvent::KeyDown`] because some keys (Shift, F1, arrows) produce
    /// no text and some text (combined dead-keys) arrives without a single
    /// `KeyDown` it can be attached to.
    TextInput {
        /// The translated string. Always non-empty when emitted.
        text: String,
    },

    // ── IME ──────────────────────────────────────────────────────────────
    /// IME pre-edit (in-progress composition). `cursor` is `(start_byte,
    /// end_byte)` into `preedit`; `None` means the IME chose not to surface
    /// a caret (rare).
    ImeComposition {
        /// The current pre-edit string. Empty means "composition just
        /// reset" (still composing, but no characters to display yet).
        preedit: String,
        /// Optional `(start_byte, end_byte)` selection range inside
        /// `preedit`.
        cursor: Option<(usize, usize)>,
    },
    /// Composition finished; `text` is the committed string to insert at
    /// the caret.
    ImeCommit {
        /// The committed text to insert.
        text: String,
    },
    /// The registered model has committed through the runtime IME protocol.
    /// Editors publish committed observations and invalidate spelling here.
    ImeModelCommitted,
    /// Provisional model presentation changed or was reverted. This event must
    /// repaint/republish AX without publishing committed text or recording undo.
    ImeModelPreeditChanged,
    /// An incoming IME composition (pre-edit) string exceeded the 1 MB hard
    /// cap ([`crate::ime::MAX_IME_COMPOSITION_BYTES`]) and was truncated to
    /// the nearest UTF-8 character boundary ≤ cap before being stored in the
    /// composition state. IME input is a bounded input: the breach action
    /// is *truncate-with-warning*, never an
    /// error return: a hostile or buggy IME backend cannot drive unbounded
    /// allocation, and a multi-byte codepoint straddling the cap is dropped
    /// whole rather than split (the truncated string is always valid UTF-8).
    ///
    /// The runtime surfaces this so apps/diagnostics can observe the breach;
    /// the composition itself continues with the truncated text.
    ImeCompositionTruncated {
        /// Byte length of the original (untruncated) composition string the
        /// IME delivered.
        original_len: usize,
        /// Byte length of the composition string after truncation to the
        /// nearest char boundary ≤ cap. Always `<= original_len` and
        /// `<= MAX_IME_COMPOSITION_BYTES`, and always a valid UTF-8 length
        /// (the truncation never splits a codepoint).
        truncated_len: usize,
    },
    /// The OS IME service reported that composition input is now DISABLED for
    /// this window (winit `Ime::Disabled`): the input context was deactivated
    /// — focus left the editable region at the OS level, the IME service
    /// stopped, or the OS tore down an in-flight composition.
    ///
    /// The runtime drives its per-window `ImeStateMachine` through
    /// `on_disabled()` and CANCELS (does not commit) any in-flight marked
    /// preedit, so a mid-composition OS disable lands the machine back in
    /// `Idle` and reverts the model rather than stranding a dangling preedit.
    /// Distinct from [`UiEvent::FocusLost`], which is a window-level focus
    /// change; this is the OS IME-context lifecycle notification. Idempotent
    /// downstream (a disable while already `Idle` is a no-op settle).
    ImeDisabled,

    // ── Window / lifecycle ───────────────────────────────────────────────
    /// The window was resized to `new_size` (logical pixels).
    Resize {
        /// New client-area size in logical pixels.
        new_size: Size,
    },
    /// The window gained keyboard focus.
    FocusGained,
    /// The window lost keyboard focus.
    FocusLost,

    // ── External drag-and-drop (OS → window) ────────────────────────────
    /// The user is hovering a drag of one or more file paths over the
    /// window. The runtime offers the paths to the drop target under the
    /// pointer as a `DroppedFiles` payload.
    FileHovered {
        /// The list of file paths being hovered.
        paths: Vec<PathBuf>,
        /// The pointer position over the window during hover.
        pos: Point<S>,
    },
    /// The user cancelled a file-drag-hover (moved the drag back outside).
    FileHoveredCancelled,
    /// The user dropped one or more files at `pos`.
    FileDrop {
        /// The list of file paths that were dropped.
        paths: Vec<PathBuf>,
        /// The pointer position at drop time.
        pos: Point<S>,
    },

    // ── Internal drag-and-drop (widget → widget) ─────────────────────────
    /// A widget started an internal drag carrying a typed payload.
    InternalDragStarted {
        /// The widget the drag originated from.
        source: WidgetId,
        /// The `TypeId` of the typed payload (no foreign types crossing
        /// the public boundary).
        payload_type_id: TypeId,
        /// The pointer position when the drag began.
        pos: Point<S>,
    },
    /// The internal drag is hovering over a new position.
    InternalDragOver {
        /// Pointer position during hover.
        pos: Point<S>,
        /// The `TypeId` of the typed payload.
        payload_type_id: TypeId,
    },
    /// The user dropped an internal drag at `pos`.
    InternalDrop {
        /// The widget the drag originated from.
        source: WidgetId,
        /// The `TypeId` of the typed payload.
        payload_type_id: TypeId,
        /// The pointer position at drop time.
        pos: Point<S>,
    },
    /// The internal drag was cancelled (Esc pressed, source widget gone).
    InternalDragCancelled,
}

// ─────────────────────────────────────────────────────────────────────────
// WidgetId — re-exported from openapp-geo (Q41 canonical home)
// ─────────────────────────────────────────────────────────────────────────

// Per Staff Adjudication 7-amendment (Q41), `WidgetId` lives in
// `openapp-geo` — the bottom-of-tree zero-dep crate. `openapp-platform`
// re-exports it so the `UiEvent::InternalDrag*` variants below pick up
// the canonical type. The original P0.4 forward-declaration here was an
// implementation expedient before the dep-graph cleanup landed.
pub use openapp_geo::WidgetId;

// ─────────────────────────────────────────────────────────────────────────
// ScrollPhase — trackpad gesture phase on UiEvent::Scroll
// ─────────────────────────────────────────────────────────────────────────

/// Gesture phase of a [`UiEvent::Scroll`] event, mirroring the AppKit
/// `NSEvent.phase` / winit `TouchPhase` vocabulary the macOS backend
/// reports for trackpad scrolls.
///
/// The dispatcher uses these boundaries to implement macOS **scroll-gesture
/// latching**: at `Started` the gesture opens un-latched; the first scroll
/// event a viewport actually consumes (moves on) latches the whole gesture
/// to that viewport; every later event in the gesture is delivered only to
/// the latched widget — and is consumed even when the viewport is at its
/// end, so a continuous swipe stops dead at the boundary instead of
/// spilling into an outer scroll. `Ended` closes the gesture; the *next*
/// gesture re-resolves, which is when chaining to the outer viewport
/// happens.
///
/// Legacy discrete mouse wheels have no gesture: each notch arrives as a
/// bare [`ScrollPhase::Moved`] with no surrounding `Started`/`Ended`
/// (winit itself cannot distinguish a notch from a mid-gesture trackpad
/// event), and an un-latched `Moved` resolves per-event — the plain
/// consume-iff-moved chaining.
///
/// macOS momentum (the post-flick coast) re-reports as a fresh `Started`
/// through winit 0.30, so momentum re-resolves the latch rather than
/// inheriting it — the closest the backend vocabulary allows to AppKit's
/// keep-latched momentum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollPhase {
    /// A finger-down trackpad gesture (or a momentum coast) began. macOS
    /// often reports the `Began` event with a zero delta — consumers must
    /// not assume `Started` carries movement.
    Started,
    /// Mid-gesture movement — or a legacy discrete wheel notch when no
    /// `Started` preceded it.
    Moved,
    /// The gesture ended (fingers lifted) or was cancelled by the system.
    Ended,
}

// ─────────────────────────────────────────────────────────────────────────
// MouseButton
// ─────────────────────────────────────────────────────────────────────────

/// Mouse button identifier. Buttons beyond the standard five are surfaced
/// via `Other(u16)` (the kernel HID button code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Primary button (left-handed remapping handled by the OS layer).
    Left,
    /// Secondary button.
    Right,
    /// Middle / wheel-click button.
    Middle,
    /// Side-button "back" (history-back gesture).
    Back,
    /// Side-button "forward" (history-forward gesture).
    Forward,
    /// Any other HID-reported button, by raw code.
    Other(u16),
}

// ─────────────────────────────────────────────────────────────────────────
// Key — logical key identity, winit-NamedKey-aligned
// ─────────────────────────────────────────────────────────────────────────

/// Logical key identifier. Flat enum (no nested layouts) so widget code
/// matches on `Key::Enter` etc. directly.
///
/// `Character(String)` carries the printable Unicode produced by a layout
/// translation when a single keystroke yields a single grapheme (`"a"`,
/// `"?"`, `"é"`). Multi-char composition arrives via
/// [`UiEvent::TextInput`]; this enum carries the *physical* key intent
/// post layout translation.
///
/// The named variants are aligned to winit's `NamedKey`, minus the
/// IME-specific virtual keys.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Layout-translated single-grapheme printable key (e.g. `"a"`,
    /// `"?"`, `"é"`).
    Character(String),

    // ── Whitespace ──
    /// The space-bar key.
    Space,
    /// Horizontal-tab key.
    Tab,
    /// Enter / Return key.
    Enter,
    /// Backspace key (erases backward).
    Backspace,
    /// Forward-delete key.
    Delete,

    // ── Navigation ──
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page-up key.
    PageUp,
    /// Page-down key.
    PageDown,

    // ── Editing ──
    /// Escape key.
    Escape,
    /// Insert key.
    Insert,

    // ── Function row (F1..F24) ──
    /// F1.
    F1,
    /// F2.
    F2,
    /// F3.
    F3,
    /// F4.
    F4,
    /// F5.
    F5,
    /// F6.
    F6,
    /// F7.
    F7,
    /// F8.
    F8,
    /// F9.
    F9,
    /// F10.
    F10,
    /// F11.
    F11,
    /// F12.
    F12,
    /// F13.
    F13,
    /// F14.
    F14,
    /// F15.
    F15,
    /// F16.
    F16,
    /// F17.
    F17,
    /// F18.
    F18,
    /// F19.
    F19,
    /// F20.
    F20,
    /// F21.
    F21,
    /// F22.
    F22,
    /// F23.
    F23,
    /// F24.
    F24,

    // ── Modifier-as-key (the modifier itself was pressed) ──
    /// Shift modifier key (left or right; the OS layer picks one).
    Shift,
    /// Control modifier key.
    Ctrl,
    /// Alt / Option modifier key.
    Alt,
    /// Meta / Super / Command modifier key.
    Meta,

    // ── Lock keys ──
    /// Caps-lock key.
    CapsLock,
    /// Num-lock key.
    NumLock,
    /// Scroll-lock key.
    ScrollLock,

    // ── Misc ──
    /// Print-screen / system-request key.
    PrintScreen,
    /// Pause / break key.
    Pause,
    /// Context-menu (right-click) key.
    ContextMenu,

    /// Anything else, by platform-defined string identifier (e.g.
    /// `"MediaPlayPause"`, `"AudioVolumeUp"`).
    Named(String),
}

// ─────────────────────────────────────────────────────────────────────────
// Modifiers — hand-rolled bitflags-style
// ─────────────────────────────────────────────────────────────────────────

/// Modifier-key flags. `accelerator` is a virtual modifier that maps to:
///
/// - macOS: Cmd
/// - Windows / Linux: Ctrl
///
/// Apps writing keyboard shortcuts use `Modifiers::ACCELERATOR` instead of
/// `Modifiers::CMD` or `Modifiers::CTRL` to avoid `cfg(target_os)` per
/// shortcut. The platform translation layer (winit → `UiEvent`)
/// sets *both* the concrete bit (`cmd` on macOS, `ctrl` elsewhere) and the
/// virtual `accelerator` bit at event-production time.
///
/// Implemented as a plain struct of `bool`s with hand-rolled `BitOr` /
/// `BitAnd` family ops — no `bitflags` crate dependency: a third-party
/// crate for five booleans is not worth the dependency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Modifiers {
    /// Shift held.
    pub shift: bool,
    /// Control held.
    pub ctrl: bool,
    /// Alt / Option held.
    pub alt: bool,
    /// Cmd / Super / Meta held.
    pub cmd: bool,
    /// Virtual accelerator: `cmd` on macOS, `ctrl` elsewhere. Set by the
    /// platform translation layer alongside the concrete bit.
    pub accelerator: bool,
}

impl Modifiers {
    /// This set with Shift held (`true`) or released (`false`).
    #[must_use]
    pub const fn with_shift(mut self, held: bool) -> Self {
        self.shift = held;
        self
    }
    /// This set with Control held or released.
    #[must_use]
    pub const fn with_ctrl(mut self, held: bool) -> Self {
        self.ctrl = held;
        self
    }
    /// This set with Alt / Option held or released.
    #[must_use]
    pub const fn with_alt(mut self, held: bool) -> Self {
        self.alt = held;
        self
    }
    /// This set with Cmd / Super / Meta held or released.
    #[must_use]
    pub const fn with_cmd(mut self, held: bool) -> Self {
        self.cmd = held;
        self
    }
    /// This set with the virtual accelerator bit set or cleared.
    #[must_use]
    pub const fn with_accelerator(mut self, held: bool) -> Self {
        self.accelerator = held;
        self
    }

    /// Whether the platform command modifier is held. Delegates to the shared
    /// Shortcut matcher; physical Control/Super alone means command only on
    /// the platform where it is the primary accelerator.
    pub fn command(self) -> bool {
        crate::shortcut::Shortcut::modifiers_match(
            Self::ACCELERATOR,
            self,
            openapp_geo::Platform::current(),
            crate::shortcut::ModifierMatch::Superset,
        )
    }

    /// Whether this is a global accelerator-class modifier set, including
    /// explicitly physical Control/Super chords as well as the portable one.
    pub fn accelerator_class(self) -> bool {
        crate::shortcut::Shortcut::accelerator_class(self, openapp_geo::Platform::current())
    }

    pub(crate) fn with_platform_accelerator(self, platform: openapp_geo::Platform) -> Self {
        crate::shortcut::stamp_accelerator(self, platform)
    }

    /// All modifiers cleared. Compose via `BitOr` for richer values.
    pub const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
        accelerator: false,
    };

    /// Shift only.
    pub const SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: false,
        alt: false,
        cmd: false,
        accelerator: false,
    };

    /// Control only.
    pub const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
        cmd: false,
        accelerator: false,
    };

    /// Alt / Option only.
    pub const ALT: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: true,
        cmd: false,
        accelerator: false,
    };

    /// Cmd / Super / Meta only.
    pub const CMD: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: true,
        accelerator: false,
    };

    /// Virtual accelerator. Use this in shortcut definitions to stay
    /// platform-portable. The platform layer pairs the virtual bit with
    /// the concrete `cmd` (macOS) or `ctrl` (other) bit at translation
    /// time; constructing this constant directly does NOT imply `cmd` or
    /// `ctrl` — those bits stay clear.
    pub const ACCELERATOR: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
        accelerator: true,
    };

    /// A plain accelerator chord on `platform`: the virtual accelerator is
    /// held and NO other concrete
    /// modifier that would make it a different chord — no Alt, and not the
    /// platform's "other" primary key (⌃ on macOS, Win off macOS). Shift is
    /// allowed (⌘⇧Z / Ctrl+Shift+Z). This is the guard every widget-level
    /// shortcut arm (`⌘Z`-style) uses, so the same arm fires for Ctrl+Z on
    /// Windows.
    pub fn is_accelerator_chord(self, platform: openapp_geo::Platform) -> bool {
        // Shift extends a command; Alt and the other physical primary remain
        // Exact extras.
        crate::shortcut::Shortcut::modifiers_match(
            Self::ACCELERATOR | (self & Self::SHIFT),
            self,
            platform,
            crate::shortcut::ModifierMatch::Exact,
        )
    }

    /// The concrete modifier bit that the platform pairs with
    /// `ACCELERATOR` on the current target — `Modifiers::CMD` on macOS,
    /// `Modifiers::CTRL` elsewhere. Used by the platform translation layer
    /// when emitting events; widget code should match on the
    /// `accelerator` field rather than this.
    ///
    /// The explicit platform also supports fixtures with pinned navigation policy.
    #[doc(hidden)]
    pub const fn accelerator_concrete(platform: openapp_geo::Platform) -> Modifiers {
        if platform.accelerator_is_command() {
            Self::CMD
        } else {
            Self::CTRL
        }
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Modifiers {
            shift: self.shift | rhs.shift,
            ctrl: self.ctrl | rhs.ctrl,
            alt: self.alt | rhs.alt,
            cmd: self.cmd | rhs.cmd,
            accelerator: self.accelerator | rhs.accelerator,
        }
    }
}

impl std::ops::BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

impl std::ops::BitAnd for Modifiers {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Modifiers {
            shift: self.shift & rhs.shift,
            ctrl: self.ctrl & rhs.ctrl,
            alt: self.alt & rhs.alt,
            cmd: self.cmd & rhs.cmd,
            accelerator: self.accelerator & rhs.accelerator,
        }
    }
}

impl std::ops::BitAndAssign for Modifiers {
    fn bitand_assign(&mut self, rhs: Self) {
        *self = *self & rhs;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// EventResult — three-phase dispatch primitive
// ─────────────────────────────────────────────────────────────────────────

/// Result returned from a `Widget::handle` (or equivalent) call to the
/// runtime's three-phase dispatcher.
///
/// Closed enum (no `#[non_exhaustive]`): the variant set is a dispatch
/// primitive, not extensible. Adding a fourth variant would silently change
/// the behavior of every existing `match`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventResult {
    /// Stop dispatch. The event is consumed by this widget.
    Handled,
    /// This widget did not consume the event; continue along the bubble
    /// path (an ancestor may handle it).
    Ignored,
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

impl openapp_geo::HorizontalKey for Key {
    fn reversed_horizontal(&self) -> Self {
        match self {
            Self::ArrowLeft => Self::ArrowRight,
            Self::ArrowRight => Self::ArrowLeft,
            _ => self.clone(),
        }
    }
}

impl<S> UiEvent<S> {
    /// Stable snake-case name shared by dispatch traces and consumers.
    pub fn kind(&self) -> &'static str {
        match self {
            UiEvent::MouseDown { .. } => "mouse_down",
            UiEvent::MouseUp { .. } => "mouse_up",
            UiEvent::MouseMove { .. } => "mouse_move",
            UiEvent::ModifiersChanged { .. } => "modifiers_changed",
            UiEvent::MouseEnter => "mouse_enter",
            UiEvent::MouseLeave => "mouse_leave",
            UiEvent::PointerCancelled => "pointer_cancelled",
            UiEvent::Scroll { .. } => "scroll",
            UiEvent::Magnify { .. } => "magnify",
            UiEvent::Rotate { .. } => "rotate",
            UiEvent::KeyDown { .. } => "key_down",
            UiEvent::KeyUp { .. } => "key_up",
            UiEvent::TextInput { .. } => "text_input",
            UiEvent::ImeComposition { .. } => "ime_composition",
            UiEvent::ImeCommit { .. } => "ime_commit",
            UiEvent::ImeModelCommitted => "ime_model_committed",
            UiEvent::ImeModelPreeditChanged => "ime_model_preedit_changed",
            UiEvent::ImeDisabled => "ime_disabled",
            UiEvent::ImeCompositionTruncated { .. } => "ime_composition_truncated",
            UiEvent::Resize { .. } => "resize",
            UiEvent::FocusGained => "focus_gained",
            UiEvent::FocusLost => "focus_lost",
            UiEvent::FileHovered { .. } => "file_hovered",
            UiEvent::FileHoveredCancelled => "file_hovered_cancelled",
            UiEvent::FileDrop { .. } => "file_drop",
            UiEvent::InternalDragStarted { .. } => "internal_drag_started",
            UiEvent::InternalDragOver { .. } => "internal_drag_over",
            UiEvent::InternalDrop { .. } => "internal_drop",
            UiEvent::InternalDragCancelled => "internal_drag_cancelled",
            // Exhaustive here, in the owning crate: new variants need a name.
        }
    }

    /// Position for every spatial event, in the event's coordinate space.
    pub fn position(&self) -> Option<openapp_geo::space::Point<S>> {
        match self {
            UiEvent::MouseDown { pos, .. }
            | UiEvent::MouseUp { pos, .. }
            | UiEvent::MouseMove { pos, .. }
            | UiEvent::Scroll { pos, .. }
            | UiEvent::Magnify { pos, .. }
            | UiEvent::Rotate { pos, .. }
            | UiEvent::FileHovered { pos, .. }
            | UiEvent::FileDrop { pos, .. }
            | UiEvent::InternalDragStarted { pos, .. }
            | UiEvent::InternalDragOver { pos, .. }
            | UiEvent::InternalDrop { pos, .. } => Some(*pos),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Modifiers::SHIFT | Modifiers::CTRL` produces a value with both bits
    /// set AND no other bits set; `BitOr` is idempotent; `BitAnd` masks
    /// correctly; `ACCELERATOR` is a virtual bit that does not imply
    /// `cmd` or `ctrl` at construction time (the platform translation
    /// layer pairs them at event-emit time).
    #[test]
    fn modifiers_bitor_has_no_aliasing() {
        let m = Modifiers::SHIFT | Modifiers::CTRL;
        assert!(m.shift, "shift bit must be set");
        assert!(m.ctrl, "ctrl bit must be set");
        assert!(!m.alt, "alt must be clear (no aliasing into other bits)");
        assert!(!m.cmd, "cmd must be clear");
        assert!(
            !m.accelerator,
            "accelerator must be clear (it is virtual; not implied by ctrl)"
        );

        // ACCELERATOR is a virtual modifier — the platform sets BOTH the
        // concrete (cmd or ctrl) AND the virtual bit at translation time.
        // At event-construction time inside this card, ACCELERATOR is
        // purely its own bit; constructing `Modifiers::ACCELERATOR` does
        // not imply `cmd` or `ctrl`.
        let a = Modifiers::ACCELERATOR;
        assert!(a.accelerator);
        assert!(!a.cmd);
        assert!(!a.ctrl);
        assert!(!a.shift);
        assert!(!a.alt);

        // BitOr is idempotent.
        let m2 = Modifiers::SHIFT | Modifiers::SHIFT;
        assert_eq!(m, m | Modifiers::CTRL);
        assert_eq!(m2, Modifiers::SHIFT);

        // BitAnd masks correctly.
        let only_shift = (Modifiers::SHIFT | Modifiers::ALT) & Modifiers::SHIFT;
        assert!(only_shift.shift);
        assert!(!only_shift.alt);
        assert!(!only_shift.ctrl);

        // NONE is the identity for BitOr.
        assert_eq!(Modifiers::SHIFT | Modifiers::NONE, Modifiers::SHIFT);
        // and the absorbing element for BitAnd.
        assert_eq!(Modifiers::SHIFT & Modifiers::NONE, Modifiers::NONE);

        // BitOrAssign + BitAndAssign agree with the binary ops.
        let mut acc = Modifiers::SHIFT;
        acc |= Modifiers::CTRL;
        assert_eq!(acc, Modifiers::SHIFT | Modifiers::CTRL);
        acc &= Modifiers::SHIFT;
        assert_eq!(acc, Modifiers::SHIFT);

        // ACCELERATOR maps to CMD on macOS, CTRL elsewhere — the const-fn
        // helper folds at compile time. The platform translation layer
        // uses this; widget code should match on the `accelerator` field.
        let concrete = Modifiers::accelerator_concrete(openapp_geo::Platform::current());
        #[cfg(target_os = "macos")]
        {
            assert_eq!(concrete, Modifiers::CMD);
            assert!(concrete.cmd);
            assert!(!concrete.ctrl);
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(concrete, Modifiers::CTRL);
            assert!(concrete.ctrl);
            assert!(!concrete.cmd);
        }
    }
}
