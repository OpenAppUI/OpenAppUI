//! Seam #8 — Umbrella ↔ Sub-crate reachability (P1.8.7).
//!
//! **Producer:** `pub use openapp_X::Y` chain in
//! `crates/openapp/src/lib.rs`.
//! **Consumer:** external code writing `use openapp::Y;` (no
//! sub-crate imports — the v0.1 stable boundary is the umbrella
//! crate alone per ARCH §3 + SA24 + SA25).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test asserts every type / function listed in the v0.1 surface is
//! reachable via `use openapp::*;` from a clean external context.
//!
//! ## Compilation IS the assertion
//!
//! Each named symbol below resolves through the umbrella's `pub use`
//! chain. If a future rename or removal regresses umbrella
//! reachability (the SA24 / SA25 shape), this test fails to compile
//! before the change ships.
//!
//! Companion to the existing rustdoc-doctests in
//! `crates/openapp/src/lib.rs` (SA24 / SA25 / P1.8.2 / P1.8.3 / P1.8.4
//! / P1.8.5 doctest blocks). Those run under `cargo test --doc`; this
//! integration test runs under the standard `cargo test` path so the
//! umbrella reachability is exercised in BOTH test surfaces.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp::*;

/// Compile-only test — every named type below must resolve via the
/// umbrella alone. The function body never runs (the test is not
/// invoked at runtime; the assertion is "this file compiles").
#[test]
fn seam_umbrella_reachability_v01_surface_compiles() {
    // ── Phase 1 surface (SA25 regression targets) ────────────────────
    let _: ButtonVariant = ButtonVariant::Primary;
    let _: FontWeight = FontWeight::Bold;
    let _: FontStyle = FontStyle::Italic;
    let _: Style = Style::default();
    let _ = divider_horizontal();
    let _ = divider_vertical();

    // ── Phase 1 reactive primitives (P1.1) ───────────────────────────
    let _: Signal<i32> = Signal::new(0);
    let _: SignalScope = SignalScope::new();
    let _ = derived(|| 0_i32);

    // ── signals-v2 — non-owning observer handle ──────────────────────
    // V2 SEMANTIC CHANGE: the guard types (`DisposableSignal` /
    // `SharedDisposableSignal`) are retired — `Signal<T>` is itself the
    // owning handle. The remaining lifetime vocabulary an umbrella-only app
    // must be able to NAME is `WeakSignal<T>` (from `Signal::downgrade`).
    fn _takes_weak(_: &WeakSignal<i32>) {}

    // ── Phase 1 widget surface (P1.8 / P1.9 / P1.10) ─────────────────
    let _: fn() -> Column = column;
    let _: fn() -> Row = row;

    // ── Phase 2 surface (SA24 regression targets) ────────────────────
    let _: fn(
        EditHistory<openapp::GapBuffer>,
    ) -> TextFieldBuilder<EditHistory<openapp::GapBuffer>> = text_field;
    let _: fn() -> FindBarBuilder = find_bar;
    let _: fn() -> bool = system_clipboard_has_text;
    // The host publishes canonical defaults.
    fn _takes_menu_defaults(_: &MenuDefaults) {}
    let _ = EditHistory::new(openapp::GapBuffer::new());
    fn _takes_textmodel<M: TextModel>(_: &M) {}

    // ── Phase 2 caret pipeline (P2.5) ────────────────────────────────
    fn _takes_caret(_: Caret) {}

    // ── Phase 1.8 surface (P1.8.1 / P1.8.2 / P1.8.3 / P1.8.4 /
    //    P1.8.5) ────────────────────────────────────────────────────
    let _: fn(Container) -> ScrollArea<Container> = scroll_area;
    fn _scroll_controller(_: &ScrollController) {}
    // P1.8.4 / C-9 — WindowHandle::ime_state returns ImeStateHandle.
    fn _ime_state(h: &WindowHandle) -> ImeStateHandle {
        h.ime_state()
    }
    // P1.8.5 — WindowHandle::find_bar returns FindBarController.
    fn _find_bar_controller(h: &WindowHandle) -> FindBarController {
        h.find_bar()
    }
    fn _is_visible(c: &FindBarController) -> openapp::ReadSignal<bool> {
        c.visible_signal()
    }
    fn _search_text(c: &FindBarController) -> openapp::ReadSignal<String> {
        c.search_text_signal()
    }
    // w7-18a: the search text's named write door.
    fn _set_search_text(c: &FindBarController) {
        c.set_search_text(String::new())
    }

    // ── Findable trait (P2.10 / SA23) ────────────────────────────────
    fn _takes_text_decoration(_: TextDecoration) {}
    fn _takes_text_style(_: TextStyle) {}

    // ── Geometric primitives ─────────────────────────────────────────
    let _: fn() -> Insets = Insets::default;
    let _: fn() -> Point = Point::default;
    let _: fn() -> Rect = Rect::default;
    let _: fn() -> Size = Size::default;

    // ── Platform surface ─────────────────────────────────────────────
    fn _takes_event(_: &UiEvent) {}
    fn _takes_event_result(_: EventResult) {}
    fn _takes_window_id(_: WindowId) {}
    fn _takes_clipboard(_: &Clipboard) {}
    fn _takes_window_config(_: &WindowConfig) {}
    fn _takes_window_chrome(_: &WindowChrome) {}
    // NOTE: `_takes_window(_: &Window)` removed — the dead `Window`
    // wrapper was deleted (never constructed in production; the live
    // user-facing window type is `WindowHandle`).
    fn _takes_modifiers(_: Modifiers) {}
    fn _takes_mouse_button(_: MouseButton) {}
    fn _takes_key(_: Key) {}
    fn _takes_next_wake(_: NextWake) {}
    fn _takes_cursor_icon(_: CursorIcon) {}
    fn _takes_platform_error(_: &PlatformError) {}
    fn _takes_widget_id(_: openapp::WidgetId) {}

    // ── Paint surface (`openapp::paint::*`; card api-root-only: `Color`,
    //    `Paint`, `Painter` are root names now — was `paint::Color` / … ) ──
    fn _takes_color(_: openapp::Color) {}
    fn _takes_paint(_: &openapp::Paint) {}
    fn _takes_painter(_: &mut dyn openapp::Painter) {}
    fn _takes_paragraph(_: &dyn paint::Paragraph) {}
    fn _takes_path(_: &paint::Path) {}
    fn _takes_shadow(_: &paint::Shadow) {}

    // ── Phase 1.6.5 — LaidOutParagraph at the umbrella crate root ────
    let _: fn() -> LaidOutParagraph = LaidOutParagraph::new_empty;
}

