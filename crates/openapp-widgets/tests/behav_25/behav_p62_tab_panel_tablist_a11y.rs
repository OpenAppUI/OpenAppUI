//! INTENTIONAL RED — source-presence witness for the Phase 6.2 `TabPanel<T>`
//! widget surface + its `Widget::accessibility()` TabList mechanism
//! (phase6.2-AppShellFoundations card p62-02: "tabpanel").
//!
//! EXPECTED TO FAIL until phase6.2-AppShellFoundations p62-02 lands.
//!
//! ## The gap
//!
//! The Phase 6.2 `TabPanel` widget is ABSENT. As of HEAD a
//! `grep -rn "TabPanel\|tab_panel\|TabPosition" crates/openapp-widgets/src`
//! over the live (comment-stripped) source is EMPTY — neither
//! `crates/openapp-widgets/src/tab_panel.rs` nor the type / free constructor
//! / `TabPosition` enum exist (gap: crates/openapp-widgets/src/ has no
//! tab_panel module; planned NEW FILE crates/openapp-widgets/src/tab_panel.rs).
//!
//! The entry mandates a tab container whose `Widget::accessibility()`
//! publishes a SINGLE `AccessibilityNode` modelled EXACTLY on the shipped
//! `SegmentedControl<T>` / `RadioGroup<T>` selection-aware a11y impls:
//!   - `role   = openapp_a11y::AxRole::TabList`
//!     (the existing variant at openapp-a11y/src/lib.rs:130-132, mapped to
//!     `accesskit::Role::TabList` — NO openapp-a11y change needed),
//!   - `name   = Some(<currently-selected tab's label>)`, falling back when
//!     no tab matches the bound `selected` signal value
//!     (the `RadioGroup::accessibility` name resolution, radio.rs:776-782),
//!   - `state  = openapp_widget::AxState { selected: <a tab matches>, .. }`
//!     — `state.selected == true` when the bound `selected` value names a
//!     real tab, `false` when it matches none
//!     (the `RadioGroup::accessibility` `selected: selected_idx.is_some()`
//!     carry, radio.rs:783-784).
//!
//! ## Why a source-presence witness (greenfield) — NOT YET the behavioral RED
//!
//! `TabPanel<T>` is an ABSENT-but-specified type. The spec-mandated
//! BAND-AID-IMMUNE observable for this entry is a runtime assertion on the
//! real published `AccessibilityNode` fields:
//!
//! ```ignore
//! // (authored at EXECUTION card p62-02, when `TabPanel` can be named —
//! //  mirrors seam_p3_7_30a_segmented_control_accessibility.rs:90-139 EXACTLY)
//! let selected: Signal<u8> = Signal::new(1u8);
//! let tp = tab_panel(selected)
//!     .tab(0u8, "Overview", /* body */)
//!     .tab(1u8, "Details",  /* body */)
//!     .tab(2u8, "History",  /* body */);
//! let node = <TabPanel<u8> as openapp_widget::Widget>::accessibility(&tp)
//!     .expect("TabPanel publishes Some(node)");
//! assert_eq!(node.role, openapp_a11y::AxRole::TabList);
//! assert_eq!(node.name.as_deref(), Some("Details")); // selected tab-1 label
//! assert!(node.state.selected);                       // a tab matches → true
//! // + a variant where `selected` matches NO tab: state.selected == false,
//! //   name falls back (the segmented_control_falls_back_… mirror).
//! ```
//!
//! That construction CANNOT COMPILE while `TabPanel` / `tab_panel` do not
//! exist — it would fail at the type resolver, NOT at the genuine downstream
//! assertion (a proxy/compile RED the planning doctrine forbids). Per the
//! GREENFIELD spec_red idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on `main`
//! are the point"; same-crate exemplar `spec_red_p6_rich_text_widgets.rs`),
//! THIS Phase-2 witness instead reads the `openapp-widgets` SOURCE at runtime
//! (`std::fs::read_to_string` of the live `src/`), STRIPS comments, and
//! asserts the spec'd type surface AND the load-bearing a11y mechanism are
//! present in live (comment-stripped) code. It references NO crate symbols
//! (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless
//! and fails STRUCTURALLY at the presence assertion — not a compile error,
//! not a missing-file `unwrap` panic dressed up as the assertion (an absent
//! file yields a clear RED message). Execution card p62-02 REPLACES this
//! file's behavioral guard with the constructed-`TabPanel` assertion above
//! once the type can be named; the a11y-source guard here is the on-disk
//! acceptance gate until then.
//!
//! ## Band-aid immunity (why this can't be falsely greened)
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, a `//!` module-doc mention, or a commented-out stub cannot
//! false-GREEN it. The a11y guard pins the spec-mandated published-node
//! FIELDS individually inside the live `tab_panel.rs` source —
//! `AxRole::TabList`, an `AxState { selected: ... }` carry, AND a real
//! `accessibility(` impl — not a loose substring. A stub `accessibility()`
//! returning `AxRole::Generic`, or one that drops the `AxState { selected }`
//! resolution, does NOT satisfy it. This is the source-presence proxy for
//! the real published `AccessibilityNode { role, name, value, state.selected }`
//! observable (NOT a bool / trace / NextWake proxy) that p62-02 asserts at
//! runtime.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because the symbols + the a11y mechanism are GENUINELY ABSENT
//! (the presence assertions fail; `widgets_src_concat_norm()` contains no
//! `TabPanel`). GREEN on the SAME commit card p62-02 wires
//! `TabPanel::accessibility()` to publish `AxRole::TabList` + the selected-tab
//! name + `AxState.selected`, lands the `tab_panel.rs` surface, and adds the
//! umbrella re-exports.
//!
//! ## AP#18 revert-replay
//!
//! Once GREEN, reverting the `accessibility()` body — `AxRole::TabList` →
//! `AxRole::Generic`, OR dropping the `AxState { selected: ... }` selected-tab
//! resolution — must RE-RED this witness's a11y guard. Deleting the
//! `pub struct TabPanel`, the free `tab_panel` constructor, the `TabPosition`
//! enum, OR either umbrella re-export must RE-RED the corresponding guard.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It STAYS RED until card p62-02 wires
//! the production surface (per WORKFLOW_PLANNING_GUIDE.md: a RED witness on
//! `main` is the executable acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md

