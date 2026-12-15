//! Volume-info service trait + [`VolumeInfo`] value + cross-platform
//! resolution helper + mock (canned volumes + call spy) + the always-exported
//! [`NoopVolumeInfoService`].
//!
//! The service enumerates the machine's mounted volumes and reports, per volume,
//! its mount point, name, total/free byte capacities, and the
//! "available-for-important-usage" capacity (on macOS the figure Finder shows
//! as *Available* — it counts space the OS could reclaim by purging caches and
//! local Time Machine snapshots). From those two free figures a **purgeable
//! estimate** is derived (see [`VolumeInfo::purgeable_estimate`]).
//!
//! # Hosts
//!
//! [`crate::PlatformVolumeInfoService`] is a native service on macOS
//! (`NSFileManager` + `NSURL` resource values) and Linux (the mounted volumes
//! from `/proc/self/mountinfo` with `statvfs` capacities; there the two free
//! figures are equal). Windows has no volume backend yet: it wraps
//! [`NoopVolumeInfoService`], whose
//! [`is_available`](crate::PlatformVolumeInfoService::is_available) is `false`.
//!
//! This service publishes **no `Signal<T>`** — it is a synchronous query (like
//! [`crate::mime`]). The volume set and free space change over time; the
//! caller re-queries when it wants fresh numbers.
//!
//! # No silent failure
//!
//! Every method returns an explicit `Result<_, PlatformError>`. The
//! [`NoopVolumeInfoService`] returns `Err(PlatformError::Unsupported { .. })`
//! (NOT an empty `Ok(vec![])`) — an app that believes the machine has zero
//! volumes when the backend simply cannot enumerate them would fail silently.

use std::path::{Path, PathBuf};

use openapp_platform::PlatformError;

use crate::ServiceBackendKind;

// ─────────────────────────────────────────────────────────────────────
// VolumeInfo — one enumerated volume
// ─────────────────────────────────────────────────────────────────────

/// A point-in-time snapshot of one mounted volume.
///
/// `#[non_exhaustive]` so a later release may add fields (e.g. a
/// filesystem-type tag, a removable/ejectable flag, or the opportunistic-usage
/// capacity) without a SemVer break. Derives `Clone + Debug + PartialEq + Eq` so a witness can
/// pin an exact canned volume against the mock and a real volume's fields against
/// the live backend (all fields are `Eq` — `PathBuf` / `String` / `u64`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct VolumeInfo {
    /// The volume's mount point (e.g. `/`, `/Volumes/External`).
    pub mount_point: PathBuf,
    /// The volume's human-readable name (e.g. `Macintosh HD`). Lossily decoded
    /// from the OS string; falls back to the last mount-point component when the
    /// backend reports no name.
    pub name: String,
    /// Total capacity of the volume, in bytes.
    pub total_bytes: u64,
    /// Free capacity of the volume, in bytes — the plain "available space"
    /// (`NSURLVolumeAvailableCapacityKey` on macOS): space free *right now*
    /// without the OS reclaiming anything.
    pub free_bytes: u64,
    /// Capacity available for *important* usage, in bytes
    /// (`NSURLVolumeAvailableCapacityForImportantUsageKey` on macOS — the figure
    /// Finder shows as *Available*). It is normally **larger** than
    /// [`free_bytes`](Self::free_bytes) because it counts space the OS could
    /// reclaim by purging caches and local Time Machine snapshots. On backends
    /// that do not distinguish the two this equals [`free_bytes`](Self::free_bytes).
    /// A **read-only** mount (e.g. a mounted disk image) legitimately reports
    /// this as `0` even with nonzero [`free_bytes`](Self::free_bytes) — nothing
    /// can be written to it, so there is no important-usage capacity — which is
    /// why [`purgeable_estimate`](Self::purgeable_estimate) clamps the difference.
    pub important_usage_available_bytes: u64,
}

impl VolumeInfo {
    /// Construct a [`VolumeInfo`]. Because the struct is `#[non_exhaustive]`
    /// (a later release may add fields), downstream code — the macOS backend, a
    /// `MockVolumeInfoService` seed in a consumer's test, or the umbrella
    /// consumer — builds one through this constructor rather than a struct
    /// literal.
    pub fn new(
        mount_point: PathBuf,
        name: String,
        total_bytes: u64,
        free_bytes: u64,
        important_usage_available_bytes: u64,
    ) -> Self {
        Self {
            mount_point,
            name,
            total_bytes,
            free_bytes,
            important_usage_available_bytes,
        }
    }

