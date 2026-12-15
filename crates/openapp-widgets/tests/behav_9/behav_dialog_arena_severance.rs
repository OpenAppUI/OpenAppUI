//! WITNESS BATTERY — the full arena-severance blast radius of `Dialog`.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE DEBT THIS CHARACTERIZES (architectural_debt.md Entry 1)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The framework's D1 binding is "everything in the scene is a Widget in the
//! per-window arena." `Dialog` VIOLATES it: it holds its body `content: C`
//! (and `actions: Vec<A>`) INLINE, by value, paints them via a direct
//! `self.content.paint(ctx, inner_rect)` shortcut (`dialog.rs:387`), and ships
//! a deliberately-EMPTY `children()` (`dialog.rs:462-469`) + a deliberate NO-OP
//! `register_children` (`dialog.rs:470-475`). Because the body is never handed
//! to `WidgetArena::insert_dyn`, NONE of the arena-keyed hooks that funnel
//! through insert fire for it:
//!
//!   - `register_children`  (mint reactive subtree + install rebuild trigger)
//!   - `register_text_model`(text-model registry — editability through the tree)
//!   - `insert_inner`       (mints the canonical WidgetId → arena reachability)
//!   - `register_findable`  (Cmd+F registry)
//!   - `widget_id_sink`→`own_id` bind (programmatic self-repaint)
//!   - `register_drop_targets` (drop registry)
//!
//! Same bug CLASS as the already-fixed SceneView programmatic-pan freeze (a
//! non-registering wrapper severing a child's arena hooks).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  MATRIX (one `#[test]` per hook + its bare-mount NON-VACUITY CONTROL)
//!
//! Every test ASSERTS THE DESIRED / CORRECT behavior: GREEN where `Dialog`
//! works, RED where the inline-severance breaks the hook. The control mounts the
//! SAME child DIRECTLY as the root so a RED inside `Dialog` is attributable to
//! the wrapper, not harness misuse.
//!
//!   HOOK 1  RENDER          leaf `text`/`container`  → GREEN even severed
//!                           (the inline `self.content.paint` fallback still
//!                            paints leaf + dual-mode bodies — severance is
//!                            SPECIFIC, not total)
//!   HOOK 2  ARENA-REACH     `text("marker")`         → RED (body not in arena)
//!   HOOK 3  REACTIVE-SWAP   `dynamic`           → RED (never mints/swaps)
//!   HOOK 4  SELF-REPAINT    `RepaintProbe`           → RED (own_id never bound)
//!   HOOK 5  TEXT-MODEL      `text_field`             → RED (never registered)
//!   HOOK 6  FINDABLE (⌘F)   `text_field`             → RED (never registered)
//!   HOOK 7  DROP-TARGET     `Tree::on_drop`          → RED (never registered)
//!
//! The RED tests are the DELIVERABLE. They fail NOW for the severance reason and
//! flip GREEN once the Dialog body is arena-migrated (a later step). DO NOT
//! `#[ignore]`, weaken, invert, or fix them.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use common::{on_main, MockPainter};

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{
    dynamic, Dynamic, EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget,
    WidgetApp, WidgetArena,
};
use openapp_widgets::tree::Tree;
use openapp_widgets::{container, text, text_field, Dialog, DragPayload, TextField};

// ─────────────────────────────────────────────────────────────────────────────
// Shared helpers
// ─────────────────────────────────────────────────────────────────────────────

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Install both registry factories once per test binary (mirrors the fb4 /
/// seam_p3_7 harnesses). The Findable + text-model registry factories are what
/// make `register_findable` / `register_text_model` resolve real registries at
/// `insert_dyn` time — without them a bare-field control cannot green.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::install_default_text_model_registry_factory();
    });
}
fn collect_reachable(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    let Some(w) = arena.get(root) else {
        return;
    };
    out.push(root);
    let mut kids = Vec::new();
    w.children(&mut kids);
    for k in kids {
        collect_reachable(arena, k, out);
    }
}
fn dynamic_child_type(arena: &WidgetArena, node_id: WidgetId) -> Option<&'static str> {
    let w = arena.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(arena.get(child)?.type_name())
}

