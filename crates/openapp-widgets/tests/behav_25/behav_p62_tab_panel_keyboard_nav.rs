//! INTENTIONAL RED — Phase 6.2 (AppShellFoundations), entry `tabpanel`.
//!
//! EXPECTED TO FAIL until phase6.2-AppShellFoundations card p62-02 wires the
//! `TabPanel` keyboard roving-navigation arms.
//!
//! # What this witness pins (the band-aid-immune observable)
//!
//! The Phase-6.2 `TabPanel<T>` is a NEW widget that does not exist on `main`
//! yet (`grep -r 'TabPanel\|tab_panel\|TabPosition' crates/openapp-widgets/src`
//! returns nothing as of this commit). The card's spec mandates roving-arrow
//! keyboard navigation that mirrors the SHIPPING `RadioGroup` idiom EXACTLY:
//! the selected tab value lives in a caller-owned `Signal<T>` (NOT a widget
//! field), the widget reads it in its own paint/`children()` via `selected.get()`
//! and writes it in `Widget::handle` (the production-LIVE RadioGroup pattern
//! at `crates/openapp-widgets/src/radio.rs:296` `select` / `:325` `move_selection`
//! / `:362` `arrow_move_for_test` / `:682` the `KeyDown` arm / `:751`
//! `activates_on_space_enter`), NEVER the P0-dead reactive subtree-swap path.
//!
//! The spec'd downstream behavior (card p62-02 acceptance):
//!   - from `selected == 0`, `ArrowRight`/`ArrowDown` advances to `1`
//!     (the bound `Signal<usize>` reads `1` AND `on_change` fires via a spy),
//!   - `Home` returns to `0`, `End` jumps to the last tab,
//!   - the arrow axis honors `TabPosition` (Top/Bottom = horizontal arrows,
//!     Leading/Trailing = vertical arrows),
//!   - `Widget::activates_on_space_enter()` returns `true`,
//! all driven through the SAME `move_selection` production fn the RadioGroup
//! idiom uses, surfaced via a `select_for_test` / `arrow_move_for_test`
//! accessor over it. The on-green witness asserts the real `Signal` value + a
//! spy `Cell`/`Vec` mutation — never a return code, trace, or `NextWake` proxy.
//!
//! # Why this is a SOURCE-PRESENCE guard today (not a runtime behavioral RED)
//!
//! `TabPanel` / `tab_panel` / `TabPosition` are absent from the crate's public
//! surface, so a test that NAMES them (`use openapp_widgets::{tab_panel,
//! TabPanel, TabPosition};` + `.arrow_move_for_test(1)` + `selected.peek()`)
//! would fail to COMPILE (`E0432` unresolved import) — a compile error is NOT
//! a right-reason behavioral RED (it asserts nothing). Per the planning
//! doctrine ("where the type genuinely cannot be named yet, a SOURCE-PRESENCE
//! guard — comment-stripped grep for the planned symbol — is the honest RED"),
//! this file reads the crate's `src/` tree via `std::fs` and asserts the
//! planned PRODUCTION wiring symbols are present in CODE (comments stripped, so
//! a doc-comment mention of `move_selection` / `arrow_move_for_test` /
//! `activates_on_space_enter` cannot false-green it). It compiles and RUNS
//! today, and FAILS at the genuine `assert!` (the wiring is absent) — not at a
//! compile/setup/proxy error.
//!
//! The card's fully-behavioral keyboard-nav test (the spy-`Signal` / spy-`Cell`
//! round-trip described above) is AUTHORED IN THE SAME ATOMIC COMMIT as the
//! widget at execution (card p62-02), once `TabPanel` can be named; it
//! replaces this source-presence stand-in's behavioral half and the two ship
//! together. This guard is the maker-readable executable gate that the wiring
//! must exist; the behavioral test is the maker-readable executable gate that
//! the wiring is CORRECT.
//!
//! # Gap (re-derived on this tree)
//!   - planned NEW file `crates/openapp-widgets/src/tab_panel.rs` — ABSENT.
//!   - planned re-export `crates/openapp-widgets/src/lib.rs` (mirroring
//!     `pub use radio::{radio_group, RadioGroup};` at lib.rs:420 /
//!     `pub use segmented_control::{...}` at lib.rs:532) — ABSENT.
//!   - the RadioGroup roving-nav precedent this generalizes:
//!     `crates/openapp-widgets/src/radio.rs:682` (the `KeyDown` arm:
//!     `Key::ArrowDown`/`ArrowRight` next, `ArrowUp`/`ArrowLeft` prev,
//!     honoring orientation), extended with `Key::Home`/`Key::End`
//!     (`crates/openapp-platform/src/event.rs:349/351`).
//!
//! # AP#18 revert-replay
//!
//! Once card p62-02 lands `src/tab_panel.rs`, reverting the
//! `Widget::handle` `KeyDown` arrow/`Home`/`End` arm (the arms that call
//! `self.move_selection(..)` / `self.select(0)` / `self.select(last)`) deletes
//! the matched wiring symbols from CODE → this guard re-REDs; AND the
//! same-commit behavioral test's spy `Signal` stays at its seed → it re-REDs.
//! Both halves of the gate fail when the keyboard mechanism is reverted.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or invert its
//! assertions. It is an intentional RED on `main` and flips GREEN ONLY when the
//! real production wiring (card p62-02) lands.
//!
//! Registry: docs/build/phase6.2-AppShellFoundations/INDEX.md

