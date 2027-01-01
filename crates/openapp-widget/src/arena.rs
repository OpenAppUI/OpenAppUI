//! [`WidgetArena`] — slotmap-backed widget storage keyed by
//! [`WidgetId`].
//! Live IDs use the lower partition; detached_build throwaway IDs use the
//! reserved upper partition and are refused by the live insertion funnel.
//!
//! - Insert / remove / get + `WidgetId` minting via safe `NonZeroU64`
//!   arithmetic (`NonZeroU64::checked_add(1)` + `.expect("...")`, no
//!   `unsafe`).
//! - Reverse map `WidgetId → WidgetSlot` for O(1) removal-by-id.
//! - Idempotent removal (slotmap's generational keys make double-removal a
//!   no-op rather than UB).
//! - The per-node side tables the runtime reads: pseudo-state bits, dirty
//!   bits, parent links, capability records and accessibility relations.
//!
//! The arena stores widgets; the per-window runtime owns the lifecycle
//! around it (signal subscriptions, layout and accessibility nodes, focus),
//! which is why a mounted app removes widgets through the runtime — the
//! reactive nodes (`dynamic`, `for_each`) or [`crate::PaintCtx::queue_drop`]
//! — and never through `WidgetArena::remove` directly.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

use crate::widget_id_map::WidgetIdMap;
use crate::WidgetInternals;
use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::{Size, WidgetId};
use openapp_signals::{ReadSignal, Signal};
use slotmap::{new_key_type, SlotMap};

use crate::dirty::DirtyBits;
use crate::findable_registry::FindableRegistry;
use crate::handle::WidgetHandle;
use crate::text_registry::{make_text_model_registry_default, TextModelRegistry, TextModelToken};
use crate::widget::Widget;

/// State declared before an isolated component's immutable paint view is published.
/// `OnlyChild` requires exactly one registered structural child (e.g. popup content).
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone, Copy, Debug)]
pub enum DetachedPaintState {
    /// Declare the registered root component's appearance.
    Root(PseudoBits),
    /// Declare the appearance of its sole registered structural child.
    OnlyChild(PseudoBits),
}
#[cfg(any(test, feature = "__test-support"))]
impl From<PseudoBits> for DetachedPaintState {
    fn from(bits: PseudoBits) -> Self {
        Self::Root(bits)
    }
}

/// **The type of a node's pseudo-state bits**: ONE storage and
/// ONE signal per node, every reader and writer typed through this alias. The
/// bits widened from `u8` when the byte filled; the next bit is one constant
/// in [`pseudo`] and never another widening.
pub type PseudoBits = u16;

// Promote only requested state sources to signals. The enum has one authority:
// after promotion, all reads and runtime writes use the signal itself.
pub(crate) struct PseudoStateCell(RefCell<PseudoStateStorage>);
enum PseudoStateStorage {
    Plain(PseudoBits),
    Reactive(Signal<PseudoBits>),
}
impl PseudoStateCell {
    fn new(bits: PseudoBits) -> Self {
        Self(RefCell::new(PseudoStateStorage::Plain(bits)))
    }
    fn get(&self) -> PseudoBits {
        match &*self.0.borrow() {
            PseudoStateStorage::Plain(bits) => *bits,
            PseudoStateStorage::Reactive(signal) => signal.peek(),
        }
    }
    fn set(&self, bits: PseudoBits) {
        if self.get() == bits {
            return;
        }
        let mut storage = self.0.borrow_mut();
        match &mut *storage {
            PseudoStateStorage::Plain(value) => *value = bits,
            PseudoStateStorage::Reactive(signal) => signal.set(bits),
        }
    }
    fn source(&self) -> ReadSignal<PseudoBits> {
        let mut storage = self.0.borrow_mut();
        if let PseudoStateStorage::Plain(bits) = *storage {
            *storage = PseudoStateStorage::Reactive(Signal::new(bits));
        }
        match &*storage {
            PseudoStateStorage::Reactive(signal) => signal.read_only(),
            PseudoStateStorage::Plain(_) => unreachable!(),
        }
    }
}

type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;
struct CaretGeometryLifetime {
    id: openapp_signals::SignalId,
    retire: Rc<dyn Fn()>,
}

/// **Which of the two places an offset can name the caret stands at** (the
/// runtime's caret vocabulary, re-exported by
/// `openapp_text`).
///
/// At a boundary between a left-to-right and a right-to-left run, and at a
/// soft wrap, ONE offset has TWO visual positions: the trailing edge of the
/// character before it ([`Affinity::Upstream`]) and the leading edge of the
/// character after it ([`Affinity::Downstream`]). Everywhere else the two are
/// one place, and a caret there is `Downstream` — the default
/// convention, which lives in `openapp_text::CursorPos::point` / `range`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Affinity {
    /// The leading edge of the character AT the offset (the default).
    Downstream,
    /// The trailing edge of the character BEFORE the offset.
    Upstream,
}

/// **The caret's place as the runtime observes it**: its offset in Unicode
/// scalar values and its [`Affinity`].
/// Two placements are equal when both are equal — the caret moved when either
/// changed, so the runtime's IME edge re-publishes the anchor on an
/// affinity-only move.
///
/// **Units.** `usv` is a USV count, the unit of `openapp_text::CaretPos` and
/// `Caret::position_usv_signal()`. Nothing converts it to a byte offset through this
/// type: an editor's byte-side placement (byte + affinity, which the caret
/// geometry reads) is its own accessor with the unit in its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CaretPlacement {
    /// The offset, in Unicode scalar values.
    pub usv: usize,
    /// Which side of the offset the caret stands on.
    pub affinity: Affinity,
}

impl CaretPlacement {
    /// The caret at `usv` (Unicode scalar values) on the `affinity` side.
    pub const fn new(usv: usize, affinity: Affinity) -> Self {
        Self { usv, affinity }
    }
}

/// **Clean caret/editing redesign — a focused field's caret VIEW.**
///
/// The runtime owns one of these per caret-bearing widget (registered from
/// the widget's `mount` lazy hook, exactly like the
/// `caret_position_registry` entry). It is the declarative replacement for
/// the retired caret-visibility vtable hook: the runtime resolves a
/// focused field's blink-`visible` signal AND its current caret rect through
/// this one value rather than two `&self` trait calls.
///
/// **Layer discipline (Layer-4/6).** Both fields name ONLY `openapp-geo`
/// ([`Rect`](openapp_geo::Rect)) and `openapp-signals` ([`Signal`]) types — `openapp-widget`
/// must NOT name `openapp-text`. The `local_rect` closure body is built
/// *inside* the widget crate (`openapp-widgets`), which CAN reach
/// `openapp-text`; only the erased `Rc<dyn Fn() -> Option<Rect>>` crosses
/// the boundary here.
///
/// - `visible` — the caret's blink phase. The focus-gated blink timer
///   toggles it (`peek()`+`set()`, no tracking edge); `true` ⇒ draw the
///   caret this frame, `false` ⇒ clear it.
/// - `local_rect` — the caret sliver in the widget's LOCAL coordinate space
///   (`bounds.origin`-relative), or `None` for a not-yet-laid-out / caretless
///   field. The runtime adds the field's `bounds.origin` to lift it to
///   window-logical coordinates. This is the SAME geometry the painter draws
///   AND the IME candidate-window publisher reads (one source of truth — the
///   retired `__ime_caret_rect_local` vtable hook folded into this resolver).
/// Grid-cell editors use the same owner-based lift: their Anchored root
/// publishes the actual cell placement into the canonical widget bounds.
pub struct CaretView {
    prepared_rect: Option<Signal<Option<LocalRect>>>,
    geometry_lifetime: Option<CaretGeometryLifetime>,
    /// The caret's blink-`visible` flag (the field's installed `Caret`'s
    /// `visible_signal()` — clone-shares-state).
    pub(crate) visible: Signal<bool>,
    /// Compute the caret sliver in the field's local coordinate space.
    /// Boxed because the closure captures the widget's own model + paragraph
    /// cache (which name `openapp-text`); the erased `Rc<dyn Fn>` keeps that
    /// dependency widget-side.
    pub(crate) local_rect: Rc<dyn Fn() -> Option<LocalRect>>,
    /// **BUG 3 — compute the field's CURRENT selection-highlight BOUNDING rect
    /// in the field's LOCAL coordinate space, or `None` when there is no active
    /// selection (collapsed caret) / no laid-out paragraph.**
    ///
    /// The selection sibling of [`Self::local_rect`]. Built widget-side (where
    /// `openapp-text` is reachable) by `union`'ing the field's
    /// `LaidOutParagraph::selection_rects(range)` (range derived from
    /// `Caret::selection()` USV→byte) + the field padding. The runtime adds the
    /// field's `bounds.origin` to lift it to window coords for the
    /// selection-damage drain. Defaults to a `None`-returning closure (set via
    /// [`Self::with_selection_rect`]) so callers that never select — and the
    /// arena's own unit tests — need not supply one.
    pub(crate) selection_rect: Rc<dyn Fn() -> Option<LocalRect>>,
    /// **IME hook-fold — write the caret's primary cursor to a USV position.**
    ///
    /// The declarative replacement for the retired `__ime_caret_set_position`
    /// vtable hook. Built widget-side (where `openapp-text` is reachable) as a
    /// closure that clone-captures the widget's `Caret` and calls the full
    /// [`openapp_text::Caret::set_position`] (which — beyond writing the
    /// `position` / `position_usv` signals — clears the selection anchor and
    /// bumps blink-visible, so a bare `position_usv` signal write is NOT a
    /// substitute). The IME dispatcher drives it via
    /// [`super::WidgetArena::caret_view_for`] after each model mutation.
    /// Defaults to [`crate::SyncWriter::noop`] (set via
    /// [`Self::with_set_position`]) so caretless registrations + the arena's
    /// own unit tests need not supply one. A [`crate::SyncWriter`], not a
    /// callback: the dispatcher reads the caret back in the same dispatch.
    pub(crate) set_position: crate::SyncWriter<usize>,
    /// Synchronous canonical position reader for same-dispatch IME work.
    position_reader: Option<Rc<dyn Fn() -> usize>>,
    /// **hunt712 C2(a) — the field's ACTIVE selection as a BYTE range
    /// (`min..max`), or `None` for a collapsed caret.**
    ///
    /// Built widget-side (where the model + `Caret` are both reachable) as a
    /// closure that maps the caret's USV selection endpoints through the
    /// model's `caret_pos_to_byte` — the SAME normalization
    /// `edit_span_for_insert`'s `selection_byte_range` helper applies for
    /// plain typing (`crates/openapp-widgets/src/editor/caret_edit.rs`). The IME
    /// dispatcher reads it at composition-start / bare-commit so
    /// preedit/commit text REPLACES an active selection (native parity with
    /// typed input) instead of splicing at the caret byte. Raw `usize` bytes
    /// cross this seam (Layer 6 cannot name `openapp-text`'s `BytePos`).
    /// Defaults to a `None`-returning closure (set via
    /// [`Self::with_selection_byte_range`]) so selection-less registrations +
    /// the arena's own unit tests need not supply one.
    pub(crate) selection_byte_range: Rc<dyn Fn() -> Option<std::ops::Range<usize>>>,
}

impl CaretView {
    /// Construct a caret view from its blink-`visible` signal and a
    /// local-rect resolver. Called by the widget's `mount`
    /// hook (the closure clone-captures the widget's `Caret` + paragraph
    /// cache; see the per-widget `register_caret_view` call sites).
    /// Callbacks cannot return an already-window-positioned rectangle.
    /// ```compile_fail
    /// use std::rc::Rc;
    /// use openapp_geo::space::{Rect, Window};
    /// use openapp_widget::CaretView;
    /// let _ = CaretView::new(openapp_signals::Signal::new(true),
    ///     Rc::new(|| Some(Rect::<Window>::new(10.0, 20.0, 1.0, 18.0))));
    /// ```
    pub fn new(visible: Signal<bool>, local_rect: Rc<dyn Fn() -> Option<LocalRect>>) -> Self {
        Self {
            visible,
            local_rect,
            prepared_rect: None,
            geometry_lifetime: None,
            // BUG 3 — default: no selection resolver. Widgets that support
            // selection install one via `with_selection_rect`; the arena's own
            // tests + any caretless registration get a `None`-returning closure
            // (no selection highlight to damage).
            selection_rect: Rc::new(|| None),
            // IME hook-fold — default: no-op caret writer. Text-model-bearing
            // widgets install one via `with_set_position`; caretless
            // registrations + arena unit tests get an inert closure.
            set_position: crate::SyncWriter::noop(),
            position_reader: None,
            // hunt712 C2(a) — default: no selection resolver. Editable widgets
            // install one via `with_selection_byte_range`; selection-less
            // registrations + arena unit tests get a `None`-returning closure
            // (no selection for IME edits to replace).
            selection_byte_range: Rc::new(|| None),
        }
    }

    /// **BUG 3 — install the selection-highlight bounding-rect resolver.**
    ///
    /// Chaining setter (so [`Self::new`]'s 2-arg signature is unchanged for the
    /// arena unit tests + caretless callers). The 4 editable widgets call this
    /// in their `register_caret_view` site with a closure that measures the
    /// field's current selection in LOCAL coords off the SAME cached paragraph
    /// the painter drew — one source of truth between the painted highlight and
    /// the damaged region.
    pub fn with_selection_rect(
        mut self,
        selection_rect: Rc<dyn Fn() -> Option<LocalRect>>,
    ) -> Self {
        self.selection_rect = selection_rect;
        self
    }

    /// **IME hook-fold — install the caret writer.**
    ///
    /// Chaining setter (so [`Self::new`]'s 2-arg signature is unchanged for the
    /// arena unit tests + caretless callers). The 4 editable widgets call this
    /// in their `register_caret_view` site with a closure that clone-captures
    /// the widget's `Caret` and calls the full `Caret::set_position(CaretPos)`
    /// — the declarative replacement for the retired `__ime_caret_set_position`
    /// vtable hook.
    ///
    /// A [`crate::SyncWriter`]: the IME dispatcher
    /// writes the caret inline and reads it back in the same dispatch.
    pub fn with_set_position(mut self, set_position: crate::SyncWriter<usize>) -> Self {
        self.set_position = set_position;
        self
    }

    /// Install a canonical USV position reader for immediate command handling.
    /// The registered read-only signal separately drives reactive observation.
    pub fn with_position_reader(mut self, read: Rc<dyn Fn() -> usize>) -> Self {
        self.position_reader = Some(read);
        self
    }

    /// Read the current canonical USV position without waiting for derived work.
    pub fn current_position(&self) -> Option<usize> {
        self.position_reader.as_ref().map(|read| read())
    }

    /// **hunt712 C2(a) — install the selection BYTE-range resolver.**
    ///
    /// Chaining setter (so [`Self::new`]'s 2-arg signature is unchanged for
    /// the arena unit tests + caretless callers). The 4 editable widgets call
    /// this in their `register_caret_view` site with a closure that maps the
    /// caret's USV selection endpoints through the model's
    /// `caret_pos_to_byte` (the `edit_span_for_insert` normalization). The
    /// IME dispatcher reads it so composition/commit text replaces an active
    /// selection.
    pub fn with_selection_byte_range(
        mut self,
        selection_byte_range: Rc<dyn Fn() -> Option<std::ops::Range<usize>>>,
    ) -> Self {
        self.selection_byte_range = selection_byte_range;
        self
    }

    /// The caret's blink-`visible` observation, READ-ONLY (the
    /// runtime's blink owns it).
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visible.read_only()
    }

    /// The writable blink cell — crate-internal: the runtime's blink timer
    /// toggles it in place of the retired caret-visibility vtable hook.
    pub(crate) fn visible_cell(&self) -> Signal<bool> {
        self.visible.clone()
    }

    /// **Test-support detached writer** (owned state goes out
    /// read-only) — production toggles the cell from the runtime's blink
    /// timer; a fixture pins the caret on / off across captures.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn visible_writer_for_test(&self) -> impl Fn(bool) + 'static + use<> {
        let cell = self.visible.clone();
        move |value| cell.set(value)
    }

    /// Publish this resolver once at the existing geometry-preparation boundary.
    /// Subsequent IME and damage queries consume the retained observation.
    pub fn with_prepared_geometry(mut self) -> Self {
        let source = Signal::new(None);
        let retired = source.clone();
        self.geometry_lifetime = Some(CaretGeometryLifetime {
            id: source.id(),
            retire: Rc::new(move || {
                retired.set_if_changed(None);
            }),
        });
        self.prepared_rect = Some(source);
        self
    }
    /// Retire an editor-owned canonical geometry signal with this mount.
    /// The resolver defines its mapping into widget-local coordinates.
    pub fn with_geometry_lifetime<S: 'static>(
        mut self,
        source: Signal<Option<openapp_geo::space::Rect<S>>>,
    ) -> Self {
        // Retirement is independent of the editor's native metric space:
        // CodeArea owns Local while a rich document can own Content geometry.
        self.geometry_lifetime = Some(CaretGeometryLifetime {
            id: source.id(),
            retire: Rc::new(move || {
                source.set_if_changed(None);
            }),
        });
        self
    }
    /// Published widget-local geometry, when framework preparation owns it.
    pub fn prepared_geometry_signal(
        &self,
    ) -> Option<openapp_signals::ReadSignal<Option<LocalRect>>> {
        self.prepared_rect.as_ref().map(Signal::read_only)
    }
    fn publish_geometry(&self) {
        if let Some(source) = &self.prepared_rect {
            source.set_if_changed((self.local_rect)());
        }
    }
    fn retire_geometry(&self) {
        if let Some(retire) = &self.geometry_lifetime {
            (retire.retire)();
        }
    }

    /// The caret sliver in the field's LOCAL (bounds-relative) coordinate
    /// space, or `None` for a not-yet-laid-out / caretless field. Delegates
    /// to the widget-supplied resolver, which reads the SAME cached paragraph
    /// the painter drew (one source of truth — no drift between drawn ink and
    /// damaged rect).
    pub fn local_rect(&self) -> Option<LocalRect> {
        match &self.prepared_rect {
            Some(source) => source.peek(),
            None => (self.local_rect)(),
        }
    }

    /// **BUG 3 — the field's current selection-highlight bounding rect in LOCAL
    /// (bounds-relative) coords, or `None` for a collapsed caret / no selection
    /// / not-yet-laid-out field.** Delegates to the widget-supplied resolver
    /// (default `|| None`). The runtime's selection-damage drain adds the
    /// field's `bounds.origin` to lift it to window coords.
    pub fn selection_rect(&self) -> Option<LocalRect> {
        (self.selection_rect)()
    }

    /// **IME hook-fold — write the caret's primary cursor to USV `pos`.**
    /// Delegates to the widget-supplied writer (default no-op), which calls the
    /// full `Caret::set_position` — clearing the selection anchor + bumping
    /// blink-visible, not just writing the position signal. The IME dispatcher
    /// calls this after each model mutation.
    pub fn set_position(&self, pos: usize) {
        self.set_position.write(pos)
    }

    /// **hunt712 C2(a) — the field's active selection as a BYTE range
    /// (`min..max`), or `None` for a collapsed/degenerate selection.**
    /// Delegates to the widget-supplied resolver (default `|| None`). The IME
    /// dispatcher uses it as the edit span at composition-start / bare-commit
    /// so IME text REPLACES the selection — `edit_span_for_insert` parity
    /// with plain typed input.
    pub fn selection_byte_range(&self) -> Option<std::ops::Range<usize>> {
        (self.selection_byte_range)()
    }
}

/// Pseudo-state bitmask constants, packed into one [`PseudoBits`]
/// per [`WidgetArena`]'s pseudo-state sidecar.
///
/// The runtime owns transition detection (pointer, focus and keyboard
/// transitions in `dispatch_event`, plus the per-frame producers); widget
/// bodies read the current bits via
/// [`WidgetArena::pseudo_state_bits`] and feed the corresponding
/// `bool`s into [`openapp_style::apply_pseudo_states`].
///
/// Bit layout (pinned by the `const` asserts after this module): HOVER 0,
/// ACTIVE 1, FOCUS 2, DISABLED 3, PRESSED 4, FOCUS_POINTER 5,
/// DISABLED_INHERITED 6, FOCUS_WITHIN 7, HOVER_WITHIN 8, ACTIVE_WITHIN 9.
pub mod pseudo {
    use super::PseudoBits;

    /// Pointer is currently over the widget's hit-test bounds (the
    /// leaf-most widget under the cursor). Only that leaf holds `HOVER`; its
    /// ancestors along the declaring chain hold [`HOVER_WITHIN`], so a
    /// container can style itself while a descendant is hovered.
    pub const HOVER: PseudoBits = 1 << 0;
    /// Mouse button is held down on the widget (started with
    /// `MouseDown` inside the widget's bounds). The bit stays set for
    /// the entire press-drag-release window until the matching
    /// `MouseUp`, even if the cursor leaves the widget during the
    /// drag — symmetric with the press-target click-firing rule.
    pub const ACTIVE: PseudoBits = 1 << 1;
    /// Widget has keyboard focus per the per-window
    /// [`crate::FocusManager`]. Set/cleared on every focus transition
    /// (Tab cycling, click-to-focus, programmatic `focus()`).
    pub const FOCUS: PseudoBits = 1 << 2;
    /// Widget is disabled — its OWN input
    /// ([`crate::Widget::disabled_source`]) OR any ancestor's. Overrides the
    /// interactive states in the [`openapp_style::apply_pseudo_states`]
    /// cascade.
    ///
    /// Produced by the RUNTIME, once per real frame, BEFORE the
    /// tab ring is built — never by a paint body. Focus eligibility, input
    /// routing, the cursor, the accessibility tree and paint all read it.
    pub const DISABLED: PseudoBits = 1 << 3;
    /// Space/Enter keydown on a focused widget that consents to
    /// keyboard activation (via `Widget::activates_on_space_enter() ->
    /// true`). Distinct from [`ACTIVE`] — keyboard-press WITHOUT
    /// mouse engagement. The cascade collapses `:active` and
    /// `:pressed` into one visual overlay (see
    /// [`openapp_style::apply_pseudo_states`]).
    pub const PRESSED: PseudoBits = 1 << 4;
    /// The current [`FOCUS`] was acquired by a POINTER interaction (a
    /// mouse click), not the keyboard. Set/cleared alongside `FOCUS` by the
    /// runtime's focus-transition choke point
    /// (`apply_focus_transition_pseudo_state`), from the last-input
    /// modality — and alongside [`FOCUS_WITHIN`] by the focus-within producer,
    /// mirrored from the focused node, so on a node that holds
    /// focus INSIDE it qualifies that focus. A node never holds both `FOCUS`
    /// and `FOCUS_WITHIN`, so the bit is never ambiguous. Consumed by the focus-visible discipline: button-like
    /// controls draw their focus RING only for `FOCUS && !FOCUS_POINTER`
    /// (native macOS behavior — clicking a segmented control shows no
    /// ring; tabbing to it does). Text-entry widgets ignore it (they
    /// style on any focus, like native fields). A bare stamped `FOCUS`
    /// (every existing test, synthetic focus) reads as keyboard ⇒ ring —
    /// the conservative default.
    pub const FOCUS_POINTER: PseudoBits = 1 << 5;
    /// The node is disabled BECAUSE AN ANCESTOR IS. Always
    /// accompanied by [`DISABLED`]. A disabled node WITHOUT this bit is the
    /// ROOT of its disabled subtree — the one place a disabled dim may be
    /// applied, so nesting never compounds (0.5 × 0.5). Produced by the
    /// runtime alongside [`DISABLED`].
    pub const DISABLED_INHERITED: PseudoBits = 1 << 6;
    /// Keyboard focus is INSIDE the node: the focused node is a strict
    /// descendant. The chain is the
    /// DECLARING chain — the arena ancestors, and across an overlay root the
    /// node that declared the overlay (a popup's trigger) and ITS ancestors —
    /// so a picker whose open popup holds focus still reads focus inside it.
    /// Never set together with [`FOCUS`] on the same node by the producer.
    ///
    /// Produced by the RUNTIME only, at the focus-transition choke point and
    /// once per real frame (a popup that mounts or dismisses moves the chain
    /// without a focus transition). Nothing reads it automatically: a
    /// composite whose focus holder is an internal part maps it into its own
    /// focus look (`PseudoStateRead::focus_within`). A flip marks no node
    /// dirty — the consumer reads its node's
    /// [`super::WidgetArena::pseudo_state_source`] in paint, so exactly the
    /// consumers repaint.
    pub const FOCUS_WITHIN: PseudoBits = 1 << 7;
    /// The pointer is INSIDE the node: the hovered node (the [`HOVER`]
    /// holder) is a strict descendant along the DECLARING chain, the hover
    /// twin of [`FOCUS_WITHIN`]. A container whose content
    /// child is the leaf-most hit, and a popup's trigger while the pointer is
    /// over the popup, read it. Never set together with [`HOVER`] on the same
    /// node by the producer; a subtree hover look reads `HOVER | HOVER_WITHIN`.
    ///
    /// Produced by the RUNTIME only, at the hover choke point (every hover
    /// re-resolution) and once per real frame and dispatch completion (a
    /// popup that mounts or dismisses, or a subtree that is hidden or
    /// reparented, moves the chain without a pointer move). The hit test
    /// never enters a node whose resolved [`crate::Visibility`] is not
    /// `Shown` (`WidgetArena::visibility`), so a pointer over a hidden node's last
    /// rect is inside nothing of it. A flip marks no node dirty, exactly like
    /// [`FOCUS_WITHIN`].
    pub const HOVER_WITHIN: PseudoBits = 1 << 8;
    /// A primary press is held on a strict declaring descendant. The runtime
    /// publishes this beside ACTIVE at press/release/cancel; subscribed hosts
    /// opt into their Active look. A flip itself marks no node dirty.
    pub const ACTIVE_WITHIN: PseudoBits = 1 << 9;
}

// Compile-time pin on the bit values per INDEX §P3.3:512-514 (+ card `w3-05`'s
// `DISABLED_INHERITED`).
const _: () = assert!(pseudo::HOVER == 1);
const _: () = assert!(pseudo::ACTIVE == 2);
const _: () = assert!(pseudo::FOCUS == 4);
const _: () = assert!(pseudo::DISABLED == 8);
const _: () = assert!(pseudo::PRESSED == 16);
const _: () = assert!(pseudo::FOCUS_POINTER == 32);
const _: () = assert!(pseudo::DISABLED_INHERITED == 64);
const _: () = assert!(pseudo::FOCUS_WITHIN == 128);
const _: () = assert!(pseudo::HOVER_WITHIN == 256);
const _: () = assert!(pseudo::ACTIVE_WITHIN == 512);
// The bits are disjoint — a new bit colliding with an old one fails here.
const _: () = assert!(
    (pseudo::HOVER
        | pseudo::ACTIVE
        | pseudo::FOCUS
        | pseudo::DISABLED
        | pseudo::PRESSED
        | pseudo::FOCUS_POINTER
        | pseudo::DISABLED_INHERITED
        | pseudo::FOCUS_WITHIN
        | pseudo::HOVER_WITHIN
        | pseudo::ACTIVE_WITHIN)
        .count_ones()
        == 10
);

new_key_type! {
    /// Internal slotmap key for the [`WidgetArena`].
    ///
    /// `pub(crate)` — never escapes the crate. The user-facing key is
    /// [`WidgetId`] (`NonZeroU64`-backed); the slotmap's generational
    /// `WidgetSlot` is a private bookkeeping detail that lets the arena
    /// detect stale-key access during the runtime's lifetime, even
    /// though the canonical `WidgetId` isn't generation-aware.
    pub(crate) struct WidgetSlot;
}

