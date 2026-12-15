//! HARD-RED architecture-conformance guards for documented-but-missing Phase 4
//! widget APIs in the `openapp-widgets` crate (ContextMenu attach API §23,
//! Toast queue §36).
//!
//! Each test reads the owning source file via CARGO_MANIFEST_DIR and asserts the
//! DOCUMENTED symbol/signature is present. They COMPILE today (no nonexistent
//! symbol is referenced in code) and FAIL today (the symbols are absent); they
//! turn GREEN when the feature is implemented per docs/WIDGETS.md.

use std::fs;

fn context_menu_src() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/context_menu.rs"))
        .expect("crates/openapp-widgets/src/context_menu.rs must be readable")
}

fn toast_src() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/toast.rs"))
        .expect("crates/openapp-widgets/src/toast.rs must be readable")
}

// SPEC-RED: ContextMenuWrapper<W> attach return type — ARCH docs/WIDGETS.md §23 L944
// status=missing: `ContextMenuWrapper` appears in no source file. §23 specifies
// the `WidgetContextMenu::context_menu(self, menu) -> ContextMenuWrapper<Self>`
// attach API. Source-presence guard.
//
// Search the whole src/ tree (not just context_menu.rs) so this greens wherever
// the wrapper type ultimately lands.
#[test]
fn context_menu_wrapper_type_exists() {
    let src_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut found = false;
    for entry in fs::read_dir(src_dir).expect("src/ readable") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let contents = fs::read_to_string(&path).unwrap_or_default();
        if contents.contains("ContextMenuWrapper") {
            found = true;
            break;
        }
    }
    // Also keep a direct reference to the most likely owning module for clarity.
    let _ = context_menu_src();
    assert!(
        found,
        "WIDGETS.md §23 L944 specifies the attach API \
         `fn context_menu(self, menu: ContextMenu) -> ContextMenuWrapper<Self>` \
         returning a `ContextMenuWrapper<W>` type, but no source file under \
         crates/openapp-widgets/src/ mentions `ContextMenuWrapper`."
    );
}

// Toast severity: ONE builder over the shared `Severity` (the badge's and the
// banner's enum), no toast-only duplicate of the four levels.
#[test]
fn toast_severity_builder_takes_the_shared_severity() {
    let src = toast_src();
    let has_builder = src.contains("pub fn severity(mut self, severity: Severity) -> Self");
    let has_duplicate = src.contains("enum ToastLevel");
    assert!(
        has_builder && !has_duplicate,
        "Toast must set its severity through `severity(Severity)` and declare no \
         toast-only level enum (has_builder={has_builder}, has_duplicate={has_duplicate})"
    );
}

// SPEC-RED: Toast::icon(self, icon: Icon) -> Self — ARCH docs/WIDGETS.md §36 L1455
// status=missing: Toast has only duration() and action() builders; no icon().
#[test]
fn toast_icon_builder_exists() {
    let src = toast_src();
    assert!(
        src.contains("fn icon"),
        "WIDGETS.md §36 L1455 specifies `Toast::icon(self, icon: Icon) -> Self` \
         (overrides the level icon), but crates/openapp-widgets/src/toast.rs has \
         no `icon` builder method."
    );
}

// SPEC — owner ruling #1 (audit 2026-09, A6-15 / W3): the per-toast dismiss
// notification is the bound `visible: Signal<bool>` (`Toast::visible(sig)`;
// the queue writes `true` on slot entry, `false` on EVERY dismissal path) —
// the `on_dismiss(closure)` builder is DELETED and must not come back.
// (INVERTED from the pre-ruling `toast_on_dismiss_builder_exists` guard —
// same source-presence idiom, pinning the ruling instead of the callback.)
#[test]
fn toast_visible_signal_builder_replaces_on_dismiss() {
    let src = toast_src();
    assert!(
        src.contains(
            "pub fn visible(mut self, visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self"
        ),
        "WIDGETS.md §36 (owner ruling #1): `Toast::visible(self, visible: Signal<bool>) -> Self` \
         binds the caller-owned dismiss channel, but crates/openapp-widgets/src/toast.rs has no \
         such builder."
    );
    assert!(
        !src.contains("pub fn on_dismiss"),
        "owner ruling #1: Toast must NOT expose a `pub fn on_dismiss(..)` callback builder — \
         observe the bound `visible` Signal's falling edge with an `effect`."
    );
}
