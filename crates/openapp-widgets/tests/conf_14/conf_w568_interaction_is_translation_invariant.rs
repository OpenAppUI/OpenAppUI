//! **A widget answers a pointer gesture the same wherever it sits** (card
//! `w5-68` (d)).
//!
//! Dispatch hands `handle` the pointer in the recipient's COMMITTED-BOUNDS
//! space (G12). A widget that hit-tests its prepared interaction geometry in a
//! LOCAL space (origin zero) answers correctly only at the window origin:
//! placed anywhere else, a press one hot-spot-offset into the window grabs
//! the hot spot, and the real hot spot is dead. Found through the DevTools
//! accessibility workspace, where a `SplitView` at x = 174 swallowed a row
//! click at x = 346 as a seam drag (its local seam: 344). The prepared
//! interaction geometry has been local since b46801d00 (09-09).
//!
//! The sweep needs no per-widget hot spots: it is the invariant itself. Every
//! roster widget (plus the split and sheet widgets the roster lacks) is
//! mounted twice in the same box — once at the window origin, once offset —
//! and receives the SAME sequence of press-drag-release gestures at the SAME
//! points relative to its box. After every gesture the two must agree: the
//! press's result, the open popups, and the pixels of the box. Whatever the
//! widget's hot spots are (seams, thumbs, tabs, cells, days), a local-space
//! hit test breaks the agreement at the first gesture that touches one.
//!
//! A grid misses the NARROW hot spots (a column divider is a few pixels
//! wide), so the gestures also land on every resize affordance the widget
//! advertises through `cursor_icon` — the band where it promises a drag.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use crate::common::on_main;
use crate::observed_translation_app::TranslationApp;
use crate::style_support::roster::roster;
use openapp_geo::{Point, Rect, Size};
use openapp_platform::{headless::HeadlessHarness, Modifiers, MouseButton, WindowId};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer_of};

/// Room for a widget wider or taller than its box at the offset placement.
const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};
const BOX: Size = Size {
    width: 300.0,
    height: 200.0,
};
/// The offset placement: whole logical pixels, so nothing re-rasterizes.
const OFFSET: Point = openapp_geo::space::Point::new(150.0, 110.0);

/// Differing pixels (per-channel sum > 24) tolerated per comparison.
const PIXEL_SLACK: usize = 8;

type Build = fn() -> Box<dyn Widget>;

/// The widgets with a pointer hot spot the shared roster does not carry.
fn extras() -> Vec<(&'static str, Build)> {
    vec![
        ("SplitView", || {
            Box::new(Sizable::fill(openapp_widgets::Splitter::new_boxed(vec![
                (openapp_widgets::text("leading")).into_boxed_widget(),
                (openapp_widgets::text("trailing")).into_boxed_widget(),
            ])))
        }),
        ("SheetView", || {
            let model = openapp_model::SparseGridModel::new();
            model.set_cell(
                openapp_model::CellAddr::new(1, 1),
                openapp_model::CellContent::Value(openapp_model::CellValue::Int(42)),
            );
            Box::new(Sizable::fill(openapp_widgets::sheet_view(model)))
        }),
    ]
}

/// Where the box sits: at the window origin, offset, or offset INSIDE a
/// scrolled parent (the same window position as `Offset`, reached through a
/// scroll translation — the committed-bounds space then differs from the
/// window by the scroll, and the one door must still answer).
#[derive(Clone, Copy, Debug)]
enum Placement {
    Origin,
    Offset,
    Scrolled,
}

/// The window's right / bottom band kept out of the comparison: a scrolled
/// parent draws its scroll bar there, over whatever reaches that far.
const EDGE: f32 = 24.0;

/// How far the scrolled placement's content scrolls.
const SCROLL: f32 = 260.0;

impl Placement {
    /// The box's top-left in the WINDOW.
    fn window_origin(self) -> Point {
        match self {
            Placement::Origin => openapp_geo::space::Point::new(0.0, 0.0),
            Placement::Offset | Placement::Scrolled => OFFSET,
        }
    }
}