/// A `dynamic` keyed on a `Signal<i32>` building a structurally different
/// child per key (0 = Container, else = Text) so the swap is observable through
/// distinct `type_name()`s. Verbatim from the reference witness.
fn reactive_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    })
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 1 — RENDER (baseline)  ·  BOTH expected GREEN
// Proves severance is SPECIFIC, not total: the inline `self.content.paint`
// fallback (dialog.rs:387) still paints leaf + dual-mode bodies.
// ═════════════════════════════════════════════════════════════════════════════

/// Count paragraph draws emitted when `w` is mounted as a Runtime root and
/// painted at 800×600.
fn paragraph_draw_count(w: impl FnOnce() -> Box<dyn Widget>, window: u64) -> usize {
    let mut runtime = Runtime::new(wid(window));
    // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
    let w = runtime.scope_run(w);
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

/// EXPECTED GREEN (control) — a bare leaf `text` mounted as root paints its
/// paragraph. Proves the harness renders text at all.
#[test]
fn dialog_control_bare_text_renders() {
    let n = on_main(|| paragraph_draw_count(|| Box::new(text("hello")), 9101));
    assert!(
        n >= 1,
        "control: a bare Text mounted as root must emit ≥1 DrawParagraph \
         (harness sanity)"
    );
}

/// EXPECTED GREEN (severed hook stays green) — a leaf `text` as `Dialog` BODY
/// still paints, because `Dialog::paint` inline-calls `self.content.paint`
/// (dialog.rs:387). Severance breaks ARENA hooks, NOT the leaf render path.
#[test]
fn dialog_leaf_text_renders() {
    let n = on_main(|| paragraph_draw_count(|| Box::new(Dialog::new(text("hello"))), 9102));
    assert!(
        n >= 1,
        "Dialog must inline-paint a leaf Text body via the self.content.paint \
         fallback (dialog.rs:387) — severance is specific to arena hooks, the \
         leaf render still works. Paragraph draws = {n}"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 2 — ARENA-REACHABILITY  ·  control GREEN / subject RED
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (control) — a bare `text("marker")` mounted as root IS
/// reachable in the live arena (it entered via insert_dyn).
#[test]
fn dialog_control_bare_text_reachable_in_arena() {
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
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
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
        "control: a bare Text mounted as root must be reachable via the arena \
         children() walk (harness sanity)"
    );
}

/// EXPECTED RED (severance) — the SAME `text("marker")` as `Dialog` body is
/// NOT reachable in the live arena: `Dialog::register_children` is a no-op
/// (dialog.rs:470) and `Dialog::children` is empty (dialog.rs:462), so the body
/// never entered the arena. Greens on the Dialog arena migration.
#[test]
fn dialog_content_reachable_in_arena() {
    let found = on_main(|| {
        let dlg = || WidgetApp::root(Dialog::new(text("marker")));
        let app = WidgetApp::new(dlg);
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
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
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
        "SEVERANCE: a Text body inside a Dialog must be reachable in the live \
         arena. Dialog::children() is empty + Dialog::register_children is a \
         no-op, so the body never enters the arena — every arena-keyed hook is \
         severed. FIX: register the dialog body into the arena."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 3 — REACTIVE-SWAP  ·  control GREEN / subject RED  (the headline bug)
// `dynamic` mints its initial subtree AND installs its rebuild trigger
// ONLY in register_children; its own paint is an unconditional no-op.
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (control) — a bare `dynamic` as root registers into the
/// arena and swaps Container → Text on a signal flip.
#[test]
fn dialog_control_bare_dynamic_registers_and_swaps() {
    let (found, tb, ta) = on_main(|| {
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
            // mounted: observe constructor registration before layout or teardown.
            rt.find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        };
        match node {
            Some(nid) => {
                let tb = dynamic_child_type(&rt.arena(), nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(&rt.arena(), nid);
                (true, tb, ta)
            }
            None => (false, None, None),
        }
    });
    assert!(found, "control: a bare dynamic must be reachable (sanity)");
    assert_eq!(tb, Some("Container"), "control: initial arm (key=0)");
    assert_eq!(
        ta,
        Some("Text"),
        "control: swap Container → Text on key flip"
    );
}

/// EXPECTED RED (severance) — the SAME reactive content as `Dialog` body never
/// registers (Dialog::register_children no-op) → the Dynamic node is not in the
/// arena, so it never mints its subtree (blank dialog) and never installs its
/// rebuild trigger (never swaps). Greens on the Dialog arena migration.
#[test]
fn dialog_reactive_content_registers_and_swaps() {
    let (found, tb, ta) = on_main(|| {
        let key = Signal::new(0i32);
        let dlg = {
            let key = key.clone();
            move || WidgetApp::root(Dialog::new(reactive_content(key.clone())))
        };
        let app = WidgetApp::new(dlg);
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
            // mounted: observe constructor registration before layout or teardown.
            rt.find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        };
        match node {
            Some(nid) => {
                let tb = dynamic_child_type(&rt.arena(), nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(&rt.arena(), nid);
                (true, tb, ta)
            }
            None => (false, None, None),
        }
    });
    assert!(
        found,
        "SEVERANCE (headline bug): reactive dynamic content inside a Dialog \
         is not reachable in the live arena. Dialog::register_children is a \
         no-op, so the Dynamic node never registers → never mints its initial \
         subtree (blank dialog) → never installs its rebuild trigger (never \
         swaps). FIX: register the dialog body into the arena."
    );
    assert_eq!(tb, Some("Container"), "dialog reactive initial arm (key=0)");
    assert_eq!(
        ta,
        Some("Text"),
        "dialog reactive must swap Container → Text"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 4 — SELF-REPAINT  ·  control GREEN / subject RED
// A child that mutates paint-state and calls request_self_repaint no-ops when
// own_id is never bound — widget_id_sink is only read by the arena at insert
// (arena.rs:1519), which never runs for a severed child.
// ═════════════════════════════════════════════════════════════════════════════

/// A leaf probe whose `own_id` cell is SHARED (`Rc`) so the test can drive the
/// programmatic self-repaint gesture after mount. The arena binds `own_id` at
/// insert via `widget_id_sink` (arena.rs:1519-1520); a severed probe never gets
/// that write, so its sink stays `None`.
struct RepaintProbe {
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

impl Widget for RepaintProbe {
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

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "RepaintProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.own_id);
    }
}

/// Drive the exact production self-repaint gesture (SceneView `set_viewport`
/// funnel, scene_view.rs:357-365) through the shared `sink`: if `own_id` was
/// bound at mount, enqueue a PaintOnly widget-dirty + mark pending paint.
/// Returns `(own_id_bound, dirty_has_paintonly, has_pending)`.
fn drive_self_repaint(sink: &openapp_signals::ReadSignal<Option<WidgetId>>) -> (bool, bool, bool) {
    // Drain any pre-existing pending dirty so the read is attributable.
    let _ = SignalRuntime::take_pending_widget_dirty();
    let bound = sink.peek();
    if let Some(id) = bound {
        SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::PaintOnly);
        SignalRuntime::mark_pending_paint();
    }
    let dirty = SignalRuntime::take_pending_widget_dirty();
    let dirty_ok = dirty.iter().any(|(_, t)| *t == FieldTag::PaintOnly);
    (bound.is_some(), dirty_ok, SignalRuntime::has_pending())
}

/// EXPECTED GREEN (control) — a bare probe as root binds its `own_id` at insert
/// (arena.rs:1520), so the programmatic self-repaint gesture reaches the
/// framework dirty channel.
#[test]
fn dialog_control_bare_probe_self_repaint_marks_dirty() {
    let (bound, dirty_ok, has_pending) = on_main(|| {
        let probe = RepaintProbe {
            own_id: openapp_widget::IdPublication::new(),
        };
        let sink = probe.own_id.read_only();
        let mut runtime = Runtime::new(wid(9401));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(probe));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 200.0,
            height: 200.0,
        });
        drive_self_repaint(&sink)
    });
    assert!(
        bound,
        "control: a bare probe as root must bind own_id at insert \
         (arena.rs:1520 reads widget_id_sink)"
    );
    assert!(
        dirty_ok && has_pending,
        "control: the programmatic self-repaint gesture must reach the dirty \
         queue (PaintOnly) + arm pending paint"
    );
}

/// EXPECTED RED (severance) — the SAME probe as `Dialog` body is never inserted,
/// so `widget_id_sink` is never read, `own_id` stays `None`, the self-repaint
/// gesture no-ops, and the framework dirty channel stays empty. Greens on the
/// Dialog arena migration.
#[test]
fn dialog_content_self_repaint_marks_dirty() {
    let (bound, dirty_ok, has_pending) = on_main(|| {
        let probe = RepaintProbe {
            own_id: openapp_widget::IdPublication::new(),
        };
        let sink = probe.own_id.read_only();
        let mut runtime = Runtime::new(wid(9402));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| Dialog::new(probe));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 200.0,
            height: 200.0,
        });
        drive_self_repaint(&sink)
    });
    assert!(
        bound,
        "SEVERANCE: a probe inside a Dialog must have its own_id bound at mount \
         so a programmatic request_self_repaint reaches the dirty queue. \
         Dialog::register_children is a no-op → the probe never enters the arena \
         → widget_id_sink (arena.rs:1519) is never read → own_id stays None → \
         the self-repaint gesture no-ops. FIX: register the dialog body."
    );
    assert!(
        dirty_ok && has_pending,
        "SEVERANCE: the self-repaint gesture must reach the framework dirty \
         channel (PaintOnly + pending paint); severed, it marks nothing."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 5 — TEXT-MODEL  ·  control GREEN / subject RED
// A TextField registers its Box<dyn TextModel> in the window registry from
// register_text_model (fired at arena.rs:1465). Severed → never registered.
// ═════════════════════════════════════════════════════════════════════════════

fn seeded_field(content: &str) -> TextField<EditHistory<openapp_text::GapBuffer>> {
    text_field(EditHistory::new(openapp_text::GapBuffer::from(
        content.to_string(),
    )))
    .build()
}

/// Text-model registry count after inserting `w` as root, minus the count
/// before insert.
fn text_registry_growth(w: impl FnOnce() -> Box<dyn Widget>, window: u64) -> (usize, usize) {
    let mut runtime = Runtime::new(wid(window));
    let before = runtime.arena().text_registry().count();
    // p7-3-06a: construct IN-SESSION, after the `before` read so in-session
    // registration growth is still attributed (assertions unchanged).
    let w = runtime.scope_run(w);
    let (root_id, _h) = runtime.insert_dyn_scoped(w);
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 320.0,
        height: 200.0,
    });
    let after = runtime.arena().text_registry().count();
    (before, after)
}

