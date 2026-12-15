//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ INTENTIONAL RED — DO NOT "FIX", DELETE, #[ignore], OR WEAKEN.         ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! **EXPECTED TO FAIL until phase6.2-AppShellFoundations `p62-dropdown`.**
//!
//! Phase 6.2 entry "dropdown" — `Dropdown<T>` PROD-LIVE OPEN witness. This
//! file pins the acceptance gate for the open/close mechanism (mechanism C):
//! a primary click on the closed `Dropdown` trigger mounts its popup body on
//! the **runtime overlay popup stack** through the production
//! `EventCtx::mount_popup` queue — `runtime.popup_stack_depth()` advances
//! `0 -> 1` — exactly the live mechanism `Combobox::handle` ships at
//! `crates/openapp-widgets/src/combobox.rs:994-999` and the V-23
//! toolbar-overflow real-content witness asserts at
//! `crates/openapp-widgets/tests/v23_p4_13_fix2_toolbar_overflow_popup_real_content.rs:258-266`.
//!
//! # Why this is a SOURCE-PRESENCE guard today (not the behavioral test yet)
//!
//! The band-aid-immune observable this card ships against is the BEHAVIORAL
//! `popup_stack_depth()` `0 -> 1` transition driven through `Runtime::new`
//! + `arena_mut().insert_dyn` + `set_root` + `layout` + the three-phase
//! primary click (MouseMove -> MouseDown -> MouseUp) on the trigger — the
//! exact mount idiom `radio_group_behavior.rs::mount` + the V-23 witness use.
//! That behavioral test CANNOT be authored in compiling code today: the
//! `Dropdown` / `DropdownBody` types and the `dropdown()` free fn DO NOT
//! EXIST yet (`crates/openapp-widgets/src/dropdown.rs` is absent — confirmed
//! by grep; the only `Dropdown` mentions in `src/` are prose in
//! `combobox.rs:49` / `combobox.rs:286`). A test that named
//! `openapp_widgets::Dropdown` would fail to COMPILE, not assert — a compile
//! error is NOT a right-reason RED.
//!
//! Per the planning doctrine ("where the type genuinely cannot be named yet,
//! a SOURCE-PRESENCE guard — comment-stripped grep for the planned symbol —
//! is the honest RED"), this file is that guard. It is deliberately MORE than
//! a bare "type exists" string-match: it pins the **mechanism C open wiring
//! itself** — the `is_open.set(true)` state write AND the
//! `ctx.mount_popup(self.build_dropdown_popup())` call inside `Dropdown`'s
//! `Widget::handle` MouseDown arm — after stripping comments, so a maker
//! cannot satisfy the guard by mentioning the call only in a comment, nor by
//! shipping a `Dropdown` whose open path never reaches the runtime popup
//! stack. When `dropdown.rs` lands with the real mechanism, the maker
//! REPLACES this guard's body with the behavioral
//! `popup_stack_depth() 0 -> 1` test sketched in `the behavioral witness`
//! section below (it greens in the SAME atomic commit as the widget).
//!
//! # The behavioral witness this guard stands in for (maker writes at green)
//!
//! ```ignore
//! // Mount a single Dropdown as the runtime root (radio_group mount idiom).
//! let selected = Signal::<Pick>::new(Pick::A);
//! let dd = dropdown(selected)
//!     .option(Pick::A, "Alpha")
//!     .option(Pick::B, "Bravo")
//!     .option(Pick::C, "Charlie");
//! let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(8201).unwrap()));
//! let (id, _h) = runtime.arena_mut().insert_dyn(Box::new(dd));
//! runtime.set_root(id);
//! runtime.layout(Size { width: 320.0, height: 160.0 });
//! // Render one frame so the trigger bounds are populated for the hit-test.
//! let mut painter = MockPainter::new();
//! runtime.paint(&mut painter as &mut dyn Painter);
//!
//! // Pre-condition: nothing on the popup stack.
//! assert_eq!(runtime.popup_stack_depth(), 0);
//!
//! // Three-phase primary click on the trigger center (radio_group `click`).
//! let p = Point::new (  24.0,  16.0 );
//! let _ = runtime.dispatch_event(&UiEvent::MouseMove { pos: p, modifiers: Modifiers::NONE });
//! let _ = runtime.dispatch_event(&UiEvent::MouseDown { pos: p, button: MouseButton::Left, modifiers: Modifiers::NONE });
//! let _ = runtime.dispatch_event(&UiEvent::MouseUp   { pos: p, button: MouseButton::Left, modifiers: Modifiers::NONE });
//!
//! // BAND-AID-IMMUNE observable: the dropdown popup is REALLY on the
//! // runtime overlay stack, reached through the production EventCtx
//! // mount_popup queue (event.rs:207) drained by dispatch_event_inner
//! // (runtime.rs:2467 / 5697) — NOT a finalize()-faked reactive node.
//! assert_eq!(runtime.popup_stack_depth(), 1);
//! ```
//!
//! Note the deliberate absence of any `finalize(queue)` call: this asserts
//! the LIVE popup-stack path the production runtime always fills via
//! `new_with_popup_queue` (`runtime.rs:2455` / `runtime.rs:5677`), sidestepping
//! the REACTIVE-SWAP P0 false-green trap (the `dynamic`/`show`/`crossfade`
//! enqueuer is DEAD on the real prod mount path; a witness that only greened
//! because the harness called `finalize()` would FALSE-GREEN a prod-dead
//! path). Mechanism C is self-managing — `Dropdown::handle` flips its OWN
//! `is_open` signal and mounts its OWN popup; it never relies on a reactive
//! subtree-swap node.
//!
//! # Gap (re-derived on this tree)
//!
//! - `crates/openapp-widgets/src/dropdown.rs` — ABSENT. The widget does not
//!   exist; `grep -rn 'struct Dropdown' crates/openapp-widgets/src` is empty.
//! - Planned mechanism C wiring (mirrors `combobox.rs:994-999`):
//!   ```ignore
//!   let already_open = self.is_open.peek();
//!   self.is_open.set(true);
//!   if !already_open {
//!       let popup = self.build_dropdown_popup();
//!       ctx.mount_popup(popup);
//!   }
//!   ```
//! - Export sites: `crates/openapp-widgets/src/lib.rs` (mod + `pub use`
//!   alongside `pub use combobox::{...}` at L297) AND the umbrella prelude
//!   `crates/openapp/src/lib.rs` (the `pub use openapp_widgets::{...}` group
//!   at L785).
//!
//! # Why RED right now
//!
//! `dropdown.rs` does not exist, so the comment-stripped `src/` tree contains
//! no `struct Dropdown`, no `ctx.mount_popup` reachable from a `Dropdown`
//! open arm, etc. Every `assert!` below fails on a missing substring.
//!
//! # AP#18 revert-replay (load-bearing)
//!
//! Once `dropdown.rs` lands and this guard is upgraded to the behavioral
//! body above: reverting the `ctx.mount_popup(self.build_dropdown_popup())`
//! call in `Dropdown::handle`'s MouseDown arm (per the `combobox.rs:998`
//! precedent) leaves `runtime.popup_stack_depth()` at 0 -> the behavioral
//! assertion re-REDs. While this file is still the source-presence guard,
//! the analogous arm is the `mechanism_c_open_mounts_popup_via_runtime_queue`
//! test below: deleting the `ctx.mount_popup(...)` source line (or moving it
//! into a comment) drives that assertion RED.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions. Flip it GREEN ONLY by landing the real production
//! wiring the `p62-dropdown` card specifies.
//!
//! # Registry
//!
//! $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Strip Rust `//` line comments and `/* ... */` block comments from a
/// source string so a mechanism-substring match cannot be satisfied by a
/// symbol that appears ONLY inside a comment (the band-aid this guard is
/// hardened against: a maker mentioning `ctx.mount_popup(...)` in prose
/// without wiring it). Deliberately simple — it does not honor string
/// literals or char literals containing comment-like sequences; none of the
/// substrings this guard matches (`struct Dropdown`, `ctx.mount_popup`, …)
/// legitimately appear inside a string literal in widget source, so the
/// simplification is safe for this guard's purpose.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Path to the planned (not-yet-existing) `dropdown.rs` source file.
fn dropdown_rs_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("dropdown.rs")
}

