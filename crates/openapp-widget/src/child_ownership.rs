//! Child adoption and ownership transitions shared by framework composites.
use crate::{build_arena::Child, LayoutStyle, Widget, WidgetArena};

/// A composite's child is empty, pending as a value, or referenced in its arena.
/// Mounted widget values belong to the arena; dropping a slot does not remove
/// arena nodes. Use the runtime's normal teardown path to remove mounted widgets.
pub struct ChildSlot<W: Widget = Box<dyn Widget>>(SlotState<W>);
enum SlotState<W> {
    Empty,
    Pending(W),
    Mounted(Child),
}
impl<W: Widget> Default for ChildSlot<W> {
    fn default() -> Self {
        Self(SlotState::Empty)
    }
}
impl<W: Widget> ChildSlot<W> {
    /// Adopt a typed widget under the current construction session.
    pub fn adopt(widget: W) -> Self {
        match adopt_at_construction(widget) {
            Ok((child, _)) => Self(SlotState::Mounted(child)),
            Err(widget) => Self(SlotState::Pending(widget)),
        }
    }
    /// Retain a value for an explicit deferred registration or detached path.
    pub fn deferred(widget: W) -> Self {
        Self(SlotState::Pending(widget))
    }
    /// Reference a child already inserted through the arena's registration funnel.
    pub fn mounted(child: Child) -> Self {
        Self(SlotState::Mounted(child))
    }
    /// The canonical mounted ID, when realized.
    pub fn id(&self) -> Option<crate::WidgetId> {
        self.child().map(Child::id)
    }
    /// The canonical typed mounted reference, when realized.
    pub fn child(&self) -> Option<Child> {
        match &self.0 {
            SlotState::Mounted(id) => Some(*id),
            _ => None,
        }
    }
    /// Read the pending value without confusing it with a mounted reference.
    pub fn pending(&self) -> Option<&W> {
        match &self.0 {
            SlotState::Pending(w) => Some(w),
            _ => None,
        }
    }
    /// Mutate configuration on a value that has not yet been mounted.
    pub fn pending_mut(&mut self) -> Option<&mut W> {
        match &mut self.0 {
            SlotState::Pending(w) => Some(w),
            _ => None,
        }
    }
    /// Whether this slot has no child in either ownership state.
    pub fn is_empty(&self) -> bool {
        matches!(self.0, SlotState::Empty)
    }
    /// Transfer a pending value out, leaving this slot empty. Mounted references
    /// stay intact; specialized registration code can install its result afterward.
    pub fn take_pending(&mut self) -> Option<W> {
        self.pending()?;
        match std::mem::replace(&mut self.0, SlotState::Empty) {
            SlotState::Pending(w) => Some(w),
            _ => unreachable!(),
        }
    }
    /// Transform pending configuration without touching a mounted reference.
    pub fn update_pending(&mut self, update: impl FnOnce(W) -> W) {
        if let Some(widget) = self.take_pending() {
            self.0 = SlotState::Pending(update(widget));
        }
    }
    /// Realize a pending child exactly once through the normal insertion funnel.
    pub fn realize(&mut self, arena: &mut WidgetArena) -> Option<crate::WidgetId> {
        if let Some(widget) = self.take_pending() {
            self.0 = SlotState::Mounted(Child::new(arena.insert_dyn(widget.into_boxed_widget()).0));
        }
        self.id()
    }
    /// Forget only the matching mounted reference. Returns whether it was removed.
    pub fn forget(&mut self, id: crate::WidgetId) -> bool {
        if self.id() != Some(id) {
            return false;
        }
        self.0 = SlotState::Empty;
        true
    }
    /// Clear the slot, dropping a pending value or releasing a mounted reference.
    pub fn clear(&mut self) {
        if let SlotState::Mounted(old) = std::mem::replace(&mut self.0, SlotState::Empty) {
            drop_displaced(old);
        }
    }
    /// **Replace the child** with `widget` (adopted as
    /// [`Self::adopt`]). A displaced MOUNTED child is queued for the arena's
    /// deferred drop (drained at the top of the next tick), so a replaced child
    /// never stays in the arena without a parent; a displaced pending value is
    /// simply dropped.
    pub fn replace(&mut self, widget: W) {
        self.clear();
        *self = Self::adopt(widget);
    }
}
impl ChildSlot {
    /// Adopt an arbitrary concrete widget into an erased child slot.
    pub fn new(widget: impl Widget) -> Self {
        Self::adopt(widget.into_boxed_widget())
    }
}

