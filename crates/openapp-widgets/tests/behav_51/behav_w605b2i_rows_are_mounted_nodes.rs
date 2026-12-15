//! **w6-05b2-i — a ListView's rows are MOUNTED nodes, keyed, minted once per
//! key while in the band, laid out and painted in the frame that minted them.**
//!
//! Measured on `2f9d7501da` before this stage: VirtualList (ListView's inner
//! list) rebuilds its visible rows as `TemplateContent` in every
//! `prepare_geometry` (`virtual_list/widget.rs` `prepared_rows`). A row is no
//! node: it is never mounted, has no committed rect of its own, takes no
//! hover / press / click of its own widgets and publishes no accessibility
//! nodes under its item.
//!
//! The rule (plan `reports/w6-05b2/plan-2.md`, coordinator GO 2026-10-11):
//! `ItemHost::rows` keeps ONE keyed mounted cache (`KeyedMounts`); the host's
//! layout requests the band's mints and drops through w6-05b2a's door
//! (`request_row_commit`), and the row-commit step lays the new rows out
//! before paint. A band change is driven by a node-owned band effect (Q-A
//! (b)); a scroll inside the band runs no layout.
//!
//! Every leg names its observable; the fixture row (`Probe`) records only its
//! mounts. Rects are read from the runtime's committed bounds.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_model::VecModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{MountCtx, PaintCtx, Renderable, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{button, column, list_view, scroll_area, text, ScrollController};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};
const ROW_H: f32 = 24.0;
const HOST_W: f32 = 240.0;
const VISIBLE: usize = 8;
const HOST_H: f32 = VISIBLE as f32 * ROW_H;
const ROWS: usize = 1000;

/// What the fixture rows report: `(label, id)` for every mount, and how often
/// the template ran.
#[derive(Default)]
struct Log {
    built: std::cell::Cell<usize>,
    mounts: RefCell<Vec<(String, WidgetId)>>,
}

impl Log {
    fn mounted(&self, label: &str) -> Vec<WidgetId> {
        self.mounts
            .borrow()
            .iter()
            .filter(|(l, _)| l == label)
            .map(|(_, id)| *id)
            .collect()
    }
}

/// A fixed-height row that records its mounts.
struct Probe {
    label: String,
    log: Rc<Log>,
}

impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Probe {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: ROW_H,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default().with_height(openapp_style::Dimension::Px(ROW_H))
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        self.log
            .mounts
            .borrow_mut()
            .push((self.label.clone(), openapp_widgets_testkit::mount_id(mount)));
    }
    fn type_name(&self) -> &'static str {
        "W605b2iProbe"
    }
}

fn labels() -> Vec<String> {
    (0..ROWS).map(|i| format!("row {i}")).collect()
}

/// A ListView of `ROWS` probe rows, `VISIBLE` rows tall, scrolled by `scroll`.
fn mount_probes(log: &Rc<Log>, scroll: &ScrollController) -> HeadlessHarness<WidgetApp> {
    let (log, scroll) = (Rc::clone(log), scroll.clone());
    let app = WidgetApp::new(move || {
        let log = Rc::clone(&log);
        WidgetApp::root(
            column().child(
                list_view(VecModel::from(labels()), move |s: &String, _| {
                    log.built.set(log.built.get() + 1);
                    Probe {
                        label: s.clone(),
                        log: Rc::clone(&log),
                    }
                })
                .scroll(scroll.clone())
                .row_height(ROW_H)
                .width(HOST_W)
                .height(HOST_H),
            ),
        )
    });
    openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app)
}

/// A downward scroll delta in content space.
fn down(dy: f32) -> openapp_geo::space::Point<openapp_geo::space::Content> {
    openapp_geo::space::Point::new(0.0, dy)
}

fn tick(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.now();
    let _ = h.tick();
}

/// The committed rect of the first widget whose type name contains `name`.
fn rect_of_type(h: &HeadlessHarness<WidgetApp>, name: &str) -> Rect {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let id = rt
        .descendants(root)
        .into_iter()
        .find(|id| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name().contains(name))
        })
        .unwrap_or_else(|| panic!("{name} is mounted"));
    h.widget_bounds(id).expect("committed rect")
}

