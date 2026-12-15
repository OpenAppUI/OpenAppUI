//! **w5-144 — a change that reaches a node's descendants repaints everything
//! they paint, including what they paint outside the node's box.**
//!
//! Measured on `2524a3b5e`: a theme scope that wraps exactly a focused text
//! field flips dark → light, and the woken frame's damage is the scope's own
//! box. The field's focus ring sits 5 px OUTSIDE that box (its
//! `paint_overflow`), so the ring band keeps the old look — 980 px against the
//! single composite of the new state.
//!
//! `compute_damage_set` contributes a dirty node's own
//! `bounds_prev ∪ bounds`, inflated by the node's OWN `paint_overflow`. That
//! covers a change of the node's own look. A change that moves its
//! DESCENDANTS' pixels (a theme scope's flip, a group-opacity change, an
//! inherited style override, a transform change) needs what the subtree
//! paints: every descendant's bounds inflated by ITS OWN overflow.
//!
//! One row per such cause, each hosting a focused text field (the ring is the
//! descendant ink outside the host's box). The reference is the single
//! composite of the state (the root marked paint-dirty, one frame). The roster
//! is closed both ways against the causes `compute_damage_set` names
//! (`the_roster_is_the_census_of_descendant_reaching_causes`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::{Affine, Rect, Size, WidgetId};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{Theme, ThemeSpec};
use openapp_text::EditHistory;
use openapp_widget::{
    ChildSlot, Mapping, MappingValue, PaintCtx, Renderable, Sizable as _, StructuralChildPlacement,
    StructuralPlacement, StyleProps, Styled as _, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};
use openapp_widgets::*;

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 200.0,
};
const INSET: f32 = 40.0;
const FIELD_WIDTH: f32 = 200.0;

/// A pass-through host whose child transform follows a signal (the transform
/// cause; no shipped widget exposes one outside a reorder drag).
struct Shifted {
    child: ChildSlot,
    dy: Signal<f32>,
}

impl Renderable for Shifted {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // `.get()` under the paint guard: a change paint-dirties this node.
        let _ = self.dy.get();
    }
}

impl Widget for Shifted {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Shifted"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    fn mapping(&self) -> Mapping {
        Mapping::new().transform(
            MappingValue::<f32>::from(self.dy.clone()).map(|y| Affine::translate(0.0, y)),
        )
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.child.id()))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        self.child.id()?;
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let id = self.child.id()?;
        Some(
            StructuralPlacement::new(vec![StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: own_solved_size,
                },
            )])
            .with_own_size(own_solved_size),
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

fn field() -> Box<dyn Widget> {
    Box::new(
        text_field(EditHistory::new(openapp_text::GapBuffer::from("typed")))
            .build()
            .width(FIELD_WIDTH),
    )
}

/// One cause: a host around the focused field, and the change it makes.
struct Case {
    name: &'static str,
    /// The cause's name in `compute_damage_set` (the census key).
    cause: &'static str,
    /// The host's type name (found as the field's nearest enclosing node).
    host: &'static str,
    /// Builds the host around `field()`, returning it and the change to apply.
    build: fn() -> (Box<dyn Widget>, Change),
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "theme scope flip (dark → light)",
            cause: "ThemeScope",
            host: "ThemeScope",
            build: || {
                let spec = Signal::new(ThemeSpec::dark());
                let s = spec.clone();
                (
                    Box::new(with_theme(spec, field())),
                    Box::new(move || s.set(ThemeSpec::light())),
                )
            },
        },
        Case {
            name: "group opacity change (1.0 → 0.4)",
            cause: "GroupOpacity",
            host: "Container",
            build: || {
                let alpha = Signal::new(1.0_f32);
                let a = alpha.clone();
                (
                    Box::new(container().opacity(alpha).body(field())),
                    Box::new(move || a.set(0.4)),
                )
            },
        },
        Case {
            // At 30 px the field (47 px) outgrows the fixture's 40 px row, so
            // its ring leaves the host's box.
            name: "inherited font size override change (13 → 30)",
            cause: "InheritedOverride",
            host: "Container",
            build: || {
                let size = Signal::new(13.0_f32);
                let s = size.clone();
                (
                    Box::new(container().font_size(size).body(field())),
                    Box::new(move || s.set(30.0)),
                )
            },
        },
        Case {
            name: "transform change (dy 0 → 12)",
            cause: "TransformChange",
            host: "Shifted",
            build: || {
                let dy = Signal::new(0.0_f32);
                let d = dy.clone();
                (
                    Box::new(Shifted {
                        child: ChildSlot::deferred(field()),
                        dy,
                    }),
                    Box::new(move || d.set(12.0)),
                )
            },
        },
    ]
}

