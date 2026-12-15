//! **w5-118 — a structural placement is handed down through every
//! layout-transparent wrapper to the node it wraps.**
//!
//! A structural parent places its one child at a rect. Bare, that child takes
//! the rect. Behind a wrapper with no geometry of its own — a theme scope, a
//! reactive branch, a menu-bar group, an attach wrapper — it must take the SAME
//! rect: the wrapper changes a cascade, a subtree's identity or an input
//! channel, never the geometry. Measured on sniff a589aafeb: `ThemeScope` and
//! `CrossFade` took the parent's full height (their own-size pin freed the
//! placed cross axis); `Dynamic`, `show`, `ContextMenuWrapper`, `BadgedWidget`
//! took the rect themselves but left their child at its intrinsic 120×40.
//!
//! The roster is closed in both directions: every wrapper on it is placed
//! through (the runtime arm), and every widget whose layout contribution
//! declares the transparent pass-through is on it (the source arm). A wrapper also
//! changes no FLEX layout: a wrapped leaf in a row takes the rect the bare
//! leaf takes there.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_widget::{
    PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    Widget, WidgetApp, WidgetArena,
};
use openapp_widgets::{WidgetBadge as _, WidgetContextMenu as _};

use crate::common::on_main;

/// Where the structural parent places its one child.
const RECT: Rect = Rect {
    origin: Point::new(10.0, 20.0),
    size: Size {
        width: 300.0,
        height: 150.0,
    },
};

/// The wrapped node: a leaf with an intrinsic size smaller than the rect, so a
/// placement that stops at a wrapper shows.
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
        "PlacedLeaf"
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

/// A structural parent that places its one child at [`RECT`].
struct Placer {
    inline: Option<Box<dyn Widget>>,
    id: Option<WidgetId>,
}
impl Renderable for Placer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Placer"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.id);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own: Size,
        _solved: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(
                self.id?,
                openapp_geo::space::Rect::new(
                    RECT.origin.x,
                    RECT.origin.y,
                    RECT.size.width,
                    RECT.size.height,
                ),
            ),
        ]))
    }
}

/// A roster row: the wrapper type name(s) on the way down to the leaf, and the
/// subtree to place.
struct Row {
    label: &'static str,
    wrappers: &'static [&'static str],
    build: fn() -> Box<dyn Widget>,
}

fn roster() -> Vec<Row> {
    vec![
        Row {
            label: "with_theme",
            wrappers: &["ThemeScope"],
            build: || {
                Box::new(openapp_widgets::with_theme(
                    openapp_style::ThemeSpec::dark(),
                    Leaf,
                ))
            },
        },
        Row {
            label: "crossfade",
            wrappers: &["CrossFade"],
            build: || Box::new(openapp_widget::crossfade(|| 0u8, |_| Leaf)),
        },
        Row {
            label: "dynamic",
            wrappers: &["Dynamic"],
            build: || {
                Box::new(openapp_widget::dynamic(
                    openapp_signals::derived(|| 0u8),
                    (),
                    |_, _| Leaf,
                ))
            },
        },
        Row {
            label: "show",
            wrappers: &["Dynamic", "ReactiveBranch"],
            build: || Box::new(openapp_widget::show(|| true, || Leaf)),
        },
        Row {
            label: "menu_bar_group",
            wrappers: &["MenuBarGroup"],
            build: || Box::new(openapp_widgets::menu_bar_group(Leaf)),
        },
        Row {
            label: "context_menu",
            wrappers: &["ContextMenuWrapper"],
            build: || Box::new(Leaf.context_menu(|_, defaults| Some(defaults.into_menu()))),
        },
        // Launch-widgets heat, lane D: a popover wraps its trigger.
        Row {
            label: "popover",
            wrappers: &["Popover"],
            build: || {
                Box::new(
                    openapp_widgets::popover(openapp_signals::Signal::new(false), || {
                        openapp_widgets::text("Popover content")
                    })
                    .trigger(Leaf),
                )
            },
        },
        Row {
            label: "badge",
            wrappers: &["BadgedWidget"],
            build: || Box::new(Leaf.badge(openapp_widgets::badge(3u32))),
        },
        Row {
            label: "with_theme(dynamic)",
            wrappers: &["ThemeScope", "Dynamic"],
            build: || {
                Box::new(openapp_widgets::with_theme(
                    openapp_style::ThemeSpec::dark(),
                    openapp_widget::dynamic(openapp_signals::derived(|| 0u8), (), |_, _| Leaf),
                ))
            },
        },
    ]
}

