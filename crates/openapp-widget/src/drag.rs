//! Typed drag lifecycle and the existing ghost renderer. Source/reception are
//! declared once through MountCtx with DragSourceDecl / DropDecl.

use std::any::TypeId;
use std::marker::PhantomData;

use openapp_geo::{Point, Size};
use openapp_paint::Color;

/// Chooses the cursor preview for a mounted [`DragSourceDecl`](crate::DragSourceDecl). The runtime paints
/// the default or declared preview; `Own` lets the source paint its own feedback.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DragGhost {
    /// The translucent default: a rect of the source's size in the theme's
    /// `selection` colour at [`DEFAULT_DRAG_PREVIEW_OPACITY`].
    Default,
    /// The source's own preview.
    Declared(DragPreview),
    /// The source paints its own in-flight feedback (a reorderable row that
    /// lifts and follows the cursor): the runtime paints no ghost.
    Own,
}

/// Visual preview rendered at the cursor during a drag.
///
/// Representation: a `bounds: Size` extent + a solid
/// `tint: Color` + an `opacity: f32` blend factor. The runtime paints
/// a translucent rect of size `bounds`, centered on the cursor offset
/// by [`position_offset`](Self::position_offset), tinted with `tint`,
/// at `opacity` alpha multiplier, so the preview paints itself.
///
/// `#[non_exhaustive]`, so a richer preview can be added without a
/// breaking change.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DragPreview {
    /// Offset from the cursor where the preview is anchored. Default
    /// `(0, 0)` (preview centered on the cursor). Negative offsets
    /// place the preview above/left of the cursor.
    pub position_offset: Point,
    /// Physical-pixel extent of the preview rect.
    pub bounds: Size,
    /// Solid tint color (the runtime paints a filled rect of this
    /// color × `opacity`).
    pub tint: Color,
    /// Opacity multiplier in `[0.0, 1.0]`. Values outside the range
    /// are clamped by the runtime at paint time.
    pub opacity: f32,
}

impl DragPreview {
    /// Construct a `DragPreview` with the given bounds + tint at full
    /// opacity, anchored at the cursor (no position offset).
    pub fn new(bounds: Size, tint: Color) -> Self {
        Self {
            position_offset: Point::new(0.0, 0.0),
            bounds,
            tint,
            opacity: 1.0,
        }
    }

    /// Replace the position offset. Builder chain.
    pub fn with_offset(mut self, offset: Point) -> Self {
        self.position_offset = offset;
        self
    }

    /// Replace the opacity multiplier. Builder chain. Values are
    /// clamped to `[0.0, 1.0]` at paint time; this setter does NOT
    /// clamp eagerly so a future off-screen-blur path can interpret
    /// out-of-range values differently.
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

/// Drag-event lifecycle delivered to [`crate::Runtime::dispatch_drag_event`].
///
/// The generic `T` parameter is the payload type. A single in-flight
/// drag of type `T` flows through this sequence:
///
/// 1. [`DragEvent::Start`] — created from a source widget's
///    the mounted source snapshot snapshot. Runtime enters active-drag
///    state.
/// 2. [`DragEvent::Over`] (1..N times) — cursor moves; runtime
///    hit-tests + computes `accepted` per target's the mounted placement resolver.
/// 3. [`DragEvent::Drop`] OR [`DragEvent::Cancel`] — runtime exits
///    active-drag state. On Drop, the matching target's
///    the mounted drop callback is invoked.
///
/// Exhaustive (policy P1): a variant a future revision adds (e.g.
/// `DragEnter` / `DragLeave` per-target events) is a compile error in the
/// consumer match.
#[derive(Debug)]
pub enum DragEvent<T: 'static> {
    /// A new drag has started. Carries the source widget's id, the
    /// snapshotted payload value, and the cursor position at start.
    Start {
        /// Originating widget id (the a typed source declaration impl).
        source_id: openapp_geo::WidgetId,
        /// The typed payload snapshotted from the mounted source snapshot.
        payload: T,
        /// Cursor position (window-local; the orchestrator-level seam
        /// translates screen-space cursor to per-window coordinates).
        cursor: Point,
    },
    /// Cursor has moved. Runtime emits this each frame the active drag
    /// is in flight; consumers do not synthesize Over events directly.
    Over {
        /// Latest cursor position (window-local).
        cursor: Point,
    },
    /// User released the drag at `cursor`. Runtime hit-tests once more,
    /// matches against a candidate a typed drop declaration via the runtime's
    /// internal typed-channel, and invokes
    /// the mounted drop callback if the candidate accepts.
    Drop {
        /// Final cursor position at release.
        cursor: Point,
    },
    /// Drag aborted (Esc, focus loss, programmatic cancel). Runtime
    /// clears active-drag state WITHOUT invoking any
    /// the mounted drop callback.
    Cancel,
}

