//! Seam — Re-export surface stability across phase boundaries (P1.10.8 H1).
//!
//! **Producer:** every `pub use openapp_X::Y` line in
//! `crates/openapp/src/lib.rs` historically — Phase 0 / 1 / 1.5 / 1.6 /
//! 1.7 / 1.8 / 1.9.
//! **Consumer:** external code writing `use openapp::Y;` — the v0.1
//! stable boundary is the umbrella crate alone (ARCH §3 + SA24 + SA25).
//!
//! ## Strengthens P1.8.7 seam #8 (umbrella ↔ sub-crate reachability)
//!
//! Companion to `crates/openapp/tests/seam_umbrella_reachability.rs`.
//! That test pins the *current* surface; this one is the **phase-
//! boundary regression target** — every symbol that was reachable at a
//! prior `phase-N-shipped` tag MUST stay reachable. Future-Phase makers
//! cannot remove a public re-export silently. Renames count as removals.
//!
//! ## Compilation IS the assertion
//!
//! Each named symbol below resolves through the umbrella's `pub use`
//! chain. If a future rename or removal regresses umbrella reachability,
//! this test fails to compile before the change ships. The list is
//! organized by phase boundary so a regression's blast radius is
//! immediately readable from the failing line.
//!
//! ## Anti-pattern #14 (BINDING) regression target
//!
//! Public re-exports MUST be exercised by tests so future maker changes
//! that break ABI / break dyn-Trait / remove documented symbols are
//! caught structurally. Phase boundaries (tags) are the contract
//! checkpoints; future-phase makers cannot break across them silently.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp::*;