/// Arena of widgets, keyed by stable [`WidgetId`].
///
/// Owns the widget trait objects (`Box<dyn Widget>`); insert returns a
/// `WidgetId` the caller stores plus a typed [`WidgetHandle<W>`] for
/// callers that want to retain the concrete type. Drop on the arena
/// disposes every contained widget. Hit-testing, dispatch, focus and the
/// per-window [`crate::Runtime`] all read this arena.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct WidgetArena {
    /// All per-node capability resources retire through one ownership record.
    pub(crate) capabilities: crate::mount::MountedRegistry,
    pub(crate) mappings: crate::mapping::MappingRegistry,
    // Invalidated by parent/lifecycle transitions and any mapping publication or
    // registration change. Unpublished source writes retain published geometry.
    mapping_visibility: RefCell<MappingVisibilityMemo>,
    /// Self-painting scroll content that moves as blocks; see [`ScopedScroll`].
    scoped_scrolls: RefCell<HashMap<WidgetId, ScopedScroll>>,
    #[cfg(test)]
    mapping_ancestry_steps: Cell<usize>,
    tooltip_target_source: Option<
        openapp_signals::ReadSignal<
            Option<(crate::TooltipTarget, openapp_platform::clock::Instant)>,
        >,
    >,
    /// Slotmap-backed storage. Generational keys catch use-after-remove.
    slots: SlotMap<WidgetSlot, Box<dyn Widget>>,
    /// Where this arena's [`WidgetId`]s come from. Every live arena mints
    /// from ONE process-wide counter, so an id is unique across windows: an
    /// id taken from another window is simply not in this arena, and a door
    /// that resolves ids here refuses it like a gone widget. A throwaway
    /// build arena mints in its own detached partition. Immutable after
    /// construction; an exhausted live counter never becomes detached.
    id_source: IdSource,
    /// Reverse map: `WidgetId → WidgetSlot`.
    ///
    /// The slotmap key embeds generation; [`WidgetId`] is just a
    /// `NonZeroU64`. We keep the reverse map so removals are O(1) by id.
    /// On removal we drop both directions so [`Self::get`] returns `None`
    /// for stale ids.
    id_to_slot: WidgetIdMap<WidgetSlot>,
    /// Text-model registry. The arena owns a `Box<dyn TextModelRegistry>`
    /// constructed via the
    /// [`crate::text_registry::make_text_model_registry_default`]
    /// factory hook. `WidgetArena::insert_dyn` calls
    /// `child.register_text_model(&mut self.text_registry)` AFTER
    /// `register_children` so containers register their nested
    /// TextField models in post-order alongside the widget arena.
    text_registry: crate::text_registry::MountedTextRegistry,
    /// Generic mounted-capability identity index and FindBar factory.
    /// `as_findable` remains the live authority; entries retire on removal.
    findable_registry: FindableRegistry,
    /// Per-widget pseudo-state bitmask sidecar.
    ///
    /// Storage shape: a
    /// `Cell<u8>` packs the 5 pseudo-state bits ([`pseudo::HOVER`] /
    /// [`pseudo::ACTIVE`] / [`pseudo::FOCUS`] / [`pseudo::DISABLED`] /
    /// [`pseudo::PRESSED`]) into a single byte. `Cell<u8>` is the
    /// smallest safe-Rust atomic-flip primitive — interior-mutated by
    /// the runtime's 5 transition arms in `dispatch_event`, read by
    /// widget bodies during paint.
    ///
    /// Populated on [`Self::insert_inner`] with a fresh `Cell::new(0)`;
    /// dropped on `Self::remove`. The sidecar is `pub(crate)` —
    /// widget bodies read via [`Self::pseudo_state_bits`] which
    /// returns the snapshot `u8` value (not a `&Cell<u8>`) so the
    /// internal storage shape stays encapsulated.
    pub(crate) pseudo_state_bits: WidgetIdMap<PseudoStateCell>,
    /// **Geometry-gate epoch.** A monotonic counter bumped on every
    /// observable pseudo-state transition ([`Self::set_pseudo_state_bit`]).
    /// Pseudo-state bits are NOT tracked by the signals invalidation clock
    /// (they are an arena-local mutation, not a signal write), yet a widget's
    /// prepared interaction geometry may depend on them (the geometry
    /// clean-check compares `pseudo_state_bits`). Geometry preparation reads
    /// this alongside the signal clock + bounds generation so a hover / active
    /// flip re-walks the tree while a genuinely unchanged tree skips the walk.
    pseudo_epoch: Cell<u64>,
    /// Per-widget three-bit dirty struct sidecar.
    ///
    /// Mirrors the [`Self::pseudo_state_bits`] shape verbatim:
    /// `RefCell<HashMap<WidgetId, DirtyBits>>` populated on
    /// [`Self::insert_inner`] with `DirtyBits::new_dirty()` (all bits
    /// `true` — new widget needs its first frame's full work). The
    /// inner [`DirtyBits`] carries `Cell<bool>` fields so the signal-
    /// write propagation path can flip bits through the `&DirtyBits`
    /// borrow [`Self::with_dirty_bits`] hands out.
    ///
    /// `RefCell` (NOT `Cell`) because the map itself is mutated on
    /// insert / remove; the inner `DirtyBits.Cell<bool>` fields are
    /// mutated through shared borrows.
    ///
    /// **Remove lifecycle.** `Self::remove` drops the sidecar entry
    /// in lockstep with the slot, so the map is bounded by the live
    /// slot count (no leak under insert/remove churn). This does NOT
    /// harm the removed-widget erasure: `Runtime::compute_damage_set`
    /// drives the dirty-bit damage loop off the LIVE `id_to_slot` set
    /// (a removed widget is absent, so its dirty entry would never be
    /// read anyway) and erases the vacated region from `bounds_prev`
    /// instead — gated purely on liveness, NOT on a surviving dirty bit.
    pub(crate) dirty: RefCell<WidgetIdMap<DirtyBits>>,
    /// `parent_of` reverse map: `child_id → parent_id`.
    ///
    /// Populated lazily by [`Self::record_parent_link`] (called from
    /// container widgets' `register_children` overrides) and by
    /// [`Self::insert_dyn`]'s parent-link recording step. Walked by
    /// the signal-write propagation's ancestor-walk to bubble
    /// `layout_dirty` upward to ancestors whose intrinsic size
    /// depends on the dirty leaf (per
    /// Taffy's flex-shrink / fit-content sizing rules).
    ///
    /// `RefCell` for interior mutability — same shape as
    /// [`Self::dirty`]. Mutations happen through the
    /// `&self`-disciplined accessor [`Self::record_parent_link`].
    pub(crate) parent_of: RefCell<WidgetIdMap<WidgetId>>,
    /// Widgets whose paint reads another node's pseudo state. Opt-in, so a
    /// compound control can damage its whole surface when either child changes.
    pseudo_state_paint_dependents: RefCell<HashMap<WidgetId, Vec<WidgetId>>>,
    /// **The owning window's opaque raw id (`window.raw().get()`).**
    ///
    /// Each per-window [`crate::Runtime`] owns exactly one arena and stamps its
    /// own `window_id` here at construction via [`Self::set_owning_window_raw`].
    /// `None` for an arena built outside a runtime (the [`Self::new`] /
    /// `with_registry` test path), where no window owns it.
    ///
    /// Read at `register_children` time via [`Self::owning_window_raw`] by
    /// widgets that subscribe a model-change listener firing a one-state
    /// repaint. A SHARED (`Clone`) model rendered in N windows registers one
    /// listener PER window; on a change ALL listeners fire, so each must wake
    /// ITS OWN window via
    /// [`openapp_signals::SignalRuntime::mark_pending_paint_for`] — capturing
    /// this raw id at subscribe time is what keys the wake to the right window
    /// instead of the ambient dispatching one (the cross-window-blind bug). The
    /// signals layer stays window-agnostic: this is a plain `u64`, never a
    /// `WindowId`.
    owning_window_raw: Option<u64>,
    /// **auto-focus-on-mount — one-shot "focus this node on first layout"
    /// request slot.**
    ///
    /// There is otherwise NO way to focus a widget at mount: the imperative
    /// [`crate::EventCtx::request_focus`] needs a `&mut EventCtx` (unavailable
    /// at mount) and the [`crate::FocusManager`] is reachable only via the
    /// private per-window [`crate::Runtime`]. A widget that wants initial focus
    /// self-registers its canonical [`WidgetId`] here via
    /// [`Self::register_initial_focus`] (from its `mount` hook /
    /// first layout, once its id is minted). The owning [`crate::Runtime`]
    /// honors it EXACTLY ONCE — draining it via [`Self::take_initial_focus`] at
    /// the tail of the first [`crate::Runtime::layout`] pass (right after the
    /// per-frame tab-ring rebuild) and passing the id to
    /// [`crate::FocusManager::focus`].
    ///
    /// **One-shot, not a per-widget registry.** A single `Cell` slot (NOT a
    /// `HashMap` keyed by id like the caret/IME registries) — the runtime
    /// `take`s it, so it fires ONCE and a later re-layout finds `None` and does
    /// NOT re-grab focus to fight a user who has since moved it. Last-write-wins
    /// on a double-register before the first layout (whichever widget registered
    /// last is the one focused). Cleared on removal of the requesting widget by
    /// the sweep in `Self::remove` (so a widget that vanishes before the first
    /// layout does not leave a request pointing at a dead id).
    ///
    /// `Cell` (not `RefCell`) because `Option<WidgetId>` is `Copy` — a plain
    /// interior-mutable slot the `&self` register hook can write. Lives on the
    /// arena, so it is one slot per window (the arena is owned by exactly one
    /// per-window [`crate::Runtime`]) — never a process-global.
    initial_focus_request: Cell<Option<WidgetId>>,

    /// **The window's document-root id.**
    ///
    /// Stamped by the per-window [`crate::Runtime`] whenever it sets its root
    /// ([`crate::Runtime::set_root`] → [`Self::set_window_root`]). It anchors
    /// the document-order participant walk
    /// ([`Self::find_participants_in_document_order`]) the Page-scope
    /// `FindBar` engine runs each recompute.
    ///
    /// Crucially it is the DOCUMENT root, NOT any detached-popup root: the
    /// find-bar popup (`FindBarBody`) is inserted parentless + mounted via the
    /// popup stack, so it is NOT a descendant of `window_root`. Anchoring the
    /// walk here therefore EXCLUDES the find bar's own subtree (and its embedded
    /// search / replace fields) BY CONSTRUCTION — the Page-scope exclusion the
    /// C3 witness `behav_c3_page_scope_cross_widget_find` pins. `None` on a bare
    /// test arena / before a runtime stamps a root (the walk then yields empty).
    window_root: Option<WidgetId>,

    /// Borrow the receiving window's canonical committed geometry. No second
    /// writable rectangle, non-zero set, or per-layout publication is retained.
    committed_bounds: Option<crate::hit_test::BoundsRead>,
    /// DESCRIPTION-ASSOCIATION sidecar:
    /// `target → describing widget` (AccessKit `described_by`; hint /
    /// help text announced after the name). Sidecar (not per-widget
    /// fields) so ANY widget type can carry the edge with zero per-widget
    /// storage — so a defaulted per-widget setter cannot silently
    /// swallow the edge.
    ax_described_by: std::collections::HashMap<WidgetId, WidgetId>,
    /// ERROR-ASSOCIATION sidecar:
    /// `target → error-text widget` (AccessKit `error_message`). The
    /// publish gate emits it only while the error widget PUBLISHES
    /// (an empty error `Text` publishes `None`), so the
    /// relation appears exactly while a validation error renders.
    ax_error_message: std::collections::HashMap<WidgetId, WidgetId>,
    /// LABEL-ASSOCIATION sidecar: `target → labelling widget`
    /// (AccessKit `labelled_by`; the web's `<label for=…>`). Same shape as
    /// the two above, for the same reason: ANY widget carries the edge with
    /// zero per-widget storage, so `labeled(..)` wires the edge for every
    /// widget, not only for widgets that override a hook.
    ax_labelled_by: std::collections::HashMap<WidgetId, WidgetId>,
    /// **Modal-dialog lifecycle sidecar — the ids of every arena-resident
    /// widget whose [`crate::Widget::as_modal_control`] returns `Some`.**
    ///
    /// Populated at `insert_dyn` (self-registration funnel, mirroring the
    /// drop-target / drag-source sidecars) and swept on `Self::remove`. The
    /// per-frame [`crate::Runtime::reconcile_modal_dialogs`] iterates THIS
    /// small set (typically 0-2 ids) rather than the whole tree to decide
    /// which modal dialogs to mount/unmount. Interior-mutable (`RefCell`) so
    /// the `&self` insert-time read can self-register, matching
    /// `drop_target_registry`.
    modal_ids: RefCell<Vec<WidgetId>>,
    /// **In-cell grid-editor lifecycle sidecar — the ids of every arena-
    /// resident widget whose [`crate::Widget::as_grid_edit_control`] returns
    /// `Some` (GR3, `V02-B1`).**
    ///
    /// The exact sibling of [`Self::modal_ids`]: populated at `insert_dyn`
    /// (self-registration funnel) and swept on `Self::remove`. The per-frame
    /// [`crate::Runtime::reconcile_grid_editors`] iterates THIS small set
    /// (typically 0-1 ids — one `SheetView` per window) rather than the whole
    /// tree to decide which grid hosts have a live cell editor to
    /// mount/unmount. Interior-mutable (`RefCell`) so the `&self` insert-time
    /// read can self-register.
    grid_edit_ids: RefCell<Vec<WidgetId>>,
    /// Debug builds: the (widget, probe) pairs already reported by
    /// [`Self::report_capability_drift`], so each drift is reported once.
    #[cfg(debug_assertions)]
    capability_drift_reported: RefCell<std::collections::HashSet<(WidgetId, &'static str)>>,
    /// Debug builds: the arena outgrew the re-probe bound and
    /// [`Self::report_capability_drift`] said so once.
    #[cfg(debug_assertions)]
    capability_drift_skip_reported: Cell<bool>,
    /// Every node's lifecycle record, the pending drop roots and
    /// the visibility memo; written ONLY by [`Self::transition`] (and
    /// [`Self::enqueue_drop`] for the drop roots). See [`crate::NodeState`].
    pub(crate) lifecycle: crate::lifecycle::Lifecycle,
}

/// Mapping ancestry alone, separate from lifecycle visibility at the queried node.
/// A visible answer retains its hop count so cache hits preserve the bounded walk
/// even for malformed links through missing nodes. `None` means a hidden mapping.
#[derive(Default)]
struct MappingVisibilityMemo {
    stamp: Option<(u64, u64)>,
    entries: WidgetIdMap<Option<usize>>,
    path: Vec<WidgetId>,
}

// One child-view reader serves both resident walkers and birth validation.
// An unmounted declaration has no loan record; its IDs are checked before mint.
enum StructuralChildSource<'a> {
    Resident(WidgetId),
    Unmounted(&'a dyn Widget),
}
fn structural_children(
    arena: &WidgetArena,
    source: StructuralChildSource<'_>,
    out: &mut Vec<WidgetId>,
) {
    let start = out.len();
    let (id, widget) = match source {
        StructuralChildSource::Resident(id) => (Some(id), arena.get(id)),
        StructuralChildSource::Unmounted(widget) => (None, Some(widget)),
    };
    if let Some(widget) = widget {
        widget.children(out);
    }
    let Some(id) = id else { return };
    if !arena.lifecycle.any_loan() {
        return;
    }
    let records = arena.lifecycle.records.borrow();
    let mut index = 0usize;
    out.retain(|child| {
        index += 1;
        index <= start
            || !records
                .get(child)
                .is_some_and(|r| r.lent.is_some_and(|(lender, _)| lender == id))
    });
    if let Some(lent) = arena.lifecycle.loans.borrow().get(&id) {
        out.extend(lent.iter().copied());
    }
}

/// The one counter every live arena mints its [`WidgetId`]s from (ids start
/// at 1). Shared by all windows, so a widget id names one widget in the whole
/// process.
static LIVE_WIDGET_IDS: AtomicU64 = AtomicU64::new(1);

/// The id domain of one arena: the shared live counter, or a throwaway build
/// arena's own detached partition (the high bit set).
enum IdSource {
    Live(&'static AtomicU64),
    Detached(NonZeroU64),
}

impl IdSource {
    /// The next id of this domain. A live counter that reached the detached
    /// partition refuses instead of handing out a detached id.
    fn mint(&mut self) -> NonZeroU64 {
        match self {
            Self::Live(counter) => {
                let raw = counter.fetch_add(1, Ordering::Relaxed);
                assert!(
                    raw < WidgetArena::DETACHED_BIT,
                    "ordinary WidgetId allocation exhausted its live partition; refusing a \
                     detached ID"
                );
                NonZeroU64::new(raw).expect("live widget ids start at 1")
            }
            Self::Detached(next) => {
                let id = *next;
                *next = next
                    .checked_add(1)
                    .expect("WidgetId overflow: NonZeroU64 minting wrapped past u64::MAX");
                id
            }
        }
    }
}

impl WidgetArena {
    /// Construct an empty arena.
    ///
    /// The text-model registry is built via the
    /// [`crate::text_registry::make_text_model_registry_default`]
    /// factory hook. When `openapp-text` is linked, that
    /// factory yields a real registry; otherwise the no-op fallback
    /// is used.
    pub fn new() -> Self {
        Self::with_registry(make_text_model_registry_default())
    }

    /// Private origin for standalone construction; never a live runtime's arena.
    pub(crate) fn detached_build_arena() -> Self {
        let mut arena = Self::new();
        arena.id_source = IdSource::Detached(
            NonZeroU64::new(Self::DETACHED_BIT).expect("detached partition is non-zero"),
        );
        arena
    }

    /// Construct an empty arena with an explicit text-model registry.
    ///
    /// Used by tests that want to inspect the registry directly or
    /// that need to inject a mock implementation. Production callers
    /// should use [`Self::new`]. The Findable index is the arena's own.
    ///
    /// api-plumbing-drop: `TextModelRegistry` is off the app surface, so the
    /// injecting constructor is a __test-support door; in a release build it is
    /// crate-private (the default path is [`Self::new`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn with_registry(text_registry: Box<dyn TextModelRegistry>) -> Self {
        Self::with_registry_internal(text_registry)
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    pub(crate) fn with_registry(text_registry: Box<dyn TextModelRegistry>) -> Self {
        Self::with_registry_internal(text_registry)
    }
    fn with_registry_internal(text_registry: Box<dyn TextModelRegistry>) -> Self {
        Self {
            capabilities: Default::default(),
            tooltip_target_source: None,
            mappings: Default::default(),
            mapping_visibility: RefCell::new(MappingVisibilityMemo::default()),
            scoped_scrolls: RefCell::default(),
            #[cfg(test)]
            mapping_ancestry_steps: Cell::new(0),
            slots: SlotMap::with_key(),
            // Live arenas share the process counter (ids start at 1).
            id_source: IdSource::Live(&LIVE_WIDGET_IDS),
            id_to_slot: WidgetIdMap::default(),
            text_registry: crate::text_registry::MountedTextRegistry::new(text_registry),
            findable_registry: FindableRegistry::new(),
            pseudo_state_bits: WidgetIdMap::default(),
            pseudo_epoch: Cell::new(0),
            dirty: RefCell::new(WidgetIdMap::default()),
            parent_of: RefCell::new(WidgetIdMap::default()),
            // P4.24-bundle1d: per-`T` drop-target registry starts
            // empty. Widgets self-register from their
            // `mount` lazy hook in `insert_dyn`.
            // P4.7-fix1: drag-source registry starts empty. Widgets
            // that impl `DragSource<T>` self-register from their
            // `mount` lazy hook in `insert_dyn`.
            // P4.7-fix1: erased drop-target sidecar starts empty.
            // Widgets that impl `DropTarget<T>` self-register
            // alongside the typed registry from their
            // `mount` lazy hook.
            // phase5.6 RS-6: per-widget reactive-size reporter registry
            // starts empty. Containers with an attached `SizeReporter`
            // self-register from their `__mount` lazy hook
            // (reused — no new `__` method) once their canonical id is minted.
            pseudo_state_paint_dependents: RefCell::new(HashMap::new()),
            // DisclosureGroup natural-body-height: per-widget `Signal<f32>`
            // registry starts empty. A `DisclosureGroup` self-registers its
            // natural-body-height signal from its `mount` lazy
            // hook once its canonical id is minted. Mirrors
            // `size_reporter_registry`.
            // reactive-focus: per-widget caret-position registry starts empty.
            // Caret-owning widgets self-register their `position_usv` signal
            // from their `mount` lazy hook once their canonical
            // id is minted AND their `Caret` is `Some`. `Rc`-wrapped so the
            // runtime's IME focus effect closure can clone-share it.
            // P4.7c B1: no owning window until a per-window `Runtime` stamps one
            // via `set_owning_window_raw`. A bare test arena keeps `None` and
            // model subscribers degrade to an explicit wake-all.
            owning_window_raw: None,
            // Clean caret/editing redesign: per-widget caret-VIEW registry
            // starts empty. Caret-owning widgets self-register their
            // `CaretView` (blink-`visible` signal + local-rect resolver) from
            // their `mount` lazy hook once their canonical id
            // is minted AND their `Caret` is `Some`. `Rc`-wrapped to mirror
            // `caret_position_registry`.
            // IME hook-fold: per-widget IME text-model-token registry starts
            // empty. Text-model-bearing widgets self-register their token from
            // `mount` once their id is minted AND their model is
            // registered. `Rc`-wrapped to mirror `caret_position_registry`.
            // auto-focus-on-mount: no pending initial-focus request until a
            // widget self-registers one via `register_initial_focus`. Drained
            // ONCE at the tail of the first `Runtime::layout` pass.
            initial_focus_request: Cell::new(None),
            // findable-v2 Card C3: no document root until a per-window
            // `Runtime::set_root` stamps one via `set_window_root`.
            window_root: None,
            committed_bounds: None,
            ax_described_by: std::collections::HashMap::new(),
            ax_error_message: std::collections::HashMap::new(),
            ax_labelled_by: std::collections::HashMap::new(),
            // Modal-dialog sidecar starts empty. `ModalDialog` / `FormDialog`
            // self-register their id from the `as_modal_control` funnel step
            // in `insert_dyn` once their canonical id is minted.
            modal_ids: RefCell::new(Vec::new()),
            // In-cell grid-editor sidecar starts empty. `SheetView` (V02-B2)
            // self-registers its id from the `as_grid_edit_control` funnel step
            // in `insert_dyn` once its canonical id is minted.
            grid_edit_ids: RefCell::new(Vec::new()),
            #[cfg(debug_assertions)]
            capability_drift_reported: RefCell::new(std::collections::HashSet::new()),
            #[cfg(debug_assertions)]
            capability_drift_skip_reported: Cell::new(false),
            lifecycle: crate::lifecycle::Lifecycle::default(),
        }
    }

    /// **Debug builds: report an insert-time capability probe whose answer
    /// changed after insert.** `as_modal_control`, `as_grid_edit_control` and
    /// the name and role of `ax_decl` are read once, when the widget is
    /// inserted; a widget whose answer turns from `None` to `Some` afterwards
    /// is never registered (and a registered modal or grid host that now
    /// answers `None` is reconciled from a stale record). The runtime calls
    /// this once per frame; each drift is reported once, as a trace event and
    /// a stderr line. Arenas above 50,000 widgets are not re-probed, and the
    /// first frame that skips says so on stderr. A declared name or role the
    /// arena holds while the widget's `ax_decl` answers `None` is not drift:
    /// [`Self::declare_ax`] writes a wrapper's declaration onto its child
    /// after insert.
    #[cfg(debug_assertions)]
    pub(crate) fn report_capability_drift(&self) {
        const REPROBE_BOUND: usize = 50_000;
        if self.id_to_slot.len() > REPROBE_BOUND {
            if !self.capability_drift_skip_reported.replace(true) {
                eprintln!(
                    "[openapp] widget: the arena holds {} widgets, above {REPROBE_BOUND}; \
                     insert-time capability probes are no longer re-checked for drift",
                    self.id_to_slot.len()
                );
            }
            return;
        }
        let modal: std::collections::HashSet<WidgetId> =
            self.modal_ids.borrow().iter().copied().collect();
        let grid: std::collections::HashSet<WidgetId> =
            self.grid_edit_ids.borrow().iter().copied().collect();
        let mut drift = Vec::new();
        for (&id, &slot) in &self.id_to_slot {
            let Some(widget) = self.slots.get(slot) else {
                continue;
            };
            let widget: &dyn Widget = &**widget;
            if widget.as_modal_control().is_some() != modal.contains(&id) {
                drift.push((id, widget.type_name(), "as_modal_control"));
            }
            if widget.as_grid_edit_control().is_some() != grid.contains(&id) {
                drift.push((id, widget.type_name(), "as_grid_edit_control"));
            }
            let decl = widget.ax_decl();
            if (decl.name.is_some() && self.declared_ax_name(id).is_none())
                || (decl.role.is_some() && self.declared_ax_role(id).is_none())
            {
                drift.push((id, widget.type_name(), "ax_decl"));
            }
        }
        let mut reported = self.capability_drift_reported.borrow_mut();
        for (id, type_name, probe) in drift {
            if !reported.insert((id, probe)) {
                continue;
            }
            openapp_trace::event!(
                "widget::capability_changed_after_insert",
                "widget" => id.raw().get(),
                "type_name" => type_name,
                "probe" => probe,
            );
            eprintln!(
                "[openapp] widget: `{type_name}` (widget {}) changed its `{probe}` answer after \
                 it was inserted; the answer is read once at insert and must not change for the \
                 widget's lifetime",
                id.raw().get()
            );
        }
    }

    pub(crate) fn set_tooltip_target_source(
        &mut self,
        source: openapp_signals::ReadSignal<
            Option<(crate::TooltipTarget, openapp_platform::clock::Instant)>,
        >,
    ) {
        self.tooltip_target_source = Some(source);
    }

    /// Read-only ownership transport; Runtime alone publishes the physical target.
    pub(crate) fn tooltip_target_source(
        &self,
    ) -> openapp_signals::ReadSignal<Option<(crate::TooltipTarget, openapp_platform::clock::Instant)>>
    {
        self.tooltip_target_source
            .clone()
            .expect("tooltip presenter must mount in a Runtime")
    }

    /// **Stamp the owning window's raw id.**
    ///
    /// Called once by the per-window [`crate::Runtime`] constructor with its
    /// own `window_id.raw().get()`, so model-subscribe `register_children`
    /// hooks can read it back via [`Self::owning_window_raw`] and wake the
    /// correct window on a shared-model change. `#[doc(hidden)]`: runtime-
    /// internal wiring, not a public-API knob (an app never sets this).
    #[doc(hidden)]
    pub fn set_owning_window_raw(&mut self, raw: u64) {
        self.owning_window_raw = Some(raw);
        self.mappings.set_owner(raw);
    }

    /// **Stamp the window's document-root id.**
    ///
    /// Called by [`crate::Runtime::set_root`] so the Page-scope `FindBar`
    /// engine can walk the document tree
    /// ([`Self::find_participants_in_document_order`]) on each recompute. The find-bar popup is inserted parentless + mounted on
    /// the popup stack, so it is never a descendant of the root recorded here —
    /// the root-anchored walk excludes the bar's own subtree by construction.
    #[doc(hidden)]
    pub fn set_window_root(&mut self, root: Option<WidgetId>) {
        self.window_root = root;
    }

    /// **The window's document-root id, if stamped.**
    #[doc(hidden)]
    pub fn window_root(&self) -> Option<WidgetId> {
        self.window_root
    }

    pub(crate) fn bind_committed_bounds(&mut self, bounds: crate::hit_test::BoundsRead) {
        assert!(
            self.committed_bounds.is_none(),
            "arena geometry owner bound twice"
        );
        self.committed_bounds = Some(bounds);
    }

    pub(crate) fn has_committed_area(&self, id: WidgetId) -> bool {
        // Detached arena-only model fixtures have no geometry owner. Runtime
        // arenas always bind one, including before their first layout.
        // Only a committed empty allocation excludes the node; initial mount
        // declarations and detached probes can precede the first solve.
        self.committed_bounds.as_ref().is_none_or(|bounds| {
            bounds
                .get(id)
                .is_none_or(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)
        })
    }

    pub(crate) fn participates(&self, id: WidgetId) -> bool {
        self.subtree_visible(id) && self.has_committed_area(id)
    }

