//! **Phase 4.12 — P4.12.12 gap sm-7: multi-cursor / Caret dispatch INTO a
//! text widget embedded in a custom container node.**
//!
//! Provenance lineage: this witness originated as the Phase-4.9 P4.9.10
//! honest-RED truth-bomb for gap sm-7. Phase 4.10 SHIPPED the production
//! multi-cursor dispatch path (`text_area.rs:949`/`:973`), so P4.12.12
//! retired the truth-bomb to a GREEN production witness: it embeds the
//! REAL `openapp_widgets::TextArea<openapp_text::GapBuffer>::multi_cursor(true)` in the
//! `EmbedNode`, dispatches a Cmd+left-click through the runtime, and
//! asserts the bound production `Caret`'s cursor count reaches 2 — the
//! end-to-end dispatch contract that the synthetic-stub fixture could
//! never witness.
//!
//! # RE-HOMED off `SceneView` (the canvas collapse)
//!
//! This file originally mounted `EmbedNode` through a
//! `SceneView<EmbedNode>` root, relying on the old
//! `SceneView::register_children` DRAIN to move the node into the
//! arena. That drain was the broken half of a two-shape design (post-
//! registration `set_nodes`/`push` panicked; the SceneView's own
//! viewport-composed paint/hit-test went empty) and was collapsed:
//! `SceneView` is now a **leaf at the arena layer** and never
//! contributes arena nodes.
//!
//! The capability THIS file pins never needed a SceneView: every
//! mechanism it exercises is generic `Widget` machinery — the node's
//! own `register_children` (the P3.2.1 Sidebar pattern), the ADR §(e)
//! `taffy_style_contribution`/`structural_placement` hooks, and the
//! runtime's committed-bounds dispatch walk. The viewport was identity
//! and the SceneView's scene walks were never consulted. So the mount
//! is now DIRECT: `EmbedNode` (still a `SceneNode` impl — the type is
//! dual-use) is the window root, and everything downstream is
//! byte-identical. Embedding an interactive widget is the WIDGET
//! TREE's job; a `SceneView` hosts canvas content.
//!
//! # The single-caret GREEN subset vs the multi-cursor production witness
//!
//! The single-caret subset (`scene_embedded_widget_caret_dispatch_witness`
//! / `embedded_handle_ignore_revert_reds_the_caret_witness`) keeps the
//! local synthetic `CaretLeaf` fixture: it pins the dispatch→caret EDGE
//! (a plain click reaches the embedded handle and mutates the bound
//! Caret to a fixed position) and its AP#18 ignore-revert semantics. A
//! real `TextArea`'s no-modifier click is focus-only (it does NOT move
//! the caret — `text_area.rs:988-1002`), so these two position-semantics
//! witnesses retain the `CaretLeaf` fixture per the card's Pitfall-5
//! Option (a) (isolate the production swap to the multi-cursor witness).
//!
//! The MULTI-CURSOR witness
//! (`scene_embedded_multi_cursor_dispatch_adds_second_cursor`) embeds the
//! real `TextArea<openapp_text::GapBuffer>::multi_cursor(true)` and asserts a runtime-
//! dispatched Cmd+click reaches the production multi-cursor arm and adds
//! a second cursor (cursor_count 1 → 2). No env gate: the capability is
//! BUILT (Phase 4.10) and the witness runs GREEN unconditionally.
//!
//! # Load-bearing revert (AP#18 / D6)
//!
//! For the single-caret subset, the companion test
//! `embedded_handle_ignore_revert_reds_the_caret_witness` mounts an
//! embedded widget whose `handle` IGNORES the pointer event (no caret
//! mutation) and asserts the Caret position does NOT change — proving
//! the witness tracks the real dispatch→caret edge, not mere arena
//! reachability. For the multi-cursor witness, the AP#18 revert is
//! flipping the builder `.multi_cursor(true)` → `.multi_cursor(false)`:
//! the production gate at `text_area.rs:949` then fails, the Cmd+click
//! falls through to the focus-only arm, `add_cursor` is never called,
//! and the cursor count stays 1 → the witness re-REDs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_platform::{App, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_scene::SceneNode;
use openapp_text::{install_default_text_model_registry_factory, Caret, CaretPos, TextModelId};
use openapp_widget::{
    EventCtx, PaintCtx, Renderable, TextModelToken, Widget, WidgetApp, WidgetArena,
};
// P4.12.12: the REAL Phase-4.10 multi-cursor production widget. Embedded
// in the `EmbedNode` for the multi-cursor witness; its cursor count is
// read back through the `__test-support`-gated `__test_cursors_signal`.
use openapp_widgets::{text_area, TextArea};

