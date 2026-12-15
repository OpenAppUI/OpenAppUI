//! The build-time-filtered ICU4X data provider — the single seam every
//! formatter reaches CLDR data through.
//!
//! ## Why a blob, not `compiled_data`
//!
//! ICU4X 2.x ships `compiled_data` as the DEFAULT feature on every formatter
//! crate, which bakes the **full ~600KB CLDR set per data crate** into the
//! binary. The committed blob is filtered instead, at datagen time
//! (`cargo xtask i18n-datagen`), to the shipped languages
//! {ar, de, en, es, fr, it, ja} × the marker families the formatters load
//! (decimal, datetime, calendar, plurals, locale fallback, time zones,
//! currency, measurement units, relative time). This module embeds that blob
//! (`crates/openapp-i18n/data/openapp_i18n_v01.postcard`).
//!
//! All five formatter families construct over the [`provider`] seam via
//! `*::try_new_*_with_buffer_provider(&provider(), …)` — the buffer-provider path
//! — **never** the `compiled_data` `try_new`. The standing
//! `spec_c5_no_compiled_data_in_lockfile` fence keeps that discipline honest:
//! enabling `compiled_data` anywhere re-materializes a formatter `*_data` crate
//! in `Cargo.lock` and trips it.
//!
//! ## Caching shape — a `thread_local` `OnceCell`, NOT a `static`
//!
//! [`BLOB`] is `'static` (`include_bytes!` embeds it into the binary) so the
//! allocation-free [`BlobDataProvider::try_new_from_static_blob`] constructor
//! applies. **`BlobDataProvider` is `!Send` + `!Sync`** in `icu_provider_blob`
//! 2.2, however: its backing `Yoke<…, Option<Cart>>` names `Cart`, whose
//! `CartInner` is `Rc`-backed — so a process-wide `static OnceLock<BlobDataProvider>`
//! does NOT compile (`Sync` is required for a shared `static`). The seam is
//! therefore cached per-thread in a [`OnceCell`] inside a `thread_local!`, and
//! `provider()` hands back a cheap `Clone`. For a `try_new_from_static_blob`
//! provider the `Cart` is `None` (it borrows the `'static` bytes directly, no
//! heap copy), so each per-thread init is a trivial yoke over the embedded
//! blob and the clone is an `Rc`-free, allocation-free bump. The formatter
//! constructors borrow the returned value (`&(impl BufferProvider)`) for the
//! duration of construction only, so an owned-clone return is exactly what they
//! consume.
//!
//! > **API-shape note.** A `provider() -> &'static
//! > BlobDataProvider` over a `static OnceLock` would need the provider to
//! > be `Send + Sync`. The real `icu_provider_blob` 2.2 type is `!Send`, so
//! > the sound realization is this `thread_local` `OnceCell` returning a cheap
//! > clone — the single-deserialize-then-share intent and the
//! > `try_new_from_static_blob` buffer-provider path are preserved.

use icu_provider_blob::BlobDataProvider;
use std::cell::OnceCell;

/// The committed, build-time-filtered ICU4X data blob (produced by the
/// `cargo xtask i18n-datagen` step). `include_bytes!` embeds these
/// EXACT bytes 1:1 into the binary — they ARE the binary-size term
/// `cargo bloat --release` measures (Dependency_Roadmap.md:185); the blob is
/// the shipped artifact, not a proxy for it. The relative path resolves from
/// this file's `src/` directory to the committed blob under `data/`.
static BLOB: &[u8] = include_bytes!("../data/openapp_i18n_v01.postcard");

thread_local! {
    /// Per-thread cache of the deserialized buffer provider. `BlobDataProvider`
    /// is `!Send` (see the module doc), so the cache cannot be a process-wide
    /// `static`; the `try_new_from_static_blob` provider is allocation-free over
    /// the embedded `'static` blob, so a per-thread one-time deserialize is cheap.
    static PROVIDER: OnceCell<BlobDataProvider> = const { OnceCell::new() };
}

/// The buffer provider deserializing the committed blob — the single
/// construction point every formatter in this crate shares.
///
/// Built once per thread (the provider is `!Send`) and handed back as a cheap
/// `Clone`. The number + date formatters construct over
/// it via `*::try_new_with_buffer_provider(&provider(), …)`, NEVER the
/// `compiled_data` `try_new`.
///
/// # Panics
///
/// Panics if the committed blob does not deserialize as a [`BlobDataProvider`].
/// The blob is a checked-in build artifact verified by the C5 byte-budget +
/// freshness witnesses, so a deserialization failure here means the committed
/// `data/openapp_i18n_v01.postcard` is corrupt or was produced by an
/// incompatible `icu_provider_blob` version — a hard build-artifact fault, not
/// a recoverable runtime condition.
//
// `allow(dead_code)`: the first in-crate caller is the C4 number formatter
// (p5i18n-10) `DecimalFormatter::try_new_with_buffer_provider(&provider(), …)`,
// which lands in a later card (ruling R2 sequences this provider seam AHEAD of
// the formatters). Until then `provider()` has no caller in this crate.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn provider() -> BlobDataProvider {
    PROVIDER.with(|cell| {
        cell.get_or_init(|| {
            BlobDataProvider::try_new_from_static_blob(BLOB).expect(
                "committed openapp_i18n_v01.postcard blob must deserialize as a BlobDataProvider",
            )
        })
        .clone()
    })
}