// ─────────────────────────────────────────────────────────────────────────
// Singleton-worker thread routing (verbatim from
// `tests/phase2_textfield_e2e.rs:260-296`; SA88 / card P3.15).
//
// Every `#[test]` body that constructs `Signal::*`, `SignalScope::*`,
// `derived(...)`, `effect(...)`, `text_field`, `text_area`, or any
// umbrella type that transitively touches the signal runtime must route
// through `on_main()`. Otherwise the process-wide
// `static MAIN: OnceLock<ThreadId>` in
// `crates/openapp-signals/src/runtime.rs:44` is captured on the first
// libtest worker thread and every subsequent test on a different worker
// trips the `debug_assert_eq!` at lines 45-52 (per ARCH §4.3 "Thread
// affinity" line 1499).
//
// TODO(v0.2): if a second signal-touching test binary lands under
// `crates/openapp/tests/`, promote this boilerplate to a shared
// `crates/openapp/tests/common/on_main.rs` module (matches the
// workspace-root variant at `tests/common/on_main.rs`).
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// Phase 0 (`phase-0-shipped`) — the umbrella's first re-exports.
///
/// Per `crates/openapp/src/lib.rs` doc comment §"Phase 0 surface" the
/// P0.13 hello-window card was the first to populate the umbrella
/// re-exports. Every symbol below MUST reach via `use openapp::Y;` from
/// a clean external context — the v0.1 stable boundary is the umbrella
/// alone.
/// Body of [`seam_api_stability_phase_0_surface_reachable`], factored so
/// the Phase-1.9 boundary test (which transitively re-invokes every
/// other sub-test) can call it directly inside its single `on_main`
/// scope — see Pitfall #6 in card P3.15.
fn _body_phase_0_surface_reachable() {
    // Core platform surface (P0.4 / P0.5 / P0.6 / P0.7 / P0.8).
    fn _takes_app<A: openapp::App>(_: &A) {}
    fn _takes_clipboard(_: &openapp::Clipboard) {}
    fn _takes_cursor_icon(_: openapp::CursorIcon) {}
    fn _takes_event_result(_: openapp::EventResult) {}
    fn _takes_file_dialog(_: &openapp::FileDialog) {}
    fn _takes_file_filter(_: &openapp::FileFilter) {}
    fn _takes_ime_state(_: openapp::ImeState) {}
    fn _takes_key(_: openapp::Key) {}
    fn _takes_modifiers(_: openapp::Modifiers) {}
    fn _takes_mouse_button(_: openapp::MouseButton) {}
    fn _takes_next_wake(_: openapp::NextWake) {}
    fn _takes_platform_error(_: &openapp::PlatformError) {}
    fn _takes_ui_event(_: &openapp::UiEvent) {}
    fn _takes_widget_id(_: openapp::WidgetId) {}
    // DELIBERATE public-API surface reduction (NOT a silent removal):
    // `openapp::Window` — the dead platform-owned window wrapper — was
    // deleted because it was never constructed in production (its only
    // constructor returned `Err` unconditionally; `&ActiveEventLoop`, the
    // sole winit path to a real window, is unreachable from a synchronous
    // user constructor). The live user-facing window type is
    // `WindowHandle` (`_takes_window_handle` below), which carries every
    // surviving `Window` method contract. See the windowing
    // spec-conformance reconcile (ARCH §11.1/§11.2) and
    // `docs/architectural_debt.md`.
    fn _takes_window_chrome(_: &openapp::WindowChrome) {}
    fn _takes_window_config(_: &openapp::WindowConfig) {}
    fn _takes_window_handle(_: &openapp::WindowHandle) {}
    fn _takes_window_id(_: openapp::WindowId) {}

    // Geometric primitives (foundational; carried since Phase 0).
    fn _takes_insets(_: openapp::Insets) {}
    fn _takes_point(_: openapp::Point) {}
    fn _takes_rect(_: openapp::Rect) {}
    fn _takes_size(_: openapp::Size) {}

    // Paint surface (Phase 0 P0.9 / P0.10 — `paint::*` module).
    fn _takes_color(_: openapp::Color) {}
    fn _takes_paint(_: &openapp::Paint) {}
    fn _takes_painter(_: &mut dyn openapp::Painter) {}
    fn _takes_paragraph(_: &dyn openapp::paint::Paragraph) {}
    fn _takes_path(_: &openapp::paint::Path) {}
    fn _takes_shadow(_: &openapp::paint::Shadow) {}
    fn _takes_stroke(_: &openapp::paint::Stroke) {}
    fn _takes_stroke_cap(_: openapp::paint::StrokeCap) {}
    fn _takes_stroke_join(_: openapp::paint::StrokeJoin) {}
    fn _takes_image(_: &openapp::paint::Image) {}
    fn _takes_image_paint(_: &openapp::paint::ImagePaint) {}
    fn _takes_linear_gradient(_: &openapp::paint::LinearGradient) {}
    fn _takes_radial_gradient(_: &openapp::paint::RadialGradient) {}
    fn _takes_paint_error(_: &openapp::paint::PaintError) {}
    // `_takes_save_scope` removed — the `SaveScope`/`enter_save` RAII
    // extension hatch was deleted (owner-ruled: zero production consumers,
    // crate-private constructor made it externally un-satisfiable). This is a
    // deliberate surface reduction, tracked like the `_takes_window` removal
    // below and pinned by
    // `openapp-paint/tests/retire_s3_34_savescope_enter_save_hatch.rs`.

    // Use the test helpers to keep them reachable as load-bearing.
    let _ = _takes_app::<NoopApp>;
    let _ = _takes_clipboard;
    let _ = _takes_cursor_icon;
    let _ = _takes_event_result;
    let _ = _takes_file_dialog;
    let _ = _takes_file_filter;
    let _ = _takes_ime_state;
    let _ = _takes_key;
    let _ = _takes_modifiers;
    let _ = _takes_mouse_button;
    let _ = _takes_next_wake;
    let _ = _takes_platform_error;
    let _ = _takes_ui_event;
    let _ = _takes_widget_id;
    // `_takes_window` removed — see the deliberate `openapp::Window`
    // surface-reduction note at the `_takes_*` declarations above.
    let _ = _takes_window_chrome;
    let _ = _takes_window_config;
    let _ = _takes_window_handle;
    let _ = _takes_window_id;
    let _ = _takes_insets;
    let _ = _takes_point;
    let _ = _takes_rect;
    let _ = _takes_size;
    let _ = _takes_color;
    let _ = _takes_paint;
    let _ = _takes_painter;
    let _ = _takes_paragraph;
    let _ = _takes_path;
    let _ = _takes_shadow;
    let _ = _takes_stroke;
    let _ = _takes_stroke_cap;
    let _ = _takes_stroke_join;
    let _ = _takes_image;
    let _ = _takes_image_paint;
    let _ = _takes_linear_gradient;
    let _ = _takes_radial_gradient;
    let _ = _takes_paint_error;
    // `_takes_save_scope` removed — deliberate surface reduction (see above).
}

