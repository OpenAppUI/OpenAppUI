//! **w3-39 — the Toolbar overflow drawer hangs from the bar, below its "…"
//! chip, never over it.**
//!
//! The drawer anchored at the CLICK POINT (`PopupAnchor::AtPoint(click_pos)`):
//! its top sat at the bar's mid-height, over the chip that opened it — hidden
//! while the drawer painted no panel, visible once it did (w3-38). The rule
//! (w3-37, ruled (B) for w3-39): a popup that belongs to a trigger anchors to
//! the trigger's RECT, past its armed reach, never to a pointer position. The
//! drawer hangs from the BAR (the toolbar is the anchor target, resolved
//! through `anchor_target_past_reach`), at the chip's x.
//!
//! Each leg opens the drawer by clicking the chip, light and dark, 1× and 2×,
//! left-to-right and right-to-left. Committed rects are already VISUAL (in RTL
//! the row places the bar at the window's right). `resolve_anchor` reflects a
//! `Below` popup within its target in RTL, so the one logical chip offset
//! serves both directions — ONCE the toolbar mirrors its chip to the trailing
//! (left) edge. It does not yet (measured: A, B, C and the chip keep their
//! left-to-right places in RTL), so the RTL test is RED, registered with
//! closer w3-40 (the Toolbar mirrors under RTL):
//!
//! - **(g1)** the drawer's top is at or below the chip's bottom — it never
//!   covers the chip;
//! - **(g2)** the drawer's top is the resolved target's bottom: the toolbar's
//!   bottom edge plus its armed reach below;
//! - **(g3)** the drawer's LEADING edge is the chip's, within 1 px (left in
//!   LTR, right in RTL);
//! - **(p)** no drawer floor lands inside the chip's rect (a chip pixel that
//!   turned the panel floor on opening).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_style::Theme;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    button, column, container, row, toolbar, ButtonVariant, CollapsePriority, Styled, Toolbar,
};

const WINDOW: Size = Size {
    width: 480.0,
    height: 400.0,
};

/// A page ground no stock theme role produces.
const GROUND: Color = Color::rgb(0x2E, 0x8B, 0x57);

fn mount(theme: Theme, scale: f32, direction: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        let mut bar = toolbar()
            .collapse_priority(CollapsePriority::RightToLeft)
            .width(160.0);
        for label in ["A", "B", "C", "D", "E", "F", "G"] {
            bar = bar.child_with_popup_builder(
                button(label).variant(ButtonVariant::Toolbar),
                move || Box::new(button(label).variant(ButtonVariant::Toolbar)),
            );
        }
        WidgetApp::root(
            container()
                .background(Paint::Solid(GROUND))
                .body(column().child(row().child(bar))),
        )
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    harness
        .app_mut()
        .set_layout_direction(WindowId::MAIN, direction);
    harness.env().set_system_theme(theme);
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

fn region(h: &mut HeadlessHarness<WidgetApp>, r: Rect, scale: f32) -> Vec<[u8; 3]> {
    let (w, _) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    let (x0, y0) = (
        (r.origin.x * scale).ceil() as u32,
        (r.origin.y * scale).ceil() as u32,
    );
    let (x1, y1) = (
        ((r.origin.x + r.size.width) * scale).floor() as u32,
        ((r.origin.y + r.size.height) * scale).floor() as u32,
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * w + x) * 4) as usize;
            out.push([fb[o], fb[o + 1], fb[o + 2]]);
        }
    }
    out
}

fn near(p: [u8; 3], q: [u8; 3]) -> bool {
    p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 3)
}

