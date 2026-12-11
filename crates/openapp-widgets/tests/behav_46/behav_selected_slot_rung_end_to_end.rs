//! **The `selected` rung, on MOUNTED widgets, through the real pipeline**
//! (card `styleable-adoption`, family 1).
//!
//! The card gave the persistent ON state — checked, on, latched, the open
//! trigger, the chosen segment — one storage and one rung of the one ladder:
//!
//! ```text
//! base < selected < hover < focus < active < disabled
//! ```
//!
//! [`conf_style_one_selected_mechanism`] pins that the API exists and that no
//! widget kept a private spelling beside it. That is a SOURCE arm: it would
//! stay green if the slot were declared, stored, and then never resolved. The
//! arms here are the behavioural half — real widgets, real input, real
//! framebuffer pixels:
//!
//! 1. [`selected_outranks_the_press_and_yields_to_disabled`] — the two
//!    orderings that make `selected` a RUNG and not just a sixth slot: a
//!    latched widget keeps its ON look while the pointer holds it down, and
//!    `:disabled` still wins over both.
//! 2. [`a_hovered_option_washes_and_its_neighbour_does_not`] — the
//!    per-option / per-segment resolve. A state that belongs to ONE part of a
//!    compound control must not shade the whole control (the Support-Desk
//!    finding that made `SegmentedControl` track its hovered band, now also
//!    true of `RadioGroup`, which did not react to a pointer at all before).
//! 3. [`a_declared_selected_fill_still_answers_the_pointer`] — the limitation
//!    card `styleable-adoption` witnessed on purpose, now REMOVED.
//!
//! # Arm 3 was a report, and card `w3-13` flipped it
//!
//! While `selected` resolved ABOVE `:active`, a widget's SELECTED fill covered
//! the hover / press wash: declare `.selected_style(background = X)` and the
//! control stopped visibly reacting to the pointer while it was ON. The stock
//! packs dodged it by compositing the live wash INTO the selected slot
//! (`defaults::chip_slots(theme, variant, wash)`) — maths a caller had no way
//! to reproduce. Family 1 asserted that limitation rather than tolerate it as
//! folklore, and named the card that would flip the assertion.
//!
//! This is the flip. A pointer state is now a translucent LAYER that composes
//! over whatever is beneath it, `selected` sits below the pointer states, and
//! a declared ON fill keeps answering the pointer. The arm is re-pointed, not
//! deleted, and it is driven by the STYLEABLE ROSTER rather than by one
//! hand-picked widget: every widget that reports a persistent ON state owes
//! this behaviour, so omitting one has to be an explicit, reasoned entry.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme};
use openapp_widget::Sizable as _;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{column, radio_group, segmented_control, spacer_of, toggle_button};

use crate::common::on_main;

const PRESS: Color = Color::rgb(0xC0, 0x20, 0x20);
const ON: Color = Color::rgb(0x20, 0xC0, 0x20);
const OFF: Color = Color::rgb(0x20, 0x20, 0xC0);
const WASH: Color = Color::rgb(0xE0, 0x10, 0x90);

const WIN: Size = Size {
    width: 360.0,
    height: 200.0,
};

/// What the pointer does to the mounted widget before the pixel is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drive {
    /// No pointer at all — the widget is parked at rest.
    Idle,
    /// The pointer rests on the widget (HOVER).
    Hover,
    /// The pointer is held DOWN on the widget (HOVER + ACTIVE/pressed).
    Press,
}