#[test]
fn seam_api_stability_phase_0_surface_reachable() {
    on_main(_body_phase_0_surface_reachable);
}

/// Minimal `App` impl — doubles as a regression target for the trait
/// signatures (H2 sibling test exercises the broader fixture). Used in
/// the H1 phase-0 reach assertion above.
struct NoopApp;
impl openapp::App for NoopApp {
    fn on_event(
        &mut self,
        _window: openapp::WindowId,
        _event: &openapp::UiEvent,
    ) -> openapp::EventResult {
        openapp::EventResult::Ignored
    }
    fn draw(
        &mut self,
        _window: openapp::WindowId,
        _painter: &mut dyn openapp::Painter,
        _size: openapp::Size,
    ) {
    }
}

/// Phase 1 (`phase-1-shipped`) — reactive primitives + widget surface.
///
/// Per `crates/openapp/src/lib.rs` doc §"Phase 1 surface (P1.14
/// extension)" + §"Phase 1 surface (SA25 umbrella re-export fix —
/// parallel SA24)". The Phase 1 surface added by P1.14 (counter
/// example) and SA25 (post-tag umbrella discipline fold) is below.
/// Body of [`seam_api_stability_phase_1_surface_reachable`], factored
/// for the Phase-1.9 boundary test (Pitfall #6 in card P3.15).
fn _body_phase_1_surface_reachable() {
    // Reactive primitives (P1.1).
    let _: openapp::Signal<i32> = openapp::Signal::new(0);
    let _: openapp::SignalScope = openapp::SignalScope::new();
    let _ = openapp::derived(|| 0_i32);
    fn _takes_effect_handle(_: openapp::EffectHandle) {}
    let _ = _takes_effect_handle;
    // `effect()` constructor.
    fn _effect_callable() {
        let _h: openapp::EffectHandle = openapp::guarded_effect(|| {});
    }
    let _ = _effect_callable;
    // `root_effect()` constructor — the app-lifetime sibling of `effect()`
    // (default-scope-homed). Umbrella-only apps reach it here + via the
    // prelude (asserted in `seam_api_stability_prelude_glob_phase_boundary`),
    // replacing the `effect(..) + std::mem::forget` workaround.
    fn _root_effect_callable() {
        let _h: openapp::EffectHandle = openapp::guarded_root_effect(|| {});
    }
    let _ = _root_effect_callable;

    // Widget trait + multi-window orchestrator (P1.3 / P1.12 / P1.13).
    fn _takes_widget(_: &dyn openapp::Widget) {}
    fn _takes_renderable(_: &dyn openapp::Renderable) {}
    fn _takes_maybe_signal(_: &openapp::MaybeSignal<i32>) {}
    let _ = _takes_widget;
    let _ = _takes_renderable;
    let _ = _takes_maybe_signal;

    // Concrete widget library (P1.8 / P1.9 / P1.10).
    let _: fn() -> openapp::Column = openapp::column;
    let _: fn() -> openapp::Row = openapp::row;
    let _: fn() -> openapp::Container = openapp::container;
    let _ = openapp::spacer;
    let _ = openapp::divider;

    // Style + theme types (P1.7 / P1.10 — SA25).
    let _: openapp::Style = openapp::Style::default();
    fn _takes_computed_style(_: &openapp::ComputedStyle) {}
    let _ = _takes_computed_style;
    let _: openapp::FontStyle = openapp::FontStyle::Italic;
    let _: openapp::FontWeight = openapp::FontWeight::Bold;
    // `ButtonTheme` is gone (a `Theme` is tokens only); the style selector the
    // default packs key off is `ButtonVariant`, under one umbrella name.
    let _: openapp::ButtonVariant = openapp::ButtonVariant::Primary;
    let _ = openapp::divider_horizontal();
    let _ = openapp::divider_vertical();

    // Widget builders (Button / Text / Container / Column / Row +
    // companions). `button` / `text` constructors take an
    // `impl Into<MaybeSignal<String>>` (no explicit generic param);
    // exercise reachability by calling each with a concrete `String`.
    let _: openapp::Button = openapp::button(String::from("ok"));
    let _: openapp::Text = openapp::text(String::from("hi"));
    fn _takes_button(_: &openapp::Button) {}
    fn _takes_text(_: &openapp::Text) {}
    fn _takes_column(_: &openapp::Column) {}
    fn _takes_row(_: &openapp::Row) {}
    fn _takes_container(_: &openapp::Container) {}
    fn _takes_divider(_: &openapp::Divider) {}
    fn _takes_spacer(_: &openapp::Spacer) {}
    fn _takes_click_event(_: &openapp::ClickEvent) {}
    fn _takes_text_align(_: openapp::TextAlign) {}
    // Vertical placement of an editable-text paragraph block — the
    // `.vertical_align(..)` arg shared by TextField + TextArea (default `Top`).
    fn _takes_vertical_align(_: openapp::VerticalAlign) {}
    let _ = _takes_button;
    let _ = _takes_text;
    let _ = _takes_column;
    let _ = _takes_row;
    let _ = _takes_container;
    let _ = _takes_divider;
    let _ = _takes_spacer;
    let _ = _takes_click_event;
    let _ = _takes_text_align;
    let _ = _takes_vertical_align;
    // Reachability of the variants (the enum is `Copy`, so name each).
    let _ = [
        openapp::VerticalAlign::Top,
        openapp::VerticalAlign::Center,
        openapp::VerticalAlign::Bottom,
    ];
}

