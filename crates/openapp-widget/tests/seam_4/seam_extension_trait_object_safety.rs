//! Seam — Trait object-safety regression suite (P1.10.5 E5).
//!
//! **Producer:** every public trait in the v0.1 framework — [`Painter`]
//! (`openapp-paint`), [`Paragraph`] (`openapp-paint`), [`Widget`] /
//! [`Renderable`] (`openapp-widget`), `Findable`
//! (`openapp-text`), `App` (`openapp-platform`), `Subscriber`
//! (`openapp-trace`), and the visible trait surface used by user code.
//! **Consumer:** any third-party `impl Trait` writer who stores trait
//! objects (`Box<dyn Trait>`, `&dyn Trait`, `&mut dyn Trait`) — the
//! canonical v0.1 callers (`Box<dyn Widget>` in the arena, `Box<dyn
//! Painter>` for window-painter storage, `Box<dyn Subscriber + Send>`
//! for the trace slot) all rely on object-safety.
//!
//! ## Rule (extends `painter_trait_is_object_safe`)
//!
//! Every public trait that v0.1 uses through trait-object dispatch
//! MUST stay object-safe across phase boundaries. The regression
//! guard for each trait is a `let _: Box<dyn TraitName> = ...;`
//! construction PLUS a representative method call through the dyn
//! reference. If a future maker drops `Self: Sized` from a method's
//! `where` clause, adds a generic parameter, or adds a `Self`-typed
//! return value, the construction below fails to compile.
//!
//! Sister to `crates/openapp/tests/misc_4/seam_api_stability_trait_signatures_append_only.rs`
//! (H2) — H2 pins SIGNATURES; this file pins OBJECT-SAFETY. A trait
//! can be signature-preserved but lose object-safety (e.g., by adding
//! `fn other_method<T>(&self, t: T)` with no `where Self: Sized`), and
//! vice versa.
//!
//! ## v0.1 trait roster (ordered by crate dependency depth)
//!
//! - **`openapp-paint`** — [`Painter`] (canonical witness — extends
//!   the existing `painter_trait_is_object_safe` test); [`Paragraph`]
//!   (consumed by `Painter::draw_paragraph`).
//! - **`openapp-widget`** — [`Widget`] (the arena's `Box<dyn Widget>`
//!   storage requires object-safety); [`Renderable`] (Widget
//!   supertrait); [`FindBarOverlay`] (Box-stored in `Runtime::find_bar`).
//! - **`openapp-text`** — [`Findable`] (downcast-target of `Widget`'s
//!   `Any` supertrait); [`TextModel`] (boxed for the registry).
//! - **`openapp-platform`** — [`App`] (the runtime stores
//!   `&mut dyn App` — every `Box<dyn App>` user app starts here).
//! - **`openapp-trace`** — [`Subscriber`] (the global slot stores
//!   `Box<dyn Subscriber + Send>`; if `Subscriber` lost object-safety,
//!   the entire trace surface would fail to compile).
//!
//! ## What this catches that other tests do NOT
//!
//! - `crates/openapp-paint/src/painter.rs::tests::painter_trait_is_object_safe`
//!   witnesses ONLY `Painter`. This file extends to ALL public traits.
//! - H2 (`seam_api_stability_trait_signatures_append_only.rs`) asserts
//!   each trait's SIGNATURE shape via a baseline impl. It does NOT
//!   exercise `Box<dyn Trait>` construction for traits other than the
//!   pinned five (and even for those, witnesses via `&dyn` coercion
//!   only — not boxed). E5 adds the Box-of-dyn witness which is the
//!   load-bearing storage pattern in v0.1 (arena, painter slot,
//!   subscriber slot, find_bar slot).
//! - Object-safety is a property of the trait definition; signature-
//!   preserving changes that violate object-safety compile cleanly at
//!   the trait crate but break downstream code. E5 lives in
//!   `openapp-widget/tests/` (rather than `openapp-paint/tests/` as
//!   the P1.10.5 INDEX file-placement directive nominally suggests)
//!   because `openapp-paint` does NOT depend on `openapp-text` /
//!   `openapp-platform` / `openapp-trace`, so the trait crates' dyn
//!   coercions cannot be witnessed there. `openapp-widget` already
//!   has every other trait crate as a (dev-)dep, so the coercion
//!   site is downstream of every trait's definition site here. E1
//!   (Painter contract) remains in `openapp-paint/tests/` because
//!   it scoped to the paint crate's own surface.
//!
//! ## Sub-test surface
//!
//! Five sub-tests, one per crate, each asserting object-safety for
//! every public trait declared in that crate. Sub-test failures are
//! grouped by crate to make the blast-radius readable.

