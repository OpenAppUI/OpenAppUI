//! Ordinary test child adoption. This stores host identities only; the real
//! PopupWhen/Runtime controller owns every popup signal and ending.
use openapp_geo::{Size, WidgetId};
use openapp_widget::{
    OwnSize, PopupWhen, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    WidgetArena,
};
use std::cell::RefCell;
#[derive(Default)]
pub struct PopupChildren(RefCell<Vec<WidgetId>>);
impl PopupChildren {
    pub fn add(&self, arena: &mut WidgetArena, host: PopupWhen) {
        self.0.borrow_mut().push(arena.insert_dyn(Box::new(host)).0);
    }
    pub fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.0.borrow().iter().copied());
    }
    pub fn forget(&self, id: WidgetId) {
        self.0.borrow_mut().retain(|child| *child != id);
    }
    pub fn contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    pub fn placement(&self, own: Size) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.0
                .borrow()
                .iter()
                .map(|&id| {
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::new(0.0, 0.0, own.width, 0.0),
                    )
                })
                .collect(),
        ))
    }
}
