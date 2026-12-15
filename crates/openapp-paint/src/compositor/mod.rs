//! Workspace-private P1 contracts. No GPU or widget types cross this boundary.
mod color;
mod lifecycle;
mod plan;
mod reference;
mod scene;
pub use color::LinearRgba;
pub use lifecycle::{FrameLifecycle, FrameState};
pub use plan::{plan, Plan, TraceEvent};
pub use reference::{execute, Frame, ReferenceOptions};
pub use scene::{Node, NodeId, NodeKind, Raster, ResourceId, Resources, Scene, SceneError, Shape};
#[cfg(test)]
mod tests;

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
#[allow(unsafe_code)]
#[path = "gpu.rs"]
mod executor;
#[cfg(all(feature = "wgpu-compositor", target_os = "macos"))]
pub use executor::GpuCompositor as MetalCompositor;
#[cfg(all(feature = "wgpu-vulkan", windows))]
pub use executor::GpuCompositor as VulkanCompositor;
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub use executor::{FrameError, FrameErrorKind, FrameOutcome, GpuCompositor, SceneStats};

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod recording;
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub(crate) use recording::StateOp;
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub use recording::{RecordedScene, SceneRecorder};
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod viewport;
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub use viewport::{draw_viewport, Viewport, ViewportFactory, ViewportFrame, ViewportRenderer};

/// Native GPU vocabulary is restricted to this workspace-only prototype door.
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub use wgpu as gpu;

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux"),
    feature = "__test-support"
))]
pub use executor::render_scene_for_test;

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod cache;
#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod damage;

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod scheduler;

#[cfg(all(
    feature = "__wgpu-core",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod surface;

#[cfg(all(
    feature = "__compositor-harness",
    any(target_os = "macos", windows, target_os = "linux")
))]
mod profiling;
#[cfg(all(
    feature = "__compositor-harness",
    any(target_os = "macos", windows, target_os = "linux")
))]
pub use profiling::GpuTiming;
