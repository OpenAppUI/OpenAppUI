//! Metal-only native pieces. Shared execution lives in gpu.rs; Skia draws with
//! Graphite on the wgpu device (graphite.rs) and needs no Metal handles.
pub(super) const BACKENDS: wgpu::Backends = wgpu::Backends::METAL;
pub(super) fn prepare() {}
pub(super) fn scope<T>(f: impl FnOnce() -> T) -> T {
    objc2_p0::rc::autoreleasepool(|_| f())
}