/// Seam #8 — `ScrollbarMode` umbrella reachability (scrollbarmode-umbrella
/// -export). ARCH §3.6 seam-catalog anti-pattern #8 (umbrella ↔ sub-crate)
/// + PR#49 §3.9 ScrollArea public API: `show_scrollbar` takes a
/// `ScrollbarMode`, so an umbrella-only consumer (examples depend ONLY on
/// `openapp`) MUST be able to name the argument type via `openapp::
/// ScrollbarMode`. Before the umbrella re-export lands, every line below
/// fails to compile (the RED witness) — `openapp::ScrollbarMode` does not
/// resolve. Compilation IS the assertion.
#[test]
fn seam_umbrella_reachability_scrollbar_mode_compiles() {
    // (1) The argument type is namable via the umbrella alone.
    fn _takes_scrollbar_mode(_: openapp::ScrollbarMode) {}

    // (2) + (3) All three PR#49 §3.9 variants are reachable via the
    //     umbrella path (Always / Auto / Never).
    let _: openapp::ScrollbarMode = openapp::ScrollbarMode::Always;
    let _: openapp::ScrollbarMode = openapp::ScrollbarMode::Auto;
    let _: openapp::ScrollbarMode = openapp::ScrollbarMode::Never;

    // (2, full call) The documented call compiles using ONLY the umbrella
    //     path — no `openapp_widgets::` import anywhere in this file — which
    //     proves the `show_scrollbar` argument type is reachable end-to-end.
    //     Nested in a never-invoked fn (the file-wide compile-only idiom): the
    //     assertion is that this body TYPE-CHECKS, and constructing the real
    //     ScrollArea would touch the main-thread-pinned signal runtime on the
    //     harness worker thread (ARCH §4.3 affinity). Compilation IS the proof.
    fn _documented_call() {
        let _ = openapp::scroll_area(openapp::Container::new())
            .show_scrollbar(openapp::ScrollbarMode::Never);
    }

    // (4) Re-export identity, NOT a shadow: `openapp::ScrollbarMode` is the
    //     SAME type as `openapp_widgets::scroll::ScrollbarMode`. A value
    //     constructed via the sub-crate path is accepted where the umbrella
    //     path is expected (and vice versa). If these were distinct types
    //     the assignment would not type-check.
    let via_subcrate: openapp_widgets::scroll::ScrollbarMode =
        openapp_widgets::scroll::ScrollbarMode::Always;
    let via_umbrella: openapp::ScrollbarMode = via_subcrate;
    _takes_scrollbar_mode(via_umbrella);
}

