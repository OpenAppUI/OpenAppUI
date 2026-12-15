//! phase5.3 p5-3-12 — **B17: SUSPENSE PIXEL RE-EXPRESSION** — the four-state
//! async panel B6 (`phase1_dynamic_four_state_pixel.rs`) re-expressed via the
//! PUBLIC [`openapp_widget::suspend`] sugar instead of a hand-rolled
//! [`openapp_widget::dynamic`], proving the sugar produces a BYTE-IDENTICAL
//! rendered result to the primitive.
//!
//! ## Why this is B17 and not a clone of B6
//!
//! B6 drives a `Signal<LoadState>` through a hand-rolled `dynamic`. B17 drives
//! the SAME four mutually-distinct opaque solids through `suspend` — the Leptos
//! `<Suspense>` sugar (`suspend` reduces to a `dynamic` keyed on the resolved-ness
//! `bool`). The two panels are driven through the IDENTICAL color sequence and
//! asserted observationally identical (the equivalence cross-check), so a
//! `suspend` that mis-mapped a state to the wrong branch — or compiled but never
//! actually swapped, or swapped but never tore the old subtree down — DIVERGES
//! from the `dynamic` reference and fails.
//!
//! ### How the four DISTINCT colors ride `suspend`'s two-state shape
//!
//! `suspend` natively covers two states (`Loading` → `loading`, `Ready(v)` →
//! `ready(&v)`); the four-state B6 panel needs four distinct colors. The witness
//! ALTERNATES the resolved-ness `bool` on every flip (Loading → Ready → Loading →
//! Ready), so EVERY flip crosses the resolved-ness key edge and forces a genuine
//! `suspend` rebuild (TYPE swap + old-subtree teardown — the band-aid-immune
//! observables). A captured (NON-reactive) `Rc<Cell<usize>>` "epoch" the harness
//! increments before each flip selects which of the four B6 colors the
//! `loading`/`ready` closure paints at that build — a deterministic build-time
//! color SELECTOR, NOT the change-guard key (the key is the resolved-ness `bool`,
//! pinned by the `-> Dynamic<bool>` return + the negative control below). The
//! parallel `dynamic` reference is driven by the SAME epoch sequence keyed on a
//! `Signal<usize>` epoch, so per-flip both panels paint the SAME color.
//!
//! ### WRONG-branch detection (why a "never-ready" mutant is caught)
//!
//! The `loading` and `ready` closures paint from the same per-epoch color ONLY
//! when invoked on the branch the epoch expects: at a LOADING epoch (0, 2) the
//! `loading` closure paints `B6_COLORS[epoch]` and the `ready` closure paints the
//! distinct `WRONG_COLOR`; at a READY epoch (1, 3) it is the reverse. So a
//! `suspend` mutant that fires the WRONG branch (e.g. "always render `loading`")
//! paints `WRONG_COLOR` at a Ready epoch → fails observable (1) (the color is not
//! the expected B6 color) AND observable (3) (it diverges from the `dynamic`
//! reference, which always paints the correct `B6_COLORS[epoch]`). This is the
//! load-bearing guard that a branch-blind color selector would lack.
//!
//! ## What this pins (band-aid-immune — the DUAL atomicity proof, per B6)
//!
//! Per flip, after a ≥2-frame settle pump + drop-queue drain, for BOTH the
//! `suspend` panel AND the `dynamic` reference:
//!
//!   (1) **NEW pixels** — the dominant color of the panel's painted region equals
//!       the NEW state's distinctive solid (read off `read_pixels` on the macOS
//!       pixel arm / the file-local `ColorRecorder`'s captured fills on the
//!       cross-platform arm). The TYPE swapped (each state is a DISTINCT widget
//!       type painting a DISTINCT opaque solid) — proving the `suspend`-driven
//!       swap fired.
//!   (2) **OLD-widget ABSENCE** — the PREVIOUS state's child WidgetId is GONE from
//!       BOTH `arena().get(old).is_none()` AND
//!       `bounds_for_test_support().get(old).is_none()` (the corruption-free
//!       bounds accessor — Phase-4.13 lesson: NOT `bounds_snapshot_for_test`).
//!   (3) **EQUIVALENCE** — the `suspend` panel's per-flip captured color AND its
//!       post-settle old-id-absence are the SAME as the `dynamic` reference driven
//!       through the identical sequence. "Matches the Phase-1 pixel witness B6"
//!       made falsifiable.
//!
//! ## Negative control (proves resolved-`bool` key, NOT payload — PLAN §1.1)
//!
//! An EQUAL-resolved-ness re-write between two flips — a `Ready(v) → Ready(v')`
//! write that keeps the resolved-`bool` true (same epoch) — leaves the dominant
//! color AND the `suspend` node's child id UNCHANGED. A "key on the payload"
//! mutant (rebuild on every `Ready(v')` write) FAILS here (the child id churns).
//!
//! ## Mutation-resistance
//!
//!   - "key on the payload" mutant → fails the negative control (child id churns
//!     on an equal-resolved-ness write).
//!   - "never swap" mutant (always renders `loading`) → fails observable (1) (the
//!     color never advances to the Ready branch's color) + (3) (diverges from the
//!     `dynamic` reference).
//!   - "never tear down old" mutant (drop the deferred `remove_widget`) → fails
//!     observable (2) (the old id stays resident).
//!   - "mis-map a state to the wrong branch" mutant → fails (3) (diverges from the
//!     reference).
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//!   - Revert the `suspend` reduction (stop keying on resolved-ness / stop calling
//!     `dynamic`) → the suspend panel no longer swaps / diverges from the reference
//!     → (1)/(3) re-RED.
//!   - Revert the Step-5 teardown's deferred `remove_widget` (p5-3-04 drain /
//!     p5-3-06 rebuild) → old ids persist → (2) re-RED.
//!
//! ## env hygiene
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global, read per frame at the
//! paint call site, and DEFAULTS ON. Both arms read full-frame fills, so we pin it
//! OFF ("0") across each frame and hold a file-local `static Mutex` over the whole
//! set→paint→unset critical section (mirrors B6 /
//! `damage_engaged_removal_erases_vacated_region.rs`) so the test fns of this
//! binary never observe each other's env mutation mid-frame. Every body funnels
//! through ONE singleton worker thread for signal-runtime main-thread affinity.