#[test]
fn seam_api_stability_phase_1_surface_reachable() {
    on_main(_body_phase_1_surface_reachable);
}

/// Phase 1.6 (`phase-1.6-shipped`) — paragraph rendering contract +
/// LaidOutParagraph at the umbrella crate root (P1.6.5).
///
/// `Paragraph` rendering CONTRACT lives in `openapp-paint` (re-exported
/// via `paint::Paragraph`); concrete `LaidOutParagraph` impl lives in
/// `openapp-text` (re-exported at the crate root).
/// Body of [`seam_api_stability_phase_1_6_surface_reachable`], factored
/// for the Phase-1.9 boundary test (Pitfall #6 in card P3.15).
fn _body_phase_1_6_surface_reachable() {
    let _: fn() -> openapp::LaidOutParagraph = openapp::LaidOutParagraph::new_empty;
    fn _takes_paragraph(_: &dyn openapp::paint::Paragraph) {}
    let _ = _takes_paragraph;
}

#[test]
fn seam_api_stability_phase_1_6_surface_reachable() {
    on_main(_body_phase_1_6_surface_reachable);
}

/// Phase 1.8 (`phase-1.8-shipped`) — scroll affordance + window IME +
/// FindBar controller umbrella surface.
/// Body of [`seam_api_stability_phase_1_8_surface_reachable`], factored
/// for the Phase-1.9 boundary test (Pitfall #6 in card P3.15).
fn _body_phase_1_8_surface_reachable() {
    // P1.8.2 — `scroll_area` returns `ScrollArea` directly (no builder).
    let _: fn(openapp::Container) -> openapp::ScrollArea<openapp::Container> = openapp::scroll_area;
    fn _takes_scroll_area(_: &openapp::ScrollArea<openapp::Container>) {}
    fn _takes_scroll_controller(_: &openapp::ScrollController) {}
    let _ = _takes_scroll_area;
    let _ = _takes_scroll_controller;

    // P1.8.3 — `TextFieldHandle` / `TextAreaHandle` (post-SA28).
    let model = openapp::EditHistory::new(openapp::GapBuffer::from("seed"));
    let builder = openapp::text_field(model);
    let _handle: openapp::TextFieldHandle<openapp::EditHistory<openapp::GapBuffer>> =
        builder.handle();

    // P1.8.4 / C-9 — WindowHandle::ime_state() returns ImeStateHandle.
    fn _ime_state(h: &openapp::WindowHandle) -> openapp::ImeStateHandle {
        h.ime_state()
    }
    let _ = _ime_state;

    // P1.8.5 — WindowHandle::find_bar() returns FindBarController.
    fn _find_bar_controller(h: &openapp::WindowHandle) -> openapp::FindBarController {
        h.find_bar()
    }
    let _ = _find_bar_controller;
}

