//! **w5-150 — a layout-transparent wrapper IS its child's box.**
//!
//! A wrapper with no geometry of its own — a theme scope, a cross-fade, a
//! reactive branch, a menu-bar group, an attach wrapper — changes a cascade, a
//! subtree's identity or an input channel, never the layout: on its parent's
//! line the wrapped child takes the rect it takes bare, and the wrapper's own
//! rect is that rect (hit testing, a badge's anchor and damage all read the
//! wrapper's box).
//!
//! Measured on `28d463c3c` (child `container().width(180).height(260)`, window
//! 480×400):
//! - `ThemeScope` / `CrossFade` pin their stretched cross axis `Percent(1.0)`
//!   of the parent and re-stamp the child at their full box: in a row whose
//!   height its children give, the scope and its child collapse to a text
//!   sibling's 14 px; in a window-filling row the child is stretched to 400 and
//!   loses its declared 260.
//! - The pass-through wrappers leave the child where it sits bare but stretch
//!   their own box past it (a column: 480 wide around a 180-wide child) — a
//!   `BadgedWidget` then paints its badge at x ≈ 480, and a right-click beside
//!   the child opens the child's context menu.
//! - A `Stack` lays its children out on a flex row but answers no main axis for
//!   them, so a bare child's declared width loses to the fill family's grow
//!   (480, not 180).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::ContextMenuPolicy;
use openapp_platform_services::set_context_menu_policy;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, SelfAlign, Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, grid, row, stack, text, GridTrack};
use openapp_widgets::{WidgetBadge as _, WidgetContextMenu as _};

use crate::common::on_main;

const WINDOW: Size = Size {
    width: 480.0,
    height: 400.0,
};

/// The declared child's size.
const DECLARED: Size = Size {
    width: 180.0,
    height: 260.0,
};

/// A leaf with an intrinsic size and no declaration.
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W5150Leaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
}

/// The two children: one of declared size, one of intrinsic size.
#[derive(Clone, Copy, Debug)]
enum Child {
    Declared,
    Intrinsic,
    /// A column around the intrinsic leaf: a child that declares no size (the
    /// root exception's child).
    Column,
}

impl Child {
    fn build(self) -> Box<dyn Widget> {
        match self {
            Child::Declared => Box::new(
                container()
                    .width(Dimension::Px(DECLARED.width))
                    .height(Dimension::Px(DECLARED.height)),
            ),
            Child::Intrinsic => Box::new(Leaf),
            Child::Column => Box::new(column().child(Leaf)),
        }
    }
    fn type_name(self) -> &'static str {
        match self {
            Child::Declared => "Container",
            Child::Intrinsic => "W5150Leaf",
            Child::Column => "Column",
        }
    }
}

/// The parents: a window-filling row / column / stack, and a row / column whose
/// cross extent its children give (beside a small text sibling).
#[derive(Clone, Copy, Debug)]
enum Parent {
    Row,
    Column,
    Stack,
    HugRow,
    HugColumn,
    /// The second cell of a 2×1 grid (200 + 200 wide, 150 high) — the
    /// grid-placed exception.
    GridCell,
    /// The window root itself — the root exception.
    Root,
}

const PARENTS: [Parent; 5] = [
    Parent::Row,
    Parent::Column,
    Parent::Stack,
    Parent::HugRow,
    Parent::HugColumn,
];

impl Parent {
    fn root(self, w: Box<dyn Widget>) -> openapp_widget::build_arena::Child {
        match self {
            Parent::Row => WidgetApp::root(row().child(w)),
            Parent::Column => WidgetApp::root(column().child(w)),
            Parent::Stack => WidgetApp::root(stack().child(w)),
            Parent::HugRow => WidgetApp::root(column().child(row().child(w).child(text("inset")))),
            Parent::HugColumn => {
                WidgetApp::root(row().child(column().child(w).child(text("inset"))))
            }
            Parent::GridCell => WidgetApp::root(
                grid()
                    .columns(vec![GridTrack::Px(200.0), GridTrack::Px(200.0)])
                    .rows(vec![GridTrack::Px(150.0)])
                    .child_at(0, 0, text("first cell"))
                    .child_at(1, 0, w),
            ),
            Parent::Root => WidgetApp::root(w),
        }
    }
}

/// How a roster row wraps a child.
type WrapFn = fn(Box<dyn Widget>) -> Box<dyn Widget>;

