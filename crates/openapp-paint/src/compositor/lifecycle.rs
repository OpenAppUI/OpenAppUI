//! Frame state contract; GPU completion is supplied explicitly by its owner.
use super::SceneError;
/// Observable frame lifecycle states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameState {
    /// No image is acquired.
    Ready,
    /// A window image has been acquired.
    Acquired,
    /// Composition was submitted; retirement awaits GPU completion.
    Submitted,
    /// Presentation was requested; retirement still awaits completion.
    Presented,
    /// Frame was abandoned; submitted work still needs completion.
    Abandoned,
}
/// Per-frame sequencing contract tied to one device generation.
#[derive(Clone, Debug)]
pub struct FrameLifecycle {
    generation: u64,
    state: FrameState,
    pending: bool,
}
impl FrameLifecycle {
    /// Begin a lifecycle with no acquired image or pending work.
    pub fn new(generation: u64) -> Self {
        Self {
            generation,
            state: FrameState::Ready,
            pending: false,
        }
    }
    /// Current state.
    pub fn state(&self) -> FrameState {
        self.state
    }
    /// Whether resources still require completion-aware retirement.
    pub fn needs_retirement(&self) -> bool {
        self.pending
    }
    /// Record acquisition on the matching device after the prior frame retires.
    pub fn acquire(&mut self, generation: u64) -> Result<(), SceneError> {
        if generation != self.generation
            || self.pending
            || !matches!(
                self.state,
                FrameState::Ready | FrameState::Presented | FrameState::Abandoned
            )
        {
            return Err(SceneError::InvalidFrameTransition);
        }
        self.state = FrameState::Acquired;
        Ok(())
    }
    /// Record any external Skia or compositor submission, not just wgpu work.
    pub fn submit(&mut self) -> Result<(), SceneError> {
        if !matches!(self.state, FrameState::Acquired | FrameState::Submitted) {
            return Err(SceneError::InvalidFrameTransition);
        }
        self.pending = true;
        self.state = FrameState::Submitted;
        Ok(())
    }
    /// Present only after submission.
    pub fn present(&mut self) -> Result<(), SceneError> {
        if self.state != FrameState::Submitted {
            return Err(SceneError::InvalidFrameTransition);
        }
        self.state = FrameState::Presented;
        Ok(())
    }
    /// Abandon an acquired/submitted frame without forgetting external work.
    pub fn abandon(&mut self) -> Result<(), SceneError> {
        if !matches!(self.state, FrameState::Acquired | FrameState::Submitted) {
            return Err(SceneError::InvalidFrameTransition);
        }
        self.state = FrameState::Abandoned;
        Ok(())
    }
    /// A completion covering both producers retired this frame's work.
    pub fn complete(&mut self) -> Result<(), SceneError> {
        if !matches!(self.state, FrameState::Presented | FrameState::Abandoned) {
            return Err(SceneError::InvalidFrameTransition);
        }
        self.pending = false;
        Ok(())
    }
}
