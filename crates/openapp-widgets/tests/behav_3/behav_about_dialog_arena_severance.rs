//! WITNESS BATTERY — **arena-severance blast radius of `AboutDialog`**
//! (architectural_debt.md Entry 1).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE SEVERANCE (why every hook below either renders-inline or is arena-dead)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `AboutDialog` (`crates/openapp-widgets/src/about_dialog.rs`) is a NON-generic
//! template over the shipped `ModalDialog` substrate. It VIOLATES the D1 binding
//! ("everything in the scene is a Widget in the per-window arena") the same way
//! `Dialog` does:
//!   - it holds its body INLINE — an `inner: ModalDialog<Spacer, Button>` field
//!     (itself a severer) plus templated `Text` rows rebuilt each frame in
//!     `rows()`;
//!   - it paints them by calling `self.inner.paint(...)` (about_dialog.rs:247)
//!     and `row.paint(...)` (about_dialog.rs:293) DIRECTLY;
//!   - it ships NO `register_children` override (the default no-op) and NO
//!     `children()` override (the default empty).
//!
//! So NOTHING it holds — the inner `ModalDialog`, the OK action `Button`, the
//! rows — is ever handed to `WidgetArena::insert_dyn`. Every arena-keyed hook
//! fires from exactly one funnel (`insert_dyn`: register_children /
//! register_text_model / widget_id_sink→own_id / register_findable /
//! register_drop_targets), so all of them fire ZERO times for the body. The
//! module rustdoc itself admits the rows are "un-registered ... INVISIBLE to
//! AccessKit" (about_dialog.rs:334-336).
//!
//! This is the SAME class as the fixed SceneView programmatic-pan freeze (a
//! non-registering wrapper severing a child's arena-keyed hooks).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY PINS (one #[test] per recipe hook + a paired control)
//!
//! `AboutDialog` has NO arbitrary-`C: Widget` injection point (its payload is a
//! FIXED set of app-metadata `Text` rows + one OK `Button`). So the hooks that
//! require injecting a probe/field/tree (REACTIVE-SWAP, SELF-REPAINT, TEXT-MODEL,
//! FINDABLE, DROP-TARGET) cannot be exercised with an arbitrary child; each test
//! doc-comment states how severance manifests for THIS shape (and never fakes an
//! N/A green — the N/A subjects read the LIVE registry / arena and are honestly
//! labelled). The genuine severance REDs are the reachability + self-repaint
//! preconditions on the children AboutDialog actually holds.
//!
//! | # | hook             | subject verdict            | control            |
//! |---|------------------|----------------------------|--------------------|
//! | 1 | RENDER baseline  | GREEN (rows paint inline)  | bare text()        |
//! | 2 | ARENA-REACH      | RED   (OK Button severed)  | bare button()      |
//! | 3 | REACTIVE-SWAP    | GREEN (MaybeSignal subst.) | bare dynamic  |
//! | 4 | SELF-REPAINT     | RED   (0 descendants bind) | RepaintProbe root  |
//! | 5 | TEXT-MODEL       | GREEN (N/A: no field)      | bare text_field    |
//! | 6 | FINDABLE         | GREEN (N/A: non-findable)  | bare text_field    |
//! | 7 | DROP-TARGET      | GREEN (N/A: no target)     | DropProbe (in-file)|
//!
//! Every RED fails FOR THE SEVERANCE REASON and lands un-`#[ignore]`'d: it flips
//! green only when the AboutDialog body is arena-migrated. DO NOT weaken / invert
//! / `#[ignore]` any assertion.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Painter;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{
    dynamic, Dynamic, EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget,
    WidgetApp, WidgetArena,
};
use openapp_widgets::{about_dialog, button, container, text, text_field, Button, DragPayload};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ── shared scaffolding ──────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Install the text-model + findable registry factories once for this binary so
/// `register_text_model` / `register_findable` resolve real registries at
/// `insert_dyn` time (mirrors `behav_fb4_*::install_defaults`). Runs on the
/// singleton worker (called from inside `on_main`).
fn install_registries() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}
fn direct_child_count(rt: &Runtime, root: WidgetId) -> usize {
    let mut out = Vec::new();
    if let Some(w) = rt.arena().get(root) {
        w.children(&mut out);
    }
    out.len()
}

