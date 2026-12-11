//! **Phase 4.9 — P4.9.7: Runtime-dispatch routing + multi-control
//! integration (the shared keyboard-dispatch harness, D4).**
//!
//! This file builds the **one** runtime keyboard-dispatch harness this
//! card owns (D4 BINDING) and reuses it to pin the seven "handler
//! tested, `Runtime::dispatch_event` bypassed" seams plus the
//! multi-control integration mount. Every witness drives keys / pointer
//! events **through `Runtime::dispatch_event`** (the real production
//! entry, `runtime.rs:2986`) — NEVER through a widget's `handle()`
//! directly or `FocusManager::focus_next` directly. Each witness reads
//! the observable post-dispatch state: `Runtime::focus().focused()` (the
//! focused `WidgetId`), the bound `Signal<T>` values, the menu/palette
//! highlight model, or the `MockPainter` vector capture (geometry).
//!
//! # TEST DOCTRINE (Phase 4.9 INDEX, BINDING)
//!
//! 1. **AP#19 taxonomy** — every test carries its `// SEAM-TEST-TAXONOMY:`
//!    line.
//! 2. **AP#15 diagnostic-first** — T1/T3/T6 are RED-on-disk against
//!    today's (defective) code; the D5 probe confirmed each defect; the
//!    GREENLIT fix-with-witness default lands the minimal fix in-card so
//!    each greens. T2/T4/T5/T7/T8 + the harness self-witness are
//!    RED-replayable by reverting their named production arm (see each
//!    test's revert note).
//! 3. **No false-green** — no source-presence grep is load-bearing
//!    anywhere; every assertion exercises real event/focus/paint output.
//!
//! # D5 probe outcomes (run FIRST, before any fix)
//!
//! - **pal-4** — ArrowDown through `Runtime::dispatch_event` left
//!   `selected_index` at `0` (body outside the focused-arena chain; the
//!   popup-stack arm swallowed only Esc). DEFECT CONFIRMED → the
//!   popup-stack non-spatial-key route landed in `runtime.rs` with T1.
//! - **menu-5** — the three menu files carried ZERO KeyDown arms
//!   (verified). DEFECT CONFIRMED → the `Menu` KeyDown handler landed in
//!   `menu_widget.rs` with T3.
//! - **restore-8** — focus pre-mount = bg1, post-dismiss = `None` (NOT
//!   restored). DEFECT CONFIRMED → the focus-restore branch landed in
//!   `dialog.rs::__p3_12_unmount` with T6.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use crate::live_context_menu;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};
use openapp_widgets::ActionId;
use openapp_widgets::{checkbox, modal_dialog, switch, CommandPalette, ModalDialog, Slider, Tree};

use common::on_main;

// ═════════════════════════════════════════════════════════════════════
//  D4 — THE SHARED RUNTIME KEYBOARD-DISPATCH HARNESS
//
//  Built ONCE here; cited (not forked) by P4.9.4 + P4.9.10. The harness:
//
//   1. constructs a real `Runtime`, inserts real widgets into its arena,
//      sets a root, runs one real paint pass into a `MockPainter` (the
//      `radio_group_behavior.rs::render_runtime` shape — hit-test/focus
//      depend on the per-frame `WidgetBounds` sidecar populated by
//      layout + the per-row rects cached in `paint()`), and rebuilds the
//      tab ring;
//   2. dispatches `KeyDown` / `MouseDown` THROUGH `Runtime::dispatch_event`
//      (NEVER a widget `handle()` directly or `FocusManager::focus_next`
//      directly);
//   3. exposes the observable post-dispatch state the witnesses assert on
//      (`focused()`, bound signals, the `MockPainter` vector capture).
// ═════════════════════════════════════════════════════════════════════

/// One mounted runtime + the `MockPainter` from its most-recent paint
/// pass. The harness is the single home for the dispatch drive.
struct DispatchHarness {
    rt: Runtime,
    /// The painter vector capture from the last `paint()` call —
    /// read by the no-overlap layout assertion (T8).
    last_paint: MockPainter,
    /// Monotonic window-id seed source so each harness gets a distinct
    /// non-zero `WindowId`.
    _seed: u64,
}

