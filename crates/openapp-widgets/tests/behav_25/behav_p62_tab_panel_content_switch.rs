//! INTENTIONAL RED — source-presence witness for the Phase 6.2 `TabPanel`
//! selection-driven CONTENT SWITCH (phase6.2-AppShellFoundations card p62-01:
//! "tabpanel").
//!
//! EXPECTED TO FAIL until phase6.2-AppShellFoundations p62-01 (TabPanel) lands.
//!
//! ## The band-aid-immune observable this witness STANDS IN FOR
//!
//! The load-bearing acceptance for `TabPanel` is a BEHAVIORAL framebuffer-pixel
//! content-switch, authored AT EXECUTION (card p62-01) once the `TabPanel`
//! type exists. That behavioral witness will:
//!
//!   1. Mount a real `TabPanel` through the PRODUCTION runtime paint path —
//!      `common::runtime_probe::RuntimeProbe::mount(...)` →
//!      `WidgetApp::new` → arena registration → `HeadlessHarness::tick_n` →
//!      `paint_subtree` (runtime.rs:10760-10791) — NOT the P0-DEAD reactive
//!      `finalize()` swap path (a witness that only greened because the harness
//!      called `finalize()` would FALSE-GREEN a prod-dead mechanism).
//!   2. Bind the selection to a caller-owned `Signal<usize>` (the
//!      RadioGroup/SegmentedControl idiom: the widget READS the signal in its
//!      own `children()`/paint via `selected.get()`/`peek()` and WRITES it in
//!      `Widget::handle` — radio.rs:489 read / radio.rs:308 write;
//!      segmented_control/mod.rs:370 `.get()`). Tab-0 body paints a distinctive
//!      OPAQUE color C0; tab-1 body paints C1.
//!   3. With `selected == 0`, scan the runtime-painted framebuffer
//!      (`find_best_pixel`) over the content-box region and assert **C0 is
//!      present and C1 is ABSENT** (the tab-1 body is registered in the arena
//!      but UNWALKED, because `TabPanel::children()` returns only the active
//!      body id → `paint_subtree` never reaches it).
//!   4. `selected.set(1)` + `tick_n` → assert **C1 present and C0 ABSENT**.
//!
//! Those are REAL framebuffer pixels off the production `children()`-gated walk:
//! a return value, a trace, or a `NextWake` proxy cannot satisfy them. Greening
//! requires the GENUINE `children()`-returns-active-body-id mechanism. AP#18:
//! reverting `TabPanel::children()` to return ALL bodies (or the inactive body,
//! or none) re-REDs the behavioral pixel test.
//!
//! ## Why THIS planning-phase witness is a SOURCE-PRESENCE guard (greenfield)
//!
//! `TabPanel` / `TabPosition` / `tab_panel` are an ABSENT-but-specified API: as
//! of HEAD `crates/openapp-widgets/src/` declares NONE of them
//! (`grep -rn "TabPanel\|TabPosition\|tab_panel" crates/openapp-widgets/src` is
//! empty; there is no `crates/openapp-widgets/src/tab_panel.rs`). A BEHAVIORAL
//! RED that constructs a `TabPanel` cannot COMPILE — the symbols do not exist —
//! so it would fail at compile/link, NOT at a genuine downstream assertion. Per
//! the GREENFIELD `spec_red` idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on
//! `main` are the point"; precedent `spec_red_p6_rich_text_widgets.rs`,
//! `spec_red_p5_3_list_view_api.rs`), this planning witness instead reads the
//! `openapp-widgets` SOURCE at runtime (`std::fs`), STRIPS comments, and asserts
//! the FULL spec'd public surface AND the load-bearing content-switch MECHANISM
//! tokens are present in live (comment-stripped) code. It references NO crate
//! symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES
//! regardless and fails STRUCTURALLY at the presence assertion — never a compile
//! error, never a missing-file `unwrap` panic dressed up as the assertion (an
//! absent file => the assertion fails with a clear RED message).
//!
//! This guard pins the PUBLIC SURFACE + the SELECTION-GATED `children()`
//! mechanism so a band-aid type-only stub (a `TabPanel` whose `children()`
//! returns every body, or whose content switch routes through the prod-dead
//! reactive `dynamic()`/`show` swap, or that omits the umbrella/prelude
//! re-exports) cannot ship without the spec'd mechanism. The behavioral pixel
//! witness (authored at p62-01) is the runtime acceptance; this guard is the
//! structural acceptance that the right MECHANISM was wired.
//!
//! ## Band-aid immunity (structural)
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, a `//!` module-doc mention, or a commented-out stub cannot
//! false-GREEN it. The spec'd fragments are pinned INDIVIDUALLY (the type defs,
//! the `TabPosition` variants, the free constructor, the `children()` selection
//! gate reading the selection signal, the `InlineChildBuf` content-host
//! substrate, the `structural_placement` hook, the `StructuralContainer` taffy
//! contribution, the `AxRole::TabList` a11y publish, and each umbrella + prelude
//! re-export), not as a loose whole-file substring.
//!
//! ### The MECHANISM token that defeats the reactive-swap band-aid
//!
//! The selection content switch MUST be self-managing — `TabPanel::children()`
//! reads its OWN selection signal and returns the active body id (the
//! RadioGroup/SegmentedControl/DisclosureGroup idiom that ships WORKING), NOT a
//! `dynamic()`/`dynamic`/`show`/`for_each`/`crossfade` reactive-node (the
//! `finalize(queue)` swap path discovered DEAD on the real production mount on
//! 2026-06-22 — the enqueuer queue is never filled in prod). Guard 2 asserts the
//! `children()` body reads the selection signal (`selected.peek()` /
//! `selected.get()`) AND returns from an `InlineChildBuf`-minted body id — a
//! content switch built on the dead reactive node would NOT carry that read in
//! `children()` and would re-RED this guard.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because the symbols + mechanism are GENUINELY ABSENT (the presence
//! assertions fail; the gap is `crates/openapp-widgets/src/tab_panel.rs` does
//! not exist and `crates/openapp-widgets/src/lib.rs` carries no `mod tab_panel;`
//! / `pub use tab_panel::{...}` — verified empty at HEAD). GREEN on the SAME
//! commit card p62-01 wires `TabPanel::children()` to return only the active
//! body id + `structural_placement` placing it + `register_children`
//! registering ALL bodies + the umbrella/prelude re-exports.
//!
//! ## AP#18 revert-replay
//!
//! Deleting the landed `pub struct TabPanel<T ...>`, the `pub enum TabPosition`,
//! the free constructor `tab_panel`, the selection-reading `children()` gate,
//! the `InlineChildBuf` content host, OR either umbrella / prelude re-export
//! must RE-RED the corresponding guard here. (And, for the EXECUTION behavioral
//! witness: reverting `children()` to return all/inactive/none bodies re-REDs
//! the framebuffer-pixel content-switch.)
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It STAYS RED until card p62-01 wires the
//! production surface (per WORKFLOW_PLANNING_GUIDE.md: a RED witness on `main`
//! is the executable acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cd $WORKTREE
//! cargo test -p openapp-widgets --test behav_p62_tab_panel_content_switch
//! ```

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────
// Comment-stripping source readers (the established greenfield spec_red idiom;
// verbatim shape of `spec_red_p6_rich_text_widgets.rs`). References NO crate
// symbols — only `std::fs` + `env!("CARGO_MANIFEST_DIR")` — so this binary
// COMPILES regardless of whether `TabPanel` exists, and fails STRUCTURALLY at
// the presence assertions, not at compile/link.
// ─────────────────────────────────────────────────────────────────────────

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment, a
/// `//!` module-doc mention, or a commented-out stub cannot false-GREEN any
/// presence assertion.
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
/// widget in `tab_panel.rs` (the planned filename) or elsewhere; concatenating
/// the whole `src/` tree pins the TYPE DEFINITIONS + MECHANISM without
/// false-REDing on a filename choice. (The umbrella RE-EXPORT guards below DO
/// pin the exact `lib.rs` files.)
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
// Guard 1 — the PUBLIC SURFACE: `pub struct TabPanel<T>` (generic over the tab
//           value type), `pub enum TabPosition { Top, Bottom, Leading, Trailing }`,
//           and the free constructor `pub fn tab_panel<T>(selected: Signal<T>)`,
//           all in crates/openapp-widgets/src/. Mirrors the shipped
//           SegmentedControl/Stack builder shape.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_public_surface_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // The generic content-host container. Accept the `T` bound inline
    // (`<T: Clone + Eq + 'static>`) or via a where-clause (`<T>` + the bound
    // asserted separately) — robust to rustfmt / the maker's bound placement,
    // mirroring `pub struct SegmentedControl<T ...>`.
    assert!(
        norm.contains("pub struct TabPanel<T") || norm.contains("pub struct TabPanel <T"),
        "phase6.2 p62-01: crates/openapp-widgets/src/ must declare \
         `pub struct TabPanel<T>` (generic over the tab value type, the \
         RadioGroup/SegmentedControl selection-model shape), but it is absent in \
         live (comment-stripped) code. \
         (gap: crates/openapp-widgets/src/tab_panel.rs does not exist at HEAD; \
         INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // `TabPosition` enum with all four bar-placement variants (the header band
    // / side rail axis the structural_placement reserves).
    assert!(
        norm.contains("pub enum TabPosition"),
        "phase6.2 p62-01: crates/openapp-widgets/src/ must declare \
         `pub enum TabPosition` (the bar-placement axis), but it is absent in live \
         code."
    );
    for variant in ["Top", "Bottom", "Leading", "Trailing"] {
        assert!(
            enum_has_variant(&norm, "TabPosition", variant),
            "phase6.2 p62-01: `TabPosition` must carry the `{variant}` variant \
             (Top/Bottom reserve a header band; Leading/Trailing reserve a side rail), \
             but `{variant}` is absent from the live `TabPosition` declaration."
        );
    }

    // The free builder constructor binding the caller-owned selection signal —
    // `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>` — mirroring
    // `pub fn segmented_control<T ...>(...)` / `pub fn stack() -> Stack`.
    assert!(
        norm.contains("pub fn tab_panel<T") || norm.contains("pub fn tab_panel <T"),
        "phase6.2 p62-01: crates/openapp-widgets/src/ must declare the free \
         constructor `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>` \
         (the caller-owned selection-signal idiom of RadioGroup/SegmentedControl), \
         but it is absent in live code."
    );
    // The selection lives in a caller-owned `Signal<T>` (NOT a widget-owned
    // field that the prod-dead reactive swap would drive). Pin that the
    // constructor takes a `Signal` selection.
    assert!(
        norm.contains("tab_panel<T") && norm.contains("Signal<T>")
            || norm.contains("tab_panel <T") && norm.contains("Signal < T >"),
        "phase6.2 p62-01: `tab_panel` must take a caller-owned `Signal<T>` \
         selection (the SegmentedControl/RadioGroup model — the widget READS it in \
         its own children()/paint and WRITES it in handle), but no \
         `Signal<T>`-typed selection parameter is present in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the LOAD-BEARING CONTENT-SWITCH MECHANISM. This is the band-aid-
//           immune structural heart: `TabPanel` must host its content bodies in
//           an `InlineChildBuf` (registered via `register_children` → ALL
//           bodies arena-resident), and its `Widget::children()` must read the
//           SELECTION signal and return ONLY the active body id (so the runtime
//           `paint_subtree` walk reaches only the active body). NOT the
//           prod-dead reactive `dynamic()`/`show`/`for_each`/`crossfade` swap.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_content_switch_mechanism_is_selection_gated_children() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness. (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // Shared storage owns pending values and mounted IDs. Check the actual
    // TabPanel file so an unrelated container cannot satisfy this contract.
    let tab = normalize_ws(&strip_comments(include_str!("../../src/tab_panel.rs")));
    assert!(
        tab.contains("bodies: ChildList"),
        "TabPanel bodies must use framework ownership"
    );
    assert!(
        tab.contains("self.bodies.realize(arena)"),
        "all pending bodies must enter the arena"
    );
    assert!(
        tab.contains("self.bodies.forget(id)"),
        "removed bodies must leave shared storage"
    );

    // THE SINGLE PRODUCTION GATE: `TabPanel::children()` returns ONLY the active
    // body id, and it decides "active" by reading the caller-owned SELECTION
    // signal (`selected.peek()` / `selected.get()`). This is the self-managing
    // RadioGroup/SegmentedControl/DisclosureGroup idiom — NOT a reactive node.
    // Locate the `fn children` body and require a selection read INSIDE it.
    assert!(
        children_body_reads_selection(&norm),
        "phase6.2 p62-01: `TabPanel`'s `Widget::children()` (the SINGLE \
         production gate — runtime.rs:10760-10791 walks ONLY ids returned by \
         children(), so an absent id is never painted) MUST read the caller-owned \
         selection signal (`selected.peek()` / `selected.get()`) and return ONLY \
         the active tab body's id (generalizing DisclosureGroup's conditional \
         `children()` at disclosure_group.rs:703 from 1 body to N). A `children()` \
         that returns ALL bodies, or that defers the switch to the prod-DEAD \
         reactive `dynamic()`/`show`/`for_each`/`crossfade` swap (the \
         `finalize(queue)` path dead on real mount, 2026-06-22), re-REDs this \
         guard. (No selection read found inside any `fn children` body in the \
         live `TabPanel` source.)"
    );

    // The structural-placement hook places the single active body at the
    // content-box rect (the Stack/Sidebar StructuralContainer shape) — proving
    // the switch is at the LAYOUT/placement level, not only paint.
    assert!(
        norm.contains("fn structural_placement"),
        "phase6.2 p62-01: `TabPanel` must implement `structural_placement` \
         (widget.rs:1477) to place the active body at the content-box rect (bar \
         band/rail reserved per `TabPosition`), the Stack/Sidebar precedent, but \
         the hook is absent in live code."
    );
    assert!(
        norm.contains("TaffyStyleContribution::structural("),
        "phase6.2 p62-01: `TabPanel::taffy_style_contribution` must return \
         `TaffyStyleContribution::StructuralContainer {{ own_size: openapp_widget::OwnSize::Auto}}` (the \
         Stack/Sidebar structural-placement-container shape, stack.rs:193), but \
         `StructuralContainer` is not named in the live `TabPanel` source."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — A11Y: `TabPanel` publishes the `AxRole::TabList` role through
//           `Widget::accessibility()` (the SegmentedControl precedent at
//           segmented_control/mod.rs:537). `AxRole::TabList` already exists in
//           openapp-a11y (lib.rs:132) — NO openapp-a11y change needed; the
//           widget must NAME it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_publishes_tablist_axrole() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );
    assert!(
        norm.contains("fn accessibility"),
        "phase6.2 p62-01: `TabPanel` must implement `Widget::accessibility()` \
         (the SegmentedControl precedent at segmented_control/mod.rs:537), but the \
         impl is absent in live code."
    );
    assert!(
        norm.contains("AxRole::TabList") || norm.contains("AxRole :: TabList"),
        "phase6.2 p62-01: `TabPanel::accessibility()` must publish \
         `AxRole::TabList` (openapp-a11y/src/lib.rs:132, already mapped at :323 — \
         NO openapp-a11y change needed), but `AxRole::TabList` is not named in the \
         live `TabPanel` source."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the openapp-widgets crate umbrella (crates/openapp-widgets/src/
//           lib.rs) declares `mod tab_panel;` and re-exports
//           `tab_panel`, `TabPanel`, `TabPosition` (the `pub use
//           segmented_control::{...}` site at lib.rs:532 / `pub use
//           stack::{stack, Stack}` at lib.rs:335 precedent).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. \
             (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The module must be declared so `tab_panel.rs` participates in the crate.
    assert!(
        norm.contains("mod tab_panel"),
        "phase6.2 p62-01: crates/openapp-widgets/src/lib.rs must declare \
         `mod tab_panel;` (mirroring `mod segmented_control` / `mod stack`), but it \
         is absent in live (comment-stripped) code."
    );

    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            reexported_in_brace_block(&norm, item),
            "phase6.2 p62-01: the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use tab_panel::{{ ... {item} ... }};` block (the \
             `pub use segmented_control::{{...}}` at lib.rs:532 / \
             `pub use stack::{{stack, Stack}}` at lib.rs:335 precedent), but it is \
             absent in live (comment-stripped) code. \
             (AP#18: deleting this re-export must re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — the TOP-LEVEL `openapp` umbrella (crates/openapp/src/lib.rs)
//           surfaces `tab_panel` / `TabPanel` / `TabPosition` via
//           `pub use openapp_widgets::{ ... };` AND the prelude block (the
//           SegmentedControl P4.14 block at openapp/src/lib.rs:880 + the
//           prelude controls convention at lib.rs:1409).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tab_panel_reexported_from_top_level_umbrella_and_prelude() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, \
             sibling of openapp-widgets) — re-anchor this witness if the layout \
             moved. (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Umbrella ROOT: each symbol as a whole item inside SOME
    // `pub use openapp_widgets::{ ... };` block (the SegmentedControl P4.14
    // block at lib.rs:880 is the precedent).
    let in_umbrella = |item: &str| -> bool {
        norm.split("pub use openapp_widgets::{").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item)
        })
    };

    // PRELUDE: the symbol reaches the `pub mod prelude { ... }` block (the
    // controls convention at lib.rs:1409 the DECISIONS-style "reachability is
    // BOTH crates" doctrine requires for a public widget).
    let prelude_src = prelude_module_src(&norm);

    for item in ["tab_panel", "TabPanel", "TabPosition"] {
        assert!(
            in_umbrella(item),
            "phase6.2 p62-01: the top-level `openapp` umbrella \
             (crates/openapp/src/lib.rs) must re-export `{item}` via \
             `pub use openapp_widgets::{{ ... {item} ... }};` (the SegmentedControl \
             P4.14 block at lib.rs:880 precedent), but it is absent in live \
             (comment-stripped) code. (AP#18: deleting this re-export re-REDs.)"
        );
        assert!(
            prelude_src
                .split([',', ' ', '{', '}', ':', ';'])
                .any(|tok| tok.trim() == item),
            "phase6.2 p62-01: the top-level `openapp` PRELUDE \
             (`pub mod prelude` in crates/openapp/src/lib.rs:1409) must surface \
             `{item}` (the controls-reach-the-prelude convention every public \
             widget follows — Doctrine rule 9 'reachability is BOTH crates'), but \
             `{item}` is absent from the live prelude module. (PUBLIC-WIDGET idiom: \
             a new widget is re-exported from BOTH the widgets umbrella AND the \
             umbrella prelude.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Source-introspection helpers (comment-stripped, whitespace-normalized).
// ─────────────────────────────────────────────────────────────────────────

/// True iff the normalized source declares `pub enum <enum_name>` and the
/// `variant` token appears between that `enum` keyword and the matching closing
/// brace of its body. Robust to rustfmt variant ordering / trailing data.
fn enum_has_variant(norm: &str, enum_name: &str, variant: &str) -> bool {
    let needle = format!("enum {enum_name}");
    let Some(start) = norm.find(&needle) else {
        return false;
    };
    let rest = &norm[start..];
    let Some(open) = rest.find('{') else {
        return false;
    };
    // Walk to the matching close brace.
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut end = rest.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = &rest[open + 1..end];
    body.split([',', ' ', '{', '}', '(', ')'])
        .any(|tok| tok.trim() == variant)
}

/// True iff SOME `fn children` body in the (TabPanel) source reads the selection
/// signal — i.e. the body between `fn children` and its matching closing brace
/// contains `selected.peek()` / `selected.get()` (or whitespace variants). This
/// is the band-aid-immune mechanism token: the content switch is decided by a
/// self-managed selection read inside `children()`, NOT a reactive node.
fn children_body_reads_selection(norm: &str) -> bool {
    let mut search_from = 0usize;
    while let Some(rel) = norm[search_from..].find("fn children") {
        let abs = search_from + rel;
        let rest = &norm[abs..];
        if let Some(open) = rest.find('{') {
            let bytes = rest.as_bytes();
            let mut depth = 0usize;
            let mut end = rest.len();
            for (i, &b) in bytes.iter().enumerate().skip(open) {
                match b {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let body = &rest[open + 1..end];
            let reads_selection = body.contains("selected . peek")
                || body.contains("selected.peek")
                || body.contains("selected . get")
                || body.contains("selected.get")
                || body.contains("self . selected . peek")
                || body.contains("self . selected . get");
            if reads_selection {
                return true;
            }
        }
        search_from = abs + "fn children".len();
    }
    false
}

/// True iff `item` appears as a whole token inside SOME `pub use ...::{ ... };`
/// brace-list re-export block in the normalized source (word-boundary safe:
/// `TabPanel` does not satisfy a `TabPosition` check, and the `tab_panel`
/// constructor does not satisfy its type's check).
fn reexported_in_brace_block(norm: &str, item: &str) -> bool {
    norm.split("pub use ").skip(1).any(|seg| {
        let block = seg.split("};").next().unwrap_or(seg);
        match block.find('{') {
            Some(open) => block[open + 1..]
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
            None => false,
        }
    })
}

/// Extract the body of the `pub mod prelude { ... }` module from the normalized
/// top-level umbrella source (between its opening brace and the matching close).
/// Returns an empty string if no prelude module is found (=> the prelude
/// reachability assertion fails RED with a clear message, not a panic).
fn prelude_module_src(norm: &str) -> String {
    let Some(start) = norm.find("pub mod prelude") else {
        return String::new();
    };
    let rest = &norm[start..];
    let Some(open) = rest.find('{') else {
        return String::new();
    };
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut end = rest.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    rest[open + 1..end].to_string()
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL content-switch witness (AUTHORED AT EXECUTION, card p62-01).
//
// The band-aid-immune runtime acceptance the source-presence guards above
// stand in for: mount a REAL `TabPanel` through the PRODUCTION runtime paint
// path (`RuntimeProbe::mount` → `WidgetApp::new` → arena registration →
// `HeadlessHarness::tick_n` → `paint_subtree`) and observe REAL framebuffer
// pixels — NOT a return value, NOT source text, NOT a trace proxy. With
// `selected == 0`, tab-0's body (C0 = opaque red) is the ONLY body the
// `children()` gate returns, so it is the only one `paint_subtree` walks → C0
// pixels PRESENT and tab-1's body (C1 = opaque blue) ABSENT (arena-resident but
// UNWALKED). `selected.set(1)` + tick → C1 present, C0 absent.
//
// This is the production `children()`-gated walk: NO test-only `finalize()`
// call (that would FALSE-GREEN the prod-dead reactive swap), NO `dynamic()`/
// `show`/`for_each`/`crossfade` node.
//
// AP#18 revert-replay (verified by the execution maker via a scratch revert):
//   - reverting `TabPanel::children()` to return ALL body ids → C1 paints
//     alongside C0 at `selected == 0` → `c1_absent` re-REDs;
//   - removing the `selected.peek()` read from `children()` (hardcoding the
//     active id) → `selected.set(1)` no longer switches → `c0_absent_after_set`
//     re-REDs.
// ═════════════════════════════════════════════════════════════════════════
#[allow(unused_imports)]
use crate::common;

#[allow(unused_imports)]
use openapp_widgets_testkit::runtime_probe;

#[cfg(test)]
mod behavioral {
    use openapp_geo::Size;

    use openapp_signals::Signal;
    use openapp_style::Theme;
    use openapp_widget::{PaintCtx, Renderable, Widget};
    use openapp_widgets::tab_panel;

    use crate::behav_p62_tab_panel_content_switch::runtime_probe::RuntimeProbe;
    use crate::common::on_main;

    // A FIXED-size colored leaf — one TabPanel content body. Declares its
    // intrinsic size as an `IntrinsicLeaf` (so the own-size-only TabPanel lets
    // it solve in-flow before the post-solve structural-placement pass re-stamps
    // it `Absolute` at the content box), and paints a single opaque-color
    // `fill_rect` so its presence is identifiable in the runtime framebuffer.
    struct ColorLeaf {
        w: f32,
        h: f32,
        fill: openapp_paint::Color,
    }
    impl Renderable for ColorLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            ctx.painter
                .fill_rect(bounds, &openapp_paint::Paint::Solid(self.fill));
        }
    }
    impl Widget for ColorLeaf {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "ColorLeaf"
        }
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::rigid(Size {
                width: self.w,
                height: self.h,
            }))
        }
    }

    const VIEWPORT: Size = Size {
        width: 200.0,
        height: 200.0,
    };
    // C0 = opaque RED (tab-0 body); C1 = opaque BLUE (tab-1 body). Distinct,
    // fully-saturated, non-overlapping channels so each is unambiguously
    // present/absent in the framebuffer, and neither collides with the muted
    // theme-derived bar fill.
    const C0_RED: openapp_paint::Color = openapp_paint::Color::rgba(0xFF, 0x00, 0x00, 0xFF);
    const C1_BLUE: openapp_paint::Color = openapp_paint::Color::rgba(0x00, 0x00, 0xFF, 0xFF);

    fn is_red(px: [u8; 4]) -> bool {
        let [r, g, b, a] = px;
        a > 200 && r > 180 && g < 80 && b < 80
    }
    fn is_blue(px: [u8; 4]) -> bool {
        let [r, g, b, a] = px;
        a > 200 && b > 180 && r < 80 && g < 80
    }
    fn red_score(px: [u8; 4]) -> i32 {
        px[0] as i32 - px[1] as i32 - px[2] as i32
    }
    fn blue_score(px: [u8; 4]) -> i32 {
        px[2] as i32 - px[0] as i32 - px[1] as i32
    }

    /// THE content switch: only the active tab body is walked/painted; the
    /// inactive body is arena-resident but UNWALKED. Driven through the
    /// production runtime paint path (`RuntimeProbe` → `paint_subtree`), read
    /// from REAL framebuffer pixels.
    #[test]
    fn tab_panel_content_switch_paints_only_active_body() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);

            let mut probe = openapp_widget::build_arena::paint_build(|| {
                RuntimeProbe::mount(
                    tab_panel(selected.clone())
                        .tab(
                            0,
                            "Red",
                            ColorLeaf {
                                w: 120.0,
                                h: 120.0,
                                fill: C0_RED,
                            },
                        )
                        .tab(
                            1,
                            "Blue",
                            ColorLeaf {
                                w: 120.0,
                                h: 120.0,
                                fill: C1_BLUE,
                            },
                        ),
                    VIEWPORT,
                    Theme::light(),
                )
            });
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };

            // selected == 0: C0 (red) PRESENT, C1 (blue) ABSENT.
            let c0_present = probe.find_best_pixel(is_red, red_score).is_some();
            assert!(
                c0_present,
                "p62-01: with selected==0 the tab-0 body (C0=red) MUST paint through \
                 the production children()-gated walk, but no red pixel was found in \
                 the runtime framebuffer (the active body did not paint)."
            );
            let c1_absent = probe.find_best_pixel(is_blue, blue_score).is_none();
            assert!(
                c1_absent,
                "p62-01: with selected==0 the tab-1 body (C1=blue) MUST be ABSENT — it \
                 is arena-resident but UNWALKED because TabPanel::children() returns \
                 ONLY the active body id. A blue pixel means children() returned the \
                 inactive body (or ALL bodies) — the content switch is broken. (AP#18: \
                 reverting children() to return all bodies re-REDs here.)"
            );

            // Switch selection → selected == 1: C1 (blue) PRESENT, C0 (red) ABSENT.
            selected.set(1);
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
            let c1_present = probe.find_best_pixel(is_blue, blue_score).is_some();
            assert!(
                c1_present,
                "p62-01: after selected.set(1) the tab-1 body (C1=blue) MUST paint — the \
                 self-managed selection read inside children() must now resolve the \
                 tab-1 body as active. No blue pixel means children() did not pick up \
                 the new selection (the content switch did not flip)."
            );
            let c0_absent = probe.find_best_pixel(is_red, red_score).is_none();
            assert!(
                c0_absent,
                "p62-01: after selected.set(1) the tab-0 body (C0=red) MUST be ABSENT — \
                 the previously-active body is now excluded from children(). A red pixel \
                 means children() did not read selected (it hardcoded the active id) or \
                 still returns the prior body. (AP#18: removing the selected.peek() read \
                 from children() re-REDs here.)"
            );
        });
    }
}