/// Seam #8 — `SelectableRow` umbrella reachability (P3.5.6, selectablerow-
/// umbrella-export). The selection row is `Sidebar`'s row
/// companion — it paints the selected-row fill AND publishes
/// the a11y `AxState { selected }`. Its sibling `Sidebar` was surfaced but this
/// one was omitted, so an umbrella-only consumer (P0.13 — examples depend on
/// `openapp` alone) could not name it and fell back to a raw `Container` that
/// reaches NO `selected` node to assistive tech. Before the umbrella re-export
/// lands, every line below fails to compile (the RED witness) — the
/// `openapp::` paths do not resolve. Compilation IS the assertion.
#[test]
fn seam_umbrella_reachability_selectable_row_compiles() {
    // (1) The type is namable via the umbrella alone. (Card `w3-03` retired
    //     the `SELECTION_OVERLAY_COLOR` token — the row reads the selection
    //     role pairs.)
    fn _takes_selectable_row(_: &openapp::SelectableRow) {}

    // (2) The builder chain compiles using ONLY the umbrella path — no
    //     `openapp_widgets::` import anywhere in this file — which proves the
    //     row + its reactive `.selected(...)` builder are reachable end-to-end.
    //     Nested in a never-invoked fn (the file-wide compile-only idiom):
    //     constructing the row touches the main-thread-pinned signal runtime on
    //     the harness worker thread (ARCH §4.3 affinity), so the assertion is
    //     that this body TYPE-CHECKS, not that it runs.
    fn _documented_call() {
        let selected: openapp::Signal<bool> = openapp::Signal::new(false);
        let _row: openapp::SelectableRow =
            openapp::selectable_row(openapp::text("Inbox")).selected(selected);
    }

    // (3) The prelude half of the dual+prelude discipline: the fn + type
    //     resolve via `use openapp::prelude::*;` alone (the common app-body
    //     surface).
    fn _via_prelude() {
        use openapp::prelude::*;
        let _: fn(Text) -> SelectableRow = selectable_row;
        fn _takes(_: &SelectableRow) {}
    }
}

/// Seam #8 — signals-v2 lifetime-vocabulary umbrella reachability.
///
/// V2 SEMANTIC CHANGE: the C-1 guard types (`DisposableSignal<T>` /
/// `SharedDisposableSignal<T>`) are RETIRED — under the V2 token model
/// `Signal<T>` is itself the owning handle (clones co-own; the last handle
/// drop reclaims). The lifetime vocabulary an umbrella-only app must still be
/// able to NAME is `WeakSignal<T>` — the non-owning observer produced by
/// `Signal::downgrade()` — to write registry fields / back-references that
/// must not extend a cell's lifetime. Compilation IS the assertion.
#[test]
fn seam_umbrella_reachability_weak_signal_compiles() {
    // (1) The weak-handle type is namable via the umbrella alone.
    fn _takes_weak(_: &openapp::WeakSignal<i32>) {}

    // (2) Constructed end-to-end using ONLY the umbrella path — no
    //     `openapp_signals::` import anywhere in this file. Nested in a
    //     never-invoked fn (the file-wide compile-only idiom): minting touches
    //     the main-thread-pinned signal runtime on the harness worker thread
    //     (ARCH §4.3 affinity), so the assertion is that this body TYPE-CHECKS.
    fn _constructs() {
        let s: openapp::Signal<i32> = openapp::Signal::new(0);
        let w: openapp::WeakSignal<i32> = s.downgrade();
        let _up: Option<openapp::Signal<i32>> = w.upgrade();
    }

    // (3) The prelude half of the dual+prelude discipline: the type resolves
    //     via `use openapp::prelude::*;` alone.
    fn _via_prelude() {
        use openapp::prelude::*;
        fn _takes_weak(_: &WeakSignal<i32>) {}
    }
}

/// Companion structural assertion: prelude-glob import resolves the
/// canonical Phase 1 + Phase 2 user-facing surface in one line. SA24
/// / SA25 both regressed this; the prelude is the canonical
/// "minimum import chain for a typical app body".
#[test]
fn seam_umbrella_reachability_prelude_glob_compiles() {
    use openapp::prelude::*;
    fn _smoke() {
        // Canonical counter-app-shape body. If any of these names
        // disappears from the prelude, this test fails to compile.
        let _: fn() -> Column = column;
        let _: fn() -> Row = row;
        let _: fn(
            EditHistory<openapp::GapBuffer>,
        ) -> TextFieldBuilder<EditHistory<openapp::GapBuffer>> = text_field;
        let _: fn() -> FindBarBuilder = find_bar;
        let _ = ButtonVariant::Primary;
        let _: fn() -> Style = Style::default;
        let _: fn() -> bool = system_clipboard_has_text;
        let _ = FontWeight::Bold;
        let _ = FontStyle::Normal;
    }
    let _: fn() = _smoke;
}
