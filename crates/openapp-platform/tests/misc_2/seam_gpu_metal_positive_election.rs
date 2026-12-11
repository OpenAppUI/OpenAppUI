//! **anti-vapor feature-coverage seam — `gpu-metal` positive outcome.**
//!
//! The platform `gpu-metal` feature compiles the Metal frame seam and the
//! backend-election device path. This seam pins the POSITIVE election —
//! a successful device init keeps the Metal request with `Some(device)`
//! (`resolve_backend`'s documented success arm; `DeviceHandle::default()`
//! is the sanctioned no-live-GPU success payload per its rustdoc) —
//! named to the `seam_<feature>_*` convention the anti-vapor scanner
//! matches. The failure/fallback twins live in
//! `p7_e3_metal_init_failure_falls_back_softbuffer.rs`.

use openapp_geo::Platform;
use openapp_platform::backend::{resolve_backend_for, Backend, DeviceHandle};

#[test]
fn seam_gpu_metal_successful_init_elects_metal_with_some_device() {
    // Platform-injected (plat-16a): Metal is the native GPU backend of macOS only,
    // so the positive arm is pinned against `Platform::MacOs` on every host.
    let resolved = resolve_backend_for(Platform::MacOs, Backend::Metal, || {
        Some(DeviceHandle::default())
    });
    assert_eq!(
        resolved.backend,
        Backend::Metal,
        "Metal request is KEPT on init success"
    );
    assert!(
        resolved.device.is_some(),
        "the device-iff-GPU invariant: a kept Metal election carries Some(device)"
    );
    assert!(
        !resolved.fell_back,
        "a successful explicit Metal init is not a fallback"
    );

    // Auto on macOS also elects Metal when init succeeds.
    let auto = resolve_backend_for(Platform::MacOs, Backend::Auto, || {
        Some(DeviceHandle::default())
    });
    assert_eq!(
        auto.backend,
        Backend::Metal,
        "Auto picks Metal when available"
    );
    assert!(auto.device.is_some());
    assert!(
        !auto.fell_back,
        "Auto picking the best backend is not a degrade"
    );
}
