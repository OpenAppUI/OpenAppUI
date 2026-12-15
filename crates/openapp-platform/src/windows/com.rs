//! COM apartment ownership on Windows.
//!
//! # The rule
//!
//! * The **main (winit) thread is a single-threaded apartment (STA)**,
//!   initialised exactly once by `ensure_main_sta` before the first window.
//!   winit 0.30.13 calls `OleInitialize(NULL)` at window creation
//!   (`platform_impl/windows/window.rs:1168-1175`) and panics on
//!   `RPC_E_CHANGED_MODE`, so whoever initialises COM first on that thread
//!   must pick a mode `OleInitialize` accepts — STA. `ensure_main_sta` runs in
//!   `run_app` right after the event loop is built and is **never** paired
//!   with `CoUninitialize`: the apartment lives as long as the thread.
//! * **Worker threads own their apartment with an RAII guard**:
//!   `ComApartment::mta` for free-threaded work (spell checking over
//!   `ISpellChecker`, background shell queries), `ComApartment::sta` when a
//!   component demands it. The guard calls `CoUninitialize` on drop, balancing
//!   its own `CoInitializeEx`.
//! * Services that touch COM from the main thread (`SHOpenFolderAndSelectItems`,
//!   `IApplicationAssociationRegistration`, `ITaskbarList3`) need no per-call
//!   initialisation — the main STA covers them.
//!
//! Any dependency that initialised the main thread as MTA first would make
//! winit panic at the first window; none in the current graph does
//! (`accesskit_windows` drives UIA on the UI thread under the same STA).
//!
//! # SAFETY
//!
//! Every Win32 call sits in an `unsafe {}` block with a `// SAFETY:` comment
//! naming the contract.

use std::cell::Cell;
use std::marker::PhantomData;

use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoGetApartmentType, CoInitializeEx, CoUninitialize, APTTYPE, APTTYPEQUALIFIER, APTTYPE_MAINSTA,
    APTTYPE_MTA, APTTYPE_NA, APTTYPE_STA, COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    COINIT_MULTITHREADED,
};

use crate::error::PlatformError;

thread_local! {
    static MAIN_STA_READY: Cell<bool> = const { Cell::new(false) };
}

/// The apartment kind of the calling thread, as `CoGetApartmentType` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ApartmentKind {
    /// Single-threaded apartment (including the process's main STA).
    Sta,
    /// Multi-threaded apartment.
    Mta,
    /// Neutral apartment.
    Neutral,
}

/// The calling thread's apartment, or `None` when COM is not initialised on
/// it (`CO_E_NOTINITIALIZED`).
pub fn current_apartment() -> Option<ApartmentKind> {
    let mut kind = APTTYPE(0);
    let mut qualifier = APTTYPEQUALIFIER(0);
    // SAFETY: both out-params are valid, writable locals.
    unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }.ok()?;
    Some(match kind {
        APTTYPE_STA | APTTYPE_MAINSTA => ApartmentKind::Sta,
        APTTYPE_MTA => ApartmentKind::Mta,
        APTTYPE_NA => ApartmentKind::Neutral,
        _ => return None,
    })
}

fn co_initialize(coinit: COINIT, who: &'static str) -> Result<(), PlatformError> {
    // SAFETY: pvReserved must be NULL; the flags are a valid COINIT set.
    let hr = unsafe { CoInitializeEx(None, coinit) };
    match hr {
        S_OK | S_FALSE => Ok(()),
        RPC_E_CHANGED_MODE => Err(PlatformError::WindowCreation {
            backend: "win32",
            message: format!(
                "{who}: CoInitializeEx returned RPC_E_CHANGED_MODE — another component \
                 already initialised this thread's COM apartment in a different mode"
            ),
        }),
        other => Err(PlatformError::WindowCreation {
            backend: "win32",
            message: format!("{who}: CoInitializeEx failed: {other}"),
        }),
    }
}

/// Initialise the calling thread as an STA (`COINIT_APARTMENTTHREADED |
/// COINIT_DISABLE_OLE1DDE`) once; later calls on the same thread are
/// no-ops. The apartment is intentionally never uninitialised (winit's
/// `OleInitialize` at window creation must find it in place and it must
/// outlive every window).
///
/// # Errors
///
/// `PlatformError::WindowCreation { backend: "win32", .. }` when COM refuses
/// — in particular `RPC_E_CHANGED_MODE`, which means something initialised
/// the thread as MTA first; winit would panic at the first window in that
/// state, so the caller should fail loudly rather than continue.
#[cfg_attr(debug_assertions, inline(never))]
pub fn ensure_main_sta() -> Result<(), PlatformError> {
    if MAIN_STA_READY.with(Cell::get) {
        return Ok(());
    }
    co_initialize(
        COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        "ensure_main_sta",
    )?;
    MAIN_STA_READY.with(|ready| ready.set(true));
    Ok(())
}

/// An RAII COM apartment for a worker thread: `CoInitializeEx` on
/// construction, `CoUninitialize` on drop, on the constructing thread only
/// (`!Send` by construction).
#[must_use = "dropping the guard uninitialises the apartment immediately"]
pub struct ComApartment {
    _not_send: PhantomData<*const ()>,
}

impl ComApartment {
    /// Join (or create) the multi-threaded apartment on this thread.
    pub fn mta() -> Result<Self, PlatformError> {
        co_initialize(
            COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE,
            "ComApartment::mta",
        )?;
        Ok(Self {
            _not_send: PhantomData,
        })
    }

    /// Create a single-threaded apartment on this thread (for components
    /// that require one; the thread must then pump messages).
    pub fn sta() -> Result<Self, PlatformError> {
        co_initialize(
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            "ComApartment::sta",
        )?;
        Ok(Self {
            _not_send: PhantomData,
        })
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx in the constructor,
        // on the same thread (the guard is !Send).
        unsafe { CoUninitialize() };
    }
}