    /// **The page-scope find participant walk (opt-out
    /// default findability).**
    ///
    /// Pre-order document-order DFS from [`Self::window_root`] (root-anchored,
    /// so the parentless popup-mounted find-bar subtree is excluded by
    /// construction), returning every PARTICIPATING widget tagged
    /// `(id, is_precise)`:
    ///
    /// - a widget whose [`crate::Widget::find_participation`] is
    ///   [`crate::FindParticipation::Excluded`] is skipped ENTIRELY (its
    ///   subtree is still descended so excluding a container does not silently
    ///   hide its children — the exclusion is per-widget);
    /// - a precise `as_findable` participant is searched through its byte-range
    ///   path; an accessible fallback participant uses its announced text;
    /// - both follow the same lifecycle and published Mapping view as paint/AX,
    ///   and read non-zero area directly from the canonical committed bounds.
    ///
    /// A zero-area container is still descended: it does not implicitly clip
    /// its children. Bare arena model fixtures have no receiving geometry and
    /// retain their existing unconstrained behavior. Missing runtime geometry
    /// excludes a participant until its first committed layout.
    #[doc(hidden)]
    pub fn find_participants_in_document_order(&self) -> Vec<(WidgetId, bool)> {
        let mut result: Vec<(WidgetId, bool)> = Vec::new();
        let Some(root) = self.window_root else {
            return result;
        };
        let mut seen: std::collections::HashSet<WidgetId> = std::collections::HashSet::new();
        // Explicit-stack pre-order DFS. Children are pushed in REVERSE so the
        // leftmost child is popped first — preserving document order.
        let mut stack: Vec<WidgetId> = vec![root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if !self.subtree_visible(id) {
                continue;
            }
            let Some(widget) = self.get(id) else {
                continue;
            };
            // Recurse into children regardless of this node's participation, so
            // excluding one widget never hides its subtree.
            let mut children: Vec<WidgetId> = Vec::new();
            self.structural_children(id, &mut children);
            for child in children.into_iter().rev() {
                stack.push(child);
            }
            if !self.has_committed_area(id)
                || widget.find_participation() == crate::findable::FindParticipation::Excluded
            {
                continue;
            }
            if widget.as_findable().is_some() {
                // Precise participant — searched via its own byte-range path.
                result.push((id, true));
            } else if widget.accessibility().is_some() {
                // Fallback participant — the engine synthesizes matches from
                // this widget's accessible text.
                result.push((id, false));
            }
        }
        result
    }

    /// **The owning window's raw id, if a runtime stamped one.**
    ///
    /// `Some(raw)` for the per-window arena a [`crate::Runtime`] owns; `None`
    /// for a detached arena built directly via [`Self::new`] (a test fixture).
    /// Widgets read this from their `register_children` hook to wake their OWN
    /// window on a shared-model change (see [`Self::set_owning_window_raw`]);
    /// the `None` case is the documented fall-back to an explicit wake-all.
    pub fn owning_window_raw(&self) -> Option<u64> {
        self.owning_window_raw
    }

    /// **The owning window, if a runtime stamped one.** The typed form of
    /// [`Self::owning_window_raw`]: `None` for a detached arena, so widgets
    /// that need a window skip registration there instead of asserting one.
    pub fn owning_window(&self) -> Option<openapp_platform::WindowId> {
        self.owning_window_raw
            .and_then(std::num::NonZeroU64::new)
            .map(openapp_platform::WindowId::from_raw)
    }

    /// `node` in the window that owns this arena (the typed
    /// window, converted once from the stamp). `None` window for an arena no
    /// runtime owns: that handle's requests are no-ops.
    pub(crate) fn mounted_node(&self, node: WidgetId) -> crate::MountedNode {
        crate::MountedNode::new(self.owning_window(), node)
    }

    /// Borrow the text-model registry.
    ///
    /// `#[doc(hidden)]` per the same lazy-hook discipline as
    /// [`crate::EditorMount::ime`]: the registry is
    /// __runtime-internal contract. Test crates and `openapp-text`
    /// integrations reach in through this accessor.
    ///
    /// api-plumbing-drop: the trait is off the app surface; these borrows are
    /// __test-support doors and crate-private in a release build.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn text_registry(&self) -> &dyn TextModelRegistry {
        &self.text_registry
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    pub(crate) fn text_registry(&self) -> &dyn TextModelRegistry {
        &self.text_registry
    }

    /// Mutable borrow of the text-model registry.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn text_registry_mut(&mut self) -> &mut dyn TextModelRegistry {
        &mut self.text_registry
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    pub(crate) fn text_registry_mut(&mut self) -> &mut dyn TextModelRegistry {
        &mut self.text_registry
    }

    /// Whether this arena carries only the no-op text-model registry (no
    /// `openapp-text` factory installed): the degenerate-harness signal an
    /// embedded editor reads before mounting its field. Names no registry type.
    pub fn text_registry_is_noop(&self) -> bool {
        self.text_registry.is_noop()
    }

    pub(crate) fn register_mounted_text_model(
        &self,
        payload: Box<dyn std::any::Any>,
    ) -> TextModelToken {
        self.text_registry.register_mounted(payload)
    }

    pub(crate) fn ime_document_for(
        &self,
        node: WidgetId,
    ) -> Option<Rc<dyn crate::ImeDocumentAdapter>> {
        self.capabilities
            .read(node, |c| c.ime_document.clone())
            .flatten()
    }

    /// Borrow the Findable registry.
    ///
    /// `#[doc(hidden)]` per the same lazy-hook discipline as
    /// [`Self::text_registry`]: the registry is __runtime-internal
    /// contract. A find bar's live target compares the registry's identity
    /// against the arena it resolves in.
    #[doc(hidden)]
    pub fn findable_registry(&self) -> &FindableRegistry {
        &self.findable_registry
    }

    pub(crate) fn install_drop_target(
        &self,
        node: WidgetId,
        kind: TypeId,
        entry: crate::mount::RegisteredDrop,
    ) {
        if self.get(node).is_some() {
            self.capabilities
                .update(node, |c| c.drops.insert(kind, entry));
        }
    }
    /// Bind declarations through the real mount context in an explicit arena-only fixture.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn declare_mount_for_test(
        &self,
        node: WidgetId,
        declare: impl FnOnce(&crate::MountCtx<'_>),
    ) {
        // A stale fixture owner has the same inert declaration semantics as removal.
        if self.get(node).is_some() {
            declare(&crate::MountCtx::new(self, node));
        }
    }

    /// **Register a `SizeReporter`'s `Signal<Size>` keyed by
    /// the widget's canonical `WidgetId`.**
    ///
    /// Called from the widget's `__mount` lazy hook (reused —
    /// NO new `__` method) in [`Self::insert_dyn`], where `node` is the
    /// canonical id just minted by `insert_inner`. `signal` is the SAME
    /// `Signal<Size>` the app's `SizeReporter` handle holds (clone-shares-
    /// state). The runtime's commit walk reads it back at the `bounds.insert`
    /// site via [`Self::reported_size_signal`] and publishes the committed size
    /// into it (epsilon-guarded, PaintOnly). Last-write-wins on a re-register
    /// of the same id (matches the drop-target registry semantics).
    ///
    /// Auto-unregistered on widget removal by the sweep in `Self::remove`.
    pub fn register_size_reporter(&self, node: WidgetId, signal: Signal<Size>) {
        if self.get(node).is_some() {
            self.capabilities.update(node, |c| c.size.replace(signal));
        }
    }

    /// **Read a registered reporter signal for `node`.**
    ///
    /// Returns a clone of the `Signal<Size>` (cheap — signals are
    /// clone-shares-state) if `node` has an attached `SizeReporter`, else
    /// `None`. The runtime's commit walk calls this at the `bounds.insert`
    /// site to decide whether to publish the committed size. Returns a clone
    /// (not a borrow) so the caller can `set()` it without holding the
    /// registry's `RefCell` borrow across the write.
    pub fn reported_size_signal(&self, node: WidgetId) -> Option<ReadSignal<Size>> {
        self.size_reporter_cell_for(node)
            .map(|cell| cell.read_only())
    }

    /// The writable size-report cell — crate-internal: the
    /// layout pass writes the measured size through it.
    pub(crate) fn size_reporter_cell_for(&self, node: WidgetId) -> Option<Signal<Size>> {
        self.capabilities.read(node, |c| c.size.clone()).flatten()
    }

    /// Record `node`'s declared scroll viewport
    /// ([`crate::MountCtx::scroll_viewport`]). Last-write-wins on a re-mount;
    /// removed with the node's capability record.
    pub(crate) fn register_scroll_viewport(&self, node: WidgetId, decl: crate::ScrollViewport) {
        if self.get(node).is_some() {
            decl.mount_bar(self.mounted_node(node));
            self.capabilities.register_scroll_viewport(node, decl);
        }
    }

    /// Record `node`'s declared item host; removed with the
    /// node's capability record.
    pub(crate) fn register_item_host(
        &self,
        node: WidgetId,
        host: std::rc::Rc<dyn crate::items::ItemHostDyn>,
    ) {
        if self.get(node).is_some() {
            self.capabilities.register_item_host(node, host);
        }
    }

    /// `node`'s declared item host, if any.
    pub(crate) fn item_host_for(
        &self,
        node: WidgetId,
    ) -> Option<std::rc::Rc<dyn crate::items::ItemHostDyn>> {
        self.capabilities
            .read(node, |c| c.item_host.clone())
            .flatten()
    }

    /// Record that `node` is a typographic root
    /// ([`crate::MountCtx::typographic_root`]); removed with its capability record.
    pub(crate) fn register_typographic_root(&self, node: WidgetId) {
        if self.get(node).is_some() {
            self.capabilities.register_typographic_root(node);
        }
    }

    /// Whether `node` declared itself a typographic root at mount.
    pub(crate) fn is_typographic_root(&self, node: WidgetId) -> bool {
        self.capabilities
            .read(node, |c| c.typographic_root)
            .unwrap_or(false)
    }

    /// Read `offset` for the node `id` as the place of scroll content it
    /// paints itself. The read wakes the node's geometry preparation and a
    /// frame, and marks nothing dirty: the runtime compares the offset with
    /// what the window shows and either moves the node's bands or repaints
    /// the node whole (`Runtime::scroll_shift_candidates`).
    pub(crate) fn scoped_scroll_read(
        &self,
        id: WidgetId,
        offset: &ReadSignal<ScrollOffset>,
    ) -> ScrollOffset {
        let value = {
            let _scoped = openapp_signals::SignalRuntime::push_widget_tracking(
                id,
                openapp_signals::FieldTag::ContentScoped,
            );
            offset.get()
        };
        let mut scoped = self.scoped_scrolls.borrow_mut();
        let entry = scoped.entry(id).or_default();
        if !entry
            .sources
            .iter()
            .any(|(have, _)| have.id() == offset.id())
        {
            entry.sources.push((offset.clone(), value));
        }
        value
    }

    /// Whether `id` reads a scroll offset through [`Self::scoped_scroll_read`].
    pub(crate) fn reads_scroll_scoped(&self, id: WidgetId) -> bool {
        self.scoped_scrolls.borrow().contains_key(&id)
    }

    /// `id` is about to paint: the bands of its last paint are void.
    pub(crate) fn clear_scroll_bands(&self, id: WidgetId) {
        if let Some(entry) = self.scoped_scrolls.borrow_mut().get_mut(&id) {
            entry.bands.clear();
        }
    }

    /// Record a band `id` is painting. `None` when `id` did not read
    /// `offset` scoped or the band's number is taken, so that it is no band;
    /// else the band's key in the ink log.
    pub(crate) fn add_scroll_band(
        &self,
        id: WidgetId,
        index: u8,
        offset: &ReadSignal<ScrollOffset>,
        motion: (i8, i8),
        clip: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        scale: f32,
    ) -> Option<u64> {
        let mut scoped = self.scoped_scrolls.borrow_mut();
        let entry = scoped.get_mut(&id)?;
        let source = entry
            .sources
            .iter()
            .position(|(have, _)| have.id() == offset.id())?;
        let raw = id.raw().get();
        if index == u8::MAX || raw >> 56 != 0 || entry.bands.iter().any(|b| b.index == index) {
            return None;
        }
        let band = ScrollBand {
            index,
            source,
            motion,
            clip,
            shown: ScrollBand::placed(motion, offset.peek(), scale),
        };
        let key = band.key(id);
        entry.bands.push(band);
        Some(key)
    }

    /// Every node that reads a scroll offset scoped, in a stable order; nodes
    /// that are gone are forgotten.
    pub(crate) fn scoped_scrolls(&self) -> Vec<(WidgetId, ScopedScroll)> {
        let mut scoped = self.scoped_scrolls.borrow_mut();
        scoped.retain(|id, _| self.get(*id).is_some());
        let mut out: Vec<_> = scoped
            .iter()
            .map(|(id, entry)| (*id, entry.clone()))
            .collect();
        out.sort_by_key(|(id, _)| id.raw().get());
        out
    }

    /// The frame has looked at `id`'s offsets: remember them as seen, and
    /// `shown` as what each band's pixels show.
    pub(crate) fn scoped_scroll_seen(&self, id: WidgetId, moved: &[(u8, (i32, i32))]) {
        if let Some(entry) = self.scoped_scrolls.borrow_mut().get_mut(&id) {
            for (source, seen) in &mut entry.sources {
                *seen = source.peek();
            }
            for band in &mut entry.bands {
                if let Some((_, shown)) = moved.iter().find(|(index, _)| *index == band.index) {
                    band.shown = *shown;
                }
            }
        }
    }

    /// `node`'s declared scroll viewport, if any (a clone: the
    /// dispatcher applies the wheel without holding the registry borrow).
    pub(crate) fn scroll_viewport_for(&self, node: WidgetId) -> Option<crate::ScrollViewport> {
        self.capabilities
            .read(node, |c| c.scroll_viewport.clone())
            .flatten()
    }

    /// Declare that `dependent` paints using `source`'s pseudo-state bits.
    /// State transitions on the source also mark the dependent paint-dirty;
    /// the dependent's whole bounds therefore enter partial-repaint damage.
    /// Both nodes must belong to this arena. Removed nodes are unregistered.
    #[doc(hidden)]
    pub fn register_pseudo_state_paint_dependency(&self, source: WidgetId, dependent: WidgetId) {
        if source == dependent || self.get(source).is_none() || self.get(dependent).is_none() {
            return;
        }
        let mut registry = self.pseudo_state_paint_dependents.borrow_mut();
        let dependents = registry.entry(source).or_default();
        if !dependents.contains(&dependent) {
            dependents.push(dependent);
        }
    }

    /// **DisclosureGroup natural-body-height — register a group's natural
    /// body-height `Signal<f32>` keyed by its canonical `WidgetId`.**
    ///
    /// Called from the `DisclosureGroup`'s `mount` lazy hook
    /// in [`Self::insert_dyn`], where `node` is the canonical id just minted
    /// by `insert_inner`. `signal` is the SAME `Signal<f32>` the group's
    /// `root_effect` subscribes to (clone-shares-state). The runtime's commit
    /// walk reads it back via [`Self::natural_body_height_signal`] and publishes
    /// the group's cap-free natural body height into it, change-guarded, inside
    /// the traced `layout::commit_disclosure_natural_body_height` span.
    /// Last-write-wins on a re-register of the same id (matches the
    /// size-reporter registry semantics).
    ///
    /// Auto-unregistered on widget removal by the sweep in `Self::remove`.
    pub fn register_natural_body_height(&self, node: WidgetId, signal: Signal<f32>) {
        if self.get(node).is_some() {
            self.capabilities
                .update(node, |c| c.natural_height.replace(signal));
        }
    }

    /// **DisclosureGroup natural-body-height — read a registered natural
    /// body-height signal for `node`.**
    ///
    /// Returns a clone of the `Signal<f32>` (cheap — signals are
    /// clone-shares-state) if `node` is a `DisclosureGroup` that registered
    /// one, else `None`. The runtime's commit walk calls this inside the
    /// `layout::commit_disclosure_natural_body_height` span to decide whether
    /// to publish the group's natural body height. Returns a clone (not a
    /// borrow) so the caller can `set()` it without holding the registry's
    /// `RefCell` borrow across the write.
    pub fn natural_body_height_signal(&self, node: WidgetId) -> Option<ReadSignal<f32>> {
        self.natural_body_height_cell_for(node)
            .map(|cell| cell.read_only())
    }

    /// The writable natural-height cell — crate-internal: the
    /// layout pass writes the measured body height through it.
    pub(crate) fn natural_body_height_cell_for(&self, node: WidgetId) -> Option<Signal<f32>> {
        self.capabilities
            .read(node, |c| c.natural_height.clone())
            .flatten()
    }

    /// **Reactive-focus — register a caret-owning widget's `position_usv`
    /// signal, keyed by its canonical `WidgetId`.**
    ///
    /// Called from the widget's `mount` hook (post-id,
    /// `Caret` already `Some`). `signal` is a read-only observation of the
    /// widget's canonical caret position (a source or a derived projection).
    /// Derived observations must be paired with a canonical synchronous reader
    /// through [`CaretView::with_position_reader`], so IME commands can read
    /// writes made before the next derived settlement. The runtime's IME
    /// focus effect resolves it via [`Self::caret_position_signal`] (or the
    /// `Rc` handle) and subscribes to its edge. Auto-unregistered on
    /// widget removal by the sweep in `Self::remove`.
    pub fn register_caret_position(
        &self,
        node: WidgetId,
        signal: impl Into<ReadSignal<crate::CaretPlacement>>,
    ) {
        if self.get(node).is_some() {
            self.capabilities
                .update(node, |c| c.caret_position.replace(signal.into()));
        }
    }

    /// **Reactive-focus — read a registered caret-position signal for
    /// `node` (clone — cheap; signals are clone-shares-state).**
    pub fn caret_position_signal(
        &self,
        node: WidgetId,
    ) -> Option<ReadSignal<crate::CaretPlacement>> {
        self.capabilities
            .read(node, |c| c.caret_position.clone())
            .flatten()
    }

    /// A weak read-only lookup for effects that must not retain the arena.
    pub fn mounted_capabilities_handle(&self) -> crate::MountedCapabilitiesHandle {
        self.capabilities.handle()
    }

    /// **Clean caret/editing redesign — register a caret-owning widget's
    /// [`CaretView`], keyed by its canonical `WidgetId`.**
    ///
    /// Called from the widget's `mount` hook (post-id,
    /// `Caret` already `Some`), MIRRORING [`Self::register_caret_position`].
    /// The runtime resolves it via [`Self::caret_view_for`] in place of the
    /// retired caret-visibility vtable hook. Auto-unregistered
    /// on widget removal by the sweep in `Self::remove`.
    pub fn register_caret_view(&self, node: WidgetId, view: CaretView) {
        if self.get(node).is_some() {
            let next_source = view.geometry_lifetime.as_ref().map(|lifetime| lifetime.id);
            let retired = self
                .capabilities
                .update(node, |c| c.caret_view.replace(Rc::new(view)));
            // Retire outside the registry borrow. Replacing a mapping around the
            // same canonical source must preserve that source's current value.
            if let Some(retired) = retired {
                if retired
                    .geometry_lifetime
                    .as_ref()
                    .map(|lifetime| lifetime.id)
                    != next_source
                {
                    retired.retire_geometry();
                }
            }
        }
    }

    /// Read the registered caret view after releasing the capability-map borrow.
    /// Resolvers may safely query or update other mounted capabilities.
    pub fn caret_view_for<T>(&self, node: WidgetId, f: impl FnOnce(&CaretView) -> T) -> Option<T> {
        let view = self
            .capabilities
            .read(node, |c| c.caret_view.clone())
            .flatten()?;
        Some(f(&view))
    }

    /// Clear retained geometry before the owning runtime retires its signals.
    pub(crate) fn retire_caret_geometry(&self) {
        for id in self.id_to_slot.keys() {
            self.caret_view_for(*id, |view| view.retire_geometry());
        }
    }

    /// Refresh mounted caret observations as part of the existing geometry pass.
    pub(crate) fn publish_caret_geometry(&self, node: WidgetId) {
        self.caret_view_for(node, |view| {
            if view.prepared_rect.is_some() {
                // Observation freshness must not widen the editor's own damage.
                let _tracking = openapp_signals::SignalRuntime::push_widget_tracking(
                    node,
                    openapp_signals::FieldTag::ContentScoped,
                );
                if let Some(position) = self.caret_position_signal(node) {
                    let _ = position.get();
                }
                view.publish_geometry();
            }
        });
    }

    /// **IME hook-fold — register a text-model-bearing widget's
    /// [`TextModelToken`], keyed by its canonical `WidgetId`.**
    ///
    /// Called by EditorMount::ime after registering its owned payload, MIRRORING
    /// [`Self::register_caret_position`]. The IME dispatcher resolves it via
    /// [`Self::ime_text_model_for`] in place of the retired
    /// `__ime_text_model_token` vtable hook. Widgets register only a non-zero
    /// token (a live model), so a present entry is the IME-target gate.
    /// Auto-unregistered on widget removal by the sweep in `Self::remove`.
    // Production declarations use EditorMount::ime; direct wiring is only a
    // runtime/testkit seam.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn register_ime_text_model(&self, node: WidgetId, token: TextModelToken) {
        self.register_ime_text_model_internal(node, token);
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    pub(crate) fn register_ime_text_model(&self, node: WidgetId, token: TextModelToken) {
        self.register_ime_text_model_internal(node, token);
    }
    fn register_ime_text_model_internal(&self, node: WidgetId, token: TextModelToken) {
        if self.get(node).is_some() {
            self.capabilities
                .update(node, |c| c.ime_model.replace(token));
        }
    }

    /// **IME hook-fold — resolve a registered [`TextModelToken`] for `node`
    /// (the IME dispatcher's target gate).**
    ///
    /// Returns `None` if `node` registered no model (not an IME target),
    /// matching the retired `__ime_text_model_token` default. Framework
    /// plumbing: the token is the text registry's own id.
    #[doc(hidden)]
    pub fn ime_text_model_for(&self, node: WidgetId) -> Option<TextModelToken> {
        self.capabilities.read(node, |c| c.ime_model).flatten()
    }

    /// **auto-focus-on-mount — record a one-shot "focus this node on first
    /// layout" request.**
    ///
    /// This is the SANCTIONED door to focus a widget at mount (like
    /// [`Self::register_caret_view`] is the sanctioned door for the caret
    /// view): there is otherwise no way, because
    /// [`crate::EventCtx::request_focus`] needs a `&mut EventCtx` that is
    /// unavailable at mount and the [`crate::FocusManager`] is reachable only
    /// via the private per-window [`crate::Runtime`]. A widget with its
    /// `.auto_focus()` flag set calls this with its canonical [`WidgetId`] from
    /// its `mount` hook / first layout (once its id is minted).
    /// The owning [`crate::Runtime`] honors it EXACTLY ONCE at the tail of the
    /// first [`crate::Runtime::layout`] pass — see [`Self::take_initial_focus`].
    ///
    /// Idempotent last-write-wins: a re-register (or two widgets both
    /// registering before the first layout) simply overwrites the slot — the
    /// last id registered is the one focused. `&self` (interior-mutable `Cell`)
    /// so the shared `mount` hook can self-register, mirroring
    /// [`Self::register_caret_view`]. Auto-cleared on removal of the requesting
    /// widget by the sweep in `Self::remove`.
    pub fn register_initial_focus(&self, node: WidgetId) {
        if self.get(node).is_some() {
            self.initial_focus_request.set(Some(node));
        }
    }

    /// **auto-focus-on-mount — take (and clear) the pending initial-focus
    /// request, so it fires EXACTLY ONCE.**
    ///
    /// Returns the requested [`WidgetId`] if a widget registered one via
    /// [`Self::register_initial_focus`] and it has not yet been drained, else
    /// `None`. The owning [`crate::Runtime`] calls this at the tail of every
    /// [`Runtime::layout`](crate::Runtime::layout) pass (right after the
    /// per-frame tab-ring rebuild) and, on `Some`, focuses that node via
    /// [`crate::FocusManager::focus`]. Because it `take`s the slot, the request
    /// is consumed on the FIRST layout — a later re-layout observes `None` and
    /// does NOT re-grab focus (so a user who has since moved focus is not
    /// fought). Idempotent after the first drain: every subsequent call is a
    /// `None` no-op until a fresh [`Self::register_initial_focus`].
    pub fn take_initial_focus(&self) -> Option<WidgetId> {
        self.initial_focus_request.take()
    }

    /// Invoke the canonical registration with a typed payload. Runtime checks its verdict first.
    pub fn invoke_drop_target<T: 'static>(
        &self,
        node: WidgetId,
        payload: T,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> bool {
        self.invoke_drop_target_erased(node, TypeId::of::<T>(), Box::new(payload), pos)
    }

    /// Whether this node declares reception for this payload type.
    pub fn has_drop_target<T: 'static>(&self, node: WidgetId) -> bool {
        self.has_drop_target_erased(node, TypeId::of::<T>())
    }

    /// Consult the one mounted placement resolver for this typed value and position.
    pub fn can_accept_drop_target<T: 'static>(
        &self,
        node: WidgetId,
        payload: &T,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> bool {
        self.resolve_drop_placement(node, TypeId::of::<T>(), payload, pos)
            .is_some()
    }

    pub(crate) fn install_drag_source(
        &self,
        node: WidgetId,
        source: crate::mount::RegisteredDragSource,
    ) {
        if self.get(node).is_some() {
            self.capabilities
                .update(node, |c| c.drag_source.replace(source));
        }
    }
    pub(crate) fn drag_source_allowed(&self, node: WidgetId) -> bool {
        self.capabilities
            .read(node, |c| c.drag_source.as_ref().map(|s| s.allowed.clone()))
            .flatten()
            .is_some_and(|allowed| allowed())
            && !self.is_disabled_here(node)
    }
    /// The DISABLED bit: `node`'s own or an ancestor's. Nothing can be dragged
    /// out of a disabled part of the window, nor dropped into it.
    fn is_disabled_here(&self, node: WidgetId) -> bool {
        self.pseudo_state_bits(node) & pseudo::DISABLED != 0
    }
    pub(crate) fn drag_operations(&self, node: WidgetId) -> crate::DragOperations {
        self.capabilities
            .read(node, |c| c.drag_source.as_ref().map(|s| s.operations))
            .flatten()
            .unwrap_or(crate::DragOperations::MOVE)
    }
    pub(crate) fn drag_source_composed(&self, node: WidgetId) -> bool {
        self.capabilities
            .read(node, |c| c.drag_source.as_ref().is_some_and(|s| s.composed))
            .unwrap_or(false)
    }

    /// The registered source's ghost in the source's
    /// `theme` (read ONCE at drag start by the runtime). `None` when `node`
    /// is no drag source.
    pub(crate) fn drag_ghost_of(
        &self,
        node: WidgetId,
        theme: &openapp_style::Theme,
    ) -> Option<crate::DragGhost> {
        let ghost = self
            .capabilities
            .read(node, |c| {
                c.drag_source.as_ref().map(|s| Rc::clone(&s.ghost))
            })
            .flatten()?;
        Some(ghost(theme))
    }

