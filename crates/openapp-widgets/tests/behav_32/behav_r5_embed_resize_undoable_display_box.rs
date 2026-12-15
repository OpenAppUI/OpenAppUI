//! **Card R5** — image drag-resize is undoable (one undo step per drag),
//! the [`DocEmbedRenderer::resize`] hook is a PURE clamp (no hidden
//! app-side wrap-width memory), and the widget honours the model display
//! box (width + x_offset) in paint, hit-testing, and handle placement.
//!
//! Behavioral gates over the production widget through `HeadlessHarness`
//! in the RichDocArea-shipgate idiom: shared-model seam + a probe
//! renderer that RECORDS what the widget hands it (the wrap width per
//! `resize`, the bounds per `paint`, the bounds per `handle`) so the
//! tests assert observable behaviour at the public seam, never internals.
//!
//! Witnesses:
//! - (a) full drag (grab → several accepted move steps → release) is
//!   exactly ONE undo step; undo restores the pre-drag display AND the
//!   laid-out row height; redo reapplies. A prior text edit proves the
//!   drag adds exactly one step (two undos clear both, drag-step first).
//! - (b) the hook receives the wrap width the row laid out at.
//! - (c) a refused step (hook returns `None`) leaves the model display +
//!   the embed's block version untouched.
//! - (d) geometry: with `display = Some(w, h)` + `x_offset`, the paint
//!   rect handed to `renderer.paint` and the interior-click routing
//!   honour the box (clicks inside reach the hook; clicks in the wrap
//!   band but outside the box do not).
//! - (e) None path: no display set → the paint rect spans the wrap width
//!   exactly as before (regression pin).

#[path = "../style_support/native_doc_observer.rs"]
mod native_doc_observer;

use openapp_widget::Styled as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_text::{DocCaret, DocEmbedRenderer, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;
/// The wrap width the rows lay out at: content width minus both pads.
const WRAP: f32 = WIN.width - 2.0 * PAD;

// ── probe renderer ──────────────────────────────────────────────────

/// A `DocEmbedRenderer` that RECORDS the widget's calls (the wrap width
/// per `resize`, the bounds per `paint` and per `handle`) and clamps as
/// a PURE hook — it stores NOTHING (the editor writes the accepted size
/// into the model). `refuse` flips `resize` to reject every step.
struct ProbeEmbed {
    /// The `wrap_width` handed to every `resize` call, in order.
    resize_wraps: RefCell<Vec<f32>>,
    /// The `bounds` handed to every `paint` call, in order.
    paint_bounds: native_doc_observer::NativeRects,
    /// The `bounds` handed to every `handle` call, in order.
    handle_bounds: RefCell<Vec<Rect>>,
    /// Fallback measured height (the None-display row height).
    measured_h: f32,
    /// When set, `resize` refuses every step (`None`).
    refuse: Cell<bool>,
}

impl ProbeEmbed {
    fn new(measured_h: f32) -> Rc<Self> {
        Rc::new(Self {
            resize_wraps: RefCell::new(Vec::new()),
            paint_bounds: native_doc_observer::NativeRects::new(
                openapp_paint::Color::rgb(20, 160, 90),
                false,
            ),
            handle_bounds: RefCell::new(Vec::new()),
            measured_h,
            refuse: Cell::new(false),
        })
    }
    fn last_paint(&self) -> openapp_geo::Rect {
        *self
            .paint_bounds
            .borrow()
            .last()
            .expect("the embed row must paint")
    }
}

/// The renderer installed on the widget forwards to the shared `Rc<ProbeEmbed>`
/// (the widget owns the renderer; the test keeps a handle to read records).
struct ProbeRenderer(Rc<ProbeEmbed>);

impl DocEmbedRenderer for ProbeRenderer {
    fn measure(&self, _payload: &dyn std::any::Any, _wrap: f32) -> f32 {
        self.0.measured_h
    }
    fn paint(
        &self,
        _payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.0.paint_bounds.record_call();
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 160, 90)),
        );
    }
    fn offers_resize_handles(&self, _payload: &dyn std::any::Any) -> bool {
        true
    }
    fn handle(
        &self,
        _payload: &dyn std::any::Any,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> openapp_text::DocEmbedEvent {
        if let UiEvent::MouseDown { .. } = event {
            self.0.handle_bounds.borrow_mut().push(bounds);
        }
        // RECORD but do NOT consume — an Ignored embed still SELECTS on
        // the fall-through, which the drag tests need (a consuming hook
        // would swallow the select click and no handle would ever show).
        openapp_text::DocEmbedEvent::Ignored
    }
    /// PURE clamp: no store. Accept `requested` clamped to a 24px height
    /// floor and the wrap width; refuse when asked to.
    fn resize(
        &self,
        _payload: &dyn std::any::Any,
        requested: Size,
        wrap_width: f32,
    ) -> Option<Size> {
        self.0.resize_wraps.borrow_mut().push(wrap_width);
        if self.0.refuse.get() {
            return None;
        }
        Some(Size {
            width: requested.width.min(wrap_width),
            height: requested.height.max(24.0),
        })
    }
}