/// Rows `first..first + VISIBLE` are each mounted exactly once and committed
/// at their item rect in the host (scrolled by `offset`).
fn assert_band_laid_out(
    h: &HeadlessHarness<WidgetApp>,
    log: &Log,
    first: usize,
    offset: f32,
    when: &str,
) {
    let host = rect_of_type(h, "ListView");
    for i in first..first + VISIBLE {
        let label = format!("row {i}");
        let ids = log.mounted(&label);
        assert_eq!(
            ids.len(),
            1,
            "[w6-05b2-i] {when}: `{label}` is mounted {} times, want once as a node \
             (template ran {} times in total; a row that is never mounted is rebuilt as content)",
            ids.len(),
            log.built.get()
        );
        let rect = h.widget_bounds(ids[0]).unwrap_or_else(|| {
            panic!(
                "[w6-05b2-i] {when}: `{label}` is mounted but has no committed rect before paint"
            )
        });
        let y = host.origin.y + i as f32 * ROW_H - offset;
        assert_eq!(
            (rect.origin.x, rect.origin.y, rect.size.height),
            (host.origin.x, y, ROW_H),
            "[w6-05b2-i] {when}: `{label}` is not at its item rect in the host {host:?}: {rect:?}"
        );
    }
}

#[test]
fn the_visible_rows_are_mounted_nodes_laid_out_in_the_first_frame() {
    on_main(|| {
        let (log, scroll) = (Rc::new(Log::default()), ScrollController::new());
        let mut h = mount_probes(&log, &scroll);
        tick(&mut h);
        assert_band_laid_out(&h, &log, 0, 0.0, "first frame");
    })
}

#[test]
fn a_one_row_scroll_mints_at_most_one_row_and_never_rebuilds_the_rest() {
    on_main(|| {
        let (log, scroll) = (Rc::new(Log::default()), ScrollController::new());
        let mut h = mount_probes(&log, &scroll);
        for _ in 0..3 {
            tick(&mut h);
        }
        let (built, mounts) = (log.built.get(), log.mounts.borrow().len());
        tick(&mut h);
        assert_eq!(
            log.built.get(),
            built,
            "[w6-05b2-i] an idle frame runs the row template {} times, want 0",
            log.built.get() - built
        );
        scroll.scroll_by(down(ROW_H));
        tick(&mut h);
        let (built_now, mounts_now) = (log.built.get() - built, log.mounts.borrow().len() - mounts);
        assert!(built_now <= 1 && mounts_now <= 1,
        "[w6-05b2-i] a one-row scroll ran the row template {built_now} times and mounted {mounts_now} rows, \
         want at most 1 each (one new key enters the band)");
    })
}

#[test]
fn a_band_changing_scroll_paints_its_new_rows_in_that_frame() {
    on_main(|| {
        let (log, scroll) = (Rc::new(Log::default()), ScrollController::new());
        let mut h = mount_probes(&log, &scroll);
        for _ in 0..3 {
            tick(&mut h);
        }
        scroll.scroll_by(down(40.0 * ROW_H));
        tick(&mut h);
        assert_band_laid_out(
            &h,
            &log,
            40,
            40.0 * ROW_H,
            "the band-changing scroll's frame",
        );
    })
}

/// Q-A (b), the other half: a scroll that moves no key into or out of the
/// band dirties nothing — no root solves (a hold pin; it holds before and
/// after this stage).
#[test]
fn an_in_band_scroll_runs_no_layout() {
    on_main(|| {
        let (log, scroll) = (Rc::new(Log::default()), ScrollController::new());
        let mut h = mount_probes(&log, &scroll);
        for _ in 0..3 {
            tick(&mut h);
        }
        // Half a row: the window's edges sit mid-row, so 2 px moves no edge
        // across a row boundary (the band's keys do not change).
        scroll.scroll_by(down(ROW_H / 2.0));
        for _ in 0..2 {
            tick(&mut h);
        }
        let solves = |h: &HeadlessHarness<WidgetApp>| -> u64 {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .root_solve_work_for_test()
                .iter()
                .map(|w| w.3)
                .sum()
        };
        let before = solves(&h);
        scroll.scroll_by(down(2.0));
        tick(&mut h);
        assert_eq!(
            solves(&h),
            before,
            "[w6-05b2-i] a 2 px scroll inside the band ran {} root solves, want 0",
            solves(&h) - before
        );
    })
}

