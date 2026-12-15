//! Release-candidate review (2026-10-29) — a wgpu error is a frame failure,
//! never a process abort.
//!
//! What this pins: an uncaptured wgpu error (a validation error, an
//! out-of-memory) reported on the shared device marks the session faulted; a
//! faulted session is never handed out again by `Session::shared`. The frame
//! path turns a faulted session into a transient frame error, which the
//! platform's recovery policy answers with a software frame and a rebuilt
//! compositor.
//!
//! RED at HEAD (2026-10-29): no uncaptured-error handler is installed, and
//! wgpu's default handler panics. DO NOT delete / `#[ignore]` / weaken.
use super::*;

fn raise_a_validation_error(device: &wgpu::Device) {
    // A zero-sized texture is a validation error wgpu reports through the
    // device's uncaptured-error handler.
    let _ = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("deliberately invalid"),
        size: wgpu::Extent3d {
            width: 0,
            height: 0,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let _ = device.poll(wgpu::PollType::Poll);
}

#[test]
fn an_uncaptured_wgpu_error_faults_the_session_instead_of_aborting_the_process() {
    let s = Session::new().unwrap();
    assert!(!s.faulted.load(Ordering::Acquire));
    raise_a_validation_error(&s.device);
    assert!(
        s.faulted.load(Ordering::Acquire),
        "the device's error handler marks the session faulted (RED at HEAD: wgpu's default handler panics)"
    );
    assert!(
        !s.lost.load(Ordering::Acquire),
        "a validation error is not a device loss"
    );
}

#[test]
fn a_faulted_session_is_never_shared_again() {
    let first = Session::shared().unwrap();
    raise_a_validation_error(&first.borrow().device);
    assert!(first.borrow().faulted.load(Ordering::Acquire));
    let second = Session::shared().unwrap();
    assert!(
        !Rc::ptr_eq(&first, &second),
        "a faulted session is replaced on the next attach"
    );
    assert!(!second.borrow().faulted.load(Ordering::Acquire));
    assert_ne!(first.borrow().generation, second.borrow().generation);
}
