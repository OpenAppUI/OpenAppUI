//! macOS production [`VolumeInfoService`] real implementation — the mounted-
//! volume enumeration + per-volume capacity query, via `NSFileManager` +
//! `NSURL` resource values.
//!
//! # ARC-only memory (LEAK GATE 1)
//!
//! This backend uses **only** ARC-managed `objc2` types — every Objective-C
//! object it touches is a `Retained<T>` (or a `&T` borrowed from one), released
//! by ARC when the `Retained` drops. It does **not** call `getmntinfo(3)` (whose
//! libc-internal static buffer is not caller-owned) or any other manual-C-memory
//! API. Enumeration is `NSFileManager::mountedVolumeURLsIncludingResourceValuesForKeys:options:`
//! and the per-volume capacities come from
//! `NSURL::resourceValuesForKeys:error:` — both hand back autoreleased
//! Foundation objects that the wrapping [`autoreleasepool`] drains per call, so a
//! long-running caller that queries repeatedly does not accumulate autoreleased
//! temporaries (the malloc-zone-witness soak,
//! `tests/volume_info_soak_no_leak.rs`, proves the process heap stays flat over
//! 10_000 queries — sampling `libc::mstats().bytes_used`, which counts ObjC-
//! runtime allocations a Rust `#[global_allocator]` counter cannot see; the
//! manual `leaks --atExit` deep-check is in that file's rustdoc).
//!
//! # SAFETY
//!
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming
//! the contract that makes it sound, mirroring the discipline in
//! `crates/openapp-platform-services/src/macos/filesystem.rs`.
//!
//! # Bridges used
//!
//! - `NSFileManager::defaultManager()` — Apple-documented process-lifetime
//!   singleton accessor; returns a non-null `Retained<NSFileManager>`.
//! - `NSFileManager::mountedVolumeURLsIncludingResourceValuesForKeys:options:` —
//!   returns the mounted volumes as an autoreleased `NSArray<NSURL>` (or `nil`).
//!   The resource keys are PRE-FETCHED onto each returned URL, so the per-URL
//!   `resourceValuesForKeys:` below is a cheap cache read. `NSVolumeEnumerationSkipHiddenVolumes`
//!   drops the hidden/system helper mounts a user never sees in Finder.
//! - `NSURL::resourceValuesForKeys:error:` — returns an
//!   `NSDictionary<NSURLResourceKey, AnyObject>` of the requested resource
//!   values; the capacity values are `NSNumber`s, the volume name an `NSString`
//!   (Apple-documented key value types). objc2's `error:_` translation yields a
//!   `Result<_, Retained<NSError>>`; the `Err` arm maps onto
//!   [`PlatformError::FileSystem`] via `NSError::localizedDescription`.
//! - `NSURL::path()` — the volume's file-system path (the mount point).

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::path::PathBuf;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSDictionary, NSFileManager, NSNumber, NSString, NSURLResourceKey,
    NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeAvailableCapacityKey,
    NSURLVolumeLocalizedNameKey, NSURLVolumeNameKey, NSURLVolumeTotalCapacityKey,
    NSVolumeEnumerationOptions, NSURL,
};

use openapp_platform::PlatformError;

use crate::volume_info::{VolumeInfo, VolumeInfoService};
use crate::ServiceBackendKind;

/// macOS production [`VolumeInfoService`] — mounted-volume enumeration +
/// capacities via `NSFileManager` / `NSURL` resource values.
///
/// Reached via the [`crate::PlatformVolumeInfoService`] alias on macOS so user
/// code never names `#[cfg]` branches. Owns no objc2 state — the enumeration
/// goes through the `NSFileManager::defaultManager()` process-lifetime singleton
/// fetched per-call (mirroring
/// [`MacosFileSystemService`](crate::macos::filesystem::MacosFileSystemService)).
pub struct MacosVolumeInfoService {
    // No owned objc2 state — `NSFileManager::defaultManager()` is a
    // process-lifetime singleton fetched per-call (like `MacosFileSystemService`).
    _private: (),
}

