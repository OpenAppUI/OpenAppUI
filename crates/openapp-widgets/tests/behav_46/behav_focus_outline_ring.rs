//! **focus-outline — the one focus ring, end to end on real keyboard focus.**
//!
//! Every arm drives REAL focus (`Tab` through the runtime, no pointer event)
//! on a `WidgetApp` mounted in the headless harness and reads the pixels the
//! ring lands on: the stroke centre line sits `offset + width / 2` outside the
//! focused widget's bounds, so the pixel column `offset + 1` outside the left
//! edge lies inside the stock 2 px ring (`FocusRing { width: 2, offset: 2 }`).
//!
//! * the ring is `defaults::focus_outline` of the RESOLVED theme — it follows
//!   `primary`, and a `with_theme` scope re-colors it for its subtree;
//! * the `Theme.focus_ring` tokens move it (width / offset);
//! * `.focus_style(Style { outline, .. })` overrides it on a `Styleable`
//!   control, `Some(Outline::NONE)` removes it, and a focus slot that styles
//!   something else KEEPS it (the focus-ring exception to whole-slot replace);
//! * the ring never moves layout (bounds identical focused / unfocused);
//! * under partial repaint the ring is fully DRAWN on focus gain and fully
//!   ERASED on focus loss: every incremental frame equals a forced full render;
//! * an UNFOCUSED control beside changing content does NOT repaint (its armed
//!   ring reach is a damage CONTRIBUTION, not ink — `Widget::ink_overflow`),
//!   while a FOCUSED one does (its ring is real ink in the neighbour's band).

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{defaults, FocusRing, Outline, Style, Styleable, Theme, ThemeSpec};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, spacer_of, with_theme};

