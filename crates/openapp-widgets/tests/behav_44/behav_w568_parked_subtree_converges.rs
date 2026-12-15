//! **Geometry preparation converges when a host parks a subtree** (card
//! `w5-68` (c)).
//!
//! A host that reports only its ACTIVE child through `children()` leaves the
//! other child in the arena — bounds, prepared-geometry key and parent link
//! intact — where no preparation walk reaches it. The convergence check used to
//! decide "in the tree" by the parent links, so one signal write to the parked
//! child (the DevTools workspace switch) made it count as invalidated on every
//! pass while no pass could re-prepare it: "widget geometry preparation did
//! not converge" (44 DevTools reds). The check now considers exactly the nodes
//! the walk visited — one walk — so the frame converges, and the parked child
//! is prepared again the moment it is active.
//!
//! The parked shape stays visible, not silent: an invalidated node the walk
//! cannot reach while its parent chain leads to the root is reported ONCE as
//! a `geometry::unreachable_invalidated` trace event ("a host is parking a
//! subtree — place it hidden"). A host that reports every child and places
//! the inactive one HIDDEN (the w3-16 / w3-32 shape) never trips it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_trace::TestSubscriber;
use openapp_widget::{
    OwnSize, PaintCtx, Renderable, SolvedChild, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
};
use openapp_widgets::{text, Orientation, Splitter};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

const EVENT: &str = "geometry::unreachable_invalidated";

/// A host of two children, one active. `parks` = report only the active one
/// (the retired shape); otherwise report both and place the inactive HIDDEN.
struct SwapHost {
    active: Signal<usize>,
    parks: bool,
    pending: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl SwapHost {
    fn active_id(&self) -> Option<WidgetId> {
        self.ids.get(self.active.get()).copied()
    }
}

impl Renderable for SwapHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SwapHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "SwapHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if self.parks {
            out.extend(self.active_id());
        } else {
            let _ = self.active.get();
            out.extend(self.ids.iter().copied());
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        _solved: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        let active = self.active_id()?;
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own,
        };
        let placed =
            |id: WidgetId| StructuralChildPlacement::new(id, rect).with_hidden(id != active);
        Some(StructuralPlacement::new(if self.parks {
            vec![placed(active)]
        } else {
            self.ids.iter().copied().map(placed).collect()
        }))
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in self.pending.drain(..) {
            let (id, _) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

/// A structural host of ONE child placed at the child's SOLVED size (the
/// DevTools Environment pane's shape: right-aligned intrinsic controls).
struct SolvedHost {
    pending: Option<Box<dyn Widget>>,
    id: Option<WidgetId>,
}

impl Renderable for SolvedHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SolvedHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "SolvedHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.id);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own: Size,
        solved: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        let child = solved.first()?;
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(
                child.id,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size: child.size,
                },
            ),
        ]))
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.pending.take() {
            self.id = Some(arena.insert_dyn(child).0);
        }
    }
}

fn split(sizes: Signal<Vec<f32>>) -> Box<dyn Widget> {
    Box::new(
        Splitter::new_boxed(vec![
            Box::new(text("left")) as Box<dyn Widget>,
            Box::new(text("right")) as Box<dyn Widget>,
        ])
        .orientation(Orientation::Horizontal)
        .sizes(sizes),
    )
}