type Change = Box<dyn FnOnce()>;

/// The host (built inside the app's build session) in a Row next to an inset
/// spacer, the field focused; returns the harness and the host's change.
fn mount(build: fn() -> (Box<dyn Widget>, Change)) -> (HeadlessHarness<WidgetApp>, Change) {
    let change: Rc<RefCell<Option<Change>>> = Rc::default();
    let slot = change.clone();
    let app = WidgetApp::new(move || {
        let (host, change) = build();
        *slot.borrow_mut() = Some(change);
        WidgetApp::root(
            column()
                .child(spacer_of(INSET))
                .child(openapp_widgets::row().child(spacer_of(INSET)).child(host))
                .child(spacer_of(INSET)),
        )
    });
    let mut app = app;
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5144"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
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
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let change = change.borrow_mut().take().expect("the build ran");
    (h, change)
}

fn field_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .find(openapp_platform::query::Query::type_name("TextField"))[0]
}

/// The smallest node of the host's type whose box contains the field's.
fn host_box(h: &HeadlessHarness<WidgetApp>, host: &str) -> Option<Rect> {
    let f = h.widget_bounds(field_id(h))?;
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.find(openapp_platform::query::Query::type_name(host))
        .into_iter()
        .filter_map(|id| h.widget_bounds(id))
        .filter(|r| {
            r.origin.x <= f.origin.x + 0.5
                && r.origin.y <= f.origin.y + 0.5
                && r.origin.x + r.size.width + 0.5 >= f.origin.x + f.size.width
                && r.origin.y + r.size.height + 0.5 >= f.origin.y + f.size.height
        })
        .min_by(|a, b| (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height)))
}

/// The single composite of the current state: one frame of whole-window damage.
fn composite(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    let marked = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .mark_root_paint_dirty_window_scoped();
    assert!(marked, "the single composite needs a root");
    let _ = h.tick();
    h.framebuffer_rgba()
}

fn inside(r: &Rect, x: usize, y: usize) -> bool {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    px >= r.origin.x
        && px < r.origin.x + r.size.width
        && py >= r.origin.y
        && py < r.origin.y + r.size.height
}

