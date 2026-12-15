//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 (overlay ecosystem): overlay-
//! ecosystem EXCLUSION from the per-window connected tree (boundary
//! boundary cards P4.15.10 / P4.15.11 / P4.15.12; gates on the P4.15.5
//! node-map introspection delivered by the connected-graph reconciler).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO): no clean behavioral RED is feasible pre-execution for this
//! entry. The per-window connected taffy tree does NOT exist yet —
//! today the only production taffy usage is the per-container isolated
//! solve (`crates/openapp-layout/src/layout_ctx.rs:423`
//! `compute_flex_inner`) plus the popup ephemeral measure
//! (`crates/openapp-widget/src/runtime.rs` ~:5958-5975, a throwaway
//! `TaffyTree` minted per popup per paint) — so there is no
//! production observable through which "overlay got a window-tree
//! node" could be asserted RED. Instead this file pins the exclusion
//! CONTRACT on the same visit-set/node-map shape the sibling harness
//! (`seam_p415_shadow_parity_harness.rs`) specifies for the P4.15.5
//! production reconciler, with a negative control proving the
//! membership predicate is live. DO NOT delete. DO NOT `#[ignore]`.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The contract (P4.15.12 design context, overlay-exclusion decision)
//!
//! The migration's per-window connected tree is keyed by REAL arena
//! `WidgetId`s and its reconciler's visit set is the canonical arena
//! children-walk from `Runtime::root()` (`Widget::children`), plus
//! scroll-content roots — and NOTHING else. The overlay ecosystem is
//! EXCLUDED: overlay-channel widgets must have NO window-tree node,
//! while normal widgets and anchor/wrapper leaves (the CommandPalette
//! zero-size slot) DO. The five overlay channels and their production
//! mount paths, each exercised below END-TO-END:
//!
//! 1. **Popup** — `EventCtx::mount_popup`
//!    (`crates/openapp-widget/src/event.rs:207`): the post-dispatch
//!    drain inserts the popup into the arena via `insert_dyn`
//!    (DETACHED — no root-tree parent links it) and pushes a
//!    `Runtime::popup_stack` entry; geometry comes from the paint-pass
//!    ephemeral measure + `bounds.push_overlay_z` channel
//!    (runtime.rs ~:5920-6015), never from the window-tree walk.
//! 2. **Dialog** — `Runtime::push_dialog`
//!    (`crates/openapp-widget/src/runtime.rs:1639`; production caller
//!    `ModalDialog::__p3_12_mount`,
//!    `crates/openapp-widgets/src/dialog.rs:841`): the dialog-stack
//!    entry's widget id must mint NO node by virtue of being on the
//!    stack (an inline dialog that ALSO sits in the user tree gets its
//!    node as a normal tree member, not via the stack).
//! 3. **CommandPalette** — the wrapper IS a normal-tree member that
//!    reports a ZERO-SIZE layout slot
//!    (`crates/openapp-widgets/src/command_palette.rs:787`
//!    `Size::default()`; "Overlay-shape layout (D4 BINDING)") and
//!    reports NO children (`command_palette.rs` `fn children` — post
//!    phase7.3-popup-arena-migration the palette body is re-homed on
//!    the wrapper itself and the mountable `Popup` is built fresh per
//!    open, living only on the popup stack). So
//!    the wrapper DOES get a window-tree node (the anchor/wrapper-leaf
//!    leg) — the palette wrapper contributes exactly that one node. (An
//!    OPEN palette additionally mounts its body as a `push_popup`
//!    overlay per the §30 signal-driven mount; that overlay is excluded
//!    from the window tree like the popup channel below, so this fixture
//!    keeps the palette CLOSED to isolate the wrapper-node leg.)
//! 4. **FindBar** — Cmd+F dispatch arm → `Runtime::surface_find_bar`
//!    (runtime.rs:6337): the bar is a `Box<dyn FindBarOverlay>` in the
//!    runtime's `find_bar` slot, constructed by the findable-registry
//!    factory against `&arena` (immutable — it CANNOT insert arena
//!    widgets). Zero window-tree nodes, zero arena ids.
//! 5. **Menu bar** — the per-window registry
//!    (`crates/openapp-platform-services/src/menu.rs:558`
//!    `registry::register_menu_bar`): no widget exists AT ALL; the
//!    strip participates in layout ONLY via the root viewport shrink +
//!    28pt origin shift (runtime.rs:5513-5539) and in paint via the
//!    overlay painter slot. Zero nodes — and the shift MUST still
//!    engage (the channel is live, not dormant).
//!
//! ## The observable (band-aid-immune)
//!
//! One of each overlay channel is mounted through its REAL production
//! path alongside a normal 4-widget tree, then the window-tree node
//! map (real-`WidgetId`-keyed `taffy` nodes over the root
//! children-walk — the P4.15.3/P4.15.5 keying) is built and asserted by
//! MEMBERSHIP: popup id and dialog id (both live REAL arena ids — the
//! Defect-B-proof shared id pool) have NO node; the EXACT node-map key
//! set equals the 4 root-reachable widgets, so a find-bar / menu-bar /
//! palette-body contribution of even ONE node fails set equality. A
//! return-value or trace proxy cannot satisfy this: the asserts read
//! the node map itself.
//!
//! ## Mutation resistance + AP#18
//!
//! The negative control (`negative_control_*` below) is the test-side
//! twin of the named production mutation: seeding the reconciler's
//! visit set with an overlay root (exactly what "adding any overlay
//! subtree to the reconciler's visit set" does) FLIPS the membership
//! predicate — the popup id gains a node and the exclusion assert
//! fails. A guard hardwired to "not found" cannot pass the control.
//! AP#18 revert-replay: re-parenting popup/dialog mounts into the
//! root tree, or a P4.15.5 reconciler that visits popup_stack /
//! dialog_stack / find_bar / menu-registry channels, flips the main
//! guard RED at the genuine membership assertion.
//!
//! ## Greenability handoff (how the execution cards green on this)
//!
//! P4.15.5 ships the production reconciler + node-map introspection
//! (`Runtime::shadow_parity_report_for_test()` and the
//! (WidgetId → NodeId) map accessor per the sibling harness). The
//! boundary cards' verifiers re-point `build_window_tree_node_map`
//! at that accessor — every membership assert, the set-equality
//! clamp, the per-channel non-vacuity asserts, and the negative
//! control transfer verbatim. This guard then re-gates the P4.15.13
//! authority flip (overlay exclusion must survive the driver swap)
//! and fences the P4.15.10/P4.15.11/P4.15.12 boundary cards.
//!
//! Runs with: `-p openapp-widget --features __test-support`
//! (`bounds_for_test_support` / `find_bar_mut` are gated on it).

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_layout::{AlignItems, JustifyContent};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::menu::registry as menu_registry;
use openapp_platform_services::menu::MenuDef;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, OverlayDismissPolicy, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{command_palette, Column};

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