/// Mount `build`, drive the pointer at `at` (a fraction of the widget's own
/// bounds, so an arm names WHERE it points instead of a magic number), and
/// read the framebuffer pixel at `sample`.
///
/// Everything here is the production path: a real `WidgetApp`, the real event
/// dispatch, and the real framebuffer — a resolve that never reaches a painter
/// cannot pass.
fn mounted_pixel(
    build: fn() -> Box<dyn Widget>,
    drive: Drive,
    at: (f32, f32),
    sample: (f32, f32),
) -> [u8; 3] {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(20.0))
                .child(openapp_widgets::row().child(spacer_of(20.0)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
    // The widget under test is the second child of the fixture's outer Row
    // (the first Row in pre-order). Not `tab_order()[0]`: a DISABLED control
    // is not Tab-reachable (card w3-05), and one fixture here is disabled.
    let id = {
        let rt = openapp_widgets_testkit::main_runtime(&h);
        let row = rt.find(openapp_platform::query::Query::of::<openapp_widgets::Row>())[0];
        let mut kids = Vec::new();
        rt.arena()
            .get(row)
            .expect("fixture row")
            .children(&mut kids);
        kids[1]
    };
    let r: Rect = h.widget_bounds(id).expect("mounted widget bounds");
    let point = |f: (f32, f32)| {
        Point::new(
            r.origin.x + r.size.width * f.0,
            r.origin.y + r.size.height * f.1,
        )
    };
    match drive {
        Drive::Idle => {}
        Drive::Hover => {
            let _ = h.mouse_move(point(at));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        Drive::Press => {
            let _ = h.mouse_move(point(at));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.mouse_down(point(at));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
    }
    let p = point(sample);
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let o = ((p.y as usize) * (w as usize) + (p.x as usize)) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// A state declaration that also pins the slot's OPACITY and its WASH.
///
/// The stock state slots carry an opacity of their own (a Secondary button's
/// `:active` and `selected` are both a 0.7 dim), and the ladder overlays PER
/// FIELD — so declaring only `background` leaves the pack's dim in place and
/// the pixel arrives blended. That is correct resolution, and it would make
/// these arms read a colour nobody wrote; pinning `opacity` keeps each arm
/// about the rung it is testing.
fn opaque_fill(c: Color) -> Style {
    Style::default()
        .with_background(c)
        .with_opacity(1.0)
        // Pinned when the w3-13 reorder landed: three arms started reading a
        // BLENDED colour (`[202, 67, 67]` where they wrote `[192, 32, 32]`),
        // which was the stock layer composing over a declared fill — the new
        // behaviour working, not a defect. An arm about WHICH RUNG WON has to
        // read the colour it wrote, so it pins the two fields the pack would
        // otherwise contribute to the same pixel.
        .with_wash(openapp_style::ThemeColor::TRANSPARENT)
}

/// The two orderings that make `selected` a RUNG of the w3-13 ladder: a
/// DECLARED press outranks it, and `:disabled` still outranks everything.
///
/// A ToggleButton bound ON declares three distinguishable fills. Whichever one
/// reaches the framebuffer names the rung that won.
///
/// # Why the press wins here, and the stock wash does not hide the latch
///
/// Card `w3-13` moved `selected` BELOW the pointer states so a stock wash can
/// compose over a declared ON fill (see
/// [`a_declared_selected_fill_still_answers_the_pointer`]). The same reorder
/// means that a CALLER who declares BOTH `.selected_style(fill)` and
/// `.active_style(fill)` gets the press fill while the pointer is held — the
/// ordinary per-field overlay, and the caller's own stated intent for "while
/// pressed, look like this". Stock packs cannot collide this way: after this
/// card a stock pointer rung declares only its wash
/// (`conf_style_composing_washes`).
#[test]
fn a_declared_press_outranks_the_latch_and_disabled_still_wins() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let latched = || -> Box<dyn Widget> {
            Box::new(
                toggle_button("On", Signal::new(true))
                    .style(opaque_fill(OFF))
                    .active_style(opaque_fill(PRESS))
                    .selected_style(opaque_fill(ON)),
            )
        };

        assert_eq!(
            mounted_pixel(latched, Drive::Idle, (0.5, 0.5), (0.08, 0.5)),
            rgb(ON),
            "a latched toggle at rest paints its `selected` fill — the rung \
             resolves at all"
        );
        assert_eq!(
            mounted_pixel(latched, Drive::Press, (0.5, 0.5), (0.08, 0.5)),
            rgb(PRESS),
            "held DOWN, a latched toggle that ALSO declares `.active_style(..)` \
             paints the press fill: after card `w3-13` the ladder is `base < \
             selected < hover < focus < active < disabled`, so a caller's press \
             declaration overlays their ON declaration per field. Reading ON here \
             means the reorder did not reach the resolver"
        );

        let latched_disabled = || -> Box<dyn Widget> {
            Box::new(
                toggle_button("On", Signal::new(true))
                    .disabled(true)
                    .style(opaque_fill(OFF))
                    .selected_style(opaque_fill(ON))
                    .disabled_style(opaque_fill(PRESS)),
            )
        };
        assert_eq!(
            mounted_pixel(latched_disabled, Drive::Idle, (0.5, 0.5), (0.08, 0.5)),
            rgb(PRESS),
            "`:disabled` applies LAST (ARCH §8.4), so it wins over `selected` — \
             a disabled latched control must not advertise itself as live"
        );
    });
}

/// A state that belongs to ONE part of a compound control shades that part
/// only. Driven with a REAL pointer, because the band under the pointer is
/// what decides — a synthetic HOVER bit knows no band.
#[test]
fn a_hovered_option_washes_and_its_neighbour_does_not() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        // ── SegmentedControl: three segments, the pointer on the LAST one ──
        let bar = || -> Box<dyn Widget> {
            Box::new(
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B")
                    .segment(2u8, "C")
                    .hover_style(opaque_fill(WASH)),
            )
        };
        assert_eq!(
            mounted_pixel(bar, Drive::Hover, (0.85, 0.5), (0.85, 0.5)),
            rgb(WASH),
            "the segment under the pointer takes the `.hover_style(..)` wash"
        );
        assert_ne!(
            mounted_pixel(bar, Drive::Hover, (0.85, 0.5), (0.16, 0.5)),
            rgb(WASH),
            "its NEIGHBOUR must not: a hover belongs to ONE segment, and \
             shading the whole bar is the Support-Desk finding this control \
             was fixed for"
        );

        // ── RadioGroup: the same claim, on a control that did not react to a
        //    pointer at all before this card. Vertical, so the options differ
        //    in Y.
        let group = || -> Box<dyn Widget> {
            Box::new(
                radio_group(Signal::new(0u8))
                    .option(0u8, "A")
                    .option(1u8, "B")
                    // A definite width so each arm can sample a point inside
                    // the option CELL and clear of the dot and its label.
                    .width(220.0)
                    .hover_style(opaque_fill(WASH)),
            )
        };
        assert_eq!(
            mounted_pixel(group, Drive::Hover, (0.5, 0.8), (0.9, 0.8)),
            rgb(WASH),
            "the radio option under the pointer takes the wash"
        );
        assert_ne!(
            mounted_pixel(group, Drive::Hover, (0.5, 0.8), (0.9, 0.2)),
            rgb(WASH),
            "the option ABOVE it must not — the group resolves per option, not \
             once for the whole group"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// Arm 3 — every widget with a persistent ON state still answers the pointer.
// ─────────────────────────────────────────────────────────────────────────────

/// One widget that reports a persistent ON state, built ON with a declared
/// opaque `selected` fill, plus the accessible label the arm locates it by.
struct OnDrive {
    /// The name `styleable_roster` gives the implementing type.
    name: &'static str,
    /// A label the mounted widget publishes to the accessibility tree.
    label: &'static str,
    /// The widget, built ON, declaring `.selected_style(opaque_fill(ON))`.
    build: fn() -> Box<dyn Widget>,
}

/// A widget with a persistent ON state — witnessed, or excluded WITH a reason.
enum OnCase {
    /// Built ON. The frame it paints at rest must differ from the frame it
    /// paints under the pointer.
    Driven(OnDrive),
    /// This widget's ON state cannot be observed from a framebuffer: the name,
    /// then why. An entry, never a silence — the completeness arm below still
    /// demands the widget appear here.
    NotObservable(&'static str, &'static str),
}

impl OnCase {
    fn name(&self) -> &'static str {
        match self {
            Self::Driven(d) => d.name,
            Self::NotObservable(name, _) => name,
        }
    }
}

/// The ON-state roster, one entry per widget that accepts `.selected_style(..)`.
///
/// Membership is NOT hand-picked: [`on_cases_cover_every_selected_capable_widget`]
/// reconciles this table against every roster case whose widget answers
/// `supports(StyleTarget::Selected)`, so a widget that grows a persistent ON
/// state cannot slip past this arm by not being listed.
const ON_CASES: &[OnCase] = &[
    OnCase::Driven(OnDrive {
        name: "ToggleButton",
        label: "Bold",
        build: || {
            Box::new(toggle_button("Bold", Signal::new(true)).selected_style(opaque_fill(ON)))
        },
    }),
    OnCase::Driven(OnDrive {
        name: "Checkbox",
        label: "Enable",
        build: || {
            Box::new(
                openapp_widgets::checkbox("Enable", Signal::new(true))
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "Switch",
        label: "Wifi",
        build: || {
            Box::new(
                openapp_widgets::switch(Signal::new(true))
                    .label("Wifi")
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "Chip",
        label: "Tag",
        build: || {
            Box::new(
                openapp_widgets::chip::chip("Tag")
                    .value(Signal::new(true))
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "RadioGroup",
        // The PICKED option: the surface the declared ON fill paints.
        label: "A",
        build: || {
            Box::new(
                radio_group(Signal::new(0u8))
                    .option(0u8, "A")
                    .option(1u8, "B")
                    .width(220.0)
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "SegmentedControl",
        // The selected SEGMENT, for the same reason.
        label: "A",
        build: || {
            Box::new(
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B")
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    // styleable-adoption family 4 — the ON surface is the selected ITEM: the
    // row whose `selected` is on, the active tab, the selected list / table
    // row (each located by its own accessible name).
    OnCase::Driven(OnDrive {
        name: "SelectableRow",
        label: "Row",
        build: || {
            Box::new(
                openapp_widgets::selectable_row(openapp_widgets::text("Row"))
                    .selected(Signal::new(true))
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "TabPanel",
        label: "A",
        build: || Box::new(crate::styleable_roster::roster_tabs().selected_style(opaque_fill(ON))),
    }),
    // A list / table is located by its OWN node (named here): the pointer then
    // lands on its centre, which is on a row of the three — the arm asks
    // whether the control still answers the pointer with a declared ON fill.
    OnCase::Driven(OnDrive {
        name: "ListView",
        label: "rows-list",
        build: || {
            // Card `w5-24`: the list selects by the row's item.
            let row = crate::styleable_roster::roster_rows()[1].clone();
            Box::new(
                crate::styleable_roster::roster_list()
                    .selection(
                        Signal::new(openapp_model::Selection::single(row)),
                        |s: &String| s.clone(),
                    )
                    .accessibility_role(openapp_a11y::AxRole::ListBox)
                    .accessibility_label("rows-list")
                    // A definite box of its three rows: a list FILLS (in this
                    // mount's hugging row it would get no width), and empty
                    // list area under the pointer (rightly) washes nothing.
                    .width(160.0)
                    .height(3.0 * openapp_widgets_testkit::stock_body_row())
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "TableView",
        label: "rows-table",
        build: || {
            Box::new(
                crate::styleable_roster::roster_table()
                    .selection(
                        Signal::new(openapp_model::Selection::single(1)),
                        |table_row| table_row.index(),
                    )
                    .accessibility_role(openapp_a11y::AxRole::Grid)
                    .accessibility_label("rows-table")
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "Tree",
        label: "rows-tree",
        build: || {
            Box::new(
                crate::styleable_roster::roster_tree()
                    .selection(Signal::new(openapp_model::Selection::single(
                        openapp_widgets::TreeNodeId::from_hash(&"r1"),
                    )))
                    .accessibility_role(openapp_a11y::AxRole::Tree)
                    .accessibility_label("rows-tree")
                    .width(160.0)
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::Driven(OnDrive {
        name: "ColumnView",
        label: "rows-columns",
        build: || {
            Box::new(
                crate::styleable_roster::roster_columns()
                    .selection(Signal::new(openapp_model::Selection::single(1u32)))
                    .accessibility_role(openapp_a11y::AxRole::Tree)
                    .accessibility_label("rows-columns")
                    .selected_style(opaque_fill(ON)),
            )
        },
    }),
    OnCase::NotObservable(
        "Menu",
        "its ON state (the highlighted row) IS the pointer and keyboard target: a hover \
         moves the highlight instead of layering over it, and a press activates the row \
         and closes the menu — `:hover` / `:active` are rejected at its builder \
         (styleable-adoption family 4)",
    ),
    OnCase::NotObservable(
        "CommandPalette",
        "the declaring node is a zero-size overlay wrapper: its ON state (the \
         keyboard-selected result row) paints in the MOUNTED panel, a popup placed \
         over the window, never inside the wrapper's own box — and the selected row \
         is the palette's highlight, which takes no pointer layer (styleable-adoption \
         family 4, C9)",
    ),
    // MEASURED in card `styleable-adoption`, not assumed: this trigger opens
    // its menu on `MouseDown`, so the open panel covers the trigger rect in the
    // very frame the ON state begins. A framebuffer comparison would compare
    // the panel with itself. `:active` is rejected at its builder for the same
    // structural reason.
    OnCase::NotObservable(
        "MenuButton",
        "its ON state IS the open menu panel, which covers the trigger it would be read \
         from (measured in `styleable-adoption`)",
    ),
];

/// Mount `build` and return the whole framebuffer, at rest and under `drive`.
///
/// The WHOLE frame, not a sampled pixel: the invariant is "the control still
/// visibly answers the pointer", and pinning it to one coordinate would make
/// the arm about this widget's geometry instead. Every widget here paints its
/// ON surface somewhere in its own bounds, and that is all the arm needs.
fn mounted_frames(case: &OnDrive, drive: Drive) -> Vec<u8> {
    let build = case.build;
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(20.0))
                .child(openapp_widgets::row().child(spacer_of(20.0)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
    // Located through the ACCESSIBILITY tree, not the tab order: a Chip is
    // only focusable once it is clickable or removable, so a tab-order lookup
    // would quietly exclude exactly the widgets this arm exists to cover. The
    // label is the one each case publishes, and the rect AX reports is the
    // control's real ink.
    // The SMALLEST node carrying the label: a compound control publishes both
    // the container and the part (a SegmentedControl's TabList takes the
    // selected segment's name, so "A" matches twice), and the part is the
    // surface the declared ON fill paints — which is where the pointer has to
    // land for a per-part resolve to answer at all.
    let r: Rect = h
        .find(openapp_platform::query::Query::label(case.label))
        .into_ax()
        .into_iter()
        .filter_map(|hit| hit.bounds)
        .min_by(|a, b| {
            let area = |r: &Rect| r.size.width * r.size.height;
            area(a).total_cmp(&area(b))
        })
        .unwrap_or_else(|| {
            panic!(
                "`{}`: no accessible node labelled `{}` with bounds",
                case.name, case.label
            )
        });
    let centre = Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    );
    match drive {
        Drive::Idle => {}
        Drive::Hover => {
            let _ = h.mouse_move(centre);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        Drive::Press => {
            let _ = h.mouse_move(centre);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.mouse_down(centre);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
    }
    h.framebuffer_rgba()
}

/// **The flip.** A caller's declared ON fill no longer swallows the pointer
/// feedback: the stock wash composes over it, so a styled control that is ON
/// still answers hover and press.
///
/// Card `styleable-adoption` asserted the opposite here, on purpose, and named
/// this card. Re-pointed — never deleted.
#[test]
fn a_declared_selected_fill_still_answers_the_pointer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut mute = Vec::new();
        for case in ON_CASES {
            let OnCase::Driven(driven) = case else {
                continue;
            };
            let name = driven.name;
            let idle = mounted_frames(driven, Drive::Idle);
            // Judged on EITHER pointer state: a widget that rejects `:active`
            // still answers a pointer resting on it, and one that takes both
            // only has to answer one of them to be alive.
            let pressed = mounted_frames(driven, Drive::Press);
            let hovered = mounted_frames(driven, Drive::Hover);
            if pressed == idle && hovered == idle {
                mute.push(format!(
                    "{name}: declared `.selected_style(background)` and the frame is \
                     IDENTICAL under both hover and press — a caller who styles the ON \
                     look has silenced the control's pointer feedback. After card \
                     `w3-13` the stock pointer state is a translucent layer that \
                     composes OVER the declared fill, so this must differ."
                ));
            }
        }
        assert!(
            mute.is_empty(),
            "{} control(s) with a declared ON look stop answering the pointer:\n  {}",
            mute.len(),
            mute.join("\n  ")
        );
    });
}

/// Completeness: the ON roster above covers every widget that reports a
/// persistent ON state, so nothing is exempt by omission.
#[test]
fn on_cases_cover_every_selected_capable_widget() {
    // Asking a roster widget what it supports BUILDS it. The composed editors
    // hold a text model and thread-owned signal state from construction, so
    // they are built where every other case is: on the worker's main thread.
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let listed: std::collections::BTreeSet<&str> = ON_CASES.iter().map(OnCase::name).collect();
        let capable: std::collections::BTreeSet<&str> = crate::styleable_roster::roster()
            .into_iter()
            .filter(|c| (c.supports)(openapp_style::StyleTarget::Selected))
            .map(|c| c.name)
            .collect();
        let missing: Vec<&str> = capable.difference(&listed).copied().collect();
        let stale: Vec<&str> = listed.difference(&capable).copied().collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "the ON roster has drifted from the widgets that ACCEPT `.selected_style(..)`:\n  \
             accepts it, not witnessed here: {missing:?}\n  witnessed here, no longer \
             accepts it: {stale:?}\n(a widget that accepts the target owes the behaviour; \
             if it has no persistent ON state it should REJECT the target at its builder, \
             the way `MenuButton` rejects `:active`)"
        );
    });
}

/// An excluded widget states WHY. A bare exclusion is the exemption list this
/// suite exists to refuse — the same discipline
/// `conf_style_surface_paint_primitives` holds its `NotSurface` answers to.
#[test]
fn a_not_observable_entry_states_why() {
    let mute: Vec<&str> = ON_CASES
        .iter()
        .filter_map(|case| match case {
            OnCase::NotObservable(name, reason) if reason.trim().len() < 40 => Some(*name),
            _ => None,
        })
        .collect();
    assert!(
        mute.is_empty(),
        "these widgets are excused from the ON sweep without saying why: {mute:?}"
    );
}

/// Discriminator control: the frame comparison SEES a difference when the
/// pointer changes something, so a green arm above cannot be a harness that
/// stopped driving.
#[test]
fn control_the_frame_comparison_sees_the_pointer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        // A plain toggle with a declared HOVER fill: nothing subtle, nothing
        // composed — if these two frames match, the driver is broken.
        let plain = OnDrive {
            name: "control",
            label: "Off",
            build: || {
                Box::new(
                    toggle_button("Off", Signal::new(false))
                        .style(opaque_fill(OFF))
                        .hover_style(opaque_fill(WASH)),
                )
            },
        };
        assert_ne!(
            mounted_frames(&plain, Drive::Idle),
            mounted_frames(&plain, Drive::Hover),
            "control: a declared hover fill changes the frame — the pointer driver works"
        );
        assert_eq!(
            mounted_frames(&plain, Drive::Idle),
            mounted_frames(&plain, Drive::Idle),
            "control: the frame is deterministic, so a difference above means the pointer"
        );
    });
}
