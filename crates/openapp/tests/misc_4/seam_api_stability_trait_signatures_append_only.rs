//! Seam — Trait method-signature stability across phase boundaries
//! (P1.10.8 H2).
//!
//! **Producer:** `Widget`, `Painter`, `Paragraph`, `Findable`, `App`
//! trait surface in their respective sub-crates.
//! **Consumer:** application-side `impl Trait for Type` writers — every
//! signature pinned below MUST stay callable as documented.
//!
//! ## Rule (anti-pattern #14 BINDING)
//!
//! Trait method signatures are **append-only across phase boundaries**.
//! A method may gain `#[deprecated]` in phase N + be removed in phase
//! N+2; renames, removals, generic-parameter additions, associated-
//! type additions, and trait-bound additions are all signature-breaking
//! and MUST go through the explicit deprecation cycle. This test
//! catches signature-breaking changes structurally — the fixture below
//! implements each canonical trait with the documented signatures, and
//! a regression fails compilation.
//!
//! ## Baseline
//!
//! Per the P1.10.8 card §"Scope discipline" and the P1.10.8 INDEX
//! H2 spec (lines 607-613): "if no historic-snapshot exists, use the
//! current trait signatures (post-`phase-1.9-shipped`) as the baseline;
//! assert future maker changes are append-only." The fixture below
//! pins the post-`phase-1.9-shipped` (+ post-SA48/49/50/51) baseline.
//!
//! ## What this catches that the existing tests do NOT
//!
//! - `crates/openapp-paint/src/painter.rs::tests::painter_trait_is_object_safe`
//!   witnesses object-safety + the `with_save<R: Sized>` bound. It does
//!   NOT enumerate every method. If a future maker renames
//!   `fill_rect` → `paint_rect`, that test still passes (NoopPainter is
//!   a fresh impl in the same commit). `Painter` is sealed (policy P2), so
//!   section 2 pins only its call surface.
//! - `seam_umbrella_reachability.rs` and the H1 sibling pin
//!   reachability — they assert the type names exist. They do NOT
//!   assert method signatures.
//! - Existing impl crates have their own `impl Widget for Button { ... }`
//!   bodies which trivially compile. The point of this fixture is to
//!   add a SECOND independent impl with a DIFFERENT load-bearing
//!   signature shape so a maker's "tweak the trait + tweak the prod
//!   impl in the same commit" cannot land silently.

#![forbid(unsafe_code)]

// ST-1 RE-BASELINE (owner-sanctioned, §14.1-style conformance flip):
// the three `Painter` stroke methods gained a trailing `stroke: &Stroke`
// param (ARCH §3.4 — one blessed path, no `_with` twins). Per anti-pattern
// #14 this is a signature-breaking change; it is an INTENTIONAL re-baseline
// (the doc §3.4 trait itself is reconciled in the follow-on doc PR), landed
// in the same commit that threads Stroke through the trait — NOT a smuggled
// tweak. The `BaselinePainter` stroke signatures below are updated in
// lockstep to the new post-ST-1 baseline.
//
// ST-2 RE-BASELINE (owner-sanctioned, §14.1-style conformance flip):
// `Widget::style(&self) -> Option<&Style>` is RENAMED to
// `Widget::style_override(&self) -> Option<&Style>` (with_theme SPEC rev 2
// §Q10/§B1/AMEND-5, card C2). The reader collided with the trait-provided
// `Styleable::style(self, Style)` consuming builder once the per-widget
// inherent slot builders are deleted (E0034 multi-candidate ambiguity — SPEC
// V4); the rename is load-bearing, not cosmetic. Per anti-pattern #14 this is
// a signature-breaking change; it is an INTENTIONAL re-baseline (the doc
// ARCH §3.2 trait listing is reconciled in the follow-on doc PR), landed in
// the same commit that renames the trait method across the whole reader
// surface — NOT a smuggled tweak. The `BaselineWidget` `style` comment +
// the `dyn_w.style_override()` default-surface assertion below are updated in
// lockstep to the new post-ST-2 baseline.
//
// ST-3 RE-BASELINE (owner-sanctioned — the owner's dead-public-API rule,
// applied by the style-axes coordinator's ruling on card
// `container-opacity`): `Widget::style_override(&self) -> Option<&Style>` is
// REMOVED. After group opacity became the reactive `Styled::opacity` property
// it had no production implementor; every per-node style declaration goes
// through the REQUIRED `Widget::style_properties(&self) -> Option<&StyleProps>`
// (already pinned by `BaselineWidget` below). The framework is unreleased, so
// the removal skips the deprecation cycle; the ARCH §3.2 trait listing is
// reconciled in the follow-on doc PR. Landed in the same commit that deletes
// the method and re-points every implementor — NOT a smuggled tweak. The
// `BaselineWidget` comment + the default-surface assertion below are updated
// in lockstep: `style_properties()` (declared `None`) replaces it.
use openapp::paint::Paragraph;
use openapp::Painter;