#![forbid(unsafe_code)]

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments (nesting-aware) then `//` line comments, so a
/// commented-out stub / doc-comment mention cannot false-GREEN any guard.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the
/// widget in `tab_panel.rs` or a `tab_panel/mod.rs`; concatenating the whole
/// `src/` tree pins the TYPE DEFINITIONS + a11y mechanism without false-REDing
/// on a filename / module-shape choice. (The umbrella RE-EXPORT guards below
/// DO pin the exact `lib.rs` files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `TabPanel<T>` type + free `tab_panel` constructor + the
//           `TabPosition` enum land in crates/openapp-widgets/src/. The
//           selection model mirrors RadioGroup/SegmentedControl EXACTLY:
//           the selected tab value lives in a caller-owned `Signal<T>`, so
//           the constructor takes `selected: Signal<T>` (NOT a widget field
//           literal). This is the production-LIVE idiom, NOT the P0-dead
//           reactive-swap path.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_type_constructor_and_position_enum_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // The tab container, generic over the selected-value type `T`, mirroring
    // `pub struct SegmentedControl<T: Clone + Eq + 'static>` /
    // `pub struct RadioGroup<T: Clone + Eq + 'static>`. Accept the bound inline
    // or `<T>` + a separate `T: Clone + Eq` bound (robust to rustfmt / the
    // maker's bound-placement choice).
    assert!(
        norm.contains("pub struct TabPanel<T: Clone + Eq")
            || norm.contains("pub struct TabPanel<T>"),
        "phase6.2 p62-02: crates/openapp-widgets/src/ must declare \
         `pub struct TabPanel<T>` generic over the selected-value type \
         (mirroring `pub struct SegmentedControl<T: Clone + Eq + 'static>`), but it \
         is absent in live (comment-stripped) code. \
         (gap: NEW FILE crates/openapp-widgets/src/tab_panel.rs)"
    );
    // The selection model is caller-owned `Signal<T>` (the live idiom —
    // radio.rs:224 `pub fn new(selected: Signal<T>)`, segmented_control). NOT
    // the dead reactive-swap path. Require the constructor name `tab_panel`.
    assert!(
        norm.contains("pub fn tab_panel<T: Clone + Eq") || norm.contains("pub fn tab_panel<T>("),
        "phase6.2 p62-02: crates/openapp-widgets/src/ must declare the free \
         constructor `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>` \
         (mirroring `pub fn segmented_control<T>(...)` / `pub fn radio_group<T>(\
         selected: Signal<T>)`), but it is absent in live code."
    );
    // The `TabPosition` enum (Top/Bottom/Leading/Trailing) drives the bar placement.
    assert!(
        norm.contains("pub enum TabPosition"),
        "phase6.2 p62-02: crates/openapp-widgets/src/ must declare \
         `pub enum TabPosition {{ Top, Bottom, Leading, Trailing }}` (the bar-placement \
         axis), but it is absent in live (comment-stripped) code."
    );
    for variant in ["Top", "Bottom", "Leading", "Trailing"] {
        assert!(
            norm.contains("pub enum TabPosition") && norm.contains(variant),
            "phase6.2 p62-02: `TabPosition` must carry the `{variant}` variant \
             (the {variant} bar placement), but it is absent in live code."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — THE LOAD-BEARING A11Y MECHANISM. `TabPanel`'s
//           `Widget::accessibility()` publishes a single AccessibilityNode
//           with `role = AxRole::TabList`, a selected-aware `AxState {
//           selected: ... }` carry, and a real impl body — the
//           SegmentedControl/RadioGroup `accessibility()` precedent. This is
//           the source-presence proxy for the runtime
//           `AccessibilityNode { role, name, state.selected }` assertion that
//           card p62-02 authors (mirroring
//           seam_p3_7_30a_segmented_control_accessibility.rs:90-139).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_accessibility_publishes_tablist_role_and_selected_state() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // (a) A `TabPanel` must EXIST at all for its a11y to be meaningful — anchor
    //     so an absent widget RED-s here with a mechanism-specific message too.
    assert!(
        norm.contains("pub struct TabPanel<"),
        "phase6.2 p62-02 (a11y mechanism): `pub struct TabPanel<T>` is absent in \
         live code — its `Widget::accessibility()` TabList publish cannot exist. \
         (gap: NEW FILE crates/openapp-widgets/src/tab_panel.rs)"
    );

    // (b) A real `accessibility(` impl method must be present in the widget
    //     source — mirroring SegmentedControl `fn accessibility(&self) ->
    //     Option<openapp_widget::AccessibilityNode>` (segmented_control/mod.rs:537)
    //     / RadioGroup (radio.rs:774). (Whitespace-normalized; comments stripped.)
    assert!(
        norm.contains("fn accessibility(&self)") || norm.contains("fn accessibility (&self)"),
        "phase6.2 p62-02 (a11y mechanism): the `tab_panel` source must define a \
         `fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode>` impl \
         (the SegmentedControl/RadioGroup precedent), but no `accessibility()` impl is \
         present in live (comment-stripped) code. \
         (gap: crates/openapp-widgets/src/segmented_control/mod.rs:537 is the verbatim \
         precedent.)"
    );

    // (c) The published node's ROLE must be `AxRole::TabList` — the
    //     band-aid-immune role field. A stub publishing `AxRole::Generic` does
    //     NOT satisfy this (AP#18: role→Generic re-REDs this guard).
    assert!(
        norm.contains("AxRole::TabList"),
        "phase6.2 p62-02 (a11y mechanism): `TabPanel::accessibility()` must publish \
         `role = openapp_a11y::AxRole::TabList` (the existing variant at \
         openapp-a11y/src/lib.rs:130-132, mapped to accesskit::Role::TabList) — but no \
         `AxRole::TabList` is named in live (comment-stripped) widget source. AP#18: a \
         body that publishes `AxRole::Generic` instead must NOT satisfy this guard. \
         (mirrors segmented_control/mod.rs accessibility() role.)"
    );

    // (d) The published node's STATE must carry a selection-aware `selected`
    //     field — `AxState { selected: ... }`. This is the RadioGroup
    //     `selected: selected_idx.is_some()` carry (radio.rs:783-784): true when
    //     a tab matches the bound `selected` value, false when none does. A node
    //     built from a bare `AxState::default()` (no explicit `selected:` resolution)
    //     does NOT satisfy this. AP#18: dropping the selected-state resolution
    //     re-REDs this guard.
    assert!(
        norm.contains("AxState { selected:")
            || norm.contains("AxState {selected:")
            || norm.contains("AxState::default() .with_selected("),
        "phase6.2 p62-02 (a11y mechanism): `TabPanel::accessibility()` must publish \
         `state = AxState {{ selected: <a tab matches>, .. }}` — the selection-aware \
         `selected` carry (the RadioGroup `selected: selected_idx.is_some()` precedent, \
         radio.rs:783-784), so `state.selected == true` when the bound `selected` value \
         names a real tab and `false` when none matches. No explicit \
         `AxState {{ selected: ... }}` resolution is present in live (comment-stripped) \
         code. AP#18: a bare `AxState::default()` (or dropping the selected resolution) \
         must NOT satisfy this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the type + constructor + position enum are re-exported from the
//           openapp-widgets crate umbrella (crates/openapp-widgets/src/lib.rs)
//           — the `pub use segmented_control::{segmented_control, Segment,
//           SegmentedControl};` precedent (lib.rs:532).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX \
             docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Each symbol must appear as a whole item in SOME `pub use <mod>::{ ... };`
    // brace-list block (word-boundary safe — `TabPanel` does not satisfy
    // `TabPosition`'s check, and the constructor does not satisfy its type's).
    let reexported = |item: &str| -> bool {
        norm.split("pub use ").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            match block.find('{') {
                Some(open) => block[open + 1..]
                    .split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item),
                None => false,
            }
        })
    };

    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            reexported(item),
            "phase6.2 p62-02: the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use tab_panel::{{ ... {item} ... }};` block (the \
             `pub use segmented_control::{{...}}` precedent at lib.rs:532), but it is \
             absent in live (comment-stripped) code. (AP#18: deleting this re-export \
             must re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the type + constructor + position enum reach the TOP-LEVEL
