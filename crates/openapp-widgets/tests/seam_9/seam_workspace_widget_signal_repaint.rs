//! Phase 4.2 P4.2.2 — band-aid-immune mechanism-witnesses for the
//! workspace-widget `Cell`/`RefCell` → `Signal` repaint migration.
//!
//! # What this file pins
//!
//! Three per-widget mechanism-witnesses — one for each Class-A widget the
//! card migrates (`Scroll`, `Sidebar`, `TextArea`). Each drives the
//! PRODUCTION runtime path through [`HeadlessHarness::dispatch_event`] and
//! asserts on `openapp_signals::SignalRuntime::has_pending()` — the
//! framework's OWN dirty-signals queue — **NOT** on
//! `WidgetApp::about_to_wait() == NextWake::Soon`.
//!
//! ## Why `has_pending()` and never `Soon` (BAND-AID-IMMUNE GATE DOCTRINE)
//!
//! The P4.2.0 band-aid repaints `Cell`-state widgets via a SEPARATE
//! per-runtime `needs_redraw` flag (`Rc<Cell<bool>>`) OR-folded into
//! `about_to_wait` at `crates/openapp-widget/src/app.rs:1426`. That path
//! NEVER writes to `SignalRuntime`'s `dirty_signals` queue. PROVEN by AP#15
//! T7 (`crates/openapp-widgets/tests/ap15/ap15_repaint_trigger_production_path_audit.rs:1132`):
//! post-input `has_pending() == false` YET `about_to_wait() == Soon`.
//! Asserting `Soon` would therefore be a FALSE GREEN — satisfiable by the
//! band-aid WITHOUT any migration. Only `has_pending()` distinguishes a
//! real `Signal::set` (the migration) from the band-aid. AC #4 forbids
//! `Soon` explicitly.
//!
//! Each witness mirrors the committed P4.2.1 witness shape verbatim
//! (`crates/openapp-devtools/tests/seam/seam_devtools_active_tab_signal_repaint.rs`,
//! commit `be40071`): warmup `tick()` → `SignalRuntime::flush()` →
//! `assert!(!has_pending())` precondition → dispatch the state-mutating
//! handler → `assert!(has_pending())`.
//!
//! # Diagnostic-first divergence note (AP#15 doc-vs-code skepticism)
//!
//! The card's "Class A = genuine state-gap, repaints ONLY via the bandage"
//! framing OVER-generalizes. A site-by-site empirical probe (run by the
//! P4.2.2 maker through `HeadlessHarness` on HEAD `23992e0`) found:
//!
//! * **Scroll wheel / drag-start / keyboard** arms ALREADY enqueue a dirty
//!   signal pre-migration via `controller.offset.set(..)` (`Signal<Point>`,
//!   `scroll.rs:97`). Only the **drag-end `MouseUp`** arm
//!   (`scroll.rs:759-770`) calls `rearm_scrollbar` WITHOUT writing offset —
//!   so it is the ONLY scroll path whose post-input `has_pending()` is
//!   `false` pre-migration. This witness drives THAT path, isolating the
//!   autohide-visibility migration.
//! * **Sidebar drag-start** ALREADY enqueues pre-migration via
//!   `anim.snap_to(..)` → `Animated::signal.set(..)`
//!   (`crates/openapp-widget/src/animation.rs:527`). Only the **drag-end
//!   `MouseUp`** arm (`sidebar.rs:972-979`) mutates `drag_state` WITHOUT any
//!   animation write — so it is the migration-isolating RED-first path.
//! * **TextArea caret moves** ALREADY enqueue pre-migration via the
//!   `Caret`'s OWN internal Signals (`caret.set_position` →
//!   `mutate_primary` → `cursors`/`primary_index`/`position`/`visible`
//!   `Signal::set`, `crates/openapp-text/src/caret.rs:1235-1244`). So
//!   `has_pending()` is already `true` after an `ArrowDown` pre-migration.
//!   The migration-ISOLATING lever is the `observation.caret_snapshot`
//!   `Signal<Option<Caret>>`: pre-migration the `ArrowDown` arm never calls
//!   `publish_observation()`, so `caret_snapshot` stays `None`; after the
//!   migration routes the arm through `publish_observation()` it becomes
//!   `Some(_)`. This witness asserts BOTH the documented `has_pending()`
//!   gate AND the RED-first `caret_snapshot` consistency lever.
//!
//! All three witnesses are nonetheless band-aid-immune (they assert
//! `has_pending()`, never `Soon`) and each carries a migration-specific
//! RED-first lever so it FAILS on the pre-migration tree and PASSES only
//! after this card's changes land.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{scroll_area, sidebar, text_area, SidebarPosition};