use openapp::{
    App, EventResult, FindMatch, FindOptions, Findable, NextWake, ReplaceAllTransaction, Size,
    UiEvent, Widget, WindowConfig, WindowHandle, WindowId,
};

// `LayoutCtx` / `PaintCtx` / `EventCtx` / `Affine` /
// `BoxConstraints` are intentionally NOT re-exported through the
// umbrella in v0.1 (see `crates/openapp/src/lib.rs`); the H2 fixture
// pins their signatures via the sub-crate paths. If a future maker
// promotes them to the umbrella, change here AND keep the sub-crate
// path callable as a pinned alias.
use openapp_geo::Affine;

use openapp_widget::{PaintCtx, Renderable};

// =============================================================================
// 1. App trait — `phase-0-shipped` baseline (P0.6).
// =============================================================================

/// Phase-0 baseline `App` impl. Every signature below MUST stay
/// callable as written; future signature-breaking changes (rename,
/// generic-parameter, return-type swap) trip a compile error here.
struct BaselineApp;

impl App for BaselineApp {
    // P0.6 baseline.
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, _window: WindowId, _painter: &mut dyn Painter, _size: Size) {}

    // Default-impl methods: re-state the documented default signatures
    // so a regression that drops the default would be caught here too.
    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Idle
    }

    fn create_window(&mut self, _config: WindowConfig) -> WindowId {
        WindowId::MAIN
    }

    fn on_window_close(&mut self, _window: WindowId) -> bool {
        true
    }

    // P1.13-fix1 + P2.6.1 SA21: `&WindowHandle` fourth parameter.
    fn window_created(&mut self, _id: WindowId, _config: &WindowConfig, _handle: &WindowHandle) {}
}

#[test]
fn seam_api_stability_app_trait_baseline_compiles() {
    let mut app = BaselineApp;
    // Object-safe: dyn dispatch through `&mut dyn App` MUST stay
    // callable for the runtime.
    let dyn_app: &mut dyn App = &mut app;
    assert_eq!(
        dyn_app.about_to_wait().is_idle_for_test(),
        NextWake::Idle.is_idle_for_test(),
        "App::about_to_wait default signature regressed"
    );
    assert!(
        dyn_app.on_window_close(WindowId::MAIN),
        "App::on_window_close default signature regressed"
    );
}

trait IsIdleForTest {
    fn is_idle_for_test(&self) -> bool;
}
impl IsIdleForTest for NextWake {
    fn is_idle_for_test(&self) -> bool {
        matches!(self, NextWake::Idle)
    }
}

// =============================================================================
// 2. Painter trait — `phase-0-shipped` baseline (P0.9 / P0.10) +
//    `phase-1.9-shipped` extensions (P1.8.8 outcome-trace counters
//    + P1.9.3 cache-aware variant).
// =============================================================================

// API heat 3 lane T (policy P2, relaxed by owner ruling 2026-10-23):
// `Painter` is SEALED. No application writes `impl Painter`, so there is no
// outside impl signature to pin and the framework changes the trait freely.
// What an app relies on is the CALL surface through `&mut dyn Painter`,
// pinned below without an impl.