/// A text-bearing leaf embedded in a SceneNode. Holds a real
/// `openapp_text::Caret`. On a left MouseDown it places the caret at a
/// fixed position derived from the click (the v0.1 reachable behavior:
/// a click into the widget mutates its bound caret), proving the
/// dispatch→caret edge reaches a scene-embedded widget. `respond`
/// toggles the AP#18 revert (handle ignores the event).
struct CaretLeaf {
    caret: Caret,
    respond: bool,
}
impl CaretLeaf {
    fn new(respond: bool) -> Self {
        // A Caret bound to a model id. The position Signal works
        // independently of the registry (blink registration is
        // best-effort); for the dispatch→caret witness we only need the
        // caret's own position state.
        let model_id = TextModelId::from_token(TextModelToken::new(1));
        Self {
            caret: Caret::new(model_id),
            respond,
        }
    }
    fn caret_position(&self) -> usize {
        // Canonical synchronous value getter — NOT `position().peek()`.
        // Per docs/selection-text-inventory.md "Settlement and command
        // semantics", `position()` is a read-only DERIVED projection of the
        // one canonical `Signal<CursorState>` and "does not synchronously
        // refresh itself when a source is written"; a synchronous read inside
        // the same dispatch "must use the canonical value getter, not
        // `position().peek()`". Same re-point card C1 applied to the
        // openapp-widget caret witnesses (79f65b4a7).
        self.caret.peek_position().0
    }
}

impl Renderable for CaretLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CaretLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        ev: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            ..
        } = ev
        {
            if self.respond {
                // The reachable v0.1 caret mutation: a click into the
                // embedded widget places the caret at position 3. (Real
                // TextField defers click-to-glyph-offset to v0.2; this
                // pins the dispatch→caret EDGE, which is what sm-7 wants.)
                self.caret.set_position(CaretPos(3));
                return EventResult::Handled;
            }
            // AP#18 revert arm: ignore the pointer event (no caret
            // mutation).
            return EventResult::Ignored;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "CaretLeaf"
    }
}