/// One wrapper of the transparent roster: its type name(s) on the way down to
/// the child, and how it wraps a child.
struct Wrap {
    label: &'static str,
    wrappers: &'static [&'static str],
    wrap: WrapFn,
}

/// A reactive builder that hands out `child` once (the key never changes).
fn once(child: Box<dyn Widget>) -> impl Fn() -> Box<dyn Widget> + 'static {
    let cell = RefCell::new(Some(child));
    move || {
        cell.borrow_mut()
            .take()
            .expect("a constant key builds its branch once")
    }
}

/// The w5-118 roster, re-shaped to wrap any child.
fn roster() -> Vec<Wrap> {
    vec![
        Wrap {
            label: "with_theme",
            wrappers: &["ThemeScope"],
            wrap: |c| {
                Box::new(openapp_widgets::with_theme(
                    openapp_style::ThemeSpec::dark(),
                    c,
                ))
            },
        },
        Wrap {
            label: "crossfade",
            wrappers: &["CrossFade"],
            wrap: |c| {
                let b = once(c);
                Box::new(openapp_widget::crossfade(|| 0u8, move |_| b()))
            },
        },
        Wrap {
            label: "dynamic",
            wrappers: &["Dynamic"],
            wrap: |c| {
                let b = once(c);
                Box::new(openapp_widget::dynamic(
                    openapp_signals::derived(|| 0u8),
                    (),
                    move |_, _| b(),
                ))
            },
        },
        Wrap {
            label: "show",
            wrappers: &["Dynamic", "ReactiveBranch"],
            wrap: |c| {
                let b = once(c);
                Box::new(openapp_widget::show(|| true, b))
            },
        },
        Wrap {
            label: "menu_bar_group",
            wrappers: &["MenuBarGroup"],
            wrap: |c| Box::new(openapp_widgets::menu_bar_group(c)),
        },
        Wrap {
            label: "context_menu",
            wrappers: &["ContextMenuWrapper"],
            wrap: |c| Box::new(c.context_menu(|_, defaults| Some(defaults.into_menu()))),
        },
        Wrap {
            label: "badge",
            wrappers: &["BadgedWidget"],
            wrap: |c| Box::new(c.badge(openapp_widgets::badge(3u32))),
        },
        Wrap {
            label: "with_theme(dynamic)",
            wrappers: &["ThemeScope", "Dynamic"],
            wrap: |c| {
                let b = once(c);
                Box::new(openapp_widgets::with_theme(
                    openapp_style::ThemeSpec::dark(),
                    openapp_widget::dynamic(openapp_signals::derived(|| 0u8), (), move |_, _| b()),
                ))
            },
        },
    ]
}

fn short_name(w: &dyn Widget) -> String {
    w.type_name()
        .rsplit("::")
        .next()
        .unwrap_or("")
        .split('<')
        .next()
        .unwrap_or("")
        .to_string()
}

fn fmt<S>(r: Option<openapp_geo::space::Rect<S>>) -> String {
    r.map_or("-".into(), |r| {
        format!(
            "({},{} {}×{})",
            r.origin.x, r.origin.y, r.size.width, r.size.height
        )
    })
}

/// The committed rect of the child (the one node named `child`), and the
/// `(name, rect)` of every node on the path from the root down to it.
struct Measured {
    child: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    path: Vec<(
        String,
        Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    )>,
}