#[test]
fn seam_api_stability_painter_trait_call_surface_object_safe() {
    // Object-safety: if a future maker drops the `where Self: Sized`
    // bound from `with_save<R>` OR adds a generic param to any other
    // method, this coercion fails to compile.
    let _calls = |p: &mut dyn Painter| {
        p.save();
        p.restore();
        // The P1.8.8 outcome-trace defaults (introduced in
        // `phase-1.8-shipped`).
        (
            p.glyph_count_since_frame_start(),
            p.fill_pixel_count_since_frame_start(),
        )
    };
    let _boxed: Option<Box<dyn Painter>> = None;
}

// =============================================================================
// 3. Paragraph trait — `phase-1.6-shipped` baseline (P1.6.5) + P1.8.8
//    glyph_count + P2.1 cache_key.
// =============================================================================

// api Q (policy P2): `Paragraph` is SEALED by openapp-paint's hidden seal
// module (`__private::ParagraphSeal`); only the paint and text crates
// implement it. What an app relies on is the CALL surface through
// `&dyn Paragraph`, pinned below without an impl.

#[test]
fn seam_api_stability_paragraph_trait_baseline_object_safe() {
    // Object-safety and the phase-1.6 / P1.8.8 / P2.1 call surface: a
    // renamed or generic method fails this coercion at compile time.
    let _calls = |p: &dyn Paragraph| -> (Size, u32, bool) {
        (p.intrinsic_size(), p.glyph_count(), p.cache_key().is_none())
    };
    let _boxed: Option<Box<dyn Paragraph>> = None;
}

// =============================================================================
// 4. Findable trait — `phase-2-shipped` baseline (P2.7 / P2.10 + SA19
//    #10 atomic Replace-All transaction).
// =============================================================================

struct BaselineFindable;

// findable-v2 pre-v0.1 amendment, blessed (Card C1): `find` now yields
// `Vec<FindMatch>` (opaque anchors); `highlight_match` / `scroll_to` /
// `clear_find_highlights` became DEFAULTED no-ops (so the baseline supplies
// only `find`), and `replace`'s anchor param is `FindMatch`. This is the ONE
// deliberate append-only-baseline amendment for the contract reshape.
impl Findable for BaselineFindable {
    fn find(&self, _query: &str, _opts: FindOptions) -> Vec<FindMatch> {
        Vec::new()
    }
    // highlight_match / scroll_to / clear_find_highlights: defaulted no-ops.
    // replace: default returns false.
    // begin_replace_all_transaction: default ReplaceAllTransaction::noop().
    // commit_replace_all_transaction: default no-op.
}

#[test]
fn seam_api_stability_findable_trait_baseline_object_safe() {
    let f = BaselineFindable;
    let dyn_f: &dyn Findable = &f;
    assert!(dyn_f.find("anything", FindOptions::default()).is_empty());
    // Default `replace` is `false` — read-only widgets keep this.
    assert!(!dyn_f.replace(FindMatch::bytes(0..0), "x"));
    let txn: ReplaceAllTransaction = dyn_f.begin_replace_all_transaction();
    dyn_f.commit_replace_all_transaction(txn);
}

// =============================================================================
// 5. Widget trait — `phase-1-shipped` baseline + Phase 2 hidden hooks.
//
// `Widget: Renderable + std::any::Any` (P2.10 supertrait
// extension per the P2.10 atomic ARCH §3.2 + §9.9 fold). The baseline
// fixture below MUST satisfy every required method. Default-impl
// methods are NOT overridden so the default signatures are pinned via
// the trait's own bytes.
// =============================================================================

struct BaselineWidget;

impl Renderable for BaselineWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}

impl Widget for BaselineWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // children: default no children.
    // accessibility: default None.
    // transform: default Affine::IDENTITY.
    // type_name: default std::any::type_name.
    // register_children: default no-op (first-class declarative
    //   insert-time method; folds the former register-children hook).
    // register_text_model: default no-op (first-class declarative
    //   insert-time method; folds the former __register_text_model hook).
    // register_findable: default None (first-class; folds in the
    //   former __findable_id getter — takes &mut dyn FindableRegistry +
    //   the canonical WidgetId, keyed at register time, no placeholder).
    // widget_id_sink: default None (first-class declarative insert-time
    //   accessor; folds the former __bind_widget_id hook — returns a
    //   borrow of the widget's Cell<Option<WidgetId>> the arena fills).
    // __ime_text_model_token: default None.
    // __ime_caret_set_position: default no-op.
}

