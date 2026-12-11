//! Seam — Type alias / public ID-newtype preservation across phase
//! boundaries (P1.10.8 H3).
//!
//! **Producer:** every public ID newtype + geometric primitive
//! re-exported through `openapp` from a sub-crate.
//! **Consumer:** application code that names `openapp::WidgetId`,
//! `openapp::WindowId`, `openapp::Point`, etc. and threads the value
//! into framework APIs.
//!
//! ## Rule (anti-pattern #14 BINDING)
//!
//! Public type aliases / newtypes preserved across phase boundaries.
//! Each umbrella-re-exported type MUST resolve to its prior canonical
//! sub-crate type — a maker that swaps `pub use openapp_geo::Point`
//! for a new `pub struct Point { ... }` would break downstream users
//! invisibly under `cargo check` (the names match) but at runtime the
//! types differ. This test asserts type *equality* between the
//! umbrella and the canonical home.
//!
//! ## Pattern (no `static_assertions` dep)
//!
//! `static_assertions` is not in the workspace dep set. Per the
//! P1.10.8 card §"Scope discipline" we use the manual fallback:
//! `let _: openapp::WidgetId = openapp_geo::WidgetId::from_raw(...);`
//! — assignment-without-cast forces the umbrella + canonical types to
//! be identical at the type-system level. Same shape via a
//! `fn equality_witness(_: openapp::T) -> sub_crate::T { _ }` for
//! types without a public constructor.
//!
//! ## Strengthens P1.8.7 seam #8
//!
//! Reachability tests (existing + H1) pin the umbrella *names*; this
//! file pins the umbrella *types*. A regression where someone
//! introduces a same-named-but-different `Point` shadowing the geo one
//! is caught HERE, not at user-app upgrade time.

#![forbid(unsafe_code)]

use core::num::NonZeroU64;

// =============================================================================
// 1. Geometric primitives — `openapp::{Point, Size, Rect, Insets}` are
//    `pub use openapp_geo::{...}` per `crates/openapp/src/lib.rs:261`.
// =============================================================================

#[test]
fn seam_api_stability_geo_aliases_resolve_to_openapp_geo() {
    // Each line is a type-equality witness via assignment from one
    // canonical home to the umbrella alias.
    let p_canon: openapp_geo::Point = openapp_geo::Point::default();
    let p_umbrella: openapp::Point = p_canon;
    assert_eq!(p_umbrella, p_canon);

    let s_canon: openapp_geo::Size = openapp_geo::Size::default();
    let s_umbrella: openapp::Size = s_canon;
    assert_eq!(s_umbrella, s_canon);

    let r_canon: openapp_geo::Rect = openapp_geo::Rect::default();
    let r_umbrella: openapp::Rect = r_canon;
    assert_eq!(r_umbrella, r_canon);

    let i_canon: openapp_geo::Insets = openapp_geo::Insets::default();
    let i_umbrella: openapp::Insets = i_canon;
    assert_eq!(i_umbrella, i_canon);
}

// =============================================================================
// 2. WidgetId — `openapp::WidgetId == openapp_geo::WidgetId` (Q41
//    canonical home).
// =============================================================================

#[test]
fn seam_api_stability_widget_id_resolves_to_openapp_geo() {
    // Q41: `WidgetId` lives in `openapp-geo`; `openapp-platform`
    // re-exports; `openapp` re-exports from `openapp-platform`. Both
    // chains MUST resolve to the same canonical type.
    let canonical: openapp_geo::WidgetId =
        openapp_geo::WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let through_umbrella: openapp::WidgetId = canonical;
    let through_platform: openapp_platform::WidgetId = canonical;
    assert_eq!(canonical, through_umbrella);
    assert_eq!(canonical, through_platform);
    // Round-trip through every alias.
    assert_eq!(through_umbrella, through_platform);
}

// =============================================================================
// 3. WindowId — `openapp::WindowId == openapp_platform::WindowId`.
// =============================================================================

#[test]
fn seam_api_stability_window_id_resolves_to_openapp_platform() {
    let canonical: openapp_platform::WindowId = openapp_platform::WindowId::MAIN;
    let through_umbrella: openapp::WindowId = canonical;
    assert_eq!(canonical, through_umbrella);
    // `from_raw` constructor preserved (Phase-0 baseline).
    let id: openapp::WindowId = openapp_platform::WindowId::from_raw(NonZeroU64::new(42).unwrap());
    let raw: NonZeroU64 = id.raw();
    assert_eq!(raw.get(), 42);
}

// =============================================================================
// 4. (retired) `TextModelId` is framework plumbing and is not on the umbrella.
// =============================================================================