    /// The **estimated purgeable** bytes on this volume — the difference between
    /// the important-usage available capacity and the plain free capacity,
    /// clamped to `0`.
    ///
    /// This is an **estimate**, not an exact figure. macOS reports
    /// `VolumeAvailableCapacityForImportantUsage` as free-plus-reclaimable, so
    /// `important_usage_available - free` is the space the OS believes it could
    /// *purge* to satisfy an important write — dominated by local Time Machine
    /// snapshots and reclaimable caches. It is clamped to `0` (via
    /// [`u64::saturating_sub`]) because on some volumes / filesystems the
    /// important-usage figure can be reported *below* the plain free figure (e.g.
    /// a read-only or network volume where the two are equal, or a transient
    /// ordering during a snapshot roll), in which case there is no purgeable
    /// space to report rather than a negative number.
    pub fn purgeable_estimate(&self) -> u64 {
        self.important_usage_available_bytes
            .saturating_sub(self.free_bytes)
    }
}

// ─────────────────────────────────────────────────────────────────────
// volume_containing — the cross-platform longest-prefix resolver (pure)
// ─────────────────────────────────────────────────────────────────────

/// Resolve which of `volumes` contains `path`: the volume whose
/// [`mount_point`](VolumeInfo::mount_point) is the **longest** prefix of `path`
/// (by [`Path::starts_with`] component matching). Returns the owned winning
/// [`VolumeInfo`], or `None` when no volume's mount point is an ancestor of
/// `path`.
///
/// This is the shared, pure resolution logic behind
/// [`VolumeInfoService::volume_for_path`] — a total function over any volume set,
/// unit- and property-tested directly (no ObjC / no `Signal`). "Longest prefix"
/// is the correct rule because mount points nest: `/Volumes/External` is a
/// descendant of `/`, so a path under `/Volumes/External` must resolve to that
/// volume, not to the root volume that is *also* a (shorter) prefix.
///
/// Prefix matching is by whole path components (`Path::starts_with`), so
/// `/Volumes/External` does NOT spuriously match a sibling `/Volumes/External2`.
///
/// `path` is matched as given: this function reads no current directory, so a
/// relative path (`"."`, `"notes/a.txt"`) is under no mount point and answers
/// `None`. Pass an absolute path ([`std::path::absolute`]), or ask
/// [`VolumeInfoService::volume_for_path`], which makes a relative path
/// absolute before it matches.
pub fn volume_containing(volumes: Vec<VolumeInfo>, path: &Path) -> Option<VolumeInfo> {
    volumes
        .into_iter()
        .filter(|v| path.starts_with(&v.mount_point))
        .max_by_key(|v| v.mount_point.components().count())
}

/// The absolute form of a `volume_for_path` query: a relative path resolves
/// against the current directory, so it matches a mount point.
pub(crate) fn absolute_query_path(path: &Path) -> Result<PathBuf, PlatformError> {
    std::path::absolute(path).map_err(|e| PlatformError::FileSystem {
        operation: "volume_for_path",
        message: e.to_string(),
    })
}

// ─────────────────────────────────────────────────────────────────────
// VolumeInfoService trait
// ─────────────────────────────────────────────────────────────────────

/// Cross-platform volume-info service: enumerate mounted volumes + their
/// capacities, and resolve the volume containing a given path.
///
/// `'static`-only, object-safe (`&dyn VolumeInfoService` is the dispatch shape,
/// mirroring [`FileSystemService`](crate::FileSystemService) /
/// [`MimeService`](crate::MimeService)). NO `Signal<T>` — this is a synchronous
/// snapshot query (like [`MimeService`](crate::MimeService)), not a reactive
/// stream.
///
/// Implementations live three places, mirroring the
/// [`FileSystemService`](crate::FileSystemService) trio:
///
/// - `MockVolumeInfoService` (below; `#[cfg(any(test, feature = "__test-support"))]`)
///   — the in-test backend: `list_volumes` returns a canned volume set and
///   records nothing; `volume_for_path` records the queried path into a spy `Vec`
///   and resolves against the canned set via [`volume_containing`].
/// - `crate::macos::volume_info::MacosVolumeInfoService` (macOS production impl)
///   — `NSFileManager::mountedVolumeURLsIncludingResourceValuesForKeys:options:`
///   + per-URL `NSURL::resourceValuesForKeys:error:` for the capacity keys.
/// - `crate::linux::volume_info::LinuxVolumeInfoService` (Linux production
///   impl) — the mountinfo table + `statvfs`.
/// - [`NoopVolumeInfoService`] — the always-exported fallback for a host
///   without a backend (Windows today; `list_volumes` returns
///   `Err(PlatformError::Unsupported { .. })`).
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait VolumeInfoService: crate::service_sealed::Sealed + 'static {
    /// Enumerate the machine's mounted volumes as a point-in-time snapshot.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "list_volumes", .. })`
    /// when the backend cannot enumerate volumes, or
    /// `Err(PlatformError::Unsupported { .. })` on a backend with no volume
    /// enumeration (the [`NoopVolumeInfoService`] fallback).
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError>;

    /// The backend-identity discriminant: which backend this service is
    /// (e.g. `ServiceBackendKind::MacosVolumeInfo`).
    fn backend_kind(&self) -> ServiceBackendKind;

    /// Resolve the volume that contains `path` — the enumerated volume whose
    /// mount point is the longest prefix of `path` (see [`volume_containing`]).
    /// A relative `path` is resolved against the current directory first
    /// ([`std::path::absolute`]; `.` names the current directory's volume).
    /// Returns `Ok(None)` when no volume's mount point is an ancestor of `path`
    /// (a legitimately empty result, NOT an error).
    ///
    /// Provided over [`list_volumes`](Self::list_volumes) + [`volume_containing`]
    /// so every backend shares the identical resolution rule; a backend can
    /// override it if it has a cheaper native path resolver.
    ///
    /// # Errors
    ///
    /// Propagates the [`list_volumes`](Self::list_volumes) error unchanged, and
    /// returns [`PlatformError::FileSystem`] when a relative `path` cannot be
    /// made absolute (no current directory).
    fn volume_for_path(&self, path: &Path) -> Result<Option<VolumeInfo>, PlatformError> {
        let path = absolute_query_path(path)?;
        Ok(volume_containing(self.list_volumes()?, &path))
    }
}

