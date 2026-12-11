//! Immutable original embed geometry from the shared accepted native preparer.
use super::*;
/// Historical accepted geometry of one original embed. This is read-only data,
/// not a resize/restore authority; ask again after source/view/provider changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DocEmbedGeometry {
    block: BlockId,
    revision: u64,
    rect: Rect<Committed>,
    wrap: f32,
    zoom: f32,
}
impl DocEmbedGeometry {
    /// Original native block identity, never a page-copy identity.
    pub fn block(&self) -> BlockId {
        self.block
    }
    /// Source revision under the accepted preparation.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual display box in committed window coordinates, including placement.
    pub fn rect(&self) -> Rect<Committed> {
        self.rect
    }
    /// Actual receiving column/body width in native text units.
    pub fn wrap_width(&self) -> f32 {
        self.wrap
    }
    /// Zoom used to map native text dimensions into the committed rectangle.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }
}
impl RichDocAreaHandle {
    /// Observe the same current original embed box used by paint, native hit
    /// testing/resize and accessibility. Busy composition, a foreign/retired ID,
    /// missing placement or unavailable current preparation returns None. Source,
    /// pending input, native history and payload remain unchanged.
    pub fn embed_geometry(&self, block: BlockId) -> Option<DocEmbedGeometry> {
        if self.preedit.is_active() {
            return None;
        }
        let index = self
            .model
            .try_borrow_untracked()
            .ok()?
            .blocks()
            .position(|entry| entry.id() == block)?;
        self.with_geometry_query(|core| {
            let frame = core.embed_frame(index)?;
            let revision = core.model.try_borrow_untracked().ok()?.version();
            Some(DocEmbedGeometry {
                block,
                revision,
                rect: frame.rect,
                wrap: frame.wrap,
                zoom: frame.zoom,
            })
        })
    }
}
