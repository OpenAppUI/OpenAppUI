//! **GAPS G10 regression — `ListView`/`VirtualList` render a COMPOSITE
//! `item_template` (a `row()`/`column()`/`stack()` row), not only a leaf.**
//!
//! # The bug this pins (RED before the fix)
//!
//! `VirtualList::paint` builds each visible row's `item_template` widget
//! transiently and paints it via a bare `row_widget.paint(ctx, row_rect)` —
//! the row is NEVER registered into the arena, so the runtime's
//! `paint_subtree` recursion never walks its children. `Row::paint` /
//! `Column::paint` / `Stack::paint` were no-ops (they rely on that arena
//! recursion), so a COMPOSITE template — the SPEC'd primary shape,
//! `row().child(spacer()).child(container()...)` (`docs/MODEL_VIEW.md` §10) —
//! painted NOTHING. A leaf template (or a bare `container().child(text)`,
//! which self-paints its single inline child) happened to work, which
//! misdirected the original bisection toward the tab-panel / sidebar parent
//! chain. The real cause is the transient composite paint, so it reproduces
//! in a PLAIN column too (WITNESS A) — the parent chain is irrelevant.
//!
//! # The fix
//!
//! `Row`/`Column`/`Stack::paint`, when they hold inline (never-registered)
//! children (`child_ids` empty, `children` non-empty), now lay their inline
//! children out with an ephemeral flex solve
//! (`flex_helper::paint_inline_children_flex` → `LayoutCtx::with_detached`)
//! and paint each at its solved rect — the same self-paint contract
//! `Container::paint` already honored for its single inline child.
//!
//! # AP#18 revert-replay
//!
//! Revert the detached-paint arm in `Row::paint` (restore the bare
//! `let _ = (ctx, bounds);` no-op) and WITNESS A/B go back to ZERO row ink →
//! re-RED. The pixel backstop (a `BUBBLE_FILL` fill inside the list bounds)
//! is the band-aid-immune observable.

#![forbid(unsafe_code)]
use openapp_widgets::Styled;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_geo::{Insets, Size, WidgetId};
use openapp_model::{ListModel, VecModel};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widget::{Renderable, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    column, container, list_view, row, sidebar, spacer, tab_panel, text, Dimension,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A distinctive bubble-fill color so the pixel scan is unambiguous.
const BUBBLE_FILL: Color = Color::from_rgba_u32(0x00_7A_FF_FF);
const ROW_H: f32 = 44.0;
const N_ROWS: usize = 6;

const WINDOW: Size = Size {
    width: 640.0,
    height: 520.0,
};

fn model() -> VecModel<String> {
    (0..N_ROWS)
        .map(|i| format!("message {i}"))
        .collect::<Vec<_>>()
        .into()
}

/// The CoWriter chat `bubble`: an iOS-style right-aligned rounded card —
/// a COMPOSITE `row().child(spacer()).child(container().child(text))`.
fn bubble(s: &str) -> impl Widget + use<> {
    let card = container()
        .background(Paint::Solid(BUBBLE_FILL))
        .corner_radius(12.0)
        .padding(Insets {
            top: 6.0,
            right: 10.0,
            bottom: 6.0,
            left: 10.0,
        })
        .max_width(220.0)
        .body(
            text(s.to_owned())
                .font_size(13.0)
                .color(Color::from_rgba_u32(0xFF_FF_FF_FF)),
        );
    row()
        .gap(0.0)
        .width(Dimension::Percent(1.0))
        .child(spacer())
        .child(card)
}

fn mount(root: impl FnOnce() -> Box<dyn Widget>) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(|| WidgetApp::root(root()));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 40;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root_id = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (harness, root_id)
}

/// Count physical pixels matching `BUBBLE_FILL` (within a small tolerance for
/// AA fringes / the rounded-corner blend) anywhere in the window.
fn bubble_pixels(harness: &mut HeadlessHarness<WidgetApp>) -> u32 {
    let (pw, ph) = harness.physical_size();
    let mut found = 0u32;
    for py in 0..ph {
        for px in 0..pw {
            let p = harness.pixel_at(px, py);
            if p[0].abs_diff(BUBBLE_FILL.r()) <= 10
                && p[1].abs_diff(BUBBLE_FILL.g()) <= 10
                && p[2].abs_diff(BUBBLE_FILL.b()) <= 10
            {
                found += 1;
            }
        }
    }
    found
}