impl DispatchHarness {
    /// Construct a harness around a fresh `Runtime` bound to `seed`.
    fn new(seed: u64) -> Self {
        let rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed.max(1)).unwrap()));
        Self {
            rt,
            last_paint: MockPainter::new(),
            _seed: seed,
        }
    }

    fn arena_insert(&mut self, w: Box<dyn Widget>) -> WidgetId {
        self.rt.insert_dyn_scoped(w).0
    }

    fn set_root(&mut self, root: WidgetId) {
        self.rt.set_root(root);
    }

    /// Run one real layout + paint pass (populates `WidgetBounds` and the
    /// per-row paint caches the hit-tests read) and rebuild the tab ring.
    fn render(&mut self, viewport: Size) {
        self.rt.layout(viewport);
        let mut painter = MockPainter::new();
        self.rt.paint(&mut painter as &mut dyn Painter);
        self.last_paint = painter;
        self.rt.rebuild_focus_tab_ring_for_test_support();
    }
    fn key(&mut self, k: Key) -> EventResult {
        {
            let __w606_arg_0 = &openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build();
            let __w606_receiver = &mut *self;
            let event: &UiEvent = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(event)
        }
    }

    /// Dispatch a `KeyDown` with `shift` held (for Shift+Tab).
    fn shift_key(&mut self, k: Key) -> EventResult {
        let mods = Modifiers::NONE.with_shift(true);
        {
            let __w606_arg_0 = &openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: mods,
                repeat: false,
            }
            .build();
            let __w606_receiver = &mut *self;
            let event: &UiEvent = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(event)
        }
    }

    /// The currently-focused widget id (the real focus state).
    fn focused(&self) -> Option<WidgetId> {
        self.rt.focus().focused().map(|h| h.id())
    }

    /// Programmatically focus `id` (sets up the pre-state a witness needs;
    /// the KEY that moves focus is still dispatched through the runtime).
    fn focus(&mut self, id: WidgetId) {
        self.rt
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
    }

    /// The runtime-resolved absolute bounds of `id` after the last
    /// `render()` (the `WidgetBounds` sidecar populated by `layout`).
    fn bounds(&self, id: WidgetId) -> Option<Rect> {
        self.rt.bounds_for_test_support().get(id)
    }
}

// ─── Minimal focusable leaf used as a generic tab-ring participant ────

