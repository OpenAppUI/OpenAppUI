//! **Controls keep the promise their rustdoc makes.**
//!
//! - `Grid::child` auto-places at column 0 of the row after every row an
//!   earlier child occupies (explicit placements and spans included): the row
//!   index read back from the grid's own placement list, not pixel geometry.
//! - A checkbox is a Space control: Enter neither shows the pressed look nor
//!   toggles it; Space does both.
//! - A `TextRun` coloured with a theme role repaints in the new theme's
//!   resolved role after a theme switch.
//! - A disabled `SearchField` takes no typed text, is no tab stop, publishes
//!   the disabled state, and its clear button is inert.
//! - `Container::drag_source` dragged onto `Container::drop_target` delivers
//!   the payload.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, WindowId};
use openapp_signals::Signal;
use openapp_widget::{pseudo, TaffyStyleContribution, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    button, checkbox, column, container, search_field, text, text_run, text_spans, with_theme,
    Grid, TriState,
};

use crate::common::on_main;

// ── Grid auto-placement ─────────────────────────────────────────────────────

/// The anchor row of every child of the grid `build` returns, in declaration
/// order, read from the grid's placement list once it is mounted.
fn placed_rows(build: fn() -> Grid) -> Vec<usize> {
    let app = WidgetApp::new(move || WidgetApp::root(build()));
    let mut h = crate::common::MountSpec::new(WIN).unpainted().install(app);
    let _ = h.advance(Duration::from_millis(16));
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let arena = rt.arena();
    let mut stack: Vec<WidgetId> = rt.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        let widget = arena.get(id).expect("a mounted node");
        if widget.type_name() == "Grid" {
            return match widget.taffy_style_contribution() {
                Some(TaffyStyleContribution::GridContainer { placements, .. }) => {
                    placements.iter().map(|p| p.row).collect()
                }
                _ => panic!("a Grid contributes a GridContainer"),
            };
        }
        let mut children = Vec::new();
        widget.children(&mut children);
        stack.extend(children);
    }
    panic!("no Grid is mounted");
}

/// `(what, build the grid, the expected anchor rows)`.
type GridCase = (&'static str, fn() -> Grid, Vec<usize>);

#[test]
fn grid_child_auto_places_after_every_occupied_row() {
    on_main(|| {
        let cases: [GridCase; 4] = [
            (
                "child(a).child(b)",
                || Grid::new().child(text("a")).child(text("b")),
                vec![0, 1],
            ),
            (
                "child_at(0, 5, a).child(b)",
                || Grid::new().child_at(0, 5, text("a")).child(text("b")),
                vec![5, 6],
            ),
            (
                "child_at_span(0, 0, 1, 3, a).child(b)",
                || {
                    Grid::new()
                        .child_at_span(0, 0, 1, 3, text("a"))
                        .child(text("b"))
                },
                vec![0, 3],
            ),
            (
                "child_at(1, 0, a).child_at(0, 0, b).child(c)",
                || {
                    Grid::new()
                        .child_at(1, 0, text("a"))
                        .child_at(0, 0, text("b"))
                        .child(text("c"))
                },
                vec![0, 0, 1],
            ),
        ];
        let mut findings = Vec::new();
        for (what, grid, want) in cases {
            let got = placed_rows(grid);
            if got != want {
                findings.push(format!("{what}: rows {got:?}, want {want:?}"));
            }
        }
        assert!(
            findings.is_empty(),
            "Grid::child places at column 0 of 1 + the largest occupied row\n{}",
            findings.join("\n")
        );
    });
}

// ── Checkbox: a Space control ───────────────────────────────────────────────

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

#[test]
fn enter_on_a_checkbox_neither_presses_nor_toggles_it() {
    on_main(|| {
        let value = Signal::new(TriState::Off);
        let slot: Signal<Option<WidgetId>> = Signal::new(None);
        let app = {
            let value = value.clone();
            let slot = slot.clone();
            WidgetApp::new(move || {
                WidgetApp::root(checkbox("Subscribe", value.clone()).publish_id(&slot))
            })
        };
        let mut h = crate::common::MountSpec::new(WIN).unpainted().install(app);
        let _ = h.advance(Duration::from_millis(16));
        let _ = h.press_key(Key::Tab);
        let id = slot.peek().expect("the checkbox publishes its id");
        let pressed = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("main runtime")
                .arena()
                .pseudo_state_bits(id)
                & pseudo::PRESSED
                != 0
        };

        let _ = crate::common::key_down(&mut h, Key::Enter);
        let pressed_on_enter = pressed(&h);
        let _ = h.dispatch_event(&openapp_platform::input_recipe::KeyUp::new(Key::Enter).build());
        let _ = h.advance(Duration::from_millis(16));
        let after_enter = value.peek();

        let _ = crate::common::key_down(&mut h, Key::Space);
        let pressed_on_space = pressed(&h);
        let _ = h.dispatch_event(&openapp_platform::input_recipe::KeyUp::new(Key::Space).build());
        let _ = h.advance(Duration::from_millis(16));
        let after_space = value.peek();

        assert!(
            pressed_on_space && after_space == TriState::On,
            "vacuity guard: the focused checkbox presses and toggles on Space \
             (pressed {pressed_on_space}, value {after_space:?})"
        );
        assert!(
            !pressed_on_enter,
            "Enter must not show the pressed look on a Space-only checkbox"
        );
        assert_eq!(
            after_enter,
            TriState::Off,
            "Enter must not toggle a checkbox"
        );
    });
}