// =============================================================================
// 5. Signal-family types — `openapp::Signal<T>`, `openapp::SignalScope`,
//    `openapp::EffectHandle`, `openapp::SignalSetFallback<T>`. These are
//    not type aliases but are re-export newtypes / traits whose canonical
//    home is `openapp_signals`. `ScopeId` / `EffectId` are NOT re-exported
//    through the umbrella in v0.1 (the public Signal handle hides the id);
//    `SignalId` IS re-exported at the umbrella root since P3.10 / Pitfall 9
//    (`crates/openapp/src/lib.rs` — hot-reload signal-scope preservation),
//    and `SignalSetFallback` joined the root + prelude in P4.14.5
//    (deficiency D3 close). H3 pins the types that ARE re-exported.
// =============================================================================

#[test]
fn seam_api_stability_signal_types_resolve_to_openapp_signals() {
    // Signal<T> is a parameterized newtype; equality witness via
    // assignment.
    let canon: openapp_signals::Signal<i32> = openapp_signals::Signal::new(7);
    let through_umbrella: openapp::Signal<i32> = canon.clone();
    assert_eq!(canon.peek(), through_umbrella.peek());

    // SignalScope round-trip.
    let scope_canon: openapp_signals::SignalScope = openapp_signals::SignalScope::new();
    let _scope_umbrella: openapp::SignalScope = scope_canon;
    // EffectHandle: shape-only witness (constructed by `effect()`).
    fn _shape_witness(h: openapp_signals::EffectHandle) -> openapp::EffectHandle {
        h
    }
    let _ = _shape_witness;

    // SignalId IS re-exported at the umbrella root (P3.10 / Pitfall 9);
    // equality witness via assignment from the canonical home. This pins
    // the comment-corrected claim above: the umbrella DOES surface
    // `SignalId`.
    let id_canon: openapp_signals::SignalId = canon.id();
    let _id_umbrella: openapp::SignalId = id_canon;

    // SignalSetFallback runtime witness (P4.14.5 / deficiency D3) — the
    // SAME-trait check that the umbrella re-export is canonical, exercised
    // through a real signal write. The compile-only resolution witnesses
    // live in `seam_api_stability_signal_set_fallback_*` below (which must
    // NOT touch the signals runtime: each #[test] runs on its own thread
    // and the runtime's main-thread sentinel is pinned process-wide to the
    // first toucher — so all runtime-touching openapp-signals assertions
    // are concentrated in THIS one test). A generic bounded on the
    // canonical trait accepts an umbrella-typed value only if the two
    // traits are identical.
    fn same_trait<T: openapp_signals::SignalSetFallback<i32>>(t: &T) {
        t.set(99);
    }
    same_trait(&through_umbrella);
    assert_eq!(through_umbrella.peek(), 99);

    // Prelude `.set()` witness on a NON-`Debug` payload: `.set()` binds to
    // `SignalSetFallback::set` (the inherent `set` exists only for
    // `T: Debug`, P4.7.3), which resolves ONLY because the trait is in the
    // `openapp::prelude` glob. `NotDebug` derives no `Debug`, so a
    // regression that drops the trait from the prelude fails to COMPILE.
    {
        use openapp::prelude::*;
        let nd: Signal<NotDebug> = Signal::new(NotDebug(1));
        nd.set(NotDebug(2));
        assert_eq!(nd.peek().0, 2);
    }
}

// =============================================================================
// 5b. `SignalSetFallback<T>` trait — re-exported at the umbrella ROOT +
//     PRELUDE in P4.14.5 (deficiency D3 close). These are COMPILE-ONLY
//     witnesses (they construct nothing and never touch the signals
//     runtime, so they are safe to run on libtest's per-test thread —
//     the runtime-exercising portion lives in test #5 above):
//
//     (i)  trait-bound type-equality: `fn assert_impl<T:
//          openapp::SignalSetFallback<i32>>()` instantiated with
//          `openapp::Signal<i32>` only compiles if `openapp::Signal`'s
//          `SignalSetFallback` bound resolves to the SAME trait the
//          canonical `openapp_signals::SignalSetFallback` is — i.e. the
//          umbrella re-export is the canonical trait, not a same-named
//          shadow.
//     (ii) prelude resolution: a function body that names `.set()` via the
//          `openapp::prelude::*` glob on a non-`Debug` payload type-checks
//          only when `SignalSetFallback` is in the prelude. The function is
//          never CALLED (constructing a signal would touch the runtime);
//          its mere compilation is the witness.
// =============================================================================

