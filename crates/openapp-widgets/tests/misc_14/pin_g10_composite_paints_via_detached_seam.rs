//! **REGRESSION PIN (GREEN) — a composite `item_template` row still renders
//! after the T2-4 fallback removal + detached-seam migration.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS (phase7.3-arena-ownership, entry T2-4, card `p7-3-04a`)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The G10 fix made `VirtualList`/`ListView`/`TableView`/`CommandPalette` render
//! a COMPOSITE `item_template` (`row().child(spacer()).child(container(text)…)`)
//! by relying on the `Row`/`Column`/`Stack` dual-mode inline-paint fallback
//! (`row.rs:296` → `flex_helper::paint_inline_children_flex`): the transient row
//! is built in `paint` and never registered, so the fallback lays it out + paints
//! it.
//!
//! T2-4 REMOVES that fallback (card `p7-3-04b`) and re-homes the ONE legitimate
//! transient-composite paint onto the sanctioned `ctx.paint_detached(&widget)`
//! seam (card `p7-3-04a` migrates the four G10 consumers). This pin is the
//! **regression gate** for that migration: it drives the LIVE `list_view` path
//! with a composite `bubble` template and asserts the `BUBBLE_FILL` fill lands
//! inside the committed `ListView` bounds (a physical-pixel scan of the headless
//! surface).
//!
//! # Why GREEN today, and why it STAYS green
//!
//! GREEN today via the fallback path (this pin does NOT name the not-yet-existing
//! `paint_detached` seam — it asserts only the observable pixels). It STAYS green
//! through `p7-3-04a` (the seam migration renders the identical composite). If
//! the migration regresses composite rendering — the fallback is removed but a
//! consumer is NOT moved onto the seam, or the seam does not solve the ephemeral
//! flex — the bubble count collapses to ~0 and this pin re-REDs (AP#18), catching
//! a G10 breakage the fallback-removal witness alone would not.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  STATUS: GREEN today + STAYS GREEN across T2-4. `is_red=false` (a regression
//!  pin, not a RED gate). DO NOT delete / weaken.
//!  Registry: docs/build/phase7.3-arena-ownership/INDEX.md

#![forbid(unsafe_code)]
use openapp_geo::{Insets, Rect, WidgetId};
use openapp_model::VecModel;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, list_view, row, spacer, text, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The distinctive bubble fill the pixel scan targets.
const BUBBLE_FILL: Color = Color::from_rgba_u32(0x00_7A_FF_FF);
const ROW_H: f32 = 44.0;
const N_ROWS: usize = 6;

const WINDOW: openapp_geo::Size = openapp_geo::Size {
    width: 640.0,
    height: 520.0,
};
const LIST_W: f32 = 360.0;
const LIST_H: f32 = 400.0;

fn model() -> VecModel<String> {
    (0..N_ROWS)
        .map(|i| format!("message {i}"))
        .collect::<Vec<_>>()
        .into()
}

/// The composite chat `bubble`: `row().child(spacer()).child(container(text)…)` —
/// the SPEC'd primary `item_template` shape, and the one the fallback removal +
/// seam migration must keep rendering.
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

/// The committed bounds of the sole `ListView` node.
fn list_view_bounds(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rect {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(w) = rt.arena().get(id) {
            if w.type_name() == "ListView" {
                return harness.widget_bounds(id).expect("ListView bounds present");
            }
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
    }
    panic!("no ListView node reachable from root");
}

/// Count physical pixels matching `BUBBLE_FILL` **inside the ListView's committed
/// bounds** (HeadlessHarness::new pins scale_factor = 1.0, so logical == physical).
/// Constraining to the list bounds proves the composite rows painted where the
/// virtualization placed them — not stray ink elsewhere.
fn bubble_pixels_in_list(harness: &mut HeadlessHarness<WidgetApp>, list: Rect) -> u32 {
    let (pw, ph) = harness.physical_size();
    let x0 = list.origin.x.floor().max(0.0) as u32;
    let y0 = list.origin.y.floor().max(0.0) as u32;
    let x1 = ((list.origin.x + list.size.width).ceil() as u32).min(pw);
    let y1 = ((list.origin.y + list.size.height).ceil() as u32).min(ph);
    let mut found = 0u32;
    for py in y0..y1 {
        for px in x0..x1 {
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

/// GREEN today + STAYS GREEN — a composite `bubble` `item_template`, driven
/// through the LIVE `list_view` path, paints its `BUBBLE_FILL` fill inside the
/// committed `ListView` bounds. Regression gate for the T2-4 fallback removal +
/// `ctx.paint_detached` seam migration (`p7-3-04a`).
#[test]
fn g10_composite_item_template_paints_inside_list_bounds() {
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
                    .width(Dimension::Px(LIST_W))
                    .height(Dimension::Px(LIST_H)),
            );
            Box::new(root)
        });

        let lv = list_view_bounds(&h, root_id);
        assert!(
            lv.size.width > 1.0 && lv.size.height > 1.0,
            "ListView must have a positive committed rect, got {:?}",
            lv.size
        );

        let ink = bubble_pixels_in_list(&mut h, lv);
        assert!(
            ink > 500,
            "G10 PIN: a COMPOSITE `row().child(spacer()).child(container(..))` \
             item_template must render its bubbles INSIDE the ListView bounds — \
             expected many `BUBBLE_FILL` pixels, got {ink}. If ~0, the T2-4 \
             fallback removal regressed G10: a virtualization consumer was not \
             migrated onto `ctx.paint_detached(&row)`, or the seam does not solve \
             the ephemeral flex. The rendering must be identical before and after \
             the seam migration."
        );
    });
}