struct FocusableLeaf;
impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusableLeaf {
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
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

// ═════════════════════════════════════════════════════════════════════
//  HARNESS SELF-WITNESS — the harness routes through Runtime::dispatch_event
// ═════════════════════════════════════════════════════════════════════

/// Spy leaf whose `handle` records the key it saw AND whether it was
/// reached. Used to prove the harness reached a widget ONLY via the
/// runtime dispatch path.
struct SpyLeaf {
    seen: Rc<RefCell<Vec<String>>>,
}
impl Renderable for SpyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SpyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, .. } = event {
            self.seen.borrow_mut().push(format!("{key:?}"));
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "SpyLeaf"
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=the harness's key-entry drives the spy widget's Widget::handle ONLY via Runtime::dispatch_event — asserted by the `runtime::dispatch_event` trace event firing exactly once per harness key
#[test]
fn harness_drives_dispatch_not_handle() {
    on_main(|| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut h = DispatchHarness::new(7000);
        let spy = h.arena_insert(Box::new(SpyLeaf { seen: seen.clone() }));
        h.set_root(spy);
        h.render(Size {
            width: 200.0,
            height: 200.0,
        });
        // Focus the spy so the non-spatial key reaches it.
        h.focus(spy);

        // Install the trace subscriber AFTER setup so only the dispatch
        // under test is captured.
        let mut sub = TestSubscriber::install();
        let _ = sub.subscriber_mut().drain();

        // Drive ONE key through the harness's dispatch entry.
        let _ = h.key(Key::Character("x".to_string()));

        let records = sub.subscriber().records();
        let dispatch_events = records
            .iter()
            .filter(|r| r.name == "runtime::dispatch_event")
            .count();
        assert_eq!(
            dispatch_events, 1,
            "the harness key-entry must drive the key THROUGH \
             Runtime::dispatch_event (the `runtime::dispatch_event` trace \
             event fires exactly once per harness key). Got {dispatch_events} \
             emissions. AP#18: pointing the harness key-entry at \
             `widget.handle(...)` directly emits ZERO — REDs this guard."
        );

        // The spy actually received the key (proving dispatch DELIVERED
        // it, not merely that the trace fired).
        assert_eq!(
            seen.borrow().as_slice(),
            &["Character(\"x\")".to_string()],
            "the dispatched key reached the focused spy widget's handle"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T1 (pal-4) — palette Arrow/Enter through Runtime::dispatch_event
// ═════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct Cmd(&'static str);
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=diagnostic→mechanism-witness; mechanism=pal-4 GREENLIT fix — ArrowDown/Enter through Runtime::dispatch_event reach the popup body via the popup-stack non-spatial route, advancing selected_index + firing on_select
#[test]
fn pal_4_palette_arrow_enter_through_runtime_dispatch() {
    on_main(|| {
        let items: Signal<Vec<Cmd>> = Signal::new(vec![Cmd("Add"), Cmd("Quit"), Cmd("Reload")]);
        let visible = Signal::new(true);
        let chosen: Rc<RefCell<Option<&'static str>>> = Rc::new(RefCell::new(None));
        let sink = chosen.clone();
        let palette = CommandPalette::new(visible.clone()).items(items);
        let _sub_palette_activated = palette.activated().subscribe(move |c: &Cmd| {
            *sink.borrow_mut() = Some(c.0);
        });
        palette.filtered_for_test(); // prime the 3-item filtered set

        let sel = palette.cursor_signal();

        // The palette mounts in the tree and opens its own popup: the
        // production route, with the same topmost-popup-body key routing
        // under test.
        openapp_text::install_default_text_model_registry_factory();
        let mut h = DispatchHarness::new(7100);
        let tree = h.rt.scope_run(|| {
            openapp_widgets::column()
                .child(FocusableLeaf)
                .child(palette)
        });
        let root = h.arena_insert(Box::new(tree));
        h.set_root(root);
        h.render(Size {
            width: 800.0,
            height: 600.0,
        });
        assert_eq!(
            h.rt.popup_stack_depth(),
            1,
            "palette mounted on the runtime popup stack (topmost popup body)"
        );

        assert_eq!(sel.peek(), Some(0), "pre: selected_index seeds at 0");

        // ── ArrowDown THROUGH Runtime::dispatch_event ──
        // Pre-fix this left selected_index at 0 (the D5 probe outcome —
        // the popup body is outside the focused-arena chain and the
        // popup-stack arm swallowed only Esc). Post-fix the popup-stack
        // non-spatial route delivers it to the body.
        let r = h.key(Key::ArrowDown);
        assert_eq!(
            r,
            EventResult::Handled,
            "pal-4: ArrowDown through Runtime::dispatch_event is consumed by \
             the topmost popup body (the routing fix). If Ignored, the key \
             never reached the body."
        );
        assert_eq!(
            sel.peek(),
            Some(1),
            "pal-4 GREENLIT: ArrowDown via Runtime::dispatch_event advances \
             selected_index 0→1. RED-on-disk pre-fix (stayed 0). AP#18: \
             revert the popup-stack route in dispatch_event_inner (or the \
             `selected_index.set(next)` arm) → stays 0 → RED."
        );

        // A second ArrowDown advances to 2 (and clamps there).
        let _ = h.key(Key::ArrowDown);
        assert_eq!(sel.peek(), Some(2), "pal-4: second ArrowDown advances 1→2");

        // ── Enter THROUGH Runtime::dispatch_event fires on_select ──
        // selected_index=2 → "Reload".
        let r = h.key(Key::Enter);
        assert_eq!(
            r,
            EventResult::Handled,
            "pal-4: Enter through Runtime::dispatch_event is consumed by the \
             palette body"
        );
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *chosen.borrow(),
            Some("Reload"),
            "pal-4 GREENLIT: Enter via Runtime::dispatch_event fires \
             on_select with the highlighted item (index 2 → Reload). This is \
             the keyboard selection a user could NOT reach pre-fix."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T2 (tree-9) — focused-Tree Arrows through dispatch
// ═════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct TreeNode {
    label: String,
    expandable: bool,
}
impl TreeNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for TreeNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct TreeModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<TreeNode>,
}
impl TreeModel {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                TreeNode {
                    label: "Root".into(),
                    expandable: true,
                },
                TreeNode {
                    label: "Child A".into(),
                    expandable: false,
                },
                TreeNode {
                    label: "Child B".into(),
                    expandable: true,
                },
                TreeNode {
                    label: "Grand".into(),
                    expandable: false,
                },
            ],
        }
    }
}
impl openapp_model::TreeNavigation for TreeModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2],
            2 => vec![3],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for TreeModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for TreeModel {
    type Item = TreeNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<TreeNode> {
        let node: &TreeNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &TreeNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=a focused arena-mounted Tree receives ArrowDown/Up/Right/Left THROUGH Runtime::dispatch_event and moves its selection/expansion model — the runtime delivers the Arrow to the focused Tree
#[test]
fn tree_9_focused_tree_arrows_through_runtime_dispatch() {
    on_main(|| {
        let tree = Tree::new(TreeModel::new(), openapp_widgets::TreeCell::display);
        tree.expand(0); // Root expanded → Root + Child A + Child B visible
        let selected = tree.selection_signal().clone();
        let expanded = tree.expanded_signal().clone();

        let mut h = DispatchHarness::new(7200);
        let tree_id = h.arena_insert(Box::new(tree));
        h.set_root(tree_id);
        h.render(Size {
            width: 300.0,
            height: 400.0,
        });

        // Focus the Tree through the runtime focus manager and assert it
        // IS focused before the key (the witness drives a genuinely
        // focused Tree, not a bare handle()).
        h.focus(tree_id);
        assert_eq!(
            h.focused(),
            Some(tree_id),
            "pre: the Tree is the focused widget (so the non-spatial Arrow \
             resolves to it through the runtime)"
        );

        // ── ArrowDown THROUGH Runtime::dispatch_event ──
        assert!(selected.peek().is_empty(), "pre: nothing selected");
        let r = h.key(Key::ArrowDown);
        assert_eq!(
            r,
            EventResult::Handled,
            "tree-9: ArrowDown through the runtime reaches the focused Tree"
        );
        assert_eq!(
            selected.peek().first().copied(),
            Some(0),
            "tree-9: first ArrowDown via Runtime::dispatch_event selects the \
             first visible row (Root). AP#18: revert tree/widget.rs:739 \
             ArrowDown arm to Ignored → selection does not advance → RED."
        );

        let _ = h.key(Key::ArrowDown);
        assert_eq!(
            selected.peek().first().copied(),
            Some(1),
            "tree-9: ArrowDown 2 advances to Child A"
        );

        // ArrowUp retreats.
        let _ = h.key(Key::ArrowUp);
        assert_eq!(
            selected.peek().first().copied(),
            Some(0),
            "tree-9: ArrowUp retreats to Root through the runtime"
        );

        // ArrowRight on a leaf does nothing structural; move to Child B
        // (an expandable, currently collapsed row) and expand it.
        let _ = h.key(Key::ArrowDown); // Root → Child A
        let _ = h.key(Key::ArrowDown); // Child A → Child B
        assert_eq!(
            selected.peek().first().copied(),
            Some(2),
            "positioned on Child B"
        );
        assert!(!expanded.peek().contains(&2), "pre: Child B collapsed");
        let r = h.key(Key::ArrowRight);
        assert_eq!(
            r,
            EventResult::Handled,
            "tree-9: ArrowRight on a collapsed expandable row is Handled"
        );
        assert!(
            expanded.peek().contains(&2),
            "tree-9: ArrowRight via Runtime::dispatch_event expands Child B"
        );

        // ArrowLeft collapses it again.
        let _ = h.key(Key::ArrowLeft);
        assert!(
            !expanded.peek().contains(&2),
            "tree-9: ArrowLeft via Runtime::dispatch_event collapses Child B"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T4 (stab-6) — Shift+Tab reverse through dispatch
// ═════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=KeyDown{Tab, shift=true} through Runtime::dispatch_event moves focus to the PREVIOUS tab-ring widget (shift=false moves to next) — the runtime reads modifiers.shift and routes focus_prev vs focus_next
#[test]
fn stab_6_shift_tab_reverse_through_runtime_dispatch() {
    on_main(|| {
        // 3 focusable widgets under a non-focusable container root so the
        // tab ring is [w0, w1, w2] in declaration order.
        let mut h = DispatchHarness::new(7400);
        let w0 = h.arena_insert(Box::new(FocusableLeaf));
        let w1 = h.arena_insert(Box::new(FocusableLeaf));
        let w2 = h.arena_insert(Box::new(FocusableLeaf));
        let root = h.arena_insert(Box::new(Container3 {
            ids: vec![w0, w1, w2],
        }));
        h.set_root(root);
        h.render(Size {
            width: 200.0,
            height: 200.0,
        });

        // Focus the MIDDLE widget (w1) so both directions are observable.
        h.focus(w1);
        assert_eq!(h.focused(), Some(w1), "pre: focus on the middle widget");

        // ── Shift+Tab THROUGH Runtime::dispatch_event → PREVIOUS (w0) ──
        let r = h.shift_key(Key::Tab);
        assert_eq!(
            r,
            EventResult::Handled,
            "stab-6: Shift+Tab is consumed by the runtime Tab intercept"
        );
        assert_eq!(
            h.focused(),
            Some(w0),
            "stab-6: Shift+Tab via Runtime::dispatch_event moves focus to the \
             PREVIOUS widget (w1→w0). AP#18: swap focus_prev↔focus_next at \
             runtime.rs (the `Key::Tab if modifiers.shift` arm) → Shift+Tab \
             moves FORWARD → RED. This is exactly the survey's named mutation."
        );

        // A plain Tab (shift=false) moves to the NEXT widget (w0→w1).
        let r = h.key(Key::Tab);
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            h.focused(),
            Some(w1),
            "stab-6: plain Tab via Runtime::dispatch_event moves to the NEXT \
             widget (w0→w1) — the runtime reads modifiers.shift and routes \
             accordingly"
        );

        // Shift+Tab from w0 wraps to w2 (the cyclic ring's last entry).
        h.focus(w0);
        let _ = h.shift_key(Key::Tab);
        assert_eq!(
            h.focused(),
            Some(w2),
            "stab-6: Shift+Tab from the first widget wraps to the last (w0→w2)"
        );
    });
}

/// Non-focusable container reporting exactly 3 children — the tab-ring
/// participants for T4 / T5 / T8.
struct Container3 {
    ids: Vec<WidgetId>,
}
impl Renderable for Container3 {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container3 {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Container3"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
}

// ═════════════════════════════════════════════════════════════════════
//  T5 (tab-rev-7) — modal-trap reverse wraps under the scope
// ═════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=under an open ModalDialog scope, Shift+Tab through Runtime::dispatch_event wraps within the dialog widgets (db1→db3→db2) and never leaks to a background widget — the scope-filtered tab ring + the reverse intercept
#[test]
fn tab_rev_7_modal_trap_reverse_wraps_under_scope() {
    on_main(|| {
        let mut h = DispatchHarness::new(7500);

        // 2 background focusables + 3 dialog focusables under a modal
        // scope anchor.
        let bg1 = h.arena_insert(Box::new(FocusableLeaf));
        let bg2 = h.arena_insert(Box::new(FocusableLeaf));
        let db1 = h.arena_insert(Box::new(FocusableLeaf));
        let db2 = h.arena_insert(Box::new(FocusableLeaf));
        let db3 = h.arena_insert(Box::new(FocusableLeaf));
        let modal_root = h.arena_insert(Box::new(Container3 {
            ids: vec![db1, db2, db3],
        }));
        let window_root = h.arena_insert(Box::new(Container3 {
            ids: vec![bg1, bg2, modal_root],
        }));
        h.set_root(window_root);
        h.render(Size {
            width: 300.0,
            height: 300.0,
        });

        // Mount the modal → push the focus scope filtering the ring to
        // {db1, db2, db3}.
        let visible = h.rt.scope_run(|| Signal::<bool>::new(true));
        let modal: ModalDialog = h.rt.scope_run(|| modal_dialog(visible, FocusableLeaf));
        modal.__p3_12_mount(&mut h.rt, modal_root);
        h.rt.rebuild_focus_tab_ring_for_test_support();

        // Focus db1 (the first dialog widget).
        h.focus(db1);
        assert_eq!(h.focused(), Some(db1), "pre: focus on db1");

        let bg = [bg1, bg2];

        // ── Shift+Tab from db1 THROUGH the runtime → wraps to db3 ──
        let r = h.shift_key(Key::Tab);
        assert_eq!(r, EventResult::Handled);
        let f1 = h.focused();
        assert_eq!(
            f1,
            Some(db3),
            "tab-rev-7: Shift+Tab from db1 wraps to the LAST dialog widget \
             (db3) under the scope, not a background widget. AP#18: revert \
             the rebuild_tab_ring scope filter (focus.rs:498 → always `root`) \
             → reverse wrap lands on a background widget → RED."
        );
        assert!(
            !bg.contains(&f1.unwrap()),
            "tab-rev-7: reverse wrap must NOT leak to a background widget"
        );

        // A second Shift+Tab lands on db2.
        let _ = h.shift_key(Key::Tab);
        let f2 = h.focused();
        assert_eq!(
            f2,
            Some(db2),
            "tab-rev-7: second Shift+Tab (db3→db2) stays within the dialog scope"
        );
        assert!(
            !bg.contains(&f2.unwrap()),
            "tab-rev-7: still no background leak"
        );

        modal.__p3_12_unmount(&mut h.rt);
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T6 (restore-8) — focus auto-restores to the pre-modal widget on dismiss
// ═════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=diagnostic→mechanism-witness; mechanism=restore-8 GREENLIT fix — after a ModalDialog is dismissed via Escape through Runtime::dispatch_event, focus auto-returns to the pre-modal widget (dialog.rs __p3_12_unmount restore branch)
#[test]
fn restore_8_focus_auto_restores_to_pre_modal_widget_on_dismiss() {
    on_main(|| {
        let mut h = DispatchHarness::new(7600);

        // A background focusable bg1 + a dialog widget anchor.
        let bg1 = h.arena_insert(Box::new(FocusableLeaf));
        let db1 = h.arena_insert(Box::new(FocusableLeaf));
        let window_root = h.arena_insert(Box::new(Container3 {
            ids: vec![bg1, db1],
        }));
        h.set_root(window_root);
        h.render(Size {
            width: 300.0,
            height: 300.0,
        });

        // bg1 is focused before the modal opens.
        h.focus(bg1);
        assert_eq!(h.focused(), Some(bg1), "pre: bg1 focused before the modal");

        // Mount the modal (captures pre_dialog_focus = bg1, traps focus
        // to its subtree).
        let visible = h.rt.scope_run(|| Signal::<bool>::new(true));
        let modal: ModalDialog = h.rt.scope_run(|| modal_dialog(visible, FocusableLeaf));
        modal.__p3_12_mount(&mut h.rt, db1);
        h.rt.rebuild_focus_tab_ring_for_test_support();
        // The trap rebuild cleared bg1 from focus (it is outside the
        // dialog scope) — this is the state the restore must reverse.
        assert_ne!(
            h.focused(),
            Some(bg1),
            "during trap: bg1 is no longer focused (scope filtered the ring)"
        );

        // ── Dismiss via Escape THROUGH Runtime::dispatch_event ──
        // The runtime's dialog-stack Esc arm fires the dismiss callback
        // (visible.set(false)); the dialog unmount drives __p3_12_unmount.
        let r = h.key(Key::Escape);
        assert_eq!(
            r,
            EventResult::Handled,
            "restore-8: Escape through the runtime dismisses the modal"
        );
        // Drive the unmount (production: the layout body observes
        // visible=false; here we drive the unmount hook the dialog suites
        // use — the same __p3_12_unmount the restore branch lives in).
        modal.__p3_12_unmount(&mut h.rt);

        // ── Focus restored to bg1 ──
        assert_eq!(
            h.focused(),
            Some(bg1),
            "restore-8 GREENLIT: after dismiss, focus auto-restores to the \
             pre-modal widget (bg1). RED-on-disk pre-fix (focus stayed None — \
             the D5 probe outcome; pre_dialog_focus was dead-coded). AP#18: \
             remove the restore branch in dialog.rs __p3_12_unmount → focus \
             stays None → RED."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T3 (menu-5) — in-app menu keyboard nav through dispatch
// ═════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=diagnostic→mechanism-witness; mechanism=menu-5 GREENLIT fix — a mounted Popup<Menu> receives ArrowDown/Enter through Runtime::dispatch_event (via the pal-4 popup route), highlighting the next selectable row + activating it; the Menu KeyDown handler that did not exist pre-fix
#[test]
fn menu_5_inapp_menu_keyboard_nav_through_runtime_dispatch() {
    on_main(|| {
        use openapp_widget::Popup;
        use openapp_widgets::Menu;

        // W5 (A6-15): rows carry `ActionId`s; the widget's ONE `activated()`
        // event is the channel (subscribed BEFORE the popup is minted).
        let (body, activated) = live_context_menu::keyed_menu(vec![
            ("New".to_string(), ActionId::from("file.new")),
            ("Open".to_string(), ActionId::from("file.open")),
            ("Quit".to_string(), ActionId::from("app.quit")),
        ]);
        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });

        let mut h = DispatchHarness::new(7300);
        let root = h.arena_insert(Box::new(FocusableLeaf));
        h.set_root(root);
        h.render(Size {
            width: 400.0,
            height: 400.0,
        });

        // Mount the REAL Popup<Menu> via the canonical `Runtime::push_popup<W>`
        // wrapper (popup-unification PU-1 — the same mount route
        // `EventCtx::mount_popup` now delegates to). `ContextMenuWidget::into_popup`
        // is the production mount payload `open_at` feeds to `mount_popup`; the
        // wrapper does the arena `insert_dyn` (the popup value moves into it) +
        // pushes the stack entry. Recover the arena widget id via
        // `PopupId::widget_id()`. The Popup<Menu>'s `Widget::handle`
        // forwards to `Menu::handle`; it's on the popup stack so the pal-4
        // non-spatial route targets it.
        let popup: Popup = Popup::new(body);
        let menu_id =
            h.rt.push_popup(popup, openapp_widget::OverlayOrigin::Window)
                .widget_id();
        assert_eq!(
            h.rt.popup_stack_depth(),
            1,
            "menu popup mounted on the runtime popup stack"
        );

        // Read the live menu's highlight model through the arena (a
        // __test-support read of the REAL arena-mounted widget — not a
        // shim). phase7.3-popup-arena-migration — the `Menu` content is a
        // drained first-class arena node reached via the popup's child id
        // (`menu_id` is the Popup node's id).
        let highlighted = |rt: &Runtime| -> Option<usize> {
            let arena = rt.arena();
            let popup = (arena.get(menu_id)? as &dyn ::std::any::Any).downcast_ref::<Popup>()?;
            let mut kids = Vec::new();
            openapp_widget::Widget::children(popup, &mut kids);
            let menu =
                (arena.get(*kids.first()?)? as &dyn ::std::any::Any).downcast_ref::<Menu>()?;
            menu.highlighted_for_test()
        };

        assert_eq!(
            highlighted(&h.rt),
            None,
            "pre: nothing highlighted (the menu carried zero KeyDown arms \
             pre-menu-5)"
        );

        // ── ArrowDown THROUGH Runtime::dispatch_event ──
        // Reaches the menu body via the pal-4 popup-stack non-spatial
        // route; the menu-5 KeyDown handler highlights the first
        // selectable row.
        let r = h.key(Key::ArrowDown);
        assert_eq!(
            r,
            EventResult::Handled,
            "menu-5: ArrowDown through the runtime is consumed by the menu body"
        );
        assert_eq!(
            highlighted(&h.rt),
            Some(0),
            "menu-5 GREENLIT: ArrowDown via Runtime::dispatch_event highlights \
             the first selectable row (New). RED-on-disk pre-fix (no KeyDown \
             arm existed). AP#18: revert the Menu ArrowDown arm → highlight \
             stays None → RED."
        );

        // Second ArrowDown advances to row 1 (Open).
        let _ = h.key(Key::ArrowDown);
        assert_eq!(
            highlighted(&h.rt),
            Some(1),
            "menu-5: second ArrowDown advances the highlight to Open"
        );

        // ArrowUp retreats to row 0.
        let _ = h.key(Key::ArrowUp);
        assert_eq!(
            highlighted(&h.rt),
            Some(0),
            "menu-5: ArrowUp retreats the highlight to New"
        );

        // ── Enter THROUGH Runtime::dispatch_event activates the row ──
        let r = h.key(Key::Enter);
        assert_eq!(
            r,
            EventResult::Handled,
            "menu-5: Enter through the runtime activates the highlighted row"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("file.new")],
            "menu-5 GREENLIT: Enter via Runtime::dispatch_event fires the \
             highlighted row's action (New). AP#18: revert the Menu Enter arm \
             → no action fires → RED."
        );

        // ── Esc closes the (sub)menu via the popup primitive ──
        // The menu body does NOT claim Esc; the popup-stack Esc arm
        // dismisses uniformly (D4 single dismiss path).
        let r = h.key(Key::Escape);
        assert_eq!(
            r,
            EventResult::Handled,
            "menu-5: Escape dismisses the menu through the Popup primitive"
        );
        assert_eq!(
            h.rt.popup_stack_depth(),
            0,
            "menu-5: Esc closes the menu (popup_stack 1→0) — Esc-close-submenu \
             via the canonical Popup dismiss path"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T7 (pop-11) — non-Esc key falls through under an open popup
// ═════════════════════════════════════════════════════════════════════

/// A focused arena widget beneath a popup that RECORDS the key it saw
/// AND is a leaf that ignores the key (so it bubbles / is not swallowed).
struct KeySpyField {
    seen: Rc<RefCell<Vec<String>>>,
}
impl Renderable for KeySpyField {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for KeySpyField {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, .. } = event {
            self.seen.borrow_mut().push(format!("{key:?}"));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "KeySpyField"
    }
}

/// A leaf popup body that ignores ALL keys (so the non-Esc key under it
/// is not consumed by the body — proving the FALL-THROUGH, not a body
/// swallow). Mounted via a `Popup<W>` with dismiss_on_escape.
struct InertPopupBody;
impl Renderable for InertPopupBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertPopupBody {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 80.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertPopupBody"
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=under a dismiss_on_escape popup, a non-Esc KeyDown through Runtime::dispatch_event falls through to the focused arena widget beneath (popup stays open); a subsequent Escape dismisses the popup — the intentional non-swallow + the Esc arm
#[test]
fn pop_11_non_esc_key_falls_through_under_open_popup() {
    on_main(|| {
        use openapp_widget::Popup;

        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut h = DispatchHarness::new(7700);

        // Focused arena field beneath the popup.
        let field = h.arena_insert(Box::new(KeySpyField { seen: seen.clone() }));
        h.set_root(field);
        h.render(Size {
            width: 200.0,
            height: 200.0,
        });
        h.focus(field);
        assert_eq!(h.focused(), Some(field), "pre: the field is focused");

        // Mount an inert popup (dismiss_on_escape=true) on the stack via the
        // production `push_popup<W>` wrapper (PU-6 — the wrapper inserts the
        // popup widget + pushes the trapping focus scope ITSELF, just as the
        // deleted `__p4_3_mount` hook did, and returns the `PopupId`).
        let popup = Popup::new(InertPopupBody).dismiss_on_escape(true);
        let _popup_id =
            h.rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert_eq!(h.rt.popup_stack_depth(), 1, "popup open on the stack");

        // ── A non-Esc KeyDown('a') THROUGH Runtime::dispatch_event ──
        // (a) the popup stays open (it does not swallow the non-Esc key);
        // (b) the keystroke reaches the focused field beneath.
        let _ = h.key(Key::Character("a".to_string()));
        assert_eq!(
            h.rt.popup_stack_depth(),
            1,
            "pop-11: the popup stays open after a non-Esc key (it does not \
             swallow non-Esc keys). AP#18: mutate the popup-stack arm to \
             `return Handled` on all KeyDown → swallows non-Esc too → the \
             field never receives the key → RED."
        );
        assert_eq!(
            seen.borrow().as_slice(),
            &["Character(\"a\")".to_string()],
            "pop-11: the non-Esc keystroke FELL THROUGH to the focused arena \
             widget beneath the open popup (the intentional non-swallow)"
        );

        // ── A subsequent Escape DOES dismiss the popup ──
        let r = h.key(Key::Escape);
        assert_eq!(
            r,
            EventResult::Handled,
            "pop-11: Escape under the popup is consumed by the popup-stack Esc arm"
        );
        assert_eq!(
            h.rt.popup_stack_depth(),
            0,
            "pop-11: Escape dismissed the dismiss_on_escape popup (1→0)"
        );
        // The Escape did NOT additionally reach the field (the Esc arm
        // consumed it).
        assert_eq!(
            seen.borrow().len(),
            1,
            "pop-11: Escape was consumed by the popup, not delivered to the field"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
//  T8 (p46i-6) — 2+-control integration: Tab-ring + no-overlap layout
// ═════════════════════════════════════════════════════════════════════

/// A focusable-children container that lays its 3 controls out in a
/// non-overlapping vertical stack.
///
/// **P4.15.14-b re-anchor.**
/// The retired `__lay_out_children` placement Vec is replaced by the ADR
/// §(e) connected-tree replacement hook (ruling #9): the controls are
/// contributed to the per-window tree through [`Widget::children`], and the
/// distinct-vertical-band geometry — formerly the override's per-child
/// rect Vec — rides the driver-independent post-solve
/// [`Widget::structural_placement`] hook (the `CountingFillRoot` /
/// `seam_resize_reflows_layout` precedent). Each control's band is a pure
/// function of the solved container box, so no child pre-measure is needed
/// (the SA32 contract the override carried is retired with the mechanism).
/// The runtime gives each control the same real non-overlapping absolute
/// bounds; the controls paint within them.
struct ControlStack {
    ids: Vec<WidgetId>,
}
const STACK_ROW_H: f32 = 40.0;
const STACK_W: f32 = 220.0;
impl Renderable for ControlStack {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ControlStack {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ControlStack"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Enroll in the post-solve structural-placement pass (ADR §(e) /
        // ruling #8/#9: the driver-independent successor to the retired
        // `__lay_out_children` placement Vec). Children EMPTY here — the
        // per-control bands are supplied post-solve by
        // `structural_placement`.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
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
        // Place each control at a distinct vertical band — a non-overlapping
        // stack. Identical geometry to the retired `__lay_out_children`
        // override's per-child rect Vec; now expressed as the structural
        // placement the connected solve absolutely-places + commits.
        Some(openapp_widget::StructuralPlacement::new(
            self.ids
                .iter()
                .enumerate()
                .map(|(i, &id)| {
                    openapp_widget::StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                0.0,
                                i as f32 * STACK_ROW_H,
                            ),
                            size: Size {
                                width: STACK_W,
                                height: STACK_ROW_H,
                            },
                        },
                    )
                })
                .collect(),
        ))
    }
}

/// Do two rects overlap (strictly — sharing only an edge does not count
/// as overlap)?
fn rects_overlap(a: Rect, b: Rect) -> bool {
    let ax2 = a.origin.x + a.size.width;
    let ay2 = a.origin.y + a.size.height;
    let bx2 = b.origin.x + b.size.width;
    let by2 = b.origin.y + b.size.height;
    a.origin.x < bx2 && b.origin.x < ax2 && a.origin.y < by2 && b.origin.y < ay2
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=mount Checkbox+Switch+Slider as siblings, Tab through Runtime::dispatch_event traverses them in declaration order (Shift+Tab reverses), AND the three painted bounding rects from one real paint pass are pairwise non-overlapping (MockPainter vector capture)
#[test]
fn p46i_6_two_controls_tab_ring_and_no_overlap_layout() {
    on_main(|| {
        let mut h = DispatchHarness::new(7800);

        // Three DISTINCT controls as siblings.
        let cb = h.arena_insert(Box::new(checkbox("Enable", Signal::new(false))));
        let sw = h.arena_insert(Box::new(switch(Signal::new(false))));
        let sl = h.arena_insert(Box::new(Slider::new(Signal::new(0.5))));
        let root = h.arena_insert(Box::new(ControlStack {
            ids: vec![cb, sw, sl],
        }));
        h.set_root(root);
        // One real layout + paint pass — populates per-control absolute
        // bounds AND the MockPainter vector capture.
        h.render(Size {
            width: 400.0,
            height: 300.0,
        });

        // ── (1) Tab-ring traversal across distinct controls ──
        // No widget focused → first Tab lands on the first ring entry (cb).
        let r = h.key(Key::Tab);
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            h.focused(),
            Some(cb),
            "p46i-6: Tab via Runtime::dispatch_event focuses the first control \
             (Checkbox). AP#18: collapse ControlStack::children() to report \
             only the Checkbox → Tab from the Switch position cannot reach the \
             Slider → the sequence assertion REDs."
        );
        let _ = h.key(Key::Tab);
        assert_eq!(
            h.focused(),
            Some(sw),
            "p46i-6: Tab advances Checkbox→Switch in declaration order"
        );
        let _ = h.key(Key::Tab);
        assert_eq!(
            h.focused(),
            Some(sl),
            "p46i-6: Tab advances Switch→Slider in declaration order"
        );
        // Shift+Tab reverses.
        let _ = h.shift_key(Key::Tab);
        assert_eq!(
            h.focused(),
            Some(sw),
            "p46i-6: Shift+Tab reverses Slider→Switch through the runtime"
        );

        // ── (2) No-overlap adjacent layout from the real paint pass ──
        // Read each control's RESOLVED bounds (absolute window coords the
        // runtime assigned) and confirm pairwise non-overlap. The bounds
        // are what the runtime fed each control's paint(); the controls
        // paint WITHIN them (verified below via the MockPainter capture).
        let r_cb = h
            .bounds(cb)
            .expect("checkbox has resolved bounds after paint");
        let r_sw = h.bounds(sw).expect("switch has resolved bounds");
        let r_sl = h.bounds(sl).expect("slider has resolved bounds");

        assert!(
            !rects_overlap(r_cb, r_sw),
            "p46i-6: Checkbox and Switch bounds must not overlap. cb={r_cb:?} \
             sw={r_sw:?}. AP#18: lay the three controls at the same origin \
             (overlapping) → this REDs."
        );
        assert!(
            !rects_overlap(r_cb, r_sl),
            "p46i-6: Checkbox and Slider bounds must not overlap. cb={r_cb:?} \
             sl={r_sl:?}"
        );
        assert!(
            !rects_overlap(r_sw, r_sl),
            "p46i-6: Switch and Slider bounds must not overlap. sw={r_sw:?} \
             sl={r_sl:?}"
        );

        // ── (2b) The painted rects are real (not a structural proxy) ──
        // Read the MockPainter vector capture from the real paint pass and
        // confirm the controls actually painted fill rects INSIDE their
        // resolved bounds (so the geometry asserted above is the geometry
        // the controls rendered into — no `d>0` proxy, no source grep).
        let painted: Vec<Rect> = h.last_paint.calls.iter().filter_map(|c| c.rect()).collect();
        let in_band = |band: Rect| {
            painted.iter().any(|p| {
                // A painted fill whose center sits inside this control's
                // band — proof the control rendered into its own
                // non-overlapping region.
                let cx = p.origin.x + p.size.width * 0.5;
                let cy = p.origin.y + p.size.height * 0.5;
                cx >= band.origin.x
                    && cx <= band.origin.x + band.size.width
                    && cy >= band.origin.y
                    && cy <= band.origin.y + band.size.height
            })
        };
        assert!(
            in_band(r_cb) && in_band(r_sw) && in_band(r_sl),
            "p46i-6: each control painted a real fill rect inside its own \
             resolved band (the no-overlap geometry is the geometry the \
             controls rendered, read from the MockPainter vector capture — \
             not a source grep or a `d>0 anywhere` proxy). painted={painted:?}"
        );
    });
}

// Silence the unused-import lint for `Cell` if a refactor drops its sole
// use; it is referenced by the menu highlight model indirectly through
// the widget crate, so keep the explicit import discoverable.
#[allow(dead_code)]
fn _suppress(_c: Cell<u8>, _o: OwnedFieldValue) {}