#![deny(unsafe_code)]

// ── Shared singleton worker + env lock (the canonical on_main serializer) ────

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn partial_repaint_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Shared fixture imports ───────────────────────────────────────────────────

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    dynamic, suspend, Dynamic, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, SuspenseState, TaffyStyleContribution, Widget,
    WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Geometry + the four B6 colors (re-used VERBATIM so B17 proves byte-identity).
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// The rect the panel node (and thus its current child) occupies.
const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

// The EXACT four B6 colors (`phase1_dynamic_four_state_pixel.rs`).
const IDLE_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const LOADING_COLOR: Color = Color::rgba(0xE0, 0xA0, 0x10, 0xFF);
const READY_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);
const FAILED_COLOR: Color = Color::rgba(0xD0, 0x20, 0x20, 0xFF);

/// The theme background — OPAQUE + distinct from all four state colors so the
/// "dominant color == NEW state color" read is unambiguous (per B6).
const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

/// The four-flip color sequence (one DISTINCT opaque solid per epoch) — the four
/// B6 colors VERBATIM. Epoch is a deterministic build-time color selector — NOT
/// the change-guard key.
const B6_COLORS: [Color; 4] = [IDLE_COLOR, LOADING_COLOR, READY_COLOR, FAILED_COLOR];

/// A 5th distinct opaque solid the WRONG branch paints (a `loading` render at a
/// Ready epoch, or a `ready` render at a Loading epoch). Disjoint from all four
/// B6 colors + the theme background, so a wrong-branch mutant's pixel is
/// unambiguously NOT the expected B6 color.
const WRONG_COLOR: Color = Color::rgba(0x80, 0x10, 0xC0, 0xFF);

