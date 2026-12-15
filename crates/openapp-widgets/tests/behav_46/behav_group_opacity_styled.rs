//! ===========================================================================
//! **Group opacity is one reactive `Styled` property, owned by the runtime.**
//! ===========================================================================
//!
//! Card `container-opacity`. A node's `.opacity(..)` — static or a bound
//! `Signal<f32>` — composites the node's WHOLE subtree as ONE offscreen layer
//! at that alpha (group opacity: overlapping children flatten first, then the
//! group fades once). The runtime reads the node's own `StyleProps.opacity`
//! through one helper, inside the node's paint-tracking scope, so a signal
//! write repaints without a relayout.
//!
//! Before the card `Container::opacity(f32)` was an inherent builder that
//! resolved the value once into a private `Style` overlay: a signal could not
//! be bound (the trait path `Styled::opacity` stored it and nothing read it).
//!
//! Observed through the real pipeline: `Runtime` + recording painter for the
//! op stream and dirty bits, `WidgetApp` → `HeadlessHarness` for pixels,
//! hit-testing and the accessibility tree.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::{Point, Rect, Size};
use openapp_layout::AlignItems;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, ImageSource, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{button, column, container, image, stack, text};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 320.0,
    height: 240.0,
};

const WHITE: Color = Color::rgb(0xFF, 0xFF, 0xFF);
const RED: Color = Color::rgb(0xE0, 0x20, 0x20);
const BLUE: Color = Color::rgb(0x20, 0x40, 0xE0);

// ── mounting ─────────────────────────────────────────────────────────────────

/// A runtime whose root is `build()`, recorded frame by frame.
fn runtime(build: impl FnOnce() -> Box<dyn Widget>) -> Runtime {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root_widget = rt.scope_run(build);
    let (root, _) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    rt
}

fn frame(rt: &mut Runtime) -> Vec<PaintCall> {
    let mut p = MockPainter::default();
    rt.tick(&[], VIEW, &mut p);
    p.calls
}

/// Every layer alpha the frame pushed, in order.
fn layers(calls: &[PaintCall]) -> Vec<f32> {
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::PushLayer { opacity } => Some(*opacity),
            _ => None,
        })
        .collect()
}

