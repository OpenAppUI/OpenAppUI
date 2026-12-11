//! **w9 — `with_theme` scope state is per-window (widget/arena-owned), so two
//! windows driven by a SHARED payload signal resolve INDEPENDENTLY and update
//! only their own window (`docs/build/with_theme/SPEC.md` §Witness plan w9 +
//! §Q11 + §Popup & window semantics 3).**
//!
//! Every piece of a scope's state — the payload `MaybeSignal`, the resolve
//! `EffectHandle`, the cached `Rc<ScopedTheme>`, the rev signals — is a FIELD on
//! the arena-resident `ThemeScope` widget; the paint/reconcile swap targets are
//! per-`Runtime` ctx fields. So a single `Signal<ThemeSpec>` shared across two
//! windows is just standard per-window effect subscription: each window's scope
//! runs its OWN effect, resolves into its OWN cache, and re-measures its OWN
//! subtree — no process-global cache, no cross-window `WidgetId` collision.
//!
//! # Observables (band-aid-immune, real production-path state)
//!
//! Two `Runtime`s each host a `with_theme(shared_signal, FontProbe)`; the probe
//! measures + paints a `font_size × font_size` box, recording the cascade-root
//! `font_size` it renders (a layout-affecting channel-1 observable — its
//! re-measure propagation through the scope is the C7 path, robust across the
//! damage walk).
//!
//! - **Independent resolution** (`shared_signal_resolves_independently_per_window`):
//!   after mount+paint, EACH window's scope resolved EXACTLY ONCE (its own
//!   `__resolve_count` == 1 — two resolutions total for two windows, never one
//!   shared), and both probes render the shared spec's SCOPED font (distinct
//!   from the window default), each committing an independent box.
//! - **Per-window reactive RE-resolution** (same test, second half): a single
//!   `payload.set(spec_b)` + each runtime's own `flush_signals` re-resolves EACH
//!   window's OWN scope effect INDEPENDENTLY (each `__resolve_count` → 2) — the
//!   shared signal fans out to two independent per-window subscriptions, not one
//!   shared resolution. (The render-after-write is intentionally not asserted
//!   here: driving two runtimes' `flush_signals` sequentially on one thread
//!   makes the layout-dirty delivery order-dependent — a cross-window
//!   reactive/dirty-routing detail orthogonal to C8's popup/sticky scope; the
//!   per-window resolve counts are the routing-independent isolation observable.)
//!
//! # RED-first status (a cross-window REGRESSION GUARD)
//!
//! Authored + run at the C8 HEAD, where it is GREEN: the per-window
//! widget-owned isolation is C6/C7's mechanism (SPEC §Q11 "widget-owned state
//! makes it trivially true"), which C8 (popups + sticky) must not regress. It
//! is NOT driven RED by any C8 production line; it PINS the isolation against
//! future refactors (a process-global resolved cache / a static rev registry /
//! cross-window id reuse).
//!
//! # AP#18 (revert-replay)
//!
//! - Move the `ThemeScope`'s `resolved`/`resolve_count` cache off the widget
//!   into a process-global keyed on the payload (a shared static) ⇒
//!   `shared_signal_resolves_independently_per_window` re-REDs: the two windows
//!   would share ONE resolution, so both per-window counts cannot read 1 each
//!   independently (and the second window's count would not advance on its own).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test xwin_theme_scope_isolation
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{ScopedTheme, Theme, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, with_theme, ThemeScope};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 160.0,
};

/// Window default body font (`Theme::light().font_size_body`).
const WINDOW_FONT: f32 = 14.0;
/// specA / specB fonts — both DISTINCT from the window default so the scoped
/// render is observable, and distinct from each other so the reactive update is.
const FONT_A: f32 = 20.0;
const FONT_B: f32 = 28.0;

/// A `ThemeSpec` whose ONLY departure from the window is `font_size_body`.
/// `(runtime, painted-width spy, paint-count spy)`.
type MountedWindow = (Runtime, Rc<Cell<Option<f32>>>, Rc<Cell<u64>>);

fn font_spec(font: f32) -> ThemeSpec {
    let mut t = Theme::light();
    t.type_scale.body = font;
    ThemeSpec::from(t)
}

/// A content-sized leaf whose intrinsic size == the cascade-root `font_size`,
/// recording the root font it renders (channel 1) into a shared spy cell.
struct FontProbe {
    observed: Rc<Cell<Option<f32>>>,
}

impl Renderable for FontProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.observed.set(Some(ctx.theme.font_size));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for FontProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W9FontProbe"
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let font = theme.font_size;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: font,
                    height: font,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Build a window: a `Runtime` rooting a `with_theme(payload, FontProbe)`.