/// Pixels that differ, as (x, y), optionally only those outside every box in `outside`.
fn differing(a: &[u8], b: &[u8], outside: &[Rect]) -> Vec<(usize, usize)> {
    let w = WIN.width as usize;
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .enumerate()
        .filter(|(_, (p, q))| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .map(|(i, _)| (i % w, i / w))
        .filter(|&(x, y)| !outside.iter().any(|r| inside(r, x, y)))
        .collect()
}

fn bbox(pts: &[(usize, usize)]) -> String {
    let x0 = pts.iter().map(|p| p.0).min().unwrap_or(0);
    let y0 = pts.iter().map(|p| p.1).min().unwrap_or(0);
    let x1 = pts.iter().map(|p| p.0).max().unwrap_or(0);
    let y1 = pts.iter().map(|p| p.1).max().unwrap_or(0);
    format!("({x0},{y0})-({x1},{y1})")
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L8; kind=finding; mechanism=for every cause compute_damage_set knows that moves a node's DESCENDANTS' pixels (theme scope flip, group opacity, inherited override, transform), a host around a FOCUSED text field (its ring paints outside the host's box) changes: the ONE woken frame equals the state's single composite; RED before w5-144 for the theme scope (no descendant walk) and group opacity (the walk omitted the descendants' own overflow)
#[test]
fn a_change_that_reaches_descendants_repaints_their_overflow() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::test_font::install_test_font();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let _g = force_system_theme_for_test(Theme::dark());
        let mut failures = Vec::new();
        for case in cases() {
            let (mut h, change) = mount(case.build);
            // Precondition: the field holds focus (its ring is the ink outside the box).
            assert_eq!(
                h.focused_widget(),
                Some(field_id(&h)),
                "{}: precondition — the field is not focused",
                case.name
            );
            let Some(box_before) = host_box(&h, case.host) else {
                failures.push(format!(
                    "{}: precondition — no {} encloses the field",
                    case.name, case.host
                ));
                continue;
            };
            let before = composite(&mut h);
            change();
            let _ = h.app_mut().about_to_wait();
            let _ = h.tick();
            let frame = h.framebuffer_rgba();
            let box_after = host_box(&h, case.host).unwrap_or(box_before);
            let reference = composite(&mut h);
            // Precondition: the change moves pixels OUTSIDE the host's box.
            let moved = differing(&before, &reference, &[box_before, box_after]);
            if moved.is_empty() {
                failures.push(format!(
                    "{}: precondition — the change moves no pixel outside the host's box",
                    case.name
                ));
                continue;
            }
            let stale = differing(&frame, &reference, &[]);
            if !stale.is_empty() {
                failures.push(format!(
                    "{}: the woken frame differs from its single composite by {} px, bbox {} (host box {:?})",
                    case.name,
                    stale.len(),
                    bbox(&stale),
                    box_after
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-144] a change that reaches a node's descendants leaves their overflow stale:\n{}",
            failures.join("\n")
        );
    });
}

/// The causes `compute_damage_set` names: the variants of `DescendantReach`
/// (the one subtree walk's gate) and every other `contribute_*_descendants`
/// walk (the transform keeps its own two-frame walk).
fn census() -> BTreeSet<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/runtime.rs");
    let src = std::fs::read_to_string(&path).expect("read runtime.rs");
    let mut found = BTreeSet::new();
    if let Some(start) = src.find("enum DescendantReach {") {
        let body = &src[start + "enum DescendantReach {".len()..];
        let body = &body[..body.find('}').expect("DescendantReach closes")];
        for line in xtask::walk::lex(body)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            found.insert(line.trim_end_matches(',').to_string());
        }
    }
    for (i, _) in src.match_indices("fn contribute_") {
        let rest = &src[i + "fn contribute_".len()..];
        let name = &rest[..rest.find('(').expect("fn has params")];
        let Some(stem) = name.strip_suffix("_descendants") else {
            continue;
        };
        if stem == "reached" {
            continue;
        }
        let camel: String = stem
            .split('_')
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                    .unwrap_or_default()
            })
            .collect();
        found.insert(camel);
    }
    found
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L8; kind=census; mechanism=the leg's causes equal the causes compute_damage_set names (the DescendantReach variants of the one subtree walk + every other contribute_*_descendants walk), both ways; RED before w5-144: the scope and group opacity had no named cause (the scope had no walk; opacity rode the inherited-override walk's gate)
#[test]
fn the_roster_is_the_census_of_descendant_reaching_causes() {
    let roster: BTreeSet<String> = cases().iter().map(|c| c.cause.to_string()).collect();
    let source = census();
    let unnamed: Vec<_> = roster.difference(&source).collect();
    let rowless: Vec<_> = source.difference(&roster).collect();
    assert!(
        unnamed.is_empty() && rowless.is_empty(),
        "[w5-144] the roster and the causes compute_damage_set names differ:\n  rows whose cause the source does not name: {unnamed:?}\n  causes without a row: {rowless:?}"
    );
}