/// The calls enclosed by the first layer of `alpha`, if any.
fn enclosed(calls: &[PaintCall], alpha: f32) -> Option<&[PaintCall]> {
    let start = calls.iter().position(
        |c| matches!(c, PaintCall::PushLayer { opacity } if (*opacity - alpha).abs() < 1e-6),
    )?;
    let mut depth = 0usize;
    for (i, c) in calls.iter().enumerate().skip(start) {
        match c {
            PaintCall::PushLayer { .. } => depth += 1,
            PaintCall::PopLayer => {
                depth -= 1;
                if depth == 0 {
                    return Some(&calls[start + 1..i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn paragraphs(calls: &[PaintCall]) -> usize {
    calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
        .count()
}

fn pixels(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(container().background(Paint::Solid(WHITE)).body(build()))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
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

fn px(h: &mut HeadlessHarness<WidgetApp>, at: Point) -> [u8; 3] {
    let (pw, _) = h.physical_size();
    let sf = pw as f32 / VIEW.width;
    let (x, y) = ((at.x * sf) as u32, (at.y * sf) as u32);
    let fb = h.framebuffer_rgba();
    let i = ((y * pw + x) * 4) as usize;
    [fb[i], fb[i + 1], fb[i + 2]]
}

/// `alpha·top + (1 − alpha)·under`, per channel.
fn over(top: [u8; 3], under: [u8; 3], alpha: f32) -> [u8; 3] {
    let mix = |t: u8, u: u8| (alpha * t as f32 + (1.0 - alpha) * u as f32).round() as u8;
    [
        mix(top[0], under[0]),
        mix(top[1], under[1]),
        mix(top[2], under[2]),
    ]
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn near(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tol)
}

fn centre(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

fn bounds_of(h: &HeadlessHarness<WidgetApp>, type_name: &str, nth: usize) -> Rect {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let arena = rt.arena();
    let mut stack = vec![rt.root().expect("root")];
    let mut order = Vec::new();
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name() == type_name {
                order.push(id);
            }
            let mut ch = Vec::new();
            w.children(&mut ch);
            ch.reverse();
            stack.extend(ch);
        }
    }
    let id = order.get(nth).copied().unwrap_or_else(|| {
        panic!("fewer than {} `{type_name}` in the arena", nth + 1);
    });
    drop(arena);
    h.widget_bounds(id).expect("committed bounds")
}

// ── reactive: one layer, no relayout ────────────────────────────────────────

/// A bound `Signal<f32>` adds, re-alphas and removes the ONE group layer
/// around the node's whole subtree, and a write is paint-only.
#[test]
fn a_bound_signal_fades_the_subtree_as_one_group_without_relayout() {
    on_main(|| {
        let alpha = Signal::new(1.0_f32);
        let a = alpha.clone();
        let mut rt = runtime(move || {
            Box::new(Styled::opacity(
                container().body(column().child(text("first")).child(text("second"))),
                a,
            ))
        });
        let opaque = frame(&mut rt);
        assert!(
            layers(&opaque).is_empty(),
            "at 1.0 the node composites no layer: {:?}",
            layers(&opaque)
        );

        alpha.set(0.5);
        let _ = rt.flush_signals();
        let node = {
            rt.find(openapp_platform::query::Query::type_name("Container"))
                .first()
                .copied()
                .expect("find: declared query target is present")
        };
        let bits = rt.arena().dirty_bits_for(node).expect("dirty bits");
        assert!(
            bits.paint_dirty() && !bits.layout_dirty(),
            "an opacity write is PAINT-only (paint_dirty={}, layout_dirty={})",
            bits.paint_dirty(),
            bits.layout_dirty()
        );
        let faded = frame(&mut rt);
        let inside = enclosed(&faded, 0.5).unwrap_or_else(|| {
            panic!(
                "the bound 0.5 composited no layer: layers {:?}",
                layers(&faded)
            )
        });
        assert_eq!(
            paragraphs(inside),
            2,
            "the ONE layer encloses the whole subtree (both labels)"
        );
        assert_eq!(layers(&faded), vec![0.5], "exactly one group layer");

        alpha.set(1.0);
        let _ = rt.flush_signals();
        let back = frame(&mut rt);
        assert!(
            layers(&back).is_empty(),
            "back at 1.0 the layer is gone: {:?}",
            layers(&back)
        );
    });
}

// ── group semantics in pixels ───────────────────────────────────────────────

/// Two overlapping opaque children flatten into ONE layer that fades once:
/// the overlap shows the TOP child at the group alpha — no double blend.
#[test]
fn overlapping_children_flatten_into_one_layer() {
    on_main(|| {
        let alpha = Signal::new(0.5_f32);
        let a = alpha.clone();
        let mut h = pixels(move || {
            Box::new(Styled::opacity(
                container().body(
                    stack()
                        .child(
                            container()
                                .width(120.0)
                                .height(60.0)
                                .background(Paint::Solid(RED)),
                        )
                        .child(
                            container()
                                .width(40.0)
                                .height(40.0)
                                .background(Paint::Solid(BLUE)),
                        ),
                ),
                a,
            ))
        });
        let blue = bounds_of(&h, "Container", 3);
        let red = bounds_of(&h, "Container", 2);
        let overlap = px(&mut h, centre(blue));
        let red_only = px(&mut h, Point::new(red.origin.x + 4.0, red.origin.y + 4.0));
        let want_overlap = over(rgb(BLUE), rgb(WHITE), 0.5);
        let double_blend = over(rgb(BLUE), over(rgb(RED), rgb(WHITE), 0.5), 0.5);
        assert!(
            near(overlap, want_overlap, 3),
            "overlap {overlap:?} must be the top child at the group alpha {want_overlap:?} \
             (per-child blending would give {double_blend:?})"
        );
        assert!(
            near(red_only, over(rgb(RED), rgb(WHITE), 0.5), 3),
            "the bottom child alone fades to {:?}, got {red_only:?}",
            over(rgb(RED), rgb(WHITE), 0.5)
        );
    });
}

/// Nested group opacities multiply: 0.5 inside 0.5 composites at 0.25.
#[test]
fn nested_group_opacities_multiply() {
    on_main(|| {
        let mut h = pixels(|| {
            Box::new(
                container().opacity(0.5).body(
                    container()
                        .opacity(0.5)
                        .width(80.0)
                        .height(40.0)
                        .background(Paint::Solid(BLUE)),
                ),
            )
        });
        let inner = bounds_of(&h, "Container", 2);
        let got = px(&mut h, centre(inner));
        let want = over(rgb(BLUE), rgb(WHITE), 0.25);
        assert!(
            near(got, want, 3),
            "0.5 × 0.5 composites {want:?}, got {got:?}"
        );
    });
}

/// A disabled Button inside a 0.5 container: the node layer and the Button's
/// state-slot body dim multiply — the nested pixel is the lone disabled
/// button's pixel composited once more at 0.5.
#[test]
fn a_node_layer_multiplies_with_a_state_slot_dim() {
    on_main(|| {
        let sample = |r: Rect| Point::new(r.origin.x + 3.0, r.origin.y + r.size.height * 0.5);
        let mut alone = pixels(|| {
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .child(button("Save").disabled(true)),
            )
        });
        let b = bounds_of(&alone, "Button", 0);
        let lone = px(&mut alone, sample(b));
        assert!(
            !near(lone, rgb(WHITE), 2),
            "precondition: the disabled button paints a body at {:?}",
            sample(b)
        );
        let mut faded = pixels(|| {
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .child(container().opacity(0.5).body(button("Save").disabled(true))),
            )
        });
        let b2 = bounds_of(&faded, "Button", 0);
        let nested = px(&mut faded, sample(b2));
        let want = over(lone, rgb(WHITE), 0.5);
        assert!(
            near(nested, want, 3),
            "node layer 0.5 × the disabled dim: expected {want:?} (the lone disabled pixel \
             {lone:?} at 0.5 over white), got {nested:?}"
        );
    });
}

// ── opacity 0 ───────────────────────────────────────────────────────────────

/// Opacity 0 paints nothing, but the subtree is still hit-tested and still in
/// the accessibility tree (CSS `opacity` semantics).
#[test]
fn opacity_zero_paints_nothing_but_still_hit_tests_and_publishes() {
    on_main(|| {
        let clicks = Signal::new(0_u32);
        let c = clicks.clone();
        let mut h = pixels(move || {
            let b = button("Tap");
            let c2 = c.clone();
            b.clicked().listen(move |_| c2.set(c2.peek() + 1));
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .child(container().opacity(0.0).body(b)),
            )
        });
        let b = bounds_of(&h, "Button", 0);
        for at in [centre(b), Point::new(b.origin.x + 3.0, centre(b).y)] {
            let got = px(&mut h, at);
            assert!(
                near(got, rgb(WHITE), 1),
                "opacity 0 painted {got:?} at {at:?}"
            );
        }
        assert!(
            h.find(openapp_platform::query::Query::label("Tap"))
                .unique_ax()
                .is_some(),
            "the transparent button is still in the accessibility tree"
        );
        let _ = h.click_label("Tap");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            clicks.peek(),
            1,
            "the transparent button still receives the click"
        );
    });
}

// ── the one helper ──────────────────────────────────────────────────────────

/// Every value reaches the layer through ONE resolution: non-finite is no
/// opacity (opaque), below 0 is 0, above 1 is 1 (no layer).
#[test]
fn degenerate_opacity_values_resolve_through_one_helper() {
    on_main(|| {
        let alpha = Signal::new(1.0_f32);
        let a = alpha.clone();
        let mut rt = runtime(move || Box::new(Styled::opacity(container().body(text("x")), a)));
        let _ = frame(&mut rt);
        for (value, want) in [
            (f32::NAN, None),
            (f32::INFINITY, None),
            (f32::NEG_INFINITY, None),
            (1.5, None),
            (-0.5, Some(0.0)),
            (0.25, Some(0.25)),
        ] {
            alpha.set(value);
            let _ = rt.flush_signals();
            let got = layers(&frame(&mut rt));
            let want: Vec<f32> = want.into_iter().collect();
            assert_eq!(
                got, want,
                "opacity {value:?} must composite layers {want:?}"
            );
        }
    });
}

// ── static opacity keeps its op stream ──────────────────────────────────────

/// A static `.opacity(0.5)` records exactly the bracket it always did: ONE
/// layer opened right before the node's own drawing and closed after its
/// subtree — for a Container and for an Image (whose private leaf layer is
/// gone: it must not composite twice).
#[test]
fn static_opacity_records_one_bracket_around_the_node() {
    on_main(|| {
        let mut rt = runtime(|| {
            Box::new(
                column()
                    .child(
                        container()
                            .opacity(0.5)
                            .background(Paint::Solid(BLUE))
                            .body(text("inside")),
                    )
                    .child(text("outside")),
            )
        });
        let calls = frame(&mut rt);
        assert_eq!(layers(&calls), vec![0.5], "one layer for the container");
        let inside = enclosed(&calls, 0.5).expect("balanced layer");
        assert_eq!(
            paragraphs(inside),
            1,
            "the layer holds the container's label only"
        );

        let mut rt = runtime(|| {
            Box::new(
                image(ImageSource::Bytes(Arc::from(&[0u8][..])))
                    .width(40.0)
                    .height(20.0)
                    .background(Paint::Solid(BLUE))
                    .opacity(0.5),
            )
        });
        let calls = frame(&mut rt);
        assert_eq!(
            layers(&calls),
            vec![0.5],
            "an Image composites its opacity ONCE (no private second layer)"
        );
    });
}
