//! WITNESS BATTERY — the full arena-severance blast radius of `ModalDialog`.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE DEBT THIS CHARACTERIZES (architectural_debt.md Entry 1)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The framework's D1 binding is "everything in the scene is a Widget in the
//! per-window arena." `ModalDialog<C, A>` VIOLATES it exactly like `Dialog`: it
//! holds its body `content: C` (and `actions: Vec<A>`) INLINE, by value, paints
//! them via a direct `self.content.paint(ctx, inner_rect)` shortcut
//! (`dialog.rs:797`) + `action.paint(ctx, r)` (`dialog.rs:819`), and ships the
//! Widget-trait DEFAULTS for `children()` (empty — `widget.rs:157`) and
//! `register_children` (no-op — `widget.rs:272`): there is NO override of either
//! in `impl Widget for ModalDialog` (`dialog.rs:849-877`). Because the body is
//! never handed to `WidgetArena::insert_dyn`, NONE of the arena-keyed hooks that
//! funnel through insert fire for it:
//!
//!   - `register_children`  (mint reactive subtree + install rebuild trigger)
//!   - `register_text_model`(text-model registry — editability through the tree)
//!   - `insert_inner`       (mints the canonical WidgetId → arena reachability)
//!   - `register_findable`  (Cmd+F registry)
//!   - `widget_id_sink`→`own_id` bind (programmatic self-repaint)
//!   - `register_drop_targets` (drop registry)
//!
//! Same bug CLASS as the already-fixed SceneView programmatic-pan freeze (a
//! non-registering wrapper severing a child's arena hooks), reached here through
//! the public `modal_dialog(child)` composition.
//!
//! `ModalDialog`-SPECIFIC shape note: `ModalDialog::new(visible, content)` takes
//! a caller-owned `Signal<bool>` visibility flag, and `paint` early-returns on
//! `!self.visible.peek()` (`dialog.rs:757`). Every subject here therefore pins
//! `visible = Signal::new(true)` so the body is genuinely on the paint/render
//! path — a RED is attributable to arena severance, NOT to the visibility gate.
//! `A` (the actions type) is unconstrained with no actions configured, so it is
//! pinned to `Spacer` (`ModalDialog::new`).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  MATRIX (one `#[test]` per hook + its bare-mount NON-VACUITY CONTROL)
//!
//! Every test ASSERTS THE DESIRED / CORRECT behavior: GREEN where `ModalDialog`
//! works, RED where the inline-severance breaks the hook. The control mounts the
//! SAME child DIRECTLY as the root so a RED inside `ModalDialog` is attributable
//! to the wrapper, not harness misuse.
//!
//!   HOOK 1  RENDER          leaf `text`               → GREEN even severed
//!                           (the inline `self.content.paint` fallback still
//!                            paints leaf bodies once `visible == true` — the
//!                            severance is SPECIFIC to arena hooks, not total)
//!   HOOK 2  ARENA-REACH     `text("marker")`          → RED (body not in arena)
//!   HOOK 3  REACTIVE-SWAP   `dynamic`            → RED (never mints/swaps)
//!   HOOK 4  SELF-REPAINT    `RepaintProbe`            → RED (own_id never bound)
//!   HOOK 5  TEXT-MODEL      `text_field`              → RED (never registered)
//!   HOOK 6  FINDABLE (⌘F)   `text_field`              → RED (never registered)
//!   HOOK 7  DROP-TARGET     `Tree::on_drop`           → RED (never registered)
//!
//! The RED tests are the DELIVERABLE. They fail NOW for the severance reason and
//! flip GREEN once the ModalDialog body is arena-migrated (a later step). DO NOT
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
use openapp_widgets::{container, text, text_field, DragPayload, ModalDialog, TextField};

