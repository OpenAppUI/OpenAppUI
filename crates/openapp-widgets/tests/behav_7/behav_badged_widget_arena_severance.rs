//! WITNESS BATTERY — **arena-severance blast radius for `BadgedWidget`.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE DEBT THIS CHARACTERIZES (architectural_debt.md Entry 1)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `BadgedWidget<W>` (`crates/openapp-widgets/src/badge.rs`) is a transparent
//! decoration wrapper returned by `content.badge(Badge::dot())`. It is a member
//! of the SEVERER family (same class as the SceneViewMouseAdapter Rc-wrapper and
//! the `Dialog` inline-body wrapper):
//!
//!   - it NEVER overrides `Widget::register_children` → it inherits the DEFAULT
//!     no-op (`widget.rs:272`), so its inner `W` is NEVER handed to
//!     `WidgetArena::insert_dyn` and therefore never enters the arena;
//!   - `BadgedWidget::children` DELEGATES to `self.inner.children(out)`
//!     (`badge.rs:776-780`) — it pushes the inner's GRANDchildren, never the
//!     inner itself, and because the inner was never registered those grandchild
//!     ids do not exist in the arena either;
//!   - `BadgedWidget::paint` renders the body via the inline
//!     `self.inner.paint(ctx, bounds)` shortcut (`badge.rs:733`).
//!
//! Every arena-keyed hook fires from ONE funnel — `WidgetArena::insert_dyn`
//! (`arena.rs:1437/1465/1494/1519/1553`). Beca
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{
    dynamic, Dynamic, EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget,
    WidgetApp, WidgetArena,
};
use openapp_widgets::tree::Tree;
use openapp_widgets::{container, text, text_field, Badge, DragPayload, WidgetBadge};

// ── `on_main` single-worker serializer (copied VERBATIM from the reference
//    witness `behav_dialog_reactive_content_severed.rs:59-95`; the runtime is
//    main-thread-pinned via `assert_main_thread`, so every body runs on ONE
//    worker thread to avoid the thread-affinity flake task_7cb0d392). ──────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

/// Install both registry factories once per test binary (mirrors
/// `behav_fb4_...:153-159`) — the text-model + Findable registries only resolve
/// a real backing store when their default factory is installed.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// The `type_name()` of the `Dynamic` node's single current child (the swapped
/// leaf type), read through the live arena.
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(rt.arena().get(child)?.type_name())
}
fn reactive_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    })
}

/// Mount `w` as a `Runtime` root, lay out at 800×600, and count the paragraph
/// draws the runtime `paint_subtree` walk emits — the ARENA-CHILD render path
/// (mirrors `behav_dialog_arena_severance.rs::paragraph_draw_count`). Post-`p7-3-11`
/// a badged inner is painted here under its own arena id, NOT by a wrapper
/// inline shortcut.
fn paragraph_draw_count_mounted(w: Box<dyn Widget>, window: u64) -> usize {
    let mut runtime = Runtime::new(wid(window));
    let (root_id, _h) = runtime.insert_dyn_scoped(w);
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter);
    painter.paragraph_calls().count()
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 1 — RENDER baseline  ·  SUBJECT (reconciled) + CONTROL both GREEN
//  phase7.3 `p7-3-11` RECONCILIATION: post-migration `BadgedWidget::paint` no
//  longer inline-paints its arena child — the inner `Text` is painted by the
//  runtime's `paint_subtree` walk under its OWN arena id. So the SUBJECT is
//  re-homed from a direct `paint_into_mock` (which now records ZERO paragraphs;
//  the wrapper stamps only the badge circle) to a RUNTIME-MOUNTED paint. The
//  bare-`Text` CONTROL uses an explicitly prepared detached fixture.
// ═════════════════════════════════════════════════════════════════════════════