/// EXPECTED GREEN (control) — a bare `text_field` as root grows the text-model
/// registry via its `register_text_model` hook (fired at arena.rs:1465).
#[test]
fn dialog_control_bare_field_registers_text_model() {
    let (before, after) = on_main(|| {
        install_defaults();
        text_registry_growth(|| Box::new(seeded_field("hi")), 9501)
    });
    assert!(
        after > before,
        "control: a bare text_field must grow the text-model registry \
         (before={before}, after={after})"
    );
}

/// EXPECTED RED (severance) — the SAME `text_field` as `Dialog` body never
/// registers its text model: Dialog::register_children is a no-op so the field
/// is never inserted, so its register_text_model (arena.rs:1465) never fires
/// and the registry count does not grow → the field is not editable through the
/// live tree. Greens on the Dialog arena migration.
#[test]
fn dialog_content_registers_text_model() {
    let (before, after) = on_main(|| {
        install_defaults();
        text_registry_growth(|| Box::new(Dialog::new(seeded_field("hi"))), 9502)
    });
    assert!(
        after > before,
        "SEVERANCE: a text_field inside a Dialog must register its text model so \
         it is editable through the live tree. Dialog::register_children is a \
         no-op → the field is never inserted → register_text_model \
         (arena.rs:1465) never fires → registry count unchanged \
         (before={before}, after={after}). FIX: register the dialog body."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 6 — FINDABLE (⌘F)  ·  control GREEN / subject RED
// register_findable (fired at arena.rs:1490) is what makes a field visible to
// the per-window FindBar's find_target_id drain. Severed → registry has nothing.
// ═════════════════════════════════════════════════════════════════════════════

/// Is ANY id reachable from `root` registered as Findable? (For the control the
/// field IS the root; for the severed subject only the Dialog is reachable and
/// it is not Findable.)
fn any_reachable_findable(runtime: &Runtime, root: WidgetId) -> bool {
    let mut ids = Vec::new();
    collect_reachable(&runtime.arena(), root, &mut ids);
    let arena_ref = runtime.arena();
    let registry = arena_ref.findable_registry();
    ids.iter().any(|id| registry.is_widget_findable(*id))
}

/// EXPECTED GREEN (control) — a bare `text_field` as root registers as Findable
/// (register_findable at arena.rs:1490), so ⌘F can target it.
#[test]
fn dialog_control_bare_field_registers_findable() {
    let findable = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9601));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(seeded_field("the quick the")));
        runtime.set_root(root_id);
        // The bare field IS the root — assert directly on its id too.
        let arena_ref = runtime.arena();
        let registry = arena_ref.findable_registry();
        registry.is_widget_findable(root_id) && registry.findable_id_for(root_id).is_some()
    });
    assert!(
        findable,
        "control: a bare text_field must register as Findable \
         (is_widget_findable == true, findable_id_for == Some)"
    );
}