// ─────────────────────────────────────────────────────────────────────────────
// Shared helpers
// ─────────────────────────────────────────────────────────────────────────────

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Construct a visible `ModalDialog` around `content`. `visible = true` so the
/// body is on the paint/render path (paint early-returns on `!visible.peek()`,
/// dialog.rs:757); `A = Spacer` pins the unconfigured actions type.
fn visible_modal(content: impl Widget) -> ModalDialog {
    ModalDialog::new(Signal::new(true), content)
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

/// Every id reachable from `root` through the live arena `children()` walk
/// (root included).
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

/// The `type_name()` of the `Dynamic` node's single child (the swapped leaf).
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
// fallback (dialog.rs:797) still paints a leaf body once `visible == true`.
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
fn modal_dialog_control_bare_text_renders() {
    let n = on_main(|| paragraph_draw_count(|| Box::new(text("hello")), 9701));
    assert!(
        n >= 1,
        "control: a bare Text mounted as root must emit ≥1 DrawParagraph \
         (harness sanity)"
    );
}

/// EXPECTED GREEN (severed hook stays green) — a leaf `text` as VISIBLE
/// `ModalDialog` BODY still paints, because `ModalDialog::paint` inline-calls
/// `self.content.paint` (dialog.rs:797) once past the `visible.peek()` gate
/// (dialog.rs:757). Severance breaks ARENA hooks, NOT the leaf render path.
#[test]
fn modal_dialog_leaf_text_renders() {
    let n = on_main(|| paragraph_draw_count(|| Box::new(visible_modal(text("hello"))), 9702));
    assert!(
        n >= 1,
        "ModalDialog (visible) must inline-paint a leaf Text body via the \
         self.content.paint fallback (dialog.rs:797) — severance is specific to \
         arena hooks, the leaf render still works. Paragraph draws = {n}"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 2 — ARENA-REACHABILITY  ·  control GREEN / subject RED
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (control) — a bare `text("marker")` mounted as root IS
/// reachable in the live arena (it entered via insert_dyn).
#[test]
fn modal_dialog_control_bare_text_reachable_in_arena() {
    let found = on_main(|| {
        let app = WidgetApp::new_once(|| WidgetApp::root(text("marker")));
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
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
        !rt.find(openapp_platform::query::Query::type_name("Text"))
            .is_empty()
    });
    assert!(
        found,
        "control: a bare Text mounted as root must be reachable via the arena \
         children() walk (harness sanity)"
    );
}

/// EXPECTED RED (severance) — the SAME `text("marker")` as `ModalDialog` body is
/// NOT reachable in the live arena: `ModalDialog` ships the default empty
/// `children()` (widget.rs:157) + default no-op `register_children`
/// (widget.rs:272), so the body never entered the arena. Greens on the
/// ModalDialog arena migration.
#[test]
fn modal_dialog_content_reachable_in_arena() {
    let found = on_main(|| {
        let dlg = || WidgetApp::root(visible_modal(text("marker")));
        let app = WidgetApp::new_once(dlg);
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
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
        !rt.find(openapp_platform::query::Query::type_name("Text"))
            .is_empty()
    });
    assert!(
        found,
        "SEVERANCE: a Text body inside a ModalDialog must be reachable in the \
         live arena. ModalDialog uses the default empty children() + no-op \
         register_children, so the body never enters the arena — every \
         arena-keyed hook is severed. FIX: register the modal-dialog body into \
         the arena."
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
fn modal_dialog_control_bare_dynamic_registers_and_swaps() {
    let (found, tb, ta) = on_main(|| {
        let key = Signal::new(0i32);
        let app = WidgetApp::new_once(|| WidgetApp::root(reactive_content(key.clone())));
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
        let node = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .first()
            .copied();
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

/// EXPECTED RED (severance) — the SAME reactive content as `ModalDialog` body
/// never registers (ModalDialog uses the no-op register_children default) → the
/// Dynamic node is not in the arena, so it never mints its subtree (blank
/// dialog) and never installs its rebuild trigger (never swaps). Greens on the
/// ModalDialog arena migration.
#[test]
fn modal_dialog_reactive_content_registers_and_swaps() {
    let (found, tb, ta) = on_main(|| {
        let key = Signal::new(0i32);
        let dlg = || WidgetApp::root(visible_modal(reactive_content(key.clone())));
        let app = WidgetApp::new_once(dlg);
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
        let node = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .first()
            .copied();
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
        "SEVERANCE (headline bug): reactive dynamic content inside a \
         ModalDialog is not reachable in the live arena. ModalDialog's \
         register_children is the no-op default, so the Dynamic node never \
         registers → never mints its initial subtree (blank dialog) → never \
         installs its rebuild trigger (never swaps). FIX: register the \
         modal-dialog body into the arena."
    );
    assert_eq!(tb, Some("Container"), "modal reactive initial arm (key=0)");
    assert_eq!(
        ta,
        Some("Text"),
        "modal reactive must swap Container → Text"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 4 — SELF-REPAINT  ·  control GREEN / subject RED
// A child that mutates paint-state and calls request_self_repaint no-ops when
// own_id is never bound — widget_id_sink is only read by the arena at insert
// (arena.rs:1514-1522), which never runs for a severed child.
// ═════════════════════════════════════════════════════════════════════════════

/// A leaf probe whose `own_id` cell is SHARED (`Rc`) so the test can drive the
/// programmatic self-repaint gesture after mount. The arena binds `own_id` at
/// insert via `widget_id_sink` (arena.rs:1514-1522); a severed probe never gets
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
/// (arena.rs:1514-1522), so the programmatic self-repaint gesture reaches the
/// framework dirty channel.
#[test]
fn modal_dialog_control_bare_probe_self_repaint_marks_dirty() {
    let (bound, dirty_ok, has_pending) = on_main(|| {
        let probe = RepaintProbe {
            own_id: openapp_widget::IdPublication::new(),
        };
        let sink = probe.own_id.read_only();
        let mut runtime = Runtime::new(wid(9741));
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
         (arena.rs:1514-1522 reads widget_id_sink)"
    );
    assert!(
        dirty_ok && has_pending,
        "control: the programmatic self-repaint gesture must reach the dirty \
         queue (PaintOnly) + arm pending paint"
    );
}

/// EXPECTED RED (severance) — the SAME probe as `ModalDialog` body is never
/// inserted, so `widget_id_sink` is never read, `own_id` stays `None`, the
/// self-repaint gesture no-ops, and the framework dirty channel stays empty.
/// Greens on the ModalDialog arena migration.
#[test]
fn modal_dialog_content_self_repaint_marks_dirty() {
    let (bound, dirty_ok, has_pending) = on_main(|| {
        let probe = RepaintProbe {
            own_id: openapp_widget::IdPublication::new(),
        };
        let sink = probe.own_id.read_only();
        let mut runtime = Runtime::new(wid(9742));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| visible_modal(probe));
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
        "SEVERANCE: a probe inside a ModalDialog must have its own_id bound at \
         mount so a programmatic request_self_repaint reaches the dirty queue. \
         ModalDialog's register_children is a no-op → the probe never enters the \
         arena → widget_id_sink (arena.rs:1514-1522) is never read → own_id \
         stays None → the self-repaint gesture no-ops. FIX: register the \
         modal-dialog body."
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

/// Text-model registry count before/after inserting `w` as root.
fn text_registry_growth(w: impl FnOnce() -> Box<dyn Widget>, window: u64) -> (usize, usize) {
    let mut runtime = Runtime::new(wid(window));
    let before = runtime.arena().text_registry().count();
    // p7-3-06a: construct IN-SESSION, after the `before` read (assertions
    // unchanged).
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
fn modal_dialog_control_bare_field_registers_text_model() {
    let (before, after) = on_main(|| {
        install_defaults();
        text_registry_growth(|| Box::new(seeded_field("hi")), 9751)
    });
    assert!(
        after > before,
        "control: a bare text_field must grow the text-model registry \
         (before={before}, after={after})"
    );
}

/// EXPECTED RED (severance) — the SAME `text_field` as `ModalDialog` body never
/// registers its text model: ModalDialog's register_children is a no-op so the
/// field is never inserted, so its register_text_model (arena.rs:1465) never
/// fires and the registry count does not grow → the field is not editable
/// through the live tree. Greens on the ModalDialog arena migration.
#[test]
fn modal_dialog_content_registers_text_model() {
    let (before, after) = on_main(|| {
        install_defaults();
        text_registry_growth(|| Box::new(visible_modal(seeded_field("hi"))), 9752)
    });
    assert!(
        after > before,
        "SEVERANCE: a text_field inside a ModalDialog must register its text \
         model so it is editable through the live tree. ModalDialog's \
         register_children is a no-op → the field is never inserted → \
         register_text_model (arena.rs:1465) never fires → registry count \
         unchanged (before={before}, after={after}). FIX: register the \
         modal-dialog body."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 6 — FINDABLE (⌘F)  ·  control GREEN / subject RED
// register_findable (fired at arena.rs:1490) is what makes a field visible to
// the per-window FindBar's find_target_id drain. Severed → registry has nothing.
// ═════════════════════════════════════════════════════════════════════════════

/// Is ANY id reachable from `root` registered as Findable? (For the control the
/// field IS the root; for the severed subject only the ModalDialog is reachable
/// and it is not Findable.)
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
fn modal_dialog_control_bare_field_registers_findable() {
    let findable = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9761));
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

/// EXPECTED RED (severance) — the SAME `text_field` as `ModalDialog` body is not
/// Findable through the live tree: ModalDialog's register_children is a no-op so
/// the field is never inserted, so register_findable (arena.rs:1490) never fires
/// and no reachable id is findable → a live ⌘F over the dialog body finds no
/// match. Greens on the ModalDialog arena migration.
#[test]
fn modal_dialog_content_registers_findable() {
    let findable = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9762));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| visible_modal(seeded_field("the quick the")));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        any_reachable_findable(&runtime, root_id)
    });
    assert!(
        findable,
        "SEVERANCE: a text_field inside a ModalDialog must register as Findable \
         so ⌘F can target it. ModalDialog's register_children is a no-op → the \
         field is never inserted → register_findable (arena.rs:1490) never fires \
         → no reachable id is findable → ⌘F over the dialog body finds nothing. \
         FIX: register the modal-dialog body."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// HOOK 7 — DROP-TARGET  ·  control GREEN / subject RED
// A DropTarget child registers its erased handler from register_drop_targets
// (fired at arena.rs:1548-1554), keyed by the child's arena id. Severed → no id,
// no registration.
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
/// its DragPayload drop target (register_drop_targets at arena.rs:1548-1554); an
/// invoked drop routes to the installed on_drop handler.
#[test]
fn modal_dialog_control_bare_tree_registers_drop_target() {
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
         via the arena (arena.rs:1548-1554)"
    );
    assert!(
        fired,
        "control: an invoked DragPayload drop must route to the Tree::on_drop \
         handler"
    );
}

/// EXPECTED RED (severance) — the SAME `Tree` as `ModalDialog` body registers no
/// drop target: ModalDialog's register_children is a no-op so the Tree is never
/// inserted, so register_drop_targets (arena.rs:1548-1554) never fires and no
/// reachable id carries a DragPayload target → a file drop over the dialog body
/// routes nothing. Greens on the ModalDialog arena migration.
#[test]
fn modal_dialog_content_registers_drop_target() {
    let reachable = on_main(|| {
        let dropped: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let tree = drop_recording_tree(Rc::clone(&dropped));
        tree.expand(0);
        // p7-3-06a: bare-arena mount — construct under a session for THIS
        // arena (the 06c Rc<RefCell> + with_build_arena_scope idiom).
        let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
        let dlg =
            openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || visible_modal(tree));
        let mut arena = std::rc::Rc::try_unwrap(arena_rc)
            .ok()
            .expect("sole owner")
            .into_inner();
        let (root_id, _h) = arena.insert_dyn(Box::new(dlg));
        any_reachable_drop_target(&arena, root_id).is_some()
    });
    assert!(
        reachable,
        "SEVERANCE: a Tree inside a ModalDialog must register its DragPayload \
         drop target so a file drop over the dialog body routes to on_drop. \
         ModalDialog's register_children is a no-op → the Tree is never inserted \
         → register_drop_targets (arena.rs:1548-1554) never fires → no reachable \
         id carries a drop target. FIX: register the modal-dialog body."
    );
}
