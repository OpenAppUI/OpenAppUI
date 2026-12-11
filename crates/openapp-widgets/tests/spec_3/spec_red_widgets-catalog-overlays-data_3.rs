//! SPEC-RED conformance guards for chunk `widgets-catalog-overlays-data#3`.
//!
//! Each test pins a documented-but-currently-MISSING Phase 4 architecture
//! feature for the Toast queue (`docs/WIDGETS.md` §36) and Breadcrumb
//! (`docs/WIDGETS.md` §39). Every symbol asserted here is ABSENT from the
//! owning source file today, so these are **source-presence** guards: they
//! read the target source via `CARGO_MANIFEST_DIR` and assert the spec'd
//! symbol/signature substring is present.
//!
//! Status today: these FAIL (RED). They turn GREEN only when the documented
//! API is implemented in the cited source file. They never call a
//! nonexistent symbol, so the test crate still compiles.

use std::fs;

/// Read the owning crate source file (relative to this crate's manifest dir).
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("could not read source `{path}`: {e}"))
}

const TOAST_SRC: &str = "src/toast.rs";
const BREADCRUMB_SRC: &str = "src/breadcrumb.rs";

// ---------------------------------------------------------------------------
// Toast / ToastQueue (docs/WIDGETS.md §36)
// ---------------------------------------------------------------------------

// SPEC-RED: Toast::show_in(self, window: &WindowHandle) — ARCH docs/WIDGETS.md §36 L1463-1464
//
// finding widgets-catalog-overlays-data:C56 (status=missing, kind=api-signature)
// Spec: `pub fn show_in(self, window: &WindowHandle);` dispatches the toast to
// a specific window's queue. Today toast.rs has only `Toast::show` (L318) and
// no `WindowHandle` parameter anywhere in the module.
#[test]
fn toast_show_in_dispatches_to_window() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("fn show_in"),
        "docs/WIDGETS.md §36 L1463-1464 requires `Toast::show_in(self, window: &WindowHandle)` \
         to dispatch a toast to a specific window, but `{TOAST_SRC}` has no `fn show_in`. \
         Today the only show is `Toast::show` (L318)."
    );
    assert!(
        src.contains("WindowHandle"),
        "docs/WIDGETS.md §36 L1463-1464: `show_in` takes a `&WindowHandle`, but `{TOAST_SRC}` \
         references no `WindowHandle` type at all."
    );
}

// SPEC-RED: ToastQueue::for_window(window: &WindowHandle) -> Self — ARCH docs/WIDGETS.md §36 L1474
//
// finding widgets-catalog-overlays-data:C59 (status=missing, kind=api-signature)
// Spec: `pub fn for_window(window: &WindowHandle) -> Self;` — the per-window
// queue manager constructor apps call once during App setup. Today the only
// constructors are `ToastQueue::new()` (L520) and `with_max_visible(n)` (L525).
#[test]
fn toast_queue_for_window_constructor_exists() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("fn for_window"),
        "docs/WIDGETS.md §36 L1474 requires `ToastQueue::for_window(window: &WindowHandle) -> Self`, \
         but `{TOAST_SRC}` has no `fn for_window`. Today the constructors are `new()` and \
         `with_max_visible(n)`."
    );
}

// SPEC-RED: ToastQueue::position(self, position: ToastPosition) -> Self — ARCH docs/WIDGETS.md §36 L1475
//
// finding widgets-catalog-overlays-data:C60 (status=missing, kind=api-signature)
// Spec: `pub fn position(self, position: ToastPosition) -> Self; // default BottomTrailing`.
// Today positioning is hardcoded to bottom-right (compute_slide_xs / slot
// stacking); there is no `position` builder and no `ToastPosition` type.
#[test]
fn toast_queue_position_builder_exists() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("fn position"),
        "docs/WIDGETS.md §36 L1475 requires `ToastQueue::position(self, position: ToastPosition) -> Self` \
         (default BottomTrailing), but `{TOAST_SRC}` has no `fn position`. Positioning is hardcoded \
         to bottom-right today."
    );
    assert!(
        src.contains("ToastPosition"),
        "docs/WIDGETS.md §36 L1475: `position` takes a `ToastPosition`, but `{TOAST_SRC}` references \
         no `ToastPosition` type."
    );
}

// SPEC-RED: ToastQueue::install(self) — ARCH docs/WIDGETS.md §36 L1477
//
// finding widgets-catalog-overlays-data:C62 (status=missing, kind=api-signature)
// Spec: `pub fn install(self);` — an inherent consuming method on ToastQueue.
// Today installation is the FREE function `install_thread_local_queue(queue)`
// (L1064); there is no `ToastQueue::install(self)` method.
#[test]
fn toast_queue_install_method_exists() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("fn install(self)"),
        "docs/WIDGETS.md §36 L1477 requires the consuming method `ToastQueue::install(self)`, \
         but `{TOAST_SRC}` has no `fn install(self)`. Today install is the free function \
         `install_thread_local_queue(queue)` (L1064)."
    );
}