/// RECONCILED GREEN (phase7.3 `p7-3-11`, in-commit with the migration) — a
/// badged leaf `Text` renders its inner under its own arena id via the runtime
/// paint-walk. The pre-migration direct `paint_into_mock` inline-paint fallback
/// is GONE (the wrapper paints only the badge overlay), so this baseline is
/// re-homed to `insert_dyn(subject) + set_root + layout + runtime.paint`. AP#18:
/// reverting the `register_children` insert severs the inner → it is never an
/// arena node → the runtime walk paints no paragraph → this re-REDs (the dual
/// re-RED gate, jointly with the 5 non-reactive severance reds).
#[test]
fn badged_widget_leaf_text_renders() {
    let paragraphs = on_main(|| {
        let subject =
            openapp_widget::build_arena::paint_build(|| text("hello").badge(Badge::dot()));
        paragraph_draw_count_mounted(Box::new(subject), 9403)
    });
    assert!(
        paragraphs >= 1,
        "a badged leaf Text must render its inner under its own arena id via the \
         runtime paint-walk (phase7.3 p7-3-11 — the inline `self.inner.paint` \
         severance shortcut is gone; the wrapper stamps only the badge overlay). \
         paragraphs={paragraphs}"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. A bare `Text` paints a paragraph, so
/// the paint harness + paragraph counter work; a badged-Text render RED (were it
/// to occur) would then be attributable to the wrapper.
#[test]
fn badged_widget_control_bare_text_renders() {
    let paragraphs = on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 40.0,
            },
        };
        let mut painter = openapp_widgets_testkit::MockPainter::new();
        openapp_widgets_testkit::paint_prepared_fixture(
            (
                &text("hello"),
                bounds,
                &openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()),
            ),
            &mut painter,
        );
        painter.paragraph_calls().count()
    });
    assert!(
        paragraphs >= 1,
        "control: a bare Text must render a paragraph (harness sanity). \
         paragraphs={paragraphs}"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 2 — ARENA-REACHABILITY  ·  SUBJECT RED, CONTROL GREEN
//  Is the inner body reachable via the live `rt.arena()` `children()` walk?
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed) — the inner `Text` of `text(..).badge(..)` is NOT in
/// the arena: `BadgedWidget::register_children` is the default no-op so the inner
/// is never `insert_dyn`'d, and `children()` delegates to the inner's (empty)
/// leaf `children`, so the live walk finds no `Text`.
#[test]
fn badged_widget_inner_text_reachable_in_arena() {
    let found = on_main(|| {
        let subject = || WidgetApp::root(text("marker").badge(Badge::dot()));
        let app = WidgetApp::new(subject);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        {
            // mounted: inspect registration reachability independently of layout and visibility.
            rt.find(
                openapp_platform::query::Query::type_name("Text")
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some()
    });
    assert!(
        found,
        "SEVERANCE BUG: the inner Text of a BadgedWidget is not reachable in the \
         live arena. `BadgedWidget::register_children` is a no-op (default \
         widget.rs:272) so the inner is never inserted; `children()` delegates to \
         the inner's own (empty leaf) children so the walk finds nothing. FIX: \
         register the badged inner into the arena."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME `Text` mounted DIRECTLY as the
/// app root IS reachable in the arena, proving the walk + harness work.
#[test]
fn badged_widget_control_bare_text_reachable_in_arena() {
    let found = on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(text("marker")));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        {
            // mounted: inspect registration reachability independently of layout and visibility.
            rt.find(
                openapp_platform::query::Query::type_name("Text")
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some()
    });
    assert!(
        found,
        "control: a bare Text mounted as root must be reachable in the arena \
         (harness sanity)"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 3 — REACTIVE-SWAP  ·  SUBJECT RED (headline), CONTROL GREEN
//  `dynamic` mints its subtree AND installs its rebuild trigger ONLY in
//  `register_children`; its own `paint` is a no-op. Severed → blank + never swaps.
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed, HEADLINE) — reactive `dynamic` content inside a
/// `BadgedWidget` never registers, so it paints nothing (blank) and never swaps
/// its child leaf type on a signal flip.
#[test]
fn badged_widget_reactive_content_registers_and_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        let subject = {
            let key = key.clone();
            move || WidgetApp::root(reactive_content(key.clone()).badge(Badge::dot()))
        };
        let app = WidgetApp::new(subject);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let node = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        };
        let found = node.is_some();
        let (tb, ta) = match node {
            Some(nid) => {
                let tb = dynamic_child_type(rt, nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(rt, nid);
                (tb, ta)
            }
            None => (None, None),
        };
        (found, tb, ta)
    });

    assert!(
        found,
        "SEVERANCE BUG: reactive `dynamic` content inside a BadgedWidget is \
         not reachable in the live arena. `BadgedWidget::register_children` is a \
         no-op, so the Dynamic node never registers → never mints its initial \
         subtree (blank) → never installs its rebuild trigger (never swaps). FIX: \
         register the badged inner into the arena."
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "badged reactive content initial arm (key=0) must be a Container"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "badged reactive content must swap Container -> Text on key flip"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME `dynamic` mounted DIRECTLY
/// as the app root registers into the arena and swaps Container -> Text.
#[test]
fn badged_widget_control_bare_dynamic_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        let app = WidgetApp::new({
            let key = key.clone();
            move || WidgetApp::root(reactive_content(key.clone()))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let node = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        };
        let found = node.is_some();
        let (tb, ta) = match node {
            Some(nid) => {
                let tb = dynamic_child_type(rt, nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(rt, nid);
                (tb, ta)
            }
            None => (None, None),
        };
        (found, tb, ta)
    });

    assert!(
        found,
        "control: a bare `dynamic` mounted as root must be reachable in the \
         arena (harness sanity)"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "control: initial arm (key=0)"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "control: bare dynamic must swap Container -> Text on key flip"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 4 — SELF-REPAINT  ·  SUBJECT RED, CONTROL GREEN
//  A child that programmatically mutates paint state + calls
//  `request_self_repaint` no-ops when `own_id` is never bound — `widget_id_sink`
//  is only read by the arena at insert (`arena.rs:1519`), which never runs for a
//  severed child.
// ═════════════════════════════════════════════════════════════════════════════

/// Leaf probe whose `own_id` is a SHARED cell so the test can drive the
/// programmatic self-repaint gesture after mount. Its `widget_id_sink` exposes
/// the cell exactly as the SceneView `own_id` fix does (`scene_view.rs:879`).
struct RepaintProbe {
    sizing: openapp_widget::LayoutStyle,
    own_id: openapp_widget::IdPublication,
}

impl Renderable for RepaintProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for RepaintProbe {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for RepaintProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        false
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "RepaintProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.own_id);
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
}

/// Replay the production self-repaint gesture (`scene_view.rs:357-365`) through
/// the shared cell iff `own_id` is bound, then read the framework dirty channel.
/// Returns (own_id_bound, queue_carries_PaintOnly, has_pending).
fn drive_self_repaint(sink: &openapp_widget::IdPublication) -> (bool, bool, bool) {
    // Drain any layout-enqueued dirty so the reading is attributable to the gesture.
    let _ = SignalRuntime::take_pending_widget_dirty();
    let bound = sink.read_only().peek();
    if let Some(id) = bound {
        SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::PaintOnly);
        SignalRuntime::mark_pending_paint();
    }
    let dirty = SignalRuntime::take_pending_widget_dirty();
    let has_paintonly = dirty.iter().any(|(_, t)| *t == FieldTag::PaintOnly);
    (bound.is_some(), has_paintonly, SignalRuntime::has_pending())
}

/// EXPECTED RED (severed) — inside a `BadgedWidget` the probe is never inserted,
/// so `widget_id_sink` is never read, `own_id` stays `None`, the gesture no-ops,
/// and nothing lands on the pending-widget-dirty queue.
#[test]
fn badged_widget_self_repaint_marks_paint_dirty() {
    let (bound, has_paintonly, pending) = on_main(|| {
        let own_id = openapp_widget::IdPublication::new();
        let probe = RepaintProbe {
            sizing: openapp_widget::LayoutStyle::default(),
            own_id: own_id.clone(),
        };
        let subject = probe.badge(Badge::dot());

        let mut runtime = Runtime::new(wid(9401));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(subject));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        drive_self_repaint(&own_id)
    });

    assert!(
        bound,
        "SEVERANCE BUG: a badged RepaintProbe's own_id is never bound. \
         `BadgedWidget::register_children` is a no-op so the probe is never \
         inserted → its `widget_id_sink` is never read (arena.rs:1519) → own_id \
         stays None → a programmatic self-repaint gesture no-ops. FIX: register \
         the badged inner into the arena."
    );
    assert!(
        has_paintonly,
        "the self-repaint gesture must enqueue (own_id, PaintOnly) on the \
         pending-widget-dirty queue"
    );
    assert!(
        pending,
        "the self-repaint gesture must also owe a paint (mark_pending_paint) so \
         the orchestrator schedules a frame"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME probe mounted DIRECTLY as the
/// arena root has its `own_id` bound at `insert_dyn` (arena.rs:1519), so the
/// gesture marks it paint-dirty + owes a paint.
#[test]
fn badged_widget_control_bare_probe_self_repaint_marks_paint_dirty() {
    let (bound, has_paintonly, pending) = on_main(|| {
        let own_id = openapp_widget::IdPublication::new();
        let probe = RepaintProbe {
            sizing: openapp_widget::LayoutStyle::default(),
            own_id: own_id.clone(),
        };

        let mut runtime = Runtime::new(wid(9402));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(probe));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        drive_self_repaint(&own_id)
    });

    assert!(
        bound,
        "control: a bare probe mounted as arena root must have its own_id bound \
         at insert_dyn (arena.rs:1519) — harness sanity"
    );
    assert!(
        has_paintonly,
        "control: the gesture must enqueue (id, PaintOnly)"
    );
    assert!(pending, "control: the gesture must owe a paint");
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 5 — TEXT-MODEL  ·  SUBJECT RED, CONTROL GREEN
//  A `TextField` registers its `Box<dyn TextModel>` from `register_text_model`
//  (fired at `arena.rs:1465`). Severed → never registered → not editable.
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed) — a badged `TextField`'s model never enters the
/// window's `TextModelRegistry` (its `register_text_model` never fires), so the
/// registry count does not grow.
#[test]
fn badged_widget_text_field_grows_text_registry() {
    let (before, after) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9501));
        let before = runtime.arena().text_registry().count();
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )))
        .build();
        let subject = field.badge(Badge::dot());
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(subject));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        let after = runtime.arena().text_registry().count();
        (before, after)
    });
    assert!(
        after > before,
        "SEVERANCE BUG: a badged TextField's text model is not registered. \
         `BadgedWidget::register_children` is a no-op so the field is never \
         inserted → its `register_text_model` never fires (arena.rs:1465) so the \
         text-model registry count does not grow (before={before}, after={after}). \
         FIX: register the badged inner into the arena."
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME `TextField` inserted DIRECTLY
/// registers its model, growing the text-model registry count.
#[test]
fn badged_widget_control_bare_text_field_grows_text_registry() {
    let (before, after) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9502));
        let before = runtime.arena().text_registry().count();
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )))
        .build();
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        let after = runtime.arena().text_registry().count();
        (before, after)
    });
    assert!(
        after > before,
        "control: a bare TextField inserted via insert_dyn must grow the \
         text-model registry (harness sanity; before={before}, after={after})"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 6 — FINDABLE (Cmd+F)  ·  SUBJECT RED, CONTROL GREEN
//  `register_findable` (fired at `arena.rs:1494`) makes a field visible to the
//  per-window FindBar drain. Severed → registry has nothing for it.
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed) — a badged `TextField` is not reachable in the arena
/// and registers nothing findable, so a live ⌘F over it finds no match.
#[test]
fn badged_widget_text_field_is_findable() {
    let (reachable, is_findable) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9601));
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "the quick the".to_string(),
        )))
        .build();
        let subject = field.badge(Badge::dot());
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(subject));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        // The field is severed from the arena, so it has no id to check.
        match runtime
            .find(
                openapp_platform::query::Query::type_name("TextField")
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        {
            Some(field_id) => (
                true,
                runtime
                    .arena()
                    .findable_registry()
                    .is_widget_findable(field_id),
            ),
            None => (false, false),
        }
    });
    assert!(
        reachable,
        "SEVERANCE BUG: a badged TextField is not reachable in the live arena, \
         so it cannot be registered as Findable — its `register_findable` never \
         fires (arena.rs:1494). A live ⌘F over the badged field finds no match. \
         FIX: register the badged inner into the arena."
    );
    assert!(
        is_findable,
        "the badged TextField must register as Findable (is_widget_findable)"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME `TextField` inserted DIRECTLY
/// registers as Findable, so the FindBar drain gate reports it findable.
#[test]
fn badged_widget_control_bare_text_field_is_findable() {
    let is_findable = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9602));
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "the quick the".to_string(),
        )))
        .build();
        let (field_id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(field_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure-local `runtime` (the p7-3-01b `let` binding
        // that used to force that order is no longer needed).
        runtime
            .arena()
            .findable_registry()
            .is_widget_findable(field_id)
    });
    assert!(
        is_findable,
        "control: a bare TextField inserted via insert_dyn must register as \
         Findable (is_widget_findable == true; harness sanity)"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 7 — DROP-TARGET  ·  SUBJECT RED, CONTROL GREEN
//  A `DropTarget` child registers its erased handler from `register_drop_targets`
//  (fired at `arena.rs:1553`), keyed by the child's arena id. Severed → no id, no
//  registration.
// ═════════════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct Row {
    label: String,
}
impl Row {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct OneNodeModel {
    notifier: openapp_model::TreeNotifier,
    row: Row,
}
impl openapp_model::TreeNavigation for OneNodeModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(
        &self,
        _id: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(vec![])
    }
}

impl openapp_model::ModelPublisher for OneNodeModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for OneNodeModel {
    type Item = Row;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<Row> {
        let node: &Row = { &self.row };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        let node: &Row = { &self.row };
        node.is_expandable()
    }
}

fn one_node_tree(sink: Rc<RefCell<Vec<Vec<PathBuf>>>>) -> Tree<OneNodeModel> {
    let tree = Tree::new(
        OneNodeModel {
            notifier: Default::default(),
            row: Row {
                label: "root".into(),
            },
        },
        openapp_widgets::TreeCell::display,
    );
    // Owner ruling #1: the DragPayload drop is a one-shot Event.
    tree.dropped()
        .listen(move |d| sink.borrow_mut().push(d.payload.paths.clone()));
    tree
}

/// EXPECTED RED (severed) — a badged `Tree` drop target is never registered: the
/// Tree is not in the arena so its `register_drop_targets` never fires (no id, no
/// erased handler), and a file drop routes nothing.
#[test]
fn badged_widget_tree_registers_drop_target() {
    let (reachable, has_target) = on_main(|| {
        let dropped: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
        let subject = one_node_tree(Rc::clone(&dropped)).badge(Badge::dot());

        let mut arena = WidgetArena::new();
        let (badged_id, _h) = arena.insert_dyn(Box::new(subject));

        // The Tree is owned-by-value inside BadgedWidget, never an arena node.
        let res = {
            // Constructor-only fixture: pin the declared owned child edge directly.
            let mut registered = Vec::new();
            arena.structural_children(badged_id, &mut registered);
            registered.into_iter().find(|child| {
                arena
                    .get(*child)
                    .is_some_and(|widget| widget.type_name() == "Tree")
            })
        };
        match res {
            Some(tree_id) => (true, arena.has_drop_target::<DragPayload>(tree_id)),
            None => (false, false),
        }
    });
    assert!(
        reachable,
        "SEVERANCE BUG: a badged Tree is not reachable in the arena, so its \
         `register_drop_targets` never fires (arena.rs:1553) and no erased \
         DragPayload handler is registered under any id — a file drop routes \
         nothing. FIX: register the badged inner into the arena."
    );
    assert!(
        has_target,
        "the badged Tree must register an erased DragPayload drop target"
    );
}

/// NON-VACUITY CONTROL — EXPECTED GREEN. The SAME `Tree` inserted DIRECTLY
/// registers its erased DragPayload drop target, and an invoked drop reaches its
/// `on_drop` handler.
#[test]
fn badged_widget_control_bare_tree_registers_drop_target() {
    let (has_target, invoked, recorded) = on_main(|| {
        let dropped: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
        let tree = one_node_tree(Rc::clone(&dropped));

        let mut arena = WidgetArena::new();
        let (tree_id, _h) = arena.insert_dyn(Box::new(tree));

        let has_target = arena.has_drop_target::<DragPayload>(tree_id);
        let payload = DragPayload::new(vec![PathBuf::from("notes.md")]);
        let invoked = arena.invoke_drop_target::<DragPayload>(
            tree_id,
            payload,
            openapp_geo::space::Point::new(4.0, 4.0),
        );
        SignalRuntime::flush();
        let recorded = !dropped.borrow().is_empty();
        (has_target, invoked, recorded)
    });
    assert!(
        has_target,
        "control: a bare Tree inserted via insert_dyn must register an erased \
         DragPayload drop target (harness sanity)"
    );
    assert!(
        invoked,
        "control: an invoked DragPayload drop over row 0 must be accepted"
    );
    assert!(
        recorded,
        "control: the invoked drop must reach the Tree's on_drop handler"
    );
}