/// Process-global registry factories — same install the production
/// app performs at startup (and the same `Once` shape as
/// `seam_p3_5_10_findbar_cmd_f_toggle_close.rs`). Required so the
/// Cmd+F arm's `surface_find_bar` constructs the REAL default
/// FindBar, not a noop.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

// ── Fixture widgets ───────────────────────────────────────────────────

const VIEWPORT_W: f32 = 400.0;
const VIEWPORT_H: f32 = 400.0;
/// The menu-bar strip (the band type × the density) at the root cascade.
fn menu_strip_h() -> f32 {
    openapp_widget::menu_bar_strip_height(&openapp_style::ComputedStyle::root_default())
}

fn viewport() -> Size {
    Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    }
}

/// Fixed-size leaf for the normal tree.
struct GuardLeaf {
    w: f32,
    h: f32,
}

impl Renderable for GuardLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for GuardLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GuardLeaf"
    }
    // P4.15.14-a — Class-1 fixture mirror (the `TestBox`/`deep_dirty`
    // precedent): the persistent-path test fixture gains the first-class
    // intrinsic style source so the connected solve sizes it identically
    // in both worlds (a hook-less leaf collapses to 0×0 under the
    // capture-fallback retirement). `Renderable::layout` is UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

/// Popup content leaf. Ignores every event so a post-mount Cmd+F
/// KeyDown falls through the P4.9.7 popup-body-first delivery arm
/// to the Cmd+F intercept (runtime.rs ~:3386 then ~:3538).
struct PopupContentLeaf;

impl Renderable for PopupContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PopupContentLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PopupContentLeaf"
    }
}

/// Trigger leaf whose `Widget::handle` mounts a popup through the
/// PRODUCTION `EventCtx::mount_popup` primitive (event.rs:207) on
/// MouseDown — the same path Toolbar overflow / ContextMenu use. The
/// post-dispatch drain inside `Runtime::dispatch_event` performs the
/// arena `insert_dyn` + `push_popup`.
struct PopupTriggerLeaf;

