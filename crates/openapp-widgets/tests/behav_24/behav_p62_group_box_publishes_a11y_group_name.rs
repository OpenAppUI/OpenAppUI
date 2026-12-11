//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations
//! card `groupbox` (the `GroupBox` titled-frame container widget) lands.
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the AP#15 acceptance gate for the Phase 6.2 **GroupBox** entry. It
//! pins the band-aid-immune observable the entry brief mandates:
//!
//!   **A11y publish** — the AccessibilityNode returned by
//!   `<GroupBox as Widget>::accessibility()` (the SAME method the runtime's real
//!   publish path invokes: `arena.get(id).and_then(|w| w.accessibility())` at
//!   `crates/openapp-widget/src/runtime.rs:9020` /
//!   `crates/openapp-widget/src/accessibility_publish.rs:485`) carries
//!     - `role == AxRole::Generic` (the chosen group role —
//!       `crates/openapp-a11y/src/lib.rs:122`), AND
//!     - `name == Some("Network Settings")` — the GroupBox TITLE published as the
//!       accessible NAME (the brief's "publish a group role with the title as the
//!       accessible name").
//!   These are real `openapp_a11y::AccessibilityNode` struct-field reads
//!   (`role`/`name` per `crates/openapp-a11y/src/lib.rs:75-83`), NOT a
//!   return-value proxy / trace / grep-of-stdout. The opt-in arm
//!   (`group_box(..)` WITHOUT `.accessibility()`) returns `None`, mirroring
//!   Toolbar (`toolbar.rs:1437`) / DisclosureGroup (`disclosure_group.rs:686`).
//!
//! # Why this is a SOURCE-PRESENCE guard (not a runtime behavioral test)
//!
//! The `GroupBox` type, the `group_box()` free fn, and the `group_box.rs` source
//! file **do not exist at HEAD** — confirmed by grep: there is no
//! `struct GroupBox` / `pub fn group_box` anywhere in `crates/*/src/`, no
//! `crates/openapp-widgets/src/group_box.rs`, and not even a PROSE mention of the
//! token. Because the type cannot be NAMED in compiling code today, a behavioral
//! test that referenced `openapp_widgets::GroupBox` would fail to **COMPILE**,
//! not fail at a genuine downstream assertion. Per the Phase-Planning doctrine
//! ("where the type genuinely cannot be named yet, a SOURCE-PRESENCE guard is the
//! honest RED"), this file instead reads the planned production source as TEXT
//! (`std::fs`), **strips ALL comments** (so a rustdoc/prose mention of
//! `group_box` / `Generic` cannot false-green it), canonicalizes whitespace
//! (robust to rustfmt wrapping), and asserts the **load-bearing wiring
//! fragments** of the SAME `Widget::accessibility()` method the runtime invokes.
//!
//! Pinning the *fragments* (not just the symbol) is what makes this
//! band-aid-immune. The needles pin the SAME idiom the shipping
//! `DisclosureGroup::accessibility` uses (`disclosure_group.rs:686-698`) plus the
//! Avatar title-as-name fallback idiom (`avatar.rs:720`):
//!   - `fn accessibility(` overriding `Widget::accessibility` (the publish hook),
//!   - `role: self.accessibility_role` (the opt-in role — a `None` here returns
//!     `None` from `accessibility()`, mirroring Toolbar/DisclosureGroup),
//!   - the title published as the NAME via
//!     `self.accessibility_name.clone().or_else(|| Some(self.title.get()))`
//!     (or the `.or(Some(...self.title...))` spelling) — this is the
//!     load-bearing "title as accessible name" semantic. A `name: None` (title
//!     NOT published) or a name that ignores `self.title` does NOT satisfy this.
//!
//! # AP#18 revert-replay
//!
//! Reverting the phase6.2 `groupbox` wiring re-REDs this guard along every arm:
//!   - delete `crates/openapp-widgets/src/group_box.rs` → the source read
//!     `panic!`s (file absent) → RED.
//!   - drop the `Widget::accessibility` override / the `accessibility(AxRole,
//!     Option<&str>)` opt-in builder → the `fn accessibility(` /
//!     `accessibility_role` / `accessibility_name` fragments vanish → RED.
//!   - replace the name field with `None` (so the title is NOT published as the
//!     accessible name) → the `or_else(|| Some(self.title.get()))` /
//!     `or(Some(...title...))` fragment vanishes → RED. (This is the precise
//!     revert named in the entry brief.)
//!   - drop the `lib.rs` + umbrella re-exports → the re-export fragments
//!     vanish → RED.
//!
//! # Greens on
//!
//! The phase6.2 `groupbox` card building `crates/openapp-widgets/src/group_box.rs`
//! to spec: a titled-frame container `GroupBox` (COMPOSES Container's
//! discrete-field shape — title renders into/over the top border) whose
//! `Widget::accessibility` returns
//!   `Some(AccessibilityNode { role: self.accessibility_role?, name:
//!    self.accessibility_name.clone().or_else(|| Some(self.title.get())),
//!    value: None, state: AxState::default() })`
//! (mirror `disclosure_group.rs:686-698` + `avatar.rs:720`), plus the
//! `accessibility(AxRole, Option<&str>)` opt-in builder (mirror
//! `disclosure_group.rs:221`); the `group_box(title)` free fn; and the re-exports
//! `pub use group_box::{group_box, GroupBox};` from
//! `crates/openapp-widgets/src/lib.rs` (~:305, beside `pub use container::{...}`)
//! AND `group_box, GroupBox` in the umbrella block of `crates/openapp/src/lib.rs`
//! (~:701-714). Per the REACTIVE-SWAP-P0 constraint, GroupBox has NO
//! selection/state-driven subtree swap; its title reactivity is a plain
//! `MaybeSignal::get()` paint-time read (the Container/DisclosureGroup idiom),
//! never a `dynamic()`/`show` reactive node.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert the
//! assertions. It is a tracked intentional RED on `main`. Registry:
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────────
// Source-tree readers (mirror the comment-strip + canon idiom in
// `behav_p62_dropdown_a11y_and_free_fn.rs:94-199`, itself a mirror of
// `spec_red_p5_4_splitter_api.rs:104-157`).
// ─────────────────────────────────────────────────────────────────────────

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/group_box.rs` — the NEW file the
/// phase6.2 `groupbox` card creates. ABSENT at HEAD (this read failing IS the
/// right-reason RED for the a11y arm).
fn group_box_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("group_box.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the crate-root
/// re-export site, ~:305 beside `pub use container::{...}`).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella-prelude re-export
/// block, ~:701-714).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so that
/// rustdoc/comment MENTIONS of `group_box` / `GroupBox` / `Generic` cannot
/// false-green a presence assertion. Deliberately simple — sufficient for
/// signature/fragment presence. Verbatim mirror of the stripper in
/// `behav_p62_dropdown_a11y_and_free_fn.rs:149`. NOTE: this does not understand
/// string/char literals, which is acceptable — none of the needles below occur
/// only inside a literal in real `group_box.rs` source.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for fragment matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND multiline trailing commas. Applied to BOTH the source
/// haystack and every needle. Verbatim mirror of
/// `behav_p62_dropdown_a11y_and_free_fn.rs:181`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read a source file as comment-stripped, fully-canonicalized text. The read
/// `panic!`s with an explanatory message when the file is absent (the
/// right-reason RED for `group_box.rs`).
fn read_canon(path: &Path, what: &str) -> String {
    let raw = std::fs::read_to_string(path).unwrap_or_else(|e| {
        panic!(
            "phase6.2-AppShellFoundations `groupbox`: failed to read {} — {what} does not \
             exist yet. THIS IS THE INTENTIONAL RED; it greens when group_box.rs is built to \
             spec (mirror disclosure_group.rs:686-698 + avatar.rs:720). Underlying error: {e}",
            path.display()
        )
    });
    canon(&strip_comments(&raw))
}

/// Read `group_box.rs` (the NEW widget file) comment-stripped + canonicalized.
fn group_box_canon() -> String {
    read_canon(&group_box_src_path(), "the GroupBox widget source file")
}

// ─────────────────────────────────────────────────────────────────────────
// Observable — A11y publish via the SAME `Widget::accessibility()` method the
//   runtime's real publish path calls (runtime.rs:9020 /
//   accessibility_publish.rs:485): `role = AxRole::Generic` (the chosen group
//   role) + `name` = the TITLE published as the accessible name via
//   `self.accessibility_name.clone().or_else(|| Some(self.title.get()))`
//   (DisclosureGroup idiom disclosure_group.rs:686-698 + Avatar title-as-name
//   fallback avatar.rs:720). Opt-in: `accessibility_role?` → `None` when the
//   builder was not called (Toolbar/DisclosureGroup idiom).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-WITNESS-DIAGNOSTIC: source-presence pin (GroupBox type un-nameable at HEAD — no `struct GroupBox` / `group_box.rs` exists). Reads the planned production `crates/openapp-widgets/src/group_box.rs` comment-stripped + whitespace-canonicalized, asserting the `Widget::accessibility()` override the runtime calls (runtime.rs:9020) publishes the group role + the title as the accessible name. AP#18: delete group_box.rs / drop the accessibility() override / replace the name with `None` → the pinned fragments vanish → re-RED. Load-bearing per module rustdoc.
// SEAM-TEST-TAXONOMY: entry=groupbox; kind=source-presence (type un-nameable at HEAD); mechanism=GroupBox::accessibility() returns Some(AccessibilityNode { role: self.accessibility_role?, name: self.accessibility_name.clone().or_else(|| Some(self.title.get())), value: None, state: AxState::default() }) — the SAME method the runtime publish path invokes (arena.get(id).and_then(|w| w.accessibility()), runtime.rs:9020 / accessibility_publish.rs:485); the title (e.g. "Network Settings") published as the AT NAME; mirror disclosure_group.rs:686-698 + avatar.rs:720. AP#18: name → None / drop override → fragments vanish → RED
#[test]
fn group_box_publishes_group_role_with_title_as_accessible_name() {
    let code = group_box_canon();

    // The widget type itself (COMPOSES Container's discrete-field shape; it does
    // NOT subclass Container — it mirrors the same fields + paint sequence so the
    // title renders into/over the top border, the DisclosureGroup-composes-header
    // idiom).
    assert!(
        code.contains(&canon("struct GroupBox")),
        "phase6.2 `groupbox`: group_box.rs must declare `pub struct GroupBox` (the \
         titled-frame container; COMPOSES Container's discrete-field shape per the \
         entry brief). Not found in group_box.rs."
    );

    // The `Widget::accessibility()` override must be present — this is the EXACT
    // method the runtime's real publish path calls
    // (`arena.get(id).and_then(|w| w.accessibility())`, runtime.rs:9020 /
    // accessibility_publish.rs:485). Without it, GroupBox publishes NO AT node.
    assert!(
        code.contains(&canon("fn accessibility(")),
        "phase6.2 `groupbox`: GroupBox must override `Widget::accessibility(&self) \
         -> Option<AccessibilityNode>` to publish its AT node — this is the SAME \
         method the runtime invokes at runtime.rs:9020 (mirror \
         disclosure_group.rs:686). Not found in group_box.rs."
    );

    // The published role is the Group role (a group box IS a group).
    assert!(
        code.contains("AxRole::Group"),
        "`groupbox`: GroupBox::accessibility must publish the group role \
         `AxRole::Group`. No `AxRole::Group` in group_box.rs."
    );
    // The role and name are DECLARED through `Accessible` (`AxDecl`) and
    // folded in by the runtime; the widget's own read is the opt-in gate on
    // its declaration, `self.ax.opted_in()` — a GroupBox with nothing
    // declared and an empty title publishes nothing.
    assert!(
        code.contains(&canon("self.ax.opted_in()")),
        "w5-160 `groupbox`: GroupBox::accessibility must gate its opt-in on the \
         declaration (`self.ax.opted_in()`) — nothing declared and an empty title → \
         None. A hard-coded publish that ignores the declaration does NOT satisfy this."
    );

    // The LOAD-BEARING semantic: the TITLE is published as the accessible NAME
    // (an empty title publishes no name — `Some("")` is worse than `None`).
    // Replacing the name with `None` (the title NOT published) must turn this red.
    assert!(
        code.contains(&canon("Some(self.title.get())")),
        "phase6.2 `groupbox`: GroupBox::accessibility must publish the TITLE as the \
         accessible NAME (`name: Some(self.title.get()).filter(..)` — the brief's \
         'publish a group role with the title as the accessible name'). The AP#18 \
         revert (replace the name field with `None`, so the title is NOT published) \
         re-REDs exactly here."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Opt-in door + PUBLIC-WIDGET re-export idiom: `Accessible` over the
//   GroupBox's `AxDecl` (w5-160; was the `.accessibility(AxRole, Option<&str>)`
//   builder), and the surface re-exported from BOTH crates
//   (openapp-widgets/lib.rs ~:305 AND the openapp umbrella block ~:701-714).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-WITNESS-DIAGNOSTIC: source-presence pin — the opt-in door (`Accessible` over the GroupBox's `AxDecl`, w5-160) + the PUBLIC-WIDGET dual re-export. AP#18: drop the impl / drop either re-export → the fragments vanish → re-RED.
// SEAM-TEST-TAXONOMY: entry=groupbox; kind=source-presence (type un-nameable at HEAD); mechanism=`impl openapp_widget::Accessible for GroupBox` (w5-160: the one door — `accessibility_role` / `accessibility_label` over its `AxDecl`; was the per-widget `accessibility(role, name)` builder); `pub fn group_box(title) -> GroupBox` free fn; re-exported `pub use group_box::{group_box, GroupBox};` from openapp-widgets/lib.rs AND the openapp umbrella block. AP#18: drop builder/free-fn/re-exports → fragments vanish → RED
#[test]
fn group_box_exposes_accessibility_builder_and_dual_reexport() {
    let code = group_box_canon();

    // The opt-in door. Since w5-160 the role and name are declared
    // through the ONE door, `openapp_widget::Accessible` (`accessibility_role`,
    // `accessibility_label`), over the GroupBox's `AxDecl`.
    assert!(
        code.contains(&canon("openapp_widget::Accessible for GroupBox")),
        "w5-160 `groupbox`: GroupBox must implement `openapp_widget::Accessible` so \
         its role / name are declared through the one door. Not found in group_box.rs."
    );
    assert!(
        code.contains(&canon("&mut self.ax")),
        "w5-160 `groupbox`: the `Accessible` impl must hand out the GroupBox's own \
         declaration (`fn ax_decl_mut(&mut self) -> &mut AxDecl {{ &mut self.ax }}`)."
    );

    // The lowercase free-fn constructor returning the real `GroupBox` (house
    // free-fn convention, mirror `container()` container.rs / the catalog).
    assert!(
        code.contains(&canon("pub fn group_box(")) && code.contains(&canon("-> GroupBox")),
        "phase6.2 `groupbox`: group_box.rs must expose the free fn \
         `pub fn group_box(title: impl Into<MaybeSignal<String>>) -> GroupBox` \
         (house free-fn convention, mirror `container()`). No \
         `pub fn group_box(...) -> GroupBox` in group_box.rs."
    );

    // PUBLIC-WIDGET idiom: re-exported from the crate root
    // (`crates/openapp-widgets/src/lib.rs` ~:305 beside `pub use container::{...}`)
    // — both the `group_box` free fn and the `GroupBox` type.
    let widgets_lib = read_canon(&widgets_lib_path(), "crates/openapp-widgets/src/lib.rs");
    assert!(
        widgets_lib.contains(&canon("pub use group_box::")) && widgets_lib.contains("GroupBox"),
        "phase6.2 `groupbox`: openapp-widgets/src/lib.rs must re-export the GroupBox \
         surface, e.g. `pub use group_box::{{group_box, GroupBox}};` beside the \
         existing `pub use container::{{container, Container, ...}}` (~lib.rs:305). \
         Not found."
    );
    // ...and the `pub mod group_box;` module declaration must exist.
    assert!(
        widgets_lib.contains(&canon("pub mod group_box;")),
        "phase6.2 `groupbox`: openapp-widgets/src/lib.rs must declare \
         `pub mod group_box;` (near the other `pub mod` lines ~lib.rs:90-260). \
         Not found."
    );

    // PUBLIC-WIDGET idiom: re-exported from the umbrella prelude
    // (`crates/openapp/src/lib.rs` ~:701-714 `pub use openapp_widgets::{...}`
    // block, same group as Container/DisclosureGroup) so app authors get it from
    // the top-level crate.
    let umbrella = read_canon(&umbrella_lib_path(), "crates/openapp/src/lib.rs");
    assert!(
        umbrella.contains("GroupBox") && umbrella.contains("group_box"),
        "phase6.2 `groupbox`: the umbrella `crates/openapp/src/lib.rs` must re-export \
         `group_box, GroupBox` from the `pub use openapp_widgets::{{...}}` block \
         (~lib.rs:701-714, same group as Container) so it is reachable from the \
         top-level prelude. Not found."
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL a11y gate (authored at execution, phase6.2 card `p62-04`).
//
// THE band-aid-immune downstream observable: the `AccessibilityNode` returned by
// `<GroupBox as Widget>::accessibility()` — the SAME method the runtime's real
// publish path invokes (`arena.get(id).and_then(|w| w.accessibility())`,
// runtime.rs:9020 / accessibility_publish.rs:485). Real struct-field reads of
// `node.role` / `node.name` (a11y/src/lib.rs:75-83), NOT a return-value proxy /
// trace / grep-of-stdout.
//
//   - `group_box("Network Settings").accessibility_role(AxRole::Generic)` →
//     `node.role == AxRole::Generic` AND `node.name.as_deref() == Some("Network
//      Settings")` (the title published as the accessible NAME).
//   - an explicit name overrides the title fallback.
//   - GAPS G14j re-derivation: the former opt-in arm (`group_box("…")` WITHOUT
//     `.accessibility()` → `None`) flipped to NAME-FROM-CONTENT — a TITLED
//     plain box publishes by default (role Generic, title as name); only an
//     UNTITLED plain box returns `None`.
//
// AP#18 revert-replay (verified by a scratch revert + rerun, then restored):
//   - replace the name field with `None` (title NOT published) → the
//     `Some("Network Settings")` assertion re-REDs;
//   - drop the `Widget::accessibility` override → the opt-in node vanishes →
//     the role/name assertions re-RED.
// ═════════════════════════════════════════════════════════════════════════
#[cfg(test)]
mod behavioral {
    use openapp_a11y::AxRole;
    use openapp_widget::Widget;
    use openapp_widgets::group_box;
    use openapp_widgets::Accessible as _;

    /// Opt-in publish: role == Generic + the title published as the accessible
    /// NAME (no explicit name given).
    #[test]
    fn group_box_accessibility_publishes_generic_with_title_as_name() {
        crate::common::on_main(|| {
            let gb = group_box("Network Settings").accessibility_role(AxRole::Generic);
            let node = crate::common::published_root_node(|| gb)
                .expect("an opt-in GroupBox must publish an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Generic,
                "the GroupBox group role must be AxRole::Generic",
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Network Settings"),
                "the GroupBox TITLE must be published as the accessible NAME when no \
                 explicit name is given. AP#18: replacing the name with `None` re-REDs here.",
            );
        });
    }

    /// An explicit name overrides the title fallback.
    #[test]
    fn group_box_accessibility_explicit_name_overrides_title() {
        crate::common::on_main(|| {
            let gb = group_box("Network Settings")
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Net");
            let node = crate::common::published_root_node(|| gb).expect("opt-in node");
            assert_eq!(node.name.as_deref(), Some("Net"));
        });
    }

    /// GAPS G14j re-derivation of the retired opt-in pin: a TITLED plain
    /// GroupBox now publishes BY DEFAULT (name-from-content — the title names
    /// it, natural role Generic); only an UNTITLED plain box stays `None`.
    #[test]
    fn group_box_titled_publishes_by_default_and_untitled_stays_none() {
        let gb = group_box("Network Settings");
        let node = <_ as Widget>::accessibility(&gb).expect(
            "G14j — a titled GroupBox WITHOUT `.accessibility()` must publish \
             by default (name-from-content)",
        );
        assert_eq!(node.role, AxRole::Group, "natural default group role");
        assert_eq!(
            node.name.as_deref(),
            Some("Network Settings"),
            "the title is the accessible name when no builder ran",
        );
        // The None gate moved to truly-empty — it did not vanish.
        let untitled = group_box(String::new());
        assert!(
            <_ as Widget>::accessibility(&untitled).is_none(),
            "an UNTITLED GroupBox with no a11y builder has nothing to name — \
             it must still publish NO node",
        );
    }
}