#![forbid(unsafe_code)]

// ───────────────────────────────────────────────────────────────────
// Imports — pull every trait under test from its canonical crate path.
// ───────────────────────────────────────────────────────────────────

use openapp_paint::{Painter, Paragraph};

// ───────────────────────────────────────────────────────────────────
// 1. `openapp-paint` traits — Painter + Paragraph.
// ───────────────────────────────────────────────────────────────────

/// Stub paragraph used as a dyn target. Object-safety witnesses for
/// `Paragraph` use this struct as the concrete impl behind the dyn
/// reference.
struct E5StubParagraph;
impl openapp_paint::__private::ParagraphSeal for E5StubParagraph {}
impl Paragraph for E5StubParagraph {
    fn intrinsic_size(&self) -> openapp_geo::Size {
        openapp_geo::Size::default()
    }
    fn record(&self, _: &mut openapp_paint::ParagraphRecorder) {}
}

use openapp_paint::test_support::mock::MockPainter;
#[test]
fn e5_paint_crate_traits_are_object_safe() {
    // ── `Painter` — extends the existing painter_trait_is_object_safe
    //    witness with the additional Box<dyn Painter> shape (the
    //    canonical v0.1 storage in `WindowPainterState`'s
    //    feature-gated slot is also Box<dyn Painter>-shaped at the
    //    trait surface, even though the concrete is SkiaPainter). ──
    let mut p = MockPainter::default();
    let dyn_p: &mut dyn Painter = &mut p;
    // Representative method call through the dyn reference.
    dyn_p.save();
    dyn_p.restore();

    let boxed_p: Box<dyn Painter> = Box::new(MockPainter::default());
    // Witness the move into a Box<dyn Painter> (canonical storage shape).
    drop(boxed_p);

    // ── `Paragraph` — used through &dyn Paragraph at the
    //    `Painter::draw_paragraph` call site, and Arc<dyn Paragraph>
    //    at the `Painter::draw_paragraph_cached` call site. Both
    //    need object-safety. ──
    let para = E5StubParagraph;
    let dyn_para: &dyn Paragraph = &para;
    let _ = dyn_para.intrinsic_size();

    let boxed_para: Box<dyn Paragraph> = Box::new(E5StubParagraph);
    let arc_para: std::sync::Arc<dyn Paragraph> = std::sync::Arc::new(E5StubParagraph);
    // Representative method call through Arc<dyn Paragraph>.
    let _ = arc_para.intrinsic_size();
    drop(boxed_para);
    drop(arc_para);
}

// ───────────────────────────────────────────────────────────────────
// 2. `openapp-widget` traits — Widget / Renderable /
//    FindBarOverlay.
// ───────────────────────────────────────────────────────────────────

use openapp_geo::{Size, WidgetId};
use openapp_platform::event::{EventResult, UiEvent};
use openapp_widget::{FindBarOverlay, PaintCtx, Renderable, Widget, WidgetArena};

struct E5StubWidget;

impl Renderable for E5StubWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for E5StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

struct E5StubFindBarOverlay;

impl FindBarOverlay for E5StubFindBarOverlay {
    fn find_next(&mut self, _: &WidgetArena) {}
    fn find_previous(&mut self, _: &WidgetArena) {}
    fn toggle_replace_mode(&mut self) {}
    fn dismiss(&mut self, _: &WidgetArena) {}
    fn set_search_query(&mut self, _: &WidgetArena, _: &str) {}
    fn current_search_query(&self) -> String {
        String::new()
    }
    fn match_counter_label(&self) -> String {
        String::new()
    }
    fn replace_all(&mut self, _: &WidgetArena, _: &str, _: &str) -> usize {
        0
    }
    fn current_match_index_for_test(&self) -> Option<usize> {
        None
    }
    fn match_count_for_test(&self) -> usize {
        0
    }