#[test]
fn seam_api_stability_phase_1_8_surface_reachable() {
    on_main(_body_phase_1_8_surface_reachable);
}

/// Phase 2 / SA24 — text editing surface re-exports (P2.2 / P2.4 / P2.5
/// / P2.7 / P2.8 / P2.9 / P2.10).
///
/// SA24 is the "post-Phase-2 ship-defect fix" that landed the missing
/// umbrella `pub use` lines for the text surface; these symbols MUST
/// stay reachable from the umbrella alone (the v0.1 boundary).
/// Body of [`seam_api_stability_phase_2_sa24_surface_reachable`],
/// factored for the Phase-1.9 boundary test (Pitfall #6 in card P3.15).
fn _body_phase_2_sa24_surface_reachable() {
    // P2.7 / P2.8 — TextField / TextArea + builders + handles.
    let model = openapp::EditHistory::new(openapp::GapBuffer::new());
    let _builder: openapp::TextFieldBuilder<openapp::EditHistory<openapp::GapBuffer>> =
        openapp::text_field(model);
    let model2 = openapp::EditHistory::new(openapp::GapBuffer::new());
    let _area_builder: openapp::TextAreaBuilder<openapp::EditHistory<openapp::GapBuffer>> =
        openapp::text_area(model2);
    fn _takes_text_field(_: &openapp::TextField<openapp::EditHistory<openapp::GapBuffer>>) {}
    fn _takes_text_area(_: &openapp::TextArea<openapp::EditHistory<openapp::GapBuffer>>) {}
    fn _takes_text_area_handle(
        _: &openapp::TextAreaHandle<openapp::EditHistory<openapp::GapBuffer>>,
    ) {
    }
    let _ = _takes_text_field;
    let _ = _takes_text_area;
    let _ = _takes_text_area_handle;

    // The context-menu surface is one capability plus live request/defaults and
    // canonical Menu rows.
    fn _takes_menu_request(_: &openapp::MenuRequest) {}
    fn _takes_menu_defaults(_: &openapp::MenuDefaults) {}
    fn _takes_context_menu_wrapper(_: &openapp::ContextMenuWrapper<openapp::Text>) {}
    fn _uses_widget_context_menu() {
        use openapp::WidgetContextMenu;
        let _app = openapp::WidgetApp::new(|| {
            openapp::WidgetApp::root(openapp::text("x").context_menu(|_, defaults| {
                Some(openapp::Menu::new(vec![
                    defaults.item("a", "test.a"),
                    openapp::MenuItem::separator(),
                    openapp::MenuItem::submenu(openapp::MenuDef::new(
                        "more",
                        vec![defaults.item("c", "test.c")],
                    )),
                ]))
            }))
        });
    }
    let _: fn() -> bool = openapp::system_clipboard_has_text;
    let _ = _takes_menu_request;
    let _ = _takes_menu_defaults;
    let _ = _takes_context_menu_wrapper;
    let _ = _uses_widget_context_menu;

    // P2.10 — FindBar.
    let _: fn() -> openapp::FindBarBuilder = openapp::find_bar;
    fn _takes_find_bar(_: &openapp::FindBar) {}
    fn _takes_find_options(_: openapp::FindOptions) {}
    let _: openapp_widget::FindBarFactory = openapp::find_bar_surface;
    let _ = _takes_find_bar;
    let _ = _takes_find_options;

    // P2.2 — model + history + binding traits.
    let _ = openapp::EditHistory::new(openapp::GapBuffer::new());
    fn _takes_text_error(_: &openapp::TextError) {}
    fn _takes_text_model<M: openapp::TextModel>(_: &M) {}
    fn _takes_undoable<M: openapp::UndoableTextModel>(_: &M) {}
    let _ = _takes_text_error;
    let _ = _takes_text_model::<openapp::EditHistory<openapp::GapBuffer>>;
    let _ = _takes_undoable::<openapp::EditHistory<openapp::GapBuffer>>;

    // P2.10 + SA23 — Findable trait + atomic ReplaceAll transaction.
    fn _takes_findable(_: &dyn openapp::Findable) {}
    fn _takes_replace_all_txn(_: openapp::ReplaceAllTransaction) {}
    let _ = _takes_findable;
    let _ = _takes_replace_all_txn;

    // P2.4 — text styling enums.
    fn _takes_text_style(_: openapp::TextStyle) {}
    fn _takes_text_decoration(_: openapp::TextDecoration) {}
    let _ = _takes_text_style;
    let _ = _takes_text_decoration;

    // P2.5 — caret pipeline.
    fn _takes_caret(_: openapp::Caret) {}
    fn _takes_cursor_pos(_: openapp::CursorPos) {}
    let _ = openapp::install_default_text_model_registry_factory;
    let _ = _takes_caret;
    let _ = _takes_cursor_pos;
}

