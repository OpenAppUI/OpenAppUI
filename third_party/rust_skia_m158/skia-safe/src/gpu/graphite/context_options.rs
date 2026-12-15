use std::fmt;

use skia_bindings as sb;

use super::SampleCount;
use crate::prelude::*;

pub type ContextOptions = Handle<sb::skgpu_graphite_ContextOptions>;

impl NativeDrop for sb::skgpu_graphite_ContextOptions {
    fn drop(&mut self) {
        unsafe { sb::C_ContextOptions_destruct(self) }
    }
}

impl fmt::Debug for ContextOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextOptions")
            .field("use_draw_list_layer", &self.use_draw_list_layer())
            .finish()
    }
}

impl Default for ContextOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextOptions {
    /// Create new ContextOptions with default settings
    pub fn new() -> Self {
        Self::construct(|options| unsafe { sb::C_ContextOptions_Construct(options) })
    }

    /// Enabling switches Graphite from the existing sort-based draw ordering to the new
    /// layer-based system.
    pub fn use_draw_list_layer(&self) -> bool {
        self.native().fUseDrawListLayer
    }

    /// Enabling switches Graphite from the existing sort-based draw ordering to the new
    /// layer-based system.
    pub fn set_use_draw_list_layer(&mut self, use_draw_list_layer: bool) -> &mut Self {
        self.native_mut().fUseDrawListLayer = use_draw_list_layer;
        self
    }

    /// Whether recordings must be inserted into the context in the order they were snapped.
    /// Required for recorders on several threads to share the glyph atlases without
    /// regenerating them on every snap.
    pub fn require_ordered_recordings(&self) -> bool {
        self.native().fRequireOrderedRecordings
    }

    /// See [`Self::require_ordered_recordings`].
    pub fn set_require_ordered_recordings(&mut self, require: bool) -> &mut Self {
        self.native_mut().fRequireOrderedRecordings = require;
        self
    }

    /// The samples per pixel Graphite uses when it multisamples on its own: for paths it
    /// tessellates, and for any other draw in the same render pass. [`SampleCount::k1`] turns
    /// this off; paths are then rasterized on the CPU into an atlas.
    pub fn internal_multisample_count(&self) -> SampleCount {
        self.native().fInternalMultisampleCount
    }

    /// See [`Self::internal_multisample_count`].
    pub fn set_internal_multisample_count(&mut self, count: SampleCount) -> &mut Self {
        self.native_mut().fInternalMultisampleCount = count;
        self
    }

    /// The budget for the context's GPU resource cache, in bytes.
    pub fn gpu_budget_in_bytes(&self) -> usize {
        self.native().fGpuBudgetInBytes
    }

    /// See [`Self::gpu_budget_in_bytes`].
    pub fn set_gpu_budget_in_bytes(&mut self, bytes: usize) -> &mut Self {
        self.native_mut().fGpuBudgetInBytes = bytes;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_context_options_creation() {
        let mut options = ContextOptions::new();
        let _default_options = ContextOptions::default();
        assert!(!options.use_draw_list_layer());
        options.set_use_draw_list_layer(true);
        assert!(options.use_draw_list_layer());
        // Should not panic
        let _ = format!("{:?}", options);
    }

    #[test]
    fn internal_multisample_count_defaults_to_four_and_can_be_turned_off() {
        let mut options = ContextOptions::new();
        assert_eq!(options.internal_multisample_count(), SampleCount::k4);
        options.set_internal_multisample_count(SampleCount::k1);
        assert_eq!(options.internal_multisample_count(), SampleCount::k1);
    }

    #[test]
    fn test_context_options_copy() {
        let options = ContextOptions::new();
        // Context options don't support clone, but we can create new ones
        let _other_options = ContextOptions::new();
        // Should not panic
        let _ = format!("{:?}", options);
    }
}