// ── TextRun: a theme colour follows a theme switch ──────────────────────────

/// An app role no stock theme paints, so a probe ink on screen can only be
/// the run's.
const RUN_INK: openapp_style::AppColorRole =
    openapp_style::AppColorRole::new("h2-lane1.run-ink", openapp_style::ColorRole::Primary);

fn count_ink(frame: &openapp_platform::headless::Frame, ink: openapp_paint::Color) -> usize {
    let want = [ink.r(), ink.g(), ink.b()];
    frame
        .rgba()
        .chunks_exact(4)
        .filter(|px| px[..3] == want)
        .count()
}

#[test]
fn a_role_coloured_run_repaints_in_the_new_theme() {
    on_main(|| {
        let ink_a = openapp_paint::Color::rgb(3, 250, 7);
        let ink_b = openapp_paint::Color::rgb(250, 3, 7);
        let spec = Signal::new(openapp_style::ThemeSpec::light().with_role(RUN_INK, ink_a));
        let app = {
            let spec = spec.clone();
            WidgetApp::new(move || {
                WidgetApp::root(with_theme(
                    spec.clone(),
                    text_spans([text_run("MMMM").color(RUN_INK).font_size(48.0)]),
                ))
            })
        };
        let mut h = crate::common::MountSpec::new(Size {
            width: 320.0,
            height: 120.0,
        })
        .install(app);
        let _ = h.advance(Duration::from_millis(16));
        let before = h.snapshot();
        assert!(
            count_ink(&before, ink_a) > 0 && count_ink(&before, ink_b) == 0,
            "vacuity guard: the run paints in theme A's role colour only \
             (A pixels {}, B pixels {})",
            count_ink(&before, ink_a),
            count_ink(&before, ink_b)
        );
        spec.set(openapp_style::ThemeSpec::light().with_role(RUN_INK, ink_b));
        let _ = h.advance(Duration::from_millis(16));
        let _ = h.advance(Duration::from_millis(16));
        let after = h.snapshot();
        assert!(
            count_ink(&after, ink_b) > 0,
            "after the theme switch the run paints in the new theme's role colour"
        );
        assert_eq!(
            count_ink(&after, ink_a),
            0,
            "no pixel keeps the old theme's role colour after the switch"
        );
    });
}

// ── SearchField::disabled ───────────────────────────────────────────────────

/// A search field (enabled or disabled) holding `"abc"` above a button; the
/// observations the disabled contract names.
struct SearchObservation {
    field_is_a_tab_stop: bool,
    typed_reaches_query: bool,
    published_disabled: bool,
    clear_clears: bool,
}