// ── harness helpers ─────────────────────────────────────────────────

/// para "aaa" · embed(block 1) · para "bbb". Returns the shared model +
/// the probe handle; the widget is built with the probe renderer.
fn build(probe: Rc<ProbeEmbed>) -> (openapp_text::SharedRichDocModel, HeadlessHarness<WidgetApp>) {
    let fills = probe.paint_bounds.probe();
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            Rc::new(0u8) as Rc<dyn std::any::Any>,
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(ProbeRenderer(probe));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(fills);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (model, h)
}

/// The embed row's window-space band [top, bottom], derived from the
/// probe's last paint bounds (row heights are font facts, not constants).
fn row_band(probe: &ProbeEmbed) -> (f32, f32) {
    let r = probe.last_paint();
    (r.origin.y, r.origin.y + r.size.height)
}

fn embed_display(model: &openapp_text::SharedRichDocModel) -> Option<Size> {
    model.borrow().block(1).as_embed().unwrap().display()
}
fn embed_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().block(1).as_embed().unwrap().version()
}

// ── (a) full drag = one undo step restoring pre-drag display + height ─

#[test]
fn full_drag_is_one_undo_step_restoring_pre_drag_display_and_height() {
    let probe = ProbeEmbed::new(40.0);
    let (model, mut h) = build(probe.clone());
    // Pre-drag display box (a model op — records NO history itself).
    assert!(model.borrow_mut().set_embed_display(
        1,
        Some(Size {
            width: 200.0,
            height: 40.0,
        }),
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        embed_display(&model),
        Some(Size {
            width: 200.0,
            height: 40.0
        })
    );

    // A prior TEXT edit: one undo step that must survive the drag's undo.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 1.0, PAD + 6.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 1.0, PAD + 6.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        model.borrow().full_text().starts_with("Zaaa"),
        "prior edit landed"
    );

    // Select the embed, then grab the bottom-right corner handle and drag
    // down in THREE accepted steps (w5-177 — was the bottom-centre square).
    let (top, bottom) = row_band(&probe);
    let box_left = probe.last_paint().origin.x; // 16 + clamp(0) = 16 (x_offset 0)
    let cx = box_left + probe.last_paint().size.width - 1.0;
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 =
                openapp_geo::space::Point::new(box_left + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 =
                openapp_geo::space::Point::new(box_left + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (_top, bottom) = row_band(&probe);

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    for dy in [12.0, 24.0, 36.0] {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + dy);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + 36.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let accepted = embed_display(&model).expect("drag wrote the display box");
    assert!(
        accepted.height > 60.0,
        "drag +36 grew 40 -> ~76, got {accepted:?}"
    );
    assert!(
        (accepted.width - 200.0).abs() < 0.5,
        "width unchanged by a vertical drag"
    );

    // Cmd+Z ONCE restores the PRE-DRAG display (rules out multi-step —
    // an intermediate would survive a per-step history) AND the prior
    // text edit is still present (the drag is the top step).
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        embed_display(&model),
        Some(Size {
            width: 200.0,
            height: 40.0
        }),
        "one undo restores the pre-drag display box"
    );
    assert!(
        model.borrow().full_text().starts_with("Zaaa"),
        "the prior edit survives the drag-undo"
    );
    // The laid-out row height followed the display back.
    assert!(
        (probe.last_paint().size.height - 40.0).abs() < 0.5,
        "row height restored to 40"
    );

    // A SECOND undo clears the prior text edit — proving the drag was
    // exactly ONE step, sitting above it.
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !model.borrow().full_text().starts_with("Zaaa"),
        "second undo removes the prior edit"
    );

    // Redo reapplies both, drag last.
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        model.borrow().full_text().starts_with("Zaaa"),
        "redo restores the prior edit"
    );
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        embed_display(&model),
        Some(accepted),
        "redo reapplies the drag"
    );
}

// ── (b) the hook receives the wrap the row laid out at ───────────────

#[test]
fn resize_hook_receives_the_wrap_the_row_laid_out_at() {
    let probe = ProbeEmbed::new(40.0);
    let (_model, mut h) = build(probe.clone());
    let (top, bottom) = row_band(&probe);
    // Select then drag once.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (_t, bottom) = row_band(&probe);
    let cx = probe.last_paint().origin.x + probe.last_paint().size.width - 1.0;
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + 20.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + 20.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let wraps = probe.resize_wraps.borrow();
    assert!(!wraps.is_empty(), "resize must have been called");
    for w in wraps.iter() {
        assert!(
            (w - WRAP).abs() < 0.5,
            "resize wrap {w} must equal the layout wrap {WRAP}"
        );
    }
}