#[test]
fn seam_api_stability_widget_trait_baseline_object_safe() {
    let w = BaselineWidget;
    let dyn_w: &dyn Widget = &w;
    // Default surface assertions:
    let mut out = Vec::new();
    dyn_w.children(&mut out);
    assert!(out.is_empty());
    assert!(dyn_w.style_properties().is_none());
    assert!(dyn_w.accessibility().is_none());
    assert_eq!(
        dyn_w
            .mapping()
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::default()
            )
            .transform,
        Affine::IDENTITY
    );
    // type_name returns a non-empty string for a concrete type.
    assert!(!dyn_w.type_name().is_empty());
    // Hidden hooks default surface (Q49 binding).
    // findable-v2 (Card C2) APPEND: `as_findable` — the object-safe
    // first-class `Findable` resolution reach that supersedes the erased
    // `register_findable` + downcast-bridge dance (now that `Findable`
    // lives in `openapp-widget`, moved down from `openapp-text`). Default
    // `None` for a non-Findable leaf. Pinned via the documented
    // `(&self) -> Option<&dyn Findable>` signature so a future
    // rename/removal fails to compile here.
    {
        let f: Option<&dyn openapp_widget::Findable> = dyn_w.as_findable();
        assert!(f.is_none());
    }
    // findable-v2 (Card C4) APPEND: `find_participation` — the page-scope
    // find opt-out knob. Card C4 flips ⌘F to opt-out (every visible widget is
    // findable by default: precise via `as_findable`, else via an engine
    // fallback synthesized from the widget's accessible text). A widget returns
    // `FindParticipation::Excluded` to be skipped entirely by the page walk
    // (secret inputs, the find bar's own fields, or any `.find_exclude()`
    // widget). Pinned via the documented `(&self) -> FindParticipation`
    // signature so a future rename/removal fails to compile here. The leaf
    // default is `Auto` (participate).
    {
        let p: openapp_widget::FindParticipation = dyn_w.find_participation();
        assert_eq!(p, openapp_widget::FindParticipation::Auto);
    }
    // Outside readers hold a publication.
    {
        let publication = openapp::IdPublication::new();
        let reader: openapp::ReadSignal<Option<openapp_geo::WidgetId>> = publication.read_only();
        assert_eq!(reader.peek(), None);
    }
    // Any supertrait upcast resolves through the vtable.
    let any_ref: &dyn std::any::Any = dyn_w as &dyn ::std::any::Any;
    assert!(any_ref.downcast_ref::<BaselineWidget>().is_some());
}

// =============================================================================
// 6. Compile-time witnesses — name-only, no body. These ensure
//    typedefs and supertrait bounds are also pinned across phases.
// =============================================================================

/// Compile-only witness: `Widget: Any` supertrait (P2.10 binding) is
/// preserved. If a future maker drops the supertrait, this fails to
/// compile.
#[allow(dead_code)]
fn _widget_any_supertrait_pinned<W: Widget>() {
    fn _takes_any<A: std::any::Any + ?Sized>(_: &A) {}
    fn _coerce<W: Widget>(w: &W) {
        // upcast through the Any supertrait — the canonical post-Q49 path.
        _takes_any(w as &dyn ::std::any::Any);
    }
    let _ = _coerce::<W>;
}

/// The paragraph construction seam is object-safe and foreign-free.
#[allow(dead_code)]
fn _paragraph_record_signature_pinned() {
    fn shape(p: &dyn Paragraph, recorder: &mut openapp::paint::ParagraphRecorder) {
        p.record(recorder);
    }
    let _ = shape;
}

/// Compile-only witness: `Painter::with_save<R>` retains its `where
/// Self: Sized` bound (load-bearing for object-safety per ARCH §3.4).
#[allow(dead_code)]
fn _painter_with_save_sized_bound_pinned<P: Painter>() {
    fn _call<P: Painter>(p: &mut P) {
        p.with_save(|_| ());
    }
    let _ = _call::<P>;
}
