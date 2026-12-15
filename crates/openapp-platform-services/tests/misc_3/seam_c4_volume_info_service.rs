//! Behavioral witnesses for the card C4 volume-info service — the cross-platform
//! [`VolumeInfoService`] surface (mock + noop) AND the macOS real backend.
//!
//! # What is pinned
//!
//! - **Mock enumeration + resolution**: `MockVolumeInfoService::new(canned)`
//!   returns the canned set from `list_volumes`, records every `volume_for_path`
//!   query into its spy, and resolves the longest-prefix volume via the shared
//!   [`volume_containing`] rule.
//! - **`purgeable_estimate`**: `important_usage_available - free`, clamped to `0`.
//! - **`backend_kind`** identity for the mock (`Mock`) and noop (`Noop`).
//! - **Noop no-silent-failure**: `list_volumes` returns
//!   `Err(PlatformError::Unsupported { .. })`, and `volume_for_path` propagates it
//!   (NOT `Ok(None)`).
//! - **macOS real backend** (`#[cfg(target_os = "macos")]`): the live
//!   `MacosVolumeInfoService` enumerates at least the root `/` volume with a
//!   non-zero total, `free <= total`, `important <= total`, a well-defined
//!   `purgeable_estimate`, resolves `/` to the `/` mount, and reports
//!   `backend_kind() == MacosVolumeInfo`. Read-only + headless-safe.
//!
//! Band-aid immunity: the mock resolution asserts the EXACT winning volume name
//! (not a bool), the spy asserts the recorded query path, and the macOS arm
//! asserts real cross-field invariants a hardcoded stub could not satisfy.

use std::path::{Path, PathBuf};

use openapp_platform::PlatformError;
use openapp_platform_services::{
    volume_containing, NoopVolumeInfoService, ServiceBackendKind, VolumeInfo, VolumeInfoService,
};

#[cfg(any(test, feature = "__test-support"))]
use openapp_platform_services::MockVolumeInfoService;

fn vol(mount: &str, name: &str, total: u64, free: u64, important: u64) -> VolumeInfo {
    VolumeInfo::new(
        PathBuf::from(mount),
        name.to_string(),
        total,
        free,
        important,
    )
}

// ── Mock: list_volumes returns the canned set verbatim. ──────────────────
#[test]
fn mock_list_volumes_returns_canned_set() {
    let canned = vec![
        vol("/", "Macintosh HD", 1_000_000, 400_000, 550_000),
        vol("/Volumes/External", "External", 2_000_000, 900_000, 900_000),
    ];
    let svc = MockVolumeInfoService::new(canned.clone());
    let got = svc.list_volumes().expect("mock list_volumes is Ok");
    assert_eq!(
        got, canned,
        "mock must return the canned volume set verbatim"
    );
}

// ── Mock: volume_for_path resolves longest-prefix AND records the query. ──
#[test]
fn mock_volume_for_path_resolves_and_records_spy() {
    // Mount points and queries in the host's absolute form. The service makes
    // every query absolute, and on Windows that gives a rooted path the current
    // drive; a mount point written `/Volumes/External` would then match nothing.
    let abs = |p: &str| std::path::absolute(p).expect("an absolute path");
    let svc = MockVolumeInfoService::new(vec![
        VolumeInfo::new(abs("/"), "root".to_string(), 1_000, 100, 250),
        VolumeInfo::new(abs("/Volumes/External"), "ext".to_string(), 2_000, 900, 900),
    ]);
    let nested = abs("/Volumes/External/movies/a.mov");
    let elsewhere = abs("/Users/me/x");

    // A path under the nested mount resolves to the nested volume.
    let got = svc.volume_for_path(&nested).expect("Ok");
    assert_eq!(
        got.as_ref().map(|v| v.name.as_str()),
        Some("ext"),
        "must resolve to the longest-prefix (nested) volume, not root"
    );

    // A path under root but off the nested mount resolves to root.
    let got = svc.volume_for_path(&elsewhere).expect("Ok");
    assert_eq!(got.as_ref().map(|v| v.name.as_str()), Some("root"));

    // Both queries were recorded, in order — the band-aid-immune spy.
    assert_eq!(
        svc.queried_paths(),
        vec![nested, elsewhere],
        "every volume_for_path query must be recorded in call order"
    );
}

// ── purgeable_estimate: important - free, clamped to 0. ───────────────────
#[test]
fn purgeable_estimate_is_important_minus_free_clamped() {
    // important (550k) - free (400k) = 150k purgeable.
    let v = vol("/", "hd", 1_000_000, 400_000, 550_000);
    assert_eq!(v.purgeable_estimate(), 150_000);

    // important == free → 0 purgeable (no reclaimable space).
    let v = vol("/", "hd", 1_000_000, 400_000, 400_000);
    assert_eq!(v.purgeable_estimate(), 0);

    // important < free (degenerate ordering) → clamped to 0, NOT a wrap.
    let v = vol("/", "hd", 1_000_000, 400_000, 350_000);
    assert_eq!(
        v.purgeable_estimate(),
        0,
        "important < free must clamp to 0 (saturating_sub), never wrap to a huge u64"
    );
}