    /// Observe a mounted source's ghost through its canonical registration in a fixture.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn drag_ghost_for_test(
        &self,
        node: WidgetId,
        theme: &openapp_style::Theme,
    ) -> Option<crate::DragGhost> {
        self.drag_ghost_of(node, theme)
    }
    /// Exercise a mounted source snapshot with a typed fixture observation.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn drag_snapshot_for_test<T: 'static>(
        &self,
        node: WidgetId,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<T> {
        let (kind, value) = self.take_drag_payload(node, pos)?;
        (kind == TypeId::of::<T>()).then(|| {
            *value
                .downcast::<T>()
                .expect("registered snapshot payload kind invariant")
        })
    }

    /// **Diagnostic: does `node` have a drag-source registration?**
    ///
    /// Returns `true` iff `node` is in [`Self::capabilities`].
    /// Used by the runtime's MouseDown arm to decide whether to
    /// record a [`crate::drag::PendingDrag`] intent for the hit-tested
    /// widget. The TypeId witness is consulted at threshold-cross
    /// time via [`Self::take_drag_payload`] — at MouseDown we don't
    /// know yet what `T` the future drag will carry.
    #[doc(hidden)]
    pub fn has_drag_source(&self, node: WidgetId) -> bool {
        self.capabilities
            .read(node, |c| c.drag_source.is_some())
            .unwrap_or(false)
    }

    /// **Invoke a registered drag-source snapshot.**
    ///
    /// Looks up the entry for `node` and (if present) invokes its
    /// snapshot closure with `press_pos_local`. Returns
    /// `Some((TypeId, Box<dyn Any>))` carrying the typed-erased
    /// payload + its TypeId witness, OR `None` if no entry exists
    /// for `node`.
    ///
    /// Called by the runtime's MouseMove arm at the moment the 4-px
    /// Manhattan threshold is crossed. The runtime then routes the
    /// returned tuple into the
    /// `(TypeId, Box<dyn Any>)`-shaped `active_drag_payload` slot
    /// + emits the `drag::start` trace event.
    ///
    /// **Why returns + not "take + clear"** — the closure is `Rc`-shared
    /// so it can be invoked again on a future drag (the same
    /// widget originates multiple drags over its lifetime). We do
    /// NOT clear the registration after invocation; only widget
    /// removal sweeps it out.
    pub(crate) fn take_drag_payload(
        &self,
        node: WidgetId,
        press_pos_local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<(TypeId, Box<dyn Any>)> {
        let source = self
            .capabilities
            .read(node, |c| c.drag_source.clone())
            .flatten()?;
        Some((source.kind, (source.snapshot)(press_pos_local)?))
    }

    /// **Erased Drop-arm invocation (non-generic helper).**
    ///
    /// Looks up `(node, type_id)` in the drop-target registry; if a
    /// handler is registered AND its boxed payload's TypeId matches
    /// `type_id`, downcasts the payload + invokes the handler.
    /// Returns `true` if the handler was invoked, `false` if no
    /// handler matched (or the downcast failed — should be unreachable
    /// given the TypeId key gate).
    ///
    /// Used by the runtime's MouseUp→DragEvent::Drop translation arm
    /// at the same boundary the generic
    /// `crate::Runtime::dispatch_drag_event<T>::Drop` arm uses —
    /// the runtime cannot name `T` from inside its mouse arm
    /// (`Runtime` is not generic over `T`), so the erased helper
    /// is the call site. The TypeId witness gate guarantees the
    /// `downcast::<T>` inside the registered handler closure
    /// recovers the exact typed value.
    pub(crate) fn invoke_drop_target_erased(
        &self,
        node: WidgetId,
        type_id: TypeId,
        payload: Box<dyn Any>,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> bool {
        let entry = self
            .capabilities
            .read(node, |c| c.drops.get(&type_id).cloned())
            .flatten();
        let Some(entry) = entry else {
            return false;
        };
        let Some(operation) = crate::DragOperations::ALL
            .negotiate(entry.operations, openapp_platform::Modifiers::NONE)
        else {
            return false;
        };
        // The caller checks the verdict first (the runtime's release path
        // resolves and delivers through `invoke_resolved_drop`); this door
        // delivers to the canonical registration, passing through a placement
        // the resolver supplies and `Accept` where it supplies none — e.g. a
        // target that has not been laid out yet.
        let mut context = crate::DropContext {
            position: pos,
            modifiers: openapp_platform::Modifiers::NONE,
            operation,
            placement: crate::DropPlacement::Accept,
        };
        if let Some(placement) = (entry.resolver)(&*payload, context) {
            context.placement = placement;
        }
        (entry.handler)(payload, context);
        true
    }

    /// **Diagnostic: does `node` have an erased drop-target sidecar registration?**
    ///
    /// Returns `true` iff `node` has an erased-sidecar entry AND its
    /// stored TypeId equals `type_id`. Used by the runtime's
    /// MouseUp→DragEvent::Drop translation arm to pre-check before
    /// committing the boxed payload to [`Self::invoke_drop_target_erased`]
    /// (which consumes the box and would leak it on mismatch). The
    /// runtime's leaf→root walk uses this so the payload survives
    /// non-matching ancestors and reaches a matching descendant of
    /// the leaf-most match-bearer.
    #[doc(hidden)]
    pub(crate) fn has_drop_target_erased(&self, node: WidgetId, type_id: TypeId) -> bool {
        self.capabilities
            .read(node, |c| c.drops.contains_key(&type_id))
            .unwrap_or(false)
    }

    pub(crate) fn resolve_drop_placement(
        &self,
        node: WidgetId,
        kind: TypeId,
        payload: &dyn Any,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<crate::DropPlacement> {
        self.resolve_drop_context(
            node,
            kind,
            payload,
            pos,
            None,
            crate::DragOperations::ALL,
            openapp_platform::Modifiers::NONE,
        )
        .map(|c| c.placement)
    }
    pub(crate) fn drop_autoscroll(&self, node: WidgetId, kind: TypeId) -> bool {
        self.capabilities
            .read(node, |c| {
                c.drops.get(&kind).is_some_and(|drop| drop.autoscroll)
            })
            .unwrap_or(false)
    }
    /// `node`'s verdict on the drag that `source` started (`None`: no node of
    /// this window did, an OS file drag for one).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve_drop_context(
        &self,
        node: WidgetId,
        kind: TypeId,
        payload: &dyn Any,
        position: openapp_geo::space::Point<openapp_geo::space::Local>,
        source: Option<WidgetId>,
        offered: crate::DragOperations,
        modifiers: openapp_platform::Modifiers,
    ) -> Option<crate::DropContext> {
        let entry = self
            .capabilities
            .read(node, |c| c.drops.get(&kind).cloned())
            .flatten()?;
        if entry.own_drags_only && source.is_some_and(|source| source != node) {
            return None;
        }
        if self.is_disabled_here(node) {
            return None;
        }
        let operation = offered.negotiate(entry.operations, modifiers)?;
        let mut context = crate::DropContext {
            position,
            modifiers,
            operation,
            placement: crate::DropPlacement::Accept,
        };
        context.placement = (entry.resolver)(payload, context)?;
        Some(context)
    }
    pub(crate) fn invoke_resolved_drop(
        &self,
        node: WidgetId,
        kind: TypeId,
        payload: Box<dyn Any>,
        context: crate::DropContext,
    ) -> bool {
        let handler = self
            .capabilities
            .read(node, |c| c.drops.get(&kind).map(|e| e.handler.clone()))
            .flatten();
        if let Some(handler) = handler {
            handler(payload, context);
            true
        } else {
            false
        }
    }

    /// **Fire the erased `on_drag_enter` adapter for `node`.**
    ///
    /// The non-generic companion to [`Self::resolve_drop_context`]
    /// for the runtime's drag-over HOVER arm. Given a candidate
    /// `(node, type_id)` and the in-flight payload borrowed as `&dyn Any`,
    /// confirms the stored TypeId matches (the SAME gate
    /// [`Self::has_drop_target_erased`] applies), then invokes the erased
    /// `on_drag_enter` adapter (element 4 of the registry tuple) which
    /// downcasts `&dyn Any -> &P` and reproduces the widget's
    /// [`crate::DropDecl`] body.
    ///
    /// Returns `true` iff the adapter was fired. No-op + `false` on a TypeId
    /// mismatch or absent entry (defensive — the runtime only calls this
    /// after [`Self::has_drop_target_erased`] +
    /// [`Self::resolve_drop_context`] are already `true`, so neither
    /// early-out is reachable in production, but the total helper keeps the
    /// call site branch-free).
    ///
    /// **Borrow hygiene.** The registry borrow is dropped BEFORE invoking the
    /// adapter (mirroring [`Self::resolve_drop_context`]): the
    /// widget's `on_drag_enter` body may reach into framework state (signals,
    /// arena queries) under its own borrows.
    pub(crate) fn fire_drag_enter(
        &self,
        node: WidgetId,
        type_id: TypeId,
        payload: &dyn Any,
    ) -> bool {
        let enter = self
            .capabilities
            .read(node, |c| {
                c.drops.get(&type_id).map(|entry| entry.enter.clone())
            })
            .flatten();
        let Some(enter) = enter else {
            return false;
        };
        enter(payload);
        true
    }

    /// **Fire the erased `on_drag_leave` adapter for `node`.**
    ///
    /// The non-generic companion to [`Self::fire_drag_enter`] for the
    /// runtime's drag-over HOVER arm's leave-on-boundary-exit +
    /// terminal-leave paths. Leave carries no payload, but a widget may
    /// hold one sidecar PER payload type, so the caller
    /// passes the SAME `type_id` its enter fired with (the runtime's
    /// `hovered_drop_target` cell remembers the entered `(WidgetId, TypeId)`
    /// pair) — the enter/leave balance invariant holds per ADAPTER, not
    /// merely per widget: the adapter whose `on_drag_enter` fired is exactly
    /// the one whose `on_drag_leave` fires. Invokes the erased
    /// `on_drag_leave` adapter (element 4 of the registry tuple).
    ///
    /// Returns `true` iff the adapter was fired (`false` on an absent entry —
    /// e.g. the hovered target was removed mid-drag).
    ///
    /// **Borrow hygiene.** Same discipline as [`Self::fire_drag_enter`].
    pub(crate) fn fire_drag_leave(&self, node: WidgetId, type_id: TypeId) -> bool {
        let leave = self
            .capabilities
            .read(node, |c| {
                c.drops.get(&type_id).map(|entry| entry.leave.clone())
            })
            .flatten();
        let Some(leave) = leave else {
            return false;
        };
        leave();
        true
    }

    /// Register a leaf/component in its own scoped arena and borrow it only
    /// for one detached operation, such as physical-page export. The normal
    /// insertion funnel allocates the real identity; no window is invented.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: the scoped arena losing the widget it just registered.
    pub fn with_isolated_widget<R>(
        widget: Box<dyn Widget>,
        use_widget: impl FnOnce(&WidgetArena, WidgetId, &dyn Widget) -> R,
    ) -> R {
        let cell = Rc::new(RefCell::new(Self::new()));
        let (id, _) = crate::build_arena::with_build_arena_scope(&cell, || {
            cell.borrow_mut().insert_dyn(widget)
        });
        let arena = cell.borrow();
        use_widget(
            &arena,
            id,
            arena.get(id).expect("registered isolated widget"),
        )
    }

    /// Insert a boxed widget.
    ///
    /// Returns the stable [`WidgetId`] (used by erased lookups in dispatch
    /// / hit-test) and a typed [`WidgetHandle<W>`] (used by callers that
    /// want to retain type information for downcast).
    ///
    /// **One insertion semantics.** This is pure
    /// SUGAR over [`Self::insert_dyn`] — same body, typed handle back. It
    /// runs the FULL insert-time wiring sequence (`register_children`
    /// recursion, text-model / findable / drop-target / drag-source
    /// registration, `widget_id_sink` bind, reactive-trigger install,
    /// parent links). Pre-fix this method called only the bare
    /// `insert_inner` slot path, silently producing a HALF-WIRED widget
    /// (painted + laid out, but invisible to drop/drag/find/reactive
    /// machinery) while both methods' rustdoc claimed behavior parity —
    /// the drift accumulated over seven phases of hooks added to
    /// `insert_dyn` only. A widget that is not fully wired is not a
    /// framework state; there is deliberately no way to express it.
    /// Witness: `tests/conf_insert_parity_full_wiring.rs`.
    ///
    /// Panics on `WidgetId` arithmetic overflow — minting past `u64::MAX`
    /// implies the framework has been running for years across billions of
    /// widget creations, which is a non-recoverable bookkeeping bug rather
    /// than a runtime condition the user could handle.
    pub fn insert<W: Widget>(&mut self, w: Box<W>) -> (WidgetId, WidgetHandle<W>) {
        let (id, _erased_handle) = self.insert_dyn(w);
        (id, WidgetHandle::from_id(id))
    }

    /// Insert a boxed trait-object widget.
    ///
    /// Object-safe form of [`Self::insert`]. Returns the stable
    /// [`WidgetId`] (used by erased lookups) and a typed
    /// [`WidgetHandle<dyn Widget>`] handle.
    ///
    /// **This is THE insertion semantics** — the single body that runs
    /// the full insert-time wiring sequence below. It is the natural
    /// core (rather than the generic [`Self::insert`]) because the
    /// `register_children` recursion drains a HETEROGENEOUS
    /// `Vec<Box<dyn Widget>>` and re-enters insertion per child, which
    /// can only be written against the erased type. [`Self::insert`] is
    /// pure sugar over this method (witness
    /// bypassed all wiring; witness
    /// `tests/conf_insert_parity_full_wiring.rs`).
    ///
    /// This is the canonical insertion path for bodies passed
    /// to [`crate::WidgetApp::new`] and per-window factory bodies. The
    /// generic [`Self::insert`] form remains for callers that already
    /// hold a typed widget value (and want a typed handle back).
    ///
    /// # Child registration
    ///
    /// BEFORE allocating a slot, `insert_dyn` calls
    /// [`crate::Widget::register_children`] on the boxed value. For
    /// container widgets (`Container`, `Column`, `Row`) this drains
    /// their inline-boxed `Vec<Box<dyn Widget>>` buffer, recursively
    /// inserts each child via this same method, and stores the
    /// resulting `WidgetId`s in the parent's `Vec<WidgetId>` field. By
    /// the time the parent's slot is allocated, every descendant has
    /// already been inserted (children-first / post-order). Leaf
    /// widgets' default `register_children` is a no-op; the recursion
    /// terminates naturally.
    ///
    /// This is the step that makes
    /// `Widget::children(&self, out)` return non-empty ids for
    /// `column().child(...).child(...)` patterns. The
    /// dispatcher and hit-test consume the canonical `Widget::children`
    /// surface; without this step the inline-boxed children would be
    /// invisible to those traversals.
    ///
    /// Panics on `WidgetId` overflow (same condition as [`Self::insert`]).
    pub fn insert_dyn(
        &mut self,
        mut child: Box<dyn Widget>,
    ) -> (WidgetId, WidgetHandle<dyn Widget>) {
        // A box of an already boxed widget (`Box<Box<dyn Widget>>`, an app
        // boxing a boxed widget) is the widget it boxes: unwrap it before
        // anything reads the widget, so the slot holds the real widget and the
        // methods `impl Widget for Box<dyn Widget>` deliberately does not
        // forward (`register_children`, the size doors, `mount`, ...) reach it.
        while (&*child as &dyn Any).is::<Box<dyn Widget>>() {
            child = *(child as Box<dyn Any>)
                .downcast::<Box<dyn Widget>>()
                .expect("checked: the value is a boxed widget");
        }
        // ── WRONG-ARENA-INSERT misuse guard (phase7.3 ADR §3.1/§7.2). ─────────
        // The funnel about to run establishes THIS arena (`self`) as the tree the
        // child + its realize-hook descendants land in. But a child's adoption
        // boundary (`inline_buf::adopt_at_construction`) targets the AMBIENT
        // build-arena cx (`current_build_arena()`), NOT the `&mut self` threaded
        // here — and it self-inserts there IFF that ambient arena is BORROWABLE.
        //
        // The correct sessions publish `self`'s OWN handle as the ambient cx
        // (`insert_dyn_scoped` / `scope_run` / `dispatch_rebuild`), so ambient ==
        // self. The HANG is a DIFFERENT arena being ambient AND borrowable: a
        // child then self-inserts into that foreign arena's INDEPENDENT id-space,
        // and the returned id — stored on a widget resident HERE — collides with
        // this arena's ids and forms a self-referential cycle the layout / paint /
        // hit-test children-walk loops on FOREVER (a silent hang, no output).
        // Reproduced by a Runtime's `arena_mut().insert_dyn(..)` run inside
        // `detached_build(|| ..)` (a fresh BORROWABLE throwaway is ambient).
        //
        // A DIFFERENT-but-NOT-borrowable ambient is the SANCTIONED coexistence
        // bridge, NOT a hang: `paint_build` HOLDS its throwaway's guard
        // for exactly this reason (the paint-transient mount), and the in-funnel
        // recursion holds `self` — so a child there sees `try_borrow_mut()` FAIL
        // and value-boxes instead, drained correctly by THIS insert's own funnel.
        // The guard therefore fires ONLY on a borrowable mismatch; every present-
        // but-held shape (pending mount, in-funnel drain) is left untouched.
        // The panic text names only doors an app can call (the umbrella's build
        // closures and `with_build_arena_scope`); the internal session entry
        // points named in this comment are not exported.
        //
        // Pointer compare FIRST — the overwhelmingly common path (ambient absent,
        // or ambient == self) pays no `Rc` clone and no `borrow`; only a genuine
        // mismatch pays the cold borrow probe. The raw pointer is only ever
        // compared, never dereferenced — the `#![forbid(unsafe_code)]` cap holds.
        if let Some(ambient_ptr) = crate::build_arena::current_build_arena_ptr() {
            if !std::ptr::eq(ambient_ptr, self as *const WidgetArena) {
                // A different arena is ambient. Only a BORROWABLE one misdirects
                // the self-insert (→ cycle → hang); a guard-held ambient value-
                // boxes into this funnel and is fine. `try_borrow_mut()` on the
                // FOREIGN cell is independent of `self`'s borrow; the transient
                // `RefMut` is dropped at the `;` (never held into the funnel).
                if let Some(cx) = crate::build_arena::current_build_arena() {
                    if cx.try_borrow_mut().is_ok() {
                        panic!(
                            "`{}` was inserted into an arena while a DIFFERENT arena's \
                             build session is active on this thread. Its children \
                             would land in that other arena, and the tree would \
                             loop forever when it is laid out or painted. Build \
                             the widget inside the closure that mounts it: the \
                             `WidgetApp::new` or `WidgetApp::build` body, a \
                             `WidgetApp::with_per_window_body` factory, or a \
                             `WidgetApp::with_detached` builder; or run the insert inside `with_build_arena_scope` over the \
                             arena that receives it.",
                            (*child).type_name()
                        );
                    }
                }
            }
        }
        // Refuse already-adopted foreign children before any realize hook can
        // inspect their IDs or allocate receiving nodes. Every live mount
        // reaches this same funnel (Runtime, WidgetApp and arena adapters).
        self.refuse_detached_children(child.as_ref());
        // phase7.3 `p7-3-01c` (ADR §4) — the PRE-slot **realize hook**.
        // `register_children` is repurposed as the insert-time realize hook:
        // a child adopted while a build cx was live self-inserted AT
        // CONSTRUCTION (`build_arena::current_build_arena()` → `insert_dyn`,
        // the construction primitives in `openapp-widgets`), so this hook
        // visits nothing for it; a reactive node (Dynamic/CrossFade/ForEach/
        // ReactiveBranch) mints its key-built initial subtree here. Through
        // the COEXISTENCE waves the hook is RETAINED as the compat DRAIN for
        // value-boxed children built outside a session (the P1.5.5 shape
        // below); it retires at `p7-3-06a` with the primary closure flip +
        // outside-a-session panic. The post-slot hooks that follow
        // (`register_text_model` … `mount`) are UNCHANGED —
        // they fire for the widget's OWN model at its own insert regardless
        // of where its children were established.
        //
        // P1.5.5 child-migration step: container widgets have inline-
        // boxed children at construction time; drain them into the
        // arena BEFORE storing the parent, so the arena ends up
        // populated post-order (children before parents). Leaf widgets'
        // default `register_children` is a no-op.
        //
        // Hook-removal: `register_children` is now a first-class
        // declarative method read directly here (no longer forwarded
        // through `impl Widget for Box<dyn Widget>`). The call MUST
        // dispatch on the INNER `&mut dyn Widget` (`(*child)`), not on the
        // `Box` — the `impl Widget for Box<dyn Widget>` block still exists
        // for the other methods, so a bare `child.register_children(...)`
        // would bind that impl's no-op DEFAULT and never reach the concrete
        // container (mirrors the `register_text_model` deref below). This
        // stays FIRST (pre-slot): it is the only pre-slot `&mut child` drain
        // and MUST precede `register_text_model` and every post-slot
        // `self.get(id)` read. Wrapping the read in a
        // `widget::register_children` span surfaces it to the openapp-trace
        // event log, matching the `widget::register_text_model` vocabulary.
        let register_children_span = openapp_trace::span_enter!(
            "widget::register_children",
            "type_name" => (*child).type_name(),
        );
        (*child).register_children(self);
        openapp_trace::span_exit!(register_children_span);
        // Lazy realization may expose children that were not yet declared.
        self.refuse_detached_children(child.as_ref());
        // EditorMount::ime registers the owned declaration from mount after
        // insert_inner allocates the node.
        // Card `w5-08`: the accessibility declaration, read ONCE here into the
        // node's capability record (the arena owns the opt-out after insert).
        let ax_decl = child.as_ref().ax_decl();
        let id = self.insert_inner(child);
        // w5-31: a tooltip is declared from `mount` (`MountCtx::tooltip`).
        if ax_decl.hidden {
            self.capabilities.update(id, |c| c.ax_suppressed = true);
        }
        // Card `w5-160`: the declared name and role, folded into the published
        // node by `runtime::node_accessibility`.
        if ax_decl.name.is_some() || ax_decl.role.is_some() || ax_decl.required {
            let (name, role, required) = (ax_decl.name.clone(), ax_decl.role, ax_decl.required);
            self.capabilities.update(id, |c| {
                c.ax_name = name;
                c.ax_role = role;
                c.ax_required = required;
            });
        }
        if let Some(label) = ax_decl.labelled_by {
            self.ax_labelled_by.insert(id, label);
        }
        // `Accessible::publish_id` — the app's id slot. A wrapper whose inner
        // widget (a direct child) already published into the same slot hands
        // over: the slot keeps the inner widget's id.
        if let Some(slot) = ax_decl.publish_id {
            let handed_over = slot.peek().is_some_and(|current| {
                let mut children = Vec::new();
                self.structural_children(id, &mut children);
                children.contains(&current)
            });
            if !handed_over {
                slot.set(Some(id));
                self.capabilities.add_mount_unbind(
                    id,
                    Box::new(move || {
                        if slot.peek() == Some(id) {
                            slot.set(None);
                        }
                    }),
                );
            }
        }
        // Index capability identity, not its potentially changing participation.
        // Search and focus resolution check the live exclusion policy at use.
        if self
            .get(id)
            .is_some_and(|widget| widget.as_findable().is_some())
        {
            self.findable_registry.register(id);
        }
        // One post-ID declaration owns every mounted capability registration.
        if let Some(widget) = self.get(id) {
            let span =
                openapp_trace::span_enter!("widget::mount", "type_name" => widget.type_name());
            if let Some(geometry) = widget.geometry() {
                self.capabilities.register_geometry(id, geometry);
            }
            widget.mount(&crate::MountCtx::new(self, id));
            // w5-14b — a `children` scroll viewport's child translation is the
            // declaration's, composed here (the one door; `Mapping` has no
            // public scroll builder).
            let mut mapping = widget.mapping();
            if let Some(viewport) = self.scroll_viewport_for(id).filter(|v| v.has_children()) {
                mapping = mapping.child_scroll(viewport.child_scroll());
            }
            self.mappings.insert(id, mapping);
            openapp_trace::span_exit!(span);
        }
        // Modal-dialog lifecycle registration step: a widget whose
        // `as_modal_control` returns `Some` (`ModalDialog` / `FormDialog`)
        // records its canonical id into the `modal_ids` sidecar so the
        // per-frame `Runtime::reconcile_modal_dialogs` can mount/unmount it
        // WITHOUT walking the whole tree. Read off the CONCRETE inner widget
        // via `self.get(id)` (mirrors `mount` above — the
        // reader IS forwarded through `impl Widget for Box<dyn Widget>`, so a
        // `Box`-delegating wrapper modal registers too). Fires AFTER
        // `widget_id_sink` so the canonical id is known. Default is a no-op
        // for every non-modal widget. Wrapping the read in a
        // `widget::register_modal` span surfaces it to the trace event log.
        if let Some(widget) = self.get(id) {
            if widget.as_modal_control().is_some() {
                let span = openapp_trace::span_enter!(
                    "widget::register_modal",
                    "type_name" => widget.type_name(),
                );
                self.modal_ids.borrow_mut().push(id);
                openapp_trace::span_exit!(span);
            }
        }
        // In-cell grid-editor lifecycle registration step (GR3, `V02-B1`): a
        // widget whose `as_grid_edit_control` returns `Some` (`SheetView`)
        // records its canonical id into the `grid_edit_ids` sidecar so the
        // per-frame `Runtime::reconcile_grid_editors` can mount/unmount its
        // live cell editor WITHOUT walking the whole tree. Read off the
        // CONCRETE inner widget via `self.get(id)` (the reader IS forwarded
        // through `impl Widget for Box<dyn Widget>`, so a `Box`-delegating
        // wrapper host registers too). Fires AFTER `widget_id_sink` so the
        // canonical id is known. Default is a no-op for every non-grid-host
        // widget. The exact sibling of the `register_modal` step above.
        if let Some(widget) = self.get(id) {
            if widget.as_grid_edit_control().is_some() {
                let span = openapp_trace::span_enter!(
                    "widget::register_grid_edit_host",
                    "type_name" => widget.type_name(),
                );
                self.grid_edit_ids.borrow_mut().push(id);
                openapp_trace::span_exit!(span);
            }
        }
        // reactive-swap-prod-fix (Option A, D4): install the node-owned reactive
        // trigger if this widget is a reactive-swap node AND a per-window
        // `reactive_rebuild_queue` is on the ambient scope stack (pushed by
        // `scope_run` / the two `app.rs` mount sites / the dispatch-rebuild wrap
        // around `node.rebuild`). This is what makes the reactive subtree-swap
        // FIRE on the real production mount path — historically the trigger was
        // installed only by the test-only `finalize(queue)`, so a real app froze
        // on the initial arm (the P0 bug).
        //
        // Discovery uses the already-first-class `as_rebuildable()` reader (NOT a
        // `__` hook), read off the CONCRETE inner widget via `self.get(id)`
        // (mirrors `mount` above — never Box-forwarded). MUST run
        // AFTER the `widget_id_sink` block bound `self_id`: the trigger reads
        // `self_id` lazily, and its registration run pushes `self_id` onto the
        // queue only if it is `Some`. The install is idempotent (the inherent
        // `finalize` drops any prior trigger first), so a node that ALSO gets a
        // later manual `finalize(queue)` in a witness sees a harmless re-install.
        // Outside any scope (a bare-node insert in a unit test) the ambient queue
        // is `None` and this is a no-op.
        if let Some(queue) = crate::reactive_queue::current_reactive_queue() {
            if let Some(widget) = self.get(id) {
                if let Some(node) = widget.as_rebuildable() {
                    let span = openapp_trace::span_enter!(
                        "widget::install_reactive_trigger",
                        "type_name" => widget.type_name(),
                    );
                    node.install_reactive_trigger(queue);
                    openapp_trace::span_exit!(span);
                }
            }
        }
        // P3.7: record `parent_of` entries for every child the parent
        // enumerates via `Widget::children`. The container's
        // `register_children` body has already inserted each child
        // into the arena (via the recursive `insert_dyn` call); at
        // this point the parent's `id` is known + the parent's
        // `children(out)` list returns the post-registration child
        // ids, so we walk the list and stamp each child's parent.
        //
        // Leaf widgets (default `children(out)` no-op) get no entries
        // — `record_parent_links_for` short-circuits on empty.
        self.record_parent_links_for(id);
        (id, WidgetHandle::from_id(id))
    }

    // w6-06b8: sole encoding definition, adjacent to ID minting.
    const DETACHED_BIT: u64 = 1 << 63;

    fn mints_detached_ids(&self) -> bool {
        matches!(self.id_source, IdSource::Detached(_))
    }

    fn is_detached(id: WidgetId) -> bool {
        id.raw().get() & Self::DETACHED_BIT != 0
    }

    fn refuse_detached_ids(&self, widget: &str, ids: impl IntoIterator<Item = WidgetId>) {
        if self.mints_detached_ids() {
            return;
        }
        assert!(!ids.into_iter().any(Self::is_detached),
            "`{widget}` holds children built in a throwaway build arena (outside any live build session), and a live arena cannot mount them. Build the subtree inside the closure that mounts it: the `WidgetApp::new` or `WidgetApp::build` body, a `WidgetApp::with_per_window_body` factory, or a `WidgetApp::with_detached` builder.");
    }

    fn refuse_detached_children(&self, widget: &dyn Widget) {
        if self.mints_detached_ids() {
            return;
        }
        let mut children = Vec::new();
        structural_children(
            self,
            StructuralChildSource::Unmounted(widget),
            &mut children,
        );
        self.refuse_detached_ids(widget.type_name(), children);
    }

    /// Root assignment has only the opaque identity, not the foreign value's type.
    /// It reaches the same refusal implementation before any outgoing tree changes.
    pub(crate) fn refuse_detached_root(&self, root: WidgetId) {
        self.refuse_detached_ids(&format!("root widget {root:?}"), std::iter::once(root));
    }

    /// Bare id-minting + slotmap-insert + reverse-map-bookkeeping step of
    /// [`Self::insert_dyn`] (its ONLY caller —
    /// [`Self::insert`] delegates to `insert_dyn`, so no path reaches
    /// the slotmap without the full wiring sequence around this call).
    fn insert_inner(&mut self, boxed: Box<dyn Widget>) -> WidgetId {
        // The allocator: every WidgetId an app ever sees is minted here
        // (tests/misc_13/widget_id_mint_sites.txt, api-h3 lane P / A35).
        let id = openapp_geo::__runtime::widget_id(self.id_source.mint());
        let slot = self.slots.insert(boxed);
        self.id_to_slot.insert(id, slot);
        // P3.3 D1: allocate the pseudo-state bitmask entry alongside
        // the slot. Default `0` (no bits set); the runtime's
        // transition arms flip bits via [`Self::set_pseudo_state_bit`].
        self.pseudo_state_bits.insert(id, PseudoStateCell::new(0));
        // P3.7: allocate the three-bit dirty struct entry alongside
        // the slot, with all three bits set `true` — a freshly-
        // inserted widget needs its first layout + paint +
        // accessibility-tree publish on the next frame. The runtime
        // clears the bits at end-of-frame after paint completes.
        self.dirty.borrow_mut().insert(id, DirtyBits::new_dirty());
        id
    }

    pub(crate) fn tooltip_text(&self, id: WidgetId) -> Option<crate::MaybeSignal<String>> {
        // An empty text is no tooltip (read without subscribing: target
        // selection is not a paint).
        self.capabilities
            .read(id, |c| c.tooltip.clone())
            .flatten()
            .filter(|text| !text.peek().is_empty())
    }

    /// The node's declared tooltip anchor and part ([`crate::TooltipDecl`]).
    pub(crate) fn tooltip_placement(
        &self,
        id: WidgetId,
    ) -> (
        Option<ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>>,
        Option<crate::InkSurfaceStyle>,
    ) {
        self.capabilities
            .read(id, |c| (c.tooltip_anchor.clone(), c.tooltip_style.clone()))
            .unwrap_or_default()
    }

    /// Remove the widget with the given id.
    ///
    /// Returns the boxed widget if present; subsequent calls return `None`
    /// (the reverse-map drops on first removal, and slotmap's
    /// generational keys make a stale slot lookup safe).
    ///
    /// This removes the ONE node and retires its arena registrations: its
    /// relation edges, its id in its parent's child list, its text-model and
    /// findable registrations, and its pseudo-state, dirty and capability
    /// entries. It does not remove the node's children, and it does not tear
    /// down what the runtime owns around the arena (signal subscriptions, the
    /// layout and accessibility nodes, focus). A mounted app removes widgets
    /// through the runtime — the reactive nodes (`dynamic`, `for_each`) or
    /// [`crate::PaintCtx::queue_drop`] — whose deferred teardown removes the
    /// whole subtree and does both.
    ///
    /// Not an app door: a test-support door (in a release build it is
    /// crate-private).
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a removed identity that is not left severed.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn remove(&mut self, id: WidgetId) -> Option<Box<dyn Widget>> {
        self.remove_node(id)
    }
    #[cfg(not(any(test, feature = "__test-support")))]
    pub(crate) fn remove(&mut self, id: WidgetId) -> Option<Box<dyn Widget>> {
        self.remove_node(id)
    }
    fn remove_node(&mut self, id: WidgetId) -> Option<Box<dyn Widget>> {
        // Card `w7-01b2b` — the parent that DECLARES the node: its lender while
        // it is lent (`parent_of` then names the borrower).
        let declaring_parent = self
            .lifecycle
            .record(id)
            .lent
            .map(|(lender, _)| lender)
            .or_else(|| self.parent_of(id));
        let slot = self.id_to_slot.remove(&id)?;
        match self.state(id) {
            crate::NodeState::Severed => {
                self.transition(id, crate::lifecycle::Transition::Sever);
                self.retire_severed(id, declaring_parent);
                self.slots.remove(slot)
            }
            _ => unreachable!("removed identity must be Severed"),
        }
    }

    /// One retirement of every arena registration, outside registry borrows.
    fn retire_severed(&mut self, id: WidgetId, declaring_parent: Option<WidgetId>) {
        self.mappings.remove(id);
        if let Some(findable_id) = self.findable_registry.findable_id_for(id) {
            self.findable_registry.unregister(findable_id);
        }

        // Card G sidecar hygiene: drop the removed widget's relation
        // edges in BOTH directions (as target and as the referenced
        // label/description/error widget) so no dangling ids linger.
        self.ax_described_by.retain(|t, d| *t != id && *d != id);
        self.ax_error_message.retain(|t, e| *t != id && *e != id);
        // Card `w5-08`: the label edge too (it used to live in the widget and
        // outlived its label).
        self.ax_labelled_by.retain(|t, l| *t != id && *l != id);
        // P4.13: prune the removed child's id from its PARENT
        // container's owned `Vec<WidgetId>` in lockstep with the
        // slotmap drop. The container's private child-id buffer (e.g.
        // `Column.child_ids` / `StubContainer.ids`) is re-emitted
        // verbatim by `Widget::children`; the arena has no other hook
        // to keep it in sync with the slotmap, so without this the two
        // drift apart and a post-remove `children()` readback returns
        // a stale id for the removed sibling.
        //
        // Resolved via the `parent_of` reverse map: a STANDALONE (root)
        // widget has no `parent_of` entry, so this is a strict no-op
        // for direct insert→remove of a root — preserving the
        // single-widget removal idempotency that
        // `seam_d9_l3_widget_arena_on_remove_audit` pins. The
        // `forget_child` override uses an ORDER-PRESERVING retain, so
        // removing the middle sibling B leaves `[A, C]` intact.
        //
        // Hook-removal: `forget_child` is now a first-class
        // removal-lifecycle method read directly off the concrete parent
        // widget stored in the slotmap (a `&mut Box<dyn Widget>`
        // auto-derefs to the inner `dyn Widget`; it is no longer
        // forwarded through `impl Widget for Box<dyn Widget>`). Wrapping
        // the call in a `widget::forget_child` span surfaces the removal
        // read to the openapp-trace event log, matching the
        // `widget::paint` span vocabulary.
        if let Some(parent_id) = declaring_parent {
            if let Some(&parent_slot) = self.id_to_slot.get(&parent_id) {
                if let Some(parent_widget) = self.slots.get_mut(parent_slot) {
                    // Dispatch on the INNER `&mut dyn Widget`
                    // (`&mut **parent_widget`), NOT on the `Box` — the
                    // `impl Widget for Box<dyn Widget>` block still exists
                    // for the other methods, so a bare
                    // `parent_widget.forget_child(id)` would bind to that
                    // impl's DEFAULT (no-op) `forget_child` and never reach
                    // the concrete container override (mirrors how
                    // `register_text_model` is called on `&mut *child`).
                    let parent_dyn: &mut dyn Widget = &mut **parent_widget;
                    let span = openapp_trace::span_enter!(
                        "widget::forget_child",
                        "type_name" => parent_dyn.type_name(),
                    );
                    parent_dyn.forget_child(id);
                    openapp_trace::span_exit!(span);
                }
            }
        }
        // P3.3 D1: drop the pseudo-state bitmask entry alongside the
        // widget so the sidecar map stays bounded. Stale bits from a
        // removed widget would otherwise linger until the next sidecar
        // resize.
        if let Some(state) = self.pseudo_state_bits.remove(&id) {
            state.set(0);
        }
        // P3.7: drop the `parent_of` entry for the removed widget
        // (it's no longer a child of anything).
        self.parent_of.borrow_mut().remove(&id);
        // w6-03 — a parent link left the tree: every memoised visibility below
        // it is stale.
        self.lifecycle.bump();
        // #08: drop the `dirty` sidecar entry alongside the slot so the
        // map stays bounded under sustained insert/remove churn. The
        // earlier "keep one frame past removal for P3.9 damage" rationale
        // was false: `Runtime::compute_damage_set` walks the LIVE
        // `id_to_slot` set for dirty-bit damage (a removed widget is
        // absent, so its sidecar entry is never read), and erases the
        // vacated region from `bounds_prev` instead — gated purely on
        // liveness, NOT on a surviving dirty bit. So the sidecar entry is
        // dead the instant the slot is gone; without this sweep every
        // insert/remove cycle leaks one permanent `(WidgetId, DirtyBits)`
        // entry (`clear_all_dirty_bits` clears VALUES, never ENTRIES).
        self.dirty.borrow_mut().remove(&id);
        // One record owns all registrations. Drop resources outside the map borrow.
        let mut retired = self.capabilities.remove(id);
        // Card `w5-57`: clear every mount-bound handle this node's mount
        // connected, so a re-mount of the same instance binds afresh.
        if let Some(retired) = retired.as_mut() {
            retired.unbind_mounted();
        }
        let retired_text_model = retired.as_ref().and_then(|c| c.ime_model);
        if let Some(view) = retired.as_ref().and_then(|c| c.caret_view.as_ref()) {
            view.retire_geometry();
        }
        drop(retired);
        if let Some(token) = retired_text_model {
            self.text_registry.unregister_any(token);
        }
        {
            let mut registry = self.pseudo_state_paint_dependents.borrow_mut();
            if let Some(dependents) = registry.remove(&id) {
                for dependent in dependents {
                    self.with_dirty_bits(dependent, |bits| bits.mark_paint());
                }
            }
            registry.retain(|_, dependents| {
                dependents.retain(|dependent| *dependent != id);
                !dependents.is_empty()
            });
        }
        // auto-focus-on-mount: if the removed widget was the one that requested
        // initial focus (and the first layout has not yet drained it), clear the
        // slot so the runtime does not focus a dead id. A no-op for the
        // overwhelmingly common case of no pending request / a different id.
        if self.initial_focus_request.get() == Some(id) {
            self.initial_focus_request.set(None);
        }
        // Modal-dialog sidecar hygiene: drop the removed widget's id from the
        // modal-id set atomically with the slotmap drop, so the per-frame
        // reconcile never fetches `as_modal_control` off a vacated slot. A
        // no-op for every non-modal widget.
        self.modal_ids.borrow_mut().retain(|&mid| mid != id);
        // In-cell grid-editor sidecar hygiene: drop the removed widget's id
        // from the grid-edit-host set atomically with the slotmap drop, so the
        // per-frame reconcile never fetches `as_grid_edit_control` off a
        // vacated slot — and a host torn down mid-edit falls off this set,
        // leaving its mounted editor for the reconcile's severance sweep to
        // reclaim (the zombie-family hazard model). No-op for non-host widgets.
        self.grid_edit_ids.borrow_mut().retain(|&gid| gid != id);
        #[cfg(debug_assertions)]
        {
            let mut reported = self.capability_drift_reported.borrow_mut();
            if !reported.is_empty() {
                reported.retain(|&(widget, _)| widget != id);
            }
        }
        // w6-03 — the node leaves the arena: `Severed` (its record, its memo
        // entry go with it).
    }

    /// **Record the placing container's hidden bit for `child`**
    /// (the shadow tree's structural-placement pass is the only caller). A
    /// change repaints the child (its previous ink must be erased, or its
    /// region painted for the first time) and re-publishes `container`'s
    /// accessibility children (the hidden subtree leaves or rejoins them).
    ///
    /// A placement may still name a child severed earlier this tick (the
    /// container's child list is stale until its next rebuild — e.g. a modal
    /// whose prior owner was removed mid-open). A severed node takes no
    /// transition, so the stale entry is skipped rather than reported illegal;
    /// the old hidden-set mirror kept a ghost id for it.
    pub(crate) fn record_hidden(&self, container: WidgetId, child: WidgetId, hidden: bool) {
        use crate::lifecycle::{Outcome, Transition};
        if self.get(child).is_none() {
            return;
        }
        let t = if hidden {
            Transition::Hide { by: container }
        } else {
            Transition::Reveal
        };
        if self.transition(child, t) == Outcome::Changed {
            self.with_dirty_bits(child, |bits| bits.mark_paint());
            self.with_dirty_bits(container, |bits| bits.mark_accessibility());
            // The existing visibility journal reaches the actual AX dirty set,
            // including newly revealed publishers below transparent wrappers.
            self.mappings.structural_visibility_changed(child);
        }
    }

    /// **THE writer of a node's lifecycle record.** Applies `t` through
    /// the transition table ([`crate::NodeState`]'s module docs): `Changed`
    /// when a fact of the record changed (the memo is invalidated), `Unchanged`
    /// when none did. A REFUSED transition (a dropping node placed or rooted
    /// again — the drop wins) is a `lifecycle::refused` trace event; an
    /// ILLEGAL one (anything but `Sever` on a severed node) is a
    /// `debug_assert!` and, in release, a `lifecycle::illegal_transition`
    /// trace event — never a release panic mid-frame. Neither has an effect.
    pub(crate) fn transition(
        &self,
        id: WidgetId,
        t: crate::lifecycle::Transition,
    ) -> crate::lifecycle::Outcome {
        use crate::lifecycle::{Outcome, Transition};
        // Card `w7-01b2b` — "borrower dropped: its loans return first". A
        // node dropped or severed while it (or a node below it) holds a loan:
        // the writer's BACKSTOP returns them, so the lenders' trees stay whole
        // whatever route drops it. The normal route returned them already
        // (`dismiss_popup`), so it meets nothing here.
        if matches!(t, Transition::Drop | Transition::Sever) && self.lifecycle.any_loan() {
            for lent in self.loans_under(id) {
                let _ = self.return_lent_by(lent, LoanReturn::WriterBackstop);
            }
        }
        // A node in removal (`remove` drops its slot before it severs it)
        // still has its record: its facts — a loan above all — meet the table.
        let before = if self.get(id).is_some() {
            Some(self.lifecycle.record(id))
        } else {
            self.lifecycle.records.borrow().get(&id).copied()
        };
        // A lent node's own drop or sever ends its loan first ("Severed
        // while lent: the loan ends first") — the writer's backstop.
        if matches!(t, Transition::Drop | Transition::Sever)
            && before.is_some_and(|r| r.lent.is_some())
        {
            let _ = self.return_lent_by(id, LoanReturn::WriterBackstop);
            return self.transition(id, t);
        }
        match crate::lifecycle::apply(before, t) {
            Ok(after) => {
                self.lifecycle.store(id, after);
                if after.is_none() {
                    self.lifecycle.memo.borrow_mut().remove(&id);
                }
                let lent_before = before.and_then(|r| r.lent);
                let lent_after = after.and_then(|r| r.lent);
                if lent_before != lent_after {
                    self.loan_changed(id, lent_before, lent_after);
                }
                if before == after {
                    Outcome::Unchanged
                } else {
                    self.lifecycle.bump();
                    Outcome::Changed
                }
            }
            Err((outcome, why)) => {
                let state = before.map_or(crate::NodeState::Severed, |r| r.state());
                if outcome == Outcome::Illegal {
                    self.report_illegal(id, t, why);
                } else {
                    openapp_trace::event!(
                        "lifecycle::refused",
                        "widget" => id.raw().get(),
                        "transition" => t.label(),
                        "state" => state.label(),
                    );
                }
                outcome
            }
        }
    }

    /// The illegal-edge report: a `lifecycle::illegal_transition` trace event
    /// (release) and a `debug_assert!` (debug).
    fn report_illegal(&self, id: WidgetId, t: crate::lifecycle::Transition, why: &str) {
        let state = self.state(id);
        openapp_trace::event!(
            "lifecycle::illegal_transition",
            "widget" => id.raw().get(),
            "transition" => t.label(),
            "state" => state.label(),
        );
        debug_assert!(
            false,
            "illegal lifecycle transition {t:?} on {id:?} ({state:?}): {why}"
        );
    }

    /// Keep the borrowers' loan lists and `parent_of` in
    /// step with a lent node's loan fact (the writer's only follow-up).
    fn loan_changed(
        &self,
        id: WidgetId,
        before: Option<(WidgetId, WidgetId)>,
        after: Option<(WidgetId, WidgetId)>,
    ) {
        if let Some((lender, borrower)) = before {
            let mut loans = self.lifecycle.loans.borrow_mut();
            if let Some(list) = loans.get_mut(&borrower) {
                list.retain(|&lent| lent != id);
                if list.is_empty() {
                    loans.shift_remove(&borrower);
                }
            }
            drop(loans);
            // The lender lays its line out again.
            self.with_dirty_bits(lender, |bits| bits.mark_layout());
            self.with_dirty_bits(borrower, |bits| bits.mark_layout());
            if after.is_none() {
                // The node is its lender's again — or, its lender dropping or
                // gone, it goes with it.
                let lender_alive = self.get(lender).is_some()
                    && self.visibility(lender) != crate::Visibility::Dropping;
                if self.get(id).is_none() {
                    // In removal (its own sever): only the loan's bookkeeping
                    // ends.
                } else if lender_alive {
                    self.parent_of.borrow_mut().insert(id, lender);
                } else {
                    self.parent_of.borrow_mut().remove(&id);
                    if !self.lifecycle.record(id).dropping {
                        openapp_trace::event!(
                            "lifecycle::loan_returned_to_a_dropped_lender",
                            "widget" => id.raw().get(),
                            "lender" => lender.raw().get(),
                        );
                        self.enqueue_drop(id);
                    }
                }
            }
        }
        if let Some((lender, borrower)) = after {
            self.lifecycle
                .loans
                .borrow_mut()
                .entry(borrower)
                .or_default()
                .push(id);
            self.parent_of.borrow_mut().insert(id, borrower);
            self.with_dirty_bits(lender, |bits| bits.mark_layout());
            self.with_dirty_bits(borrower, |bits| bits.mark_layout());
        }
        // The node itself moves between root layouts.
        self.with_dirty_bits(id, |bits| bits.mark_layout());
        self.mappings.structural_changed();
        self.lifecycle.bump();
    }

    /// Every node lent to `id` or to a node below it.
    fn loans_under(&self, id: WidgetId) -> Vec<WidgetId> {
        let loans = self.lifecycle.loans.borrow().clone();
        let mut out = Vec::new();
        for (borrower, lent) in loans {
            let mut at = Some(borrower);
            while let Some(node) = at {
                if node == id {
                    out.extend(lent.iter().copied());
                    break;
                }
                at = self.parent_of(node);
            }
        }
        out
    }

    /// **Lend `child` to `borrower`** for the loan's life:
    /// the child is shown, laid out, hit and published under `borrower`
    /// (through [`Self::structural_children`], the one view) and hidden from
    /// its lender, which keeps it in its declared `children()`. The lender is
    /// the child's current parent; a root is not lent. Ends with
    /// [`Self::return_lent`] — every loan under a popup is returned before
    /// the popup drops.
    pub(crate) fn lend(&self, child: WidgetId, borrower: WidgetId) -> crate::lifecycle::Outcome {
        match self.check_loan(child, borrower) {
            Ok(lender) => self.transition(
                child,
                crate::lifecycle::Transition::Lend { lender, borrower },
            ),
            Err(refused) => {
                let why = match refused {
                    crate::LoanRefused::AlreadyLent => crate::lifecycle::LENT_TWICE,
                    crate::LoanRefused::SelfLoan | crate::LoanRefused::OwnSubtree => {
                        crate::lifecycle::LENT_INTO_ITS_OWN_SUBTREE
                    }
                    _ => "an invalid loan (the public door refuses it first)",
                };
                self.report_illegal(
                    child,
                    crate::lifecycle::Transition::Lend {
                        lender: child,
                        borrower,
                    },
                    why,
                );
                crate::lifecycle::Outcome::Illegal
            }
        }
    }

    /// The loan `child → borrower` checked, with its
    /// lender (the child's current parent) or why it is refused. The walk up
    /// from the borrower reads `parent_of` as it is NOW, so it follows the
    /// live loans (a cycle across two loans is caught too).
    pub(crate) fn check_loan(
        &self,
        child: WidgetId,
        borrower: WidgetId,
    ) -> Result<WidgetId, crate::LoanRefused> {
        use crate::LoanRefused;
        if self.get(child).is_none() {
            return Err(LoanRefused::Absent);
        }
        if borrower == child {
            return Err(LoanRefused::SelfLoan);
        }
        if self.lifecycle.record(child).lent.is_some() {
            return Err(LoanRefused::AlreadyLent);
        }
        let Some(lender) = self.parent_of(child) else {
            return Err(LoanRefused::Root);
        };
        if borrower == lender {
            return Err(LoanRefused::ToItsLender);
        }
        let mut at = self.parent_of(borrower);
        while let Some(node) = at {
            if node == child {
                return Err(LoanRefused::OwnSubtree);
            }
            at = self.parent_of(node);
        }
        Ok(lender)
    }

    /// End `child`'s loan: it is its lender's again (or,
    /// its lender dropping or gone, it drops with it). `by` names the route
    /// on the `lifecycle::loan_returned` event: the popup funnel's normal
    /// return, or the writer's backstop.
    fn return_lent_by(&self, child: WidgetId, by: LoanReturn) -> crate::lifecycle::Outcome {
        // Silent while the runtime itself is dropped (the whole arena goes).
        if !self.lifecycle.tearing_down.get() {
            openapp_trace::event!(
                "lifecycle::loan_returned",
                "widget" => child.raw().get(),
                "by" => by.label(),
            );
        }
        self.transition(child, crate::lifecycle::Transition::Return)
    }

    #[cfg(test)]
    pub(crate) fn return_lent(&self, child: WidgetId) -> crate::lifecycle::Outcome {
        self.transition(child, crate::lifecycle::Transition::Return)
    }

    /// Return every loan held by `id` or a node below it
    /// (the popup funnel's one return, before the popup's drop).
    pub(crate) fn return_loans_under(&self, id: WidgetId) {
        if !self.lifecycle.any_loan() {
            return;
        }
        for lent in self.loans_under(id) {
            let _ = self.return_lent_by(lent, LoanReturn::Dismiss);
        }
    }

    /// **THE structural view of `id`'s children**: its
    /// declared [`Widget::children`] minus the ids lent away, plus the ids
    /// lent TO it, in loan order. Every structure walker — layout, placement,
    /// paint, hit testing, the tab ring, AX, teardown — reads this, never
    /// `Widget::children` directly. Without a loan it is exactly the
    /// declaration.
    pub fn structural_children(&self, id: WidgetId, out: &mut Vec<WidgetId>) {
        structural_children(self, StructuralChildSource::Resident(id), out);
    }

    /// **The children that GO WITH `id`**: its declared
    /// children minus the ids lent away — the view WITHOUT the ids lent to
    /// it. A teardown (what drops with a node, whom its drop takes focus
    /// from) reads this: a borrower's loans do not die with it, they return
    /// (the writer's backstop at its drop). Every other walker reads
    /// [`Self::structural_children`].
    pub fn owned_children(&self, id: WidgetId, out: &mut Vec<WidgetId>) {
        let start = out.len();
        self.structural_children(id, out);
        if let Some(lent) = self.lifecycle.loans.borrow().get(&id) {
            let mut index = 0usize;
            out.retain(|child| {
                index += 1;
                index <= start || !lent.contains(child)
            });
        }
    }

    /// **Queue `id`'s removal**: the ONE producer of `Dropping`.
    /// `Runtime::remove_widget` and `PaintCtx::queue_drop` route through it;
    /// the runtime drains the roots at the top of the next tick
    /// ([`Self::take_dropping`]).
    pub(crate) fn enqueue_drop(&self, id: WidgetId) {
        let _ = self.transition(id, crate::lifecycle::Transition::Drop);
        self.lifecycle.dropping_roots.borrow_mut().push(id);
        self.bump_drop_epoch();
    }

    /// **The drain**: the pending drop roots, in queue order, emptied.
    /// Their teardown severs them.
    pub(crate) fn take_dropping(&self) -> Vec<WidgetId> {
        let roots = std::mem::take(&mut *self.lifecycle.dropping_roots.borrow_mut());
        if !roots.is_empty() {
            self.bump_drop_epoch();
        }
        roots
    }

    fn bump_drop_epoch(&self) {
        let epoch = &self.lifecycle.drop_epoch;
        epoch.set(epoch.get().wrapping_add(1));
    }

    /// **The pending-drop epoch**: changes whenever the pending-drop
    /// set does. [`crate::WidgetBounds::observe_drop_epoch`] turns a change into
    /// a geometry-generation bump.
    pub(crate) fn drop_epoch(&self) -> u64 {
        self.lifecycle.drop_epoch.get()
    }

    /// **Whether any node's drop is pending** (the steady state is
    /// `false`).
    pub(crate) fn has_pending_drops(&self) -> bool {
        self.lifecycle.any_dropping()
    }

    /// **Whether `id` is inside a subtree whose drop is pending.**
    /// Steady state (no pending drop) answers `false` without a walk.
    pub(crate) fn in_dropping_subtree(&self, id: WidgetId) -> bool {
        self.lifecycle.any_dropping() && self.visibility(id) == crate::Visibility::Dropping
    }

    /// **The ordinary child walk's skip test** (the hit test is its
    /// caller): an overlay root — active or not — is
    /// reached from the overlay pass, never as somebody's child; a node not
    /// shown (placed hidden, inside an inactive presenter, pending drop)
    /// takes no part. Steady state (no record) answers `false` without a
    /// lookup.
    pub(crate) fn skipped_by_child_walk(&self, id: WidgetId) -> bool {
        self.lifecycle.any_record()
            && (matches!(self.state(id), crate::NodeState::Overlay { .. })
                || self.visibility(id) != crate::Visibility::Shown)
    }

    /// **A node's lifecycle state** (its own record; a node not in the
    /// arena is `Severed`). See [`crate::NodeState`].
    pub fn state(&self, id: WidgetId) -> crate::NodeState {
        if self.get(id).is_none() {
            return crate::NodeState::Severed;
        }
        self.lifecycle.record(id).state()
    }

    /// **The ONE question every consumer asks**: is `id` shown, inside
    /// a hidden subtree (a hidden placement or an inactive presenter, up to
    /// the nearest active root), or inside a pending drop (anywhere on its
    /// parent chain)? Memoised per node and generation — at most one ancestry
    /// resolution per node until a transition or a parent-link change.
    pub fn visibility(&self, id: WidgetId) -> crate::Visibility {
        use crate::Visibility;
        if !self.lifecycle.any_record() {
            return Visibility::Shown;
        }
        let generation = self.lifecycle.generation.get();
        if let Some((g, v)) = self.lifecycle.memo.borrow().get(&id).copied()
            && g == generation
        {
            return v;
        }
        self.lifecycle
            .resolutions
            .set(self.lifecycle.resolutions.get() + 1);
        let visibility = {
            let records = self.lifecycle.records.borrow();
            let mut hidden = false;
            let mut under_root = false;
            let mut dropping = false;
            let mut current = Some(id);
            let mut hops = 0usize;
            while let Some(node) = current {
                if let Some(r) = records.get(&node) {
                    if r.dropping {
                        dropping = true;
                        break;
                    }
                    if !under_root {
                        match r.root {
                            Some((_, true)) => under_root = true,
                            Some((_, false)) => hidden = true,
                            // A loan follows the borrower’s placement. Retain the lender’s
                            // hidden fact so it takes effect again when the child returns.
                            None => {
                                hidden |= r
                                    .hidden_by
                                    .is_some_and(|by| r.lent.is_none_or(|(lender, _)| lender != by))
                            }
                        }
                    }
                }
                hops += 1;
                if hops > self.id_to_slot.len() + 1 {
                    // A malformed parent cycle: stop, as every other ancestry walk does.
                    break;
                }
                current = self.parent_of(node);
            }
            if dropping {
                Visibility::Dropping
            } else if hidden {
                Visibility::HiddenSubtree
            } else {
                Visibility::Shown
            }
        };
        self.lifecycle
            .memo
            .borrow_mut()
            .insert(id, (generation, visibility));
        visibility
    }

    /// **The nodes currently mounted as roots**, with their kind and
    /// `active` fact (the owner-set funnel diffs its owner sets against this).
    pub(crate) fn lifecycle_roots(&self) -> Vec<(WidgetId, crate::OverlayKind, bool)> {
        self.lifecycle
            .records
            .borrow()
            .iter()
            .filter_map(|(id, r)| r.root.map(|(kind, active)| (*id, kind, active)))
            .collect()
    }

    /// Ancestry resolutions performed by [`Self::visibility`] so far (memo
    /// misses) — the visibility perf witness's count.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn visibility_resolutions_for_test(&self) -> u64 {
        self.lifecycle.resolutions.get()
    }

    // Consumers read visibility; per-frame Mapping visibility is geometry.
    pub(crate) fn subtree_visible(&self, id: WidgetId) -> bool {
        if self.get(id).is_none() || self.visibility(id) != crate::Visibility::Shown {
            return false;
        }
        let stamp = (
            self.lifecycle.generation.get(),
            self.mappings.visibility_revision(),
        );
        let mut memo = self.mapping_visibility.borrow_mut();
        if memo.stamp != Some(stamp) {
            memo.entries.clear();
            memo.stamp = Some(stamp);
        }
        memo.path.clear();
        let mut current = Some(id);
        let mut distance = loop {
            let Some(node) = current else {
                break Some(0usize);
            };
            if let Some(answer) = memo.entries.get(&node).copied() {
                if answer.is_some_and(|tail| {
                    memo.path.len().saturating_add(tail) > self.id_to_slot.len()
                }) {
                    // Do not cache a hop-limit failure as hidden: a suffix can
                    // still be visible when queried with a shorter prefix.
                    return false;
                }
                break answer;
            }
            #[cfg(test)]
            self.mapping_ancestry_steps
                .set(self.mapping_ancestry_steps.get() + 1);
            if !self.mappings.published_visible(node) {
                memo.entries.insert(node, None);
                break None;
            }
            if matches!(self.state(node), crate::NodeState::Overlay { .. }) {
                memo.entries.insert(node, Some(0));
                break Some(0);
            }
            memo.path.push(node);
            if memo.path.len() > self.id_to_slot.len() {
                return false;
            }
            current = self.parent_of(node);
        };
        let visible = distance.is_some();
        for index in (0..memo.path.len()).rev() {
            distance = distance.map(|hops| hops + 1);
            let node = memo.path[index];
            memo.entries.insert(node, distance);
        }
        visible
    }

    /// **Modal-dialog lifecycle — snapshot the registered modal ids.**
    ///
    /// Returns a copy of the small `modal_ids` sidecar (typically 0-2 ids) so
    /// [`crate::Runtime::reconcile_modal_dialogs`] can iterate it after
    /// releasing the arena borrow (each mount/unmount transition re-borrows
    /// the arena to read `as_modal_control`). `#[doc(hidden)] pub(crate)` —
    /// __runtime-internal wiring.
    pub(crate) fn modal_ids(&self) -> Vec<WidgetId> {
        self.modal_ids.borrow().clone()
    }

    /// **In-cell grid-editor lifecycle — snapshot the registered grid-edit
    /// host ids (GR3, `V02-B1`).**
    ///
    /// The exact sibling of [`Self::modal_ids`]: returns a copy of the small
    /// `grid_edit_ids` sidecar (typically 0-1 ids) so
    /// [`crate::Runtime::reconcile_grid_editors`] can iterate it after
    /// releasing the arena borrow (each mount/unmount transition re-borrows the
    /// arena to read `as_grid_edit_control` + insert the editor). `pub(crate)`
    /// — __runtime-internal wiring.
    pub(crate) fn grid_edit_ids(&self) -> Vec<WidgetId> {
        self.grid_edit_ids.borrow().clone()
    }

    /// **Temporarily MOVE the `Box<dyn Widget>` out of `id`'s
    /// slot, leaving the slot (and `id_to_slot` / `parent_of` / sidecars) intact.**
    ///
    /// This is the borrow-resolution primitive for the Step-5 reactive-rebuild
    /// dispatch ([`crate::Runtime::dispatch_rebuild`]). A reactive node's
    /// [`crate::reactive::Rebuildable::rebuild`] is `fn rebuild(&self, ctx: &mut
    /// RebuildCtx)` — it needs `&self` (the node) AND a `&mut Runtime` (inside the
    /// ctx, to `insert_dyn`/`remove_widget`). Holding a `&dyn Rebuildable` from a
    /// LIVE arena slot while also handing out `&mut Runtime` (⊇ `&mut self.arena`)
    /// is an aliasing violation. Moving the `Box` to a caller-owned LOCAL severs
    /// the alias: the node reference borrows the local, the ctx borrows the
    /// runtime, and the two are disjoint.
    ///
    /// Unlike `Self::remove`, this runs **no teardown** — no `forget_child`
    /// prune, no `parent_of`/pseudo-state/drop-target sweep, no slot deletion. The
    /// slot is filled with a lightweight placeholder ([`DetachPlaceholder`]) so:
    ///   - [`Self::len`] is UNCHANGED (the slot still counts);
    ///   - `id` stays resident — `get(id)` returns the placeholder (whose
    ///     `children()` is empty) for the rebuild's duration; the caller MUST
    ///     [`Self::reattach_after_rebuild`] the real `Box` back when `rebuild`
    ///     returns;
    ///   - `parent_of` / `id_to_slot` are untouched, so the rebuild can re-stamp
    ///     the new child's parent link via [`Self::record_parent_link`]
    ///     (`child → id`) WITHOUT reading the placeholder's (empty) `children()`.
    ///
    /// Returns `None` if `id` is not resident (a stale id / already removed). The
    /// detach is balanced by exactly one [`Self::reattach_after_rebuild`].
    ///
    /// `pub(crate)` — the reactive-rebuild drain is the sole caller.
    pub(crate) fn detach_for_rebuild(&mut self, id: WidgetId) -> Option<Box<dyn Widget>> {
        let slot = *self.id_to_slot.get(&id)?;
        let stored = self.slots.get_mut(slot)?;
        let real = std::mem::replace(stored, Box::new(DetachPlaceholder));
        Some(real)
    }

    /// **Restore the real `Box<dyn Widget>` into `id`'s slot**
    /// after [`Self::detach_for_rebuild`], dropping the placeholder. Balances the
    /// detach exactly once. No-op if `id`'s slot is gone (it never should be — the
    /// detach preserved it — but a defensive `None`-guard avoids a panic if a
    /// rebuild somehow tore down its own slot).
    ///
    /// `pub(crate)` — the reactive-rebuild drain is the sole caller.
    pub(crate) fn reattach_after_rebuild(&mut self, id: WidgetId, node: Box<dyn Widget>) {
        if let Some(&slot) = self.id_to_slot.get(&id) {
            if let Some(stored) = self.slots.get_mut(slot) {
                *stored = node;
            }
        }
    }

    /// Access a widget trait object by id. Returns `None` if removed or
    /// never present.
    pub fn get(&self, id: WidgetId) -> Option<&dyn Widget> {
        let slot = self.id_to_slot.get(&id)?;
        self.slots.get(*slot).map(|b| b.as_ref())
    }

    /// **Mutable counterpart of [`Self::get`].**
    ///
    /// Returns a `&mut dyn Widget` for `id`, or `None` if removed / never
    /// present. Consumers include runtime geometry binding and `Runtime::find_bar_mut`, which resolves
    /// the arena-mounted find-bar body (`Popup<FindBarBody>`) and downcasts
    /// it to `&mut dyn FindBarOverlay` via the
    /// [`WidgetInternals::as_find_bar_overlay_mut`] hook. Mirrors `get`'s slot lookup
    /// exactly.
    ///
    /// `pub(crate)`, NOT `pub`: runtime geometry binding, find-bar access and
    /// signal-popup host retargeting are in-crate consumers — a
    /// mutable-widget accessor must not be part of the public surface (the
    /// arena exposes no `&mut dyn Widget` path to downstream/user crates,
    /// even under `__test-support`, which the trybuild fixture inherits via feature
    /// unification). Geometry binding uses this internally once per mounted identity.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn get_mut(&mut self, id: WidgetId) -> Option<&mut dyn Widget> {
        let slot = *self.id_to_slot.get(&id)?;
        self.slots.get_mut(slot).map(|b| b.as_mut())
    }

    /// **The label-association edge**: `label` visually labels
    /// `target` (the web's `<label for=…>`; e.g. the `Text("Email:")` a
    /// `labeled(..)` row or a `FormDialog` field renders above its control).
    /// Stored in the arena's `labelled_by` sidecar for ANY widget type,
    /// pruned both ways by `Self::remove`.
    ///
    /// The publish path translates it into an AccessKit `labelled_by` NODE
    /// RELATION (not a copied string), so a reactive label rename or a locale
    /// flip renames the control with zero sync code. Emission is gated on the
    /// label actually publishing a node. Name priority: explicit
    /// `.accessibility_label` > this relation > the widget's own fallback
    /// tiers (placeholder / content). A missing `target` is a silent no-op
    /// (an associator racing an unmount).
    pub fn set_accessibility_labelled_by(&mut self, target: WidgetId, label: WidgetId) {
        if self.id_to_slot.contains_key(&target) {
            self.ax_labelled_by.insert(target, label);
        }
    }

    /// The widget that labels `target`, if any (see
    /// [`Self::set_accessibility_labelled_by`]).
    pub fn accessibility_labelled_by_of(&self, target: WidgetId) -> Option<WidgetId> {
        self.ax_labelled_by.get(&target).copied()
    }

    /// **The label edge a published node carries**: its own,
    /// else the edge of the nearest ancestor WRAPPER that publishes no node
    /// of its own. `labeled("Font", font_picker(..))` labels the FontPicker,
    /// but the node AT reaches is its inner combobox (the wrapper publishes
    /// nothing once mounted), so the label must pass through the transparent
    /// wrapper to it. The walk stops at the first ancestor that publishes a
    /// node: a named group keeps its own label and does not rename its
    /// children.
    pub fn resolved_labelled_by(&self, id: WidgetId) -> Option<WidgetId> {
        if let Some(label) = self.accessibility_labelled_by_of(id) {
            return Some(label);
        }
        let mut cursor = self.parent_of(id);
        while let Some(ancestor) = cursor {
            let publishes = !self.is_ax_suppressed(ancestor)
                && self
                    .get(ancestor)
                    .is_some_and(|w| w.accessibility().is_some());
            if publishes {
                return None;
            }
            if let Some(label) = self.accessibility_labelled_by_of(ancestor) {
                return Some(label);
            }
            cursor = self.parent_of(ancestor);
        }
        None
    }

    /// Re-publish the actual relation users when a label/description/error
    /// enters or leaves the AX tree. Scan the existing sparse declaration maps;
    /// there is no second reverse index to keep in sync with mount/removal.
    pub(crate) fn accessibility_relation_dependents(
        &self,
        changed: &std::collections::HashSet<WidgetId>,
    ) -> std::collections::HashSet<WidgetId> {
        let mut dependents = std::collections::HashSet::new();
        for (&owner, &label) in &self.ax_labelled_by {
            if !changed.contains(&label) {
                continue;
            }
            // A label on a transparent wrapper reaches its publishing children.
            // Use the authoritative resolver so explicit descendant labels and
            // publishing group boundaries retain their existing precedence.
            let mut stack = vec![owner];
            let mut visited = std::collections::HashSet::new();
            while let Some(id) = stack.pop() {
                if !visited.insert(id) {
                    continue;
                }
                if self.resolved_labelled_by(id) == Some(label) {
                    dependents.insert(id);
                }
                self.structural_children(id, &mut stack);
            }
        }
        for (&owner, target) in self.ax_described_by.iter().chain(&self.ax_error_message) {
            if changed.contains(target) {
                dependents.insert(owner);
            }
        }
        dependents
    }

    /// Whether `id` is opted out of the accessibility tree (its
    /// `AxDecl::hidden`, read once at insert; see `crate::Accessible`).
    pub fn is_ax_suppressed(&self, id: WidgetId) -> bool {
        self.capabilities
            .read(id, |c| c.ax_suppressed)
            .unwrap_or(false)
    }

    /// The node's DECLARED accessible name
    /// `Accessible::accessibility_label`, read once at insert), or `None`.
    /// The publish read folds it into the node — it wins over the name the
    /// widget publishes itself.
    pub fn declared_ax_name(&self, id: WidgetId) -> Option<crate::MaybeSignal<String>> {
        self.capabilities.read(id, |c| c.ax_name.clone()).flatten()
    }

    /// **A wrapper hands its declaration to its child**: merge
    /// `decl` (hidden, a name, a role — `AxDecl::declare_onto`'s rule) into the
    /// arena record of `id`, a child that was already inserted when the wrapper
    /// is (arena-resident at construction under the ambient build context).
    /// The one door for a wrapper whose node is its child's
    /// (`FontPicker` → its `Combobox`) when the child is no longer pending; a
    /// pending child takes the declaration through `AxDecl::declare_onto`
    /// before insert.
    pub fn declare_ax(&mut self, id: WidgetId, decl: &crate::AxDecl) {
        let (hidden, name, role, required) =
            (decl.hidden, decl.name.clone(), decl.role, decl.required);
        self.capabilities.update(id, |c| {
            c.ax_suppressed |= hidden;
            c.ax_required |= required;
            if name.is_some() {
                c.ax_name = name;
            }
            if role.is_some() {
                c.ax_role = role;
            }
        });
        self.with_dirty_bits(id, |bits| bits.mark_accessibility());
    }

    /// The node's DECLARED role
    /// `Accessible::accessibility_role`, read once at insert), or `None`.
    pub fn declared_ax_role(&self, id: WidgetId) -> Option<openapp_a11y::AxRole> {
        self.capabilities.read(id, |c| c.ax_role).flatten()
    }

    /// The required declaration folded by the one published-node read.
    pub fn declared_ax_required(&self, id: WidgetId) -> bool {
        self.capabilities
            .read(id, |c| c.ax_required)
            .unwrap_or(false)
    }

    /// **The one write door for an opt-out that changes after insert.** A
    /// declared `.accessibility_hidden()` is read at insert. A node
    /// whose opt-out is decided later (a state-dependent presentation) writes it
    /// here, from the place it decides it. The next publish skips the node and
    /// evicts what it published, so it vanishes from the AT tree that frame.
    /// A missing `id` is a silent no-op.
    pub fn set_ax_suppressed(&mut self, id: WidgetId, suppressed: bool) {
        if self.id_to_slot.contains_key(&id) {
            self.capabilities
                .update(id, |c| c.ax_suppressed = suppressed);
        }
    }

    /// Wire a DESCRIPTION edge (`described_by`
    /// sidecar; see the field docs). Missing `target` is a silent no-op.
    // AP#11-DEFERRED: WIDGETS.md-documented described-by a11y relation; first in-tree consumer is the FormDialog field-description wiring (v0.2 candidate).
    pub fn set_accessibility_described_by(&mut self, target: WidgetId, description: WidgetId) {
        if self.id_to_slot.contains_key(&target) {
            self.ax_described_by.insert(target, description);
        }
    }

    /// Wire an ERROR-MESSAGE edge
    /// (`error_message` sidecar; see the field docs).
    pub fn set_accessibility_error_message(&mut self, target: WidgetId, error: WidgetId) {
        if self.id_to_slot.contains_key(&target) {
            self.ax_error_message.insert(target, error);
        }
    }

    // Retire the same native error relationship when its query becomes valid.
    pub(crate) fn clear_accessibility_error_message(&mut self, target: WidgetId) {
        self.ax_error_message.remove(&target);
    }

    /// Bind existing form semantics to the presentation's one invalid projection.
    /// The binding is removed with the node's mounted capability record.
    pub fn set_accessibility_validation(
        &self,
        target: WidgetId,
        invalid: openapp_signals::ReadSignal<bool>,
    ) {
        if self.get(target).is_some() {
            self.capabilities
                .update(target, |c| c.validation_invalid = Some(invalid));
        }
    }
    #[doc(hidden)]
    pub fn accessibility_invalid_of(&self, target: WidgetId) -> Option<bool> {
        self.capabilities
            .read(target, |c| c.validation_invalid.clone())
            .flatten()
            .map(|s| s.get())
    }
    /// Description / error sidecar reads (the publish resolvers consume these).
    #[doc(hidden)]
    pub fn accessibility_described_by_of(&self, target: WidgetId) -> Option<WidgetId> {
        self.ax_described_by.get(&target).copied()
    }

    #[doc(hidden)]
    pub fn accessibility_error_message_of(&self, target: WidgetId) -> Option<WidgetId> {
        self.ax_error_message.get(&target).copied()
    }

    /// Number of live widgets in the arena.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the arena is empty.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    // P4.15.14-a — `stamp_last_layout_frame` / `last_layout_frame_for`
    // (the SA32 pre-measure `last_layout_frame` contract storage) were
    // DELETED with the old per-container driver + its debug-assert
    // enforcement. The invariant successor is the tree-completeness
    // invariant (P4.15.16).

    /// Snapshot the pseudo-state bits for `widget_id`.
    ///
    /// Returns the current `u8` bitmask combining
    /// [`pseudo::HOVER`] / [`pseudo::ACTIVE`] / [`pseudo::FOCUS`] /
    /// [`pseudo::DISABLED`] / [`pseudo::PRESSED`]. Returns `0` if the
    /// widget has no recorded bits (default state — either freshly
    /// inserted with no transitions yet, or the widget was removed).
    ///
    /// Framework-internal: a widget reads its state DECODED,
    /// `crate::PseudoStateRead::read_arena(arena, id)`, and composes the
    /// resolver's states with `.states()`. Public only in the
    /// `__runtime-internal` world, and hidden there: openapp-widgets turns
    /// that world on in every build.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    pub fn pseudo_state_bits(&self, id: WidgetId) -> PseudoBits {
        self.read_pseudo_bits(id)
    }
    #[cfg(not(any(test, feature = "__test-support", feature = "__runtime-internal")))]
    pub(crate) fn pseudo_state_bits(&self, id: WidgetId) -> PseudoBits {
        self.read_pseudo_bits(id)
    }
    fn read_pseudo_bits(&self, id: WidgetId) -> PseudoBits {
        self.pseudo_state_bits
            .get(&id)
            .map(|c| c.get())
            .unwrap_or(0)
    }

    /// Read-only runtime state for consumers whose layout depends on style states.
    /// Requested at mount; repeated requests share the same signal. Promotion is
    /// lazy and replaces plain storage rather than creating a mirrored state.
    /// Framework-internal like [`Self::pseudo_state_bits`].
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    pub fn pseudo_state_source(&self, id: WidgetId) -> Option<ReadSignal<PseudoBits>> {
        self.pseudo_bits_source(id)
    }
    #[cfg(not(any(test, feature = "__test-support", feature = "__runtime-internal")))]
    pub(crate) fn pseudo_state_source(&self, id: WidgetId) -> Option<ReadSignal<PseudoBits>> {
        self.pseudo_bits_source(id)
    }
    fn pseudo_bits_source(&self, id: WidgetId) -> Option<ReadSignal<PseudoBits>> {
        self.pseudo_state_bits.get(&id).map(PseudoStateCell::source)
    }

    /// **Geometry-gate epoch.** The monotonic pseudo-state transition
    /// counter (see the `pseudo_epoch` field). Geometry preparation reads it to
    /// decide whether a hover / active flip since the last walk requires
    /// re-preparing interaction geometry.
    pub(crate) fn pseudo_epoch(&self) -> u64 {
        self.pseudo_epoch.get()
    }

    /// Set or clear `bit` on `widget_id`. Returns `true` if
    /// the bit value actually changed (the **dedup gate** the runtime's
    /// 5 transition arms use to decide whether to fire
    /// [`crate::Runtime::mark_paint_dirty`]).
    ///
    /// Returns `false` when:
    /// - The widget has no sidecar entry (removed or never inserted).
    /// - The bit was already in the requested state (idempotent re-set
    ///   is a no-op).
    ///
    /// `pub(crate)` — the runtime owns mutation; widget bodies read
    /// only (via [`Self::pseudo_state_bits`]). The runtime owns
    /// transition detection, so no
    /// widget code should flip these bits.
    pub(crate) fn set_pseudo_state_bit(&self, id: WidgetId, bit: PseudoBits, on: bool) -> bool {
        let Some(cell) = self.pseudo_state_bits.get(&id) else {
            return false;
        };
        let old = cell.get();
        let new = if on { old | bit } else { old & !bit };
        if old == new {
            return false;
        }
        cell.set(new);
        // D1 — a real pseudo transition invalidates prepared geometry that
        // reads the bits. Bump the epoch the geometry gate consults (the
        // signals invalidation clock does not see arena-local pseudo writes).
        self.pseudo_epoch
            .set(self.pseudo_epoch.get().wrapping_add(1));
        if let Some(dependents) = self.pseudo_state_paint_dependents.borrow().get(&id) {
            for dependent in dependents {
                self.with_dirty_bits(*dependent, |bits| bits.mark_paint());
            }
        }
        true
    }

    /// A declared paint input in a fresh, empty fixture arena.
    ///
    /// The returned opaque view exposes no mutable or owned arena access, so
    /// it cannot seed state into an existing runtime or accept mounted nodes.
    /// Real interaction must use the receiving runtime's production input.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn for_detached_paint(
        id: WidgetId,
        bits: PseudoBits,
    ) -> impl std::ops::Deref<Target = WidgetArena> {
        struct Input(WidgetArena);
        impl std::ops::Deref for Input {
            type Target = WidgetArena;
            fn deref(&self) -> &WidgetArena {
                &self.0
            }
        }
        let mut arena = Self::new();
        arena
            .pseudo_state_bits
            .insert(id, PseudoStateCell::new(bits));
        // A fresh input's state fingerprint invalidates geometry between
        // distinct declared states; it is not a live transition counter.
        arena.pseudo_epoch.set(u64::from(bits));
        Input(arena)
    }

    /// Own and register an isolated component before freezing its paint input.
    /// No existing arena can be supplied or returned through this adapter.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn for_detached_widget_paint(
        widget: Box<dyn Widget>,
        state: impl Into<DetachedPaintState>,
    ) -> (impl std::ops::Deref<Target = WidgetArena>, WidgetId) {
        struct Input(WidgetArena);
        impl std::ops::Deref for Input {
            type Target = WidgetArena;
            fn deref(&self) -> &WidgetArena {
                &self.0
            }
        }
        // Hold the receiving cell while the funnel runs: nested adoption takes
        // the normal pending-value path, then realizes in this same arena.
        let cell = Rc::new(RefCell::new(Self::new()));
        let (root, _) = crate::build_arena::with_build_arena_scope(&cell, || {
            cell.borrow_mut().insert_dyn(widget)
        });
        let arena = match Rc::try_unwrap(cell) {
            Ok(cell) => cell.into_inner(),
            Err(_) => panic!("isolated paint fixture retained a mutable build arena; the paint input must be frozen"),
        };
        let (id, bits) = match state.into() {
            DetachedPaintState::Root(bits) => (root, bits),
            DetachedPaintState::OnlyChild(bits) => {
                let mut children = Vec::new();
                arena.structural_children(root, &mut children);
                assert_eq!(
                    children.len(),
                    1,
                    "detached content input requires exactly one registered child"
                );
                (children[0], bits)
            }
        };
        assert!(
            arena.get(id).is_some(),
            "declared detached target must be registered"
        );
        arena.set_pseudo_state_bit(id, bits, true);
        arena.pseudo_epoch.set(u64::from(bits));
        (Input(arena), id)
    }

    /// Number of widgets with a pseudo-state sidecar entry.
    ///
    /// Test-support accessor used to check that the sidecar
    /// size matches slot count — no leaks across insert/remove
    /// churn). `#[doc(hidden)] pub` mirrors the existing `text_registry()`
    /// / `findable_registry()` accessor discipline so the
    /// cross-crate boundary test in
    /// `crates/openapp-widget/tests/seam_pseudo_state_*.rs` can
    /// observe sidecar size without exposing the `Cell<u8>` storage
    /// shape.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn pseudo_state_sidecar_len(&self) -> usize {
        self.pseudo_state_bits.len()
    }

    /// Snapshot the [`DirtyBits`] for `widget_id`.
    ///
    /// Returns `Some(DirtyBits)` (a clone — independent `Cell`s from
    /// the sidecar entry) for live widgets. Returns `None` for
    /// widgets that were never inserted. Removed widgets still return
    /// `Some(...)` because `Self::remove` intentionally leaves the
    /// dirty entry intact for one frame past removal (per the
    /// damage-rect lifecycle — see [`Self::dirty`] rustdoc).
    ///
    /// Test code uses this to assert on the post-write dirty state
    /// without holding a borrow into the sidecar's `RefCell`. The
    /// returned clone is independent: mutating it does NOT affect the
    /// live entry.
    pub fn dirty_bits_for(&self, id: WidgetId) -> Option<DirtyBits> {
        self.dirty.borrow().get(&id).cloned()
    }

    /// **Flameflood fix — per-window dirty predicate.**
    ///
    /// Returns `true` iff ANY widget in this arena currently has its
    /// `paint_dirty` or `layout_dirty` bit set — i.e. this window owes a
    /// frame because of its OWN reactive state. Reads the same `paint_dirty`
    /// / `layout_dirty` bits the post-write propagation
    /// (`Runtime::apply_pending_signal_dirty`) flips and the end-of-frame
    /// `clear_all_dirty_bits` hook clears.
    ///
    /// Used by [`crate::Runtime::needs_redraw`] →
    /// [`crate::WidgetApp::window_needs_redraw`](openapp_platform::App::window_needs_redraw) to window-scope the
    /// platform's `NextWake::Soon` redraw fan-out: a window whose arena is
    /// clean is NOT woken by another window's reactive `Signal::set`.
    ///
    /// `accessibility_dirty` is intentionally NOT consulted: an a11y-only
    /// dirty does not owe a visual frame, and its republish runs inside the
    /// next genuine tick — it must not by itself force a paint frame.
    pub fn has_dirty_widgets(&self) -> bool {
        self.dirty
            .borrow()
            .iter()
            // Retiring nodes cannot receive another paint. The removal's
            // vacated damage and surviving parent's dirty bits own that frame;
            // an orphan Popup's old bit must not outlive its close intent.
            .any(|(id, bits)| {
                !self.in_dropping_subtree(*id) && (bits.paint_dirty() || bits.layout_dirty())
            })
    }

    /// Run `f` against the live [`DirtyBits`] for `widget_id`.
    ///
    /// Returns `true` if the widget had a sidecar entry and `f` ran;
    /// `false` if the widget is unknown. The closure receives
    /// `&DirtyBits` (shared borrow) — the inner `Cell<bool>` fields
    /// support interior mutation through this shared borrow, so the
    /// closure can call `mark_paint()` / `mark_layout()` /
    /// `mark_accessibility()` / `clear()` freely.
    ///
    /// Used by:
    /// - Signal-write propagation in [`crate::Runtime`]'s
    ///   `apply_pending_signal_dirty` (the per-window drain hook).
    /// - The [`crate::Widget::mark_dirty`] default-impl routing.
    /// - The end-of-frame `clear_all_dirty_bits` post-paint hook.
    ///
    /// `pub(crate)` — the runtime is the sole writer; widget bodies
    /// reach for dirty bits through [`crate::Widget::mark_dirty`]
    /// which routes through the runtime's `widget_id_lookup` + this
    /// closure-based accessor.
    pub(crate) fn with_dirty_bits<F>(&self, id: WidgetId, f: F) -> bool
    where
        F: FnOnce(&DirtyBits),
    {
        let dirty = self.dirty.borrow();
        if let Some(bits) = dirty.get(&id) {
            f(bits);
            true
        } else {
            false
        }
    }

    /// __test-support helper — flip `layout_dirty` (+ cascade
    /// paint + a11y per [`DirtyBits::mark_layout`]) on the live
    /// sidecar entry for `id`.
    ///
    /// Returns `true` if the widget had a sidecar entry, `false`
    /// otherwise. Used by the selective-`mark_dirty`
    /// boundary test to drive the dirty-bit propagation seam from
    /// outside the runtime — production callers route through
    /// signal-write propagation or [`crate::Widget::mark_dirty`],
    /// neither of which is convenient from an integration test
    /// that wants to flip a SPECIFIC widget's bit without going
    /// through a real signal write.
    ///
    /// Gated `#[cfg(any(test, feature = "__test-support"))]` per the
    /// foreign-type discipline — no foreign type in the signature,
    /// but the helper bypasses the canonical signal-write path so
    /// it's reserved for test code.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn mark_layout_dirty_for_test(&self, id: WidgetId) -> bool {
        self.with_dirty_bits(id, |bits| bits.mark_layout())
    }

    /// Clear the three dirty bits for every widget in the
    /// arena. Called by the runtime at end-of-frame after paint
    /// completes; the next frame's signal writes / `mark_dirty`
    /// calls re-flip bits as needed.
    ///
    /// `pub(crate)` — the runtime is the sole caller.
    pub(crate) fn clear_all_dirty_bits(&self) {
        let dirty = self.dirty.borrow();
        for bits in dirty.values() {
            bits.clear();
        }
    }

    /// Look up `child_id`'s parent in the [`Self::parent_of`]
    /// reverse map. Returns `None` for root widgets and for unknown
    /// ids.
    ///
    /// Used by the signal-write propagation's ancestor-walk to
    /// bubble `layout_dirty` upward. The
    /// walk reads this in a loop; the `RefCell` borrow is held only
    /// for one read at a time to avoid blocking concurrent mark
    /// operations on the same arena (single-threaded but borrow-
    /// discipline matters because the propagation runs inside the
    /// signal runtime's hook).
    pub(crate) fn parent_of(&self, child_id: WidgetId) -> Option<WidgetId> {
        self.parent_of.borrow().get(&child_id).copied()
    }

    /// The tree DEPTH of `id`: the number of `parent_of`
    /// hops from `id` up to a root (a node with no recorded parent). A root
    /// returns `0`; its children `1`; and so on.
    ///
    /// **Why this helper exists.** The Step-5 reactive-rebuild drain
    /// ([`crate::Runtime::drain_reactive_rebuilds`], runtime.rs) must process
    /// queued reactive targets **ancestor-first (pre-order / shallow→deep)** so
    /// an OUTER reactive node tears down an INNER reactive node's subtree
    /// BEFORE the inner's own queued entry is reached — the load-bearing
    /// precondition for the same-pass descendant-skip guard. Sorting the
    /// taken queue by ascending `depth_of` realizes that
    /// ordering. The drain is the sole consumer today.
    ///
    /// Walks the `parent_of` reverse map (the same map [`Self::parent_of`]
    /// reads), one borrow per hop, so it never holds the `RefCell` across a
    /// recursive call. A `cycle_guard` caps the walk at the arena's live-slot
    /// count — `parent_of` is a strict tree (each `(child, parent)` recorded
    /// once at insert, latest-reparent-wins), so a cycle is structurally
    /// impossible; the guard is belt-and-braces against a future re-parenting
    /// API mis-recording a back-edge, returning the partial depth rather than
    /// looping forever.
    ///
    /// `pub(crate)` — the runtime's drain is the only caller; no widget body
    /// reaches for it.
    pub(crate) fn depth_of(&self, id: WidgetId) -> usize {
        let mut depth = 0usize;
        let mut cursor = id;
        let cycle_guard = self.slots.len() + 1;
        while let Some(parent) = self.parent_of(cursor) {
            depth += 1;
            cursor = parent;
            if depth > cycle_guard {
                break;
            }
        }
        depth
    }

    /// Record `child_id`'s parent as `parent_id` in the
    /// reverse map. Idempotent — repeated calls with the same pair
    /// are no-ops; calling with a different parent for the same
    /// child overwrites (the latest reparent wins).
    ///
    /// Called from container widgets' `register_children` overrides
    /// (Container / Column / Row) immediately after each child's
    /// `arena.insert_dyn(child_box)` returns. The arena is the only
    /// place that knows the canonical `WidgetId` for the parent at
    /// that moment (the parent is mid-insert — its slot is not yet
    /// allocated — but the container's own `register_children`
    /// receives `&mut WidgetArena` and the runtime calls `insert_inner`
    /// for the parent AFTER `register_children` returns).
    ///
    /// **Recording discipline.** Containers know their own
    /// post-`register_children` child id list as `Vec<WidgetId>`.
    /// At the moment of the container's own `insert_dyn` (after the
    /// runtime has minted the parent's id), the arena walks the
    /// container's `children(...)` output and records each child's
    /// `parent_of` entry. The wiring is at the end of
    /// [`Self::insert_dyn`] (see the call to
    /// [`Self::record_parent_links_for`] there).
    ///
    /// `pub(crate)` — the runtime + arena are the sole callers; no
    /// widget body should reach for this method.
    #[allow(dead_code)] // reserved for future re-parenting APIs
    pub(crate) fn record_parent_link(&self, child_id: WidgetId, parent_id: WidgetId) {
        if self.parent_of.borrow_mut().insert(child_id, parent_id) != Some(parent_id) {
            self.mappings.structural_changed();
            self.lifecycle.bump();
        }
    }

    /// Record every child of `parent_id` (as enumerated by
    /// [`crate::Widget::children`]) into the `parent_of` reverse map.
    ///
    /// Called from [`Self::insert_dyn`] AFTER the parent's
    /// `insert_inner` returns the canonical `parent_id`: at that
    /// point the parent's `children(out)` returns the post-
    /// registration child id list, so we can walk it and record each
    /// `(child_id, parent_id)` pair.
    ///
    /// `pub(crate)` — runtime / arena internals.
    pub(crate) fn record_parent_links_for(&self, parent_id: WidgetId) {
        // A structural rebuild may reorder children without changing parents.
        self.mappings.structural_changed();
        let mut children: Vec<WidgetId> = Vec::new();
        self.structural_children(parent_id, &mut children);
        if children.is_empty() {
            return;
        }
        let mut map = self.parent_of.borrow_mut();
        for child_id in children {
            if map.insert(child_id, parent_id) != Some(parent_id) {
                self.mappings.structural_changed();
                // w6-03 — a moved parent link stales the visibility memo.
                self.lifecycle.bump();
            }
        }
    }

    /// Iterate every live `WidgetId` in this arena.
    ///
    /// Used by [`crate::Runtime::snapshot_bounds_prev`] to walk the
    /// arena's id set when snapshotting frame N's bounds for the
    /// damage-rect lifecycle. Returns the `id_to_slot` reverse-map
    /// itself; callers iterate `.iter()` for `(id, _)` pairs.
    ///
    /// `#[doc(hidden)] pub(crate)` — __runtime-internal iteration; no
    /// user-facing surface. (Marked `pub(crate)` rather than `pub`
    /// since the only caller is `crate::Runtime` and the slot key is
    /// `pub(crate)` already.)
    pub(crate) fn id_to_slot_for_test_support(&self) -> &WidgetIdMap<WidgetSlot> {
        &self.id_to_slot
    }

    /// Number of widgets with a [`DirtyBits`] sidecar entry.
    ///
    /// Test-support accessor mirroring [`Self::pseudo_state_sidecar_len`].
    /// Used by [`Self::dirty_bits_for`]'s mutation-resistance tests
    /// to assert sidecar size matches slot count after the end-of-
    /// frame clear (no leaks across insert/remove churn).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn dirty_sidecar_len(&self) -> usize {
        self.dirty.borrow().len()
    }

    /// Returns `true` if `candidate` is a descendant of `root`
    /// in the widget tree (or equals it). Walks the tree from `root`
    /// via [`crate::Widget::children`] recursively; runs in O(h) where
    /// `h` is the height of the subtree rooted at `root`.
    ///
    /// **Why this helper exists.**
    /// `WidgetArena` has no `pub iter()` method; this check is a
    /// **child-based DFS** via `Widget::children`. The dialog
    /// family (Dialog / ModalDialog / FormDialog) requires a
    /// scope-stack filter on [`crate::FocusManager`]'s tab-ring so
    /// Tab inside a modal cycles only within the modal's subtree.
    /// That filter needs an ancestor-or-equal test; the canonical
    /// shape for it given the arena's DFS traversal
    /// is to walk from the scope's root and check whether the
    /// candidate is reachable.
    ///
    /// **Self-reachability.** `is_descendant_of(root, root)` returns
    /// `true` — the relation is reflexive ("descendant of or equal
    /// to"). This matches the consumer's needs: a modal dialog's
    /// scope-stack entry's `root_widget` is itself focusable when
    /// the dialog body's root is focusable; the filter treats the
    /// scope's root as inside the scope.
    ///
    /// **Stale ids.** If `root` is not present in the arena (already
    /// removed, or never inserted), returns `false`. If `candidate`
    /// is also absent, the recursive descent never reaches a `true`
    /// branch, so the function still returns `false`. Both are
    /// graceful — no panics.
    ///
    /// **Crate-private — consumers.** `pub(crate)` and confined to this
    /// crate. It has TWO consumers:
    ///   1. [`crate::FocusManager`]'s dialog scope-stack
    ///      filter.
    ///   2. The Step-5 reactive-rebuild drain
    ///      [`crate::Runtime::drain_reactive_rebuilds`]'s same-pass
    ///      nested-orphan guard. The drain asks "is this queued inner
    ///      reactive node a descendant of a reactive root I already tore
    ///      down THIS pass?" — and SKIPS it if so. The
    ///      reflexive + graceful-stale-id semantics above are exactly what
    ///      that skip needs.
    ///
    /// Exposing it more broadly than these two in-crate callers would invite
    /// out-of-arena traversal patterns that the slotmap discipline is
    /// designed to centralize.
    ///
    /// **Deferred-teardown liveness (load-bearing for consumer 2).** The
    /// drain calls this with `root` = a reactive root it ALREADY passed to
    /// [`crate::Runtime::remove_widget`] earlier in the SAME Step-5 pass. That
    /// `remove_widget` only DEFERS teardown (it pushes onto `drop_queue`; the
    /// real teardown runs at the top of the NEXT frame), so the old subtree is
    /// STILL LIVE in the arena during the pass — `get(root)` returns `Some` and
    /// the `children()` DFS below still walks its live edges. The descendant
    /// test is therefore meaningful at guard-check time precisely because the
    /// torn-down subtree has not yet actually been removed.
    ///
    /// Both callers above are unconditional, so the symbol is live.
    pub(crate) fn is_descendant_of(&self, root: WidgetId, candidate: WidgetId) -> bool {
        if root == candidate {
            return true;
        }
        let Some(_) = self.get(root) else {
            return false;
        };
        // Snapshot children locally so the recursive call doesn't hold
        // the `&dyn Widget` borrow across the call (mirrors
        // `FocusManager::collect_focusable`'s pattern at
        // `focus.rs:308-332`).
        let mut children: Vec<WidgetId> = Vec::new();
        self.structural_children(root, &mut children);
        children
            .into_iter()
            .any(|child| self.is_descendant_of(child, candidate))
    }
}