#[test]
fn a_row_scrolled_out_is_dropped_then_severed() {
    on_main(|| {
        let (log, scroll) = (Rc::new(Log::default()), ScrollController::new());
        let mut h = mount_probes(&log, &scroll);
        for _ in 0..3 {
            tick(&mut h);
        }
        let ids = log.mounted("row 0");
        let row0 = *ids.first().unwrap_or_else(|| panic!(
        "[w6-05b2-i] `row 0` was never mounted as a node (template ran {} times): no lifecycle to observe",
        log.built.get()));
        // The row NODE is the one the host mounted around the template's widget.
        let row_node = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
            rt.find(openapp_platform::query::Query::type_name("ItemRow"))
                .into_iter()
                .find(|row| rt.descendants(*row).contains(&row0))
                .expect("[w6-05b2-i] `row 0` sits in a mounted row node")
        };
        scroll.scroll_by(down(40.0 * ROW_H));
        tick(&mut h);
        let state = |h: &HeadlessHarness<WidgetApp>, id| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .arena()
                .state(id)
        };
        assert_eq!(
            state(&h, row_node),
            openapp_widget::NodeState::Dropping,
            "[w6-05b2-i] `row 0` left the band but its row node is not Dropping"
        );
        tick(&mut h);
        assert_eq!(
            (state(&h, row_node), state(&h, row0)),
            (
                openapp_widget::NodeState::Severed,
                openapp_widget::NodeState::Severed
            ),
            "[w6-05b2-i] `row 0` left the band a frame ago and its row is not Severed"
        );
        assert_eq!(
            log.mounted("row 0").len(),
            1,
            "[w6-05b2-i] `row 0` was re-mounted"
        );
    })
}