// ── (c) a refused step leaves display + block version untouched ──────

#[test]
fn refused_step_leaves_display_and_version_untouched() {
    let probe = ProbeEmbed::new(40.0);
    probe.refuse.set(true);
    let (model, mut h) = build(probe.clone());
    assert!(model.borrow_mut().set_embed_display(
        1,
        Some(Size {
            width: 200.0,
            height: 40.0,
        }),
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let v0 = embed_version(&model);
    let d0 = embed_display(&model);

    let (top, bottom) = row_band(&probe);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (_t, bottom) = row_band(&probe);
    let cx = probe.last_paint().origin.x + probe.last_paint().size.width - 1.0;
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + 30.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, bottom - 1.0 + 30.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        !probe.resize_wraps.borrow().is_empty(),
        "the hook was consulted"
    );
    assert_eq!(
        embed_display(&model),
        d0,
        "a refused step changes no display"
    );
    assert_eq!(
        embed_version(&model),
        v0,
        "a refused step bumps no block version"
    );
}

// ── (d) display box drives paint rect + interior-click routing ───────

#[test]
fn display_box_drives_paint_rect_and_interior_click_routing() {
    let probe = ProbeEmbed::new(40.0);
    let (model, mut h) = build(probe.clone());
    // The embed row's TOP is fixed by the blocks above it (unchanged by a
    // display size) — derive it from the initial None-path paint.
    let top = probe.last_paint().origin.y;
    let content_left = PAD; // bounds origin 0 + PAD + indent 0

    // Set the display box directly, then drive a repaint by SELECTING the
    // embed with an inside-the-box click (block_at_point relayouts off the
    // live model, so the click already sees the box). That click both
    // proves an inside-box press reaches the hook AND lays out the box.
    assert!(model.borrow_mut().set_embed_display(
        1,
        Some(Size {
            width: 200.0,
            height: 60.0,
        }),
    ));
    assert!(model.borrow_mut().set_embed_x_offset(1, 40.0));
    let inside_x = content_left + 40.0 + 20.0; // 76, within [56, 256]
    let mid_y = top + 20.0; // within the 60px box vertically
    probe.handle_bounds.borrow_mut().clear();
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(inside_x, mid_y);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(inside_x, mid_y);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Paint rect handed to renderer.paint honours the box.
    let r = probe.last_paint();
    assert!(
        (r.origin.x - (content_left + 40.0)).abs() < 0.5,
        "paint x = content-left + x_offset, got {r:?}"
    );
    assert!(
        (r.size.width - 200.0).abs() < 0.5,
        "paint width = display width, got {r:?}"
    );
    assert!(
        (r.size.height - 60.0).abs() < 0.5,
        "paint height = display height (row height), got {r:?}"
    );

    // The inside-box click reached the hook with the box bounds.
    assert_eq!(
        probe.handle_bounds.borrow().len(),
        1,
        "inside-box click reaches the hook"
    );
    let hb = probe.handle_bounds.borrow()[0];
    assert!(
        (hb.origin.x - (content_left + 40.0)).abs() < 0.5 && (hb.size.width - 200.0).abs() < 0.5,
        "the hook receives the box bounds, got {hb:?}"
    );

    // A click in the wrap band but OUTSIDE the box (to its right) does NOT
    // reach the hook — the box, not the full row, is the interior region.
    probe.handle_bounds.borrow_mut().clear();
    let outside_x = content_left + 40.0 + 200.0 + 60.0; // 316, still < content-left + WRAP
    assert!(
        outside_x < content_left + WRAP,
        "probe x stays in the wrap band"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(outside_x, mid_y);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(outside_x, mid_y);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        probe.handle_bounds.borrow().len(),
        0,
        "outside-box click does not reach the hook"
    );
}

// ── (e) None path: paint rect spans the wrap (regression pin) ────────

#[test]
fn none_display_paint_rect_spans_the_wrap() {
    let probe = ProbeEmbed::new(40.0);
    let (model, _h) = build(probe.clone());
    assert_eq!(embed_display(&model), None, "no display set");

    // The build already painted the None-path row (full wrap, measured
    // height) — the regression pin reads that directly.
    let r = probe.last_paint();
    assert!(
        (r.origin.x - PAD).abs() < 0.5,
        "None path paints from the content left, got {r:?}"
    );
    assert!(
        (r.size.width - WRAP).abs() < 0.5,
        "None path spans the full wrap width, got {r:?}"
    );
    assert!(
        (r.size.height - 40.0).abs() < 0.5,
        "None path uses the measured height, got {r:?}"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