impl Drop for WidgetArena {
    fn drop(&mut self) {
        self.retire_caret_geometry();
    }
}

impl Default for WidgetArena {
    fn default() -> Self {
        Self::new()
    }
}

/// The zero-state stand-in [`Self::detach_for_rebuild`] parks
/// in a reactive node's slot while its `rebuild` runs (so the slot, `id`, and
/// `parent_of` survive without aliasing `&mut Runtime`). It is NEVER laid out,
/// painted, or dispatched-to: detach + reattach happen synchronously inside one
/// `dispatch_rebuild` call, with no frame step in between. Its trait bodies are
/// empty no-ops; `children()` is empty so any stray traversal during the rebuild
/// window sees a childless node (reactive `rebuild` bodies re-stamp parent links
/// via `record_parent_link` DIRECTLY, never via the placeholder's `children()`).
struct DetachPlaceholder;

impl crate::Renderable for DetachPlaceholder {
    fn paint(
        &self,
        _ctx: &mut crate::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DetachPlaceholder {
    // Heat 3 / U5-1 c — a placeholder has no size of its own.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(openapp_geo::Size::default()))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut crate::EventCtx<'_>,
        _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "DetachPlaceholder"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

// ─── P4.13 coverage probe ───────────────────────────────────────────────
//
// COVERAGE PROBE [layout/unit] — `parent_of` positive-path correctness.
//
// SEAM: `WidgetArena::record_parent_links_for` (fired from the tail of
// `insert_dyn`) + the `parent_of` reverse map read via
// `WidgetArena::parent_of`. Mirrors the production Container/Column/Row
// `register_children` discipline (drain inline children through
// `insert_dyn`; `children(out)` extends from the post-registration id
// list).
//
// WHY in-crate `#[cfg(test)]` (not a `tests/` binary): `parent_of` is
// `pub(crate)` — unreachable from an integration test. The production
// Column/Row live in `openapp-widgets` (a downstream crate), so a
// `tests/` probe could not both (a) use a production container AND (b)
// read `parent_of`. An in-crate stub container that mirrors the
// canonical `register_children` shape (identical to the established
// `tests/children_traversal.rs::StubContainer`) lets us drive the real
// `record_parent_links_for` codepath and assert the real reverse-map.
// TEST CODE ONLY — zero production behavior change.
//
// DEDUP: `tests/children_traversal.rs` asserts `children()`/id-resolution
// but never reads `parent_of`. The on-remove audit asserts the entry is
// DROPPED. `seam_gate_8` / the keyboard-bubble seams exercise `parent_of`
// only INDIRECTLY through ancestor routing. No existing test asserts
// `parent_of` returns the correct parent for a container's declared
// children, nor that the root maps to `None`. This probe fills that gap.
//
// POSITIVE-PATH / band-aid-immune: asserts the exact `Some(parent_id)`
// for EACH declared child (not just "is_some") and `None` for the root.
// A regression that wired children to the wrong parent, or that left the
// reverse map empty, or that stamped the root as its own child, all fail.
/// Which route returned a loan (the `by` of the
/// `lifecycle::loan_returned` event).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoanReturn {
    /// The popup funnel's normal return, before the popup drops.
    Dismiss,
    /// The writer's backstop: a borrower dropped, or a lent node dropped or
    /// severed, by a route that did not return first.
    WriterBackstop,
}

impl LoanReturn {
    fn label(&self) -> &'static str {
        match self {
            LoanReturn::Dismiss => "dismiss",
            LoanReturn::WriterBackstop => "writer_backstop",
        }
    }
}

/// The one other place this crate turns a raw value back into an id: a value
/// the arena minted and the runtime wrote out with [`WidgetId::raw`] (an
/// accesskit `NodeId` is the widget's raw id), read back to probe a map keyed
/// by the id. Never a fresh id: the allocator above is the only minting path
/// (api-h3 lane P, A35).
pub(crate) fn readback(raw: std::num::NonZeroU64) -> WidgetId {
    openapp_geo::__runtime::widget_id(raw)
}

#[cfg(test)]
mod p413_cov_parent_of_resolves_container {
    use super::WidgetArena;
    use crate::{Renderable, Widget};
    use openapp_geo::{Size, WidgetId};