/// Read + comment-strip + whitespace-normalize ONLY `dropdown.rs` (returns
/// the empty string if the file does not exist yet). Scoping the mechanism
/// assertions to THIS file — not the whole `src/` tree — is load-bearing:
/// the mechanism-C substrings (`ctx.mount_popup(`, `fn build_dropdown_popup`,
/// `self.is_open.set(true)`) ALSO appear in the SHIPPED `combobox.rs`, so a
/// whole-tree grep would FALSE-GREEN against Combobox's wiring while the
/// Dropdown widget is entirely absent. Reading dropdown.rs alone makes the
/// guard un-satisfiable except by the real Dropdown mechanism.
fn dropdown_rs_src() -> String {
    let p = dropdown_rs_path();
    match std::fs::read_to_string(&p) {
        Ok(body) => strip_comments(&body)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        Err(_) => String::new(),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE A — the `Dropdown<T>` / `DropdownBody<T>` types + the
//   `dropdown()` free fn exist (the public-widget surface this card adds).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=source-presence(stands-in-for ship-gate); entry=dropdown;
//   mechanism=Dropdown<T> + DropdownBody<T> structs + dropdown() free fn exist in
//   openapp-widgets/src (the closed-trigger picker + popup-content list + house
//   free-fn shorthand). Upgrades to the popup_stack_depth() 0->1 behavioral witness
//   when the widget lands. AP#18: no dropdown.rs => substrings absent => RED.
#[test]
fn dropdown_widget_surface_exists() {
    // Scope to dropdown.rs alone: it is absent today, and the whole-`src/`
    // tree carries no `struct Dropdown`/`struct DropdownBody`/`pub fn dropdown`
    // (verified — only prose mentions in combobox.rs), but reading the file
    // directly keeps this guard aligned with the mechanism guard's scoping and
    // un-satisfiable by a stray prose mention elsewhere.
    assert!(
        dropdown_rs_path().exists(),
        "phase6.2 dropdown — the entry requires NEW file \
         `crates/openapp-widgets/src/dropdown.rs`; it does not exist yet."
    );
    let src = dropdown_rs_src();
    assert!(
        src.contains("struct Dropdown"),
        "phase6.2 dropdown — the entry requires a public `struct Dropdown<T>` (the \
         self-managing closed picker) in crates/openapp-widgets/src/dropdown.rs; \
         no `struct Dropdown` in the comment-stripped dropdown.rs."
    );
    assert!(
        src.contains("struct DropdownBody"),
        "phase6.2 dropdown — the entry requires a `struct DropdownBody<T>` (the popup \
         content selectable list, mirroring ComboboxBody<T>); no `struct DropdownBody` \
         in dropdown.rs."
    );
    assert!(
        src.contains("pub fn dropdown"),
        "phase6.2 dropdown — the house free-fn shorthand `pub fn dropdown(selected) -> \
         Dropdown<T>` (the radio_group() idiom at radio.rs:376) is required; \
         no `pub fn dropdown` in dropdown.rs."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE B (load-bearing — AP#18 arm) — mechanism C OPEN wiring:
//   `Dropdown::handle`'s MouseDown arm flips `is_open.set(true)` AND mounts
//   the popup via `ctx.mount_popup(self.build_dropdown_popup())` (verbatim
//   combobox.rs:994-999). This is the EXACT wiring the behavioral
//   `popup_stack_depth() 0 -> 1` witness observes through the production
//   `EventCtx::mount_popup` queue (event.rs:207) drained by
//   `dispatch_event_inner` (runtime.rs:2467 / 5697). NOT a reactive-swap node.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=source-presence(stands-in-for ship-gate); entry=dropdown;
//   mechanism=mechanism C open path — Dropdown::handle MouseDown sets is_open.set(true)
//   + ctx.mount_popup(build_dropdown_popup()). Comment-stripped so a comment-only
//   mention cannot satisfy it. AP#18: delete/comment-out the ctx.mount_popup line =>
//   substring absent => RED (the behavioral popup_stack_depth stays 0 once upgraded).
#[test]
fn mechanism_c_open_mounts_popup_via_runtime_queue() {
    // The live contract is one signal-owned popup on the actual overlay stack.
    openapp_test_worker::on_main(|| {
        use openapp_geo::Size;
        use openapp_platform::{query::Query, WindowId};
        use openapp_signals::Signal;
        use openapp_widget::WidgetApp;
        // A hug child gives the trigger its real row; a root fills the window.
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::column().child(
                    openapp_widgets::dropdown(Signal::new(0u8))
                        .option(0, "Alpha")
                        .option(1, "Bravo"),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        h.tick();
        let trigger = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::type_name("Dropdown"));
        assert_eq!(trigger.len(), 1);
        assert_eq!(h.open_popup_count(), 0);
        h.click(trigger[0]);
        h.tick();
        assert_eq!(
            h.open_popup_count(),
            1,
            "real press reaches the production overlay owner"
        );
        assert_eq!(
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(Query::type_name("DropdownBody"))
                .len(),
            1,
            "the actual fresh selectable body is mounted"
        );
        h.press_key(openapp_platform::Key::Escape);
        h.tick();
        assert_eq!(h.open_popup_count(), 0, "the same owner tears it down");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE C (public-widget idiom — 6.2 risk axis) — the new widget
//   is re-exported from BOTH crate-root surfaces: `openapp-widgets/src/lib.rs`
//   AND the umbrella prelude `openapp/src/lib.rs` (so users see
//   `openapp::{Dropdown, dropdown}`). Mirrors the radio_group / combobox
//   dual-export contract (lib.rs:297 + openapp/src/lib.rs:785).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=source-presence(public-surface gate); entry=dropdown;
//   mechanism=dual re-export of Dropdown + dropdown from openapp-widgets/src/lib.rs
//   AND openapp/src/lib.rs umbrella. AP#18: drop either re-export => substring absent => RED.
#[test]
fn dropdown_re_exported_from_both_crate_roots() {
    // openapp-widgets crate root: `pub use dropdown::{... Dropdown ... dropdown ...}`
    // — read the lib.rs alone (comment-stripped) so a prose mention of
    // "Dropdown" in another module does not satisfy the re-export check.
    let widgets_lib_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("lib.rs");
    let widgets_lib = strip_comments(
        &std::fs::read_to_string(&widgets_lib_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", widgets_lib_path.display())),
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    assert!(
        widgets_lib.contains("Dropdown"),
        "phase6.2 dropdown — the public-widget idiom (6.2 risk axis) requires \
         `crates/openapp-widgets/src/lib.rs` to re-export `Dropdown` (alongside \
         `pub use combobox::{{Combobox, ComboboxBody}}` at L297). No `Dropdown` in the \
         comment-stripped lib.rs."
    );
    assert!(
        widgets_lib.contains("dropdown"),
        "phase6.2 dropdown — `crates/openapp-widgets/src/lib.rs` must declare the \
         `mod dropdown;` + re-export the `dropdown` free fn. No `dropdown` token in the \
         comment-stripped lib.rs."
    );

    // Umbrella prelude: `crates/openapp/src/lib.rs` re-exports the type.
    let umbrella_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("openapp")
        .join("src")
        .join("lib.rs");
    let umbrella = strip_comments(
        &std::fs::read_to_string(&umbrella_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", umbrella_path.display())),
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    assert!(
        umbrella.contains("Dropdown"),
        "phase6.2 dropdown — the umbrella prelude `crates/openapp/src/lib.rs` must \
         re-export `Dropdown` in its `pub use openapp_widgets::{{...}}` group (the L785 \
         block carrying Combobox/ComboboxBox/DisclosureGroup), so users see \
         `openapp::Dropdown`. No `Dropdown` in the comment-stripped umbrella lib.rs."
    );
}