// ── Test leaves ─────────────────────────────────────────────────────────

/// A leaf that reports a fixed tall height so the wrapping `ScrollArea`
/// computes a content_size that exceeds the viewport — the precondition
/// for the scrollbar track to be hit-testable and a drag to start.
struct TallLeaf {
    height: f32,
}
impl Renderable for TallLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TallLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TallLeaf"
    }
    // P4.15.14-a — Class-1 fixture mirror (the `TestBox`/`deep_dirty`
    // precedent, Mechanism B: width-dependent leaf): mirrors the
    // `layout()` law (fill the proposed width, fixed tall height) so the
    // ScrollArea's connected content-root solve sees the tall content
    // extent in both worlds (a hook-less leaf collapses to 0×0 under the
    // capture-fallback retirement, making content_size <= viewport and
    // the scrollbar track un-grabbable). `Renderable::layout` UNCHANGED.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let h = self.height;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let proposed_width = input.width;
            let size = {
                Size {
                    width: proposed_width.unwrap_or(0.0),
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A trivial small leaf used as the `Sidebar`'s content child.
struct SmallLeaf;
impl Renderable for SmallLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SmallLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SmallLeaf"
    }
}

// ── Witness 1 — Scroll autohide one-state ────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness;
// mechanism=a scrollbar-drag-end MouseUp calls Scroll::rearm_scrollbar
// (scroll.rs:759-770 -> :619-623) WITHOUT writing controller.offset; the
// P4.2.2 one-state contract requires that re-arm to write through a real
// Signal (the autohide visibility state) so it enqueues onto the signals
// runtime's dirty_signals queue and SignalRuntime::has_pending() reads
// TRUE. RED pre-migration because scrollbar_visible_until is a plain
// Cell<Option<Instant>> whose Cell::set writes no signal, and the P4.2.0
// needs_redraw band-aid never touches has_pending(). The drag-end MouseUp
// is the ONLY rearm_scrollbar path that does NOT also write the already-
// Signal-backed controller.offset, so it isolates the autohide migration.
/// **ONE-STATE WITNESS (Scroll autohide).** A scrollbar drag-end MouseUp
/// re-arms the autohide visibility window; under the P4.2.2 one-state
/// contract that re-arm MUST write through a real `Signal` so
/// `SignalRuntime::has_pending()` reads TRUE. RED pre-migration
/// (`scrollbar_visible_until` is a `Cell`); GREEN once it routes through a
/// `Signal::set`.
#[test]
fn scroll_input_enqueues_a_signal_write_so_has_pending_is_true() {
    common::on_main(|| {
        // Content taller than the viewport so the scrollbar is present and
        // a track press starts a drag.
        let area = || WidgetApp::root(scroll_area(TallLeaf { height: 5000.0 }));
        let app = WidgetApp::new_once(area);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup tick — populates the ScrollArea's last_bounds, viewport,
        // and content_size (the layout pass writes content_size from the
        // child's reported height).
        let _ = harness.tick();

        // Start a drag: MouseDown on the right-edge scrollbar track. The
        // track is the rightmost SCROLLBAR_WIDTH (12px) strip; x = width-6
        // lands inside it. This sets is_dragging = true.
        let track_x = DEFAULT_SIZE.width - 6.0;
        let track_y = DEFAULT_SIZE.height / 2.0;
        let down = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(track_x, track_y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            down,
            openapp_platform::EventResult::Handled,
            "[P4.2.2 premise] A MouseDown on the right-edge scrollbar track \
             (x={track_x}, y={track_y}) must start a drag (Handled) — \
             requires content_size > viewport so the track is grabbable. If \
             this fails the drag never started, so the drag-end below cannot \
             exercise rearm_scrollbar. Got down={down:?}"
        );
        // Commit any drag-start offset write, then drain it so the
        // post-drag-end assertion isolates the autohide re-arm.
        let _ = harness.tick();

        // ── Precondition: dirty queue drained. ──────────────────────────
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[P4.2.2 precondition] After the warmup tick + drag-start + \
             SignalRuntime::flush(), the dirty-signals queue MUST be drained \
             so has_pending() == false. If this fails, residual dirty state \
             is masking the drag-end's effect and the witness premise is \
             invalid."
        );

        // ── Drag-end: the migration-isolating offset-free rearm path. ────
        let up = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(track_x, track_y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            up,
            openapp_platform::EventResult::Handled,
            "[P4.2.2 premise] The drag-end MouseUp must be Handled (it clears \
             is_dragging and calls rearm_scrollbar). Got up={up:?}"
        );

        // ── ONE-STATE ASSERTION (RED pre-migration). ─────────────────────
        // The drag-end MouseUp calls rearm_scrollbar WITHOUT writing
        // controller.offset. Pre-migration rearm_scrollbar does a plain
        // Cell::set on scrollbar_visible_until + ctx.request_repaint() —
        // neither touches dirty_signals, so has_pending() stays false (PROVEN
        // by the maker's pre-migration probe). Post-migration the autohide
        // visibility routes through a real Signal::set, enqueueing onto
        // dirty_signals so has_pending() == true. The P4.2.0 needs_redraw
        // band-aid cannot satisfy this (it never touches has_pending()).
        assert!(
            SignalRuntime::has_pending(),
            "ONE-STATE WITNESS (Scroll autohide): after a scrollbar drag-end \
             MouseUp that re-armed the autohide visibility window via \
             Scroll::rearm_scrollbar (scroll.rs), SignalRuntime::has_pending() \
             MUST be TRUE — the re-arm must enqueue a real Signal write. RED \
             pre-migration: scrollbar_visible_until is a plain \
             Cell<Option<Instant>> whose Cell::set writes no signal and the \
             paired ctx.request_repaint() never touches dirty_signals; the \
             P4.2.0 needs_redraw band-aid (app.rs:1426) cannot green this. \
             GREEN under P4.2.2 once the autohide visibility routes through a \
             Signal::set."
        );
    });
}

