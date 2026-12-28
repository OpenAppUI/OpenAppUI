//! CM-4 source-presence witnesses for `show_native_context_menu` — the native
//! macOS context-menu POP-UP presenter that extends CM-2's translator module
//! (`crate::macos::context_menu`).
//!
//! ## Why source-presence (AP#15), not a live behavioral pop
//!
//! `show_native_context_menu` runs AppKit's `popUpMenuPositioningItem:` NESTED
//! MODAL TRACKING LOOP against a LIVE `NSView` on the MAIN thread — it cannot be
//! exercised end-to-end under `cargo test` (no live winit window + no main-thread
//! run loop in a libtest worker). The ONE runtime-observable slice — that calling
//! it OFF the main thread returns `Err` via the `MainThreadMarker` gate and never
//! crashes — is a real `#[test]` living inline in the module
//! (`off_main_thread_returns_err_never_crashes`, `src/macos/context_menu.rs`).
//! Everything else (the presence of the `popUpMenuPositioningItem` call, the
//! main-thread gate, the null-view guard, the flipped-coordinate contract) is
//! pinned HERE by reading the production source at RUNTIME (`std::fs`, so a moved
//! file fails loudly), stripping comment lines so a COMMENT cannot green a
//! code-structure assertion (band-aid immune), and asserting the real tokens are
//! present.
//!
//! ## AP#18 (revert-replay)
//!
//! Reverting the presenter — removing the `popUpMenuPositioningItem_atLocation_inView`
//! call, the `MainThreadMarker::new()` gate, or the `is_null()` view guard — must
//! turn the matching assertion RED again. Each assertion keys on a real,
//! comment-stripped source token, not a proxy, so a revert cannot be masked.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness stands as the regression guard for the CM-4 native-pop presenter
//! surface. It is dependency-free (std-only) and ungated (it reads the source file
//! on every OS; the file exists on disk regardless of `target_os`).
//!
//! Plan home: the CM (native context menu) campaign — CM-4 = the pop-up call in
//! `macos/context_menu.rs`.

use std::fs;
use std::path::{Path, PathBuf};

/// Path to the CM-2/CM-4 module under this crate's `src/`.
const CONTEXT_MENU_RS: &str = "macos/context_menu.rs";

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required token in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ─────────────────────────────────────────────────────────────────────────
// CM-4 (signature) — the presenter exists with the documented signature
// ─────────────────────────────────────────────────────────────────────────