// The harness owns and installs its clock.
fn activate<A: TranslationApp>(h: &HeadlessHarness<A>) {
    let _ = h.now();
}

fn boxed(build: Build) -> openapp_widgets::Container {
    container()
        .width(BOX.width)
        .height(BOX.height)
        .body(build())
}

/// Mount `build` at `placement` on a synthetic clock anchored at `base`:
/// both placements of one comparison share the base, so an animation (a
/// spinner's phase, an indicator's slide) is at the same time in both.
fn mount(
    build: Build,
    placement: Placement,
    base: std::time::Instant,
) -> HeadlessHarness<WidgetApp> {
    mount_as(build, placement, base, |app, _| app)
}

fn mount_as<A: TranslationApp>(
    build: Build,
    placement: Placement,
    base: std::time::Instant,
    wrap: impl FnOnce(WidgetApp, Placement) -> A,
) -> HeadlessHarness<A> {
    // The build and the harness anchor at `base` (card w6-06a: through the
    // one clock owner; the harness never anchors behind an installed clock).
    let anchor = openapp_platform::clock_scope::ClockOwner::new();
    anchor.set(base);
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let controller = openapp_widgets::ScrollController::new();
    let scroller = controller.clone();
    let app = WidgetApp::new(move || {
        let at = placement.window_origin();
        match placement {
            Placement::Origin | Placement::Offset => WidgetApp::root(
                column()
                    .child(spacer_of(at.y))
                    .child(row().child(spacer_of(at.x)).child(boxed(build))),
            ),
            Placement::Scrolled => WidgetApp::root(
                openapp_widgets::scroll_area(
                    column()
                        .child(spacer_of(SCROLL + at.y))
                        .child(row().child(spacer_of(at.x)).child(boxed(build)))
                        .child(spacer_of(WIN.height)),
                )
                .with_controller(scroller.clone()),
            ),
        }
    });
    let mut h = HeadlessHarness::new(wrap(app, placement), WIN);
    drop(anchor);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if let Placement::Scrolled = placement {
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL));
    }
    // Every placement sees the same number of frames (animated widgets —
    // a toast's entrance, a caret's blink — must be in the same phase).
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The widget under test in WINDOW space: its committed rect's offset from
/// the box container it sits in, placed at the box's window origin.
fn widget_rect<A: TranslationApp>(
    h: &mut HeadlessHarness<A>,
    placement: Placement,
) -> Option<Rect> {
    let rt = h
        .app_mut()
        .widget_app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let mut stack = vec![rt.root()?];
    while let Some(node) = stack.pop() {
        let mut kids = Vec::new();
        arena.get(node)?.children(&mut kids);
        let r = bounds.get(node);
        let is_box = arena
            .get(node)
            .is_some_and(|w| w.type_name() == "Container")
            && r.is_some_and(|r| r.size == BOX);
        if is_box {
            let (b, w) = (r?, bounds.get(*kids.first()?)?);
            let at = placement.window_origin();
            return Some(openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    at.x + (w.origin.x - b.origin.x),
                    at.y + (w.origin.y - b.origin.y),
                ),
                size: w.size,
            });
        }
        stack.extend(kids);
    }
    None
}