/// EXPECTED RED (severance) — the SAME `text_field` as `Dialog` body is not
/// Findable through the live tree: Dialog::register_children is a no-op so the
/// field is never inserted, so register_findable (arena.rs:1490) never fires and
/// no reachable id is findable → a live ⌘F over the dialog body finds no match.
/// Greens on the Dialog arena migration.
#[test]
fn dialog_content_registers_findable() {
    let findable = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9602));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| Dialog::new(seeded_field("the quick the")));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        any_reachable_findable(&runtime, root_id)
    });
    assert!(
        findable,
        "SEVERANCE: a text_field inside a Dialog must register as Findable so ⌘F \
         can target it. Dialog::register_children is a no-op → the field is \
         never inserted → register_findable (arena.rs:1490) never fires → no \
         reachable id is findable → ⌘F over the dialog body finds nothing. FIX: \
         register the dialog body."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 7 — DROP-TARGET  ·  control GREEN / subject RED
// A DropTarget child registers its erased handler from register_drop_targets
// (fired at arena.rs:1553), keyed by the child's arena id. Severed → no id, no
// registration.
// ═════════════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct DropRow {
    label: String,
}

impl DropRow {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for DropRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct MiniTreeModel {
    notifier: openapp_model::TreeNotifier,
    root: DropRow,
}

impl openapp_model::TreeNavigation for MiniTreeModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(
        &self,
        _id: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(Vec::new())
    }
}