//           `openapp` umbrella (crates/openapp/src/lib.rs) — the
//           `pub use openapp_widgets::{ ... segmented_control, ... Segment,
//           SegmentedControl }` precedent (the P4.14 block at lib.rs:880).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_reexported_from_top_level_umbrella() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, \
             sibling of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The umbrella surfaces widgets via `pub use openapp_widgets::{ ... };`
    // (lib.rs:880). Require each symbol as a whole item inside SOME such block.
    let reexported = |item: &str| -> bool {
        norm.split("pub use openapp_widgets::{").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item)
        })
    };

    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            reexported(item),
            "phase6.2 p62-02: the top-level `openapp` umbrella \
             (crates/openapp/src/lib.rs) must re-export `{item}` via \
             `pub use openapp_widgets::{{ ... {item} ... }};` (the P4.14 \
             SegmentedControl block at lib.rs:880 is the precedent), but it is absent \
             in live (comment-stripped) code. (AP#18: deleting this re-export must \
             re-RED this guard.)"
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL — the band-aid-immune a11y observable (authored at execution,
//   card p62-02, now that `TabPanel` can be named). Asserts the REAL published
//   `AccessibilityNode` FIELDS from the production publish method
//   `<TabPanel<T> as Widget>::accessibility(&tp)` — the SAME method the runtime
//   invokes via `arena.get(id).and_then(|w| w.accessibility())`
//   (runtime.rs:9020). NOT a bool / trace / source-text / NextWake proxy.
//   Mirrors seam_p3_7_30a_segmented_control_accessibility.rs:90-139.
//
// AP#18 revert-replay (verified by the maker via a scratch revert):
//   - reverting `accessibility()`'s `role` to `AxRole::Generic` →
//     `role == AxRole::TabList` re-REDs `tab_panel_a11y_role_name_state`;
//   - reverting the `AxState { selected: selected_idx.is_some(), .. }` carry to
//     a bare `AxState::default()` → the `state.selected == true` assertion
//     (selected naming a real tab) AND the no-match `false` assertion re-RED;
//   - dropping the first-label `name` fallback → the no-match `name` assertion
//     re-REDs.
// ═════════════════════════════════════════════════════════════════════════
#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use openapp_a11y::AxRole;
    use openapp_signals::Signal;
    use openapp_widget::Widget;
    use openapp_widgets::{container, tab_panel, TabPanel};

    use crate::common::on_main;

    /// With the bound `selected` naming a real tab, the published node carries
    /// `role == TabList`, and (heat 1 / U6-4, the p62-02 carry retired) the
    /// NS-tier container: `name == None`, `!state.selected`, `value == None`;
    /// the selected tab's ITEM carries its label and the selection.
    #[test]
    fn tab_panel_a11y_role_name_state() {
        on_main(|| {
            let selected: Signal<u8> = Signal::new(1u8);
            let tp = openapp_widget::build_arena::detached_build(|| {
                tab_panel(selected)
                    .tab(0u8, "Overview", container())
                    .tab(1u8, "Details", container())
                    .tab(2u8, "History", container())
            });

            let node = <TabPanel<u8> as Widget>::accessibility(&tp)
                .expect("TabPanel publishes Some(node)");

            assert_eq!(
                node.role,
                AxRole::TabList,
                "phase6.2 p62-02: TabPanel::accessibility() must publish \
                 role == AxRole::TabList (a Generic stub does NOT satisfy this)."
            );
            assert_eq!(
                node.name, None,
                "U6-4: the TabList container never echoes the active tab"
            );
            assert!(
                !node.state.selected,
                "U6-4: the TabList container is never selected"
            );
            assert_eq!(
                crate::common::selected_item_name(&tp).as_deref(),
                Some("Details"),
                "with selected == 1, the selected tab ITEM is \"Details\"."
            );
            assert!(
                node.value.is_none(),
                "phase6.2 p62-02: the TabList container node carries no `value`."
            );
        });
    }

    /// When the bound `selected` value names NO tab: the container is unnamed
    /// and unselected (as always — U6-4) and no tab item carries the
    /// selection.
    #[test]
    fn tab_panel_a11y_no_match_fallback() {
        on_main(|| {
            // `selected == 9` names no tab (the tabs are 0/1/2).
            let selected: Signal<u8> = Signal::new(9u8);
            let tp = openapp_widget::build_arena::detached_build(|| {
                tab_panel(selected)
                    .tab(0u8, "Overview", container())
                    .tab(1u8, "Details", container())
                    .tab(2u8, "History", container())
            });

            let node = <TabPanel<u8> as Widget>::accessibility(&tp)
                .expect("TabPanel publishes Some(node) even with no match");

            assert_eq!(
                node.role,
                AxRole::TabList,
                "phase6.2 p62-02: role stays TabList regardless of selection."
            );
            assert!(
                !node.state.selected,
                "phase6.2 p62-02: with the bound value naming NO tab, \
                 state.selected must be false."
            );
            assert_eq!(
                node.name, None,
                "U6-4: no first-tab name fallback on the container"
            );
            assert_eq!(
                crate::common::selected_item_name(&tp),
                None,
                "with no tab matching, no tab item carries the selection"
            );
        });
    }
}