/// Resolved-ness ALTERNATES per flip so every flip crosses the `suspend` key edge
/// (Loading → Ready → Loading → Ready): epoch 0 = Loading, 1 = Ready, 2 = Loading,
/// 3 = Ready. A genuine `suspend` rebuild (TYPE swap + teardown) fires each flip.
fn epoch_is_ready(epoch: usize) -> bool {
    epoch % 2 == 1
}

/// The color the `loading` closure paints at `epoch`: the B6 color iff `epoch` is
/// a LOADING epoch (the branch `loading` is SUPPOSED to fire on), else the
/// distinct `WRONG_COLOR` (a `loading` render on a Ready epoch is the wrong
/// branch — caught by observable (1)).
fn loading_branch_color(epoch: usize) -> Color {
    if epoch_is_ready(epoch) {
        WRONG_COLOR
    } else {
        B6_COLORS[epoch]
    }
}

/// The color the `ready` closure paints at `epoch`: the B6 color iff `epoch` is a
/// READY epoch (the branch `ready` is SUPPOSED to fire on), else `WRONG_COLOR`.
fn ready_branch_color(epoch: usize) -> Color {
    if epoch_is_ready(epoch) {
        B6_COLORS[epoch]
    } else {
        WRONG_COLOR
    }
}

fn theme_with_solid_bg() -> ComputedStyle {
    // `background` rides the cascade unresolved and is crate-private, so the
    // root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(THEME_BG),
    )
}

// ══════════════════════════════════════════════════════════════════════
// A solid-color leaf. The painted COLOR is the observable; the leaf is re-minted
// on every swap (proven by the old-id-absence assertion (2)), so "the color is
// the NEW color" + "the old id is gone" together prove the subtree TYPE swapped
// (not an in-place repaint). One color-carrying type suffices — the color, not
// the Rust type, is what the pixel/recorder arm reads.
// ══════════════════════════════════════════════════════════════════════

struct ColorLeaf {
    color: Color,
}
impl Renderable for ColorLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for ColorLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColorLeaf"
    }
}

/// Build a solid-color leaf, boxed.
fn build_color_leaf(color: Color) -> Box<dyn Widget> {
    Box::new(ColorLeaf { color })
}

/// A `Box<dyn Widget>` host so a `Fn(&K) -> W` build closure can return a single
/// `W` that hosts a boxed leaf (the B6 `BoxedHost` pattern — needed because
/// `dynamic`/`suspend` build closures are mono-type and the four leaves differ).
struct BoxedHost {
    inner: std::cell::RefCell<Option<Box<dyn Widget>>>,
    child: std::cell::RefCell<Vec<WidgetId>>,
}
impl BoxedHost {
    fn new(inner: Box<dyn Widget>) -> Self {
        Self {
            inner: std::cell::RefCell::new(Some(inner)),
            child: std::cell::RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for BoxedHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoxedHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoxedHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

// ══════════════════════════════════════════════════════════════════════
// Root: places the single panel node at the explicit PANEL_RECT (B6 scaffold).
// ══════════════════════════════════════════════════════════════════════

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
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
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, PANEL_RECT))
                .collect(),
        ))
    }
}

// ══════════════════════════════════════════════════════════════════════
// Panel construction.
//
// SUSPEND panel: a `suspend(state, loading, ready)` keyed on resolved-ness. The
// `loading`/`ready` closures both pick the leaf for the CURRENT epoch (a captured
// `Rc<Cell<usize>>`); resolved-ness alternates per flip so every flip rebuilds.
//
// DYNAMIC reference: a `dynamic(epoch_signal, build)` keyed on the epoch
// directly — the B6-style hand-rolled primitive. Both render `B6_COLORS[e]`.
//
// `finalize(queue)` installs the node's trigger effect (the production app does
// this after mounting); both panels are top-level finalize-able nodes.
// ══════════════════════════════════════════════════════════════════════