/// The committed rect of the first node below the Placer that is not a
/// wrapper — the node the placement is meant for — and the path down to it.
fn placed(build: fn() -> Box<dyn Widget>, dir: LayoutDirection) -> (Option<Rect>, Vec<String>) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        WidgetApp::root(Placer {
            inline: Some(build()),
            id: None,
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 480.0,
            height: 400.0,
        };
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
    let mut path = Vec::new();
    let mut id = rt.root().expect("the Placer is mounted");
    loop {
        let w = arena.get(id).expect("mounted");
        let name = w
            .type_name()
            .rsplit("::")
            .next()
            .unwrap_or("")
            .split('<')
            .next()
            .unwrap_or("")
            .to_string();
        let r = bounds
            .get(id)
            .and_then(|rect| rt.committed_rect_to_window_for_test(id, rect));
        path.push(format!(
            "{name}={}",
            r.map_or("-".to_string(), |r| format!(
                "({},{} {}×{})",
                r.origin.x, r.origin.y, r.size.width, r.size.height
            ))
        ));
        if name == "PlacedLeaf" {
            return (r, path);
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        let Some(&next) = kids.first() else {
            return (None, path);
        };
        id = next;
    }
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=mechanism-witness; mechanism=a structural parent places its one child at a rect; behind each wrapper of the roster (ThemeScope, CrossFade, Dynamic, show, MenuBarGroup, ContextMenuWrapper, BadgedWidget, a ThemeScope over a Dynamic) the wrapped leaf's committed rect equals the rect the bare leaf takes, in LTR and in RTL; precondition: the bare leaf takes the placed rect
#[test]
fn a_placed_child_behind_every_transparent_wrapper_takes_the_placed_rect() {
    on_main(|| {
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (bare, _) = placed(|| Box::new(Leaf), dir);
            assert_eq!(
                bare,
                Some(RECT),
                "precondition ({dir:?}): the bare leaf takes the placed rect"
            );
            for row in roster() {
                let (got, path) = placed(row.build, dir);
                if got != bare {
                    failures.push(format!(
                        "{dir:?} {}: the wrapped leaf took {got:?}, the bare leaf {bare:?}; path {}",
                        row.label,
                        path.join(" > ")
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-118] {} placement(s) stopped at a transparent wrapper:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The body of the `{ .. }` block that opens at or after `from`.
fn block(src: &str, from: usize) -> &str {
    let open = from + src[from..].find('{').expect("a block opens");
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open..=open + i];
                }
            }
            _ => {}
        }
    }
    &src[open..]
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L2; kind=source-shape-arm; mechanism=the roster is closed in both directions: every type whose `taffy_style_contribution` declares the transparent pass-through (`.with_pass_through(true)`, or the `pass_through: true` literal in openapp-widget's own sources) in openapp-widget or openapp-widgets is a wrapper of the placement roster, and every roster wrapper declares it (w5-150: the theme scope and the cross-fade too); precondition: at least one such declaration is found
#[test]
fn every_transparent_wrapper_is_on_the_placement_roster() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/");
    let on_roster: Vec<&str> = roster()
        .iter()
        .flat_map(|r| r.wrappers.iter().copied())
        .collect();
    let mut declared = Vec::new();
    for root in ["openapp-widget/src", "openapp-widgets/src"] {
        let mut files = Vec::new();
        walk(&crates.join(root), &mut files);
        for file in files {
            let raw = std::fs::read_to_string(&file).unwrap_or_default();
            let lexed = xtask::walk::lex(&raw).expect("source-presence input must lex");
            let src: String = lexed
                .without_comments()
                .lines()
                .collect::<Vec<_>>()
                .join("\n");
            let mut at = 0;
            while let Some(i) = src[at..].find("fn taffy_style_contribution(") {
                let start = at + i;
                let body = block(&src, start);
                if body.contains(".with_pass_through(true)") || body.contains("pass_through: true")
                {
                    // The implementing type: the nearest `impl … for X` above.
                    let ty = src[..start]
                        .rfind(" for ")
                        .map(|f| {
                            src[f + 5..]
                                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                                .next()
                                .unwrap_or("")
                                .to_string()
                        })
                        .unwrap_or_default();
                    declared.push((
                        ty,
                        file.strip_prefix(crates)
                            .unwrap_or(&file)
                            .display()
                            .to_string(),
                    ));
                }
                at = start + body.len();
            }
        }
    }
    assert!(
        !declared.is_empty(),
        "precondition: at least one transparent pass-through declaration is found"
    );
    let missing: Vec<String> = declared
        .iter()
        .filter(|(ty, _)| !on_roster.contains(&ty.as_str()))
        .map(|(ty, file)| format!("{ty} ({file}) declares the transparent pass-through but is not on the placement roster"))
        .collect();
    // The other direction: every roster wrapper declares the transparent
    // pass-through.
    let undeclared: Vec<String> = on_roster
        .iter()
        .filter(|w| !declared.iter().any(|(ty, _)| ty == *w))
        .map(|w| format!("{w} is on the placement roster but its layout contribution does not declare the transparent pass-through"))
        .collect();
    let mut all = missing;
    all.extend(undeclared);
    all.sort();
    all.dedup();
    assert!(
        all.is_empty(),
        "[w5-118] {} roster mismatch(es):\n{}",
        all.len(),
        all.join("\n")
    );
}

/// The committed rects of every `PlacedLeaf` in pre-order, under a flex row
/// built by `build`.
fn leaves_in_a_row(
    build: fn() -> openapp_widgets::Row,
) -> Vec<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>> {
    openapp_text::caret::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(build()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 480.0,
            height: 400.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.tick_until_idle();
    let window = h.window_id();
    let rt = h
        .app_mut()
        .runtime_mut(window)
        .expect("the window's runtime");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let root = rt.root().expect("the row is mounted");
    std::iter::once(root)
        .chain(rt.descendants(root))
        .filter(|id| {
            arena
                .get(*id)
                .is_some_and(|w| w.type_name() == "PlacedLeaf")
        })
        .map(|id| bounds.get(id))
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=mechanism-witness; mechanism=in a flex row beside a plain leaf and a growing spacer, a leaf behind a ContextMenuWrapper and a leaf behind a BadgedWidget take exactly the rects the same leaves take in the same row without the wrappers — a transparent wrapper changes no flex layout; precondition: the row lays out three leaves
#[test]
fn a_transparent_wrapper_changes_no_flex_layout() {
    on_main(|| {
        let bare = leaves_in_a_row(|| {
            openapp_widgets::row()
                .child(Leaf)
                .child(Leaf)
                .child(Leaf)
                .child(openapp_widgets::spacer())
        });
        let wrapped = leaves_in_a_row(|| {
            openapp_widgets::row()
                .child(Leaf)
                .child(Leaf.context_menu(|_, defaults| Some(defaults.into_menu())))
                .child(Leaf.badge(openapp_widgets::badge(3u32)))
                .child(openapp_widgets::spacer())
        });
        assert_eq!(
            bare.len(),
            3,
            "precondition: the bare row lays out three leaves"
        );
        assert_eq!(
            wrapped, bare,
            "[w5-118] a ContextMenuWrapper'd and a BadgedWidget'd leaf moved in a flex row: wrapped {wrapped:?}, bare {bare:?}"
        );
    });
}