// ─────────────────────────────────────────────────────────────────────
// MockVolumeInfoService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`VolumeInfoService`] trait.
///
/// Holds a canned volume set (seeded at construction) and a spy `Vec` of the
/// paths [`volume_for_path`](VolumeInfoService::volume_for_path) was queried
/// with, in call order. `list_volumes` returns a clone of the canned set;
/// `volume_for_path` records the queried path then resolves against the canned
/// set via the SAME [`volume_containing`] rule the real backends use (so the
/// mock's resolution is not a hand-rolled shortcut that could diverge from
/// production).
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]` per Q18 (the canonical
/// __test-support exemption), mirroring
/// [`MockFileSystemService`](crate::MockFileSystemService) /
/// [`MockPowerService`](crate::MockPowerService).
#[cfg(any(test, feature = "__test-support"))]
pub struct MockVolumeInfoService {
    /// The canned volume set `list_volumes` returns (cloned per call).
    volumes: Vec<VolumeInfo>,
    /// Spy capture of every `volume_for_path` query path, in call order — the
    /// band-aid-immune recorded-call observable. A `volume_for_path` that resolves
    /// without recording leaves the spy short (the mutation a witness
    /// catches).
    queried: std::cell::RefCell<Vec<PathBuf>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockVolumeInfoService {
    /// Construct a mock over the given canned volume set and an empty query spy.
    pub fn new(volumes: Vec<VolumeInfo>) -> Self {
        Self {
            volumes,
            queried: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// The captured `volume_for_path` query paths, in call order — test-only
    /// inspection of the recorded-call spy.
    pub fn queried_paths(&self) -> Vec<PathBuf> {
        self.queried.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockVolumeInfoService {}
#[cfg(any(test, feature = "__test-support"))]
impl VolumeInfoService for MockVolumeInfoService {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError> {
        Ok(self.volumes.clone())
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }

    fn volume_for_path(&self, path: &Path) -> Result<Option<VolumeInfo>, PlatformError> {
        // SPY push of the query path FIRST, then resolve against the canned set
        // via the shared rule — a resolver that skips the push fails the spy
        // assertion; one that hand-rolls a different rule diverges from
        // production.
        self.queried.borrow_mut().push(path.to_path_buf());
        let path = absolute_query_path(path)?;
        Ok(volume_containing(self.volumes.clone(), &path))
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopVolumeInfoService (fallback for a host without a backend)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`VolumeInfoService`]: the fallback for a host without a volume
/// backend (Windows today).
///
/// `list_volumes` returns `Err(PlatformError::Unsupported { .. })` — **NOT**
/// `Ok(vec![])`: an app that believes the machine has zero volumes when the
/// backend simply has no enumeration would fail silently. `volume_for_path` therefore propagates the same
/// `Unsupported` error (its default body calls `list_volumes`).
///
/// [`crate::PlatformVolumeInfoService`] wraps this type on Windows and on a
/// target without a backend; macOS and Linux have native services.
pub struct NoopVolumeInfoService;

impl NoopVolumeInfoService {
    /// Construct a new no-op service.
    pub fn new() -> Self {
        Self
    }
}

impl Default for NoopVolumeInfoService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopVolumeInfoService {}
impl VolumeInfoService for NoopVolumeInfoService {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "volume_info",
            backend: "noop",
        })
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// volume_containing — inline oracle + proptest (the crate's pure logic fn)
// ─────────────────────────────────────────────────────────────────────
//
// `volume_containing` is the only pure-Rust logic fn in this module (a TOTAL
// `(Vec<VolumeInfo>, &Path) -> Option<VolumeInfo>` resolution). Per the house
// idiom (openapp-a11y `tests/ax_node_translation_proptest.rs`, the
// `filesystem.rs` H2 module) the coverage lives as an INLINE `#[cfg(test)]`
// module calling it directly. Deterministic oracles pin the nesting/longest-
// prefix/component-boundary cases; the proptest fuzzes the invariant that the
// winner is always an ancestor of `path` AND has the maximal mount-point depth.
#[cfg(test)]
mod volume_containing_tests {
    use super::*;
    use proptest::prelude::*;