/// The committed bounds of the sole `ListView` node (sanity: the fix is NOT
/// about the leaf's layout — its bounds were always correct).
fn list_view_bounds(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(w) = rt.arena().get(id) {
            if w.type_name() == "ListView" {
                return bounds.get(&id).copied().expect("ListView bounds present");
            }
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
    }
    panic!("no ListView node reachable from root");
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS A — composite template in a PLAIN column (parent chain irrelevant).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn g10_a_composite_item_template_paints_in_plain_column() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let (mut h, root_id) = mount(|| {
            let root = column().child(
                list_view(model(), |s: &String, _| bubble(s))
                    .row_height(ROW_H)
                    .width(Dimension::Px(360.0))
                    .height(Dimension::Px(400.0)),
            );
            Box::new(root)
        });

        let lv = list_view_bounds(&h, root_id);
        assert!(
            lv.size.width > 1.0 && lv.size.height > 1.0,
            "ListView must have a positive committed rect, got {:?}",
            lv.size
        );

        let ink = bubble_pixels(&mut h);
        assert!(
            ink > 500,
            "G10-A: a COMPOSITE `row().child(spacer()).child(container(..))` item_template must \
             render its bubbles — expected many `BUBBLE_FILL` pixels, got {ink}. RED before the \
             fix (Row::paint was a no-op for transient inline children) = 0. This is a PLAIN \
             column, so the tab-panel/sidebar chain is NOT the cause."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS B — the exact reported G10 scenario: composite template as the
// active Chat tab of a `tab_panel` inside the umbrella `sidebar()` rail.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn g10_b_composite_item_template_paints_in_tab_panel_in_sidebar() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let tab = Signal::new(1u8); // Chat tab (the list_view) active.
        let (mut h, root_id) = mount(move || {
            let chat = column()
                .width(Dimension::Percent(1.0))
                .child(list_view(model(), |s: &String, _| bubble(s)).row_height(ROW_H));
            let panel = tab_panel(tab)
                .tab(0u8, "Pages", column().child(text("pages")))
                .tab(1u8, "Chat", chat);
            let root = sidebar(panel)
                .resizable_width(Signal::new(260.0))
                .resizable(true);
            Box::new(root)
        });

        let _ = list_view_bounds(&h, root_id); // reachable → active tab walked

        let ink = bubble_pixels(&mut h);
        assert!(
            ink > 500,
            "G10-B: the reported scenario — `list_view(model, bubble)` in a tab_panel Chat tab \
             inside `sidebar(..)` — must render bubbles, got {ink} `BUBBLE_FILL` pixels (RED \
             before the fix = 0)."
        );
    });
}

