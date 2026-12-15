//! ===========================================================================
//! **Card Z3 / A3-07 + A3-08** — the collection-`selection` + dialog-`visible`
//! naming ROSTER.
//! ===========================================================================
//!
//! OWNER RULINGS #4/#5 (audit 2026-09, §3 matrix) draw one line each through
//! two drifted binding surfaces:
//!
//!   * **Selection binding (A3-07).** Every collection widget binds its
//!     selection through a builder named `selection` and reads it back through
//!     a `selection_signal()` accessor. Card `w5-24` unified the TYPE too:
//!     every collection binds the one `Signal<Selection<K>>`, keyed by the
//!     model — ColumnView included, whose miller path is now DERIVED from the
//!     selected node (the coordinator re-ruled the owner's earlier
//!     `selection_path_signal` pick, which named a shape that no longer
//!     exists; the owner is told with the merge).
//!     The drifted sibling spellings the audit found —
//!       - `TableView::selected(Signal<Option<usize>>)` / `selected_signal()`
//!       - `Tree::selected(Signal<Option<NodeId>>)` / `selected_signal()`
//!     are unified to `selection` / `selection_signal` (no deprecation shim —
//!     the framework is unreleased). `ListView` (`selection`/`selection_signal`)
//!     was already canonical; ColumnView's `selection_path_signal` is gone.
//!
//!   * **Visibility accessor (A3-08).** `.visible(Signal<bool>)` is the
//!     *builder* that binds a visibility signal (Sidebar, NotificationBanner);
//!     the *getter* that hands the bound signal back is `visible_signal()`.
//!     The dialog family exposed the getter under the bare name
//!     `visible(&self) -> Signal<bool>`, colliding head-on with the builder
//!     name. Those getters (ModalDialog, FormDialog, AboutDialog,
//!     CommandPalette) are renamed to `visible_signal()`.
//!
//! ## Idiom — source-presence, comment-blind (AP#15)
//!
//! Each entry reads the widget's committed `.rs` and asserts, on a
//! `trim_start`ed line START (so a tombstone comment, a doc-comment, or a call
//! site never counts as a definition):
//!
//!   * the canonical builder / accessor IS defined, and
//!   * the retired spelling is NOT defined.
//!
//! ## Why RED before Z3
//!
//! Pre-fix, `table_view.rs` and `tree/widget.rs` each define `pub fn selected(`
//! and `pub fn selected_signal(` (not `selection`/`selection_signal`), and
//! `dialog.rs` / `form_dialog.rs` / `about_dialog.rs` / `command_palette.rs`
//! each define the getter `pub fn visible(&self)` (not `visible_signal`) — nine
//! failing entries.
//!
//! ## AP#18 revert-replay
//!
//! Restoring any retired spelling (or dropping a rename) re-REDs its entry —
//! the walk reads the live source.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

fn read_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// `true` iff a trimmed line STARTS with `needle` — a definition, not a
/// mention inside a doc-comment, a tombstone comment, or a call site
/// (comment-blind).
/// Whether `text` defines the fn `needle` (`"pub fn name("`) — its generic
/// form `pub fn name<..>(` counts too (card `w5-24`: `ListView::selection<K>`
/// binds a key type of the app's choosing).
fn defines(text: &str, needle: &str) -> bool {
    let generic = format!("{}<", needle.trim_end_matches('('));
    text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with(needle) || l.starts_with(&generic)
    })
}

// ── A3-07 — selection binding roster ──────────────────────────────────────

/// The collection widget src file, its canonical selection builder + accessor,
/// and the retired spellings it must no longer define.
struct SelEntry {
    rel: &'static str,
    /// builder that must be present.
    builder: &'static str,
    /// accessor that must be present.
    accessor: &'static str,
    /// builder spelling that must be gone (empty = nothing to retire here).
    retired_builder: &'static str,
    /// accessor spelling that must be gone (empty = nothing to retire here).
    retired_accessor: &'static str,
}

const SEL_ROSTER: &[SelEntry] = &[
    SelEntry {
        rel: "list_view.rs",
        builder: "selection",
        accessor: "selection_signal",
        retired_builder: "",
        retired_accessor: "",
    },
    SelEntry {
        rel: "table_view.rs",
        builder: "selection",
        accessor: "selection_signal",
        retired_builder: "selected",
        retired_accessor: "selected_signal",
    },
    SelEntry {
        rel: "tree/widget.rs",
        builder: "selection",
        accessor: "selection_signal",
        retired_builder: "selected",
        retired_accessor: "selected_signal",
    },
    SelEntry {
        // Card `w5-24`: ColumnView binds the one `Selection<NodeId>` (its path
        // is derived); the stored-path accessor is retired.
        rel: "column_view.rs",
        builder: "selection",
        accessor: "selection_signal",
        retired_builder: "selected",
        retired_accessor: "selection_path_signal",
    },
];

