//! Deterministic interleavings checked against a fresh, independent model.
//! The oracle does not call the runtime resolver, hit tester or prepared cache.
use super::{tests_support::on_main, Runtime};
use crate::{EventCtx, GeometryCtx, PaintCtx, Renderable, StyleProps, Widget};
use openapp_geo::{CursorIcon, Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, PointerFacts, UiEvent, WindowId};
use openapp_signals::Signal;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
struct Inputs {
    first: Signal<bool>,
    a: Signal<CursorIcon>,
    b: Signal<CursorIcon>,
    seam: Signal<f32>,
}
struct Region {
    inputs: Inputs,
    prepared: Cell<f32>,
}
impl Renderable for Region {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Region {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if pos.x < self.prepared.get() {
                ctx.hold_cursor_until_release(CursorIcon::EwResize);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        Some(crate::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        _: &GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepared.set(self.inputs.seam.get());
    }
    fn cursor_icon(
        &self,
        p: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        if p.x < self.prepared.get() {
            Some(if self.inputs.first.get() {
                self.inputs.a.get()
            } else {
                self.inputs.b.get()
            })
        } else {
            None
        }
    }
}
#[derive(Clone)]
struct Cover(Signal<bool>);
impl Renderable for Cover {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Cover {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new().visible(self.0.clone())
    }
    fn cursor_icon(
        &self,
        _: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::Crosshair)
    }
    fn layout_style(&self) -> crate::LayoutStyle {
        // The old cover claimed every generated point even beyond a resized
        // underlay. Keep that explicit fixture domain; the independent model
        // remains unchanged (generated x=0..269, y=30).
        crate::LayoutStyle {
            min_width: Some(openapp_style::Dimension::Px(300.0)),
            min_height: Some(openapp_style::Dimension::Px(100.0)),
            ..Default::default()
        }
    }
}

struct Model {
    first: bool,
    a: CursorIcon,
    b: CursorIcon,
    seam: f32,
    width: f32,
    cover: bool,
    alive: bool,
    position: Option<Point>,
    authority: bool,
    hidden: bool,
    hold: bool,
}
impl Model {
    fn fresh_cursor(&self) -> Option<CursorIcon> {
        let p = self.position.filter(|_| self.authority && !self.hidden)?;
        Some(if self.hold && self.alive {
            CursorIcon::EwResize
        } else if self.cover {
            CursorIcon::Crosshair
        } else if self.alive
            && p.x >= 0.0
            && p.x < self.width
            && p.y >= 0.0
            && p.y < 100.0
            && p.x < self.seam
        {
            if self.first {
                self.a
            } else {
                self.b
            }
        } else {
            CursorIcon::Default
        })
    }
}
struct Window {
    runtime: Runtime,
    root: WidgetId,
    inputs: Inputs,
    cover: Signal<bool>,
    model: Model,
    calls: Rc<RefCell<Vec<CursorIcon>>>,
    epoch: u64,
    overlays: bool,
}
impl Window {
    fn new(id: u64, shared: &Signal<CursorIcon>, overlays: bool) -> Self {
        let mut runtime = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(id).unwrap()));
        let (inputs, cover) = runtime.scope_run(|| {
            (
                Inputs {
                    first: Signal::new(true),
                    a: shared.clone(),
                    b: Signal::new(CursorIcon::Wait),
                    seam: Signal::new(90.0),
                },
                Signal::new(false),
            )
        });
        let (root, _) = runtime.arena_mut().insert_dyn(Box::new(Region {
            inputs: inputs.clone(),
            prepared: Cell::new(-1.0),
        }));
        runtime.set_root(root);
        if overlays {
            let source = cover.clone();
            runtime.install_detached(crate::OverlayOrigin::Window, move || Cover(source));
        }
        runtime.layout(Size {
            width: 200.0,
            height: 100.0,
        });
        let calls = Rc::new(RefCell::new(Vec::new()));
        let sink = calls.clone();
        runtime.bind_window_sink(std::rc::Rc::new(
            crate::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| sink.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    crate::test_support::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        let model = Model {
            first: true,
            a: CursorIcon::Pointer,
            b: CursorIcon::Wait,
            seam: 90.0,
            width: 200.0,
            cover: false,
            alive: true,
            position: Some(Point::new(40.0, 30.0)),
            authority: true,
            hidden: false,
            hold: false,
        };
        let mut this = Self {
            runtime,
            root,
            inputs,
            cover,
            model,
            calls,
            epoch: 1,
            overlays,
        };
        this.publish_facts();
        this
    }
    fn publish_facts(&mut self) {
        self.runtime.pointer_facts_changed(
            PointerFacts::default()
                .with_position(self.model.position)
                .with_present(self.model.position.is_some())
                .with_authority(self.model.authority)
                .with_generation(self.epoch),
        );
    }
    fn change(&mut self, op: u64, value: u64) {
        let icons = [
            CursorIcon::Pointer,
            CursorIcon::Wait,
            CursorIcon::IBeam,
            CursorIcon::Default,
        ];
        match op {
            0 => {
                self.model.a = icons[value as usize % 4];
                self.inputs.a.set(self.model.a);
            }
            1 => {
                self.model.b = icons[value as usize % 4];
                self.inputs.b.set(self.model.b);
            }
            2 => {
                self.model.first = !self.model.first;
                self.inputs.first.set(self.model.first);
            }
            3 => {
                self.model.seam = (value % 230) as f32;
                self.inputs.seam.set(self.model.seam);
            }
            4 if self.overlays => {
                self.model.cover = !self.model.cover;
                self.cover.set(self.model.cover);
            }
            4 => {}
            5 => {
                self.model.width = 40.0 + (value % 240) as f32;
                self.runtime.layout(Size {
                    width: self.model.width,
                    height: 100.0,
                });
            }
            6 => {
                self.model.position = Some(Point::new((value % 270) as f32, 30.0));
                self.publish_facts();
            }
            7 => {
                self.model.authority = !self.model.authority;
                self.epoch += 1;
                self.publish_facts();
            }
            8 => {
                self.model.hidden = !self.model.hidden;
                self.runtime.set_occluded(self.model.hidden);
            }
            9 => {
                self.model.position = if self.model.position.is_some() {
                    None
                } else {
                    Some(Point::ZERO)
                };
                self.epoch += 1;
                self.publish_facts();
            }
            10 => {
                self.runtime.remove_widget(self.root);
                self.model.alive = false;
                self.model.hold = false;
            }
            11 => {
                let (root, _) = self.runtime.arena_mut().insert_dyn(Box::new(Region {
                    inputs: self.inputs.clone(),
                    prepared: Cell::new(-1.0),
                }));
                self.runtime.set_root(root);
                self.root = root;
                self.model.alive = true;
                self.model.hold = false;
                self.runtime.layout(Size {
                    width: self.model.width,
                    height: 100.0,
                });
            }
            12 => {
                if let Some(pos) = self.model.position.filter(|p| {
                    self.model.alive
                        && self.model.authority
                        && !self.model.hidden
                        && !self.model.cover
                        && p.x < self.model.width
                        && p.x < self.model.seam
                }) {
                    self.runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    self.model.hold = true;
                }
            }
            13 => {
                self.runtime
                    .pointer_released_without_position(MouseButton::Left);
                self.model.hold = false;
            }
            14 => {
                self.runtime.dispatch_event(&UiEvent::FocusLost);
                self.model.hold = false;
            }
            _ => unreachable!(),
        }
    }
    fn verify(&mut self, seed: u64, step: usize) {
        let before = self.calls.borrow().len();
        self.runtime.reconcile_pointer();
        match self.model.fresh_cursor() {
            Some(expected) => {
                assert_eq!(
                    self.runtime.last_resolved_cursor(),
                    expected,
                    "seed={seed} step={step}"
                );
                assert_eq!(
                    self.calls.borrow().last(),
                    Some(&expected),
                    "native sink seed={seed} step={step}"
                );
            }
            None => assert_eq!(
                self.calls.borrow().len(),
                before,
                "ineligible window called OS seed={seed} step={step}"
            ),
        }
        let after = self.calls.borrow().len();
        self.runtime.reconcile_pointer();
        assert_eq!(
            self.calls.borrow().len(),
            after,
            "unchanged result must dedup seed={seed} step={step}"
        );
    }
}
#[test]
fn interleaved_windows_match_fresh_reference_across_transition_sequences() {
    on_main(|| {
        for seed in 1..=16_u64 {
            let shared = Signal::new(CursorIcon::Pointer);
            let mut windows = [
                Window::new(101, &shared, seed % 2 == 0),
                Window::new(102, &shared, seed % 2 == 0),
            ];
            windows[0].change(12, 0);
            windows[0].verify(seed, 0);
            let mut random = seed;
            for step in 0..192 {
                random = random
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let owner = ((random >> 32) & 1) as usize;
                let op = if step < 15 {
                    step as u64
                } else {
                    (random >> 16) % 15
                };
                windows[owner].change(op, random >> 40);
                if op == 0 {
                    windows[1 - owner].model.a = windows[owner].model.a;
                }
                // Alternate service order; updates in one owner must not consume
                // pending observations from another owner with colliding IDs.
                windows[1 - owner].verify(seed, step);
                windows[owner].verify(seed, step);
            }
        }
    });
}
