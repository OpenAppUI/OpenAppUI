//! Named application hosts used only by native sheet policy witnesses.
#![allow(dead_code)]
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellRect};
use openapp_widgets::{SheetInteractionPolicy, SheetMoveCommand};
type PreparedMove = Box<dyn FnOnce(CellAddr)>;
type CutProjection = Box<dyn Fn(&Selection2D) -> Option<String>>;
pub struct Policy {
    cut: Option<CutProjection>,
    edit: Option<Box<dyn Fn(CellAddr) -> bool>>,
    action: Option<Box<dyn Fn(CellAddr) -> bool>>,
    context: Option<Box<dyn Fn() -> bool>>,
    movement: Option<Box<dyn Fn(CellRect) -> Option<PreparedMove>>>,
}
impl Policy {
    fn empty() -> Self {
        Self {
            cut: None,
            edit: None,
            action: None,
            context: None,
            movement: None,
        }
    }
    pub fn cut(f: impl Fn(&Selection2D) -> Option<String> + 'static) -> Self {
        Self {
            cut: Some(Box::new(f)),
            ..Self::empty()
        }
    }
    pub fn edit(f: impl Fn(CellAddr) -> bool + 'static) -> Self {
        Self {
            edit: Some(Box::new(f)),
            ..Self::empty()
        }
    }
    pub fn action(f: impl Fn(CellAddr) -> bool + 'static) -> Self {
        Self {
            action: Some(Box::new(f)),
            ..Self::empty()
        }
    }
    pub fn context(f: impl Fn() -> bool + 'static) -> Self {
        Self {
            context: Some(Box::new(f)),
            ..Self::empty()
        }
    }
    pub fn movement(f: impl Fn(CellRect) -> Option<PreparedMove> + 'static) -> Self {
        Self {
            movement: Some(Box::new(f)),
            ..Self::empty()
        }
    }
}
struct Move(PreparedMove);
impl SheetMoveCommand for Move {
    fn commit(self: Box<Self>, target: CellAddr) {
        (self.0)(target);
    }
}
impl SheetInteractionPolicy for Policy {
    fn cut(&self, selection: &Selection2D) -> Option<Option<String>> {
        self.cut.as_ref().map(|f| f(selection))
    }
    fn prepare_edit(&self, addr: CellAddr) -> bool {
        self.edit.as_ref().is_none_or(|f| f(addr))
    }
    fn prepare_cell_action(&self, addr: CellAddr) -> bool {
        self.action.as_ref().is_none_or(|f| f(addr))
    }
    fn prepare_context_menu(&self) -> Option<bool> {
        self.context.as_ref().map(|f| f())
    }
    fn prepare_move(&self, source: CellRect) -> Option<Box<dyn SheetMoveCommand>> {
        self.movement
            .as_ref()
            .and_then(|f| f(source))
            .map(|f| Box::new(Move(f)) as Box<dyn SheetMoveCommand>)
    }
}