#[test]
fn a_button_in_a_row_takes_its_own_click() {
    on_main(|| {
        let clicks: Rc<RefCell<Vec<String>>> = Rc::default();
        let c2 = Rc::clone(&clicks);
        let app = WidgetApp::new(move || {
            let clicks = Rc::clone(&c2);
            WidgetApp::root(
                column().child(
                    list_view(VecModel::from(labels()), move |s: &String, _| {
                        let (clicks, label) = (Rc::clone(&clicks), s.clone());
                        let b = button(s.clone());
                        b.clicked()
                            .listen(move |_| clicks.borrow_mut().push(label.clone()));
                        b
                    })
                    .row_height(ROW_H)
                    .width(HOST_W)
                    .height(HOST_H),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        let buttons = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN")
            .find(openapp_platform::query::Query::type_name("Button"));
        assert!(buttons.len() >= VISIBLE,
        "[w6-05b2-i] the rows' Buttons are not nodes: {} Button nodes in the arena, want one per visible row",
        buttons.len());
        let host = rect_of_type(&h, "ListView");
        let at = openapp_geo::Point::new(host.origin.x + 20.0, host.origin.y + 2.5 * ROW_H);
        let _ = h.click_at(at);
        tick(&mut h);
        assert_eq!(
            *clicks.borrow(),
            vec!["row 2".to_string()],
            "[w6-05b2-i] a click on row 2's Button reaches exactly that Button"
        );
    })
}

/// Coordinator ruling Q1 (2026-10-11): the row's text classification and the
/// w5-74 interaction mask are two concerns. A row declares its text MODEL text
/// (`TextKind::Content`, an inherited cascade field) and masks nothing: a
/// Button in the row takes its own hover and press, while the row's Text takes
/// neither the uppercase nor the underline an ancestor declares for chrome.
/// The Button's own label is chrome and DOES take them — the control that the
/// ancestor's declaration is live.
#[test]
fn a_rows_text_is_content_and_its_button_keeps_its_own_hover_and_press() {
    on_main(|| {
        use openapp_widgets::Styled as _;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .text_transform(openapp_style::TextTransform::Uppercase)
                    .text_decoration(openapp_style::TextDecoration::Underline)
                    .child(
                        list_view(VecModel::from(labels()), move |s: &String, _| {
                            openapp_widgets::row()
                                .child(text(s.clone()))
                                .child(button("act"))
                        })
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                    ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        let host = rect_of_type(&h, "ListView");
        let row_y = host.origin.y + 2.5 * ROW_H;
        let button = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN")
            .find(openapp_platform::query::Query::type_name("Button"))
            .into_iter()
            .find(|id| {
                h.widget_bounds(*id)
                    .is_some_and(|r| row_y >= r.origin.y && row_y < r.origin.y + r.size.height)
            })
            .expect("[w6-05b2-i] row 2's Button is a node");
        let b = h.widget_bounds(button).expect("laid out");
        let at = openapp_geo::Point::new(
            b.origin.x + b.size.width / 2.0,
            b.origin.y + b.size.height / 2.0,
        );
        let bits = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .arena()
                .pseudo_state_bits(button)
        };

        let _ = h.mouse_move(at);
        tick(&mut h);
        assert_ne!(
            bits(&h) & openapp_widget::pseudo::HOVER,
            0,
            "[w6-05b2-i] the Button in row 2 does not hold its own hover (the row masked it)"
        );
        let _ = h.mouse_down(at);
        tick(&mut h);
        assert_ne!(
            bits(&h) & openapp_widget::pseudo::ACTIVE,
            0,
            "[w6-05b2-i] the Button in row 2 does not hold its own press (the row masked it)"
        );
        let _ = h.mouse_up(at);
        tick(&mut h);

        let window = h.window_id();
        let runtime = h.app_mut().runtime_mut(window).expect("MAIN");
        runtime.mark_root_paint_dirty_window_scoped();
        let mut painter = crate::common::MockPainter::new();
        runtime.paint(&mut painter);
        let keys: Vec<_> = painter
            .paragraph_records()
            .iter()
            .filter_map(|p| p.cache_key.clone())
            .collect();
        let texts: Vec<String> = keys
            .iter()
            .map(|k| k.paragraph_inputs_for_test().0.to_string())
            .collect();
        let value = keys
            .iter()
            .find(|k| {
                k.paragraph_inputs_for_test()
                    .0
                    .eq_ignore_ascii_case("row 2")
            })
            .unwrap_or_else(|| panic!("[w6-05b2-i] row 2's text did not paint; texts {texts:?}"));
        assert_eq!(value.paragraph_inputs_for_test().0, "row 2",
        "[w6-05b2-i] row 2's model text took the ancestor's chrome case transform; texts {texts:?}");
        assert_eq!(
            value.paragraph_text_kind_for_test(),
            openapp_paint::TextKind::Content,
            "[w6-05b2-i] row 2's text is not classified as model content"
        );
        assert_eq!(
            value.paragraph_decoration_for_test(),
            None,
            "[w6-05b2-i] row 2's model text took the ancestor's chrome underline"
        );
        assert!(texts.iter().any(|t| t == "ACT"),
        "control: the rows' Button labels are chrome and take the ancestor's uppercase; texts {texts:?}");
    })
}

/// A list declares ACTIVE_WITHIN while mounted full-bleed content keeps the
/// leaf bit; release clears the ancestor fact.
#[test]
fn a_list_declares_active_within_and_a_held_row_is_the_press_leaf() {
    on_main(|| {
        use openapp_style::{StyleTarget, Styleable as _};
        let declared = list_view(VecModel::from(labels()), |s: &String, _| text(s.clone()));
        assert!(
            declared.supports(StyleTarget::Active),
            "ListView declares the Active rung its ancestor press publication reaches"
        );
        assert!(
            declared.supports(StyleTarget::Hover),
            "control: ListView keeps its :hover rung (hover-within)"
        );

        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(
                    list_view(VecModel::from(labels()), |s: &String, _| text(s.clone()))
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        let host = rect_of_type(&h, "ListView");
        let at = openapp_geo::Point::new(host.origin.x + HOST_W / 2.0, host.origin.y + 2.5 * ROW_H);
        let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN");
        let list = *runtime
            .find(openapp_platform::query::Query::type_name("ListView"))
            .first()
            .expect("ListView node");
        let row_text = runtime
            .find(openapp_platform::query::Query::type_name("Text"))
            .into_iter()
            .find(|id| h.widget_bounds(*id).is_some_and(|r| r.contains(at)))
            .expect("[w6-05b2-i] row 2's Text is a node under the point");
        let bits = |h: &HeadlessHarness<WidgetApp>, id| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .arena()
                .pseudo_state_bits(id)
        };

        let _ = h.mouse_move(at);
        let _ = h.mouse_down(at);
        tick(&mut h);
        assert_ne!(
            bits(&h, row_text) & openapp_widget::pseudo::ACTIVE,
            0,
            "[w6-05b2-i] the held row's content is not the press leaf"
        );
        assert_eq!(bits(&h, list) & openapp_widget::pseudo::ACTIVE, 0,
        "[w6-05b2-i] the list holds ACTIVE although a row's content is the leaf — the :active rung would be reachable");
        assert_ne!(
            bits(&h, list) & openapp_widget::pseudo::ACTIVE_WITHIN,
            0,
            "W5-208 publishes the strict ancestor press fact while the leaf retains ACTIVE"
        );
        let _ = h.mouse_up(at);
        tick(&mut h);
        assert_eq!(
            bits(&h, list) & openapp_widget::pseudo::ACTIVE_WITHIN,
            0,
            "release clears the host fact"
        );
    })
}

/// Finding (narrow run 2026-10-11): a `Measured` owner's rows were IN FLOW
/// before their first placement, so they sized the list (measured in a
/// hugging modal: width 0 → 86 → 26 across frames). `OwnSize::Measured` says
/// its children never size the box: in a hugging row, a hugging modal and
/// under a floored ancestor (a stack measures its children before placing them),
/// a list of SHORT rows and a list of LONG rows have one width, on every one
/// of their first frames.
#[test]
fn a_measured_lists_rows_never_size_it() {
    on_main(|| {
        #[derive(Clone, Copy, Debug)]
        enum Host {
            Row,
            Modal,
            Stack,
        }
        fn widths(label: &'static str, host: Host) -> Vec<f32> {
            let app = WidgetApp::new(move || {
                let list = list_view(
                    VecModel::from(vec![label.to_string(), label.to_string()]),
                    |s: &String, _| text(s.clone()),
                )
                .row_height(ROW_H)
                .height(HOST_H);
                let hugging = openapp_widgets::row()
                    .align(openapp_layout::AlignItems::Start)
                    .child(list);
                match host {
                    Host::Row => WidgetApp::root(column().child(hugging)),
                    Host::Modal => WidgetApp::root(openapp_widgets::modal_dialog(
                        openapp_signals::Signal::new(true),
                        hugging,
                    )),
                    // A floored ancestor measures its children before their placement.
                    Host::Stack => WidgetApp::root(
                        column().child(
                            openapp_widgets::row()
                                .align(openapp_layout::AlignItems::Start)
                                .child(openapp_widgets::stack().child(hugging)),
                        ),
                    ),
                }
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            (0..4)
                .map(|_| {
                    tick(&mut h);
                    rect_of_type(&h, "ListView").size.width
                })
                .collect()
        }
        for host in [Host::Row, Host::Modal, Host::Stack] {
            let (short, long) = (
                widths("a", host),
                widths("a row far wider than the other list's", host),
            );
            assert_eq!(short, long,
            "[w6-05b2-i] ({host:?}) the list's width follows its rows — short rows {short:?}, long rows {long:?}: its rows sized it");
        }
    })
}

/// The `OwnSize::Measured` contract: a Measured owner is sized by its
/// measure on every committed frame, first solve included; its child never
/// sizes it. An owner measured 50×20 that places a 200×200 child inside its
/// box is 20 tall on each of the first three frames, and the sibling after it
/// sits 20 below it. (AP#18 (e), 2026-10-11: the re-solve after the restamp
/// keeps this; a shadow-side out-of-flow rule for Measured owners had no red
/// witness and was reverted.)
#[test]
fn a_measured_owner_is_sized_by_its_measure_on_every_committed_frame() {
    on_main(|| {
        use openapp_widget::{
            StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, WidgetArena,
        };
        const OWN: Size = Size {
            width: 50.0,
            height: 20.0,
        };
        struct Big;
        impl Renderable for Big {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Big {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size {
                    width: 200.0,
                    height: 200.0,
                }))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn layout_style(&self) -> openapp_widget::LayoutStyle {
                openapp_widget::LayoutStyle::default()
                    .with_width(openapp_style::Dimension::Px(200.0))
                    .with_height(openapp_style::Dimension::Px(200.0))
            }
            fn type_name(&self) -> &'static str {
                "W605b2iBig"
            }
        }
        struct Owner {
            child: RefCell<Option<Box<dyn Widget>>>,
            id: std::cell::Cell<Option<WidgetId>>,
        }
        impl Renderable for Owner {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Owner {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn type_name(&self) -> &'static str {
                "W605b2iMeasuredOwner"
            }
            fn children(&self, out: &mut Vec<WidgetId>) {
                out.extend(self.id.get());
            }
            fn register_children(&mut self, arena: &mut WidgetArena) {
                if let Some(child) = self.child.borrow_mut().take() {
                    self.id.set(Some(arena.insert_dyn(child).0));
                }
            }
            fn forget_child(&mut self, id: WidgetId) {
                if self.id.get() == Some(id) {
                    self.id.set(None);
                }
            }
            fn measure_context(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>>
            {
                Some(Box::new(|_| openapp_widget::Measured::new(OWN)))
            }
            fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
                Some(TaffyStyleContribution::structural(
                    openapp_widget::OwnSize::Measured,
                    Vec::new(),
                ))
            }
            fn structural_placement(
                &self,
                _: openapp_geo::LayoutDirection,
                _: &openapp_style::ComputedStyle,
                _: Size,
                _: &[openapp_widget::SolvedChild],
            ) -> Option<StructuralPlacement> {
                let id = self.id.get()?;
                let rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0, 0.0, 10.0, 10.0,
                );
                Some(StructuralPlacement::new(vec![
                    StructuralChildPlacement::new(id, rect),
                ]))
            }
        }
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .child(Owner {
                        child: RefCell::new(Some(Box::new(Big))),
                        id: std::cell::Cell::new(None),
                    })
                    .child(text("after")),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        let frames: Vec<(f32, f32)> = (0..3)
            .map(|_| {
                tick(&mut h);
                let owner = rect_of_type(&h, "W605b2iMeasuredOwner");
                let after = rect_of_type(&h, "Text");
                (owner.size.height, after.origin.y - owner.origin.y)
            })
            .collect();
        assert!(frames.iter().all(|&(height, gap)| height == OWN.height && gap == OWN.height),
        "[w6-05b2-i] a Measured owner was not sized by its measure (owner height, sibling offset) per frame: {frames:?} — want {} every frame",
        OWN.height);
    })
}

#[test]
fn a_scroll_root_row_has_its_extent_in_the_minting_tick() {
    on_main(|| {
        let controllers: Rc<RefCell<Vec<ScrollController>>> = Rc::default();
        let c2 = Rc::clone(&controllers);
        let app = WidgetApp::new(move || {
            let controllers = Rc::clone(&c2);
            WidgetApp::root(
                column().child(
                    list_view(VecModel::from(labels()), move |s: &String, _| {
                        let c = ScrollController::new();
                        controllers.borrow_mut().push(c.clone());
                        scroll_area(
                            column()
                                .child(text(s.clone()))
                                .child(text("a"))
                                .child(text("b"))
                                .child(text("c")),
                        )
                        .with_controller(c)
                        .height(ROW_H)
                    })
                    .row_height(ROW_H)
                    .width(HOST_W)
                    .height(HOST_H),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        tick(&mut h);
        let extent = controllers
            .borrow()
            .first()
            .map(|c| c.content_size_signal().peek());
        assert!(extent.is_some_and(|e| e.height > ROW_H),
        "[w6-05b2-i] a row that is a scroll root has no content extent after its minting tick: {extent:?} \
         (w6-05b2a's measured exception: the settle round commits it in that tick)");
    })
}

/// Q5 — the host keeps ONE synthetic item per row, and the row's own nodes
/// are that item's children (no second item node).
#[test]
fn a_rows_nodes_are_children_of_its_accessibility_item() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
        let mut rt = openapp_widget::Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(605_211).unwrap()));
        let lv = list_view(VecModel::from(labels()), |s: &String, _| text(s.clone()))
            .row_height(ROW_H)
            .height(HOST_H);
        let root = rt.insert_dyn_scoped(Box::new(lv)).0;
        rt.set_root(root);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        for _ in 0..2 { rt.tick(&[], WIN, &mut painter as &mut dyn openapp_paint::Painter); }
        let tree = rt.publish_full_ax_tree().into_accesskit();
        // w6-05b2-ii (ruling 3): the item carries no name — `row 3`'s text is
        // found by its own label and walked up to its item.
        let parent_of = |child: &accesskit::NodeId| tree.nodes.iter()
            .find(|(_, n)| n.children().contains(child)).map(|(id, _)| *id);
        let role_of = |id: &accesskit::NodeId| tree.nodes.iter().find(|(nid, _)| nid == id).map(|(_, n)| n.role());
        let items: Vec<accesskit::NodeId> = tree.nodes.iter()
            .filter(|(_, n)| n.role() != accesskit::Role::ListBoxOption && n.label() == Some("row 3"))
            .filter_map(|(id, _)| {
                let mut cursor = *id;
                loop {
                    cursor = parent_of(&cursor)?;
                    if role_of(&cursor) == Some(accesskit::Role::ListBoxOption) { return Some(cursor); }
                }
            })
            .collect();
        assert_eq!(items.len(), 1, "[w6-05b2-i] `row 3`'s content sits under {} item nodes, want exactly one", items.len());
        let item = &tree.nodes.iter().find(|(id, _)| *id == items[0]).expect("the item node").1;
        assert!(!item.children().is_empty(),
            "[w6-05b2-i] `row 3`'s item node has no children: the row's own nodes are not under its item");
        assert_eq!(item.label(), None,
            "[w6-05b2-ii] the row item carries no name of its own: its mounted content names it");
    });
    })
}

