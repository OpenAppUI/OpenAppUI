//! **Regression witness — `dynamic` key REVISIT × a11y publish.**
//!
//! Distilled from the `settings-panel` frame-dump crash: a `dynamic`
//! keyed on a section enum, where one key's subtree contains a widget with
//! INTERNAL signals read by `Widget::accessibility` (a `Dropdown`'s
//! `is_open` / `is_disabled` — the sanctioned widget-internal-signal
//! pattern, NOT the per-item-state footgun). Swapping A → B → A and ticking
//! panicked in `publish_ax`'s float-through child walk with the
//! `Graph::dropped_signal_panic` diagnostic: the walk probed a widget whose
//! owning per-build scope was already dropped.
//!
//! The forward swaps (A → B) never crashed; only the REVISIT of a
//! previously-shown key did — pinning the interaction between the
//! deferred-removal window (`Dynamic::rebuild` step 3: old arena slots
//! survive one frame), the immediate old-scope drop (step 5), and the same
//! tick's incremental AX publish probing `accessibility()` on
//! deferred-removed slots.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp::prelude::*;
use openapp::{Point, Size};

const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    WithDropdown,
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    A,
    B,
}

fn build_section(section: Section, choice: Signal<Choice>) -> Column {
    match section {
        Section::WithDropdown => column().child(
            dropdown(choice)
                .option(Choice::A, "Alpha")
                .option(Choice::B, "Beta"),
        ),
        Section::Plain => column().child(text("nothing to see")),
    }
}

/// A → B → A revisit, one tick per swap (the settings-panel cadence), must
/// not panic in the AX publish and must keep painting the revisited key's
/// content.
#[test]
fn dynamic_key_revisit_republishes_without_dropped_signal_panic() {
    let section: Signal<Section> = Signal::new(Section::WithDropdown);
    let choice: Signal<Choice> = Signal::new(Choice::A);

    let body = {
        let section = section.clone();
        move || {
            WidgetApp::root(column().child(dynamic(section.clone(), (), {
                let choice = choice.clone();
                move |sel, _| build_section(*sel, choice.clone())
            })))
        }
    };
    let app = WidgetApp::new(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Forward swap away from the dropdown key…
    section.set(Section::Plain);
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // …and REVISIT it. The settings-panel crash fired on this tick's
    // publish (float-through probe touched a dead-scope widget).
    section.set(Section::WithDropdown);
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // A few more frames: the deferred-removal window has fully closed and
    // the revisited subtree must still be live + publishable.
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Sanity: the revisited dropdown is interactable (its internal signals
    // are alive) — clicking the trigger must not panic either.
    let _ = harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(40.0, 12.0),
            button: openapp_platform::MouseButton::Left,
            modifiers: openapp_platform::Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
}

/// The full settings-panel shape: the dynamic inside a `scroll_area`, the
/// settle-length tick cadence between swaps, and the revisit landing via a
/// swap chain that passed through BOTH dropdown-bearing keys.
#[test]
fn scrolled_dynamic_section_chain_revisit_survives_publish() {
    let section: Signal<Section> = Signal::new(Section::WithDropdown);
    let choice: Signal<Choice> = Signal::new(Choice::A);

    let body = {
        let section = section.clone();
        move || {
            WidgetApp::root(
                column().child(
                    scroll_area(dynamic(section.clone(), (), {
                        let choice = choice.clone();
                        move |sel, _| build_section(*sel, choice.clone())
                    }))
                    .height(240.0),
                ),
            )
        }
    };
    let app = WidgetApp::new(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // The frame-dump cadence: swap, then a settle-length run of frames.
    for key in [
        Section::Plain,
        Section::WithDropdown,
        Section::Plain,
        Section::WithDropdown,
    ] {
        section.set(key);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness.settle(std::time::Duration::from_millis(16), 40);
    }

    // The crash cadence: a swap followed by a SINGLE tick and a click.
    section.set(Section::Plain);
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    section.set(Section::WithDropdown);
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let _ = harness.click_at(Point::new(40.0, 12.0));
}

// Pin an unused-import-free build across feature permutations.
#[allow(dead_code)]
fn _pin(_: NonZeroU64) {}