    fn hit_test_click(
        &mut self,
        _direction: openapp_geo::LayoutDirection,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> bool {
        false
    }
    fn wants_dismiss(&mut self) -> bool {
        false
    }
    fn apply_pending_action(&mut self, _: &WidgetArena) -> bool {
        false
    }
}

#[test]
fn e5_widget_crate_traits_are_object_safe() {
    // ── `Widget` — canonical Box<dyn Widget> storage shape (arena).
    let w = E5StubWidget;
    let dyn_w: &dyn Widget = &w;
    // Witness the supertrait Any dispatch through dyn (P2.10 binding).
    let _: &dyn std::any::Any = dyn_w as &dyn ::std::any::Any;
    // Representative method call through &dyn Widget.
    let mut children_out: Vec<WidgetId> = Vec::new();
    dyn_w.children(&mut children_out);
    assert!(children_out.is_empty());

    let boxed_w: Box<dyn Widget> = Box::new(E5StubWidget);
    drop(boxed_w);

    // ── `Renderable` (supertrait of Widget) — object-safe in isolation.
    let r = E5StubWidget;
    let dyn_r: &dyn Renderable = &r;
    let _ = dyn_r;
    let boxed_r: Box<dyn Renderable> = Box::new(E5StubWidget);
    drop(boxed_r);

    // ── The former `Interactive` methods are now folded onto `Widget`
    //    (CARD F1) as DEFAULTED methods — they stay dispatchable through
    //    `&dyn Widget` (witnessed here via the vtable).
    let _ = dyn_w.is_focusable();

    // ── `FindBarOverlay` — canonical Box<dyn FindBarOverlay> storage
    //    shape (Runtime::find_bar slot).
    let mut overlay = E5StubFindBarOverlay;
    let dyn_overlay: &mut dyn FindBarOverlay = &mut overlay;
    let arena = WidgetArena::new();
    dyn_overlay.dismiss(&arena);
    assert_eq!(dyn_overlay.match_count_for_test(), 0);
    // phase6.7 (Card 2) — the new DEFAULTED replace-mode methods stay
    // object-safe (no generics / no `Self`-by-value), dispatchable through
    // `&mut dyn` / `&dyn`. The `E5StubFindBarOverlay` does NOT override them, so
    // these calls also witness the defaults are callable through the vtable.
    assert!(!dyn_overlay.replace_one(&arena));
    assert_eq!(dyn_overlay.overlay_replace_field_id(), None);
    let dyn_overlay_ref: &dyn FindBarOverlay = &overlay;
    assert!(dyn_overlay_ref
        .overlay_replace_field_rect(
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::space::Rect::<openapp_geo::space::Committed> {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: openapp_geo::Size {
                    width: 1.0,
                    height: 1.0
                },
            }
        )
        .is_none());

    let boxed_overlay: Box<dyn FindBarOverlay> = Box::new(E5StubFindBarOverlay);
    drop(boxed_overlay);
}

// ───────────────────────────────────────────────────────────────────
// 3. `openapp-text` traits — Findable.
//
// Note: `TextModel` is exposed through the umbrella, but the registry
// stores it behind `Box<dyn Any>` per the Layer-4-vs-Layer-6 erasure
// (see `crates/openapp-widget/src/text_registry.rs`); the dyn-`Any`
// storage means TextModel's own object-safety is NOT load-bearing for
// the registry path. The `TextModel` object-safety witness lives in
// H2 (signature pin) — extending it here would duplicate the H2
// fixture without adding load-bearing coverage. We include `Findable`
// because the FindBar bridges through `&dyn Findable` (the canonical
// downcast target of `Widget`'s `Any` supertrait).
// ───────────────────────────────────────────────────────────────────

use openapp_text::{FindMatch, FindOptions, Findable, ReplaceAllTransaction};

struct E5StubFindable;
impl Findable for E5StubFindable {
    fn find(&self, _: &str, _: FindOptions) -> Vec<FindMatch> {
        Vec::new()
    }
    // findable-v2: highlight_match / scroll_to / clear_find_highlights default.
}

#[test]
fn e5_text_crate_traits_are_object_safe() {
    // ── `Findable` — bridged via Widget→Any→Findable in the canonical
    //    FindBar plumbing. Stored behind `&dyn Findable` after the
    //    downcast.
    let f = E5StubFindable;
    let dyn_f: &dyn Findable = &f;
    assert!(dyn_f.find("query", FindOptions::default()).is_empty());
    assert!(!dyn_f.replace(FindMatch::bytes(0..0), "x"));
    let txn: ReplaceAllTransaction = dyn_f.begin_replace_all_transaction();
    dyn_f.commit_replace_all_transaction(txn);

    let boxed_f: Box<dyn Findable> = Box::new(E5StubFindable);
    drop(boxed_f);
}

// ───────────────────────────────────────────────────────────────────
// 4. `openapp-platform` traits — App.
// ───────────────────────────────────────────────────────────────────

use openapp_platform::{App, NextWake, WindowConfig, WindowHandle, WindowId};

struct E5StubApp;
impl App for E5StubApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
}