/// `type_name()` of the Dynamic node's single child (the swapped leaf type).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(rt.arena().get(child)?.type_name())
}

/// A `dynamic` building a STRUCTURALLY different child per key (0 =
/// Container, else Text) so the swap is observable through the live arena.
fn reactive_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(container()),
            _ => Box::new(text("swapped")),
        }
    })
}

/// A leaf whose `own_id` cell is SHARED (via `Rc`) with the test so the
/// programmatic self-repaint gesture can be driven after mount. Mirrors the
/// recipe's `RepaintProbe`; leaf defaults for children/register_children/paint.
/// The erased drop-target closure shapes `register_drop_target_erased` takes.
type CanAccept = Rc<dyn Fn(&dyn Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool>;
type OnEnter = Rc<dyn Fn(&dyn Any)>;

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

/// A concrete `DropTarget<DragPayload>` leaf — the CO-LOCATED positive control for
/// the HOOK-7 drop-target N/A pin. The erased registration is inlined directly in
/// `register_drop_targets` (the canonical body per `widget.rs`), so no
/// `impl DropTarget` block is needed. Leaf defaults for children /
/// register_children.
struct DropProbe {
    dropped: Rc<Cell<bool>>,
}

impl Renderable for DropProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DropProbe {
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
        "DropProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let flag = self.dropped.clone();
        let handler: Rc<dyn Fn(DragPayload, openapp_geo::space::Point<openapp_geo::space::Local>)> =
            Rc::new(move |_p, _pos| flag.set(true));
        let can_accept: CanAccept = Rc::new(|_a, _pos| true);
        let on_enter: OnEnter = Rc::new(|_a| {});
        let on_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = handler;
            let accept = can_accept;
            let enter = on_enter;
            let leave = on_leave;
            openapp_widget::DropDecl::new(move |value: DragPayload, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 1 — RENDER baseline
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — severance is SPECIFIC, not total. AboutDialog paints its
/// app-name + version rows via the inline `row.paint(...)` fallback
/// (about_dialog.rs:293), so a visible dialog records real `DrawParagraph` ink
/// even though the rows never enter the arena. Proves the wrapper severs the
/// ARENA hooks, not the inline render path.
#[test]
fn about_dialog_leaf_rows_render() {
    let non_empty = on_main(|| {
        let visible = Signal::new(false);
        let mut runtime = Runtime::new(wid(9301));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| {
            about_dialog(visible.clone())
                .app_name("OpenApp Demo")
                .version("Version 1.2.3")
                .copyright("(c) 2026 Acme")
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let n = painter
            .paragraph_calls()
            .filter(|(_, sz)| sz.width > 0.0 && sz.height > 0.0)
            .count();
        drop(runtime);
        SignalRuntime::flush();
        n
    });
    assert!(
        non_empty >= 2,
        "RENDER baseline: a visible AboutDialog must inline-paint its app-name + \
         version rows (>= 2 non-empty DrawParagraph). Got {non_empty}. The inline \
         `row.paint` fallback (about_dialog.rs:293) is severance-immune — leaf \
         Text still renders."
    );
}

/// CONTROL — a bare `text(..)` mounted directly as the app root also paints
/// (harness sanity; proves the paragraph-count observation is live).
#[test]
fn about_dialog_control_bare_text_renders() {
    let non_empty = on_main(|| {
        let mut runtime = Runtime::new(wid(9302));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(text("hello world")));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let n = painter
            .paragraph_calls()
            .filter(|(_, sz)| sz.width > 0.0 && sz.height > 0.0)
            .count();
        drop(runtime);
        SignalRuntime::flush();
        n
    });
    assert!(
        non_empty >= 1,
        "control: a bare text() mounted as root must paint >= 1 non-empty paragraph"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 2 — ARENA-REACHABILITY   (the headline severance)
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severance). AboutDialog holds its OK action `Button` inside the
/// inline `inner` ModalDialog and paints it inline; its `register_children` is
/// the default no-op and `children()` is empty, so the Button NEVER enters the
/// per-window arena. The live `children()` walk from the root finds no Button.
/// DESIRED: the OK action should be an arena-reachable Widget (D1 binding). Flips
/// green only when the dialog body is arena-migrated.
#[test]
fn about_dialog_ok_action_severed_from_arena() {
    let found = on_main(|| {
        let visible = Signal::new(true);
        let mut runtime = Runtime::new(wid(9303));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| about_dialog(visible).app_name("Acme").version("1.0"));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        runtime
            .find(openapp_platform::query::Query::of::<Button>().in_subtree(root_id))
            .first()
            .copied()
            .is_some()
    });
    assert!(
        found,
        "SEVERANCE: AboutDialog's OK action Button is not reachable in the live \
         arena. `AboutDialog::register_children` is a no-op and `children()` is \
         empty (it paints `inner` + rows inline), so the Button never enters the \
         arena. Every arena-keyed hook it relies on (hit-test dispatch, \
         self-repaint, a11y publish) is therefore dead. FIX: register the dialog \
         body (inner ModalDialog + rows) into the arena."
    );
}

/// CONTROL — a bare `button(..)` mounted directly as the app root IS
/// arena-reachable (harness sanity; proves the walk resolves a Button).
#[test]
fn about_dialog_control_bare_button_reachable() {
    let found = on_main(|| {
        let mut runtime = Runtime::new(wid(9304));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(button("OK")));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        runtime
            .find(openapp_platform::query::Query::of::<Button>().in_subtree(root_id))
            .first()
            .copied()
            .is_some()
    });
    assert!(
        found,
        "control: a bare button() mounted as root must be reachable via the live \
         arena children() walk"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 3 — REACTIVE-SWAP
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — INAPPLICABLE as an arena reactive-swap node; the severance is
/// SIDESTEPPED by shape. AboutDialog is NON-generic (no `C: Widget` injection
/// point), so a `dynamic`/`for_each` body cannot be hosted — and would be DEAD if
/// it were (the module's "REACTIVE-SWAP P0 fence", about_dialog.rs:40-45, because
/// a Dynamic node paints purely through the arena it is severed from). Instead
/// the templated rows are `MaybeSignal<String>` re-read via `.get()` on each
/// paint / a11y read. This witnesses that substitute: flipping a Signal-bound
/// `app_name` changes the published a11y value. (The severed reactive-node path
/// is characterized by the control below, which AboutDialog structurally cannot
/// use.)
#[test]
fn about_dialog_content_reacts_via_maybesignal_not_arena_swap() {
    let (before, after) = on_main(|| {
        let name = Signal::new("Acme".to_string());
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(Signal::new(true))
                .app_name(name.clone())
                .version("1.0")
        });
        let before = Widget::accessibility(&dlg).and_then(|n| n.value);
        name.set("Globex".to_string());
        let after = Widget::accessibility(&dlg).and_then(|n| n.value);
        (before, after)
    });
    let before = before.expect("a11y value must announce the app name (before flip)");
    let after = after.expect("a11y value must announce the app name (after flip)");
    assert!(
        before.contains("Acme") && !before.contains("Globex"),
        "before flip the a11y value must reflect app_name=Acme; got {before:?}"
    );
    assert!(
        after.contains("Globex") && !after.contains("Acme"),
        "AboutDialog re-reads MaybeSignal on the a11y read, so a Signal flip MUST \
         change the announced value (the MaybeSignal substitute for the \
         absent/dead reactive-swap node). before={before:?} after={after:?}"
    );
}

/// CONTROL — a bare `dynamic` mounted directly as the app root registers
/// into the arena and swaps its child leaf type on a signal flip (the arena
/// reactive path AboutDialog structurally cannot host). GREEN proves the harness
/// reactive path is live — so the subject's substitute is a real design choice,
/// not a broken node. Verbatim shape of the reference witness's control.
#[test]
fn about_dialog_control_bare_dynamic_registers_and_swaps() {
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
        "control: a bare dynamic mounted as root must be reachable in the arena"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "control initial arm (key=0)"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "control: bare dynamic must swap Container -> Text on key flip"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 4 — SELF-REPAINT
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severance precondition). A child that mutates paint-state and
/// calls `request_self_repaint` needs its `own_id` bound, which the arena writes
/// via `widget_id_sink` ONLY at `insert_dyn` (arena.rs:1514-1522). AboutDialog
/// registers ZERO descendants (no-op `register_children`), so NO held child's
/// `widget_id_sink` is ever read → `own_id` can never bind → a self-repainting
/// dialog child is dead. DESIRED: the body (inner ModalDialog + rows) enters the
/// arena so its self-repaint ids can bind. (There is no `C: Widget` injection
/// point to place the recipe's RepaintProbe INSIDE AboutDialog — the control
/// below drives the probe as root instead.)
#[test]
fn about_dialog_no_descendant_registered_severs_self_repaint() {
    let kids = on_main(|| {
        let visible = Signal::new(true);
        let mut runtime = Runtime::new(wid(9307));
        // p7-3-06a: construct IN-SESSION (this runtime's build-arena scope).
        let dlg = runtime.scope_run(|| about_dialog(visible).app_name("Acme").version("1.0"));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        direct_child_count(&runtime, root_id)
    });
    assert!(
        kids > 0,
        "SEVERANCE: AboutDialog registered {kids} arena descendants. Its no-op \
         `register_children` inserts NOTHING, so no held child's \
         `widget_id_sink` is ever read → `own_id` never binds → \
         `request_self_repaint` on any dialog child no-ops. DESIRED: the inner \
         ModalDialog + rows should be arena children so their self-repaint ids \
         can bind at insert."
    );
}

/// CONTROL — a `RepaintProbe` mounted directly as the app root binds its
/// `own_id` at insert AND its programmatic self-repaint gesture arms the
/// framework dirty queue (`take_pending_widget_dirty` + `has_pending`) — the
/// mechanism AboutDialog severs for its held children. Assertion shape verbatim
/// from `seam_fix61_sceneview_..._programmatic_repaint.rs:468`.
#[test]
fn about_dialog_control_repaint_probe_binds_own_id_and_marks_dirty() {
    let (bound, has_paint_only, has_pending) = on_main(|| {
        let sink: openapp_widget::IdPublication = openapp_widget::IdPublication::new();
        let probe = RepaintProbe {
            own_id: sink.clone(),
        };
        let mut runtime = Runtime::new(wid(9308));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(probe));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });

        // own_id bound at insert (arena.rs:1514-1522)?
        let bound = sink.read_only().peek();

        // Drain pre-existing dirty so the assertion is attributable to the gesture.
        let _ = SignalRuntime::take_pending_widget_dirty();
        if let Some(id) = bound {
            SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::PaintOnly);
            SignalRuntime::mark_pending_paint();
        }
        let dirty = SignalRuntime::take_pending_widget_dirty();
        let has_paint_only = dirty
            .iter()
            .any(|(id, tag)| Some(*id) == bound && *tag == FieldTag::PaintOnly);
        let has_pending = SignalRuntime::has_pending();
        (bound.is_some(), has_paint_only, has_pending)
    });
    assert!(
        bound,
        "control: the probe's own_id must bind at insert (arena.rs:1514-1522)"
    );
    assert!(
        has_paint_only,
        "control: the self-repaint gesture must enqueue (own_id, PaintOnly) on the \
         framework dirty queue"
    );
    assert!(
        has_pending,
        "control: the gesture must also arm the pending-paint channel"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 5 — TEXT-MODEL
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — INAPPLICABLE by shape (no editable field in the fixed
/// payload), and severed regardless. `register_text_model` fires only from a
/// descendant's `insert_dyn` (arena.rs:1465); AboutDialog registers zero
/// descendants, so it contributes NOTHING to the text-model registry. Its rows
/// are non-editable `Text`; a `TextField` body would be severed identically (the
/// general severance is the reachability RED). N/A-by-shape — not a faked green:
/// the count delta is read off the LIVE registry.
#[test]
fn about_dialog_registers_no_text_model() {
    let (before, after) = on_main(|| {
        install_registries();
        let mut runtime = Runtime::new(wid(9309));
        let before = runtime.arena().text_registry().count();
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(Signal::new(true))
                .app_name("Acme")
                .version("1.0")
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let after = runtime.arena().text_registry().count();
        (before, after)
    });
    assert_eq!(
        before, after,
        "AboutDialog contributes NO text model: its no-op register_children \
         inserts no descendants (arena.rs:1465 never fires for a body child) and \
         its fixed payload holds no editable TextField. N/A-by-shape; the general \
         severance is pinned by the reachability RED. before={before} after={after}"
    );
}

/// CONTROL — a bare `text_field` inserted via the real arena path registers a
/// text model (the registry count grows), proving the registry + harness work.
/// Pattern from `seam_p3_7_c2_text_area_arena_install_lifecycle.rs:93`.
#[test]
fn about_dialog_control_bare_text_field_registers_text_model() {
    let (before, after) = on_main(|| {
        install_registries();
        let mut runtime = Runtime::new(wid(9310));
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
        "control: a bare text_field inserted via insert_dyn must grow the \
         text-model registry (before={before} after={after})"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 6 — FINDABLE (Cmd+F)
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — INAPPLICABLE by shape, and severed regardless.
/// `register_findable` fires only from a descendant's `insert_dyn`
/// (arena.rs:1490-1496). AboutDialog impls no `Findable` itself and registers
/// zero descendants, so nothing it holds is findable. Its rows are non-Findable
/// `Text` painted from un-registered leaves — INVISIBLE to Cmd+F AND to
/// AccessKit's publish walk (about_dialog.rs:334-336). N/A-by-shape — read off
/// the LIVE findable registry, not faked.
#[test]
fn about_dialog_absent_from_findable_registry() {
    let (self_findable, kids) = on_main(|| {
        install_registries();
        let mut runtime = Runtime::new(wid(9311));
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(Signal::new(true))
                .app_name("the quick brown")
                .version("1.0")
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let self_findable = runtime
            .arena()
            .findable_registry()
            .is_widget_findable(root_id);
        (self_findable, direct_child_count(&runtime, root_id))
    });
    assert!(
        !self_findable,
        "AboutDialog is not itself Findable and holds no arena-registered Findable \
         child — its rows are non-Findable Text painted from un-registered leaves \
         (INVISIBLE to Cmd+F / AccessKit, about_dialog.rs:334-336). N/A-by-shape."
    );
    assert!(
        kids > 0,
        "RECONCILED (phase7.3 p7-3-12): AboutDialog now registers its body (the inner \
         ModalDialog + templated rows) as arena descendants, so it has >0 arena children \
         (got {kids}). The `!self_findable` capability clause above STAYS — AboutDialog is \
         still not itself Findable and its registered rows are non-Findable display Text."
    );
}

/// CONTROL — a bare `text_field` inserted via the real arena path IS findable
/// (is_widget_findable + a minted FindableId). Pattern from
/// `behav_fb4_excluded_field_not_in_findable_registry.rs:170`.
#[test]
fn about_dialog_control_bare_text_field_is_findable() {
    let (findable, has_id) = on_main(|| {
        install_registries();
        let mut runtime = Runtime::new(wid(9312));
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "the quick the".to_string(),
        )))
        .build();
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 320.0,
            height: 200.0,
        });
        let arena_ref = runtime.arena();
        let reg = arena_ref.findable_registry();
        (
            reg.is_widget_findable(id),
            reg.findable_id_for(id).is_some(),
        )
    });
    assert!(
        findable && has_id,
        "control: a bare text_field must register as Findable with a minted \
         FindableId (findable={findable} has_id={has_id})"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HOOK 7 — DROP-TARGET
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — INAPPLICABLE by shape, and severed regardless.
/// `register_drop_targets` fires only from a descendant's `insert_dyn`
/// (arena.rs:1548-1554). AboutDialog's fixed payload holds no `DropTarget` and it
/// registers zero descendants, so its arena node carries no erased drop handler.
/// A drop-target body would be severed identically (see the reachability RED).
/// N/A-by-shape — read off the LIVE erased drop registry. AboutDialog holds no
/// drop-target child to pair a same-child control against, so the hook-works
/// anchor is the CO-LOCATED `DropProbe` positive control below (a concrete
/// `DropTarget<DragPayload>` leaf registers + routes an invoked erased drop
/// through the same seam — the behav_s43 idiom).
#[test]
fn about_dialog_registers_no_drop_target() {
    let (has_drop, kids) = on_main(|| {
        let mut runtime = Runtime::new(wid(9313));
        // p7-3-06a: pending-mode session — preserves the value-box pending
        // construction these pins characterize (ADR §10.5 class).
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(Signal::new(true))
                .app_name("Acme")
                .version("1.0")
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dlg));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        let has_drop = runtime.arena().has_drop_target::<DragPayload>(root_id);
        (has_drop, direct_child_count(&runtime, root_id))
    });
    assert!(
        !has_drop,
        "AboutDialog registers no DragPayload drop target — its no-op \
         register_children inserts no descendants (arena.rs:1548-1554 never fires) \
         and the fixed payload holds no DropTarget. N/A-by-shape."
    );
    assert!(
        kids > 0,
        "RECONCILED (phase7.3 p7-3-12): AboutDialog now registers its body (the inner \
         ModalDialog + templated rows) as arena descendants, so it has >0 arena children \
         (got {kids}). The `!has_drop` capability clause above STAYS — the fixed payload \
         registers no ."
    );
}

