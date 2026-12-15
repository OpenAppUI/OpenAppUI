//! Reusable composite focus policy over the runtime's eligible members.
use openapp_geo::{Orientation, WidgetId};
use openapp_widget::{EventCtx, EventResult, UiEvent, Widget, WidgetHandle};
use std::cell::{Cell, RefCell};

/// Keyboard memory for a composite control. The runtime remains the sole owner
/// of focus, visibility, disabled-member filtering and nested group membership.
/// Delegate `Widget::roving_tab_stop` to [`Self::tab_stop`] and your key handler
/// to [`Self::handle`]. Filter custom membership before calling `tab_stop`.
pub struct RovingFocus {
    index: Cell<usize>,
    orientation: Orientation,
    wrap: bool,
}
impl RovingFocus {
    /// Create an arrow-key group. Tab enters once, then leaves the group.
    pub fn new(orientation: Orientation) -> Self {
        Self {
            index: Cell::new(0),
            orientation,
            wrap: true,
        }
    }
    /// Whether arrow navigation wraps at the ends; defaults to true.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
    /// Remember the focused eligible member, or clamp remembered position.
    /// An empty member slice is the runtime's declaration query.
    pub fn tab_stop(&self, focused: Option<WidgetId>, members: &[WidgetId]) -> usize {
        if members.is_empty() {
            return self.index.get();
        }
        let index = focused
            .and_then(|id| members.iter().position(|m| *m == id))
            .unwrap_or_else(|| self.index.get().min(members.len() - 1));
        self.index.set(index);
        index
    }
    /// Handle arrows/Home/End using the shared collection cursor. Accelerator
    /// and Alt chords pass through. Horizontal arrows follow layout direction.
    ///
    /// Returns [`EventResult::Handled`] when it moved the focus to another
    /// member, and [`EventResult::Ignored`] otherwise: for any other event or
    /// key, and whenever the runtime gave no members
    /// ([`EventCtx::roving_focus_members`] is empty). The runtime gives members
    /// only while it delivers a key to a focused widget inside a subtree whose
    /// widget declares the group through `Widget::roving_tab_stop`. With an
    /// event context built by hand, or when no ancestor declares the group,
    /// every key is ignored and nothing moves.
    pub fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let UiEvent::KeyDown { key, modifiers, .. } = event else {
            return EventResult::Ignored;
        };
        if modifiers.accelerator_class() || modifiers.alt {
            return EventResult::Ignored;
        }
        let key = if self.orientation == Orientation::Horizontal {
            ctx.direction().horizontal_key(key)
        } else {
            key.clone()
        };
        let Some(step) = crate::row_cursor::RowStep::for_axis_key(&key, self.orientation) else {
            return EventResult::Ignored;
        };
        let members = ctx.roving_focus_members().to_vec();
        if members.is_empty() {
            return EventResult::Ignored;
        }
        let current = self.tab_stop(ctx.target(), &members);
        let focus = RefCell::new(ctx);
        let cursor = crate::row_cursor::RowCursor::bind(
            |_| Some(current),
            |next| {
                if let Some(index) = next {
                    self.index.set(index);
                    focus
                        .borrow_mut()
                        .request_focus(WidgetHandle::<dyn Widget>::from_id(members[index]));
                }
            },
            self.wrap,
        );
        cursor.step(
            &crate::row_cursor::IndexRows(members.len()),
            step,
            1,
            |_| true,
        );
        EventResult::Handled
    }
}