    /// Leaf widget — default no-op `children` / `register_children`.
    /// Canonical leaf shape (mirrors
    /// `tests/children_traversal.rs::StubLeaf`).
    struct StubLeaf;

    impl Renderable for StubLeaf {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for StubLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    /// Container-shaped fixture mirroring the production
    /// `openapp-widgets::Column`/`Row` `register_children` body: an
    /// inline `Vec<Box<dyn Widget>>` drained into a `Vec<WidgetId>` on
    /// insert; `children(out)` extends from the post-registration ids in
    /// declaration order. This is the EXACT shape the production
    /// `record_parent_links_for` walks at the end of `insert_dyn`.
    struct StubContainer {
        inline: Vec<Box<dyn Widget>>,
        ids: Vec<WidgetId>,
    }

    impl StubContainer {
        fn new() -> Self {
            Self {
                inline: Vec::new(),
                ids: Vec::new(),
            }
        }
        fn child(mut self, c: impl Widget + 'static) -> Self {
            self.inline.push(Box::new(c));
            self
        }
    }

    impl Renderable for StubContainer {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for StubContainer {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.ids.iter().copied());
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            // Canonical production drain order (Column/Row): each child
            // through `insert_dyn` (recursion is structural via the hook).
            let drained = std::mem::take(&mut self.inline);
            self.ids.reserve(drained.len());
            for child_box in drained {
                let (id, _h) = arena.insert_dyn(child_box);
                self.ids.push(id);
            }
        }
    }

