//! Private child adoption for the four signal-owned popup triggers.
//! Stores only the host node's identity; PopupWhen/Runtime own popup lifetime.
use openapp_geo::WidgetId;
use std::cell::Cell;
#[derive(Default)]
pub(crate) struct OwnerPopup {
    host: Cell<Option<WidgetId>>,
}
impl OwnerPopup {
    pub(crate) fn registered(&self) -> bool {
        self.host.get().is_some()
    }
    pub(crate) fn register(
        &self,
        arena: &mut openapp_widget::WidgetArena,
        host: openapp_widget::PopupWhen,
    ) {
        assert!(!self.registered());
        self.host.set(Some(arena.insert_dyn(Box::new(host)).0));
    }
    pub(crate) fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.host.get());
    }
    pub(crate) fn forget(&self, id: WidgetId) {
        if self.host.get() == Some(id) {
            self.host.set(None);
        }
    }
    pub(crate) fn contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.registered().then(|| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }
    pub(crate) fn placement(&self, width: f32) -> Option<openapp_widget::StructuralPlacement> {
        self.host.get().map(|id| {
            openapp_widget::StructuralPlacement::new(vec![
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    // The host occupies no height, but keeps a full cross-axis allocation.
                    openapp_geo::space::Rect::new(0.0, 0.0, width, 0.0),
                ),
            ])
        })
    }
}