/// Internal active-drag carrier. Private to `openapp-widget`; the
/// public API surface has NO `dyn Any`.
///
/// Stores the typed payload `T` directly (no erasure). The runtime's
/// public typed entry point [`crate::Runtime::dispatch_drag_event`] is
/// generic over `T`; the in-flight drag carries the same `T` for the
/// lifetime of the drag. Across `Start → Over* → Drop`, the payload
/// `T` is moved into the [`ActiveDrag<T>`] slot at Start, observed by
/// reference during Over, and moved out at Drop into the matching
/// target's the mounted drop callback. No transmute, no `Any`.
///
/// **TypeId witness.** [`ActiveDrag::type_id_of_payload`] records
/// `TypeId::of::<T>()` so a downstream caller that needs to ask "is
/// the current drag a `T`-typed drag?" without naming `T` can compare
/// TypeIds. This is the ONLY type-erasure-shaped surface in the
/// module, and it's a TypeId comparison — NOT a downcast.
pub(crate) struct ActiveDrag<T: 'static> {
    /// Originating widget id.
    pub(crate) source_id: openapp_geo::WidgetId,
    /// The typed payload. `Option` because [`Drop`] takes the value out
    /// before invoking the target's `on_drop` — between the
    /// `payload.take().unwrap()` and the slot's clear the field is
    /// `None`. Outside of that single-statement window, the field is
    /// always `Some` for the lifetime of the active drag.
    pub(crate) payload: Option<T>,
    /// Cursor position at the most recent Over (or Start, if no Over
    /// has fired yet). Used by the cross-window forwarding seam to
    /// detect window-boundary crossings.
    pub(crate) last_cursor: Point,
    /// Marker so `T` participates in the type system even when
    /// `payload` is `None` between take + clear. Belt-and-suspenders
    /// — Rust's variance + drop check would catch a `'static` violation
    /// anyway, but the marker makes the carrier's type-parameter
    /// dependency explicit + nudges future maintainers reading the
    /// field list.
    pub(crate) _marker: PhantomData<T>,
}

/// **Pre-threshold drag intent.**
///
/// Set on `UiEvent::MouseDown` over a hit-tested widget that has a
/// registered [`crate::MountCtx::drag_source] entry
/// (i.e., a widget that impls a typed source declaration). The
/// runtime stores the press position + the widget id; on subsequent
/// `UiEvent::MouseMove` the runtime computes the Manhattan distance
/// between `press_pos` and the cursor — once it exceeds
/// [`DRAG_THRESHOLD_PX`], the pending intent promotes to an
/// in-flight drag (the runtime invokes the registered
/// payload-snapshot closure with `press_pos` and dispatches
/// `DragEvent::Start`).
///
/// A pure click (MouseDown→MouseUp without crossing the threshold)
/// clears `pending_drag` without dispatching any DragEvent. This is
/// the load-bearing reason the threshold matters: small mouse jitter
/// during a click MUST NOT originate a drag.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingDrag {
    /// Window-local press position recorded at MouseDown time.
    pub(crate) press_pos: openapp_geo::Point,
    /// The arena widget id hit-tested at the press position. The
    /// runtime re-looks-up the registered drag-source entry by this
    /// id at threshold-cross time (it does NOT cache the closure to
    /// avoid lifetime entanglement with the arena's interior
    /// mutability).
    pub(crate) widget_id: openapp_geo::WidgetId,
}