#[test]
fn every_collection_selection_binder_is_named_selection() {
    let mut offenders: Vec<String> = Vec::new();

    for e in SEL_ROSTER {
        let text = read_src(e.rel);

        if !defines(&text, &format!("pub fn {}(", e.builder)) {
            offenders.push(format!(
                "{}: missing the canonical selection builder `pub fn {}(`",
                e.rel, e.builder
            ));
        }
        if !defines(&text, &format!("pub fn {}(", e.accessor)) {
            offenders.push(format!(
                "{}: missing the selection accessor `pub fn {}(`",
                e.rel, e.accessor
            ));
        }
        if !e.retired_builder.is_empty()
            && defines(&text, &format!("pub fn {}(", e.retired_builder))
        {
            offenders.push(format!(
                "{}: still defines the retired selection builder `pub fn {}(` — \
                 rename it to `selection` (no shim)",
                e.rel, e.retired_builder
            ));
        }
        if !e.retired_accessor.is_empty()
            && defines(&text, &format!("pub fn {}(", e.retired_accessor))
        {
            offenders.push(format!(
                "{}: still defines the retired selection accessor `pub fn {}(` — \
                 rename it to `selection_signal`",
                e.rel, e.retired_accessor
            ));
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #4 (A3-07): every collection widget binds selection through \
         a `selection` builder + a `selection_signal()` accessor. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

// ── A3-08 — visibility accessor roster ────────────────────────────────────

/// The dialog-family getters that must be named `visible_signal()`, not the
/// bare `visible(&self)` that collides with the `.visible(sig)` builder.
const DIALOG_VISIBLE_GETTERS: &[&str] = &[
    "dialog.rs",          // ModalDialog
    "form_dialog.rs",     // FormDialog
    "about_dialog.rs",    // AboutDialog
    "command_palette.rs", // CommandPalette
];

/// The widgets whose `.visible(sig)` BUILDER binds a visibility signal — the
/// builder keeps the bare `visible` name (owner ruling: the setter IS
/// `visible`).
const VISIBLE_BUILDERS: &[&str] = &["sidebar.rs", "notification_banner.rs"];

#[test]
fn dialog_family_visibility_getter_is_named_visible_signal() {
    let mut offenders: Vec<String> = Vec::new();

    for rel in DIALOG_VISIBLE_GETTERS {
        let text = read_src(rel);
        if !defines(&text, "pub fn visible_signal(") {
            offenders.push(format!(
                "{rel}: missing the visibility getter `pub fn visible_signal(`"
            ));
        }
        // The bare getter form must be gone (comment-blind — a tombstone
        // `// pub fn visible(&self)` line never counts).
        if defines(&text, "pub fn visible(&self)") {
            offenders.push(format!(
                "{rel}: still defines the getter `pub fn visible(&self)` — rename it \
                 to `visible_signal()` (it collides with the `.visible(sig)` builder)"
            ));
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #5 (A3-08): the dialog-family visibility GETTER is \
         `visible_signal()`; the bare `visible(&self)` collided with the \
         `.visible(sig)` builder. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn visibility_setter_builder_keeps_the_bare_visible_name() {
    for rel in VISIBLE_BUILDERS {
        let text = read_src(rel);
        // The setter form `pub fn visible(mut self` (or `self`) must survive —
        // the builder keeps the bare `visible` name.
        let has_setter = text.lines().any(|l| {
            let t = l.trim_start();
            t.starts_with("pub fn visible(mut self") || t.starts_with("pub fn visible(self")
        });
        assert!(
            has_setter,
            "{rel}: the `.visible(sig)` builder (`pub fn visible(mut self, ..)`) must \
             survive — the setter keeps the bare `visible` name (owner ruling #5)"
        );
    }
}

// ── Scope guard — the non-collection `selected` binders are LEFT ALONE ─────

/// The `selected`/`selected_signal` binders that are NOT collection-selection
/// bindings and this card must NOT sweep:
///   * `SelectableRow::selected(impl Into<ReadSignal<bool>>)` — a boolean
///     display hint (the row's own highlight), not a collection selection;
///   * `InlineFilePicker::selection_signal() -> &Signal<PathBuf>` — the picked
///     path, a single-value accessor, not a collection selection mode. (Card
///     `w6-07b` removed its duplicate name `selected_signal()`; the accessor
///     is borrowed as on every collection, and its value stays ONE path.)
/// A future edit renaming these under this card's banner is a scope error.
#[test]
fn non_collection_selected_binders_are_left_alone() {
    let sr = read_src("selectable_row.rs");
    assert!(
        defines(&sr, "pub fn selected("),
        "selectable_row.rs: `pub fn selected(` (the boolean row-highlight display \
         hint) must survive — it is not a collection selection binding (Card Z3 \
         does not touch it)"
    );

    let ifp = read_src("inline_file_picker.rs");
    assert!(
        ifp.lines()
            .any(|l| l.trim_start().starts_with("pub fn selection_signal(")
                && l.contains("ReadSignal<PathBuf>")),
        "inline_file_picker.rs: `pub fn selection_signal(..) -> ReadSignal<PathBuf>` (the \
         picked `PathBuf`) must survive as a single-value accessor — it is not a \
         collection selection (Card Z3 does not touch it)"
    );
}