/// Deliberately non-`Debug` payload: forces the `.set()` call in the
/// compile-witness to bind to `SignalSetFallback::set` rather than the
/// `T: Debug` inherent `set` (P4.7.3 split). A `Debug` derive here would
/// silently let the inherent path satisfy the witness even if the prelude
/// re-export regressed. `Clone` is derived (`Signal::peek` requires it)
/// but `Debug` is NOT — the absence of `Debug` is the load-bearing
/// property.
#[derive(Clone)]
struct NotDebug(#[allow(dead_code)] i32);

#[test]
fn seam_api_stability_signal_set_fallback_resolves_to_openapp_signals() {
    // (i) Trait-bound type-equality witness — pure type-level, no runtime
    // touch. Instantiating with `openapp::Signal<i32>` proves the umbrella
    // `SignalSetFallback` is the canonical trait `Signal` implements.
    fn assert_impl<T: openapp::SignalSetFallback<i32>>() {}
    assert_impl::<openapp::Signal<i32>>();

    // (ii) Prelude resolution witness — defined but NOT called, so it
    // never constructs a signal / touches the runtime. It type-checks only
    // when `SignalSetFallback` is reachable via the prelude glob (the
    // inherent `set` is unavailable for the non-`Debug` `NotDebug`).
    #[allow(dead_code)]
    fn prelude_set_resolves(nd: &openapp::Signal<NotDebug>) {
        use openapp::prelude::*;
        nd.set(NotDebug(7));
    }
    // Reference the fn so it is type-checked (not pruned before check).
    let _ = prelude_set_resolves as fn(&openapp::Signal<NotDebug>);
}

// =============================================================================
// 6. Style + theme types — `openapp::{Style, ComputedStyle, FontWeight,
//    FontStyle, ButtonTheme}` resolve to `openapp_style`.
// =============================================================================

#[test]
fn seam_api_stability_style_types_resolve_to_openapp_style() {
    let s_canon: openapp_style::Style = openapp_style::Style::default();
    let s_umbrella: openapp::Style = s_canon.clone();
    assert_eq!(format!("{:?}", s_canon), format!("{:?}", s_umbrella));

    let fw_canon: openapp_style::FontWeight = openapp_style::FontWeight::Bold;
    let fw_umbrella: openapp::FontWeight = fw_canon;
    assert_eq!(fw_canon, fw_umbrella);

    let fs_canon: openapp_style::FontStyle = openapp_style::FontStyle::Italic;
    let fs_umbrella: openapp::FontStyle = fs_canon;
    assert_eq!(fs_canon, fs_umbrella);

    // `ButtonTheme` is gone; the umbrella re-exports the style selector
    // `ButtonVariant` as the same type as the canonical one.
    let bvk_canon: openapp_style::ButtonVariant = openapp_style::ButtonVariant::Primary;
    let _bvk_umbrella: openapp::ButtonVariant = bvk_canon;

    // ComputedStyle: shape-only (no public constructor — built via
    // cascade()).
    fn _shape_witness(c: openapp_style::ComputedStyle) -> openapp::ComputedStyle {
        c
    }
    let _ = _shape_witness;
}

// =============================================================================
// 7. Platform vocab — `openapp::{UiEvent, EventResult, Modifiers,
//    MouseButton, Key, NextWake, CursorIcon, ImeState,
//    PlatformError, WindowConfig, WindowChrome, WindowHandle, Window,
//    Clipboard}`.
//    Each MUST resolve to its `openapp_platform` canonical home.
// =============================================================================

#[test]
fn seam_api_stability_platform_vocab_resolves_to_openapp_platform() {
    fn _e(_: openapp_platform::EventResult) -> openapp::EventResult {
        openapp::EventResult::Ignored
    }
    let _ = _e;

    let mods_canon: openapp_platform::Modifiers = openapp_platform::Modifiers::default();
    let mods_umbrella: openapp::Modifiers = mods_canon;
    assert_eq!(mods_canon, mods_umbrella);

    fn _u(e: openapp_platform::UiEvent) -> openapp::UiEvent {
        e
    }
    fn _mb(b: openapp_platform::MouseButton) -> openapp::MouseButton {
        b
    }
    fn _k(k: openapp_platform::Key) -> openapp::Key {
        k
    }
    fn _nw(n: openapp_platform::NextWake) -> openapp::NextWake {
        n
    }
    fn _ci(c: openapp_platform::CursorIcon) -> openapp::CursorIcon {
        c
    }
    fn _ime(s: openapp_platform::ImeState) -> openapp::ImeState {
        s
    }
    fn _pe(e: openapp_platform::PlatformError) -> openapp::PlatformError {
        e
    }
    fn _wc(c: openapp_platform::WindowConfig) -> openapp::WindowConfig {
        c
    }
    fn _wch(c: openapp_platform::WindowChrome) -> openapp::WindowChrome {
        c
    }
    let _ = (_u, _mb, _k, _nw, _ci, _ime, _pe, _wc, _wch);
}

// =============================================================================
// 8. Paint primitives — `openapp::paint::*` resolve to `openapp_paint`.
// =============================================================================

#[test]
fn seam_api_stability_paint_types_resolve_to_openapp_paint() {
    let c_canon: openapp_paint::Color = openapp_paint::Color::rgb(0xFF, 0xFF, 0xFF);
    let c_umbrella: openapp::Color = c_canon;
    assert_eq!(c_canon, c_umbrella);

    fn _paint(p: openapp_paint::Paint) -> openapp::Paint {
        p
    }
    fn _path(p: openapp_paint::Path) -> openapp::paint::Path {
        p
    }
    fn _shadow(s: openapp_paint::Shadow) -> openapp::paint::Shadow {
        s
    }
    fn _stroke(s: openapp_paint::Stroke) -> openapp::paint::Stroke {
        s
    }
    fn _scap(s: openapp_paint::StrokeCap) -> openapp::paint::StrokeCap {
        s
    }
    fn _sjoin(s: openapp_paint::StrokeJoin) -> openapp::paint::StrokeJoin {
        s
    }
    fn _img(i: openapp_paint::Image) -> openapp::paint::Image {
        i
    }
    fn _imgp(i: openapp_paint::ImagePaint) -> openapp::paint::ImagePaint {
        i
    }
    fn _lg(g: openapp_paint::LinearGradient) -> openapp::paint::LinearGradient {
        g
    }
    fn _rg(g: openapp_paint::RadialGradient) -> openapp::paint::RadialGradient {
        g
    }
    fn _pe(e: openapp_paint::PaintError) -> openapp::paint::PaintError {
        e
    }
    let _ = (_paint, _path, _shadow, _stroke, _scap, _sjoin);
    let _ = (_img, _imgp, _lg, _rg, _pe);
}

// =============================================================================
// 9. Text-surface types (P2.4 / P2.5 / SA24) — `openapp::{TextStyle,
//    TextDecoration, EditHistory, TextError, ReplaceAllTransaction,
//    LaidOutParagraph, Caret, CursorPos}`.
// =============================================================================

#[test]
fn seam_api_stability_text_surface_resolves_to_openapp_text() {
    fn _ts(t: openapp_text::TextStyle) -> openapp::TextStyle {
        t
    }
    fn _td(t: openapp_text::TextDecoration) -> openapp::TextDecoration {
        t
    }
    fn _eh(
        e: openapp_text::EditHistory<openapp_text::GapBuffer>,
    ) -> openapp::EditHistory<openapp_text::GapBuffer> {
        e
    }
    fn _te(e: openapp_text::TextError) -> openapp::TextError {
        e
    }
    fn _rat(r: openapp_text::ReplaceAllTransaction) -> openapp::ReplaceAllTransaction {
        r
    }
    fn _lop(l: openapp_text::LaidOutParagraph) -> openapp::LaidOutParagraph {
        l
    }
    fn _caret(c: openapp_text::Caret) -> openapp::Caret {
        c
    }
    fn _cp(c: openapp_text::CursorPos) -> openapp::CursorPos {
        c
    }
    let _ = (_ts, _td, _eh, _te, _rat, _lop, _caret, _cp);
}

// =============================================================================
// 10. Widget surface — `openapp::{Widget, Renderable, MaybeSignal,
//     WidgetApp}` resolve to `openapp_widget`.
// =============================================================================

#[test]
fn seam_api_stability_widget_surface_resolves_to_openapp_widget() {
    let m_canon: openapp_widget::MaybeSignal<i32> = openapp_widget::MaybeSignal::from(7);
    let m_umbrella: openapp::MaybeSignal<i32> = m_canon;
    // MaybeSignal doesn't impl PartialEq for arbitrary T; assert via
    // peek-style.
    let _ = m_umbrella;

    fn _w<W: openapp_widget::Widget>(_: &W) {}
    fn _w2<W: openapp::Widget>(_: &W) {}
    fn _r<R: openapp_widget::Renderable>(_: &R) {}
    fn _r2<R: openapp::Renderable>(_: &R) {}
    let _ = (_w::<openapp::Button>, _w2::<openapp::Button>);
    let _ = (_r::<openapp::Button>, _r2::<openapp::Button>);
}