/// **In-flight drag state on the runtime.**
///
/// Set when [`PendingDrag`] promotes past the 4-px Manhattan
/// threshold. The runtime emits `DragEvent::Start` at that moment;
/// subsequent MouseMove events emit `DragEvent::Over`; the matching
/// MouseUp emits `DragEvent::Drop`.
///
/// The typed payload itself lives in
/// [`crate::Runtime::active_drag_payload`] (the
/// `(TypeId, Box<dyn Any>)` carrier). This struct holds only the
/// non-payload state — the source widget id (for the cancel arm)
/// and the last cursor (for cross-window-boundary detection at the
/// orchestrator-level seam).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RuntimeActiveDrag {
    /// The originating widget id. Read by the cancel arm
    /// ([`crate::Runtime::cancel_internal_drag`], main-green C3) to route the
    /// terminal `InternalDragCancelled` to the drag SOURCE's ancestor chain
    /// rather than a fresh cursor hit-test that a mid-drag popup could steal.
    pub(crate) source_id: openapp_geo::WidgetId,
    /// Most-recent cursor position (window-local). Updated on every
    /// `Over` emit; the ghost paints here.
    pub(crate) last_cursor: openapp_geo::Point,
    /// The source's ghost, read ONCE at drag start and
    /// resolved there ([`DragGhost::resolve`]); `None` paints nothing.
    pub(crate) preview: Option<DragPreview>,
}

/// The documented translucent default preview's opacity:
/// a [`DragGhost::Default`] source drags a rect of its own
/// size in the theme's `selection` colour at this opacity.
pub const DEFAULT_DRAG_PREVIEW_OPACITY: f32 = 0.35;

impl DragGhost {
    /// The preview this ghost paints: the declared one, the translucent
    /// default sized like the source (`source_size`) in `theme`'s
    /// `selection`, or none when the source paints its own feedback.
    /// `theme` is the source's — its nearest `with_theme` scope, else its
    /// window's.
    pub(crate) fn resolve(
        self,
        source_size: Size,
        theme: &openapp_style::Theme,
    ) -> Option<DragPreview> {
        match self {
            DragGhost::Default => Some(
                DragPreview::new(source_size, theme.selection)
                    .with_opacity(DEFAULT_DRAG_PREVIEW_OPACITY),
            ),
            DragGhost::Declared(preview) => Some(preview),
            DragGhost::Own => None,
        }
    }
}

impl RuntimeActiveDrag {
    /// The ghost's window rect (`None` when it paints nothing): the resolved
    /// preview's extent centred on the cursor + its offset, the offset's x
    /// mirrored under a right-to-left window (a logical offset; the
    /// preview's own content is not mirrored). The ONE geometry the paint
    /// and the damage both read.
    pub(crate) fn ghost_rect(&self, rtl: bool) -> Option<openapp_geo::Rect> {
        let preview = self.preview?;
        let (bounds, offset) = (preview.bounds, preview.position_offset);
        let dx = if rtl { -offset.x } else { offset.x };
        let cx = self.last_cursor.x + dx;
        let cy = self.last_cursor.y + offset.y;
        Some(openapp_geo::Rect::new(
            cx - bounds.width * 0.5,
            cy - bounds.height * 0.5,
            bounds.width,
            bounds.height,
        ))
    }
}