impl openapp_model::ModelPublisher for MiniTreeModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for MiniTreeModel {
    type Item = DropRow;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<DropRow> {
        let node: &DropRow = { &self.root };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        let node: &DropRow = { &self.root };
        node.is_expandable()
    }
}

/// Build a `Tree` whose `dropped()` one-shot records the dropped target's
/// label into `sink` (the single node is "root"; owner ruling #1: the
/// consumer resolves the `NodeId` payload through its own model).
fn drop_recording_tree(sink: Rc<RefCell<Vec<String>>>) -> Tree<MiniTreeModel> {
    let tree = Tree::new(
        MiniTreeModel {
            notifier: Default::default(),
            root: DropRow {
                label: "root".into(),
            },
        },
        openapp_widgets::TreeCell::display,
    );
    tree.dropped().listen(move |d| {
        debug_assert_eq!(d.target, 0, "the single-node model has only root");
        sink.borrow_mut().push("root".to_string());
    });
    tree
}

/// First reachable id from `root` carrying a `DragPayload` drop target.
fn any_reachable_drop_target(arena: &WidgetArena, root: WidgetId) -> Option<WidgetId> {
    let mut ids = Vec::new();
    collect_reachable(arena, root, &mut ids);
    ids.into_iter()
        .find(|id| arena.has_drop_target::<DragPayload>(*id))
}

