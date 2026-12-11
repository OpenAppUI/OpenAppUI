//! Opt-in, data-only observation through the existing headless painter tee.
use crate::Color;
use openapp_geo::space::{Rect, Window};
use std::{
    cell::{Ref, RefCell},
    rc::Rc,
};

/// One solid rectangle at the actual backend boundary, in logical native
/// window coordinates. `rect` is the CTM-mapped float envelope before clipping;
/// `clip` is the backend's device clip envelope normalized by actual DPI.
/// A rounded/path clip may cover fewer pixels than its rectangular envelope.
#[derive(Clone, Copy, Debug)]
pub struct NativeRectFill {
    /// Actual transformed rectangle, preserving fractional placement.
    pub rect: Rect<Window>,
    /// Actual native clip envelope, absent when the backend clip is empty.
    pub clip: Option<Rect<Window>>,
    /// Unchanged solid paint input, before compositing.
    pub color: Color,
}
impl NativeRectFill {
    /// Bounding intersection with the backend clip; not a claim about every
    /// pixel in a shaped clip or antialiased edge.
    pub fn clipped_rect(&self) -> Option<Rect<Window>> {
        self.clip.and_then(|clip| self.rect.intersection(clip))
    }
}

/// Harness-owned shared record. Attach before ticking, then borrow the plain
/// metadata after the tick. No callback, painter, canvas, frame or mapping door.
#[derive(Clone, Default)]
pub struct NativeFillProbe(Rc<RefCell<Vec<NativeRectFill>>>);
impl NativeFillProbe {
    /// Read recorded draw metadata after the harness tick.
    pub fn records(&self) -> Ref<'_, Vec<NativeRectFill>> {
        self.0.borrow()
    }
    pub(crate) fn push(&self, fill: NativeRectFill) {
        self.0.borrow_mut().push(fill);
    }
}