// A leaf row that fills its bounds — used for the row-count spy (C) where the
// observable is the number of `item_template` invocations, not pixels.
struct LeafRow;
impl Renderable for LeafRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(BUBBLE_FILL));
    }
}
impl Widget for LeafRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS C — the secondary ergonomics fix: `Rc<VecModel>` is a `ListModel`,
// so a retained handle survives the move into `list_view(model, ..)` and can
// push rows through the SHARED underlying `VecModel`, growing the painted
// window off `model.len()`.
//
// RE-POINTED for model-owned publication (docs/model-publication-plan.md,
// "Scope and removals" → "VirtualList/ListView and TableView: remove model
// subscription/wakeup adapters"). Before that wave the view installed a
// `ListChange` subscription via a `register_children` mount hook, so this
// witness manually called `register_children` and observed `has_pending()`
// flip on a bare push. The plan DELIBERATELY removed that adapter: the model
// now owns reactive publication through `ModelReactivity`, and the composed
// `VirtualList` tracks it through its ordinary `ListModel` reads at
// prepare/paint (under the runtime's widget-tracking scope). This witness
// therefore (1) migrates to the sanctioned detached-geometry preparation so
// the visible window builds (b46801d00 moved the item_template build into
// `prepare_geometry`), and (2) proves the reactive contract through a retained
// `derived` over the SHARED handle — the SAME publication channel a mounted
// view's tracked reads subscribe to: the retained-handle push publishes it, so
// `has_pending()` flips true SYNCHRONOUSLY (the change marks its readers
// paint-dirty) and the derived recomputes to the grown length once settled.
// The next prepared frame rebuilds the window off the shared `model.len()`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn g10_c_rc_vecmodel_shared_handle_grows_the_painted_window() {
    // Card `w6-05b2-i` re-point. A row is a MOUNTED node now: a detached list
    // mounts
    // none, and the template runs once per row mint. The list mounted in
    // the production runtime; `rows_initial` is the mint count, the pushes
    // re-mint the band once (`minted_by_push`), and `rows_after_push`
    // counts the live row nodes under the list.
    let (rows_initial, had_pending_after_push, published_len, minted_by_push, rows_after_push) =
        on_main(|| {
            // ONE shared model: a clone is moved into the view, a clone is
            // retained as the mutation handle. Both point at the SAME VecModel
            // + the SAME model-owned publication channel (the `ListModel for
            // Rc<M>` blanket impl delegates every method — and `reactivity()` —
            // to the inner model).
            let shared: Rc<VecModel<String>> = Rc::new(
                (0..3)
                    .map(|i| format!("message {i}"))
                    .collect::<Vec<_>>()
                    .into(),
            );
            let handle = Rc::clone(&shared);

            let per_frame = Rc::new(AtomicUsize::new(0));
            let pf = Rc::clone(&per_frame);
            let (mut harness, root) = mount(move || {
                Box::new(
                    list_view(shared, move |_s: &String, _| {
                        pf.fetch_add(1, Ordering::SeqCst);
                        LeafRow
                    })
                    .row_height(ROW_H),
                )
            });
            let rows_initial = per_frame.load(Ordering::SeqCst);

            // A retained `derived` over the SHARED handle stands in for any
            // tracked reader: reading `handle.len()` subscribes the model's
            // publication channel.
            let observed_len = derived({
                let h = Rc::clone(&handle);
                move || h.len()
            });
            assert_eq!(
                observed_len.get(),
                3,
                "G10-C: the derived observes the shared model's initial length (3)"
            );
            SignalRuntime::flush();

            // Push 2 rows through the RETAINED handle — `handle.push(..)`
            // auto-derefs to `VecModel::push`, mutating the SHARED model and
            // publishing its `ModelReactivity` channel.
            handle.push("message 3".to_string());
            handle.push("message 4".to_string());
            let had_pending_after_push = SignalRuntime::has_pending();
            SignalRuntime::settle_derived();
            let published_len = observed_len.get();

            // The mounted view re-reads the shared `model.len()` and mints the
            // grown window's two new rows.
            per_frame.store(0, Ordering::SeqCst);
            for _ in 0..2 {
                let _ = harness.now();
                let _ = harness.tick();
            }
            let minted_by_push = per_frame.load(Ordering::SeqCst);
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let rows_after_push = rt
                .descendants(root)
                .into_iter()
                .filter(|id| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name().ends_with("LeafRow"))
                })
                .count();

            (
                rows_initial,
                had_pending_after_push,
                published_len,
                minted_by_push,
                rows_after_push,
            )
        });
    // A push publishes the model's content revision, so the band (all five
    // rows, every one in view) is minted again ONCE — O(band), never per
    // frame (w6-05b2-i's content-revision rule).
    assert_eq!(
        minted_by_push, rows_after_push,
        "G10-C: a push re-mints the band once (one mint per live row); got \
         {minted_by_push} mints for {rows_after_push} rows."
    );

    assert_eq!(
        rows_initial, 3,
        "G10-C: the initial prepared frame over the 3-row `Rc<VecModel>` must build 3 rows, got \
         {rows_initial} — proves `Rc<VecModel>` is accepted as `M: ListModel` by the view."
    );
    assert!(
        had_pending_after_push,
        "G10-C: pushing through the retained `Rc<VecModel>` handle must publish the model's \
         ModelReactivity channel synchronously (shared publication) → `has_pending()` true. If \
         false, the `ListModel for Rc<M>` `reactivity()` delegation broke \
         (docs/model-publication-plan.md)."
    );
    assert_eq!(
        published_len, 5,
        "G10-C: after 2 pushes through the retained handle, a tracked reader of the SHARED model \
         must observe length 5 once settled, got {published_len} — proves the mutation is \
         delivered through the shared model-owned publication channel the view reads."
    );
    assert_eq!(
        rows_after_push, 5,
        "G10-C: after 2 pushes through the retained handle, the list must hold 5 \
         row nodes off the shared `model.len()`, got {rows_after_push}. Equal to 3 ⇒ the retained \
         handle is NOT the same model the view reads (the Rc-share broke); this is the \
         boilerplate `Rc<VecModel>` newtype the blanket impl removes."
    );
}