    fn vol(mount: &str, name: &str) -> VolumeInfo {
        VolumeInfo {
            mount_point: PathBuf::from(mount),
            name: name.to_string(),
            total_bytes: 1_000,
            free_bytes: 100,
            important_usage_available_bytes: 250,
        }
    }

    #[test]
    fn nested_mounts_resolve_to_longest_prefix() {
        let volumes = vec![vol("/", "root"), vol("/Volumes/External", "ext")];
        // A path under the nested mount resolves to the nested volume, NOT the
        // root that is also a (shorter) prefix.
        let got = volume_containing(volumes.clone(), Path::new("/Volumes/External/photos/a.raw"));
        assert_eq!(got.as_ref().map(|v| v.name.as_str()), Some("ext"));
        // A path under root but NOT the nested mount resolves to root.
        let got = volume_containing(volumes, Path::new("/Users/me/file.txt"));
        assert_eq!(got.as_ref().map(|v| v.name.as_str()), Some("root"));
    }

    #[test]
    fn component_boundary_prevents_sibling_false_match() {
        let volumes = vec![
            vol("/", "root"),
            vol("/Volumes/External", "ext"),
            vol("/Volumes/External2", "ext2"),
        ];
        // `/Volumes/External2/...` must resolve to `ext2`, never to `ext` (a
        // byte-prefix would wrongly match `/Volumes/External`).
        let got = volume_containing(volumes, Path::new("/Volumes/External2/clip.mov"));
        assert_eq!(got.as_ref().map(|v| v.name.as_str()), Some("ext2"));
    }

    #[test]
    fn no_ancestor_yields_none() {
        // No volume is an ancestor (all mounts are under /Volumes; the path is
        // elsewhere and there is no root volume in the set).
        let volumes = vec![vol("/Volumes/A", "a"), vol("/Volumes/B", "b")];
        assert_eq!(volume_containing(volumes, Path::new("/etc/hosts")), None);
    }

    #[test]
    fn exact_mount_point_matches_itself() {
        let volumes = vec![vol("/", "root"), vol("/Volumes/External", "ext")];
        let got = volume_containing(volumes, Path::new("/Volumes/External"));
        assert_eq!(got.as_ref().map(|v| v.name.as_str()), Some("ext"));
    }

    proptest! {
        // The winner (when Some) is ALWAYS an ancestor of `path` AND has the
        // maximal mount-point component depth among all ancestors — the two
        // invariants that define "the volume containing path". When None, NO
        // volume is an ancestor.
        #![proptest_config(ProptestConfig::with_cases(2048))]
        #[test]
        fn winner_is_deepest_ancestor(
            mounts in prop::collection::vec("(/[a-c]{1,3}){0,4}", 0..6),
            path_str in "(/[a-c]{1,3}){0,6}",
        ) {
            let volumes: Vec<VolumeInfo> = mounts
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    // Empty string is not a valid mount; map "" to "/" so every
                    // entry is an absolute path (mount points always are).
                    let m = if m.is_empty() { "/" } else { m.as_str() };
                    vol(m, &format!("v{i}"))
                })
                .collect();
            let path = if path_str.is_empty() {
                PathBuf::from("/")
            } else {
                PathBuf::from(&path_str)
            };

            let got = volume_containing(volumes.clone(), &path);

            // Compute the oracle: max-depth ancestor.
            let best_depth = volumes
                .iter()
                .filter(|v| path.starts_with(&v.mount_point))
                .map(|v| v.mount_point.components().count())
                .max();

            match (got, best_depth) {
                (Some(w), Some(d)) => {
                    prop_assert!(path.starts_with(&w.mount_point), "winner must be an ancestor");
                    prop_assert_eq!(w.mount_point.components().count(), d, "winner must be deepest");
                }
                (None, None) => {}
                (g, b) => prop_assert!(false, "presence mismatch: got={:?} oracle_depth={:?}", g, b),
            }
        }
    }
}