/// EXPECTED GREEN (control) — a bare `Tree` inserted into the arena registers
/// its DragPayload drop target (register_drop_targets at arena.rs:1553); an
/// invoked drop routes to the installed on_drop handler.
#[test]
fn dialog_control_bare_tree_registers_drop_target() {
    let (reachable, fired) = on_main(|| {
        let dropped: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let tree = drop_recording_tree(Rc::clone(&dropped));
        tree.expand(0);
        let mut arena = WidgetArena::new();
        let (id, _h) = arena.insert_dyn(Box::new(tree));

        let reachable = any_reachable_drop_target(&arena, id).is_some();
        // A background release (far below the last row) resolves to root.
        let invoked = arena.invoke_drop_target::<DragPayload>(
            id,
            DragPayload::new(vec![PathBuf::from("notes.md")]),
            openapp_geo::space::Point::new(4.0, 2000.0),
        );
        SignalRuntime::flush();
        (reachable, invoked && !dropped.borrow().is_empty())
    });
    assert!(
        reachable,
        "control: a bare Tree must register a DragPayload drop target reachable \
         via the arena (arena.rs:1553)"
    );
    assert!(
        fired,
        "control: an invoked DragPayload drop must route to the Tree::on_drop \
         handler"
    );
}

/// EXPECTED RED (severance) — the SAME `Tree` as `Dialog` body registers no drop
/// target: Dialog::register_children is a no-op so the Tree is never inserted,
/// so register_drop_targets (arena.rs:1553) never fires and no reachable id
/// carries a DragPayload target → a file drop over the dialog body routes
/// nothing. Greens on the Dialog arena migration.
#[test]
fn dialog_content_registers_drop_target() {
    let reachable = on_main(|| {
        let dropped: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let tree = drop_recording_tree(Rc::clone(&dropped));
        tree.expand(0);
        // p7-3-06a: bare-arena mount — construct under a session for THIS
        // arena (the 06c Rc<RefCell> + with_build_arena_scope idiom), then
        // unwrap back to the plain value for the unchanged assertions.
        let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
        let dlg =
            openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || Dialog::new(tree));
        let mut arena = std::rc::Rc::try_unwrap(arena_rc)
            .ok()
            .expect("sole owner")
            .into_inner();
        let (root_id, _h) = arena.insert_dyn(Box::new(dlg));
        any_reachable_drop_target(&arena, root_id).is_some()
    });
    assert!(
        reachable,
        "SEVERANCE: a Tree inside a Dialog must register its DragPayload drop \
         target so a file drop over the dialog body routes to on_drop. \
         Dialog::register_children is a no-op → the Tree is never inserted → \
         register_drop_targets (arena.rs:1553) never fires → no reachable id \
         carries a drop target. FIX: register the dialog body."
    );
}