impl MacosVolumeInfoService {
    /// Construct the macOS volume-info service. Pure-Rust constructor — the
    /// `NSFileManager` singleton is fetched per-call inside `list_volumes`, so
    /// `new()` registers no observer and needs no `MainThreadMarker`.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for MacosVolumeInfoService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosVolumeInfoService {}
impl VolumeInfoService for MacosVolumeInfoService {
    /// Enumerate mounted volumes + their capacities via
    /// `NSFileManager::mountedVolumeURLsIncludingResourceValuesForKeys:options:`
    /// then a per-URL `resourceValuesForKeys:`.
    ///
    /// A volume that does not report a total capacity (e.g. certain synthetic /
    /// network mounts) is skipped — the treemap footer wants real data volumes,
    /// not zero-capacity phantoms. Missing free / important-usage figures default
    /// to `0`.
    ///
    /// The whole body runs inside an [`autoreleasepool`] so every autoreleased
    /// Foundation temporary (the URL array, the per-URL dictionaries, the
    /// `NSString` paths/names) is drained before the call returns — only pure-Rust
    /// [`VolumeInfo`] values escape (LEAK GATE 1 / 2).
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::FileSystem { operation: "list_volumes", .. })`
    /// when the enumeration returns `nil`, or when a per-URL resource-value query
    /// returns an `NSError`.
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError> {
        autoreleasepool(|_pool| {
            // The resource keys to pre-fetch + read: name (+ localized fallback),
            // total, plain-free, and important-usage-free capacities.
            //
            // `NSURLResourceKey` aliases `NSString`, whose objc2 mutability
            // (`ImmutableWithMutableSubclass`) is NOT `IsRetainable`, so the
            // borrowed-slice `NSArray::from_slice` constructor is unavailable —
            // the crate builds NSString arrays via `Retained` + `from_vec`
            // instead (the `openapp-platform` clipboard `Retained::retain` +
            // `from_vec` precedent).
            //
            // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
            // SAFETY: each `NSURLVolume*Key` is an Apple-provided `extern "C"`
            // static `&'static NSURLResourceKey` (non-null framework constant);
            // `Retained::retain` increments its reference count into an owned
            // `Retained` that releases on drop.
            let keys: Retained<NSArray<NSURLResourceKey>> = unsafe {
                NSArray::from_vec(vec![
                    Retained::retain(NSURLVolumeNameKey as *const NSURLResourceKey as *mut _)
                        .expect("NSURLVolumeNameKey static is non-null"),
                    Retained::retain(
                        NSURLVolumeLocalizedNameKey as *const NSURLResourceKey as *mut _,
                    )
                    .expect("NSURLVolumeLocalizedNameKey static is non-null"),
                    Retained::retain(
                        NSURLVolumeTotalCapacityKey as *const NSURLResourceKey as *mut _,
                    )
                    .expect("NSURLVolumeTotalCapacityKey static is non-null"),
                    Retained::retain(
                        NSURLVolumeAvailableCapacityKey as *const NSURLResourceKey as *mut _,
                    )
                    .expect("NSURLVolumeAvailableCapacityKey static is non-null"),
                    Retained::retain(
                        NSURLVolumeAvailableCapacityForImportantUsageKey as *const NSURLResourceKey
                            as *mut _,
                    )
                    .expect("NSURLVolumeAvailableCapacityForImportantUsageKey static is non-null"),
                ])
            };

            // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
            // SAFETY: `NSFileManager::defaultManager()` is the Apple-documented
            // process-lifetime singleton accessor; returns a non-null
            // `Retained<NSFileManager>`.
            let fm: Retained<NSFileManager> = unsafe { NSFileManager::defaultManager() };

            // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
            // SAFETY: `mountedVolumeURLsIncludingResourceValuesForKeys:options:`
            // takes an optional pre-fetch key array (live `&keys`) + an options
            // bitflag; it returns an autoreleased `Option<Retained<NSArray<NSURL>>>`
            // (`nil` → `None`). Documented thread-safe.
            let urls = unsafe {
                fm.mountedVolumeURLsIncludingResourceValuesForKeys_options(
                    Some(&keys),
                    NSVolumeEnumerationOptions::NSVolumeEnumerationSkipHiddenVolumes,
                )
            }
            .ok_or_else(|| PlatformError::FileSystem {
                operation: "list_volumes",
                message: "NSFileManager mountedVolumeURLsIncludingResourceValuesForKeys:options: \
                          returned nil"
                    .to_string(),
            })?;

            let mut out = Vec::new();
            for url in urls.iter() {
                if let Some(info) = volume_info_from_url(url, &keys)? {
                    out.push(info);
                }
            }
            Ok(out)
        })
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::MacosVolumeInfo
    }
}