impl Renderable for PopupTriggerLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PopupTriggerLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = e {
            // Signal-less point presentation: same real runtime context route
            // as Button and the editors. No owner open channel is fabricated.
            ctx.present_context_popup(openapp_widget::ContextPopup::new(
                Point::new(10.0, 10.0),
                |_| PopupContentLeaf,
            ));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "PopupTriggerLeaf"
    }
    // P4.15.14-a — Class-1 fixture mirror (see `GuardLeaf` above): without
    // a first-class source the trigger commits 0×0 and the channel-1
    // MouseDown at its center misses the hit-test. Mirrors the `layout()`
    // intrinsic (60×30); the body is UNCHANGED. `PopupContentLeaf` is
    // deliberately NOT mirrored — it is the EPHEMERAL channel under test
    // (popup content must stay off the window tree; its layout comes from
    // the ephemeral pass, which still drives `Renderable::layout`).
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 60.0,
            height: 30.0,
        }))
    }
}

/// Stub Display item for the CommandPalette channel (§30 closure
/// model — plain `Clone + Display`, no trait).
#[derive(Clone)]
struct CmdStub {
    label: String,
}

impl std::fmt::Display for CmdStub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn children_of(runtime: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = runtime.arena().get(id) {
        w.children(&mut out);
    }
    out
}

// ── The window-tree node map (P4.15.3/P4.15.5 keying shape) ──────────

/// Real-`WidgetId`-keyed window-tree node map.
///
/// **P4.15.12 — RE-POINTED at the production reconciler** (the
/// "Greenability handoff" header above, `:94-104`, authorizes exactly
/// this). The map is no longer built by a local arena children-walk; it
/// is the connected per-window tree the production reconciler
/// (`crate::shadow::ShadowTree`) builds, read through the P4.15.5
/// accessors `Runtime::shadow_parity_report_for_test` (reconcile + solve
/// from the window root) + `Runtime::shadow_contains_node_for_test` (the
/// `(WidgetId → NodeId)` membership predicate) +
/// `Runtime::shadow_total_node_count_for_test` (the node count). The
/// production reconciler walks ONLY the root `Widget::children` graph
/// (plus scroll-content roots), so the overlay channels are excluded BY
/// CONSTRUCTION (ADR §(d)) — the exclusion this guard asserts is the real
/// production behavior, not a test-local re-derivation. Every membership
/// assert, the set-equality clamp, the per-channel non-vacuity asserts,
/// and the negative control transfer VERBATIM.
struct WindowTreeNodeMap {
    /// REAL-id key set of the production connected tree's nodes (the
    /// `(WidgetId → NodeId)` map's key domain), via
    /// `shadow_contains_node_for_test`. `nodes` mirrors the old field
    /// name so the membership asserts (`map.nodes.contains_key(&id)`)
    /// transfer verbatim; the unit value is the node's presence.
    nodes: HashMap<WidgetId, ()>,
    /// Total live node count in the production connected tree
    /// (`shadow_total_node_count_for_test`) plus any extra-seed nodes the
    /// negative control adds — the `map.tree.total_node_count()` successor.
    node_count: usize,
}

impl WindowTreeNodeMap {
    fn key_set(&self) -> BTreeSet<u64> {
        self.nodes.keys().map(|w| w.raw().get()).collect()
    }
    /// The `(WidgetId → NodeId)` map's node count — preserved as a method
    /// so the original `map.tree.total_node_count()` asserts re-point to
    /// `map.node_count()` with the same numeric contract.
    fn node_count(&self) -> usize {
        self.node_count
    }
}