fn popups<A: TranslationApp>(h: &mut HeadlessHarness<A>) -> usize {
    h.app()
        .widget_app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// The widget's advertised resize affordances inside `seen`, relative to its
/// rect — every band where the widget or a descendant answers `cursor_icon`
/// with a resize cursor, one point per band. Read at the ORIGIN placement
/// (committed bounds = window space there).
fn affordances<A: TranslationApp>(h: &mut HeadlessHarness<A>, seen: Size) -> Vec<Point> {
    let rt = h
        .app_mut()
        .widget_app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let Some(widget) = rt.root().and_then(|root| {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let mut kids = Vec::new();
            arena.get(node)?.children(&mut kids);
            let is_box = arena
                .get(node)
                .is_some_and(|w| w.type_name() == "Container")
                && bounds.get(node).is_some_and(|r| r.size == BOX);
            if is_box {
                return kids.first().copied();
            }
            stack.extend(kids);
        }
        None
    }) else {
        return Vec::new();
    };
    let Some(origin) = bounds.get(widget).map(|r| r.origin) else {
        return Vec::new();
    };
    let mut subtree = Vec::new();
    let mut stack = vec![widget];
    while let Some(node) = stack.pop() {
        if let (Some(w), Some(r)) = (arena.get(node), bounds.get(node)) {
            subtree.push((w, r));
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
    }
    let mut found: Vec<Point> = Vec::new();
    let mut y = 1.0;
    while y < seen.height {
        let mut x = 1.0;
        while x < seen.width {
            let at = openapp_geo::space::Point::new(origin.x + x, origin.y + y);
            let resize = subtree.iter().any(|(w, r)| {
                r.contains(at)
                    && w.cursor_icon(openapp_geo::space::Point::new(
                        at.x - r.origin.x,
                        at.y - r.origin.y,
                    ))
                    .is_some_and(|icon| format!("{icon:?}").contains("Resize"))
            });
            let near = found
                .iter()
                .any(|f| (f.x - x).abs() < 16.0 && (f.y - y).abs() < 16.0);
            if resize && !near {
                found.push(openapp_geo::space::Point::new(x, y));
            }
            x += 2.0;
        }
        y += 2.0;
    }
    found
}

/// One press-drag-release gesture at `p` (widget-relative), the widget at `at`.
fn gesture<A: TranslationApp>(h: &mut HeadlessHarness<A>, at: Point, p: Point) -> String {
    activate(h);
    let down = openapp_geo::space::Point::new(at.x + p.x, at.y + p.y);
    let up = openapp_geo::space::Point::new(down.x + 18.0, down.y + 6.0);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: down,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let result = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: down,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: up,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: up,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    // Both placements advance the SAME synthetic time from the same base,
    // long enough that a finite transition the gesture started (a segmented
    // indicator slide, a toggle's knob) is at rest when the pixels are
    // compared, and a continuous one (a spinner) is at the same phase.
    h.advance(std::time::Duration::from_millis(400));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    format!("{result:?}")
}

/// How a widget fared: agreeing everywhere, the first disagreement, or not
/// placed by its box at all (a window-anchored overlay).
enum Outcome {
    Agrees,
    Diverges(String),
    WindowAnchored,
}

#[path = "../support/translation_checkpoint.rs"]
mod checkpoint;
use crate::style_support::roster::CanonicalOutlineRecipe;
use checkpoint::{pixel_difference, translation_checkpoint};

/// Play the same gestures with sequential owners; compare every recorded checkpoint.
fn compare(build: Build, placement: Placement, outline: Option<CanonicalOutlineRecipe>) -> Outcome {
    match outline {
        None => compare_as(build, placement, |app, _| app),
        Some(recipe) => compare_as(build, placement, move |app, at| {
            checkpoint::observe(app, recipe, at)
        }),
    }
}

fn compare_as<A: TranslationApp>(
    build: Build,
    placement: Placement,
    wrap: impl Fn(WidgetApp, Placement) -> A + Copy,
) -> Outcome {
    // A base ahead of the wall clock, so both harnesses anchor at it (a new
    // harness never anchors behind the current override or wall time).
    let base = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    // Probe the actual translated allocation before choosing the common
    // crop. Retire this MAIN owner before mounting the reference runtime.
    let placed_allocation = {
        let mut probe = mount_as(build, placement, base, wrap);
        widget_rect(&mut probe, placement)
    };
    let mut a = mount_as(build, Placement::Origin, base, wrap);
    let (Some(ra), Some(rb)) = (widget_rect(&mut a, Placement::Origin), placed_allocation) else {
        return Outcome::Diverges("the widget has no committed rect".to_string());
    };
    if (rb.origin.x - ra.origin.x - OFFSET.x).abs() > 0.01
        || (rb.origin.y - ra.origin.y - OFFSET.y).abs() > 0.01
        || (ra.size.width - rb.size.width).abs() > 0.01
        || (ra.size.height - rb.size.height).abs() > 0.01
    {
        return Outcome::WindowAnchored;
    }
    // The part of the widget visible in BOTH placements (a widget may be
    // larger than its box; the offset one may reach past the window edge):
    // the gestures land in it and its pixels are compared.
    let seen = Size {
        width: ra.size.width.min(WIN.width - rb.origin.x - EDGE),
        height: ra.size.height.min(WIN.height - rb.origin.y - EDGE),
    };
    let (ra, rb) = (
        openapp_geo::space::Rect {
            origin: ra.origin,
            size: seen,
        },
        openapp_geo::space::Rect {
            origin: rb.origin,
            size: seen,
        },
    );
    let mut points: Vec<Point> = [0.25, 0.5, 0.75]
        .iter()
        .flat_map(|fy| {
            [0.1, 0.3, 0.5, 0.7, 0.9].map(|fx| {
                openapp_geo::space::Point::new(
                    (seen.width * fx).round(),
                    (seen.height * fy).round(),
                )
            })
        })
        .collect();
    points.extend(affordances(&mut a, seen));
    let mut reference = Vec::with_capacity(points.len());
    for &p in &points {
        match translation_checkpoint(&mut a, ra, p, base) {
            Ok(checkpoint) => reference.push(checkpoint),
            Err(error) => return Outcome::Diverges(error),
        }
    }
    // Separate MAIN lifetimes: no live owner can consume or retire another
    // comparison runtime's subscriptions and queued invalidations.
    drop(a);
    let mut b = mount_as(build, placement, base, wrap);
    if widget_rect(&mut b, placement) != placed_allocation {
        return Outcome::Diverges(
            "the widget allocation changed between identical placement mounts".to_string(),
        );
    }
    for (p, expected) in points.into_iter().zip(reference) {
        let actual = match translation_checkpoint(&mut b, rb, p, base) {
            Ok(checkpoint) => checkpoint,
            Err(error) => return Outcome::Diverges(error),
        };
        if expected.elapsed != actual.elapsed {
            return Outcome::Diverges(
                "the gesture checkpoints have different synthetic times".to_string(),
            );
        }
        let differing = match pixel_difference(&expected, &actual) {
            Ok(count) => count,
            Err(error) => return Outcome::Diverges(error),
        };
        let (resa, resb) = (expected.result, actual.result);
        let (pa, pb) = (expected.popups, actual.popups);
        // The message names only WHAT differed (stable across runs, so a
        // registered red diffs by its message line), not by how much.
        let differed: Vec<&str> = [
            (resa != resb, "result"),
            (pa != pb, "popups"),
            (differing > PIXEL_SLACK, "pixels"),
        ]
        .into_iter()
        .filter_map(|(d, what)| d.then_some(what))
        .collect();
        if !differed.is_empty() {
            return Outcome::Diverges(format!(
                "{placement:?}: after a press-drag at ({}, {}) of its rect, its {} differ \
                 from the origin placement's",
                p.x,
                p.y,
                differed.join(" + ")
            ));
        }
    }
    Outcome::Agrees
}

/// Presentation comes from the shared typed fixture contract, not a second
/// name/count registry. Every declared presentation also has to prove its
/// actual mounted root is independent of all three inline host placements.
fn assert_presented_root_stays_window_anchored(build: Build, observed: &'static str) {
    let base = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    let mut reference = None;
    for placement in [Placement::Origin, Placement::Offset, Placement::Scrolled] {
        let mut h = mount(build, placement, base);
        let rect = crate::style_support::new_fixture_support::prepare(
            &mut h,
            crate::style_support::new_fixture_support::Contract::Presented { observed },
            observed,
        )
        .unwrap_or_else(|error| panic!("{observed}/{placement:?}: {error}"))
        .expect("presented contract must observe its actual root");
        assert!(
            rect.size.width > 0.0 && rect.size.height > 0.0,
            "presented root must have real geometry"
        );
        if let Some(before) = reference {
            assert_eq!(rect,before,"{observed}/{placement:?}: presentation must not inherit inline host translation or scroll");
        }
        reference = Some(rect);
    }
}

#[test]
fn every_roster_widget_answers_a_gesture_the_same_at_any_placement() {
    on_main(|| {
        use crate::style_support::new_fixture_support::Contract;
        let mut cases: Vec<(
            &str,
            Build,
            Option<&'static str>,
            Option<CanonicalOutlineRecipe>,
        )> = roster()
            .into_iter()
            .map(|c| {
                let presented = match c.fixture_contract {
                    Contract::Presented { observed } => Some(observed),
                    _ => None,
                };
                (c.name, c.build, presented, c.canonical_outline)
            })
            .collect();
        cases.extend(
            extras()
                .into_iter()
                .map(|(name, build)| (name, build, None, None)),
        );
        let expected_anchored: Vec<_> = cases
            .iter()
            .filter_map(|(name, _, presented, _)| presented.map(|_| *name))
            .collect();
        let mut findings = Vec::new();
        let mut anchored = Vec::new();
        for (name, build, presented, outline) in cases {
            if let Some(observed) = presented {
                assert_presented_root_stays_window_anchored(build, observed);
            }
            for placement in [Placement::Offset, Placement::Scrolled] {
                match compare(build, placement, outline) {
                    Outcome::Agrees => {}
                    Outcome::Diverges(d) => findings.push(format!("{name}: {d}")),
                    Outcome::WindowAnchored => {
                        if !anchored.contains(&name) {
                            anchored.push(name);
                        }
                    }
                }
            }
        }
        assert_eq!(
            anchored, expected_anchored,
            "the roster members whose rect does not move with their box"
        );
        assert!(
            findings.is_empty(),
            "placed away from the window origin, these widgets answer a pointer gesture \
             differently — their interaction geometry is hit-tested in a LOCAL space while the \
             event arrives in the committed-bounds space:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn form_dialog_is_a_real_window_presentation_and_its_field_works_at_every_host_placement() {
    on_main(|| {
        let case = roster()
            .into_iter()
            .find(|case| case.type_name == "FormDialog")
            .expect("source-reconciled FormDialog fixture");
        let crate::style_support::new_fixture_support::Contract::Presented { observed } =
            case.fixture_contract
        else {
            panic!("FormDialog must declare its actual presentation contract")
        };
        assert_presented_root_stays_window_anchored(case.build, observed);
        let base = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        for placement in [Placement::Origin, Placement::Offset, Placement::Scrolled] {
            let mut h = mount(case.build, placement, base);
            activate(&h);
            let field = |h: &HeadlessHarness<WidgetApp>| {
                let fields = h
                    .find(openapp_platform::query::Query::label("Enabled"))
                    .into_ax()
                    .into_iter()
                    .filter(|hit| hit.node.state.checked.is_some())
                    .collect::<Vec<_>>();
                assert_eq!(
                    fields.len(),
                    1,
                    "real FormFields toggle must be uniquely published"
                );
                fields.into_iter().next().unwrap()
            };
            let before = field(&h);
            assert_eq!(
                before.node.state.checked,
                Some(openapp_widget::AxToggle::On)
            );
            let rect = before.bounds.expect("actual toggle native geometry");
            let point = Point::new(
                rect.origin.x + rect.size.width * 0.5,
                rect.origin.y + rect.size.height * 0.5,
            );
            let _ = h.click_at(point);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                field(&h).node.state.checked,
                Some(openapp_widget::AxToggle::Off),
                "FormDialog/{placement:?}: actual pointer toggles the presented field"
            );
        }
    });
}

#[test]
fn spinner_translation_preserves_phase_and_pixels_at_all_placements() {
    on_main(|| {
        let case = roster()
            .into_iter()
            .find(|case| case.name == "ProgressSpinner")
            .expect("canonical spinner fixture remains in the full roster");
        for placement in [Placement::Offset, Placement::Scrolled] {
            match compare(case.build, placement, case.canonical_outline) {
                Outcome::Agrees => {}
                Outcome::Diverges(reason) => panic!("{reason}"),
                Outcome::WindowAnchored => panic!("spinner must move with its host"),
            }
        }
    });
}