use crate::common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn mount(
    theme: Theme,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    let build = std::cell::RefCell::new(Some(build));
    let app = WidgetApp::new(move || {
        let child = (build.borrow_mut().take().expect("built once"))();
        WidgetApp::root(
            column()
                .child(spacer_of(24.0))
                .child(openapp_widgets::row().child(spacer_of(24.0)).child(child)),
        )
    })
    .theme(Signal::new(theme));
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

fn tab(h: &mut HeadlessHarness<WidgetApp>) -> (WidgetId, Rect) {
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = h.focused_widget().expect("Tab focused a widget");
    (id, h.widget_bounds(id).expect("focused widget has bounds"))
}

fn px(h: &mut HeadlessHarness<WidgetApp>, x: f32, y: f32) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let o = ((y as usize) * w as usize + x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

/// The pixel `gap` logical px left of the bounds, at the vertical middle.
fn left_of(h: &mut HeadlessHarness<WidgetApp>, r: Rect, gap: f32) -> [u8; 3] {
    px(
        h,
        r.origin.x.floor() - gap,
        (r.origin.y + r.size.height * 0.5).floor(),
    )
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

#[test]
fn the_ring_follows_primary_and_a_with_theme_scope() {
    on_main(|| {
        let mut branded = Theme::light();
        branded.primary = Color::rgb(0x00, 0x66, 0x33);
        let stock_ring = defaults::focus_outline(&Theme::light())
            .resolve(&Theme::light())
            .color;
        let scoped_ring = defaults::focus_outline(&branded).resolve(&branded).color;
        assert_ne!(
            stock_ring, scoped_ring,
            "setup: the scope re-colors the ring"
        );
        let b = branded.clone();
        let mut h = mount(Theme::light(), move || {
            Box::new(
                column()
                    .gap(24.0)
                    .child(button("Outside"))
                    .child(with_theme(ThemeSpec::from(b), button("Inside"))),
            )
        });
        let (_, outside) = tab(&mut h);
        let got = left_of(&mut h, outside, 3.0);
        assert!(
            close(got, rgb(stock_ring)),
            "stock ring: got {got:?}, want {stock_ring:?}"
        );
        let (_, inside) = tab(&mut h);
        let got = left_of(&mut h, inside, 3.0);
        assert!(
            close(got, rgb(scoped_ring)),
            "a with_theme scope re-colors its subtree's ring: got {got:?}, want {scoped_ring:?}"
        );
    });
}

#[test]
fn the_focus_ring_tokens_move_the_ring() {
    on_main(|| {
        let mut theme = Theme::light();
        theme.focus_ring = FocusRing::baseline().with_width(3.0).with_offset(6.0);
        let ring = rgb(defaults::focus_outline(&theme).resolve(&theme).color);
        let mut h = mount(theme, || Box::new(button("Moved")));
        let rest_near = {
            let _ = h.tick();
            h.framebuffer_rgba()
        };
        let (_, r) = tab(&mut h);
        // The ring now spans 6..9 px outside the box.
        let inside_ring = left_of(&mut h, r, 8.0);
        assert!(
            close(inside_ring, ring),
            "the ring moved out: got {inside_ring:?}"
        );
        // …and the stock band (3 px out) is now the gap.
        let (w, _) = h.physical_size();
        let x = r.origin.x.floor() - 3.0;
        let y = (r.origin.y + r.size.height * 0.5).floor();
        let o = ((y as usize) * w as usize + x as usize) * 4;
        assert_eq!(
            [rest_near[o], rest_near[o + 1], rest_near[o + 2]],
            left_of(&mut h, r, 3.0),
            "the offset gap stays the page"
        );
    });
}

#[test]
fn focus_style_outline_overrides_removes_or_keeps_the_ring() {
    on_main(|| {
        let red = Color::rgb(0xE0, 0x10, 0x10);
        let stock = rgb(defaults::focus_outline(&Theme::light())
            .resolve(&Theme::light())
            .color);

        // A user outline replaces the stock ring.
        let mut h = mount(Theme::light(), move || {
            Box::new(
                button("Custom")
                    .focus_style(Style::default().with_outline(Outline::new(2.0, 2.0, red))),
            )
        });
        let (_, r) = tab(&mut h);
        let got = left_of(&mut h, r, 3.0);
        assert!(close(got, rgb(red)), "user outline: got {got:?}");

        // `Some(Outline::NONE)` removes it: the band stays the page.
        let mut h = mount(Theme::light(), || {
            Box::new(button("None").focus_style(Style::default().with_outline(Outline::NONE)))
        });
        let page = {
            let r = h.widget_bounds(h.tab_order()[0]).expect("bounds");
            left_of(&mut h, r, 3.0)
        };
        let (_, r) = tab(&mut h);
        assert_eq!(
            left_of(&mut h, r, 3.0),
            page,
            "explicit NONE removes the ring"
        );

        // A focus slot that styles something ELSE keeps the stock ring.
        let fill = Color::rgb(0x0F, 0x0F, 0x7F);
        let mut h = mount(Theme::light(), move || {
            Box::new(button("Filled").focus_style(Style::default().with_background(fill)))
        });
        let (_, r) = tab(&mut h);
        let got = left_of(&mut h, r, 3.0);
        assert!(
            close(got, stock),
            "styling focus must not drop the keyboard ring: got {got:?}, want {stock:?}"
        );
        let centre = px(
            &mut h,
            (r.origin.x + 4.0).floor(),
            (r.origin.y + r.size.height * 0.5).floor(),
        );
        assert!(
            close(centre, rgb(fill)),
            "…and the focus fill applies: {centre:?}"
        );
    });
}

#[test]
fn the_ring_never_moves_layout() {
    on_main(|| {
        let mut h = mount(Theme::light(), || {
            Box::new(column().child(button("First")).child(button("Second")))
        });
        let order = h.tab_order();
        let before: Vec<_> = order.iter().map(|id| h.widget_bounds(*id)).collect();
        let _ = tab(&mut h);
        let after: Vec<_> = order.iter().map(|id| h.widget_bounds(*id)).collect();
        assert_eq!(before, after, "focusing a control must not move any bounds");
    });
}

/// Force a full render of the current state and return it.
fn full_render(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("main runtime")
        .mark_root_paint_dirty_window_scoped();
    h.faults().force_full_clear_next();
    h.tick();
    h.framebuffer_rgba()
}

#[test]
fn partial_repaint_draws_the_ring_on_gain_and_erases_it_on_loss() {
    on_main(|| {
        let stock = rgb(defaults::focus_outline(&Theme::light())
            .resolve(&Theme::light())
            .color);
        let mut h = mount(Theme::light(), || {
            Box::new(
                column()
                    .gap(24.0)
                    .child(button("First"))
                    .child(button("Second")),
            )
        });
        for step in ["gain (First)", "move (First → Second)"] {
            let (_, r) = tab(&mut h);
            assert!(
                !h.last_frame_was_full_clear(),
                "{step}: the focus change must take the retained partial-repaint path"
            );
            let got = left_of(&mut h, r, 3.0);
            assert!(
                close(got, stock),
                "{step}: the ring is drawn on gain: {got:?}"
            );
            let incremental = h.framebuffer_rgba();
            let reference = full_render(&mut h);
            let (w, _) = h.physical_size();
            // A stale ring fragment (loss) or a clipped one (gain) differs from
            // the full render by the ring's whole contrast (~200 per channel).
            // A tolerance of 2 absorbs the pre-existing ±1 antialiasing drift a
            // MULTI-rect damage clip shows at rounded corners (a focus MOVE
            // damages two rects; hover moves between two buttons show the same
            // drift with no ring involved — reported as its own finding).
            let diffs: Vec<(usize, usize, [u8; 4], [u8; 4])> = incremental
                .chunks_exact(4)
                .zip(reference.chunks_exact(4))
                .enumerate()
                .filter(|(_, (a, b))| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 2))
                .map(|(i, (a, b))| {
                    (
                        i % w as usize,
                        i / w as usize,
                        [a[0], a[1], a[2], a[3]],
                        [b[0], b[1], b[2], b[3]],
                    )
                })
                .collect();
            assert!(
                diffs.is_empty(),
                "{step}: the partial frame differs from a full render at {} pixel(s) — \
                 a ring fragment was clipped on gain or left behind on loss. First \
                 (x, y, partial, full): {:?}",
                diffs.len(),
                &diffs[..diffs.len().min(12)]
            );
        }
    });
}

/// Records the `type_name` of every `widget::paint` span.
struct PaintSpans(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl openapp_trace::Subscriber for PaintSpans {
    fn on_trace(&mut self, trace: openapp_trace::Trace<'_>) {
        if let openapp_trace::Trace::SpanEnter { name, fields, .. } = trace {
            if name == "widget::paint" {
                for (k, v) in fields {
                    if *k == "type_name" {
                        if let openapp_trace::FieldValue::Str(t) = v {
                            self.0.lock().expect("spans").push((*t).to_string());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn an_unfocused_control_beside_changing_content_does_not_repaint() {
    on_main(|| {
        let label = Signal::new(String::from("0"));
        let l = label.clone();
        let mut h = mount(Theme::light(), move || {
            // Gap 0: the button's 5 px ARMED ring reach overlaps the text.
            Box::new(
                column()
                    .child(openapp_widgets::text(l))
                    .child(button("Increment")),
            )
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let spans = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let _ = openapp_trace::set_subscriber(Box::new(PaintSpans(spans.clone())));

        let painted_after_change = |h: &mut HeadlessHarness<WidgetApp>, v: &str| {
            spans.lock().expect("spans").clear();
            label.set(v.to_string());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            spans.lock().expect("spans").clone()
        };

        let unfocused = painted_after_change(&mut h, "1");
        assert!(
            unfocused.iter().any(|t| t == "Text"),
            "control: the changed text repaints: {unfocused:?}"
        );
        assert!(
            !unfocused.iter().any(|t| t == "Button"),
            "an UNFOCUSED button has no ink outside its bounds — its armed ring reach \
             must not pull it into a neighbour's repaint: {unfocused:?}"
        );

        let _ = tab(&mut h);
        let focused = painted_after_change(&mut h, "2");
        assert!(
            focused.iter().any(|t| t == "Button"),
            "a FOCUSED button's ring is real ink in the text's band — it must repaint \
             when that band is repainted: {focused:?}"
        );
        let _ = openapp_trace::clear_subscriber();
    });
}