/// Build a runtime hosting a SUSPEND panel keyed on resolved-ness, returning
/// `(runtime, suspend_node_id)`. `state` and `epoch` are the harness's drivers:
/// before each flip the harness bumps `epoch` then `state.set(Loading|Ready)`.
fn build_suspend_runtime(
    raw: u64,
    state: Signal<SuspenseState<u8>>,
    epoch: Rc<Cell<usize>>,
) -> (Runtime, WidgetId) {
    // The `loading`/`ready` closures read the (NON-reactive) epoch to pick the
    // color leaf for THIS build, via the BRANCH-AWARE color so a wrong-branch
    // render paints `WRONG_COLOR`. `state.get()` (in `suspend`'s own track/build)
    // is the only reactive read — so resolved-ness alone drives the rebuild.
    let epoch_l = Rc::clone(&epoch);
    let epoch_r = Rc::clone(&epoch);
    let node: Dynamic<bool> = suspend(
        state,
        move || BoxedHost::new(build_color_leaf(loading_branch_color(epoch_l.get()))),
        move |_v: &u8| BoxedHost::new(build_color_leaf(ready_branch_color(epoch_r.get()))),
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<bool>>()
            .expect("suspend returns Dynamic<bool>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// Build a runtime hosting the DYNAMIC reference panel keyed on the epoch
/// directly (the B6-style hand-rolled primitive), returning `(runtime, node_id)`.
fn build_dynamic_runtime(raw: u64, epoch_signal: Signal<usize>) -> (Runtime, WidgetId) {
    // The reference always paints the CORRECT B6 color for the epoch (the
    // primitive the sugar is matched against).
    let node: Dynamic<usize> = dynamic(epoch_signal, (), |e: &usize, _| {
        BoxedHost::new(build_color_leaf(B6_COLORS[*e]))
    });

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<usize>>()
            .expect("dynamic returns Dynamic<usize>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// The panel node's current child id (the `BoxedHost` host id). Works for either
/// `Dynamic<bool>` (suspend) or `Dynamic<usize>` (reference) — the child read is
/// off `children()`, key-type-agnostic via two downcast attempts.
fn panel_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    if let Some(n) = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<bool>>() {
        n.children(&mut kids);
    } else if let Some(n) = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<usize>>() {
        n.children(&mut kids);
    } else {
        return None;
    }
    kids.first().copied()
}

// ══════════════════════════════════════════════════════════════════════
// macOS PIXEL ARM — real-Skia persistent surface readback (mirrors B6).
// ══════════════════════════════════════════════════════════════════════
#[cfg(target_os = "macos")]
mod macos_pixel_arm {
    use super::*;

    const W: i32 = 200;
    const H: i32 = 200;
    const PANEL_PROBE: (u32, u32) = (90, 90);

    fn snapshot_and_keep(
        painter: openapp_paint::SkiaPainter<'static>,
    ) -> (Vec<u8>, openapp_paint::SkiaPainter<'static>) {
        let mut surface =
            openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
        let row_bytes = (W as usize) * 4;
        let mut rgba = vec![0u8; (H as usize) * row_bytes];
        let info = skia_safe::ImageInfo::new(
            (W, H),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
        assert!(ok, "read_pixels failed");
        let painter = openapp_paint::test_support::build_test_painter(surface);
        (rgba, painter)
    }

    fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
        let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    }

    fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
        a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
    }

    fn fresh_surface() -> Option<openapp_paint::SkiaPainter<'static>> {
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0x00, 0x00, 0x00));
        Some(openapp_paint::test_support::build_test_painter(surface))
    }

    fn pump_and_snapshot(
        rt: &mut Runtime,
        painter: &mut Option<openapp_paint::SkiaPainter<'static>>,
        n: usize,
    ) -> Vec<u8> {
        let mut frame = Vec::new();
        for _ in 0..n {
            let mut p = painter.take().expect("painter present");
            rt.tick(&[], VIEWPORT, &mut p);
            let (f, p2) = snapshot_and_keep(p);
            *painter = Some(p2);
            frame = f;
        }
        frame
    }

    #[test]
    #[allow(unsafe_code)]
    fn macos_suspend_reexpression_matches_dynamic_reference() {
        on_main(|| {
            let _env_guard = partial_repaint_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    // ── Two parallel panels driven through the identical color
                    //    sequence: the SUSPEND sugar + the DYNAMIC reference. ──
                    let epoch = Rc::new(Cell::new(0usize));
                    let state = Signal::new(SuspenseState::<u8>::Loading); // epoch 0 = Loading
                    let (mut s_rt, s_node) =
                        build_suspend_runtime(11, state.clone(), Rc::clone(&epoch));

                    let epoch_sig = Signal::new(0usize);
                    let (mut d_rt, d_node) = build_dynamic_runtime(12, epoch_sig.clone());

                    let mut s_painter = fresh_surface();
                    let mut d_painter = fresh_surface();

                    // Settle the initial (epoch 0 = IDLE_COLOR) build on both.
                    let s_f0 = pump_and_snapshot(&mut s_rt, &mut s_painter, 2);
                    let d_f0 = pump_and_snapshot(&mut d_rt, &mut d_painter, 2);
                    for (label, f0) in [("suspend", &s_f0), ("dynamic", &d_f0)] {
                        assert!(
                            rgb_within(
                                px(f0, PANEL_PROBE.0, PANEL_PROBE.1),
                                [IDLE_COLOR.r(), IDLE_COLOR.g(), IDLE_COLOR.b(), 0xFF],
                                6
                            ),
                            "B17 setup ({label}): epoch 0 must paint IDLE_COLOR; got {:?}",
                            px(f0, PANEL_PROBE.0, PANEL_PROBE.1)
                        );
                    }

                    // Flip through epochs 1, 2, 3 — each crosses the resolved-ness
                    // edge (suspend) / changes the epoch key (dynamic), forcing a
                    // genuine rebuild on BOTH. `next_epoch` is the loop's STATE
                    // (drives `epoch.set` / `state.set` / the color), not a bare
                    // array cursor — an `enumerate` rewrite would obscure that.
                    #[allow(clippy::needless_range_loop)]
                    for next_epoch in 1usize..=3 {
                        let s_old = panel_child_id(&s_rt, s_node)
                            .expect("suspend old child resident before flip");
                        let d_old = panel_child_id(&d_rt, d_node)
                            .expect("dynamic old child resident before flip");

                        // Drive the SUSPEND panel: bump epoch, then set the
                        // resolved-ness for this epoch (alternates per flip).
                        epoch.set(next_epoch);
                        if epoch_is_ready(next_epoch) {
                            state.set(SuspenseState::Ready(next_epoch as u8));
                        } else {
                            state.set(SuspenseState::Loading);
                        }
                        // Drive the DYNAMIC reference: set the epoch key.
                        epoch_sig.set(next_epoch);

                        let _ = pump_and_snapshot(&mut s_rt, &mut s_painter, 2);
                        s_rt.drain_drop_queue_for_test_support();
                        let s_frame = pump_and_snapshot(&mut s_rt, &mut s_painter, 2);

                        let _ = pump_and_snapshot(&mut d_rt, &mut d_painter, 2);
                        d_rt.drain_drop_queue_for_test_support();
                        let d_frame = pump_and_snapshot(&mut d_rt, &mut d_painter, 2);

                        let new_c = B6_COLORS[next_epoch];
                        let want = [new_c.r(), new_c.g(), new_c.b(), 0xFF];

                        // (1) NEW pixels — both panels show the NEW color.
                        let s_px = px(&s_frame, PANEL_PROBE.0, PANEL_PROBE.1);
                        let d_px = px(&d_frame, PANEL_PROBE.0, PANEL_PROBE.1);
                        assert!(
                            rgb_within(s_px, want, 6),
                            "B17 (1) epoch {next_epoch} (suspend): panel must paint the NEW \
                             color {want:?}; got {s_px:?}. (A 'never swap' suspend mutant fails \
                             here.)"
                        );
                        assert!(
                            rgb_within(d_px, want, 6),
                            "B17 (1) epoch {next_epoch} (dynamic ref): panel must paint {want:?}; \
                             got {d_px:?}."
                        );
                        // (3) EQUIVALENCE — the sugar and the primitive paint the
                        //     SAME color (byte-identical rendered result).
                        assert!(
                            rgb_within(s_px, d_px, 0),
                            "B17 (3) epoch {next_epoch}: the suspend sugar ({s_px:?}) and the \
                             dynamic primitive ({d_px:?}) must paint the IDENTICAL color (a \
                             mis-mapped suspend branch diverges here)."
                        );

                        // (2) OLD-widget ABSENCE — both panels' old child gone.
                        assert!(
                            s_rt.arena().get(s_old).is_none(),
                            "B17 (2) epoch {next_epoch} (suspend): old child {s_old:?} must be \
                             GONE from the arena (a 'never tear down old' mutant fails here)."
                        );
                        assert!(
                            s_rt.bounds_for_test_support().get(s_old).is_none(),
                            "B17 (2) epoch {next_epoch} (suspend): old child {s_old:?} must be \
                             GONE from bounds (no ghost geometry)."
                        );
                        assert!(
                            d_rt.arena().get(d_old).is_none(),
                            "B17 (2) epoch {next_epoch} (dynamic ref): old child {d_old:?} must \
                             be GONE from the arena."
                        );
                        assert!(
                            d_rt.bounds_for_test_support().get(d_old).is_none(),
                            "B17 (2) epoch {next_epoch} (dynamic ref): old child {d_old:?} must \
                             be GONE from bounds."
                        );
                    }

                    // ── Negative control: an EQUAL-resolved-ness re-write
                    //    (Ready(3) → Ready(99), epoch unchanged) must leave the
                    //    suspend panel's color AND child id UNCHANGED — proving
                    //    suspend keys on the resolved-`bool`, NOT the payload. ───
                    let child_before = panel_child_id(&s_rt, s_node).expect("child resident");
                    // epoch stays 3 (READY → FAILED_COLOR via B6_COLORS[3]).
                    state.set(SuspenseState::Ready(99));
                    let s_frame = pump_and_snapshot(&mut s_rt, &mut s_painter, 2);
                    let want = {
                        let c = B6_COLORS[3];
                        [c.r(), c.g(), c.b(), 0xFF]
                    };
                    assert!(
                        rgb_within(px(&s_frame, PANEL_PROBE.0, PANEL_PROBE.1), want, 6),
                        "B17 control: an equal-resolved-ness re-write must KEEP the color; \
                         got {:?}",
                        px(&s_frame, PANEL_PROBE.0, PANEL_PROBE.1)
                    );
                    assert_eq!(
                        panel_child_id(&s_rt, s_node),
                        Some(child_before),
                        "B17 control: an equal-resolved-ness re-write must leave the child id \
                         STABLE (a 'key on the payload' mutant churns it)."
                    );
                });
            }));

            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }
            if let Err(p) = result {
                std::panic::resume_unwind(p);
            }
        });
    }
}