/// The mechanism's sites, by source presence (AP#15): the ONE keyed mounted
/// cache exists, ItemHost's rows go through w6-05b2a's door, and VirtualList
/// holds no per-prepare `TemplateContent` cache.
#[test]
fn the_keyed_mounted_cache_replaces_the_per_prepare_template_rows() {
    let vl = include_str!("../../src/virtual_list/widget.rs");
    let mounts = include_str!("../../../openapp-widget/src/reactive_mount.rs");
    let items = include_str!("../../../openapp-widget/src/items.rs");
    let mut findings = Vec::new();
    // The field's declaration, not a mention (a comment may name it).
    if vl.contains(&["prepared_rows: ", "RefCell"].concat()) {
        findings.push("virtual_list/widget.rs still holds `prepared_rows` (TemplateContent rebuilt per prepare)");
    }
    if !mounts.contains(&["pub(crate) struct Keyed", "Mounts"].concat())
        && !mounts.contains(&["pub struct Keyed", "Mounts"].concat())
    {
        findings.push("reactive_mount.rs has no `KeyedMounts` (the one keyed mounted cache)");
    }
    if !items.contains(&["request_row", "_commit("].concat()) {
        findings.push("items.rs never calls `request_row_commit(` (ItemHost's rows do not go through w6-05b2a's door)");
    }
    assert!(
        findings.is_empty(),
        "[w6-05b2-i] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}