/// A container node that embeds a single child widget (the P3.2.1
/// Sidebar arena-migration pattern), placing it at `bounds`. Still a
/// `SceneNode` impl — the type is dual-use: mountable in the widget
/// tree (this file) or pushed into a `SceneView` as canvas content.
struct EmbedNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
}
impl EmbedNode {
    fn new(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        child: Box<dyn Widget>,
    ) -> Self {
        Self {
            bounds,
            child: Some(child),
            child_id: None,
        }
    }
}
impl Renderable for EmbedNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmbedNode {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.child_id.is_some() {
            return;
        }
        if let Some(child) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id = Some(id);
        }
    }
    // **P4.15.14-b re-anchor.**
    // The embedded child is contributed to the connected per-window tree
    // through `children()` (above) and placed at the node's bounds through
    // the ADR §(e) driver-independent post-solve `structural_placement`
    // hook (ruling #9; the `CountingFillRoot` precedent), replacing the
    // retired `__lay_out_children` placement Vec + `record_pre_measure`. The
    // child rect is parent-local (origin (0,0)); the node itself is placed
    // by the SceneView at the node bounds. The committed bounds the
    // dispatch hit-test walks are byte-identical.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Pin the node's OWN box to the scene-node bounds (the size the
        // retired `Renderable::layout` returned), so the embedded child is
        // placed within a real region — a size-unpinned `Auto` node under
        // the SceneView's default container would collapse and zero the
        // child's hit-test rect.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Fixed(self.bounds.size),
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let id = self.child_id?;
        Some(
            openapp_widget::StructuralPlacement::new(vec![
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                        0.0,
                        0.0,
                        self.bounds.size.width,
                        self.bounds.size.height,
                    ),
                ),
            ])
            .with_own_size(self.bounds.size),
        )
    }
}
impl SceneNode for EmbedNode {
    fn paint_scene(
        &self,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
}

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// Build a WidgetApp whose root is one `EmbedNode` wrapping a
/// `CaretLeaf` — the direct widget-tree mount (see the header: the old
/// SceneView-root indirection added nothing; the node's own
/// `register_children` + placement hooks are the whole mechanism).
fn build_app(respond: bool) -> WidgetApp {
    // phase7.3 a2 idiom — construction moves INSIDE the build closure (the
    // ambient build-arena session); the direct EmbedNode mount is main's
    // post-SceneView-collapse shape.
    WidgetApp::new(move || {
        let leaf = CaretLeaf::new(respond);
        let node = EmbedNode::new(Rect::new(0.0, 0.0, 120.0, 30.0), Box::new(leaf));
        WidgetApp::root(node)
    })
}

/// Read the CaretLeaf's caret position via the arena (downcast).
fn caret_pos(app: &mut WidgetApp, id: WidgetId) -> usize {
    let runtime = app.runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let w = arena_ref.get(id).expect("leaf reachable");
    let leaf = (w as &dyn ::std::any::Any)
        .downcast_ref::<CaretLeaf>()
        .expect("downcast to CaretLeaf");
    leaf.caret_position()
}

// ── P4.12.12 — real-`TextArea` substrate for the multi-cursor witness ──
//
// The multi-cursor witness embeds the REAL production
// `openapp_widgets::TextArea<openapp_text::GapBuffer>::multi_cursor(true)` (not the
// synthetic `CaretLeaf`). Mounting it through the arena auto-installs a
// production `Caret` via `__register_text_model` — but ONLY if the text-
// model registry factory was installed BEFORE `WidgetApp::new` snapshots
// the registry (Pitfall 1). These helpers parallel `build_app` /
// `find_caret_leaf` / `caret_pos` for the `TextArea` node.

/// Build a WidgetApp whose root is one `EmbedNode` wrapping a REAL
/// `TextArea<openapp_text::GapBuffer>` with `multi_cursor` set as requested (the direct
/// widget-tree mount — see the header).
///
/// **AP#18 SEAM-WITNESS-REVERT-ARM (canonical):** flipping the
/// `.multi_cursor(true)` argument here to `false` defeats the production
/// gate in `TextArea::handle` (`self.multi_cursor && modifiers.accelerator_class()`),
/// so the dispatched Cmd+click falls through to the focus-only
/// `MouseDown::Left` arm (`text_area.rs:988`), `add_cursor` is NEVER
/// called, the bound `Caret` keeps exactly one cursor, and the
/// multi-cursor witness re-REDs (`cursor_count == 1 != 2`).
fn build_multi_cursor_app(multi_cursor: bool) -> WidgetApp {
    // Pitfall 1: install the text-model registry factory BEFORE
    // `WidgetApp::new` builds the runtime's arena (`WidgetArena::new`
    // eagerly snapshots the registry; the factory slot is a write-once
    // OnceLock). If installed too late the arena holds the Noop
    // registry, `register_any` returns token 0, and `from_token(0)`
    // panics — a SETUP error, not the band-aid-immune observable. The
    // OnceLock makes repeat calls across the file's tests harmless.
    install_default_text_model_registry_factory();

    // phase7.3 a2 idiom — construction moves INSIDE the build closure (the
    // ambient build-arena session); the direct EmbedNode mount is main's
    // post-SceneView-collapse shape.
    WidgetApp::new(move || {
        // A distinct hit position is essential: in an empty document every
        // click hits byte zero, which correctly deduplicates the existing caret.
        let area: TextArea<openapp_text::GapBuffer> =
            text_area(openapp_text::GapBuffer::from("a real multi-cursor target"))
                .multi_cursor(multi_cursor)
                .build();
        let node = EmbedNode::new(Rect::new(0.0, 0.0, 120.0, 30.0), Box::new(area));
        WidgetApp::root(node)
    })
}

/// Read the embedded `TextArea`'s bound-`Caret` cursor count via the
/// arena (downcast to `TextArea<openapp_text::GapBuffer>` + the __test-support
/// `__test_cursors_signal`). `.expect(...)` is justified: after
/// `insert_dyn` the caret is bound; a `None` means the registry factory
/// was not installed in time (Pitfall 1/2) — surface it loudly, do NOT
/// silently treat `None` as `cursor_count == 0`.
fn text_area_cursor_count(app: &mut WidgetApp, id: WidgetId) -> usize {
    let runtime = app.runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let w = arena_ref.get(id).expect("TextArea reachable");
    let area = (w as &dyn ::std::any::Any)
        .downcast_ref::<TextArea<openapp_text::GapBuffer>>()
        .expect("downcast to TextArea<openapp_text::GapBuffer>");
    // `__test_cursors_signal()` is the read-only DERIVED `cursors` projection of
    // the canonical `Signal<CursorState>` (79f65b4a7). Per
    // docs/selection-text-inventory.md "Settlement and command semantics" a
    // projection "does not synchronously refresh itself when a source is
    // written … read it after normal derived settlement" — so settle the graph
    // after the dispatch's `add_cursor` write before peeking the projection.
    // Same contract card C1 applied to the openapp-widget caret witnesses.
    openapp_signals::SignalRuntime::settle_derived();
    openapp_widgets_testkit::EditorProbe::of(area)
        .cursors()
        .expect("caret bound after mount (registry factory installed pre-WidgetApp::new)")
        .peek()
        .len()
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=scene-embedded-widget-caret-dispatch-single-click
#[test]
fn scene_embedded_widget_caret_dispatch_witness() {
    on_main(|| {
        let mut app = build_app(/* respond = */ true);
        let leaf_id = {
            app.runtime(openapp_platform::App::primary_window(&app))
                .expect("receiving runtime")
                .find(openapp_platform::query::Query::type_name("CaretLeaf"))
                .first()
                .copied()
                .expect("CaretLeaf must be reachable in the arena (D1 BINDING)")
        };

        // Warmup paint to populate WidgetBounds so the dispatch hit-test
        // resolves the embedded leaf.
        let mut painter = openapp_paint::test_support::MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        // Pre-condition: caret at 0.
        assert_eq!(
            caret_pos(&mut app, leaf_id),
            0,
            "PRE: the embedded caret starts at position 0"
        );

        // Dispatch a left click into the embedded leaf's region. The
        // node + leaf are placed at [0..120]×[0..30]; click the center.
        let click = Point::new(60.0, 15.0);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // The dispatch reached the SCENE-EMBEDDED widget's handle and its
        // bound Caret moved — the dispatch→caret edge works the same as a
        // top-level mount.
        assert_eq!(
            caret_pos(&mut app, leaf_id),
            3,
            "sm-7: a pointer event dispatched through the runtime must reach the scene-embedded \
             CaretLeaf's handle and mutate its bound Caret (position 0 → 3). If it stayed 0, the \
             dispatch never reached the embedded widget's caret install path."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=scene-embedded-caret-handle-ignore-revert-reds
#[test]
fn embedded_handle_ignore_revert_reds_the_caret_witness() {
    on_main(|| {
        // AP#18 revert: the embedded widget's handle IGNORES the pointer
        // event (no caret mutation). The caret must stay at 0 — proving
        // the GREEN witness above tracks the real dispatch→caret edge,
        // NOT mere arena reachability (the widget is just as
        // arena-reachable here, but the caret does not move).
        let mut app = build_app(/* respond = */ false);
        let leaf_id = {
            app.runtime(openapp_platform::App::primary_window(&app))
                .expect("receiving runtime")
                .find(openapp_platform::query::Query::type_name("CaretLeaf"))
                .first()
                .copied()
                .expect("CaretLeaf must be reachable in the arena (D1 BINDING)")
        };

        let mut painter = openapp_paint::test_support::MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        let click = Point::new(60.0, 15.0);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        assert_eq!(
            caret_pos(&mut app, leaf_id),
            0,
            "AP#18: with the embedded handle reverted to IGNORE the pointer event, the caret must \
             NOT move (stays at 0). If it moved, the witness would be passing on arena \
             reachability rather than the dispatch→caret edge."
        );
    });
}

// ── Multi-cursor dispatch into a scene-embedded production TextArea ────
//
// Originated as the Phase-4.9 P4.9.10 honest-RED truth-bomb for sm-7
// (env-gated behind `OPENAPP_RUN_P4910_TRUTHBOMBS=1`, asserting the v0.1
// reality that no second cursor was added). Phase 4.10 SHIPPED the
// production multi-cursor dispatch path (`text_area.rs:949`/`:973`), so
// P4.12.12 retires the truth-bomb to a GREEN production witness:
//
//   - It embeds the REAL `openapp_widgets::TextArea<openapp_text::GapBuffer>` built with
//     `.multi_cursor(true)` (the production widget, not the synthetic
//     `CaretLeaf` stub whose handle no-ops the Cmd+click).
//   - It dispatches a single Cmd+left-click through the runtime so the
//     hit-test resolves the click into the scene-embedded `TextArea` and
//     the production multi-cursor arm fires `caret.add_cursor(...)`.
//   - It reads the bound production `Caret`'s cursor count back through
//     the __test-support `__test_cursors_signal().peek().len()` — the EXACT
//     read-back the shipped top-level test uses
//     (`text_area_multi_cursor_edit.rs:160-162`/`:191-192`), a REAL
//     `Vec<CursorPos>` length on the production `Caret`'s `cursors`
//     Signal (NOT a return value, NOT an `EventResult`, NOT a
//     `__test_add_cursor` direct drive, NOT a stub count).
//
// The env gate and the `[Phase 4.9 …]` literal label are GONE: the
// capability is BUILT, so the witness runs GREEN unconditionally.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=scene-embedded-multi-cursor-dispatch-adds-second-cursor
#[test]
fn scene_embedded_multi_cursor_dispatch_adds_second_cursor() {
    on_main(|| {
        // AP#18 SEAM-WITNESS-REVERT-ARM (canonical): the `true` below is
        // the `.multi_cursor(true)` builder flag. Flip it to `false` and
        // the production gate at `text_area.rs:949` fails, the Cmd+click
        // falls through to the focus-only arm, `add_cursor` is never
        // called, the cursor count stays 1, and this witness re-REDs
        // (`cursor_count == 1 != 2`). See `build_multi_cursor_app`.
        let mut app = build_multi_cursor_app(/* multi_cursor = */ true);
        let area_id = {
            app.runtime(openapp_platform::App::primary_window(&app))
                .expect("receiving runtime")
                .find(openapp_platform::query::Query::type_name("TextArea"))
                .first()
                .copied()
                .expect("TextArea must be reachable in the arena (D1 BINDING)")
        };

        // Warmup paint to populate WidgetBounds so the dispatch hit-test
        // resolves the embedded TextArea.
        let mut painter = openapp_paint::test_support::MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        // Pre-condition: the fresh production `Caret` (installed by
        // `__register_text_model` at mount) has EXACTLY ONE cursor at
        // offset 0.
        assert_eq!(
            text_area_cursor_count(&mut app, area_id),
            1,
            "PRE: the scene-embedded production TextArea's fresh Caret starts with exactly one \
             cursor (offset 0)"
        );

        // Dispatch the platform accelerator plus a left click into the
        // embedded TextArea. The nonempty text makes its center a distinct
        // caret position; the original modifiers must survive runtime routing.
        let mut mods = Modifiers::NONE;
        // The gesture is the platform accelerator.
        mods.accelerator = true;
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(60.0, 15.0),
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );

        // Band-aid-immune observable: the runtime-dispatched Cmd+click
        // reached the scene-embedded production `TextArea::handle`, the
        // multi-cursor arm added the resolved model caret position
        // (text_area.rs:973), and the bound production `Caret`'s `cursors`
        // Signal now carries TWO `CursorPos`. This is the spec-mandated
        // job (PLAN §8.5 test #4: multi-cursor works for a text-bearing
        // widget embedded in a SceneNode) asserted on the REAL bound
        // Signal — NOT a proxy.
        assert_eq!(
            text_area_cursor_count(&mut app, area_id),
            2,
            "sm-7: a Cmd+left-click dispatched through the runtime must reach the scene-embedded \
             production TextArea's handle and add a SECOND cursor (cursor_count 1 → 2) via the \
             production multi-cursor arm (text_area.rs:949/:973). If it stayed 1, either the \
             dispatch never carried the cmd modifier into the embedded widget, or `.multi_cursor` \
             was not enabled (the AP#18 revert)."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=scene-embedded-multi-cursor-requires-optin-and-accelerator
#[test]
fn scene_embedded_multi_cursor_requires_optin_and_accelerator() {
    on_main(|| {
        for (enabled, accelerator) in [(false, true), (true, false)] {
            let mut app = build_multi_cursor_app(enabled);
            let area_id = app
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(openapp_platform::query::Query::type_name("TextArea"))
                .first()
                .copied()
                .unwrap();
            let mut painter = openapp_paint::test_support::MockPainter::default();
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(60.0, 15.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE.with_accelerator(accelerator),
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(text_area_cursor_count(&mut app, area_id), 1,
                "additional cursors require both opt-in and the accelerator: enabled={enabled}, accelerator={accelerator}");
        }
    });
}

// Suppress unused-import lints under feature combos.
#[allow(dead_code)]
fn _suppress(_: Affine, _: EventResult) {}