/// The `show_native_context_menu` presenter must exist with the CM-4 signature:
/// an opaque `*mut c_void` NSView pointer (the AccessKit-boundary carrier), a
/// LOGICAL `openapp_geo::Point`, a `&[NativeContextItem]` slice, returning
/// `Result<(), openapp_platform::PlatformError>`.
#[test]
fn show_native_context_menu_fn_exists_with_documented_signature() {
    let src = strip_comment_lines(&src_file(CONTEXT_MENU_RS));

    assert!(
        src.contains("pub fn show_native_context_menu"),
        "CONTRACT (CM-4): a public `show_native_context_menu` presenter must exist \
         in src/{CONTEXT_MENU_RS} (extends CM-2's translator module). Comments are \
         stripped before this check; only a real fn declaration satisfies it."
    );

    // Pin the load-bearing signature elements: the opaque NSView carrier, the
    // logical Point, the item slice, and the PlatformError result. Kept as
    // independent token checks so a reshaped-but-equivalent signature (e.g.
    // re-ordered `use` aliases) still satisfies them.
    for (token, why) in [
        (
            "ns_view: *mut std::ffi::c_void",
            "the opaque NSView* carrier crossing the AccessKit boundary \
             (WindowHandle::ns_view_ptr)",
        ),
        (
            "at: openapp_geo::Point",
            "the LOGICAL, view-local, top-left click location",
        ),
        (
            "items: &[NativeContextItem]",
            "the flattened context-menu items (CM-2's seam type)",
        ),
        (
            "Result<(), openapp_platform::PlatformError>",
            "the platform-error result (MenuCreation on the off-main / null-view arms)",
        ),
    ] {
        assert!(
            src.contains(token),
            "CONTRACT (CM-4): show_native_context_menu's signature must carry \
             `{token}` — {why}. Not found in comment-stripped src/{CONTEXT_MENU_RS}."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// CM-4 (pop) — the popUpMenuPositioningItem: presentation call is present
// ─────────────────────────────────────────────────────────────────────────

/// The presenter must actually POP the menu via
/// `popUpMenuPositioningItem:atLocation:inView:` (objc2-app-kit 0.2.2
/// `generated/NSMenu.rs:113`) — the whole point of CM-4. A translate-only body
/// (CM-2) must NOT green this.
#[test]
fn popupmenu_positioning_item_call_present() {
    let src = strip_comment_lines(&src_file(CONTEXT_MENU_RS));
    assert!(
        src.contains("popUpMenuPositioningItem_atLocation_inView"),
        "CONTRACT (CM-4): show_native_context_menu must present the NSMenu via \
         `popUpMenuPositioningItem_atLocation_inView` (objc2-app-kit's binding for \
         `popUpMenuPositioningItem:atLocation:inView:`). Comment lines stripped; \
         only a real call site satisfies this. EXPECTED RED until CM-4's pop lands."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CM-4 (main-thread gate) — MainThreadMarker::new() guards the AppKit surface
// ─────────────────────────────────────────────────────────────────────────

/// Every NSMenu/NSView method the presenter calls is AppKit main-thread-only, so
/// the fn must gate on `MainThreadMarker::new()` (returning `Err` off-main),
/// EXACTLY like `menu::inner::build_and_install` (macos/menu.rs:155). This gate is
/// what makes the off-main `off_main_thread_returns_err_never_crashes` unit test
/// return `Err` instead of reaching AppKit on the wrong thread.
#[test]
fn main_thread_marker_gate_present() {
    let src = strip_comment_lines(&src_file(CONTEXT_MENU_RS));
    assert!(
        src.contains("MainThreadMarker::new()"),
        "CONTRACT (CM-4): show_native_context_menu must gate on \
         `MainThreadMarker::new()` (Err off the AppKit main thread), mirroring \
         build_and_install (macos/menu.rs:155). Comment lines stripped; only a real \
         gate satisfies this. EXPECTED RED until CM-4 lands."
    );
    assert!(
        src.contains("PlatformError::MenuCreation"),
        "CONTRACT (CM-4): the off-main (and null-view) failure must surface as \
         `PlatformError::MenuCreation` (the closest ARCH §14.1 variant, per CM-4). \
         Comment lines stripped; only a real construction satisfies this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CM-4 (null-view guard) — never dereference a null NSView (no UB)
// ─────────────────────────────────────────────────────────────────────────

/// `WindowHandle::ns_view_ptr()` yields `None` in headless / pre-create /
/// post-close, which the widget chokepoint flattens to a null pointer. The
/// presenter must reject a null view with an `Err` rather than dereferencing it
/// (no UB). This arm is unreachable from the off-main unit test (the main-thread
/// gate fires first), so it is source-witnessed here.
#[test]
fn null_view_guard_present() {
    let src = strip_comment_lines(&src_file(CONTEXT_MENU_RS));
    assert!(
        src.contains("is_null()"),
        "CONTRACT (CM-4): show_native_context_menu must guard the null NSView* \
         pointer with `is_null()` and return Err — never dereference it (no UB). \
         Comment lines stripped; only a real guard satisfies this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CM-4 (coordinate contract) — the flipped-view citation is documented
// ─────────────────────────────────────────────────────────────────────────

/// winit's `WinitView` is FLIPPED (`isFlipped() == true`, winit-0.30.13
/// platform_impl/macos/view.rs:159), so a LOGICAL top-left view-local point
/// passes straight through to `popUpMenuPositioningItem`'s location WITHOUT a
/// y-flip. CM-4 requires this be cited at the call site. Asserted on the RAW
/// (un-stripped) source because the citation lives in a code COMMENT by design.
#[test]
fn flipped_coordinate_contract_is_cited() {
    let raw = src_file(CONTEXT_MENU_RS);
    assert!(
        raw.contains("isFlipped") && raw.contains("view.rs:159"),
        "CONTRACT (CM-4): the coordinate contract — winit's flipped `WinitView` \
         (`isFlipped() == true`, platform_impl/macos/view.rs:159) so logical \
         top-left coords pass through unflipped — must be CITED at the pop-up call \
         site. This is a documentation guard (asserted on the raw source, since the \
         citation is a comment)."
    );
}