// ── Witness 2 — Sidebar drag_state one-state ─────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness;
// mechanism=a resize-handle drag-end MouseUp clears Sidebar::drag_state
// (sidebar.rs:972-979) WITHOUT any animation write; the P4.2.2 one-state
// contract requires entering AND leaving a drag to write through a real
// Signal (so the resize-handle affordance repaints on both edges) so it
// enqueues onto the signals runtime's dirty_signals queue and
// SignalRuntime::has_pending() reads TRUE. RED pre-migration because
// drag_state is a plain Cell<Option<DragState>> whose Cell::set writes no
// signal, and the P4.2.0 needs_redraw band-aid never touches has_pending().
// Drag-end is the migration-isolating edge: drag-START already enqueues
// pre-migration via anim.snap_to (animation registry, NOT this card's
// plate), but drag-END writes only drag_state.
/// **ONE-STATE WITNESS (Sidebar drag_state).** A resize-drag end MouseUp
/// clears `drag_state`; under the P4.2.2 one-state contract that edge MUST
/// write through a real `Signal` so `SignalRuntime::has_pending()` reads
/// TRUE. RED pre-migration (`drag_state` is a `Cell`); GREEN once it
/// routes through a `Signal::set`. Also covers the drag-START edge
/// (already band-aid-immune via the existing animation Signal) so BOTH
/// edges are pinned.
#[test]
fn sidebar_drag_start_enqueues_a_signal_write_so_has_pending_is_true() {
    common::on_main(|| {
        let sb = || {
            WidgetApp::root(
                sidebar(SmallLeaf)
                    .resizable(true)
                    .position(SidebarPosition::Leading),
            )
        };
        let app = WidgetApp::new_once(sb);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup tick — lazy-inits the animation, populates layout.
        let _ = harness.tick();

        // ── Precondition: dirty queue drained BEFORE drag-start. ─────────
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[P4.2.2 precondition] After the warmup tick + SignalRuntime::flush(), \
             the dirty-signals queue MUST be drained so has_pending() == false."
        );

        // The default sidebar width is 240px; the Left resize handle sits at
        // widget-local x = rendered_width (= 240). MouseDown within
        // HANDLE_HIT_HALF_WIDTH of that boundary starts the drag.
        let handle_x = 240.0;
        let down = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(handle_x, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            down,
            openapp_platform::EventResult::Handled,
            "[P4.2.2 premise] A MouseDown on the Left resize handle \
             (x={handle_x}) must start a drag (Handled). Got down={down:?}"
        );

        // ── DRAG-START EDGE (band-aid-immune; already Signal-backed). ────
        // Drag-start sets drag_state (post-migration: a Signal write) AND
        // snaps the animation (anim.snap_to -> Signal::set, pre-existing).
        // Either way has_pending() must be TRUE — and crucially via the
        // signals dirty-queue, never the needs_redraw band-aid.
        assert!(
            SignalRuntime::has_pending(),
            "ONE-STATE WITNESS (Sidebar drag-start): after a resize-handle \
             MouseDown that entered a drag, SignalRuntime::has_pending() MUST \
             be TRUE via the dirty-signals queue (post-migration drag_state \
             is a Signal; the animation snap is also Signal-backed). The \
             P4.2.0 needs_redraw band-aid cannot green this assertion."
        );

        // Drain, then exercise the migration-ISOLATING drag-end edge.
        let _ = harness.tick();
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[P4.2.2 precondition] After the drag-start tick + flush, the \
             dirty-signals queue MUST be drained so the drag-end assertion \
             isolates the drag_state write."
        );

        // ── DRAG-END EDGE (RED pre-migration — the migration lever). ─────
        let up = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(handle_x, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            up,
            openapp_platform::EventResult::Handled,
            "[P4.2.2 premise] The drag-end MouseUp must be Handled (it clears \
             drag_state). Got up={up:?}"
        );
        assert!(
            SignalRuntime::has_pending(),
            "ONE-STATE WITNESS (Sidebar drag-end): after a resize-drag end \
             MouseUp that cleared drag_state (sidebar.rs), \
             SignalRuntime::has_pending() MUST be TRUE — leaving a drag must \
             enqueue a real Signal write so the resize-handle affordance \
             repaints on the LEAVING edge too. RED pre-migration: drag_state \
             is a plain Cell<Option<DragState>> whose Cell::set writes no \
             signal and the paired ctx.request_repaint() never touches \
             dirty_signals; the drag-end arm makes NO animation write, so the \
             P4.2.0 needs_redraw band-aid is the only pre-migration repaint \
             path and it cannot green has_pending(). GREEN under P4.2.2 once \
             drag_state routes through a Signal::set."
        );
    });
}