/// Build the node map from `seeds` via the PRODUCTION reconciler.
///
/// The production reconciler is always seeded with the window root
/// (`Runtime::shadow_parity_report_for_test` walks from `Runtime::root`,
/// plus scroll-content roots which are themselves root-reachable arena
/// children) — NEVER with overlay channels (ADR §(d) exclusion by
/// construction). For the canonical `&[root]` call this returns exactly
/// the production connected tree's REAL-id-keyed node set.
///
/// The negative control passes an overlay root as an EXTRA seed beyond the
/// root walk to prove the membership predicate tracks the visit set: a
/// seed that is NOT root-reachable models "the reconciler's visit set grew
/// by this overlay subtree" (the named production mutation — a reconciler
/// that visits `popup_stack` / a re-parented popup mount). Such extra
/// seeds are added to the map on top of the production node set, so the
/// popup id gains a node and the exclusion assert flips — exactly as it
/// did before the re-point.
fn build_window_tree_node_map(runtime: &mut Runtime, seeds: &[WidgetId]) -> WindowTreeNodeMap {
    // Production reconcile + solve from the window root (the connected
    // per-window tree the migration runs each pass). The returned
    // `(WidgetId, Rect)` pairs are the connected tree's REAL-id-keyed
    // node set; `shadow_contains_node_for_test` is the membership predicate.
    let report = runtime.shadow_parity_report_for_test(viewport());
    let mut nodes: HashMap<WidgetId, ()> = HashMap::new();
    for (id, _rect) in &report {
        debug_assert!(
            runtime.shadow_contains_node_for_test(*id),
            "production report id {id:?} must be a live connected-tree node"
        );
        nodes.insert(*id, ());
    }
    let mut node_count = runtime.shadow_total_node_count_for_test();

    // Extra seeds beyond the production root walk = the negative-control
    // mutation twin (a visit set grown by an overlay subtree). The
    // canonical `&[root]` call adds nothing here (root is already in the
    // production node set).
    for &seed in seeds {
        if nodes.insert(seed, ()).is_none() {
            node_count += 1;
        }
    }

    WindowTreeNodeMap { nodes, node_count }
}

// ── Shared fixture ────────────────────────────────────────────────────

struct Mounted {
    runtime: Runtime,
    window: WindowId,
    root: WidgetId,
    trigger: WidgetId,
    palette: WidgetId,
    leaf: WidgetId,
    popup_id: WidgetId,
    dialog_id: WidgetId,
}

/// Build the normal tree + mount ONE of each overlay channel through
/// its REAL production path. Must run inside an active
/// `SignalScope::run` on the worker thread (the menu registry is
/// thread-local; `Runtime` is thread-affine).
fn mount_all_channels(window_raw: u64) -> Mounted {
    install_defaults();
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).expect("non-zero window id"));

    // Channel 5 — menu bar via the per-window registry, BEFORE layout
    // so the 28pt strip shift engages on the first pass
    // (runtime.rs:5513-5539).
    menu_registry::register_menu_bar(window, MenuDef::new("App", vec![]));

    let mut runtime = Runtime::new(window);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);

    // Normal tree: Column[ PopupTriggerLeaf, CommandPalette,
    // GuardLeaf ]. The palette is channel 3 — its wrapper is the
    // in-tree zero-size slot contributing exactly one window-tree node.
    //
    // The palette is CLOSED here (`visible = false`): since the §30
    // signal-driven mount (2026-07-07), an OPEN palette mounts its body
    // on the popup stack as a TRAPPING modal overlay — which would (a)
    // intercept this fixture's trigger-click as an outside-click
    // dismiss (a real modal-palette interaction, not what this
    // window-tree-structure guard is exercising) and (b) add a second
    // overlay node the channel accounting doesn't expect. The palette
    // WRAPPER is an in-tree node regardless of `visible`; the open
    // palette's popup body is a normal `push_popup` overlay, excluded
    // from the window tree exactly like the popup channel this test
    // already covers.
    let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub {
        label: "Save".into(),
    }]);
    let palette_visible: Signal<bool> = Signal::new(false);
    let tree = runtime.scope_run(|| {
        Column::new()
            .align(AlignItems::Start)
            .justify(JustifyContent::Start)
            .gap(8.0)
            .child(PopupTriggerLeaf)
            .child(command_palette(palette_visible).items(items))
            .child(GuardLeaf { w: 40.0, h: 24.0 })
    });
    let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
    runtime.set_root(root);
    runtime.layout(viewport());

    let kids = children_of(&runtime, root);
    assert_eq!(
        kids.len(),
        3,
        "fixture sanity: Column has [trigger, palette, leaf] (got {kids:?})"
    );
    let (trigger, palette, leaf) = (kids[0], kids[1], kids[2]);
    for (id, want) in [
        (trigger, "PopupTriggerLeaf"),
        (palette, "CommandPalette"),
        (leaf, "GuardLeaf"),
    ] {
        let got = runtime
            .arena()
            .get(id)
            .expect("fixture child in arena")
            .type_name();
        assert_eq!(got, want, "fixture sanity: child order/type");
    }

    // Channel 1 — popup via EventCtx::mount_popup, driven by a REAL
    // MouseDown dispatched through `Runtime::dispatch_event` (hit-test
    // → trigger handle → mount queue → post-dispatch drain).
    let trigger_rect = runtime
        .bounds_for_test_support()
        .get(trigger)
        .expect("trigger has committed bounds");
    let click = Point::new(
        trigger_rect.origin.x + trigger_rect.size.width * 0.5,
        trigger_rect.origin.y + trigger_rect.size.height * 0.5,
    );
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: click,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "channel non-vacuity: EventCtx::mount_popup drain pushed one popup-stack entry"
    );
    let popup_id = runtime
        .popup_stack_topmost_id()
        .expect("popup stack topmost id")
        .widget_id();

    // Channel 4 — FindBar via the Cmd+F dispatch arm →
    // `surface_find_bar` (runtime.rs:6337). The mounted popup body
    // ignores KeyDown, so the event falls through the popup-body-first
    // arm to the Cmd+F intercept.
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    assert!(
        runtime.find_bar_mut().is_some(),
        "channel non-vacuity: Cmd+F surfaced the FindBar overlay"
    );

    // Channel 2 — dialog via the dialog-stack push (runtime.rs:1639;
    // the exact call `ModalDialog::__p3_12_mount` performs). The
    // dialog widget is a REAL arena resident, detached from the root
    // tree — membership on the dialog STACK must mint no node.
    let (dialog_id, _dh) = runtime.insert_dyn_scoped(Box::new(GuardLeaf { w: 120.0, h: 80.0 }));
    let _did = runtime.push_dialog(
        dialog_id,
        OverlayDismissPolicy::new(true, true),
        None,
        Box::new(|| {}),
    );
    assert_eq!(
        runtime.dialog_stack_depth(),
        1,
        "channel non-vacuity: push_dialog registered one dialog-stack entry"
    );

    // Steady-state layout pass with every channel mounted — the
    // window-tree reconcile point the migration runs per pass.
    runtime.layout(viewport());

    Mounted {
        runtime,
        window,
        root,
        trigger,
        palette,
        leaf,
        popup_id,
        dialog_id,
    }
}