#[test]
fn seam_api_stability_phase_2_sa24_surface_reachable() {
    on_main(_body_phase_2_sa24_surface_reachable);
}

/// Phase 1.9 (`phase-1.9-shipped`) — no NEW umbrella `pub use` lines
/// landed in Phase 1.9 itself (the phase shipped runtime + paint
/// internals + the AP#11 BINDING; user-facing umbrella surface unchanged
/// vs. `phase-1.8-shipped` + SA24/SA25 folds). This test pins the
/// invariant: NO regressions of Phase 0 / 1 / 1.6 / 1.8 / 2 surface
/// across the Phase 1.9 boundary.
#[test]
fn seam_api_stability_phase_1_9_boundary_no_regression() {
    // Per Pitfall #6 in card P3.15: wrap the outer test in a SINGLE
    // `on_main` and call the BODY helpers directly. Calling the
    // `#[test]` wrappers here would re-enter `on_main` from inside the
    // worker thread and deadlock (the worker is single-threaded and
    // already blocked on the outer job's done-channel `recv`).
    on_main(|| {
        _body_phase_0_surface_reachable();
        _body_phase_1_surface_reachable();
        _body_phase_1_6_surface_reachable();
        _body_phase_1_8_surface_reachable();
        _body_phase_2_sa24_surface_reachable();
    });
}

/// Prelude glob still resolves the canonical user-facing surface.
///
/// `use openapp::prelude::*;` is the canonical "minimum import chain
/// for a typical app body." If a future maker drops a name from the
/// prelude, this fails to compile.
#[test]
fn seam_api_stability_prelude_glob_phase_boundary() {
    on_main(|| {
        use openapp::prelude::*;
        fn _smoke() {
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
            // Reactive primitives reach through the prelude glob unqualified:
            // `effect` and its app-lifetime sibling `root_effect` (D3 close +
            // the umbrella-only `root_effect` surfacing).
            let _: EffectHandle = guarded_effect(|| {});
            let _: EffectHandle = guarded_root_effect(|| {});
        }
        let _: fn() = _smoke;
    });
}
