//! Test-only writers over the same private engines production input drives.
use openapp_signals::Signal;
use openapp_widgets::{Number, NumberField, RichDocArea, TimePicker, Tree};

/// Number-field fixture input, never a shipping app API.
pub trait NumberFieldProbe {
    /// Apply the production scroll policy.
    fn probe_scroll_tick(&self, dy: f32);
    /// Apply the production increment policy.
    fn probe_step_up(&self);
    /// Apply the production decrement policy.
    fn probe_step_down(&self);
    /// Apply the production accessible-value policy.
    fn probe_set_value(&self, value: f64);
}
impl<T: Number> NumberFieldProbe for NumberField<T> {
    fn probe_scroll_tick(&self, dy: f32) {
        self.apply_scroll_tick(dy);
    }
    fn probe_step_up(&self) {
        self.apply_step_up();
    }
    fn probe_step_down(&self) {
        self.apply_step_down();
    }
    fn probe_set_value(&self, value: f64) {
        self.apply_set_value(value);
    }
}
/// Time-picker fixture input over the private field policy.
pub trait TimePickerProbe {
    /// Apply an hour tick.
    fn probe_hour_tick(&self, dy: f32) -> bool;
    /// Apply a minute tick.
    fn probe_minute_tick(&self, dy: f32) -> bool;
    /// Apply a second tick.
    fn probe_second_tick(&self, dy: f32) -> bool;
}
impl TimePickerProbe for TimePicker {
    fn probe_hour_tick(&self, dy: f32) -> bool {
        self.apply_hour_tick(dy)
    }
    fn probe_minute_tick(&self, dy: f32) -> bool {
        self.apply_minute_tick(dy)
    }
    fn probe_second_tick(&self, dy: f32) -> bool {
        self.apply_second_tick(dy)
    }
}
/// Explicit drag initiation for lifecycle fixture controls.
pub trait TreeProbe {
    /// The model's own identity type.
    type NodeId;
    /// Arm a drag before exercising the real removal/drop path.
    fn probe_arm_drag(&self, id: Self::NodeId);
}
impl<N: openapp_model::TreeModel> TreeProbe for Tree<N> {
    type NodeId = N::NodeId;
    fn probe_arm_drag(&self, id: Self::NodeId) {
        self.arm_drag(id);
    }
}
/// Rich-document geometry snapshots and paint-count observation.
pub trait RichDocProbe: Sized {
    /// Observe painted block count without exposing a shipping writer.
    fn probe_painted_blocks(self, probe: Signal<usize>) -> Self;
    /// Snapshot one block's transform.
    fn probe_view_transform(
        &self,
        block: usize,
    ) -> Option<openapp_widgets::rich_doc_area::ViewTransformProbe>;
    /// Snapshot paged fragments of one block.
    fn probe_paged_block_fragments(
        &self,
        block: usize,
    ) -> Vec<openapp_widgets::rich_doc_area::PagedFragmentProbe>;
}
impl RichDocProbe for RichDocArea {
    fn probe_painted_blocks(self, probe: Signal<usize>) -> Self {
        self.debug_painted_blocks(probe)
    }
    fn probe_view_transform(
        &self,
        block: usize,
    ) -> Option<openapp_widgets::rich_doc_area::ViewTransformProbe> {
        self.view_transform_probe_for_test(block)
    }
    fn probe_paged_block_fragments(
        &self,
        block: usize,
    ) -> Vec<openapp_widgets::rich_doc_area::PagedFragmentProbe> {
        self.paged_block_fragments_for_test(block)
    }
}

/// Code editor paint/reindex observations over its existing private engines.
pub trait CodeAreaProbe: Sized {
    /// Observe visible painted-line count through the gated builder.
    fn probe_painted_lines(self, probe: Signal<usize>) -> Self;
    /// Observe incremental line-index work through the gated builder.
    fn probe_reindexed_lines(self, probe: Signal<usize>) -> Self;
}
impl<M: openapp_text::TextModel + 'static> CodeAreaProbe for openapp_widgets::CodeArea<M> {
    fn probe_painted_lines(self, probe: Signal<usize>) -> Self {
        self.debug_painted_lines(probe)
    }
    fn probe_reindexed_lines(self, probe: Signal<usize>) -> Self {
        self.debug_reindexed_lines(probe)
    }
}