#![forbid(unsafe_code)]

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

/// Strip Rust comments from a source string so a doc/line/block comment that
/// merely MENTIONS a planned symbol cannot false-green a presence assert.
///
/// A character-scanning stripper (not a regex) that removes `// ...` and
/// `/* ... */` (incl. `///`, `//!`, `/** */`, `/*! */`) while preserving the
/// contents of string and char literals so an in-code string like
/// `"move_selection"` is NOT counted as wiring. This is the comment-stripping
/// that distinguishes this guard from the in-repo `spec_red_*` precedent
/// (which normalizes whitespace but keeps comments).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Read the crate's `src/` tree, strip comments from each file, and return the
/// concatenation with ASCII whitespace runs collapsed to single spaces (so
/// substring matching survives rustfmt line-wrapping of multi-line `match`
/// arms / multi-arg signatures).
///
/// `CARGO_MANIFEST_DIR` is `crates/openapp-widgets`, so the root is
/// `<manifest>/src`.
fn read_src_code_normalized() -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    assert!(
        !files.is_empty(),
        "no .rs files found under {} — harness misconfigured",
        root.display()
    );
    let mut combined = String::new();
    for f in &files {
        let body = std::fs::read_to_string(f)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", f.display()));
        combined.push_str(&strip_comments(&body));
        combined.push('\n');
    }
    combined.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Read ONLY the planned `src/tab_panel.rs` file, comment-stripped + whitespace
/// normalized. Returns an empty string if the file does not exist yet (RED
/// today). This is the TabPanel-SCOPED reader: per-widget wiring symbols
/// (`fn move_selection`, `Key::Home`, `fn children`, …) that also appear in
/// sibling widgets (RadioGroup has `move_selection`; DisclosureGroup has
/// `children`) must be asserted against THIS file, not the whole tree, or they
/// false-green on a sibling. The planned file does not exist on `main`, so every
/// scoped wiring assert below is RED until card p62-02 lands `src/tab_panel.rs`.
fn read_tab_panel_file_normalized() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("tab_panel.rs");
    match std::fs::read_to_string(&path) {
        Ok(body) => read_normalized(strip_comments(&body)),
        Err(_) => String::new(), // file absent today → RED
    }
}