/// Mount a host over two splitters; returns the harness, the active index and
/// the first splitter's weights.
fn mount(parks: bool) -> (HeadlessHarness<WidgetApp>, Signal<usize>, Signal<Vec<f32>>) {
    let active = Signal::new(0usize);
    let first = Signal::new(vec![0.5, 0.5]);
    let (a, f) = (active.clone(), first.clone());
    let built = Cell::new(false);
    let app = WidgetApp::new(move || {
        assert!(!built.replace(true), "built once");
        WidgetApp::root(SwapHost {
            active: a.clone(),
            parks,
            pending: vec![split(f.clone()), split(Signal::new(vec![0.5, 0.5]))],
            ids: Vec::new(),
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, active, first)
}

/// The left pane of the FIRST splitter, by its committed width.
fn first_left_width(h: &mut HeadlessHarness<WidgetApp>) -> Option<f32> {
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let splitter = *rt
        .find(openapp_platform::query::Query::type_name("Splitter"))
        .first()?;
    let mut kids = Vec::new();
    rt.arena().get(splitter)?.children(&mut kids);
    rt.bounds_for_test_support()
        .get(*kids.first()?)
        .map(|r| r.size.width)
}

#[test]
fn a_parked_subtree_invalidated_while_parked_does_not_stall_preparation() {
    on_main(|| {
        let (mut h, active, first) = mount(true);
        let before = first_left_width(&mut h).expect("the first splitter is laid out");
        let installed = TestSubscriber::install();
        // In ONE frame: park the first splitter and change what its geometry
        // reads (the DevTools workspace switch invalidates the workspace it
        // leaves in the same dispatch).
        first.set(vec![0.2, 0.8]);
        active.set(1);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        }));
        assert!(
            outcome.is_ok(),
            "a subtree invalidated while its host parks it must not stall geometry \
             preparation (the frame panicked)"
        );
        let warned = installed.subscriber().count_events_named(EVENT);
        drop(installed);
        assert_eq!(
            warned, 1,
            "the parked, invalidated subtree is reported exactly once as `{EVENT}`"
        );
        // Non-vacuity: active again, it is prepared with the new weights.
        active.set(0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = first_left_width(&mut h).expect("the first splitter is laid out");
        assert!(
            after < before - 20.0,
            "back in the tree, the first splitter re-splits by its new weights \
             (left pane {before} → {after})"
        );
    });
}

#[test]
fn a_host_that_places_the_inactive_child_hidden_never_warns() {
    on_main(|| {
        let (mut h, active, first) = mount(false);
        let installed = TestSubscriber::install();
        first.set(vec![0.2, 0.8]);
        active.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let warned = installed.subscriber().count_events_named(EVENT);
        drop(installed);
        assert_eq!(
            warned, 0,
            "a host that reports every child (the inactive one hidden) parks nothing"
        );
    });
}

/// A child placed HIDDEN from mount and shown later at the SAME rect lays
/// out its subtree (card `w5-68` (B)). A hidden node is `display: None`, so
/// nothing under it is solved. Two ways the reveal went wrong, found moving
/// the DevTools workspaces to hidden placement (the Environment workspace's
/// switches, sliders and segmented controls vanished):
///
/// - **flow** (a `row` of a label and a switch): shown at the rect it was
///   hidden at, the commit walk's prune (rect equal to the previous commit,
///   subtree clean) re-published the descendants from the previous commit —
///   where a never-shown subtree has none;
/// - **placed** (a host placing its child at the child's solved size, the
///   Environment pane's shape): while hidden, the host placed its child at the
///   zero it solved to, and that pin outlived the reveal.
#[test]
fn a_child_shown_after_mounting_hidden_lays_out_its_subtree() {
    on_main(|| {
        type Build = fn() -> Box<dyn Widget>;
        let shapes: [(&str, Build); 2] = [
            ("flow", || {
                Box::new(
                    openapp_widgets::row()
                        .child(text("label"))
                        .child(openapp_widgets::switch(Signal::new(false))),
                )
            }),
            ("placed", || {
                Box::new(SolvedHost {
                    pending: Some(Box::new(openapp_widgets::switch(Signal::new(false)))),
                    id: None,
                })
            }),
        ];
        for (shape, build) in shapes {
            let mut sizes = Vec::new();
            for (start, flip) in [(1usize, false), (0, true)] {
                let active = Signal::new(start);
                let a = active.clone();
                let app = WidgetApp::new(move || {
                    WidgetApp::root(SwapHost {
                        active: a.clone(),
                        parks: false,
                        pending: vec![Box::new(text("first")) as Box<dyn Widget>, build()],
                        ids: Vec::new(),
                    })
                });
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = WIN;
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if flip {
                    active.set(1);
                }
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let rt = h
                    .app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
                let switch = *rt
                    .find(openapp_platform::query::Query::type_name("Switch"))
                    .first()
                    .expect("the switch is mounted");
                sizes.push(rt.bounds_for_test_support().get(switch).map(|r| r.size));
            }
            assert!(
                sizes[0].is_some_and(|s| s.width > 0.0),
                "{shape}: control — shown from mount, the switch is laid out ({:?})",
                sizes[0]
            );
            assert_eq!(
                sizes[1], sizes[0],
                "{shape}: shown after mounting hidden, the switch is laid out exactly as when \
                 shown from mount"
            );
        }
    });
}