#[test]
fn e5_platform_crate_traits_are_object_safe() {
    // ── `App` — the runtime stores `&mut dyn App` for paint and
    //    event dispatch; canonical user-impl-entry trait shape.
    let mut a = E5StubApp;
    let dyn_a: &mut dyn App = &mut a;
    assert_eq!(
        dyn_a.on_event(WindowId::MAIN, &UiEvent::FocusGained),
        EventResult::Ignored
    );
    matches!(dyn_a.about_to_wait(), NextWake::Idle);
    assert!(dyn_a.on_window_close(WindowId::MAIN));

    let boxed_a: Box<dyn App> = Box::new(E5StubApp);
    drop(boxed_a);

    // Witness that `App` accepts `&mut dyn Painter` in `draw` (the
    // load-bearing object-safety chain: App impls store dyn Painter,
    // which itself must stay object-safe, which is witnessed in
    // sub-test 1).
    fn _draw_thru_dyn(app: &mut dyn App, p: &mut dyn Painter) {
        app.draw(WindowId::MAIN, p, Size::default());
    }
    let _ = _draw_thru_dyn;

    // `window_created` takes &WindowConfig and &WindowHandle — both
    // are concrete types, not trait objects, so this is a signature
    // witness rather than an object-safety witness. Including for
    // completeness of the App surface.
    let _: fn(&mut dyn App, WindowId, &WindowConfig, &WindowHandle) = |a, id, c, h| {
        a.window_created(id, c, h);
    };
}

// ───────────────────────────────────────────────────────────────────
// 5. `openapp-trace` traits — Subscriber.
// ───────────────────────────────────────────────────────────────────

use openapp_trace::{Subscriber, Trace};

struct E5StubSubscriber;
impl Subscriber for E5StubSubscriber {
    fn on_trace(&mut self, _: Trace<'_>) {}
}

#[test]
fn e5_trace_crate_traits_are_object_safe() {
    // ── `Subscriber` — the global slot at `SUBSCRIBER:
    //    AtomicPtr<Box<dyn Subscriber + Send>>` stores a Box<dyn
    //    Subscriber + Send>. Object-safety is load-bearing for the
    //    entire trace surface (every emit-side macro stores through
    //    the dyn boundary).
    let mut s = E5StubSubscriber;
    let dyn_s: &mut dyn Subscriber = &mut s;
    let _ = dyn_s;

    // Box<dyn Subscriber + Send> shape per the global slot.
    let boxed_s: Box<dyn Subscriber + Send> = Box::new(E5StubSubscriber);
    drop(boxed_s);

    // Bare `Box<dyn Subscriber>` shape (without the Send bound) is
    // also object-safe — used by single-threaded test harnesses.
    let boxed_s2: Box<dyn Subscriber> = Box::new(E5StubSubscriber);
    drop(boxed_s2);
}