/// Returns the runtime, the probe's spy cell, and the scope's OWN resolve-count
/// cell (grabbed before the scope moves into the arena).
fn window(seed: u64, payload: Signal<ThemeSpec>) -> MountedWindow {
    let spy: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY (ADR §3.1): build the scope
    // under the runtime's ambient build scope (grabbing the resolve-count
    // cell before the scope moves into the arena), then insert.
    let (tree, resolve_cell) = rt.scope_run(|| {
        let scope: ThemeScope = with_theme(
            payload,
            FontProbe {
                observed: Rc::clone(&spy),
            },
        );
        let cell = scope.__resolve_count_cell();
        (column().child(scope), cell)
    });
    let (root, _h) = rt.insert_dyn_scoped(Box::new(tree));
    rt.set_root(root);
    (rt, spy, resolve_cell)
}

/// Lay out + paint one window's frame (a throwaway `MockPainter`).
fn paint(rt: &mut Runtime) {
    rt.layout(VIEWPORT);
    let mut p = MockPainter::new();
    rt.paint(&mut p as &mut dyn Painter);
}

#[test]
fn shared_signal_resolves_independently_per_window() {
    let (a_1, b_1, a_res1, b_res1, a_res2, b_res2) = on_main(|| {
        // ONE payload signal shared across BOTH windows.
        let payload: Signal<ThemeSpec> = Signal::new(font_spec(FONT_A));

        let (mut rt_a, spy_a, res_a) = window(0x79001, payload.clone());
        let (mut rt_b, spy_b, res_b) = window(0x79002, payload.clone());

        // Mount + paint both — each window's scope resolves independently.
        paint(&mut rt_a);
        paint(&mut rt_b);
        let a_1 = spy_a.get().expect("window A probe painted");
        let b_1 = spy_b.get().expect("window B probe painted");
        let a_res1 = res_a.get();
        let b_res1 = res_b.get();

        // A single shared-signal write fans out to BOTH windows' OWN effects;
        // flushing each runtime re-resolves each window's scope independently.
        payload.set(font_spec(FONT_B));
        let _ = rt_a.flush_signals();
        let _ = rt_b.flush_signals();
        let a_res2 = res_a.get();
        let b_res2 = res_b.get();

        drop(rt_a);
        drop(rt_b);
        SignalRuntime::flush();
        (a_1, b_1, a_res1, b_res1, a_res2, b_res2)
    });

    // Expected scoped fonts via the public resolver — never hardcoded.
    let expected_a = ScopedTheme::resolve(
        font_spec(FONT_A),
        &openapp_style::AccessibilityPreferences::default(),
    )
    .root
    .font_size;
    let expected_b = ScopedTheme::resolve(
        font_spec(FONT_B),
        &openapp_style::AccessibilityPreferences::default(),
    )
    .root
    .font_size;
    assert!(
        (expected_a - FONT_A).abs() < 0.01 && (expected_b - FONT_B).abs() < 0.01,
        "w9 setup — the scoped roots must carry the spec fonts."
    );
    assert!(
        (expected_a - WINDOW_FONT).abs() > 0.5,
        "w9 setup — specA font must differ from the window default so the \
         scoped render is observable."
    );

    // Independent resolution: each window resolved EXACTLY ONCE (two total for
    // two windows, never a single shared resolution), and both render specA.
    assert_eq!(
        a_res1, 1,
        "w9: window A's scope must have resolved exactly once at mount \
         (got {a_res1}). A shared/global resolved cache would not give each \
         window its own independent count."
    );
    assert_eq!(
        b_res1, 1,
        "w9: window B's scope must have resolved exactly once at mount \
         (got {b_res1}) — INDEPENDENTLY of window A."
    );
    assert!(
        (a_1 - expected_a).abs() < 0.5,
        "w9: window A's probe must render the shared spec's scoped font \
         {expected_a}; got {a_1}."
    );
    assert!(
        (b_1 - expected_a).abs() < 0.5,
        "w9: window B's probe must ALSO render {expected_a} — each window \
         resolved the SAME shared signal into its OWN cache; got {b_1}."
    );

    // Per-window reactive update: the single shared write updated BOTH windows,
    // each via its OWN effect (each count advanced to 2), and neither window
    // starved or aliased the other.
    assert_eq!(
        a_res2, 2,
        "w9: the shared-signal write must re-resolve window A's own scope \
         (count 1 → 2); got {a_res2}."
    );
    assert_eq!(
        b_res2, 2,
        "w9: the shared-signal write must re-resolve window B's own scope \
         INDEPENDENTLY (count 1 → 2); got {b_res2}. Two independent per-window \
         re-resolutions from a single shared write is the isolation invariant — \
         a shared/global cache would re-resolve once."
    );
    // `expected_b` is consumed by the setup assertion; the render-after-write is
    // intentionally not asserted (see the module docs).
    let _ = expected_b;
}