// SPEC-RED: enum ToastPosition { 6 variants } — ARCH docs/WIDGETS.md §36 L1480-1483
//
// finding widgets-catalog-overlays-data:C63 (status=missing, kind=type-exists)
// Spec: a public enum `ToastPosition` with variants BottomTrailing,
// BottomCenter, BottomLeading, TopTrailing, TopCenter, TopLeading.
// Today no `ToastPosition` type exists anywhere in the workspace.
#[test]
fn toast_position_enum_with_six_variants_exists() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("enum ToastPosition"),
        "docs/WIDGETS.md §36 L1480-1483 requires a public `enum ToastPosition`, but `{TOAST_SRC}` \
         declares no such enum."
    );
    for variant in [
        "BottomTrailing",
        "BottomCenter",
        "BottomLeading",
        "TopTrailing",
        "TopCenter",
        "TopLeading",
    ] {
        assert!(
            src.contains(variant),
            "docs/WIDGETS.md §36 L1480-1483: `ToastPosition` must include the `{variant}` variant, \
             but `{TOAST_SRC}` does not mention it."
        );
    }
}

// SPEC-RED: free fn toast(message: impl Into<String>) — ARCH docs/WIDGETS.md §36 L1485-1486
//
// finding widgets-catalog-overlays-data:C64 (status=missing, kind=api-signature)
// Spec: `pub fn toast(message: impl Into<String>);` — convenience free function
// that dispatches an Info toast with default duration. Today no such free fn
// exists (lib.rs L264 re-exports do not include a `toast` fn). NOTE: the test
// module in toast.rs contains `fn toast_*` test fns, so we assert the full
// `pub fn toast(message:` signature, which is absent today.
#[test]
fn toast_free_function_dispatch_entry_exists() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("pub fn toast(message"),
        "docs/WIDGETS.md §36 L1485-1486 requires the convenience free function \
         `pub fn toast(message: impl Into<String>)` (dispatches an Info toast with default \
         duration), but `{TOAST_SRC}` declares no such free function."
    );
}

// SPEC-RED: Esc dismisses the most recent toast — ARCH docs/WIDGETS.md §36 L1495
//
// finding widgets-catalog-overlays-data:C69 (status=missing, kind=behavior)
// Spec default behavior: "Esc dismisses the most recent." Today the Overlay
// impl (L844-905) implements tick/set_viewport_size/set_hover/paint/
// accessibility_nodes only — there is NO key-event handling; the module has no
// reference to an `Escape` key at all. A source-presence guard: the Escape
// handler will reference an `Escape` key variant once implemented.
#[test]
fn toast_queue_handles_escape_to_dismiss_most_recent() {
    let src = read_src(TOAST_SRC);
    assert!(
        src.contains("Escape"),
        "docs/WIDGETS.md §36 L1495 specifies `Esc dismisses the most recent` toast, but `{TOAST_SRC}` \
         has no Escape/key handling — the Overlay impl wires tick/paint/hover/a11y only and never \
         references an `Escape` key."
    );
}

// ---------------------------------------------------------------------------
// Breadcrumb (docs/WIDGETS.md §39)
// ---------------------------------------------------------------------------

// SPEC-RED: Breadcrumb::icon(self, f: impl Fn(&T) -> Option<Icon>) -> Self — ARCH docs/WIDGETS.md §39 L1640
//
// finding widgets-catalog-overlays-data:C104 (status=missing, kind=api-signature)
// Spec: `pub fn icon(self, f: impl Fn(&T) -> Option<Icon> + 'static) -> Self;`
// — per-segment icon support. Today Breadcrumb builder methods are
// accessibility/label/collapse_threshold/on_click only; there is no `icon`
// method (no per-segment icon support in v0.1).
#[test]
fn breadcrumb_per_segment_icon_builder_exists() {
    let src = read_src(BREADCRUMB_SRC);
    assert!(
        src.contains("fn icon"),
        "docs/WIDGETS.md §39 L1640 requires `Breadcrumb::icon(self, f: impl Fn(&T) -> Option<Icon> \
         + 'static) -> Self`, but `{BREADCRUMB_SRC}` has no `fn icon` builder. Today the only \
         builders are accessibility/label/collapse_threshold/on_click."
    );
}

// SPEC-RED: Breadcrumb::separator(self, separator: BreadcrumbSeparator) -> Self — ARCH docs/WIDGETS.md §39 L1641
//
// finding widgets-catalog-overlays-data:C105 (status=missing, kind=api-signature)
// Spec: `pub fn separator(self, separator: BreadcrumbSeparator) -> Self;`
// (Chevron default, Slash, Custom). Today the chevron `>` separator is
// hardcoded in paint; there is no `separator` builder and no
// `BreadcrumbSeparator` type. NOTE: the bare word "separator" appears in
// doc comments, so we assert the `fn separator` builder AND the
// `BreadcrumbSeparator` type — both absent today.
#[test]
fn breadcrumb_separator_builder_and_type_exist() {
    let src = read_src(BREADCRUMB_SRC);
    assert!(
        src.contains("fn separator"),
        "docs/WIDGETS.md §39 L1641 requires `Breadcrumb::separator(self, separator: BreadcrumbSeparator) \
         -> Self`, but `{BREADCRUMB_SRC}` has no `fn separator` builder. The chevron `>` separator is \
         hardcoded in paint today."
    );
    assert!(
        src.contains("BreadcrumbSeparator"),
        "docs/WIDGETS.md §39 L1641/L1648 requires a `BreadcrumbSeparator` enum (Chevron/Slash/Custom), \
         but `{BREADCRUMB_SRC}` references no `BreadcrumbSeparator` type."
    );
}