// ══════════════════════════════════════════════════════════════════════
// CROSS-PLATFORM RECORDING ARM — ColorRecorder Painter (runs everywhere).
// ══════════════════════════════════════════════════════════════════════
//
// The shared `MockPainter` no-ops `fill_rect`, so it cannot witness which color
// the swapped-in leaf paints. A file-local `ColorRecorder` captures every solid
// fill color — the panel region's fill is the NEW state's color (B6 pattern).
mod xplat_recording_arm {
    use super::*;
    use openapp_paint::{Image, Painter, Paragraph, Path, Shadow};

    struct ColorRecorder {
        fills: Vec<Color>,
    }
    impl ColorRecorder {
        fn new() -> Self {
            Self { fills: Vec::new() }
        }
    }
    impl openapp_paint::PainterSealForTest for ColorRecorder {}
    impl Painter for ColorRecorder {
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn translate(&mut self, _: f32, _: f32) {}
        fn scale(&mut self, _: f32, _: f32) {}
        fn rotate(&mut self, _: f32) {}
        fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
        fn clip_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
        ) {
        }
        fn fill_rect(
            &mut self,
            _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            paint: &Paint,
        ) {
            if let Paint::Solid(c) = paint {
                self.fills.push(*c);
            }
        }
        fn fill_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn stroke_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn stroke_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn fill_path(&mut self, _: &Path, _: &Paint) {}
        fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
        fn fill_circle(
            &mut self,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn draw_paragraph(
            &mut self,
            _: &dyn Paragraph,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) {
        }
        fn draw_image(
            &mut self,
            _: &Image,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
        fn clear_active_clip(&mut self, _color: Color) {}
        fn clip_to_damage_rects(&mut self, _rects: &[Rect]) {}
    }

    /// Pump `n` frames through a FRESH recorder each time; return the LAST frame's
    /// captured fills.
    fn pump_capture(rt: &mut Runtime, n: usize) -> Vec<Color> {
        let mut last = Vec::new();
        for _ in 0..n {
            let mut rec = ColorRecorder::new();
            rt.tick(&[], VIEWPORT, &mut rec);
            last = rec.fills;
        }
        last
    }

    fn fills_contain(fills: &[Color], color: Color) -> bool {
        fills.contains(&color)
    }

    #[test]
    #[allow(unsafe_code)]
    fn xplat_suspend_reexpression_matches_dynamic_reference() {
        on_main(|| {
            let _env_guard = partial_repaint_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let epoch = Rc::new(Cell::new(0usize));
                    let state = Signal::new(SuspenseState::<u8>::Loading);
                    let (mut s_rt, s_node) =
                        build_suspend_runtime(21, state.clone(), Rc::clone(&epoch));

                    let epoch_sig = Signal::new(0usize);
                    let (mut d_rt, d_node) = build_dynamic_runtime(22, epoch_sig.clone());

                    // Settle the initial (epoch 0 = IDLE) build on both.
                    let s_f0 = pump_capture(&mut s_rt, 2);
                    let d_f0 = pump_capture(&mut d_rt, 2);
                    assert!(
                        fills_contain(&s_f0, IDLE_COLOR),
                        "B17 setup (suspend): epoch 0 must fill IDLE_COLOR; fills={s_f0:?}"
                    );
                    assert!(
                        fills_contain(&d_f0, IDLE_COLOR),
                        "B17 setup (dynamic ref): epoch 0 must fill IDLE_COLOR; fills={d_f0:?}"
                    );

                    // `next_epoch` is the loop's STATE (drives the signals + color),
                    // not a bare array cursor — see the macOS arm's note.
                    #[allow(clippy::needless_range_loop)]
                    for next_epoch in 1usize..=3 {
                        let s_old = panel_child_id(&s_rt, s_node)
                            .expect("suspend old child resident before flip");
                        let d_old = panel_child_id(&d_rt, d_node)
                            .expect("dynamic old child resident before flip");

                        epoch.set(next_epoch);
                        if epoch_is_ready(next_epoch) {
                            state.set(SuspenseState::Ready(next_epoch as u8));
                        } else {
                            state.set(SuspenseState::Loading);
                        }
                        epoch_sig.set(next_epoch);

                        let _ = pump_capture(&mut s_rt, 2);
                        s_rt.drain_drop_queue_for_test_support();
                        let s_fills = pump_capture(&mut s_rt, 2);

                        let _ = pump_capture(&mut d_rt, 2);
                        d_rt.drain_drop_queue_for_test_support();
                        let d_fills = pump_capture(&mut d_rt, 2);

                        let new_c = B6_COLORS[next_epoch];
                        let old_c = B6_COLORS[next_epoch - 1];

                        // (1) NEW pixels — the NEW color filled, the OLD not (no
                        //     ghost double-paint) — on BOTH panels.
                        assert!(
                            fills_contain(&s_fills, new_c),
                            "B17 (1) epoch {next_epoch} (suspend): NEW color {new_c:?} must be \
                             filled; fills={s_fills:?}. (A 'never swap' mutant fails here.)"
                        );
                        assert!(
                            !fills_contain(&s_fills, old_c),
                            "B17 (1) epoch {next_epoch} (suspend): OLD color {old_c:?} must NOT \
                             still be filled (no ghost); fills={s_fills:?}"
                        );
                        assert!(
                            fills_contain(&d_fills, new_c),
                            "B17 (1) epoch {next_epoch} (dynamic ref): NEW color {new_c:?} must \
                             be filled; fills={d_fills:?}"
                        );
                        assert!(
                            !fills_contain(&d_fills, old_c),
                            "B17 (1) epoch {next_epoch} (dynamic ref): OLD color {old_c:?} must \
                             NOT still be filled; fills={d_fills:?}"
                        );
                        // WRONG-branch guard: the suspend panel must NOT fill the
                        // WRONG_COLOR (which the OTHER branch would paint at this
                        // epoch) — proving `suspend` fired the resolved-ness-
                        // correct branch. A "always render `loading`" mutant paints
                        // WRONG_COLOR at a Ready epoch and fails here.
                        assert!(
                            !fills_contain(&s_fills, WRONG_COLOR),
                            "B17 (1) epoch {next_epoch} (suspend): the WRONG-branch marker \
                             {WRONG_COLOR:?} must NOT be filled — `suspend` must fire the \
                             resolved-ness-correct branch; fills={s_fills:?}"
                        );

                        // (3) EQUIVALENCE — both panels fill the SAME NEW color.
                        assert!(
                            fills_contain(&s_fills, new_c) && fills_contain(&d_fills, new_c),
                            "B17 (3) epoch {next_epoch}: the suspend sugar and the dynamic \
                             primitive must both fill the NEW color {new_c:?} (a mis-mapped \
                             suspend branch diverges)."
                        );

                        // (2) OLD-widget ABSENCE — both panels' old child gone.
                        assert!(
                            s_rt.arena().get(s_old).is_none(),
                            "B17 (2) epoch {next_epoch} (suspend): old child {s_old:?} must be \
                             GONE from the arena (a 'never tear down old' mutant fails here)."
                        );
                        assert!(
                            s_rt.bounds_for_test_support().get(s_old).is_none(),
                            "B17 (2) epoch {next_epoch} (suspend): old child {s_old:?} must be \
                             GONE from bounds."
                        );
                        assert!(
                            d_rt.arena().get(d_old).is_none(),
                            "B17 (2) epoch {next_epoch} (dynamic ref): old child {d_old:?} must \
                             be GONE from the arena."
                        );
                        assert!(
                            d_rt.bounds_for_test_support().get(d_old).is_none(),
                            "B17 (2) epoch {next_epoch} (dynamic ref): old child {d_old:?} must \
                             be GONE from bounds."
                        );
                    }

                    // Negative control: equal-resolved-ness re-write keeps color +
                    // id (proves resolved-`bool` key, not payload).
                    let child_before = panel_child_id(&s_rt, s_node).expect("child resident");
                    state.set(SuspenseState::Ready(99)); // epoch stays 3
                    let s_fills = pump_capture(&mut s_rt, 2);
                    assert!(
                        fills_contain(&s_fills, B6_COLORS[3]),
                        "B17 control: an equal-resolved-ness re-write must KEEP the color; \
                         fills={s_fills:?}"
                    );
                    assert_eq!(
                        panel_child_id(&s_rt, s_node),
                        Some(child_before),
                        "B17 control: an equal-resolved-ness re-write must leave the child id \
                         STABLE (a 'key on the payload' mutant churns it)."
                    );
                });
            }));

            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }
            if let Err(p) = result {
                std::panic::resume_unwind(p);
            }
        });
    }
}