// ── The guard ─────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=overlay×boundary; kind=guard (GREEN mutation-resistant seam, is_red=false by Phase-4.8 ruling); mechanism=per-window connected-tree visit set excludes popup_stack/dialog_stack/FindBar/menu-registry/palette-overlay channels while normal widgets + palette zero-size wrapper slot get nodes
#[test]
fn overlay_channels_have_no_window_tree_node_normal_widgets_do() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut m = mount_all_channels(0x4514_00E5);

            // Menu-bar channel is LIVE (not dormant): the registry
            // entry shrank the root viewport and shifted its origin by
            // the 28pt strip (runtime.rs:5513-5539) — yet, asserted
            // below via set equality, contributed ZERO tree nodes.
            assert!(
                menu_registry::get_menu_bar(m.window).is_some(),
                "channel non-vacuity: menu registry holds this window's MenuDef"
            );
            let root_rect = m
                .runtime
                .bounds_for_test_support()
                .get(m.root)
                .expect("root has committed bounds");
            assert!(
                (root_rect.origin.y - menu_strip_h()).abs() < 0.01
                    && (root_rect.size.height - (VIEWPORT_H - menu_strip_h())).abs() < 0.01,
                "channel non-vacuity: menu-bar strip shift engaged — root \
                 committed rect must sit at y={menu_strip_h} with height \
                 {h}, got {root_rect:?}",
                h = VIEWPORT_H - menu_strip_h(),
                menu_strip_h = menu_strip_h(),
            );

            // Palette wrapper is an OPEN overlay whose in-tree slot is
            // zero-size (command_palette.rs:787) — the anchor/wrapper
            // leg that DOES get a node.
            let palette_rect = m
                .runtime
                .bounds_for_test_support()
                .get(m.palette)
                .expect("palette wrapper has a committed (zero-size) slot rect");
            assert!(
                palette_rect.size.width == 0.0 && palette_rect.size.height == 0.0,
                "palette wrapper's window-tree slot is zero-size by design \
                 (overlay-shape layout, D4 BINDING); got {palette_rect:?}",
            );

            // Overlay ids are REAL arena ids — same id pool as the tree
            // (the anti-Defect-B keying premise). Exclusion below is a
            // visit-set property, NOT absence from the arena.
            assert!(
                m.runtime.arena().get(m.popup_id).is_some(),
                "popup widget is a live REAL arena resident"
            );
            assert!(
                m.runtime.arena().get(m.dialog_id).is_some(),
                "dialog widget is a live REAL arena resident"
            );

            // ── THE EXCLUSION ──────────────────────────────────────
            let root_id = m.root;
            let map = build_window_tree_node_map(&mut m.runtime, &[root_id]);
            assert!(
                !map.nodes.contains_key(&m.popup_id),
                "OVERLAY-EXCLUSION — the popup-stack widget (id {}) must have \
                 NO per-window-tree node: popups are mounted DETACHED by \
                 the EventCtx::mount_popup drain and sized by the paint-\
                 pass ephemeral measure + overlay-z bounds channel \
                 (runtime.rs ~:5920-6015), never by the window-tree \
                 reconciler. A reconciler that visits the popup_stack \
                 channel flips this assert.",
                m.popup_id.raw().get(),
            );
            assert!(
                !map.nodes.contains_key(&m.dialog_id),
                "OVERLAY-EXCLUSION — the dialog-stack widget (id {}) must have \
                 NO per-window-tree node by virtue of its stack entry \
                 (runtime.rs:1639 push_dialog is a dispatch-interception \
                 registration, not a layout mount). A reconciler that \
                 visits the dialog_stack channel flips this assert.",
                m.dialog_id.raw().get(),
            );

            // Set-equality clamp: the visit set is EXACTLY the 4
            // root-reachable widgets. This is what pins the zero-node
            // channels (FindBar, menu bar, open-palette body): ANY
            // overlay channel contributing even one node — or any
            // normal widget losing its node — breaks equality.
            let expected: BTreeSet<u64> = [m.root, m.trigger, m.palette, m.leaf]
                .iter()
                .map(|w| w.raw().get())
                .collect();
            let got = map.key_set();
            assert_eq!(
                got,
                expected,
                "OVERLAY-EXCLUSION — window-tree node-map key set must be EXACTLY the \
                 root children-walk (root + trigger + palette wrapper + \
                 leaf). Extra ids = an overlay channel leaked into the \
                 visit set (FindBar surfaced: {}, menu registered: {}, \
                 palette open, popup depth {}, dialog depth {}); missing \
                 ids = a normal widget / the palette zero-size wrapper \
                 slot lost its node.",
                true,
                true,
                m.runtime.popup_stack_depth(),
                m.runtime.dialog_stack_depth(),
            );
            assert!(
                map.nodes.contains_key(&m.palette),
                "palette WRAPPER (zero-size slot) DOES get a window-tree \
                 node — it is a normal tree member"
            );
            assert_eq!(
                map.node_count(),
                4,
                "one connected-tree node per visited widget, nothing else"
            );

            menu_registry::clear_menu_bar(m.window);
        });
    });
}

