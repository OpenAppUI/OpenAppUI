//! **A Container's `:hover` is hover-WITHIN** (card `w5-56`, W2).
//!
//! A Container with a hover slot lights while the pointer is over ANY
//! descendant, and un-lights when the pointer leaves the subtree across a
//! descendant's edge, i.e. out of the child straight out of the container
//! without crossing the container's own padding. A per-node `:hover` misses
//! both: the leaf-most hit is the child, never the container.
//!
//! The fact comes from the runtime's `pseudo::HOVER_WITHIN` bit (produced on
//! the hovered node's strict ancestors, like FOCUS_WITHIN), read through the
//! container's mount-bound pseudo-state source.
//!
//! W3: no hover fact crosses a node its container placed HIDDEN (the hit
//! test is the one gate). A TabPanel hides its inactive body; the pointer
//! resting over that body's last rect is inside nothing of it, on every frame.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::event::Modifiers;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable};
use openapp_widget::{pseudo, PseudoBits, Sizable, Styled, WidgetApp};

use crate::common::on_main;

const WIN: Size = Size {
    width: 300.0,
    height: 200.0,
};
const REST: Color = Color::rgb(0x20, 0x40, 0x60);
const LIT: Color = Color::rgb(0xE0, 0x30, 0x90);
/// The container's padding band (its own box, not the child's).
const PAD: f32 = 20.0;

fn mount() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            openapp_widgets::column().child(
                openapp_widgets::container()
                    .width(200.0)
                    .height(120.0)
                    .padding(Insets::uniform(PAD))
                    .background(Paint::Solid(REST))
                    .hover_style(Style::default().with_background(Paint::Solid(LIT)))
                    // A child that fills the content box: its right edge is the
                    // container's content edge.
                    .body(openapp_widgets::container().width(160.0).height(80.0)),
            ),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The container's padding pixel (top-left band), which shows its own fill.
fn padding_pixel(h: &mut HeadlessHarness<WidgetApp>) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let s = w as f32 / WIN.width;
    let rgba = h.framebuffer_rgba();
    let (x, y) = ((PAD / 2.0 * s) as u32, (PAD / 2.0 * s) as u32);
    let o = ((y * w + x) * 4) as usize;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

#[test]
fn a_container_lights_while_the_pointer_is_over_a_descendant() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut h = mount();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(290.0, 190.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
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
        };
        assert_eq!(
            padding_pixel(&mut h),
            rgb(REST),
            "harness control: at rest the fill is REST"
        );

        // Over the CHILD (the leaf-most hit is the child, not the container).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(100.0, 60.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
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
        };
        assert_eq!(
            padding_pixel(&mut h),
            rgb(LIT),
            "the pointer over a descendant is inside the container: its hover slot lights"
        );

        // Out across the child's edge, straight out of the window region the
        // container covers, never crossing the container's own padding.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(100.0, 199.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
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
        };
        assert_eq!(
            padding_pixel(&mut h),
            rgb(REST),
            "the pointer left the subtree through a descendant's edge: the slot un-lights"
        );
    });
}

fn bits(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> PseudoBits {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arena()
        .pseudo_state_bits(id)
}

fn is_hidden(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arena()
        .visibility(id)
        .eq(&openapp_widget::Visibility::HiddenSubtree)
}

fn short(type_name: &str) -> &str {
    let head = type_name.split('<').next().unwrap_or(type_name);
    head.rsplit("::").next().unwrap_or(head)
}

/// **W3: a pointer over a hidden node's last rect is inside nothing of it.**
///
/// Tab A's body is a padded container around a child. With the pointer over
/// the child, the body carries `HOVER_WITHIN` (control). Selecting tab B with
/// the pointer at rest hides A's body in place: its rect is still in the
/// bounds, under the pointer. No node of the hidden body may keep or gain
/// `HOVER` / `HOVER_WITHIN`, neither at rest nor after a move inside that
/// last rect.
#[test]
fn a_pointer_over_a_hidden_nodes_last_rect_is_inside_nothing() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let tab = Signal::new(0u8);
        let sel = tab.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::column().child(
                    openapp_widgets::tab_panel(sel.clone())
                        .tab(
                            0u8,
                            "A",
                            openapp_widgets::container()
                                .width(200.0)
                                .height(120.0)
                                .padding(Insets::uniform(PAD))
                                .body(openapp_widgets::container().width(160.0).height(80.0)),
                        )
                        // B's body is small, so the pointer over A's last rect is
                        // over no visible node below the TabPanel.
                        .tab(
                            1u8,
                            "B",
                            openapp_widgets::container().width(10.0).height(10.0),
                        ),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The first point whose hit chain runs two nodes below the TabPanel:
        // A's body and its child.
        let found = (20..190).step_by(5).find_map(|y| {
            let p = Point::new(100.0, y as f32);
            let chain: Vec<(WidgetId, String)> = h
                .hit_chain(p)
                .into_iter()
                .map(|e| (e.widget, short(e.type_name).to_string()))
                .collect();
            let tp = chain.iter().position(|(_, t)| t == "TabPanel")?;
            (tp >= 2).then(|| {
                (
                    p,
                    chain
                        .into_iter()
                        .take(tp)
                        .map(|(id, _)| id)
                        .collect::<Vec<_>>(),
                )
            })
        });
        let Some((p, body)) = found else {
            return vec!["precondition: no point over tab A's body child".to_string()];
        };
        let mut out = Vec::new();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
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
        };
        // Control: the leaf holds HOVER, the body (a strict ancestor) HOVER_WITHIN.
        let (leaf, outer) = (body[0], *body.last().expect("two nodes"));
        if bits(&h, leaf) & pseudo::HOVER == 0 {
            out.push(format!(
                "control: the child under the pointer carries no HOVER ({:#b})",
                bits(&h, leaf)
            ));
        }
        if bits(&h, outer) & pseudo::HOVER_WITHIN == 0 {
            out.push(format!(
                "control: tab A's body carries no HOVER_WITHIN ({:#b})",
                bits(&h, outer)
            ));
        }

        tab.set(1);
        // Every frame from the hide on, not only the settled one.
        for t in 1..=4 {
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            for id in &body {
                let b = bits(&h, *id);
                if b & (pseudo::HOVER | pseudo::HOVER_WITHIN) != 0 {
                    out.push(format!(
                        "at rest, tick {t}: hidden {id:?} keeps a hover bit ({b:#b})"
                    ));
                }
            }
        }
        if !is_hidden(&h, outer) {
            out.push("precondition: selecting tab B did not place A's body hidden".to_string());
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(p.x + 2.0, p.y + 1.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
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
        };
        for id in &body {
            let b = bits(&h, *id);
            if b & (pseudo::HOVER | pseudo::HOVER_WITHIN) != 0 {
                out.push(format!(
                    "after a move inside the last rect: hidden {id:?} gains a hover bit ({b:#b})"
                ));
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} hover fact(s) produced across a hidden node:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
