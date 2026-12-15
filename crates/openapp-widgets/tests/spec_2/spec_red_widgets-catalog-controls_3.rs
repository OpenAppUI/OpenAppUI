//! SPEC-RED guards for the `widgets-catalog-controls#3` audit chunk.
//!
//! Each test pins a documented-but-missing Phase 0-4 widget surface from
//! `docs/WIDGETS.md`. Every finding in this chunk has status `missing` —
//! the spec'd type / free function / method is ABSENT from
//! `crates/openapp-widgets/src` today (confirmed by grep at audit time).
//!
//! Per the red-spec protocol, these are SOURCE-PRESENCE tests: because the
//! symbols do not exist, referencing them in compiling code is impossible.
//! Instead each test reads the crate's `src/` tree via
//! `std::fs::read_to_string` rooted at `env!("CARGO_MANIFEST_DIR")` and
//! asserts the documented symbol/signature substring is present.
//!
//! Today: each `assert!` FAILS (the substring is absent from every source
//! file). When the widget is implemented per `docs/WIDGETS.md` §4-§7, the
//! substring appears in source and the test turns GREEN.
//!
//! The new widgets (ToggleButton, Checkbox, RadioGroup, Switch) have no
//! prescribed filename, so these guards scan the WHOLE `src/` tree rather
//! than a single (not-yet-existing) file — robust to wherever the impl lands.
//!
//! NOTE: `CARGO_MANIFEST_DIR` here is `crates/openapp-widgets`, so the
//! source root is `<manifest>/src`.

use std::path::{Path, PathBuf};

/// Recursively collect every `.rs` file under a directory.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => panic!("failed to read dir {}: {e}", dir.display()),
    };
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Read and concatenate every `.rs` file under this crate's `src/` tree,
/// with all ASCII whitespace runs collapsed to single spaces so substring
/// matching is robust to rustfmt line-wrapping of multi-arg signatures.
fn read_src_tree_normalized() -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    assert!(
        !files.is_empty(),
        "no .rs files found under {}",
        root.display()
    );
    let mut combined = String::new();
    for f in &files {
        let body = std::fs::read_to_string(f)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", f.display()));
        combined.push_str(&body);
        combined.push('\n');
    }
    combined.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// C36 — ToggleButton builder API (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `ToggleButton` methods new/value/on_toggle/icon/variant