/// Build a [`VolumeInfo`] from one mounted-volume `NSURL` by reading the
/// pre-fetched capacity resource values. Returns `Ok(None)` for a volume that
/// reports no total capacity (skipped — not a real data volume).
///
/// Runs inside the caller's [`autoreleasepool`]; every Objective-C value it reads
/// is dropped before it returns (only the pure-Rust [`VolumeInfo`] escapes).
fn volume_info_from_url(
    url: &NSURL,
    keys: &NSArray<NSURLResourceKey>,
) -> Result<Option<VolumeInfo>, PlatformError> {
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `resourceValuesForKeys:error:` takes the live `&keys` array and
    // returns an autoreleased `NSDictionary<NSURLResourceKey, AnyObject>` of the
    // requested values (values pre-cached by the enumeration above), or an
    // `NSError`. objc2's `error:_` translation yields the `Result`.
    let dict: Retained<NSDictionary<NSURLResourceKey, AnyObject>> =
        unsafe { url.resourceValuesForKeys_error(keys) }.map_err(|nserror| {
            // `NSError::localizedDescription` is a SAFE objc2 binding.
            PlatformError::FileSystem {
                operation: "list_volumes",
                message: nserror.localizedDescription().to_string(),
            }
        })?;

    // A volume with no total-capacity value is not a real data volume (synthetic
    // / placeholder mount) — skip it.
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `NSURLVolumeTotalCapacityKey` is a Foundation-exported constant,
    // initialised when Foundation loads; reading the extern static is a plain load.
    // (Each key is an Apple-documented resource key whose value is an `NSNumber`
    // capacity or an `NSString` name — the casts in `dict_u64` / `dict_string`.)
    let total = match dict_u64(&dict, unsafe { NSURLVolumeTotalCapacityKey }) {
        Some(t) => t,
        None => return Ok(None),
    };
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `NSURLVolumeAvailableCapacityKey` is a Foundation-exported constant, initialised when
    // Foundation loads; reading the extern static is a plain load.
    let free = dict_u64(&dict, unsafe { NSURLVolumeAvailableCapacityKey }).unwrap_or(0);
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `NSURLVolumeAvailableCapacityForImportantUsageKey` is a Foundation-exported constant,
    // initialised when Foundation loads; reading the extern static is a plain load.
    let important = dict_u64(&dict, unsafe {
        NSURLVolumeAvailableCapacityForImportantUsageKey
    })
    // Volumes that don't report the important-usage figure fall back to the
    // plain free figure (so purgeable_estimate is 0, not a bogus negative).
    .unwrap_or(free);

    // Name: prefer the volume name, fall back to the localized name, then to the
    // mount point's last component (so a nameless volume still shows something).
    let mount_point = url_path(url);
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `NSURLVolumeNameKey` / `NSURLVolumeLocalizedNameKey` are Foundation-exported
    // constants, initialised when Foundation loads; reading the extern statics is a plain load.
    let name = dict_string(&dict, unsafe { NSURLVolumeNameKey })
        .or_else(|| dict_string(&dict, unsafe { NSURLVolumeLocalizedNameKey }))
        .unwrap_or_else(|| {
            mount_point
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });

    Ok(Some(VolumeInfo {
        mount_point,
        name,
        total_bytes: total,
        free_bytes: free,
        important_usage_available_bytes: important,
    }))
}

/// Read an `NSNumber`-valued resource key from `dict` as a `u64` (clamping a
/// negative `long long` to `0`), or `None` when the key is absent.
fn dict_u64(
    dict: &NSDictionary<NSURLResourceKey, AnyObject>,
    key: &NSURLResourceKey,
) -> Option<u64> {
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `objectForKey:` returns the retained value stored under `key`
    // (`Option<Retained<AnyObject>>`) — a plain dictionary lookup. Apple documents
    // the capacity keys' values as `NSNumber`, so casting the retrieved object to
    // `NSNumber` is sound; `longLongValue` is a safe objc2 accessor on it.
    let obj: Retained<AnyObject> = unsafe { dict.objectForKey(key) }?;
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: Apple documents the capacity keys' values as `NSNumber` (the lookup above), so `obj`
    // is an `NSNumber`.
    let num: Retained<NSNumber> = unsafe { Retained::cast(obj) };
    Some(num.longLongValue().max(0) as u64)
}

/// Read an `NSString`-valued resource key from `dict` as a Rust `String`, or
/// `None` when the key is absent.
fn dict_string(
    dict: &NSDictionary<NSURLResourceKey, AnyObject>,
    key: &NSURLResourceKey,
) -> Option<String> {
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `objectForKey:` returns the retained value stored under `key`.
    // Apple documents the name keys' values as `NSString`, so casting the
    // retrieved object to `NSString` is sound; `to_string` (Display) reads it.
    let obj: Retained<AnyObject> = unsafe { dict.objectForKey(key) }?;
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: Apple documents the name keys' values as `NSString` (the lookup above), so `obj` is
    // an `NSString`.
    let s: Retained<NSString> = unsafe { Retained::cast(obj) };
    Some(s.to_string())
}

/// The volume `NSURL`'s file-system path (mount point) as a [`PathBuf`], or the
/// root `/` when the URL reports no path (never expected for a mounted volume).
fn url_path(url: &NSURL) -> PathBuf {
    // TESTED-BY: openapp-platform-services::misc_3::seam_c4_volume_info_service::macos_real_backend_enumerates_root_volume_with_sane_capacities
    // SAFETY: `NSURL::path()` returns the autoreleased file-system path
    // `Option<Retained<NSString>>` for a file URL (a mounted volume URL always is
    // one). `to_string` (Display) reads it.
    match unsafe { url.path() } {
        Some(p) => PathBuf::from(p.to_string()),
        None => PathBuf::from("/"),
    }
}
