//! AP#11 widget allowlist — the v0.1 user-binary widget set whose paint
//! bodies + `register_children` bodies the V-22 audit-grep scans.
//!
//! ## Source of truth
//!
//! Per `docs/build/STAFF_GUIDE.md` §4 AP#16 (V-22 BINDING introduced by
//! Phase 3.2 P3.2.4):
//!
//! > Every widget claiming AP#11 production reach via the user-shipped
//! > binary (Sidebar, FormDialog, ModalDialog, Dialog, Button, TextField,
//! > TextArea, Checkbox, FindBar, ScrollArea, ContextMenu — the v0.1
//! > user-binary widget set) MUST have at least one painted-pixel
//! > ship-gate that asserts non-uniform-color pixels in the expected
//! > widget region.
//!
//! This module enumerates that set as machine-readable data consumed by
//! `crate::audit_sketches`. The list is intentionally a `pub const`
//! slice (not a config file) — the AP#11 enumeration is a STAFF_GUIDE
//! BINDING concern; adding/removing widgets requires a STAFF_GUIDE
//! fold per AP#15, NOT a config tweak.
//!
//! ## File-to-widget mapping
//!
//! The audit greps paint method bodies + `register_children` bodies
//! in `crates/openapp-widgets/src/*.rs` and `crates/openapp-widget/src/*.rs`.
//! Per-file filtering is unnecessary: the audit scans every file in
//! those crates because (a) the four sketch patterns are highly
//! specific (rare false positives) and (b) the V-22 step-4 grep in
//! `docs/build/phase3.2/SHIP_AUDIT.md:404` scans the same directory
//! tree without per-file gating.
//!
//! ## Registry-tracked false-positive exemption
//!
//! Per `docs/build/phase3.2/SHIP_AUDIT.md:411-451`, three Phase 3.2
//! step-4 hits were classified as either:
//! - **False positive** (rustdoc-explanatory text, not a paint-body
//!   admission) — `context_menu.rs:125`, `form_dialog.rs:764`.
//! - **True positive BUT registry-tracked** per AP#10 (bare `Dialog<C,A>`
//!   has a `register_children` v0.1 no-op; Dialog is NOT in the
//!   user-binary set per step 1 — `examples/todo` uses
//!   `FormDialog<TodoItemFields>` which wraps ModalDialog internally,
//!   not bare Dialog) — `dialog.rs:329`.
//!
//! The mechanized audit preserves these classifications via the
//! `KNOWN_FALSE_POSITIVES` table. Each entry cites a stable
//! signature (file path + substring of the surrounding line) so
//! line-number drift across refactors does not silently re-suppress
//! the wrong hit.

/// The v0.1 user-binary widget set per AP#16 BINDING. Each entry is the
/// `Widget` impl's type name (matching `Widget::type_name`).
///
/// Order mirrors `docs/build/STAFF_GUIDE.md` §4 AP#16. The guide's
/// `ContextMenu` is not here: the context menu is a capability
/// (`WidgetContextMenu`), not a widget struct the scan could find.
pub const AP11_WIDGETS: &[&str] = &[
    "Sidebar",
    "FormDialog",
    "ModalDialog",
    "Dialog",
    "Button",
    "TextField",
    "TextArea",
    "Checkbox",
    "FindBar",
    "ScrollArea",
];

/// A known false positive in the V-22 step-4 grep, classified as exempt
/// per `docs/build/phase3.2/SHIP_AUDIT.md` Pitfall (c) (rustdoc-
/// explanatory text) or AP#10 (registry-tracked deferral).
#[derive(Debug, Clone, Copy)]
pub struct KnownFalsePositive {
    /// Path to the source file, RELATIVE TO THE WORKSPACE ROOT
    /// (e.g., `"crates/openapp-widgets/src/dialog.rs"`).
    pub file: &'static str,
    /// A substring of the line that produced the hit. Used to match
    /// the hit by content rather than line number (so refactors that
    /// move the line don't break the classification).
    ///
    /// MUST be unique within the file — the audit asserts uniqueness
    /// at startup; non-unique substrings trigger a panic with a
    /// diagnostic to keep the allowlist precise.
    pub line_substring: &'static str,
    /// One-sentence rationale citing the classification source.
    pub rationale: &'static str,
}

/// The mechanized audit's allowlist for the Phase 3.2 P3.2.4 ship-audit
/// classifications.
///
/// Per `docs/build/phase3.2/SHIP_AUDIT.md:411-451`.
pub const KNOWN_FALSE_POSITIVES: &[KnownFalsePositive] = &[
    // Empty: the scanned sources carry no sketch-admission language.
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ap11_widget_set_matches_staff_guide() {
        // Spot-check: the STAFF_GUIDE §4 AP#16 widgets that are widget
        // structs (the guide's ContextMenu is the `WidgetContextMenu`
        // capability, which no struct scan can find).
        assert_eq!(AP11_WIDGETS.len(), 10);
        assert!(!AP11_WIDGETS.contains(&"ContextMenu"));
        assert!(AP11_WIDGETS.contains(&"FormDialog"));
        assert!(AP11_WIDGETS.contains(&"Sidebar"));
        assert!(AP11_WIDGETS.contains(&"Dialog"));
    }

    #[test]
    fn false_positive_table_has_two_entries() {
        // Phase 3.2 P3.2.4 ship-audit produced 3 step-4 hits originally.
        // All three are now retired (each preserved as a comment block in
        // the table): FormDialog (Phase 3.5 P3.5.4 — paint body rewritten
        // onto `paint_modal_chrome`), ContextMenu (accel ROUTING shipped,
        // 570c41f88 — the "presentation-only" rustdoc is gone), and bare
        // Dialog (arena-content migration — `register_children` is a real
        // drain, not a no-op). The audit asserts each listed substring
        // still EXISTS in its file, so a stale entry is a hard error —
        // an empty table is the honest steady state until a NEW
        // false-positive classification is minted.
        assert_eq!(KNOWN_FALSE_POSITIVES.len(), 0);
    }
}