    /// A column-shaped container with three leaf children. After
    /// `insert_dyn`, `parent_of(child) == Some(parent_id)` for EVERY
    /// declared child, and `parent_of(parent_id)` (the root) is `None`.
    #[test]
    fn parent_of_resolves_real_container_for_every_child_and_none_for_root() {
        let mut arena = WidgetArena::new();

        let column = StubContainer::new()
            .child(StubLeaf)
            .child(StubLeaf)
            .child(StubLeaf);

        let (parent_id, _h) = arena.insert_dyn(Box::new(column));

        // Re-read the post-registration child id list from the arena
        // (the canonical `Widget::children` surface).
        let mut children: Vec<WidgetId> = Vec::new();
        arena
            .get(parent_id)
            .expect("parent resolves immediately after insert")
            .children(&mut children);
        assert_eq!(
            children.len(),
            3,
            "the three declared children registered (got {})",
            children.len()
        );

        // CORE: each declared child's reverse-map entry points at the
        // real container id. `Some(parent_id)` exactly — a wrong parent,
        // an empty map, or a `None` all fail here.
        for (i, &child_id) in children.iter().enumerate() {
            assert_eq!(
                arena.parent_of(child_id),
                Some(parent_id),
                "child #{i} (id={child_id:?}) maps to the real container parent {parent_id:?}, got {:?}",
                arena.parent_of(child_id),
            );
        }

        // CORE: the root container has no parent entry.
        assert_eq!(
            arena.parent_of(parent_id),
            None,
            "the root container has no parent_of entry, got {:?}",
            arena.parent_of(parent_id),
        );
    }

    /// Two-level tree: an outer column-shaped container owns an inner
    /// row-shaped container, which owns two leaves. Each level's
    /// `parent_of` resolves to its true immediate parent, and only the
    /// outer root maps to `None`. Guards against a flattened reverse map
    /// that points grandchildren at the root, or that loses an inner
    /// level's parent stamp.
    #[test]
    fn parent_of_resolves_immediate_parent_across_two_levels() {
        let mut arena = WidgetArena::new();

        let inner = StubContainer::new().child(StubLeaf).child(StubLeaf);
        let outer = StubContainer::new().child(inner);

        let (outer_id, _h) = arena.insert_dyn(Box::new(outer));

        // outer -> [inner]
        let mut outer_children: Vec<WidgetId> = Vec::new();
        arena
            .get(outer_id)
            .expect("outer resolves")
            .children(&mut outer_children);
        assert_eq!(outer_children.len(), 1, "outer owns exactly the inner row");
        let inner_id = outer_children[0];

        // inner -> [leaf, leaf]
        let mut inner_children: Vec<WidgetId> = Vec::new();
        arena
            .get(inner_id)
            .expect("inner resolves")
            .children(&mut inner_children);
        assert_eq!(inner_children.len(), 2, "inner owns its two leaves");

        // The inner container's parent is the outer root (NOT itself,
        // NOT None).
        assert_eq!(
            arena.parent_of(inner_id),
            Some(outer_id),
            "inner container's parent is the outer root {outer_id:?}, got {:?}",
            arena.parent_of(inner_id),
        );

        // Each leaf's parent is the INNER container — band-aid-immune
        // against a flattened map that would stamp them onto the outer
        // root. (`inner_id != outer_id` is asserted implicitly below.)
        for (i, &leaf_id) in inner_children.iter().enumerate() {
            assert_eq!(
                arena.parent_of(leaf_id),
                Some(inner_id),
                "leaf #{i} (id={leaf_id:?}) maps to the IMMEDIATE inner parent {inner_id:?}, not the outer root {outer_id:?}; got {:?}",
                arena.parent_of(leaf_id),
            );
        }

        // Discriminator: the grandchildren must NOT point at the root.
        assert_ne!(
            inner_id, outer_id,
            "inner and outer ids are distinct (so Some(inner) vs Some(outer) is observable)"
        );

        // Only the outer container is a root.
        assert_eq!(
            arena.parent_of(outer_id),
            None,
            "the outer root has no parent_of entry, got {:?}",
            arena.parent_of(outer_id),
        );
    }
}

// =============================================================================
// A1-15 — `is_descendant_of` is LIVE, non-cfg-dependent infrastructure.
// =============================================================================
//
// The stale `#[allow(dead_code)]` (removed) claimed the symbol's liveness was
// configuration-dependent. It is not: both `runtime.rs` callers
// (`settle_focus_and_ime_for_teardown`'s dying-subtree filter and
// `drain_reactive_rebuilds`'s nested-orphan skip) are unconditional. This
// module pins the BINDING traversal contract the docstring describes so the
// helper stays live + correct. `is_descendant_of` is `pub(crate)` — unreachable
// from a `tests/` binary — so the contract is exercised in-crate over the same
// `StubContainer`/`StubLeaf` fixture the `parent_of` probe above uses.
// TEST CODE ONLY — zero production behavior change.
#[cfg(test)]
mod a1_15_is_descendant_of_contract {
    use super::WidgetArena;
    use crate::{Renderable, Widget};
    use openapp_geo::{Size, WidgetId};

    /// Canonical leaf (mirrors the `parent_of` probe's `StubLeaf`).
    struct StubLeaf;
    impl Renderable for StubLeaf {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for StubLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    /// Container-shaped fixture (identical `register_children` drain to the
    /// production Column/Row and the `parent_of` probe's `StubContainer`).
    struct StubContainer {
        inline: Vec<Box<dyn Widget>>,
        ids: Vec<WidgetId>,
    }
    impl StubContainer {
        fn new() -> Self {
            Self {
                inline: Vec::new(),
                ids: Vec::new(),
            }
        }
        fn child(mut self, c: impl Widget + 'static) -> Self {
            self.inline.push(Box::new(c));
            self
        }
    }
    impl Renderable for StubContainer {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for StubContainer {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.ids.iter().copied());
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            let drained = std::mem::take(&mut self.inline);
            self.ids.reserve(drained.len());
            for child_box in drained {
                let (id, _h) = arena.insert_dyn(child_box);
                self.ids.push(id);
            }
        }
    }

    fn child_ids(arena: &WidgetArena, id: WidgetId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        arena.get(id).expect("id resolves").children(&mut out);
        out
    }

    /// The full documented contract: reflexive on the root, `true` for a direct
    /// child AND a transitive grandchild, `false` upward (a parent is not a
    /// descendant of its child) and across sibling subtrees, and graceful
    /// `false` on a stale/absent `root` id.
    #[test]
    fn is_descendant_of_honors_reflexive_transitive_and_stale_id_contract() {
        let mut arena = WidgetArena::new();

        // outer -> [ inner -> [leafA, leafB], lone_leaf ]
        let inner = StubContainer::new().child(StubLeaf).child(StubLeaf);
        let outer = StubContainer::new().child(inner).child(StubLeaf);
        let (outer_id, _h) = arena.insert_dyn(Box::new(outer));

        let outer_children = child_ids(&arena, outer_id);
        assert_eq!(outer_children.len(), 2, "outer owns inner + lone leaf");
        let inner_id = outer_children[0];
        let lone_leaf = outer_children[1];
        let inner_children = child_ids(&arena, inner_id);
        assert_eq!(inner_children.len(), 2, "inner owns its two leaves");
        let leaf_a = inner_children[0];

        // Reflexive: "descendant of or equal to".
        assert!(
            arena.is_descendant_of(outer_id, outer_id),
            "reflexive: a node is a descendant-or-equal of itself"
        );

        // Direct child + transitive grandchild are descendants of the root.
        assert!(
            arena.is_descendant_of(outer_id, inner_id),
            "direct child is a descendant"
        );
        assert!(
            arena.is_descendant_of(outer_id, leaf_a),
            "transitive grandchild is a descendant of the outer root"
        );
        assert!(
            arena.is_descendant_of(inner_id, leaf_a),
            "leaf is a descendant of its immediate container"
        );

        // NOT symmetric: an ancestor is not a descendant of its child.
        assert!(
            !arena.is_descendant_of(inner_id, outer_id),
            "the outer root is NOT a descendant of the inner container"
        );
        // Cross-subtree: leafA (under inner) is not reachable from the lone leaf.
        assert!(
            !arena.is_descendant_of(lone_leaf, leaf_a),
            "a sibling subtree's leaf is not a descendant of the lone leaf"
        );

        // Stale/absent root id → graceful false (no panic).
        let mut scratch = WidgetArena::new();
        let (absent, _h2) = scratch.insert_dyn(Box::new(StubLeaf));
        assert!(
            !arena.is_descendant_of(absent, outer_id),
            "an id absent from THIS arena yields false, not a panic"
        );
    }
}

// =============================================================================
// reactive-focus (CARD-2) — caret-position registry register/get/remove-sweep.
// =============================================================================
//
// This module touches the `openapp-signals` runtime (`Signal::new`), so every
// test body is routed through the crate-private singleton-worker harness
// `crate::runtime::tests_support::on_main` to satisfy the runtime's
// main-thread-affinity assertion (cargo spawns a fresh OS thread per `#[test]`;
// task_7cb0d392). HARNESS-thread detail only — the assertions are unchanged.
#[cfg(test)]
mod reactive_focus_caret_registry {
    use super::{CaretView, LocalRect, WidgetArena};
    use crate::runtime::tests_support::on_main;
    use openapp_geo::WidgetId;
    use openapp_signals::Signal;
    use std::num::NonZeroU64;
    use std::rc::Rc;

    /// CARD-2 — the registry register/getter/remove-sweep contract,
    /// driven directly without a widget (CARD-4 has none yet).
    ///
    /// Register a `Signal<usize>` keyed by a synthetic `WidgetId`; assert
    /// `caret_position_signal` resolves it (and reads the registered value);
    /// then `remove(id)` and assert the sweep dropped the entry.
    ///
    /// **Revert-replay anchor:** reverting the remove-sweep line in
    /// `WidgetArena::remove` leaves the stale entry → the final
    /// `is_none()` assert flips RED.
    #[test]
    fn caret_position_registry_register_get_and_remove_sweep() {
        on_main(|| {
            let mut arena = WidgetArena::new();

            // Insert a real widget so we have a LIVE arena slot to remove
            // (the registry key is the widget's canonical id; the sweep
            // runs in `remove`). A bare synthetic id would never be
            // removable. We register under the inserted widget's own id.
            let (id, _h) = arena.insert(Box::new(StubLeaf));

            let placed = crate::CaretPlacement {
                usv: 7,
                affinity: crate::Affinity::Upstream,
            };
            let sig = Signal::new(placed);
            arena.register_caret_position(id, sig);

            // The getter resolves the registered signal and reads its value.
            let resolved = arena
                .caret_position_signal(id)
                .expect("registered caret signal resolves");
            assert_eq!(
                resolved.peek(),
                placed,
                "the registered Signal<CaretPlacement> is the one returned (value flows through)"
            );

            // Removing the widget sweeps the registry entry.
            let removed = arena.remove(id);
            assert!(removed.is_some(), "the widget slot existed pre-removal");
            assert!(
                arena.caret_position_signal(id).is_none(),
                "remove() sweeps the caret-position entry (no stale signal retained)"
            );
        });
    }

    /// `caret_position_signal` returns `None` for an id that never registered
    /// — the registry is opt-in, mirroring `reported_size_signal`.
    #[test]
    fn caret_position_for_unregistered_id_is_none() {
        on_main(|| {
            let arena = WidgetArena::new();
            let phantom = WidgetId::from_raw(NonZeroU64::new(424_242).expect("non-zero"));
            assert!(
                arena.caret_position_signal(phantom).is_none(),
                "an id that never registered has no caret-position entry"
            );
        });
    }