/// Every finding for one leg (empty = it passes).
fn findings(theme: Theme, scale: f32, direction: LayoutDirection) -> Vec<String> {
    let label = format!(
        "{} {scale}x {direction:?}",
        if theme.is_dark() { "dark" } else { "light" }
    );
    let floor = {
        let c = theme.surface;
        [c.r(), c.g(), c.b()]
    };
    let dark = theme.is_dark();
    let mut h = mount(theme, scale, direction);
    let (bar_id, bar, reach, chip) = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name("Toolbar"))
            .first()
            .expect("the toolbar is mounted");
        let arena = rt.arena();
        let widget = arena.get(id).expect("the toolbar");
        let reach = widget.paint_overflow();
        let chip = (widget as &dyn std::any::Any)
            .downcast_ref::<Toolbar>()
            .expect("a Toolbar")
            .overflow_chip_rect_for_test()
            .expect("the bar overflows: the chip shows");
        (
            id,
            h.widget_bounds(id).expect("toolbar bounds"),
            reach,
            chip,
        )
    };
    let committed_bar = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .bounds_for_test_support()
        .get(bar_id)
        .expect("canonical toolbar bounds");
    assert_eq!(
        bar.size, committed_bar.size,
        "this fixture uses translation-only placement"
    );
    let chip = Rect::new(
        bar.origin.x + (chip.origin.x - committed_bar.origin.x),
        bar.origin.y + (chip.origin.y - committed_bar.origin.y),
        chip.size.width,
        chip.size.height,
    );
    let before = region(&mut h, chip, scale);
    let click = openapp_geo::space::Point::new(
        chip.origin.x + chip.size.width * 0.5,
        chip.origin.y + chip.size.height * 0.5,
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: click,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: click,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let drawer = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        assert_eq!(
            rt.popup_stack_depth(),
            1,
            "[w3-39 {label}] precondition: the chip opens the drawer"
        );
        let id = rt.popup_stack_topmost_id().expect("a popup").widget_id();
        h.widget_bounds(id)
            .expect("the drawer has committed bounds")
    };
    let after = region(&mut h, chip, scale);
    let png = openapp_platform::headless::dump_dir("framedumps/w3_39").join(format!(
        "drawer_{}_{scale}x_{direction:?}.png",
        if dark { "dark" } else { "light" }
    ));
    let _ = std::fs::create_dir_all(png.parent().expect("dump dir"));
    openapp_widgets_testkit::dump(
        &mut h,
        &format!(
            "framedumps/w3_39/drawer_{}_{scale}x_{direction:?}",
            if dark { "dark" } else { "light" }
        ),
    )
    .expect("scenario dump");

    let mut out = Vec::new();
    let chip_bottom = chip.origin.y + chip.size.height;
    let target_bottom = bar.origin.y + bar.size.height + reach.bottom.max(0.0);
    let facts = format!(
        "drawer {drawer:?}, chip {chip:?}, bar {bar:?}, reach below {}",
        reach.bottom
    );
    if drawer.origin.y < chip_bottom - 0.5 {
        out.push(format!(
            "{label} (g1): the drawer's top {} covers the chip (bottom {chip_bottom}); {facts}",
            drawer.origin.y
        ));
    }
    if (drawer.origin.y - target_bottom).abs() > 0.5 {
        out.push(format!("{label} (g2): the drawer's top {} is not the bar's bottom + reach {target_bottom}; {facts}", drawer.origin.y));
    }
    let (drawer_lead, chip_lead) = if direction.is_rtl() {
        (
            drawer.origin.x + drawer.size.width,
            chip.origin.x + chip.size.width,
        )
    } else {
        (drawer.origin.x, chip.origin.x)
    };
    if (drawer_lead - chip_lead).abs() > 1.0 {
        out.push(format!("{label} (g3): the drawer's leading edge {drawer_lead} is not the chip's {chip_lead}; {facts}"));
    }
    let covered = before
        .iter()
        .zip(&after)
        .filter(|(b, a)| near(**a, floor) && !near(**b, floor))
        .count();
    if covered > 0 {
        out.push(format!(
            "{label} (p): {covered} chip pixel(s) turned the drawer floor on opening; {facts}"
        ));
    }
    out
}

fn legs(direction: LayoutDirection) -> Vec<String> {
    let mut found = Vec::new();
    for theme in [Theme::light(), Theme::dark()] {
        for scale in [1.0, 2.0] {
            found.extend(findings(theme.clone(), scale, direction));
        }
    }
    found
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=geometry+pixel-witness; mechanism=the Toolbar overflow drawer, opened from its "…" chip, hangs from the bar (top == the toolbar's bottom + its armed reach, the w3-37 anchor_target_past_reach path) with its left edge on the chip's, never covering the chip — geometry + pixels, light + dark, 1x + 2x, left-to-right
#[test]
fn the_toolbar_overflow_drawer_hangs_below_its_chip() {
    common::on_main(|| {
        let found = legs(LayoutDirection::Ltr);
        assert!(found.is_empty(), "[w3-39]\n{}", found.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=geometry+pixel-witness; mechanism=right-to-left, the overflow drawer's LEADING (right) edge sits on the mirrored "…" chip's, under it, never covering it — RED until the Toolbar mirrors its item flow and chip under RTL (closer w3-40)
#[test]
fn the_toolbar_overflow_drawer_hangs_below_its_mirrored_chip_in_rtl() {
    common::on_main(|| {
        let found = legs(LayoutDirection::Rtl);
        assert!(found.is_empty(), "[w3-39 RTL]\n{}", found.join("\n"));
    });
}