/// Ordered composite children with one centralized realization policy.
/// A mounted prefix may coexist with a pending suffix during construction; once
/// a suffix exists, later appends remain pending. Mounted IDs stay contiguous for
/// allocation-free layout/paint access. Consumers cannot mutate the two halves.
#[derive(Default)]
pub struct ChildList(ListState);
#[derive(Default)]
enum ListState {
    #[default]
    Empty,
    Mounted(Vec<crate::WidgetId>),
    Pending {
        prefix: Vec<crate::WidgetId>,
        values: Vec<Box<dyn Widget>>,
    },
}
impl ChildList {
    /// Create an empty ordered child collection.
    pub fn new() -> Self {
        Self::default()
    }
    /// Mounted IDs in declaration order, with no per-read allocation.
    pub fn ids(&self) -> &[crate::WidgetId] {
        match &self.0 {
            ListState::Empty => &[],
            ListState::Mounted(ids) => ids,
            ListState::Pending { prefix, .. } => prefix,
        }
    }
    /// Typed references in declaration order, without allocating a new buffer.
    pub fn references(&self) -> impl ExactSizeIterator<Item = Child> + '_ {
        self.ids().iter().copied().map(Child::new)
    }
    /// The not-yet-realized suffix, in declaration order.
    pub fn pending(&self) -> &[Box<dyn Widget>] {
        match &self.0 {
            ListState::Pending { values, .. } => values,
            _ => &[],
        }
    }
    /// Total logical child count, including the pending suffix.
    pub fn len(&self) -> usize {
        self.ids().len() + self.pending().len()
    }
    /// Whether neither mounted nor pending children exist.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Append an arbitrary widget using the collection's adoption policy.
    pub fn push(&mut self, widget: impl Widget) {
        let widget = widget.into_boxed_widget();
        if let ListState::Pending { values, .. } = &mut self.0 {
            values.push(widget);
            return;
        }
        match adopt_at_construction(widget) {
            Ok((child, _decl)) => {
                self.push_mounted(child);
            }
            Err(widget) => {
                let prefix = match std::mem::take(&mut self.0) {
                    ListState::Mounted(ids) => ids,
                    ListState::Empty => Vec::new(),
                    _ => unreachable!(),
                };
                self.0 = ListState::Pending {
                    prefix,
                    values: vec![widget],
                };
            }
        }
    }
    /// Append an already mounted reference after any deferred work was realized.
    /// This is used by composites whose specialized registration inserts chrome.
    pub fn push_mounted(&mut self, child: Child) {
        match &mut self.0 {
            ListState::Empty => self.0 = ListState::Mounted(vec![child.id()]),
            ListState::Mounted(ids) => ids.push(child.id()),
            ListState::Pending { .. } => {
                panic!("realize pending children before appending a mounted reference")
            }
        }
    }
    /// Realize every pending child once through the arena's insertion funnel.
    pub fn realize(&mut self, arena: &mut WidgetArena) {
        self.realize_with(arena, |_, _, _| {});
    }
    /// Realize and expose each newly mounted child's captured declaration to the
    /// composite's metadata/registration policy. Existing references are untouched.
    pub fn realize_with(
        &mut self,
        arena: &mut WidgetArena,
        mut mounted: impl FnMut(&mut WidgetArena, Child, LayoutStyle),
    ) {
        let ListState::Pending { .. } = &self.0 else {
            return;
        };
        let ListState::Pending { prefix, values } = std::mem::take(&mut self.0) else {
            unreachable!()
        };
        self.0 = ListState::Mounted(prefix);
        for value in values {
            let (child, decl) = insert_adopted(arena, value);
            self.push_mounted(child);
            mounted(arena, child, decl);
        }
    }
    /// Forget a mounted child and return its previous position for aligned metadata.
    pub fn forget(&mut self, child: crate::WidgetId) -> Option<usize> {
        let ids = match &mut self.0 {
            ListState::Empty => return None,
            ListState::Mounted(ids) => ids,
            ListState::Pending { prefix, .. } => prefix,
        };
        let index = ids.iter().position(|id| *id == child)?;
        ids.remove(index);
        Some(index)
    }
    /// Drop pending values and release mounted references. Arena teardown remains
    /// the responsibility of the normal runtime lifecycle.
    pub fn clear(&mut self) {
        self.0 = ListState::Empty;
    }
    /// **Empty the list for a replacement**: every mounted child
    /// is queued for the arena's deferred drop (as [`ChildSlot::replace`]
    /// drops its displaced child) and pending values are dropped, so the
    /// children a replacing door discards never stay in the arena without a
    /// parent.
    pub fn discard(&mut self) {
        for child in self.references().collect::<Vec<_>>() {
            drop_displaced(child);
        }
        self.0 = ListState::Empty;
    }
}