//           — ARCH docs/WIDGETS.md §4 L211-219
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
//
// Card Z2 / A3-09 / OWNER RULING #6: the boolean two-way binder was renamed
// `state` -> `value` (unified across every single-payload control — ToggleButton
// is the boolean mirror of Checkbox); this spec mirror of WIDGETS.md §4 moved in
// lockstep.
#[test]
fn c36_toggle_button_builder_api_exists() {
    // WIDGETS.md §4 documents:
    //   pub struct ToggleButton { /* ... */ }
    //   impl ToggleButton {
    //       pub fn new(label: impl Into<MaybeSignal<String>>) -> Self;
    //       pub fn value(self, value: Signal<bool>) -> Self;
    //       pub fn on_toggle(self, handler: impl Fn(bool) + 'static) -> Self;
    //       pub fn icon(self, icon: Icon) -> Self;
    //       pub fn variant(self, variant: ButtonVariant) -> Self;
    //   }
    // The ToggleButton type does not exist (C35), so neither does this impl.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("impl ToggleButton"),
        "WIDGETS.md §4 requires an `impl ToggleButton` block; not found in src/"
    );
    // Owner ruling #1 (audit 2026-09, A6-15) INVERTS the L215 pin: the latch
    // is STATE on the bound `Signal<bool>` (`value(sig)` / `value_signal()`);
    // there is NO `on_toggle` callback builder.
    assert!(
        !src.contains("fn on_toggle"),
        "owner ruling #1: `ToggleButton` must NOT expose an `on_toggle(..)` callback builder — \
         observe the bound `Signal<bool>` (`value_signal()`) with an `effect`; a `fn on_toggle` \
         in src/ re-REDs this"
    );
    assert!(
        src.contains("fn value_signal"),
        "owner ruling #1: `ToggleButton::value_signal()` is the latch's change channel; missing in src/"
    );
    assert!(
        src.contains("fn value"),
        "WIDGETS.md §4 L214 requires `ToggleButton::value(self, value: Signal<bool>)`; \
         no `fn value` in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C37 — Checkbox struct (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public `struct Checkbox` — ARCH docs/WIDGETS.md §5 L235
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c37_checkbox_struct_exists() {
    // WIDGETS.md §5 documents `pub struct Checkbox { /* ... */ }`. Today the
    // only mention of "Checkbox" in src/ is prose in form_dialog.rs explaining
    // that the workspace ships NO Checkbox widget (a Button-bridge deferral);
    // there is no `struct Checkbox`.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("struct Checkbox"),
        "WIDGETS.md §5 L235 requires a public `struct Checkbox`; not found in src/ \
         (form_dialog.rs only references it in deferral prose)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C38 — Checkbox builder API (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `Checkbox` methods new/value/on_change/indeterminate/disabled
//           — ARCH docs/WIDGETS.md §5 L238-242
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
//
// Card Z2 / A3-09 / OWNER RULING #6: the boolean two-way binder was renamed
// `checked` -> `value` (unified across every single-payload control); this
// spec mirror of WIDGETS.md §5 moved in lockstep.
#[test]
fn c38_checkbox_builder_api_exists() {
    // WIDGETS.md §5 documents:
    //   impl Checkbox {
    //       pub fn new(label: impl Into<MaybeSignal<String>>) -> Self;
    //       pub fn value(self, value: Signal<bool>) -> Self;
    //       pub fn on_change(self, handler: impl Fn(bool) + 'static) -> Self;
    //       (w7-11: the tri-state is one `TriState`, via `value(..)`)
    //       pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self;
    //   }
    // No Checkbox type exists (C37), so its impl block cannot exist.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("impl Checkbox"),
        "WIDGETS.md §5 requires an `impl Checkbox` block; not found in src/"
    );
    assert!(
        src.contains("fn value"),
        "WIDGETS.md §5 L239 requires `Checkbox::value(self, value: Signal<bool>)`; \
         no `fn value` in src/"
    );
    // Card `w7-11` re-point: the tri-state is ONE value, `TriState`, bound
    // through `value(..)` — the `indeterminate(..)` builder is gone.
    assert!(
        src.contains("pub enum TriState"),
        "w7-11: Checkbox's tri-state is one `pub enum TriState` value; \
         not found in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C39 — checkbox() free function (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: checkbox() free fn
// canonical v0.1 free-fn constructor per house convention; greens when the free fn ships; RED until built, AP#10
#[test]
fn c39_checkbox_free_fn_exists() {
    // WIDGETS.md §5's example calls `checkbox("Notify me")`, implying a
    // shorthand free function (matching `text(..)`, `button(..)`). No
    // `pub fn checkbox` exists in src/.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("pub fn checkbox"),
        "WIDGETS.md §5 L250 example `checkbox(\"Notify me\")` requires a \
         `pub fn checkbox(...) -> Checkbox` shorthand; no `pub fn checkbox` in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C40 — RadioGroup<T> struct (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public generic `struct RadioGroup<T: Clone + Eq + 'static>`
//           — ARCH docs/WIDGETS.md §6 L268
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c40_radio_group_struct_exists() {
    // WIDGETS.md §6 documents:
    //   pub struct RadioGroup<T: Clone + Eq + 'static> { /* ... */ }
    // No `RadioGroup` symbol exists anywhere in src/.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("struct RadioGroup"),
        "WIDGETS.md §6 L268 requires a public generic `struct RadioGroup<T>`; \
         not found in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C41 — RadioGroup<T> builder API (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `RadioGroup<T>` methods new/option/on_change/orientation
//           — ARCH docs/WIDGETS.md §6 L271-274
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c41_radio_group_builder_api_exists() {
    // WIDGETS.md §6 documents:
    //   impl<T: Clone + Eq + 'static> RadioGroup<T> {
    //       pub fn new(selected: Signal<T>) -> Self;
    //       pub fn option(self, value: T, label: impl Into<MaybeSignal<String>>) -> Self;
    //       pub fn on_change(self, handler: impl Fn(&T) + 'static) -> Self;
    //       pub fn orientation(self, orientation: Orientation) -> Self;
    //   }
    // No RadioGroup type exists (C40), so its impl block cannot exist.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("impl") && src.contains("RadioGroup"),
        "WIDGETS.md §6 requires an `impl ... RadioGroup<T>` block; not found in src/"
    );
    assert!(
        src.contains("fn option"),
        "WIDGETS.md §6 L272 requires `RadioGroup::option(self, value: T, label: ...)`; \
         no `fn option` in src/"
    );
    assert!(
        src.contains("fn orientation"),
        "WIDGETS.md §6 L274 requires `RadioGroup::orientation(self, orientation: Orientation)`; \
         no `fn orientation` in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C43 — radio_group() free function (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: radio_group() free fn
// canonical v0.1 free-fn constructor per house convention; greens when the free fn ships; RED until built, AP#10
#[test]
fn c43_radio_group_free_fn_exists() {
    // WIDGETS.md §6's example calls `radio_group(size.clone())`, implying a
    // shorthand free function. No `pub fn radio_group` exists in src/.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("pub fn radio_group"),
        "WIDGETS.md §6 L285 example `radio_group(size.clone())` requires a \
         `pub fn radio_group(selected) -> RadioGroup<T>` shorthand; \
         no `pub fn radio_group` in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C44 — Switch struct (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public `struct Switch` — ARCH docs/WIDGETS.md §7 L304
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c44_switch_struct_exists() {
    // WIDGETS.md §7 documents `pub struct Switch { /* ... */ }`. No
    // `struct Switch` exists anywhere in src/.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("struct Switch"),
        "WIDGETS.md §7 L304 requires a public `struct Switch`; not found in src/"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C45 — Switch builder API (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `Switch` methods new/value/on_change/label/disabled
//           — ARCH docs/WIDGETS.md §7 L307-311
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c45_switch_builder_api_exists() {
    // WIDGETS.md §7 documents:
    //   impl Switch {
    //       pub fn new() -> Self;
    //       pub fn value(self, value: Signal<bool>) -> Self;
    //       pub fn on_change(self, handler: impl Fn(bool) + 'static) -> Self;
    //       pub fn label(self, label: impl Into<MaybeSignal<String>>) -> Self;
    //       pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self;
    //   }
    // No Switch type exists (C44), so its impl block cannot exist.
    let src = read_src_tree_normalized();
    assert!(
        src.contains("impl Switch"),
        "WIDGETS.md §7 requires an `impl Switch` block; not found in src/"
    );
    assert!(
        src.contains("fn value"),
        "WIDGETS.md §7 L308 requires `Switch::value(self, value: Signal<bool>)`; \
         no `fn value` in src/"
    );
}