/// CO-LOCATED CONTROL for DROP-TARGET — EXPECTED GREEN. A concrete
/// `DropTarget<DragPayload>` leaf (`DropProbe`) inserted via the real arena path
/// registers an erased `DragPayload` sidecar AND routes an invoked erased drop to
/// its `on_drop` handler through the SAME `register_drop_target_erased` /
/// `invoke_drop_target_erased` seam AboutDialog's fixed payload never fires. This
/// gives the N/A subject above teeth in-file: the erased drop-registry mechanism
/// is LIVE, so AboutDialog's zero-registration is a genuine capability absence,
/// not a dead seam. (The behav_s43 idiom, co-located.)
#[test]
fn about_dialog_control_drop_probe_registers_and_fires() {
    let (registered, fired) = on_main(|| {
        let mut arena = WidgetArena::new();

        let dropped = Rc::new(Cell::new(false));
        let probe = DropProbe {
            dropped: dropped.clone(),
        };
        let (probe_id, _h) = arena.insert_dyn(Box::new(probe));

        let registered = arena.has_drop_target::<DragPayload>(probe_id);
        let _ = arena.invoke_drop_target::<DragPayload>(
            probe_id,
            DragPayload::new(vec![PathBuf::from("notes.md")]),
            openapp_geo::space::Point::new(1.0, 1.0),
        );
        (registered, dropped.get())
    });

    assert!(
        registered,
        "control: a concrete DropTarget<DragPayload> leaf inserted via insert_dyn \
         must register an erased DragPayload sidecar (register_drop_targets fires \
         at arena.rs:1548-1554) — proves the erased drop-registry seam is live"
    );
    assert!(
        fired,
        "control: an invoked erased DragPayload drop must reach the leaf's on_drop \
         handler — exactly the capability AboutDialog's severed fixed payload can \
         never host"
    );
}