/// Queue a displaced, already-adopted child for the deferred drop of the build
/// arena it was adopted into. A mounted reference exists only because a build
/// session adopted it, so the session is still the ambient one when a builder
/// displaces it; a displacement outside it, or inside the arena's own insertion
/// funnel, is a misuse and panics rather than leaking the node.
fn drop_displaced(child: Child) {
    let Some(cx) = crate::build_arena::current_build_arena() else {
        panic!(
            "a mounted child was displaced outside a build session — replace a \
             child inside the session that adopted it"
        );
    };
    let Ok(arena) = cx.try_borrow() else {
        panic!(
            "a mounted child was displaced inside the arena's insertion funnel — \
             replace children while building, not while registering"
        );
    };
    arena.enqueue_drop(child.id());
}

fn adopt_at_construction<W: crate::Widget>(
    child: W,
) -> Result<(crate::build_arena::Child, crate::LayoutStyle), W> {
    let Some(cx) = crate::build_arena::current_build_arena() else {
        panic_outside_build_session(child.type_name());
    };
    match cx.try_borrow_mut() {
        Ok(mut arena) => Ok(insert_adopted(&mut arena, child.into_boxed_widget())),
        // In-funnel (the arena is already mutably borrowed by the running
        // `insert_dyn` recursion) or a pending-mode detached session:
        // value-box pending path.
        Err(_) => Err(child),
    }
}

/// The outside-a-build-session panic: a container adopted a child with no
/// ambient build arena, so the child would have no tree to join. Silently
/// keeping the child as a loose value instead would hide the mistake.
fn panic_outside_build_session(type_name: &str) -> ! {
    panic!(
        "`{type_name}` adopted a child outside a build session (no build arena \
         is active on this thread). Widget trees are built inside a closure the \
         framework runs: `WidgetApp::new(|| ...)`, `WidgetApp::build`, \
         `WidgetApp::with_per_window_body`, `WidgetApp::with_detached`, or a \
         reactive builder such as `dynamic(..)` or `for_each(..)`."
    )
}

/// Shared insert step: run the funnel, then capture the declared sizing off
/// the CONCRETE inner widget the arena now holds (dyn dispatch — reading it
/// off the owned box before insertion would bind the `impl Widget for
/// Box<dyn Widget>` blanket's empty default; see `Stack::register_children`).
/// The caller's scoped `RefMut` is released when the caller's match arm
/// returns.
fn insert_adopted(
    arena: &mut crate::WidgetArena,
    child: Box<dyn Widget>,
) -> (crate::build_arena::Child, crate::LayoutStyle) {
    let (id, _handle) = arena.insert_dyn(child);
    let decl = arena.get(id).map(|w| w.layout_style()).unwrap_or_default();
    (crate::build_arena::Child::new(id), decl)
}