/// **Manhattan-distance drag-start threshold (logical pixels).**
///
/// Matches the macOS HIG drag convention. Set deliberately low (4) so
/// the user does NOT have to drag far before the visual feedback
/// kicks in; set deliberately above 0 so a pure click with sub-pixel
/// mouse jitter does NOT erroneously originate a drag.
///
/// Comparison is strict-greater-than: `dx.abs() + dy.abs() > 4.0`
/// promotes; `== 4.0` does NOT promote (the user is still in
/// click-tolerance territory). The single-direction promotion
/// boundary is therefore "the user moved at least 5 logical pixels
/// from the press position along a single axis," which is the
/// standard macOS convention.
///
/// **One source for the click tolerance**: the runtime's
/// drag-promote rule and the text editors' click rule (`openapp-widgets`
/// `caret_edit::ClickTolerance` — a press released inside it is a click and
/// never extends a selection) read this same constant, with the same
/// strict-greater-than comparison. Hence `pub`; do not mint a second one.
pub const DRAG_THRESHOLD_PX: f32 = 4.0;

impl<T: 'static> ActiveDrag<T> {
    /// Create a new active-drag carrier at drag-start time.
    pub(crate) fn new(source_id: openapp_geo::WidgetId, payload: T, cursor: Point) -> Self {
        Self {
            source_id,
            payload: Some(payload),
            last_cursor: cursor,
            _marker: PhantomData,
        }
    }

    /// Stable type-id witness for the carried payload. The runtime
    /// uses this to log + assert the typed-channel invariant in
    /// debug builds.
    pub(crate) fn type_id_of_payload() -> TypeId {
        TypeId::of::<T>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Smoke check: the trait pair is object-safe for unsized usage
    // (necessary for the future arena-side `Box<dyn ErasedDragSource>`
    // storage path the TYPE_ID note enumerates). The structural
    // witness for the typed pair-matching gate is the `trybuild`
    // compile-fail UI test under `crates/openapp-widget/tests/ui/`;
    // this inline test just pins the trait shape.

    // SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=DragPreview::new + with_offset + with_opacity builder chain produces a value with the expected field state — pins the public API surface against a regression that drops a builder method
    #[test]
    fn drag_preview_builder_constructs_expected_state() {
        let preview = DragPreview::new(
            Size {
                width: 120.0,
                height: 30.0,
            },
            Color::rgb(0x80, 0x80, 0x80),
        )
        .with_offset(Point::new(5.0, -10.0))
        .with_opacity(0.5);

        assert_eq!(preview.bounds.width, 120.0);
        assert_eq!(preview.bounds.height, 30.0);
        assert_eq!(preview.position_offset.x, 5.0);
        assert_eq!(preview.position_offset.y, -10.0);
        assert!((preview.opacity - 0.5).abs() < f32::EPSILON);
    }

    // SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=ActiveDrag::type_id_of_payload distinguishes distinct T's via TypeId equality (NOT a downcast) — pins D7 BINDING that pair-matching uses TypeId comparison not Any::downcast
    #[test]
    fn active_drag_type_id_distinguishes_payload_types() {
        // The `u64` field is intentionally never read inside the
        // test body — the test exercises `TypeId::of::<T>()` which
        // depends only on the type name, not the field contents.
        #[allow(dead_code)]
        #[derive(Debug)]
        struct NoteId(u64);
        #[allow(dead_code)]
        #[derive(Debug)]
        struct TabId(u64);

        let note_type_id = ActiveDrag::<NoteId>::type_id_of_payload();
        let tab_type_id = ActiveDrag::<TabId>::type_id_of_payload();

        assert_ne!(
            note_type_id, tab_type_id,
            "TypeId::of distinguishes NoteId and TabId at the typed-channel gate"
        );
        assert_eq!(
            note_type_id,
            TypeId::of::<NoteId>(),
            "ActiveDrag<NoteId>::type_id_of_payload returns TypeId::of::<NoteId>()"
        );
    }
}
