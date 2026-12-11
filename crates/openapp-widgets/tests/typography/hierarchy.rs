use openapp_geo::{Point, Size};
use openapp_model::{MapTreeModel, TreeChildren, TreeNavigation};
use openapp_paint::{test_support::mock::MockPainter, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, column_view, Tree};
use openapp_widgets_testkit::on_main;
#[derive(Clone)]
struct Node(&'static str, bool, Option<openapp_paint::Icon>);
impl Node {
    fn label(&self) -> &str {
        self.0
    }
    fn icon(&self) -> Option<&openapp_paint::Icon> {
        self.2.as_ref()
    }
    fn is_expandable(&self) -> bool {
        self.1
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct Model {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<Node>,
}
impl TreeNavigation for Model {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: u32) -> TreeChildren<u32> {
        TreeChildren::dense(if id == 0 { vec![1, 2] } else { vec![] })
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}
impl openapp_model::TreeModel for Model {
    type Item = Node;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<Node> {
        let node: &Node = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &Node = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}
/// Card `w3-24` — a row's pitch: its resolved type (the font it paints at,
/// under the reading scale) × the density, rounded in logical px.
fn rule_pitch(size: f32) -> f32 {
    openapp_style::defaults::row_pitch(size, &openapp_style::Density::regular())
}

fn probe(tree: bool, explicit: bool, scale: f32, fixed: bool, template: bool) {
    on_main(move || {
        let prefs = AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut a = saved;
        a.text_scale = scale;
        AccessibilityPreferences::set_system_for_test(a);
        let source = Signal::new(13.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let path = Signal::new(openapp_model::Selection::<u32>::default());
        let selected = Signal::new(openapp_model::Selection::<u32>::default());
        let expanded = Signal::new([0].into_iter().collect());
        let root = rt.scope_run(|| {
            let w: Box<dyn Widget> = if tree {
                let w = Tree::new(
                    Model {
                        notifier: Default::default(),
                        nodes: vec![
                            Node("Alpha", true, template.then(icon)),
                            Node("Bravo", false, None),
                            Node("Chili", false, None),
                        ],
                    },
                    |node: &Node| {
                        let cell = openapp_widgets::TreeCell::new(node.label());
                        match node.icon() {
                            Some(icon) => cell.icon(icon.clone()),
                            None => cell,
                        }
                    },
                )
                .expanded(expanded.clone())
                .selection(selected.clone());
                let w = if explicit {
                    openapp_widget::Styled::font_size(w, source.clone())
                } else {
                    w
                };
                Box::new(if fixed { w.row_height(22.) } else { w })
            } else {
                let mut m = MapTreeModel::new(9u32, "Root".to_owned());
                for (id, label) in [(0, "Alpha"), (1, "Bravo"), (2, "Chili")] {
                    m.insert_child(9, id, label.to_owned()).unwrap();
                }
                m.insert_child(0, 3, "Child".to_owned()).unwrap();
                // Card w6-07b — the cells are the constructor's argument.
                let w = if template {
                    column_view(m, |label: &String| {
                        let cell = openapp_widgets::TreeCell::new(label);
                        if label == "Alpha" {
                            cell.icon(icon())
                        } else {
                            cell
                        }
                    })
                } else {
                    column_view(m, openapp_widgets::TreeCell::display)
                }
                .selection(path.clone());
                Box::new(if explicit {
                    openapp_widget::Styled::font_size(w, source.clone())
                } else {
                    w
                })
            };
            Box::new(column().child(w)) as Box<dyn Widget>
        });
        let (id, _) = rt.insert_dyn_scoped(root);
        rt.set_root(id);
        let mut initial_theme = Theme::light();
        if explicit {
            initial_theme.type_scale.small = 17.;
        }
        let theme = Signal::new(initial_theme);
        rt.subscribe_theme(theme.clone());
        let view = Size {
            width: 400.,
            height: 300.,
        };
        rt.layout(view);
        for input in [28.0_f32, 18., 32., f32::NAN, 0., f32::INFINITY] {
            if !explicit && (!input.is_finite() || input <= 0.) {
                continue;
            }
            source.set(input);
            let size = (if input.is_finite() && input > 0. {
                input
            } else {
                17.
            }) * scale;
            let mut t = Theme::light();
            t.type_scale.small = if explicit { 17. } else { input };
            if !explicit {
                theme.set(t);
            }
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            hierarchy_dirty_diagnostic(&rt, &p, "before-first", input);
            rt.tick(&[], view, &mut p);
            hierarchy_dirty_diagnostic(&rt, &p, "after-first", input);
            rt.tick(&[], view, &mut p);
            hierarchy_dirty_diagnostic(&rt, &p, "after-second", input);
            let labels: Vec<_> = p
                .paragraph_records
                .iter()
                .filter(|r| r.glyph_count == 5)
                .collect();
            assert_eq!(labels.len(), 3);
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                "Alpha",
                size,
                openapp_style::ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light()),
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .height;
            assert_eq!(
                labels[0].intrinsic_size.height, expected,
                "font must follow live Small"
            );
            let pitch = if fixed { 22. } else { rule_pitch(size) };
            let (hierarchy_id, bounds) = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find_map(|(id, b)| {
                    (rt.arena().get(id).unwrap().type_name()
                        == if tree { "Tree" } else { "ColumnView" })
                    .then_some((id, b))
                })
                .expect("mounted hierarchy");
            assert!(
                (bounds.size.height - 3. * pitch).abs() < 0.01,
                "content extent follows row pitch: {bounds:?}"
            );
            assert!(
                (labels[1].origin.y - labels[0].origin.y - pitch).abs() < 0.01,
                "row pitch must follow font"
            );
            if tree {
                let items = rt
                    .arena()
                    .get(hierarchy_id)
                    .unwrap()
                    .accessibility_items()
                    .expect("tree rows");
                assert_eq!(items.items.len(), 3);
                for (i, item) in items.items.iter().enumerate() {
                    let r = item.rect.expect("AX row rectangle");
                    assert!((r[1] - i as f32 * pitch).abs() < 0.01);
                    assert!((r[3] - pitch).abs() < 0.01);
                }
            }
            if template {
                let base = if tree {
                    18.0_f32.max(size * (12. / 13.) + 6.)
                } else {
                    0.
                };
                let expected_box = size.max(2.);
                // The leading icon is the one image of the icon box's size; a
                // disclosure chevron (a glyph icon since card glyph-icons) is a
                // separate, differently-sized draw.
                let icons: Vec<_> = p
                    .image_rects
                    .iter()
                    .copied()
                    .filter(|r| r.size.width == expected_box)
                    .collect();
                assert_eq!(icons.len(), 1, "one leading icon: {:?}", p.image_rects);
                let image = icons[0];
                assert_eq!(image.size.width, expected_box);
                assert_eq!(image.size.height, expected_box);
                assert!(labels[0].origin.x >= image.origin.x + image.size.width);
                assert!(
                    labels[0].origin.x >= bounds.origin.x + base + expected_box,
                    "icon reservation follows font"
                );
            }
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(100., pitch * 1.5),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(100., pitch * 1.5),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            if tree {
                assert_eq!(selected.peek().first().copied(), Some(1));
                // Enlarged disclosure remains actionable across its full allocation.
                let pos = Point::new(18.0_f32.max(size * (12. / 13.) + 6.) - 1., pitch * 0.5);
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert!(
                    expanded.peek().is_empty(),
                    "disclosure hit region follows enlarged glyph"
                );
                expanded.set([0].into_iter().collect());
            } else {
                assert_eq!(path.peek().first().copied(), Some(1));
                path.set(openapp_model::Selection::default());
            }
            // Settle interaction/expansion invalidation before the next font-only write.
            SignalRuntime::flush();
            let mut discard = MockPainter::default();
            rt.tick(&[], view, &mut discard);
            rt.tick(&[], view, &mut discard);
        }
        AccessibilityPreferences::set_system_for_test(saved);
    });
}
#[test]
fn column_rows_follow_small() {
    probe(false, false, 1., false, false)
}
#[test]
fn tree_rows_follow_small() {
    probe(true, false, 1., false, false)
}

#[test]
fn column_rows_follow_override() {
    probe(false, true, 1., false, false)
}
#[test]
fn tree_rows_follow_override() {
    probe(true, true, 1., false, false)
}
#[test]
fn column_rows_scale_once() {
    probe(false, true, 1.5, false, false)
}
#[test]
fn tree_rows_scale_once() {
    probe(true, true, 1.5, false, false)
}
#[test]
fn tree_preserves_explicit_height() {
    probe(true, true, 1., true, false)
}
#[test]
fn column_template_rows_follow_override() {
    probe(false, true, 1., false, true)
}

fn icon() -> openapp_paint::Icon {
    openapp_paint::Icon::template(r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#000"/></svg>"##).unwrap()
}
#[test]
fn tree_icon_rows_follow_override() {
    probe(true, true, 1., false, true)
}

// Read-only, temporary investigation of the exact three-record/idle contract.
fn hierarchy_dirty_diagnostic(rt: &Runtime, p: &MockPainter, phase: &str, input: f32) {
    if !openapp_env::env_flag(
        "OPENAPP_W601_HIERARCHY_DIRTY_DIAGNOSTIC",
        openapp_env::Default::Off,
    ) {
        return;
    }
    let owner = WindowId::MAIN.raw().get();
    let arena = rt.arena();
    let pending: Vec<_> = SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .map(|(id, tag)| {
            (
                id,
                tag,
                arena.get(id).map(|w| w.type_name()),
                arena
                    .dirty_bits_for(id)
                    .map(|b| (b.layout_dirty(), b.paint_dirty())),
            )
        })
        .collect();
    let nodes: Vec<_> = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(id, bounds)| {
            (
                id,
                arena.get(id).map(|w| w.type_name()),
                bounds,
                SignalRuntime::widget_invalidation_revision(Some(owner), id),
                arena
                    .dirty_bits_for(id)
                    .map(|b| (b.layout_dirty(), b.paint_dirty())),
            )
        })
        .collect();
    eprintln!("HIERARCHY_DIRTY {phase} input={input:?} glyph_records={} needs_redraw={} owner_debt={} pending_graph={} queue={pending:?} nodes={nodes:?}",
        p.paragraph_records.len(),rt.needs_redraw(),SignalRuntime::owner_has_pending_widget_dirty(owner),SignalRuntime::has_pending());
}
