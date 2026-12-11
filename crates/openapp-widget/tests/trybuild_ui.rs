//! Every trybuild fixture of `openapp-widget` in ONE `TestCases` instance, i.e. ONE
//! nested `cargo build` per suite run instead of one per former driver file
//! (7 drivers folded on 2026-09-02; each former driver's rationale
//! is kept as a comment block below, fixture paths verbatim). This binary
//! spawns cargo and therefore stays in nextest's serialized
//! `cargo-subprocess` group (`.config/nextest.toml`).

#[test]
fn ui_fixtures() {
    let t = trybuild::TestCases::new();
    // ---- formerly tests/arena_basic.rs ----
    // Integration tests for [`openapp_widget::WidgetArena`].
    //
    // Per P1.3 card AC #15 + AC #17 — exercises insert / get / remove
    // semantics + the typed-handle <-> opaque-id correspondence.
    t.compile_fail("tests/ui/arena_no_mut_widget_access.rs");
    // w5-58: the compile-PASS sibling `arena_shared_widget_access_pass` runs in-process now (a family module).
    // ---- formerly tests/behav_p5_3_rebuildctx_compile_fail.rs ----
    // phase5.3 p5-3-05 — **B3: `RebuildCtx`-construction compile-FAIL** (PLAN §2.1 /
    // §8 #3). A rebuild from `paint`/`layout`/dispatch is a COMPILE-TIME
    // impossibility because `RebuildCtx` is only constructible inside the Step-5
    // `drain_reactive_rebuilds`.
    //
    // ## What this pins (band-aid-immune — a REAL compiler outcome)
    //
    // The fixture `tests/trybuild_p5_3_rebuildctx/rebuildctx_not_constructible_outside_drain_fail.rs`
    // tries, from a `Widget::paint` body, to mint a `RebuildCtx` and use it. It MUST
    // fail at the `pub(crate)` constructor, which only the runtime drain owns.
    t.compile_fail(
        "tests/trybuild_p5_3_rebuildctx/rebuildctx_not_constructible_outside_drain_fail.rs",
    );
    // ---- formerly tests/ui_drag_typed_pair_compile_fail.rs ----
    // **P4.7 / PLAN §8.5 #15 (compile-fail half) — D7 structural witness.**
    //
    // trybuild harness driving the compile-fail + compile-pass UI tests
    // under `tests/ui/` that pin the `DragSource<T>` / `DropTarget<T>`
    // typed-pair gate.
    //
    // Per Phase 4 INDEX § D7 BINDING: the trybuild compile-fail IS the
    // structural witness for D7's "compile-time pair-matching via the
    // generic `T: 'static` bound" — NO separate AP#15 diagnostic-
    // foundation file is required because the compile-fail itself is on-
    // disk pre-fix. PLAN §8.5 #15's runtime half lives at
    // `tests/drag_typed_payload_runtime.rs`.
    t.compile_fail("tests/ui/drag_source_type_mismatch.rs");
    // w5-58: the compile-PASS sibling `drag_source_type_mismatch_pass` runs in-process now (a family module).
    // ---- formerly tests/ui_p4_3_tc0b_future_api_red.rs ----
    // **Phase 4.3 TC.0b — `trybuild` future-API RED suite harness.**
    //
    // INTENTIONAL RED on disk now. This harness `#[test]` drives the two
    // TC.0b `trybuild` `pass` cases under `tests/ui/` that reference the §8.5
    // target API names (`ThemeIntent` / `WindowKind`) — Rust types that do
    // **NOT yet exist** (they land at TC.1a / TC.1b respectively;
    // ARCHITECTURE.md §8.5 "Window scope — theme intent is PER-WINDOW" +
    // "`WindowKind` — app content vs framework chrome").
    //
    // # Why this is RED today (the build-health-safe RED mechanism, D4)
    //
    // A `trybuild` `pass` case must COMPILE and RUN cleanly to pass. Both
    // tb:per-window — greens at TC.1a.
    // w5-58: the compile-PASS sibling `p4_3_tc0b_per_window_theme_intent_independence_pass` runs in-process now (a family module).
    // tb:windowkind — greens at TC.1b.
    // w5-58: the compile-PASS sibling `p4_3_tc0b_windowkind_framework_chrome_always_themes_pass` runs in-process now (a family module).
    // ---- formerly tests/ui_pu5_topmost_id_returns_popup_id_pass_red.rs ----
    // **Popup-unification PU-5 — `trybuild` `pass`-case harness: the topmost-id
    // getter must return the STACK-HANDLE type `PopupId`, round-trippable into
    // the stack-handle API.**
    //
    // ## GREEN — PU-5 has landed (this witness is now a REGRESSION GUARD)
    //
    // - **Conformance pinned:** `Runtime::popup_stack_topmost_id` returns
    //   `Option<PopupId>` — the stable POPUP-STACK handle, not the ARENA key —
    //   with the body `self.popup_stack.borrow().last().map(|e| e.id)`, as
    //   ARCHITECTURE.md §3.11 mandates. It previously returned `Option<WidgetId>`,
    //   deliberately unwrapping the `PopupId` to its inner `WidgetId`, and this
    //   witness was the tracked intentional RED on that gap.
    // tb:pu5 — GREEN since PU-5 (getter return type `Option<PopupId>` + body
    // `.map(|e| e.id)`); re-REDs if either is reverted.
    // w5-58: the compile-PASS sibling `pu5_topmost_id_returns_popup_id_pass` runs in-process now (a family module).
    // ---- formerly tests/widget_id_opacity.rs ----
    // AC #16 — confirm `WidgetId` is opaque to user code.
    //
    // `WidgetId(NonZeroU64::new(1).unwrap())` (tuple-struct literal
    // constructor) does NOT compile because the inner field is private. The
    // authoritative literal-path check is the `compile_fail` doctest in
    // `handle.rs`'s rustdoc.
    //
    // ARCHITECTURE.md §3.2 L350-351 documents the BROADER invariant: "no
    // public construction" — user code cannot fabricate a `WidgetId` by ANY
    // path. `WidgetId::from_raw` / `WidgetId::raw` are reserved for the
    // runtime's slotmap-key conversion (`widget_id.rs` rustdoc L9-11/L21).
    // This driver pins the `from_raw` forge path with a trybuild
    // The legitimate arena mint compiles — the construction path users
    // ARE meant to take (ids come from the arena, never fabricated).
    // w5-58: the compile-PASS sibling `widget_id_arena_mint_pass` runs in-process now (a family module).
}