    /// Clean caret/editing redesign — the caret-VIEW registry
    /// register/resolve/remove-sweep contract, MIRRORING
    /// `caret_position_registry_register_get_and_remove_sweep` above.
    ///
    /// Register a [`CaretView`] keyed by an inserted widget's id; assert
    /// `caret_view_for` resolves it (reads the registered `visible` value AND
    /// invokes the `local_rect` resolver); then `remove(id)` and assert the
    /// sweep dropped the entry (`caret_view_for` → `None`).
    ///
    /// **Revert-replay anchor:** reverting the caret-view remove-sweep
    /// line in `WidgetArena::remove` leaves the stale entry → the final
    /// `is_none()` assert flips RED.
    #[test]
    fn caret_view_registry_register_get_and_remove_sweep() {
        on_main(|| {
            let mut arena = WidgetArena::new();

            // A real arena slot so `remove` runs the sweep (a bare synthetic
            // id is never removable) — same fixture as the caret-position test.
            let (id, _h) = arena.insert(Box::new(StubLeaf));

            let visible = Signal::new(true);
            let rect = LocalRect::new(4.0, 2.0, 1.0, 18.0);
            let view = CaretView::new(visible, Rc::new(move || Some(rect)));
            arena.register_caret_view(id, view);

            // The getter resolves the registered view: the `visible` value
            // flows through AND the `local_rect` resolver is invoked.
            let resolved_visible = arena
                .caret_view_for(id, |v| v.visible_signal().peek())
                .expect("registered caret view resolves");
            assert!(
                resolved_visible,
                "the registered Signal<bool> is the one returned (blink value flows through)"
            );
            let resolved_rect = arena
                .caret_view_for(id, |v| v.local_rect())
                .expect("registered caret view resolves");
            assert_eq!(
                resolved_rect,
                Some(rect),
                "the registered local-rect resolver is invoked (caret rect flows through)"
            );

            // Removing the widget sweeps the registry entry.
            let removed = arena.remove(id);
            assert!(removed.is_some(), "the widget slot existed pre-removal");
            assert!(
                arena.caret_view_for(id, |_| ()).is_none(),
                "remove() sweeps the caret-view entry (no stale view retained)"
            );
        });
    }

    #[test]
    fn caret_view_keeps_callbacks_local_until_runtime_owner_publication() {
        on_main(|| {
            let local = LocalRect::new(4.0, 2.0, 1.0, 18.0);
            let view = CaretView::new(Signal::new(true), Rc::new(move || Some(local)));
            assert_eq!(view.local_rect(), Some(local));
            let caretless = CaretView::new(Signal::new(true), Rc::new(|| None));
            assert_eq!(caretless.local_rect(), None);
        });
    }

    /// `caret_view_for` returns `None` for an id that never registered — the
    /// registry is opt-in, mirroring `caret_position_for_unregistered_id_is_none`.
    #[test]
    fn caret_view_for_unregistered_id_is_none() {
        on_main(|| {
            let arena = WidgetArena::new();
            let phantom = WidgetId::from_raw(NonZeroU64::new(525_252).expect("non-zero"));
            assert!(
                arena.caret_view_for(phantom, |_| ()).is_none(),
                "an id that never registered has no caret-view entry"
            );
        });
    }

    /// **IME hook-fold — the `ime_text_model` registry registers, resolves, and
    /// sweeps on remove (the IME-target gate), mirroring the caret registries.**
    #[test]
    fn ime_text_model_registry_register_get_and_remove_sweep() {
        on_main(|| {
            let mut arena = WidgetArena::new();
            let (id, _h) = arena.insert(Box::new(StubLeaf));

            let token = crate::TextModelToken::new(7);
            arena.register_ime_text_model(id, token);
            assert_eq!(
                arena.ime_text_model_for(id),
                Some(token),
                "the registered token is the one resolved (IME-target gate)"
            );

            let removed = arena.remove(id);
            assert!(removed.is_some(), "the widget slot existed pre-removal");
            assert!(
                arena.ime_text_model_for(id).is_none(),
                "remove() sweeps the IME text-model entry (no stale token retained)"
            );
        });
    }

    /// `ime_text_model_for` returns `None` for an id that never registered — the
    /// gate is opt-in (a widget with no registered model is not an IME target).
    #[test]
    fn ime_text_model_for_unregistered_id_is_none() {
        on_main(|| {
            let arena = WidgetArena::new();
            let phantom = WidgetId::from_raw(NonZeroU64::new(636_363).expect("non-zero"));
            assert!(
                arena.ime_text_model_for(phantom).is_none(),
                "an id that never registered is not an IME target"
            );
        });
    }

    /// **auto-focus-on-mount — `register_initial_focus` records a request that
    /// `take_initial_focus` drains EXACTLY ONCE, and `remove` sweeps a pending
    /// request for the removed widget.**
    ///
    /// Covers the arena half of the seam: (1) a fresh arena has no request;
    /// (2) register → `take` yields the id; (3) the SECOND `take` yields `None`
    /// (one-shot — the runtime cannot re-grab focus on a re-layout); (4) a
    /// re-register overwrites (last-write-wins); (5) removing the requesting
    /// widget before any drain clears the slot (no dead-id focus).
    #[test]
    fn initial_focus_register_take_one_shot_and_remove_sweep() {
        on_main(|| {
            let mut arena = WidgetArena::new();

            // (1) fresh arena: nothing pending.
            assert_eq!(
                arena.take_initial_focus(),
                None,
                "a fresh arena has no pending initial-focus request"
            );

            let (id, _h) = arena.insert(Box::new(StubLeaf));

            // (2) register → take yields the requested id.
            arena.register_initial_focus(id);
            assert_eq!(
                arena.take_initial_focus(),
                Some(id),
                "take drains the registered initial-focus id"
            );
            // (3) one-shot: the second take is None (drained).
            assert_eq!(
                arena.take_initial_focus(),
                None,
                "take is one-shot — a second drain finds nothing (no re-grab on re-layout)"
            );

            // (4) last-write-wins on re-register.
            let (id2, _h2) = arena.insert(Box::new(StubLeaf));
            arena.register_initial_focus(id);
            arena.register_initial_focus(id2);
            assert_eq!(
                arena.take_initial_focus(),
                Some(id2),
                "a re-register overwrites the slot (last-write-wins)"
            );

            // (5) remove sweeps a pending request for the removed widget.
            arena.register_initial_focus(id);
            let removed = arena.remove(id);
            assert!(removed.is_some(), "the widget slot existed pre-removal");
            assert_eq!(
                arena.take_initial_focus(),
                None,
                "remove() clears a pending initial-focus request for the removed widget \
                 (no focus of a dead id)"
            );

            // A pending request for a DIFFERENT id survives the removal.
            arena.register_initial_focus(id2);
            let (id3, _h3) = arena.insert(Box::new(StubLeaf));
            let _ = arena.remove(id3);
            assert_eq!(
                arena.take_initial_focus(),
                Some(id2),
                "removing an unrelated widget does not clear an unrelated pending request"
            );
        });
    }

    /// **IME hook-fold — the `CaretView::set_position` writer closure is invoked
    /// with the USV the dispatcher passes (the retired `__ime_caret_set_position`
    /// reach).**
    #[test]
    fn caret_view_set_position_writer_is_invoked() {
        on_main(|| {
            let mut arena = WidgetArena::new();
            let (id, _h) = arena.insert(Box::new(StubLeaf));

            // A `Signal<usize>` stand-in for the caret the closure would write;
            // A cloned Signal shares its state, so the closure's handle and the
            // assertion read the same cell.
            let seen = Signal::new(usize::MAX);
            let view = CaretView::new(Signal::new(true), Rc::new(|| None)).with_set_position(
                crate::SyncWriter::new({
                    let seen = seen.clone();
                    move |usv| seen.set(usv)
                }),
            );
            arena.register_caret_view(id, view);

            let _ = arena.caret_view_for(id, |v| v.set_position(42));
            assert_eq!(
                seen.peek(),
                42,
                "the registered set_position writer receives the dispatcher's USV"
            );
        });
    }

    // ─── Minimal leaf fixture (no children, not focusable). ───
    struct StubLeaf;

    impl crate::Renderable for StubLeaf {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for StubLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(openapp_geo::Size::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn handle(
            &self,
            _ctx: &mut crate::EventCtx<'_>,
            _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        ) -> openapp_platform::EventResult {
            openapp_platform::EventResult::Ignored
        }
    }
}

#[cfg(test)]
mod pseudo_state_paint_dependency_tests {
    use super::{pseudo, DetachPlaceholder, WidgetArena};

    #[test]
    fn state_dependency_invalidates_only_its_observer_and_cleans_up_on_removal() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let (source, _) = arena.insert_dyn(Box::new(DetachPlaceholder));
            let (observer, _) = arena.insert_dyn(Box::new(DetachPlaceholder));
            let (unrelated, _) = arena.insert_dyn(Box::new(DetachPlaceholder));
            arena.register_pseudo_state_paint_dependency(source, observer);
            for id in [source, observer, unrelated] {
                arena.with_dirty_bits(id, |bits| bits.clear());
            }
            assert!(arena.set_pseudo_state_bit(source, pseudo::HOVER, true));
            assert!(arena.dirty_bits_for(observer).unwrap().paint_dirty());
            assert!(!arena.dirty_bits_for(observer).unwrap().layout_dirty());
            assert!(!arena.dirty_bits_for(unrelated).unwrap().paint_dirty());
            arena.with_dirty_bits(observer, |bits| bits.clear());
            assert!(!arena.set_pseudo_state_bit(source, pseudo::HOVER, true));
            assert!(
                !arena.dirty_bits_for(observer).unwrap().paint_dirty(),
                "unchanged state is not a repaint"
            );
            arena.remove(source);
            assert!(
                arena.dirty_bits_for(observer).unwrap().paint_dirty(),
                "removing a state source invalidates the previous appearance"
            );
            assert!(arena.pseudo_state_paint_dependents.borrow().is_empty());

            let (source, _) = arena.insert_dyn(Box::new(DetachPlaceholder));
            arena.register_pseudo_state_paint_dependency(source, observer);
            arena.remove(observer);
            assert!(
                arena.pseudo_state_paint_dependents.borrow().is_empty(),
                "removing an observer releases its subscriptions"
            );
            assert!(arena.set_pseudo_state_bit(source, pseudo::ACTIVE, true));
        });
    }
}

impl WidgetArena {
    pub(crate) fn mapping_for(
        &self,
        id: WidgetId,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> crate::ResolvedMapping {
        self.mappings.get(id, rect)
    }
}

#[cfg(test)]
mod reactive_pseudo_state_tests {
    use super::*;
    #[test]
    fn promotion_preserves_state_and_shares_runtime_writes() {
        crate::runtime::tests_support::on_main(|| {
            let cell = PseudoStateCell::new(pseudo::FOCUS);
            let a = cell.source();
            let b = cell.source();
            assert_eq!(a.get(), pseudo::FOCUS);
            cell.set(pseudo::HOVER);
            assert_eq!(a.get(), pseudo::HOVER);
            assert_eq!(b.get(), pseudo::HOVER);
            assert_eq!(cell.get(), pseudo::HOVER);
        });
    }
    #[test]
    fn reactive_reads_track_without_a_mirror_observer() {
        crate::runtime::tests_support::on_main(|| {
            let cell = PseudoStateCell::new(0);
            let source = cell.source();
            let observer = openapp_signals::ReadObserver::new();
            observer.track(|| {
                let _ = source.get();
            });
            let before = observer.revision();
            cell.set(pseudo::FOCUS);
            assert_ne!(observer.revision(), before);
            let changed = observer.revision();
            cell.set(pseudo::FOCUS);
            assert_eq!(observer.revision(), changed);
        });
    }
}

#[cfg(test)]
mod caret_owner_space_source_red {
    #[test]
    fn caret_callbacks_are_local_and_cell_specific_lift_is_retired() {
        let arena = include_str!("arena.rs");
        let runtime = include_str!("runtime.rs");
        let declaration = arena
            .split("pub struct CaretView {")
            .nth(1)
            .unwrap()
            .split("impl CaretView")
            .next()
            .unwrap();
        assert!(
            declaration.contains("local_rect: Rc<dyn Fn() -> Option<LocalRect>>"),
            "CaretView callback still exposes untyped/window geometry"
        );
        assert!(
            !arena.contains(concat!("pub fn caret_rect_", "in_cell(")),
            "dead separate cell-origin lift remains public"
        );
        assert!(
            runtime.contains("fn caret_geometry_to_window("),
            "caret/selection/IME need one owner-bound lift"
        );
    }
}

#[cfg(test)]
mod caret_local_lifetime_controls {
    use super::*;
    struct Leaf;
    impl crate::Renderable for Leaf {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for Leaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    #[test]
    fn local_preparation_and_native_space_retirement_keep_canonical_source_identity() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let (id, _) = arena.insert(Box::new(Leaf));
            let local = LocalRect::new(4.0, 2.0, 1.0, 18.0);
            let view = CaretView::new(Signal::new(true), Rc::new(move || Some(local)))
                .with_prepared_geometry();
            let prepared = view.prepared_geometry_signal().unwrap();
            arena.register_caret_view(id, view);
            arena.publish_caret_geometry(id);
            assert_eq!(prepared.peek(), Some(local));
            let content = Signal::new(Some(
                openapp_geo::space::Rect::<openapp_geo::space::Content>::new(4.0, 90.0, 1.0, 18.0),
            ));
            let attach = || {
                CaretView::new(Signal::new(true), Rc::new(move || Some(local)))
                    .with_geometry_lifetime(content.clone())
            };
            arena.register_caret_view(id, attach());
            assert_eq!(
                prepared.peek(),
                None,
                "replacing a different source retires old prepared geometry"
            );
            arena.register_caret_view(id, attach());
            assert!(
                content.peek().is_some(),
                "replacing only the resolver around SAME native source must not retire it"
            );
            arena.remove(id);
            assert_eq!(
                content.peek(),
                None,
                "removal clears the actual native-space source"
            );
        });
    }
}

#[cfg(test)]
mod w701b2b_loan_tests {
    //! The loan through the arena's one writer: the ONE
    //! structural view, `parent_of` following the loan, the returns (normal
    //! and backstop, told apart by the event), the typed refusals of the
    //! public door, and the remaining illegal edges as `debug_assert!`s.
    use super::WidgetArena;
    use crate::lifecycle::Outcome;
    use crate::{LoanRefused, NodeState, Renderable, Visibility, Widget};
    use openapp_geo::{Size, WidgetId};
    use openapp_trace::{OwnedFieldValue, TestSubscriber};

    struct Leaf;
    impl Renderable for Leaf {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Leaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    struct Parent {
        inline: Vec<Box<dyn Widget>>,
        ids: Vec<WidgetId>,
    }
    impl Renderable for Parent {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Parent {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.ids.iter().copied());
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            for child in std::mem::take(&mut self.inline) {
                let (id, _) = arena.insert_dyn(child);
                self.ids.push(id);
            }
        }
        fn forget_child(&mut self, id: WidgetId) {
            self.ids.retain(|&c| c != id);
        }
    }

    fn parent(children: Vec<Box<dyn Widget>>) -> Parent {
        Parent {
            inline: children,
            ids: Vec::new(),
        }
    }

    fn leaves(n: usize) -> Vec<Box<dyn Widget>> {
        (0..n).map(|_| Box::new(Leaf) as Box<dyn Widget>).collect()
    }

    /// A lender with three leaf children and an empty borrower, both roots.
    fn fixture() -> (WidgetArena, WidgetId, Vec<WidgetId>, WidgetId) {
        let mut arena = WidgetArena::new();
        let (lender, _) = arena.insert_dyn(Box::new(parent(leaves(3))));
        let (borrower, _) = arena.insert_dyn(Box::new(parent(Vec::new())));
        let kids = view(&arena, lender);
        (arena, lender, kids, borrower)
    }

    fn view(arena: &WidgetArena, id: WidgetId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        arena.structural_children(id, &mut out);
        out
    }

    fn declared(arena: &WidgetArena, id: WidgetId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        arena.get(id).unwrap().children(&mut out);
        out
    }

    /// `lifecycle::loan_returned` events by their `by`.
    fn returns(sub: &openapp_trace::InstalledTestSubscriber, by: &str) -> usize {
        sub.subscriber()
            .records()
            .iter()
            .filter(|r| {
                r.name == "lifecycle::loan_returned"
                    && r.fields
                        .iter()
                        .any(|(k, v)| k == "by" && *v == OwnedFieldValue::Str(by.to_string()))
            })
            .count()
    }

    #[test]
    fn a_loan_moves_the_child_into_its_borrowers_view_and_the_return_moves_it_back() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, lender, kids, borrower) = fixture();
            let (a, b, c) = (kids[0], kids[1], kids[2]);
            assert_eq!(arena.lend(b, borrower), Outcome::Changed);
            assert_eq!(
                view(&arena, lender),
                vec![a, c],
                "the lender's view hides the lent child"
            );
            assert_eq!(
                view(&arena, borrower),
                vec![b],
                "the borrower's view lists it"
            );
            assert_eq!(
                arena.parent_of(b),
                Some(borrower),
                "parent_of follows the loan"
            );
            assert_eq!(
                declared(&arena, lender),
                vec![a, b, c],
                "the lender keeps it declared"
            );
            assert_eq!(arena.return_lent(b), Outcome::Changed);
            assert_eq!(view(&arena, lender), vec![a, b, c]);
            assert!(view(&arena, borrower).is_empty());
            assert_eq!(arena.parent_of(b), Some(lender));
            assert!(!arena.lifecycle.any_loan());
            assert!(
                !arena.lifecycle.any_record(),
                "a returned node with no other fact keeps no record"
            );
        });
    }

    #[test]
    fn a_hidden_lender_placement_is_suspended_only_for_the_live_loan() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, lender, kids, borrower) = fixture();
            let child = kids[1];
            arena.record_hidden(lender, child, true);
            assert_eq!(arena.visibility(child), Visibility::HiddenSubtree);
            let _ = arena.lend(child, borrower);
            assert_eq!(
                arena.visibility(child),
                Visibility::Shown,
                "the borrower must show the actual overflow child"
            );
            arena.record_hidden(borrower, child, true);
            assert_eq!(
                arena.visibility(child),
                Visibility::HiddenSubtree,
                "a borrower's own hidden fact still applies"
            );
            arena.record_hidden(borrower, child, false);
            arena.record_hidden(lender, child, true);
            assert_eq!(
                arena.visibility(child),
                Visibility::Shown,
                "a lender restamp cannot hide the borrowed child"
            );
            let _ = arena.return_lent(child);
            assert_eq!(arena.parent_of(child), Some(lender));
            assert_eq!(
                arena.visibility(child),
                Visibility::HiddenSubtree,
                "returning restores the still-hidden lender placement"
            );
        });
    }

    #[test]
    fn a_return_to_a_dropping_lender_drops_the_child_with_it() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[1], borrower);
            arena.enqueue_drop(lender);
            assert_eq!(
                arena.visibility(kids[1]),
                Visibility::Shown,
                "while lent it is the borrower's"
            );
            let _ = arena.return_lent(kids[1]);
            assert_eq!(
                arena.state(kids[1]),
                NodeState::Dropping,
                "returned to a dropping lender, it drops"
            );
        });
    }

    /// "borrower dropped: its loans return first" — a LEGAL ending through
    /// the writer's backstop, observable as exactly one `writer_backstop`
    /// return per loan it held.
    #[test]
    fn a_dropped_borrower_returns_its_loans_first_through_the_backstop() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[0], borrower);
            let _ = arena.lend(kids[2], borrower);
            let sub = TestSubscriber::install();
            arena.enqueue_drop(borrower);
            assert_eq!(
                returns(&sub, "writer_backstop"),
                2,
                "one backstop return per loan held"
            );
            assert_eq!(returns(&sub, "dismiss"), 0);
            assert_eq!(
                view(&arena, lender),
                kids,
                "the lender has its children back"
            );
            assert_eq!(arena.state(kids[0]), NodeState::Live);
            assert!(!arena.lifecycle.any_loan());
        });
    }

    /// "Severed while lent: the loan ends first" — the public
    /// `WidgetArena::remove` of a lent node: no panic, the loan ends, the
    /// lender's declaration forgets it.
    #[test]
    fn a_severed_lent_node_ends_its_loan_first_through_the_backstop() {
        crate::runtime::tests_support::on_main(|| {
            let (mut arena, lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[1], borrower);
            let sub = TestSubscriber::install();
            let _ = arena.remove(kids[1]);
            assert_eq!(returns(&sub, "writer_backstop"), 1);
            assert!(view(&arena, borrower).is_empty());
            assert_eq!(
                declared(&arena, lender),
                vec![kids[0], kids[2]],
                "the LENDER forgets it, not the borrower"
            );
            assert!(!arena.lifecycle.any_loan() && arena.parent_of(kids[1]).is_none());
        });
    }

    #[test]
    fn a_lent_nodes_own_drop_ends_its_loan() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, _lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[1], borrower);
            arena.enqueue_drop(kids[1]);
            assert!(
                view(&arena, borrower).is_empty(),
                "the dropped node left its borrower"
            );
            assert_eq!(arena.state(kids[1]), NodeState::Dropping);
            assert!(!arena.lifecycle.any_loan());
        });
    }

    #[test]
    fn a_runtime_teardown_returns_silently() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, _lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[1], borrower);
            arena.lifecycle.tearing_down.set(true);
            let sub = TestSubscriber::install();
            arena.enqueue_drop(borrower);
            assert_eq!(returns(&sub, "writer_backstop"), 0);
            assert!(!arena.lifecycle.any_loan());
        });
    }

    /// The public door refuses every invalid loan, typed, before the writer.
    #[test]
    fn the_door_refuses_each_invalid_loan_with_its_reason() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            // lender L: [x (with child x1), a]; root R: [m: [y]].
            let (lender, _) = arena.insert_dyn(Box::new(parent(vec![
                Box::new(parent(leaves(1))),
                Box::new(Leaf),
            ])));
            let (root2, _) = arena.insert_dyn(Box::new(parent(vec![Box::new(parent(leaves(1)))])));
            let [x, a] = view(&arena, lender)[..] else {
                panic!()
            };
            let x1 = view(&arena, x)[0];
            let m = view(&arena, root2)[0];
            let y = view(&arena, m)[0];
            let parent_before = arena.parent_of(x);
            assert_eq!(arena.check_loan(x, x), Err(LoanRefused::SelfLoan));
            assert_eq!(
                arena.check_loan(x, x1),
                Err(LoanRefused::OwnSubtree),
                "a borrower inside the child"
            );
            assert_eq!(arena.check_loan(a, lender), Err(LoanRefused::ToItsLender));
            assert_eq!(arena.check_loan(lender, y), Err(LoanRefused::Root));
            assert_eq!(
                arena.parent_of(x),
                parent_before,
                "a refused loan changes nothing"
            );
            assert_eq!(arena.lend(x, y), Outcome::Changed);
            assert_eq!(arena.check_loan(x, m), Err(LoanRefused::AlreadyLent));
            // A cycle ACROSS two loans: x now sits under y; lending y's
            // ancestor m to x1 (under x) would close m → y → x → x1 → m.
            assert_eq!(
                arena.check_loan(m, x1),
                Err(LoanRefused::OwnSubtree),
                "the walk follows live loans"
            );
            let (ghost, _) = arena.insert_dyn(Box::new(Leaf));
            let _ = arena.remove(ghost);
            assert_eq!(arena.check_loan(ghost, y), Err(LoanRefused::Absent));
        });
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "lent twice")]
    fn lending_a_lent_node_again_inside_the_crate_is_illegal() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, _lender, kids, borrower) = fixture();
            let _ = arena.lend(kids[1], borrower);
            let _ = arena.lend(kids[1], borrower);
        });
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "lent into its own subtree")]
    fn lending_into_its_own_subtree_inside_the_crate_is_illegal() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let (lender, _) = arena.insert_dyn(Box::new(parent(vec![Box::new(parent(leaves(1)))])));
            let x = view(&arena, lender)[0];
            let x1 = view(&arena, x)[0];
            let _ = arena.lend(x, x1);
        });
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "returned without a loan")]
    fn returning_an_unlent_node_is_illegal() {
        crate::runtime::tests_support::on_main(|| {
            let (arena, _lender, kids, _borrower) = fixture();
            let _ = arena.return_lent(kids[1]);
        });
    }
}

// Private allocator controls belong to the existing arena lib-test target.
#[cfg(test)]
mod w606b8_partition_private {
    //! Private allocator controls compiled as a module of the existing widget lib test target.
    use super::{IdSource, WidgetArena};
    use crate::{PaintCtx, Renderable, StyleProps, Widget};
    use openapp_geo::Size;
    use std::sync::atomic::AtomicU64;
    struct Leaf;
    impl Renderable for Leaf {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Leaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size {
                width: 1.0,
                height: 1.0,
            }))
        }
        fn style_properties(&self) -> Option<&StyleProps> {
            None
        }
    }
    #[test]
    fn ordinary_ids_keep_their_original_low_partition() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let first = arena.insert_dyn(Box::new(Leaf)).0;
            let second = arena.insert_dyn(Box::new(Leaf)).0;
            assert!(first.raw().get() < second.raw().get());
            assert!(second.raw().get() < WidgetArena::DETACHED_BIT);
            // A second live arena shares the counter: its ids are new.
            let mut other = WidgetArena::new();
            let third = other.insert_dyn(Box::new(Leaf)).0;
            assert!(third.raw().get() > second.raw().get());
            assert!(arena.get(third).is_none(), "another arena's id is not here");
        });
    }
    #[test]
    fn a_throwaway_arena_mints_in_the_detached_partition() {
        crate::runtime::tests_support::on_main(|| {
            let id = crate::build_arena::detached_build(|| crate::WidgetApp::root(Leaf).id());
            assert_ne!(id.raw().get() & WidgetArena::DETACHED_BIT, 0);
        });
    }
    #[test]
    fn an_exhausted_ordinary_counter_refuses_before_allocating_a_detached_slot() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let near_the_end: &'static AtomicU64 =
                Box::leak(Box::new(AtomicU64::new(WidgetArena::DETACHED_BIT - 1)));
            arena.id_source = IdSource::Live(near_the_end);
            let last = arena.insert_dyn(Box::new(Leaf)).0;
            assert_eq!(last.raw().get(), WidgetArena::DETACHED_BIT - 1);
            let before = arena.len();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                arena.insert_dyn(Box::new(Leaf))
            }));
            assert!(
                result.is_err(),
                "ordinary allocation must refuse at the partition boundary"
            );
            assert_eq!(arena.len(), before, "refusal allocates no ghost slot");
        });
    }
}

#[cfg(test)]
#[path = "subtree_visibility_tests.rs"]
mod subtree_visibility_tests;

/// A scroll offset as a controller holds it.
pub(crate) type ScrollOffset = openapp_geo::space::Point<openapp_geo::space::Content>;

/// The scroll offsets a self-painting node reads scoped, and the bands its
/// last paint declared.
#[derive(Clone, Default)]
pub(crate) struct ScopedScroll {
    /// Each offset read, with its value when a frame last looked.
    pub(crate) sources: Vec<(ReadSignal<ScrollOffset>, ScrollOffset)>,
    pub(crate) bands: Vec<ScrollBand>,
}

/// One rectangle of a self-painting node whose content moves as a block when
/// the offset it follows changes.
#[derive(Clone)]
pub(crate) struct ScrollBand {
    pub(crate) index: u8,
    /// Which of the node's sources it follows.
    pub(crate) source: usize,
    /// How its content moves per unit of offset on each axis: `-1` against
    /// the offset, `0` not at all, `1` with it (mirrored content).
    pub(crate) motion: (i8, i8),
    /// Its clip, in the frame the node paints in.
    pub(crate) clip: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    /// Where its content sat, in device pixels, when its pixels were last
    /// brought up to date.
    pub(crate) shown: (i32, i32),
}

impl ScrollBand {
    /// `offset` in device pixels, to the nearest whole one: banded content
    /// sits on the pixel grid, so that a scroll step is a move of pixels
    /// however small the step. An offset below zero counts as zero.
    pub(crate) fn device(offset: ScrollOffset, scale: f32) -> (i32, i32) {
        let scale = Self::scale(scale);
        (
            (offset.x.max(0.0) * scale).round() as i32,
            (offset.y.max(0.0) * scale).round() as i32,
        )
    }

    /// `offset` as banded content is placed by it: [`Self::device`], back in
    /// the offset's own unit.
    pub(crate) fn snapped(offset: ScrollOffset, scale: f32) -> ScrollOffset {
        let (x, y) = Self::device(offset, scale);
        let scale = Self::scale(scale);
        ScrollOffset::new(x as f32 / scale, y as f32 / scale)
    }

    fn scale(scale: f32) -> f32 {
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    }

    /// Where content with `motion` sits at `offset`, in device pixels.
    pub(crate) fn placed(motion: (i8, i8), offset: ScrollOffset, scale: f32) -> (i32, i32) {
        let (x, y) = Self::device(offset, scale);
        (i32::from(motion.0) * x, i32::from(motion.1) * y)
    }

    /// The band's key in the ink log: the node's id with the band's number
    /// above it, which no node id reaches.
    pub(crate) fn key(&self, id: WidgetId) -> u64 {
        id.raw().get() | (u64::from(self.index) + 1) << 56
    }
}