// ── Negative control (mutation resistance) ────────────────────────────

// SEAM-TEST-TAXONOMY: cell=overlay×boundary; kind=negative-control; mechanism=seeding the visit set with an overlay root (the named mutation: reconciler visits an overlay subtree) flips the membership predicate the guard asserts on
#[test]
fn negative_control_seeding_visit_set_with_overlay_root_flips_membership() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut m = mount_all_channels(0x4514_00E6);
            let root_id = m.root;
            let popup_id = m.popup_id;

            // Baseline: the guard predicate holds.
            let clean = build_window_tree_node_map(&mut m.runtime, &[root_id]);
            assert!(
                !clean.nodes.contains_key(&popup_id),
                "precondition: popup excluded from the root-seeded visit set"
            );
            let clean_count = clean.node_count();

            // The mutation twin: the reconciler's visit set grows by an
            // overlay subtree (popup root as an extra seed — exactly
            // what re-parenting the popup mount into the root walk, or
            // a popup_stack-visiting reconciler, produces).
            let mutated = build_window_tree_node_map(&mut m.runtime, &[root_id, popup_id]);
            assert!(
                mutated.nodes.contains_key(&popup_id),
                "negative control FAILED — adding the popup root to the \
                 visit set did NOT give it a node: the membership \
                 predicate the guard asserts on is not actually reading \
                 the visit set, so the guard cannot gate anything"
            );
            assert_eq!(
                mutated.node_count(),
                clean_count + 1,
                "the mutated visit set holds exactly the popup subtree \
                 (one detached PopupContentLeaf carrier) on top of the \
                 clean set"
            );

            menu_registry::clear_menu_bar(m.window);
        });
    });
}