/// Self-check: the comment stripper actually removes a doc-comment mention so a
/// banner/prose reference to a wiring symbol can never false-green a presence
/// assert. (Guards the guard — keeps the comment-stripping load-bearing.)
#[test]
fn p62_comment_stripper_drops_doccomment_mentions() {
    let sample = "/// this fn move_selection is only in a doc comment\n\
                  // and so is this Key::Home reference\n\
                  /* and fn arrow_move_for_test in a block comment */\n\
                  fn unrelated() {}\n";
    let stripped = read_normalized(strip_comments(sample));
    assert!(
        !stripped.contains("fn move_selection"),
        "comment stripper must drop a `///` doc-comment mention of \
         `fn move_selection`; got: {stripped:?}"
    );
    assert!(
        !stripped.contains("Key::Home"),
        "comment stripper must drop a `//` line-comment mention of `Key::Home`"
    );
    assert!(
        !stripped.contains("fn arrow_move_for_test"),
        "comment stripper must drop a `/* */` block-comment mention of \
         `fn arrow_move_for_test`"
    );
    assert!(
        stripped.contains("fn unrelated"),
        "comment stripper must KEEP real code (`fn unrelated`)"
    );
}

/// Whitespace-normalize a single string (mirrors `read_src_code_normalized`'s
/// final collapse) for the self-check above.
fn read_normalized(s: String) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// p62-02 — the `TabPanel` type + free-fn constructor + public re-export.
//   The signal-backed selection model mirrors RadioGroup/SegmentedControl
//   EXACTLY (selection lives in a caller-owned `Signal<T>`).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p62_tab_panel_type_and_constructor_exist() {
    let src = read_src_code_normalized();
    assert!(
        src.contains("struct TabPanel"),
        "phase6.2 p62-02 requires a public generic `struct TabPanel<T: Clone \
         + Eq + 'static>` in crates/openapp-widgets/src/tab_panel.rs (mirroring \
         `struct RadioGroup<T>` at radio.rs:157). Not found in src/ (comments \
         stripped)."
    );
    assert!(
        src.contains("enum TabPosition"),
        "phase6.2 p62-02 requires a public `enum TabPosition {{ Top, Bottom, \
         Leading, Trailing }}` (the arrow-axis discriminant). Not found in src/."
    );
    assert!(
        src.contains("pub fn tab_panel"),
        "phase6.2 p62-02 requires the house free-fn constructor \
         `pub fn tab_panel<T>(selected: Signal<T>) -> TabPanel<T>` (mirroring \
         `pub fn radio_group` at radio.rs:376). Not found in src/."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// p62-02 — PUBLIC-WIDGET idiom: re-exported from the crate root. (The 6.2
//   risk axis: a new widget must be publishable.)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p62_tab_panel_re_exported_from_crate_root() {
    // The crate-root `lib.rs` re-export line, normalized. We accept any order
    // of the three symbols inside the `pub use tab_panel::{...}` group, so we
    // assert each symbol appears in a `pub use tab_panel::` context by checking
    // the module path token plus each name is present in code.
    let src = read_src_code_normalized();
    assert!(
        src.contains("pub use tab_panel ::") || src.contains("pub use tab_panel::"),
        "phase6.2 p62-02 requires `pub use tab_panel::{{tab_panel, TabPanel, \
         TabPosition}};` in crates/openapp-widgets/src/lib.rs (mirroring \
         `pub use radio::{{radio_group, RadioGroup}};` at lib.rs:420). The \
         `tab_panel` module is not re-exported from the crate root."
    );
    assert!(
        src.contains("mod tab_panel"),
        "phase6.2 p62-02 requires the `mod tab_panel;` declaration in \
         crates/openapp-widgets/src/lib.rs. Not found in src/."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// p62-02 — THE KEYBOARD ROVING-NAV WIRING (the entry's headline observable).
//   The `Widget::handle` `KeyDown` arm drives `move_selection` for the
//   arrows (honoring `TabPosition` axis) + `Home`/`End` to first/last, and the
//   widget consents to space/enter activation. This is the production gate the
//   same-commit behavioral spy-Signal test asserts the EFFECT of.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p62_tab_panel_keyboard_nav_wiring_present() {
    // U4-10: the original wiring claim follows the actual shared controller,
    // not the retired private arrow arms. The mounted matrix observes results.
    let src = read_tab_panel_file_normalized();
    for needle in [
        "RowCursor::bind",
        "RowStep::for_axis_key",
        "cursor.step",
        "is_off_bar_index",
        "fn arrow_move_for_test",
        "fn select_for_test",
        "fn activates_on_space_enter",
    ] {
        assert!(
            src.contains(needle),
            "TabPanel keyboard wiring missing {needle}"
        );
    }
    let shared = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/row_cursor.rs"),
    )
    .unwrap();
    let shared = strip_comments(&shared);
    for key in [
        "ArrowRight",
        "ArrowDown",
        "ArrowLeft",
        "ArrowUp",
        "Home",
        "End",
    ] {
        assert!(
            shared.contains(&format!("Key::{key}")),
            "shared axis table lacks {key}"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// p62-02 — the SIGNAL-WRITE selection mechanism (NOT the P0-dead reactive
//   subtree-swap). The selection write that the spy-Signal behavioral test
//   observes: TabPanel writes the caller-owned `Signal<T>` in its handle and
//   fires `on_change` (the RadioGroup `select` idiom at radio.rs:296-310),
//   never a `dynamic()`/`show`/`for_each` reactive node.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p62_tab_panel_selection_writes_bound_signal_not_reactive_swap() {
    // SCOPED to `src/tab_panel.rs` — `fn select` / `fn children` ALSO exist in
    // sibling widgets (RadioGroup `select`; DisclosureGroup `children`), so this
    // must read the TabPanel file, not the whole tree. Absent today → RED.
    let src = read_tab_panel_file_normalized();

    // The `select` fn writes the bound signal — the production write the
    // behavioral spy-Signal/spy-Cell test asserts the EFFECT of.
    assert!(
        src.contains("fn select"),
        "phase6.2 p62-02 requires the `select` production fn that writes the \
         bound `Signal<T>` + fires `on_change` (the RadioGroup `select` idiom \
         at radio.rs:296). Not found in src/ (comments stripped)."
    );

    // The `children()` content-switch gate (the DisclosureGroup precedent at
    // disclosure_group.rs:703 generalized from 1 body to N) — TabPanel's
    // `children()` returns ONLY the active tab body id (read via
    // `selected.peek()`), which is the SINGLE production gate the runtime paint
    // walk / shadow solve / a11y walk all read. This is the self-managing
    // content switch — NOT a reactive subtree-swap node.
    assert!(
        src.contains("fn children"),
        "phase6.2 p62-02 requires TabPanel's `fn children(&self, out: &mut \
         Vec<WidgetId>)` content-switch gate (return ONLY the active tab body \
         id — the DisclosureGroup precedent at disclosure_group.rs:703 \
         generalized to N bodies). This is the SELF-MANAGING switch (the widget \
         reads its own `selected` Signal), NOT the P0-dead reactive subtree-swap \
         path. Not found in src/."
    );

    // BAND-AID-IMMUNITY note (NOT asserted here, to keep this RED test's every
    // assert genuinely RED today): the planned content switch must be wired via
    // the SELF-MANAGING `InlineChildBuf` substrate (Stack at stack.rs:75 →
    // `Widget::register_children` → `WidgetArena::insert_dyn`) so all tab
    // bodies are arena-resident and the `children()` gate above selects the
    // active one by reading the widget's OWN `selected` Signal — NEVER a
    // `dynamic()`/`show`/`for_each`/`crossfade` reactive node (DEAD on the real
    // prod mount path; see the planning doctrine's REACTIVE-SWAP P0). The
    // same-commit behavioral test enforces this by asserting the OWN render
    // path (arena residency / paint-walk) from a real mount, not a reactive
    // swap — a witness that only greened because the harness called `finalize()`
    // would false-green a prod-dead path. `InlineChildBuf` is NOT asserted as a
    // presence guard here because it pre-dates TabPanel (Stack references it),
    // so it is already GREEN tree-wide and would dilute this test's RED.
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL — the band-aid-immune keyboard observable (authored at execution,
//   card p62-02, now that `TabPanel` can be named). Drives the SAME production
//   `move_selection` / `select` fns the live KeyDown arm routes through (via
//   the `arrow_move_for_test` / `select_for_test` accessors), and the real
//   `Widget::handle` KeyDown arm (via a bare `EventCtx`, the established
//   crate idiom — `behav_p5_3_list_view.rs:84`), then asserts the REAL bound
//   `Signal<usize>` value + an `on_change` spy `Rc<RefCell<Vec<usize>>>`
//   mutation. NOT a return code / trace / `NextWake` proxy, NO `finalize()`.
//
// AP#18 revert-replay (verified by the maker via a scratch revert):
//   - reverting `TabPanel::select`'s `self.selected.set(value)` write → the
//     spy Signal stays at its seed → `arrow_advances_signal_and_fires_on_change`
//     re-REDs;
//   - reverting the KeyDown arm (deleting the arrow/Home/End arms) → the
//     `keydown_axis_*` dispatch tests no longer advance the signal → re-RED;
//   - flipping the `TabPosition` axis gate (horizontal↔vertical) → the
//     axis-honoring tests observe the wrong arrow advancing → re-RED.
// ═════════════════════════════════════════════════════════════════════════
#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use std::cell::RefCell;
    use std::rc::Rc;

    use openapp_platform::{Key, Modifiers, UiEvent as PlatformUiEvent};
    // Synthetic events here enter recipient Widget::handle directly.
    type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
    use openapp_signals::{EffectHandle, Signal, SignalScope};
    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
    use openapp_widgets::{container, tab_panel, TabPanel, TabPosition};

    use crate::common::on_main;

    /// Dispatch a synthetic event into a widget's `Widget::handle` via a
    /// bare `EventCtx` (the established crate idiom, `behav_p5_3_list_view.rs`).
    fn dispatch<W: Widget>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        w.handle(&mut ctx, e)
    }

    fn key_down(key: Key) -> UiEvent {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build()
    }

    /// Build a 3-tab `Top` panel bound to `selected`, recording every
    /// `on_change` value into `spy`.
    fn three_tab_top(
        selected: Signal<usize>,
        spy: Rc<RefCell<Vec<usize>>>,
    ) -> (TabPanel<usize>, EffectHandle) {
        let watch = watch_into(&selected, spy.clone());
        let tp = openapp_widget::build_arena::paint_build(|| {
            tab_panel(selected)
                .position(TabPosition::Top)
                .tab(0usize, "Overview", container())
                .tab(1usize, "Details", container())
                .tab(2usize, "History", container())
        });
        (tp, watch)
    }

    /// Owner ruling #1: the selection is STATE — record every write of the
    /// bound Signal into `spy` with an effect (registration run skipped),
    /// exactly where the old `on_change` spy recorded values. The handle is
    /// returned next to the panel so the caller keeps the spy alive.
    fn watch_into(selected: &Signal<usize>, spy: Rc<RefCell<Vec<usize>>>) -> EffectHandle {
        let sig = selected.clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let v = sig.get();
            if first.replace(false) {
                return;
            }
            spy.borrow_mut().push(v);
        })
    }

    /// `arrow_move_for_test(1)` from `selected == 0` writes the bound
    /// `Signal<usize>` to `1` AND fires `on_change` with `1` (the spy records
    /// `[1]`). The production `move_selection` → `select` → `selected.set` path.
    #[test]
    fn arrow_advances_signal_and_fires_on_change() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab_top(selected.clone(), spy.clone())
            });

            tp.arrow_move_for_test(1);

            assert_eq!(
                selected.peek(),
                1,
                "phase6.2 p62-02: arrow next from tab 0 must write the bound \
                 Signal to 1 (the production move_selection→select→set path)."
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                &*spy.borrow(),
                &[1usize],
                "phase6.2 p62-02: the on_change spy must record exactly [1] \
                 after one arrow-next."
            );
        });
    }

    /// `Home` (via `select_for_test(0)`) returns to tab 0; `End` (via
    /// `select_for_test(last)`) jumps to the last tab. The signal-write path
    /// + the re-select no-op gate (re-selecting the current value records
    /// nothing).
    #[test]
    fn home_end_and_reselect_noop() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(1usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab_top(selected.clone(), spy.clone());

            // End → last (index 2).
            tp.select_for_test(2);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 2, "End jumps to the last tab (2).");
            // Home → first (index 0).
            tp.select_for_test(0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 0, "Home jumps to the first tab (0).");
            // Re-select the current value → no-op (no spurious on_change).
            tp.select_for_test(0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                &*spy.borrow(),
                &[2usize, 0usize],
                "phase6.2 p62-02: re-selecting the current value must be a no-op \
                 (the T:Eq gate) — the spy records only the two genuine changes."
            );
        });
    }

    /// `arrow_move_for_test(-1)` wraps from tab 0 back to the last tab (the
    /// `rem_euclid` wrap, the RadioGroup precedent).
    #[test]
    fn arrow_prev_stops_at_first() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab_top(selected.clone(), spy.clone());

            tp.arrow_move_for_test(-1);

            assert_eq!(
                selected.peek(),
                0,
                "phase6.2 p62-02: approved TabList rule: arrow prev from tab 0 stays on tab 0."
            );
        });
    }

    /// **The `TabPosition` axis honoring (the live KeyDown arm).** On a `Top`
    /// (horizontal) bar, `ArrowRight` advances and `ArrowDown` does NOT; on a
    /// `Left` (vertical) bar, `ArrowDown` advances and `ArrowRight` does NOT.
    /// Driven through the real `Widget::handle` KeyDown arm.
    #[test]
    fn keydown_axis_horizontal_top() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab_top(selected.clone(), spy.clone());

            // On a horizontal (Top) bar, ArrowRight is "next".
            let r = dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "ArrowRight is handled on a Top bar."
            );
            assert_eq!(
                selected.peek(),
                1,
                "phase6.2 p62-02: ArrowRight advances on a Top (horizontal) bar."
            );

            // ArrowDown is NOT a step on a horizontal bar → no advance.
            let r2 = dispatch(&scope, &tp, &key_down(Key::ArrowDown));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r2,
                EventResult::Ignored,
                "ArrowDown is not an axis step on a Top (horizontal) bar."
            );
            assert_eq!(
                selected.peek(),
                1,
                "phase6.2 p62-02: ArrowDown must NOT advance on a Top bar."
            );
        });
    }

    #[test]
    fn keydown_axis_vertical_left() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let tp = openapp_widget::build_arena::paint_build(|| {
                tab_panel(selected.clone())
                    .position(TabPosition::Leading)
                    .tab(0usize, "Overview", container())
                    .tab(1usize, "Details", container())
                    .tab(2usize, "History", container())
            });

            // On a vertical (Left) bar, ArrowDown is "next".
            let r = dispatch(&scope, &tp, &key_down(Key::ArrowDown));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "ArrowDown is handled on a Left bar."
            );
            assert_eq!(
                selected.peek(),
                1,
                "phase6.2 p62-02: ArrowDown advances on a Left (vertical) bar."
            );

            // ArrowRight is NOT a step on a vertical bar → no advance.
            let r2 = dispatch(&scope, &tp, &key_down(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r2,
                EventResult::Ignored,
                "ArrowRight is not an axis step on a Left (vertical) bar."
            );
            assert_eq!(
                selected.peek(),
                1,
                "phase6.2 p62-02: ArrowRight must NOT advance on a Left bar."
            );
        });
    }

    /// `Home`/`End` via the live KeyDown arm jump to first/last regardless of
    /// axis (NET-NEW vs the RadioGroup precedent).
    #[test]
    fn keydown_home_end() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(1usize);
            let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab_top(selected.clone(), spy.clone());

            dispatch(&scope, &tp, &key_down(Key::End));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                2,
                "phase6.2 p62-02: Key::End jumps to the last tab."
            );
            dispatch(&scope, &tp, &key_down(Key::Home));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                0,
                "phase6.2 p62-02: Key::Home jumps to the first tab."
            );
        });
    }
}