fn observe_search_field(disabled: bool) -> SearchObservation {
    const FIELD_W: f32 = 200.0;
    let query = Signal::new(String::from("abc"));
    let after: Signal<Option<WidgetId>> = Signal::new(None);
    let app = {
        let query = query.clone();
        let after = after.clone();
        WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(openapp_widget::Sizable::width(
                        search_field(query.clone()).disabled(disabled),
                        FIELD_W,
                    ))
                    .child(button("After").publish_id(&after)),
            )
        })
    };
    let mut h = crate::common::MountSpec::new(Size {
        width: 320.0,
        height: 160.0,
    })
    .install(app);
    let _ = h.advance(Duration::from_millis(16));
    let after_id = after.peek().expect("the button publishes its id");
    let tab_order = h.tab_order();
    let field_is_a_tab_stop = tab_order.iter().any(|id| *id != after_id);
    let nodes: Vec<openapp_widget::AccessibilityNode> = h
        .ax_walk()
        .into_iter()
        .map(|hit| hit.node)
        .filter(|n| n.role == openapp_a11y::AxRole::SearchField)
        .collect();
    let published_disabled = nodes.first().is_some_and(|n| n.state.disabled);
    // Tab to the first stop (the field, when it is one), then type.
    let _ = h.press_key(Key::Tab);
    let _ = h.advance(Duration::from_millis(16));
    h.type_str("x");
    let _ = h.advance(Duration::from_millis(16));
    let typed_reaches_query = query.peek().contains('x');
    // The clear button sits at the trailing end of the field.
    query.set(String::from("abc"));
    let _ = h.advance(Duration::from_millis(16));
    let clear = openapp_geo::Point::new(FIELD_W - 14.0, 12.0);
    let _ = h.mouse_down(clear);
    let _ = h.mouse_up(clear);
    let _ = h.advance(Duration::from_millis(16));
    let clear_clears = query.peek().is_empty();
    SearchObservation {
        field_is_a_tab_stop,
        typed_reaches_query,
        published_disabled,
        clear_clears,
    }
}

#[test]
fn a_disabled_search_field_takes_no_input_and_is_announced_unavailable() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let enabled = observe_search_field(false);
        assert!(
            enabled.field_is_a_tab_stop
                && enabled.typed_reaches_query
                && !enabled.published_disabled
                && enabled.clear_clears,
            "vacuity guard: an enabled field is a tab stop, takes typing, is not \
             announced disabled and its clear button clears (tab stop {}, typed {}, \
             disabled {}, clear {})",
            enabled.field_is_a_tab_stop,
            enabled.typed_reaches_query,
            enabled.published_disabled,
            enabled.clear_clears
        );
        let disabled = observe_search_field(true);
        let mut findings = Vec::new();
        if disabled.field_is_a_tab_stop {
            findings.push("the disabled field is still a tab stop");
        }
        if disabled.typed_reaches_query {
            findings.push("typing reached the disabled field's query");
        }
        if !disabled.published_disabled {
            findings.push("the disabled field is not announced disabled");
        }
        if disabled.clear_clears {
            findings.push("the disabled field's clear button cleared the query");
        }
        assert!(findings.is_empty(), "{}", findings.join("\n"));
    });
}

// ── Container::drag_source → Container::drop_target ─────────────────────────

#[test]
fn a_container_drag_source_delivers_its_payload_to_a_container_drop_target() {
    on_main(|| {
        let delivered: Signal<Option<String>> = Signal::new(None);
        let app = {
            let delivered = delivered.clone();
            WidgetApp::new(move || {
                let delivered = delivered.clone();
                WidgetApp::root(
                    column()
                        .child(openapp_widget::Sizable::height(
                            openapp_widget::Sizable::width(
                                container().body(text("Drag me")).drag_source(
                                    openapp_widget::DragSourceDecl::new(|_| {
                                        String::from("report.pdf")
                                    }),
                                ),
                                160.0,
                            ),
                            40.0,
                        ))
                        .child(openapp_widget::Sizable::height(
                            openapp_widget::Sizable::width(
                                container().body(text("Drop here")).drop_target(
                                    openapp_widget::DropDecl::new(move |payload: String, _| {
                                        delivered.set(Some(payload))
                                    }),
                                ),
                                160.0,
                            ),
                            40.0,
                        )),
                )
            })
        };
        let mut h = crate::common::MountSpec::new(Size {
            width: 160.0,
            height: 80.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let start = openapp_geo::Point::new(40.0, 20.0);
        let over = openapp_geo::Point::new(40.0, 60.0);
        let _ = h.mouse_down(start);
        let _ = h.mouse_move(over);
        h.tick_until_idle();
        let _ = h.mouse_up(over);
        h.tick_until_idle();
        assert_eq!(
            delivered.peek().as_deref(),
            Some("report.pdf"),
            "the dragged container's payload reaches the drop target"
        );
    });
}