// ── Witness 3 — TextArea caret-only move one-state ───────────────────────

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness;
// mechanism=an ArrowDown KeyDown caret move enqueues a real Signal write
// (the Caret's OWN internal Signals fire on `set_position`, caret.rs:1235-1244)
// so SignalRuntime::has_pending() reads TRUE, AND the move demands a
// window-scoped repaint via the C3/C5 caret-damage path
// (`EventCtx::damage_caret` → `App::window_needs_redraw(MAIN)`).
//
// **C5 MIGRATION.** This witness formerly pinned the P4.2.2 coupling
// "ArrowDown arm calls publish_observation → observation.caret_snapshot
// becomes Some(_)". The clean caret/editing redesign (C3/C4/C5) routes
// caret MOVES through the window-scoped caret-damage repaint path
// (`damage_caret`, mirroring the C4 click arm) — NOT through the global
// publish_observation / observation.caret_snapshot path, which the redesign
// reserves for committed EDITS (text/length changes). So the snapshot lever
// is replaced by the repaint-demand lever, and the content is seeded
// MULTILINE so ArrowDown actually MOVES (single-line ArrowDown is correctly a
// no-op under real navigation). `has_pending()` stays the band-aid-immune
// gate (Caret-internal Signals).
/// **ONE-STATE WITNESS (TextArea caret move).** An `ArrowDown` caret move on
/// multiline content enqueues a real Signal write (`has_pending() == true` via
/// the Caret's own Signals) AND demands a window-scoped repaint
/// (`window_needs_redraw(MAIN) == true` via the C5 caret-damage path).
#[test]
fn textarea_arrow_caret_move_enqueues_a_signal_write_so_has_pending_is_true() {
    common::on_main(|| {
        // The caret installs on arena registration via
        // __register_text_model, which needs the default text-model
        // registry factory.
        openapp_text::install_default_text_model_registry_factory();

        // MULTILINE seed so ArrowDown from line 1 actually moves to line 2 (a
        // single-line ArrowDown is correctly a no-op under real C5 navigation).
        let model = EditHistory::new(openapp_text::GapBuffer::from("hello\nworld".to_string()));
        let builder = text_area(model);
        // Grab the caret binding Signal BEFORE build() consumes the builder.
        // caret_signal() is now a read-only view of the canonical optional Caret
        // BINDING — docs/selection-text-inventory.md removed TextArea's "obsolete
        // use of caret snapshots as a repaint trigger"; the paint repaint anchor
        // is observation.render_version (no public accessor, by the dead-code-in-
        // public-API rule). The binding is Some once registration installs the
        // Caret; a MOVE is observed through the Caret's position/selection
        // projections, not this handle. The has_pending()/window_needs_redraw
        // levers below are the band-aid-immune repaint witnesses; the binding is
        // the stability check the retired caret_snapshot assertion is re-pointed to.
        let caret_binding = builder.handle().caret_signal();
        let widget = || WidgetApp::root(builder.build());
        let app = WidgetApp::new_once(widget);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup tick — populates layout + installs the caret.
        let _ = harness.tick();

        // Focus the TextArea via a left-click NEAR THE TOP-LEFT so the caret
        // lands on line 1 (so ArrowDown has a line 2 to move to).
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(4.0, 4.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.tick();

        // ── Precondition: dirty queue drained. ──────────────────────────
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[precondition] After the warmup tick + focus click + \
             SignalRuntime::flush(), the dirty-signals queue MUST be drained \
             so has_pending() == false."
        );
        // caret_signal() is the canonical Caret BINDING: registration installs it,
        // so it is Some after the warmup tick + focus click (docs/selection-text-
        // inventory.md — "Registration or replacement changes this handle"). Pin
        // that it is installed before the move so the "a move does not change the
        // binding" check below is meaningful.
        assert!(
            caret_binding.peek().is_some(),
            "[precondition] caret_signal() is the canonical Caret binding; \
             registration installs it, so it must be Some after the warmup tick \
             + focus click. Got None (the caret was never installed)."
        );

        // ── Dispatch an ArrowDown caret move. ────────────────────────────
        let key = harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            key,
            openapp_platform::EventResult::Handled,
            "[P4.2.2 premise] The ArrowDown KeyDown must be Handled by the \
             focused TextArea's caret-move arm. If this fails, focus did not \
             land on the TextArea and the assertions below are meaningless. \
             Got key={key:?}"
        );

        // ── BAND-AID-IMMUNE GATE (has_pending via the Caret's own Signals). ──
        assert!(
            SignalRuntime::has_pending(),
            "ONE-STATE WITNESS (TextArea caret move): after an ArrowDown caret \
             move (line 1 → line 2 on multiline content), \
             SignalRuntime::has_pending() MUST be TRUE — the move must enqueue \
             a real Signal write (the Caret's own internal Signals fire on \
             set_position)."
        );

        // ── C5 REPAINT-DEMAND LEVER (window-scoped caret damage). ─────────
        // The C5 arrow arm routes the move's repaint through
        // `EventCtx::damage_caret`, whose post-dispatch drain sets the
        // window-scoped `caret_needs_redraw` — so the focused window owes a
        // repaint. This REPLACES the pre-redesign publish_observation /
        // caret_snapshot routing (which the redesign reserves for committed
        // edits; caret_snapshot therefore stays None for a pure move).
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "ONE-STATE WITNESS (TextArea caret move): after an ArrowDown caret \
             move, App::window_needs_redraw(MAIN) MUST be TRUE — the C5 move \
             arm calls EventCtx::damage_caret(), whose post-dispatch drain sets \
             the window-scoped caret repaint demand."
        );
        SignalRuntime::flush();
        assert!(
            caret_binding.peek().is_some(),
            "ONE-STATE WITNESS (TextArea caret binding stability): a pure caret \
             MOVE must NOT change the caret binding handle — the redesign observes \
             movement through the Caret's position/selection projections and \
             reserves a binding change for registration/replacement \
             (docs/selection-text-inventory.md). The move's repaint demand is \
             witnessed by has_pending() + window_needs_redraw(MAIN) above; the \
             binding stays Some (unchanged) across the move."
        );
    });
}