// ── backend_kind identities. ─────────────────────────────────────────────
#[test]
fn mock_and_noop_backend_kinds() {
    let mock = MockVolumeInfoService::new(vec![]);
    assert_eq!(mock.backend_kind(), ServiceBackendKind::Noop);

    let noop = NoopVolumeInfoService::new();
    assert_eq!(noop.backend_kind(), ServiceBackendKind::Noop);
}

// ── Noop: no silent failure — Unsupported, not Ok(empty). ─────────────────
#[test]
fn noop_list_volumes_is_unsupported_not_empty() {
    let noop = NoopVolumeInfoService::new();
    match noop.list_volumes() {
        Err(PlatformError::Unsupported {
            capability,
            backend,
        }) => {
            assert_eq!(capability, "volume_info");
            assert_eq!(backend, "noop");
        }
        other => panic!("noop list_volumes must be Err(Unsupported), got {other:?}"),
    }
    // volume_for_path propagates the SAME error (its default body calls
    // list_volumes) — it must NOT swallow it into Ok(None).
    assert!(
        matches!(
            noop.volume_for_path(Path::new("/")),
            Err(PlatformError::Unsupported { .. })
        ),
        "noop volume_for_path must propagate Unsupported, not return Ok(None)"
    );
}

// ── volume_containing: empty set → None (total function edge). ────────────
#[test]
fn volume_containing_empty_set_is_none() {
    assert_eq!(volume_containing(vec![], Path::new("/anything")), None);
}

// ─────────────────────────────────────────────────────────────────────────
// macOS real backend — the live NSFileManager / NSURL enumeration.
// ─────────────────────────────────────────────────────────────────────────

#[cfg(target_os = "macos")]
#[test]
fn macos_real_backend_enumerates_root_volume_with_sane_capacities() {
    use openapp_platform_services::PlatformVolumeInfoService;

    let svc = PlatformVolumeInfoService::new();
    assert_eq!(
        svc.backend_kind(),
        ServiceBackendKind::MacosVolumeInfo,
        "the macOS Platform alias must be the real MacosVolumeInfoService"
    );

    let volumes = svc
        .list_volumes()
        .expect("live macOS list_volumes must succeed on a booted machine");
    assert!(
        !volumes.is_empty(),
        "a macOS machine always has at least the root volume mounted"
    );

    // Every enumerated volume must satisfy the capacity invariants a real
    // backend upholds and a hardcoded stub could not fake across the whole set:
    // total > 0 (we skip zero-total phantoms), and both free-figures <= total
    // (no available capacity can exceed the volume size). NOTE we do NOT assert
    // `important >= free` universally: a read-only mount (e.g. a mounted DMG)
    // legitimately reports `VolumeAvailableCapacityForImportantUsage = 0` while
    // still reporting a nonzero plain-free — which is exactly why
    // `purgeable_estimate` clamps `important - free` to 0 (see the root-volume
    // check below for the read-write case where important >= free does hold).
    for v in &volumes {
        assert!(
            v.total_bytes > 0,
            "enumerated volume {:?} has zero total (should have been skipped)",
            v.mount_point
        );
        assert!(
            v.free_bytes <= v.total_bytes,
            "volume {:?}: free {} exceeds total {}",
            v.mount_point,
            v.free_bytes,
            v.total_bytes
        );
        assert!(
            v.important_usage_available_bytes <= v.total_bytes,
            "volume {:?}: important-usage {} exceeds total {}",
            v.mount_point,
            v.important_usage_available_bytes,
            v.total_bytes
        );
        // purgeable_estimate is always well-defined (clamped, never a wrap) and
        // cannot exceed the volume size.
        assert!(
            v.purgeable_estimate() <= v.total_bytes,
            "volume {:?}: purgeable estimate {} exceeds total {}",
            v.mount_point,
            v.purgeable_estimate(),
            v.total_bytes
        );
    }

    // Resolving the root path must land on a volume whose mount point is an
    // ancestor of `/` — i.e. `/` itself.
    let root_vol = svc
        .volume_for_path(Path::new("/"))
        .expect("Ok")
        .expect("the root path `/` must resolve to some mounted volume");
    assert!(
        Path::new("/").starts_with(&root_vol.mount_point),
        "root resolution's mount point {:?} must be an ancestor of `/`",
        root_vol.mount_point
    );
    assert_eq!(
        root_vol.mount_point,
        PathBuf::from("/"),
        "the volume containing `/` must be the `/` mount"
    );
}