fn measure(parent: Parent, child: Child, wrap: Option<WrapFn>, dir: LayoutDirection) -> Measured {
    openapp_text::caret::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        let c = child.build();
        parent.root(match wrap {
            Some(w) => w(c),
            None => c,
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, dir);
    h.tick_until_idle();
    let rt = h
        .app_mut()
        .runtime_mut(window)
        .expect("the window's runtime");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    // Depth-first from the root, keeping the path.
    fn find(
        arena: &openapp_widget::WidgetArena,
        id: WidgetId,
        target: &str,
        path: &mut Vec<WidgetId>,
    ) -> bool {
        path.push(id);
        let Some(w) = arena.get(id) else {
            path.pop();
            return false;
        };
        if short_name(w) == target {
            return true;
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        for k in kids {
            if find(arena, k, target, path) {
                return true;
            }
        }
        path.pop();
        false
    }
    let root = rt.root().expect("mounted");
    let mut ids = Vec::new();
    if !find(&arena, root, child.type_name(), &mut ids) {
        return Measured {
            child: None,
            path: Vec::new(),
        };
    }
    let path: Vec<(
        String,
        Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    )> = ids
        .iter()
        .map(|id| {
            (
                arena.get(*id).map(short_name).unwrap_or_default(),
                bounds.get(*id),
            )
        })
        .collect();
    Measured {
        child: path.last().and_then(|(_, r)| *r),
        path,
    }
}

fn path_line(m: &Measured) -> String {
    m.path
        .iter()
        .map(|(n, r)| format!("{n}={}", fmt(*r)))
        .collect::<Vec<_>>()
        .join(" > ")
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=every wrapper of the transparent roster (with_theme, crossfade, dynamic, show, menu_bar_group, context_menu, badge, with_theme over dynamic) × parents {window-filling Row, Column, Stack; a Row / Column whose cross extent its children give, beside a text} × children {declared 180×260 container, intrinsic 120×40 leaf} × LTR/RTL: the wrapped child's committed rect equals the bare child's, and every wrapper on the path takes exactly the child's rect; precondition per parent: the bare declared child holds its declared size; RED on 28d463c3c — the scopes' Percent(1.0) cross pin collapses in a hug parent and stretches the child in a filling one, the pass-through wrappers stretch their own box past the child, a Stack's bare child loses its declared width — closed by w5-150 (a transparent wrapper's node takes its child's flex-item style)
#[test]
fn a_transparent_wrapper_takes_exactly_its_childs_box() {
    on_main(|| {
        let mut failures = Vec::new();
        let mut cells = 0;
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for parent in PARENTS {
                for child in [Child::Declared, Child::Intrinsic] {
                    roster_cells(parent, child, dir, &mut failures, &mut cells);
                }
            }
        }
        assert!(cells > 0, "precondition: the roster ran");
        assert!(
            failures.is_empty(),
            "[w5-150] {} of {cells} cell(s): a transparent wrapper is not its child's box:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

/// Every roster wrapper around `child` in `parent`: the wrapped child's rect
/// is its bare rect, and every wrapper on the path takes the child's rect.
/// In a flex parent (not a grid cell, not the root) the bare declared child
/// holds its declared size — else a line of `failures` too.
fn roster_cells(
    parent: Parent,
    child: Child,
    dir: LayoutDirection,
    failures: &mut Vec<String>,
    cells: &mut usize,
) {
    let bare = measure(parent, child, None, dir);
    assert!(
        bare.child.is_some(),
        "precondition ({dir:?} {parent:?} {child:?}): the bare child is mounted"
    );
    let flex_parent = !matches!(parent, Parent::GridCell | Parent::Root);
    if flex_parent
        && matches!(child, Child::Declared)
        && bare.child.map(|r| r.size) != Some(DECLARED)
    {
        failures.push(format!(
            "{dir:?} {parent:?} × {child:?} × bare: the child is {} — not its declared {}×{}; path {}",
            fmt(bare.child),
            DECLARED.width,
            DECLARED.height,
            path_line(&bare)
        ));
    }
    for w in roster() {
        *cells += 1;
        let got = measure(parent, child, Some(w.wrap), dir);
        let mut wrong = Vec::new();
        if got.child != bare.child {
            wrong.push(format!(
                "the child took {} (bare {})",
                fmt(got.child),
                fmt(bare.child)
            ));
        }
        for (name, r) in &got.path {
            if w.wrappers.contains(&name.as_str()) && *r != got.child {
                wrong.push(format!(
                    "{name} took {} around a child of {}",
                    fmt(*r),
                    fmt(got.child)
                ));
            }
        }
        if !wrong.is_empty() {
            failures.push(format!(
                "{dir:?} {parent:?} × {child:?} × {}: {}; path {}",
                w.label,
                wrong.join("; "),
                path_line(&got)
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=mechanism-witness; mechanism=exception 1 of the transparent-wrapper rule (a node its grid places keeps the box its grid gives it): every roster wrapper around a declared container and an intrinsic leaf in the second cell of a 2×1 grid, LTR/RTL: the wrapper takes the cell box the bare child takes, and the child takes it too
#[test]
fn a_wrapper_its_grid_places_is_the_box_its_bare_child_takes() {
    on_main(|| {
        let mut failures = Vec::new();
        let mut cells = 0;
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for child in [Child::Declared, Child::Intrinsic] {
                roster_cells(Parent::GridCell, child, dir, &mut failures, &mut cells);
            }
        }
        assert!(cells > 0, "precondition: the roster ran");
        assert!(
            failures.is_empty(),
            "[w5-150] {} of {cells} grid cell(s): a grid-placed wrapper is not its bare child's box:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=mechanism-witness; mechanism=exception 3 of the transparent-wrapper rule (the solve's root keeps the window's box): every roster wrapper as the window root around a column (a child that declares no size), LTR/RTL: the column takes the rect it takes as the bare root (the whole window), and every wrapper takes it too
#[test]
fn a_wrapper_at_the_window_root_is_the_window_and_its_child_fills_it() {
    on_main(|| {
        let mut failures = Vec::new();
        let mut cells = 0;
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let bare = measure(Parent::Root, Child::Column, None, dir);
            assert_eq!(
                bare.child.map(|r| r.size),
                Some(WINDOW),
                "precondition ({dir:?}): a bare root column is the window; path {}",
                path_line(&bare)
            );
            roster_cells(Parent::Root, Child::Column, dir, &mut failures, &mut cells);
        }
        assert!(
            failures.is_empty(),
            "[w5-150] {} of {cells} root cell(s): a root wrapper's child does not fill the window:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=mechanism-witness; mechanism=exception 2 of the transparent-wrapper rule (what a wrapper declares wins over its child): a `dynamic(..).width(300).height(120)` in a window-filling row around a declared 180×260 container and around an intrinsic 120×40 leaf, LTR/RTL: the wrapper is 300×120, and its child fills it; and a `.badge(..).align_self(Start)` in a window-filling column around a declared 180×260 container: the wrapper declares only its alignment, so it takes its child's 180×260 at the start, and the child takes it too
#[test]
fn a_wrapper_that_declares_its_own_box_keeps_it_and_its_child_fills_it() {
    on_main(|| {
        let own: WrapFn = |c| {
            let b = once(c);
            Box::new(
                openapp_widget::dynamic(openapp_signals::derived(|| 0u8), (), move |_, _| b())
                    .width(Dimension::Px(300.0))
                    .height(Dimension::Px(120.0)),
            )
        };
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for child in [Child::Declared, Child::Intrinsic] {
                let got = measure(Parent::Row, child, Some(own), dir);
                let wrapper = got
                    .path
                    .iter()
                    .find(|(n, _)| n == "Dynamic")
                    .and_then(|(_, r)| *r);
                if wrapper.map(|r| r.size)
                    != Some(Size {
                        width: 300.0,
                        height: 120.0,
                    })
                    || got.child != wrapper
                {
                    failures.push(format!(
                        "{dir:?} Row × {child:?}: the wrapper took {}, its child {}; path {}",
                        fmt(wrapper),
                        fmt(got.child),
                        path_line(&got)
                    ));
                }
            }
        }
        let aligned: WrapFn = |c| {
            Box::new(
                c.badge(openapp_widgets::badge(3u32))
                    .align_self(SelfAlign::Start),
            )
        };
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let bare = measure(Parent::Column, Child::Declared, None, dir);
            let got = measure(Parent::Column, Child::Declared, Some(aligned), dir);
            let wrapper = got
                .path
                .iter()
                .find(|(n, _)| n == "BadgedWidget")
                .and_then(|(_, r)| *r);
            if got.child != bare.child || wrapper != got.child {
                failures.push(format!(
                    "{dir:?} Column × Declared × badge.align_self(Start): the wrapper took {}, its child {} (bare {}); \
                     path {}",
                    fmt(wrapper),
                    fmt(got.child),
                    fmt(bare.child),
                    path_line(&got)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-150] a wrapper's own declaration did not win over its child (a declared 300×120 box kept, a \
             declared alignment alone kept at the child's size), or its child did not fill it:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=a bare container of declared size 180×260 as the one child of a window-filling Stack, LTR and RTL: its committed size is its declared size; RED on 28d463c3c — the Stack solves its children on a flex row but `parent_flex_main_axis` answers no main axis for a structural parent, so the fill family's grow wins over the declared width (480×260) — closed by w5-150 (H3)
#[test]
fn a_child_of_declared_size_keeps_it_in_a_stack() {
    on_main(|| {
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let m = measure(Parent::Stack, Child::Declared, None, dir);
            assert!(
                m.child.is_some(),
                "precondition ({dir:?}): the child is mounted"
            );
            assert_eq!(
                m.child.map(|r| r.size),
                Some(DECLARED),
                "[w5-150] ({dir:?}) a container of declared size {}×{} in a Stack took {}; path {}",
                DECLARED.width,
                DECLARED.height,
                fmt(m.child),
                path_line(&m)
            );
        }
    });
}

/// A column: a 60 px band, then a declared 180×260 child wrapped by `wrap`.
fn in_a_column(wrap: WrapFn) -> HeadlessHarness<WidgetApp> {
    openapp_text::caret::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(container().height(Dimension::Px(60.0)))
                .child(wrap(Child::Declared.build())),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.tick_until_idle();
    h
}

/// The committed rect of `wrapper`'s child (the declared container) in `h`.
fn wrapped_child_rect(h: &mut HeadlessHarness<WidgetApp>, wrapper: &str) -> Rect {
    let window = h.window_id();
    let rt = h.app_mut().runtime_mut(window).expect("runtime");
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let w = std::iter::once(root)
        .chain(rt.descendants(root))
        .find(|id| arena.get(*id).is_some_and(|w| short_name(w) == wrapper))
        .expect("the wrapper is mounted");
    let mut kids = Vec::new();
    arena.get(w).expect("mounted").children(&mut kids);
    {
        let child = *kids.first().expect("the wrapper has its child");
        rt.committed_rect_to_window_for_test(
            child,
            bounds.get(child).expect("the child is laid out"),
        )
        .expect("the actual child has a published native frame")
    }
}

/// Whether any pixel of the 9×9 block centred on `at` differs from `ground`.
fn ink_near(h: &mut HeadlessHarness<WidgetApp>, at: Point, ground: [u8; 4]) -> bool {
    let mut ink = false;
    for dy in -4..=4 {
        for dx in -4..=4 {
            let (x, y) = (at.x + dx as f32, at.y + dy as f32);
            if x < 0.0 || y < 0.0 || x >= WINDOW.width || y >= WINDOW.height {
                continue;
            }
            let p = h.pixel_at_logical(x, y);
            if p.iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 24) {
                ink = true;
            }
        }
    }
    ink
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=a badge on a 180×260 container in a column (below a 60 px band): the badge's ink sits at the container's top-right corner, and none at the column's right edge; precondition: the badge paints; RED on 28d463c3c — the BadgedWidget's box stretches to the column's 480 and the badge anchors to that box (x ≈ 480) — closed by w5-150
#[test]
fn a_badge_sits_at_its_widgets_corner() {
    on_main(|| {
        let mut h = in_a_column(|c| Box::new(c.badge(openapp_widgets::badge(3u32))));
        let child = wrapped_child_rect(&mut h, "BadgedWidget");
        let ground = h.pixel_at_logical(WINDOW.width - 40.0, WINDOW.height - 20.0);
        let corner = Point::new(child.origin.x + child.size.width, child.origin.y);
        let far = Point::new(WINDOW.width - 4.0, child.origin.y);
        let (at_corner, at_far) = (
            ink_near(&mut h, corner, ground),
            ink_near(&mut h, far, ground),
        );
        assert!(
            at_corner || at_far,
            "precondition: the badge paints (at the child's corner or at the column's edge)"
        );
        assert!(
            at_corner && !at_far,
            "[w5-150] the badge on a {}×{} widget is not at the widget's top-right corner {corner:?} (ink there: \
             {at_corner}; ink at the column's edge {far:?}: {at_far}) — it anchors to its wrapper's stretched box",
            child.size.width,
            child.size.height
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=a context menu on a 180×260 container in a column (below a 60 px band), in-canvas policy: a right-click on the container opens its menu, a right-click beside it (x = 300) opens nothing; RED on 28d463c3c — the ContextMenuWrapper's box stretches to the column's 480, so the band beside the container takes its right-click — closed by w5-150
#[test]
fn a_right_click_beside_a_widget_does_not_open_its_context_menu() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("in-canvas context menus");
        let mut h = in_a_column(|c| {
            Box::new(c.context_menu(|_, defaults| {
                Some(openapp_widgets::Menu::new(vec![
                    defaults.item("Copy", "test.copy")
                ]))
            }))
        });
        let child = wrapped_child_rect(&mut h, "ContextMenuWrapper");
        let beside = Point::new(300.0, child.origin.y + child.size.height * 0.5);
        assert!(
            beside.x > child.origin.x + child.size.width,
            "precondition: the probe point is beside the widget"
        );
        h.right_click_at(beside);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let opened_beside = h.has_open_popup();
        drop(h);
        let mut h = in_a_column(|c| {
            Box::new(c.context_menu(|_, defaults| {
                Some(openapp_widgets::Menu::new(vec![
                    defaults.item("Copy", "test.copy")
                ]))
            }))
        });
        h.right_click_at(Point::new(child.origin.x + 20.0, child.origin.y + 20.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.has_open_popup(),
            "precondition: a right-click on the widget opens its context menu"
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        assert!(
            !opened_beside,
            "[w5-150] a right-click at {beside:?}, beside a {}×{} widget at {child:?}, opened the widget's context menu — \
             its wrapper's box stretches past the widget",
            child.size.width,
            child.size.height
        );
    });
}

/// The cross-fade's rect and its children's rects, in `children()` order.
fn cross_fade_rects(h: &mut HeadlessHarness<WidgetApp>) -> (Option<Rect>, Vec<Option<Rect>>) {
    let window = h.window_id();
    let rt = h.app_mut().runtime_mut(window).expect("runtime");
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let fade = std::iter::once(root)
        .chain(rt.descendants(root))
        .find(|id| arena.get(*id).is_some_and(|w| short_name(w) == "CrossFade"))
        .expect("the cross-fade is mounted");
    let mut kids = Vec::new();
    arena.get(fade).expect("mounted").children(&mut kids);
    (
        bounds
            .get(fade)
            .and_then(|rect| rt.committed_rect_to_window_for_test(fade, rect)),
        kids.into_iter()
            .map(|id| {
                bounds
                    .get(id)
                    .and_then(|rect| rt.committed_rect_to_window_for_test(id, rect))
            })
            .collect(),
    )
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=a cross-fade of declared 180×260 containers in a column, its key swapped: in the fade's first frame both children (incoming and outgoing) take exactly the cross-fade's box, and the cross-fade is the child's bare 180×260; after the fade the one child left takes it; RED on e4f7917b1 (the w5-150 finals: openapp misc_1 crossfade_swap_blends_probe_pixel…) — the swap turns the incoming child into the outgoing overlay without that child changing, the visit set did not re-read a transparent wrapper's clean children, so the outgoing kept its in-flow fill and the two tiled — closed by w5-150 (a transparent wrapper owns its children's shadow)
#[test]
fn a_cross_fade_swap_overlays_its_outgoing_child_at_its_box() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let key = openapp_signals::Signal::new(0u8);
        let k = key.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(openapp_widget::crossfade_from(k.clone(), |_: &u8| {
                        Child::Declared.build()
                    }))
                    .child(text("below")),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        h.tick_until_idle();
        let (fade, kids) = cross_fade_rects(&mut h);
        assert_eq!(kids.len(), 1, "precondition: one child before the swap");
        assert_eq!(
            fade.map(|r| r.size),
            Some(DECLARED),
            "precondition: the cross-fade is its child's bare box"
        );
        key.set(1);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (fade, kids) = cross_fade_rects(&mut h);
        assert_eq!(
            kids.len(),
            2,
            "precondition: the swap's fade runs (incoming and outgoing children)"
        );
        assert!(
            fade.map(|r| r.size) == Some(DECLARED) && kids.iter().all(|k| *k == fade),
            "[w5-150] mid-fade, the cross-fade took {} and its children {:?} — the outgoing child must overlay the \
             incoming one at the cross-fade's box, not tile beside it",
            fmt(fade),
            kids.iter().map(|k| fmt(*k)).collect::<Vec<_>>()
        );
        let mut settled = None;
        for _ in 0..60 {
            let _ = h.advance(std::time::Duration::from_millis(20));
            let (fade, kids) = cross_fade_rects(&mut h);
            if kids.len() == 1 {
                settled = Some((fade, kids[0]));
                break;
            }
        }
        let (fade, kid) = settled.expect("precondition: the fade completes within 1.2 s");
        assert!(
            fade.map(|r| r.size) == Some(DECLARED) && kid == fade,
            "[w5-150] after the fade, the cross-fade took {} and its child {}",
            fmt(fade),
            fmt(kid)
        );
    });
}
