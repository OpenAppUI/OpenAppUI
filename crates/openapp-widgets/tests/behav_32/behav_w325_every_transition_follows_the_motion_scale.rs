//! **Every transition follows the motion scale** (card `w3-25`, the behaviour
//! arms).
//!
//! The theme's `MotionScale` is the one place a transition's length comes
//! from: a widget reads its ROLE through `openapp_style::defaults::motion`
//! (`Feedback`, `ExpandCollapse`, `SlideIn`, `CrossFade`, `ErrorShake`). The
//! arms drive every role reader through a real `WidgetApp` + `HeadlessHarness`
//! on the harness's injectable clock (10-ms steps) and measure how long the
//! transition runs:
//!
//! 1. **The length follows the scale.** Under the baseline scale each reader
//!    runs its role's length; under a scale with every step doubled it runs
//!    twice that. The expectation is read from `defaults::motion(scale, role)`,
//!    never a literal. A `with_theme` scope with its own scale moves the
//!    transitions under it and leaves its sibling on the window's scale.
//! 2. **Reduce motion ends each one in one frame.** Through the scale itself:
//!    an `instant` scale with the OS preference OFF ends every transition in
//!    one frame (so no reader keeps a private length), and the OS preference
//!    ON (the harness env) does the same through `adapted_for_accessibility`.
//!    The Switch's thumb is a spring, not a length: it is in arm 2 only.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_style::defaults::{motion, MotionRole};
use openapp_style::{MotionScale, Theme, ThemeSpec};
use openapp_widget::{crossfade, CrossFade, Sizable, WidgetApp};
use openapp_widgets::{
    column, container, disclosure_group, notification_banner, number_field, radio_group,
    reorderable_column, row, segmented_control, sidebar, spacer, switch, text, with_theme,
    DisclosureGroup, NotificationBanner, NumberField, RadioGroup, SegmentedControl, Sidebar,
    Switch, Toast, ToastQueue,
};

/// One frame of the injectable clock.
const STEP: Duration = Duration::from_millis(10);
/// A bound no finite transition here comes near (4 s).
const MAX_STEPS: u32 = 400;
const WIN: Size = Size {
    width: 640.0,
    height: 480.0,
};
const ROW_H: f32 = 40.0;

type H = HeadlessHarness<WidgetApp>;

fn doubled() -> MotionScale {
    let b = MotionScale::baseline();
    MotionScale::baseline()
        .with_quick(b.quick * 2)
        .with_standard(b.standard * 2)
        .with_emphasized(b.emphasized * 2)
        .with_slow(b.slow * 2)
        .with_easing(b.easing)
}

fn theme_with(scale: MotionScale) -> Theme {
    let mut theme = Theme::light();
    theme.motion = scale;
    theme
}

/// Run `f` against the live, arena-registered `W`.
fn with_live<W: 'static, R>(h: &H, f: impl FnOnce(&W) -> R) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let id = *rt
        .find(openapp_platform::query::Query::of::<W>())
        .first()
        .unwrap_or_else(|| panic!("no `{}` in the live arena", std::any::type_name::<W>()));
    let arena = rt.arena();
    let w = arena.get(id).unwrap();
    f((w as &dyn std::any::Any)
        .downcast_ref::<W>()
        .unwrap_or_else(|| panic!("downcast to `{}`", std::any::type_name::<W>())))
}

fn any_animation(h: &H) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .has_active_animations()
}

/// Mount `app` under `theme`, settle, and (for arm 2) switch the OS reduce
/// motion preference on through the harness env.
fn mount(app: WidgetApp, theme: Theme, reduce: bool) -> H {
    // The owning preference signal is updated by the existing live setter.
    openapp_widget::animation::set_reduce_motion_for_test(false);
    let mut h = {
        let __w606_mount_app = app.theme(Signal::new(theme));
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
    if reduce {
        h.env().set_reduce_motion(true);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h
}

/// Frames until `running` reads false, from the frame the trigger lands in.
fn frames_until_settled(h: &mut H, running: impl Fn(&H) -> bool) -> u32 {
    let _ = h.tick();
    let mut n = 0;
    while running(h) {
        assert!(
            n < MAX_STEPS,
            "the transition never settled ({MAX_STEPS} frames)"
        );
        h.advance(STEP);
        n += 1;
    }
    n
}

// ── The role readers: mount, trigger, measure. Each returns frames. ─────────

fn radio_pop(theme: Theme, reduce: bool) -> u32 {
    let sel = Signal::new(0u8);
    let rg = radio_group(sel).option(0, "A").option(1, "B");
    let mut h = mount(
        WidgetApp::new_once(move || WidgetApp::root(column().child(rg))),
        theme,
        reduce,
    );
    with_live::<RadioGroup<u8>, _>(&h, |rg| rg.select_for_test(1));
    frames_until_settled(&mut h, |h| {
        with_live::<RadioGroup<u8>, _>(h, |rg| rg.pop_animating_for_test())
    })
}

fn segmented_indicator(theme: Theme, reduce: bool) -> u32 {
    let sel = Signal::new(0u8);
    let ctrl = segmented_control(sel.clone())
        .segment(0u8, "One")
        .segment(1u8, "Two")
        .segment(2u8, "Three");
    let mut h = mount(
        WidgetApp::new_once(move || WidgetApp::root(column().child(ctrl))),
        theme,
        reduce,
    );
    sel.set(2);
    frames_until_settled(&mut h, |h| {
        with_live::<SegmentedControl<u8>, _>(h, |c| {
            c.indicator_handle_for_test()
                .borrow()
                .as_ref()
                .is_some_and(|a| a.is_animating())
        })
    })
}

fn sidebar_width(theme: Theme, reduce: bool) -> u32 {
    let visible = Signal::new(true);
    let vis = visible.clone();
    let mut h = mount(
        WidgetApp::new_once(move || {
            WidgetApp::root(row().child(sidebar(spacer()).visible(vis)).child(spacer()))
        }),
        theme,
        reduce,
    );
    visible.set(false);
    frames_until_settled(&mut h, |h| {
        with_live::<Sidebar<openapp_widgets::Spacer>, _>(h, |s| s.__p3_11_is_animating())
    })
}

fn reorder_slide(theme: Theme, reduce: bool) -> u32 {
    let items = Signal::new((0..5).map(|i| format!("row-{i}")).collect::<Vec<_>>());
    let mut h = mount(
        WidgetApp::new_once(move || {
            WidgetApp::root(
                reorderable_column(
                    items,
                    |s: &String| s.clone(),
                    |_s: &String| container().width(300.0),
                )
                .row_height(ROW_H),
            )
        }),
        theme,
        reduce,
    );
    // Pick row 0 up and carry it to row 3's band: rows 1..3 slide up a row.
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(40.0, 0.5 * ROW_H),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(40.0, 3.5 * ROW_H),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    frames_until_settled(&mut h, any_animation)
}

fn disclosure_body(theme: Theme, reduce: bool) -> u32 {
    let expanded = Signal::new(false);
    let exp = expanded.clone();
    let mut h = mount(
        WidgetApp::new_once(move || {
            let body = column().child(text("Row 1")).child(text("Row 2"));
            WidgetApp::root(column().child(disclosure_group("Section", exp).body(body)))
        }),
        theme,
        reduce,
    );
    expanded.set(true);
    frames_until_settled(&mut h, |h| {
        with_live::<DisclosureGroup, _>(h, |d| d.__is_animating_for_test())
    })
}

fn toast_slide(theme: Theme, reduce: bool) -> u32 {
    let queue = ToastQueue::new();
    let mut h = mount(
        // w4-07: the queue is a detached presenter mounted in the receiving
        // window.
        WidgetApp::new_once(|| WidgetApp::root(column().child(text("host")))).with_detached(
            WindowId::MAIN,
            openapp_widget::OverlayOrigin::Window,
            {
                let presenter = queue.clone();
                move || presenter
            },
        ),
        theme,
        reduce,
    );
    queue.push(Toast::info("hello").duration(Duration::from_secs(600)));
    frames_until_settled(&mut h, any_animation)
}

fn banner_entrance(theme: Theme, reduce: bool) -> u32 {
    let visible = Signal::new(false);
    let vis = visible.clone();
    let mut h = mount(
        WidgetApp::new_once(move || {
            WidgetApp::root(column().child(notification_banner("Saved").visible(vis)))
        }),
        theme,
        reduce,
    );
    visible.set(true);
    frames_until_settled(&mut h, |h| {
        with_live::<NotificationBanner, _>(h, |b| b.slide_animating_for_test())
    })
}

fn crossfade_swap(theme: Theme, reduce: bool) -> u32 {
    let key = Signal::new(0u64);
    let k = key.clone();
    let mut h = mount(
        WidgetApp::new_once(move || {
            WidgetApp::root(crossfade(
                move || k.get(),
                |k: &u64| text(format!("page {k}")),
            ))
        }),
        theme,
        reduce,
    );
    key.set(1);
    frames_until_settled(&mut h, |h| {
        with_live::<CrossFade<u64>, _>(h, |c| c.__is_animating_for_test())
    })
}

fn number_shake(theme: Theme, reduce: bool) -> u32 {
    let value: Signal<Option<f32>> = Signal::new(Some(5.0));
    let v = value.clone();
    let mut h = mount(
        WidgetApp::new_once(move || {
            WidgetApp::root(column().child(number_field(v).min(0.0).max(10.0).step(1.0)))
        }),
        theme,
        reduce,
    );
    value.set(Some(50.0));
    with_live::<NumberField<f32>, _>(&h, |f| f.commit_for_test());
    assert_eq!(
        value.peek().unwrap(),
        10.0,
        "fixture: the commit clamps 50 → 10, which shakes"
    );
    frames_until_settled(&mut h, |h| {
        with_live::<NumberField<f32>, _>(h, |f| {
            f.shake_state_for_test().is_some_and(|(running, _)| running)
        })
    })
}

fn switch_thumb(theme: Theme, reduce: bool) -> u32 {
    let mut h = mount(
        WidgetApp::new_once(|| WidgetApp::root(column().child(switch(Signal::new(false))))),
        theme,
        reduce,
    );
    with_live::<Switch, _>(&h, |s| s.activate_for_test());
    frames_until_settled(&mut h, |h| {
        with_live::<Switch, _>(h, |s| s.slide_animating_for_test())
    })
}

type Reader = (&'static str, MotionRole, fn(Theme, bool) -> u32);

/// Every reader whose transition has a LENGTH (the Switch's spring has none).
const TIMED: &[Reader] = &[
    ("RadioGroup pop", MotionRole::Feedback, radio_pop),
    (
        "SegmentedControl indicator",
        MotionRole::Feedback,
        segmented_indicator,
    ),
    ("Sidebar width", MotionRole::ExpandCollapse, sidebar_width),
    (
        "ReorderableColumn slide",
        MotionRole::ExpandCollapse,
        reorder_slide,
    ),
    (
        "DisclosureGroup body",
        MotionRole::ExpandCollapse,
        disclosure_body,
    ),
    ("Toast slide-in", MotionRole::SlideIn, toast_slide),
    (
        "NotificationBanner entrance",
        MotionRole::SlideIn,
        banner_entrance,
    ),
    ("CrossFade swap", MotionRole::CrossFade, crossfade_swap),
    ("NumberField shake", MotionRole::ErrorShake, number_shake),
];

/// The frames a transition of `length` runs on the 10-ms clock: it settles in
/// the frame its elapsed time reaches the length (one frame of slack for the
/// frame a lazily-minted track is armed in).
fn runs_for(frames: u32, length: Duration) -> bool {
    let want = length.as_millis().div_ceil(STEP.as_millis()) as u32;
    frames >= want && frames <= want + 1
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=behavior; mechanism=each motion-role reader (radio pop, segmented indicator, sidebar, reorder slide, disclosure, toast, banner, crossfade, number shake) runs defaults::motion(scale, role) on the injectable clock under the baseline scale and twice that under a doubled scale — the length is the theme's MotionScale
#[test]
fn every_transition_runs_its_roles_length_on_the_theme_scale() {
    on_main(|| {
        let mut wrong = Vec::new();
        for (name, role, read) in TIMED {
            for (label, scale) in [
                ("baseline", MotionScale::baseline()),
                ("doubled", doubled()),
            ] {
                let length = motion(&scale, *role).0;
                let frames = read(theme_with(scale), false);
                if !runs_for(frames, length) {
                    wrong.push(format!(
                        "{name} ({role:?}) under the {label} scale: ran {frames} frames of 10 ms, the role's length is {length:?}"
                    ));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "[w3-25] a transition does not follow the theme's MotionScale (it holds its own length):\n{}",
            wrong.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=behavior; mechanism=a with_theme scope carrying a doubled MotionScale doubles the DisclosureGroup expand under it while the sibling outside the scope keeps the window's baseline length — the scale is scoped through the cascade
#[test]
fn a_theme_scope_moves_the_transitions_under_it_only() {
    on_main(|| {
        let outside = Signal::new(false);
        let inside = Signal::new(false);
        let (o, i) = (outside.clone(), inside.clone());
        let mut h = mount(
            WidgetApp::new_once(move || {
                let body = || column().child(text("Row 1")).child(text("Row 2"));
                WidgetApp::root(
                    column()
                        .child(disclosure_group("Outside", o).body(body()))
                        .child(with_theme(
                            ThemeSpec::light().with_motion(doubled()),
                            disclosure_group("Inside", i).body(body()),
                        )),
                )
            }),
            Theme::light(),
            false,
        );
        let animating = |h: &H, idx: usize| -> bool {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let ids = rt.find(openapp_platform::query::Query::of::<DisclosureGroup>());
            assert_eq!(ids.len(), 2, "fixture: two disclosure groups");
            let arena = rt.arena();
            let w = arena.get(ids[idx]).unwrap();
            (w as &dyn std::any::Any)
                .downcast_ref::<DisclosureGroup>()
                .unwrap()
                .__is_animating_for_test()
        };
        // `find_widgets` walks in tree order: 0 = outside, 1 = inside the scope.
        outside.set(true);
        inside.set(true);
        let _ = h.tick();
        let (mut out_frames, mut in_frames) = (None, None);
        let mut n = 0;
        while out_frames.is_none() || in_frames.is_none() {
            assert!(n < MAX_STEPS, "the two expands never settled");
            if out_frames.is_none() && !animating(&h, 0) {
                out_frames = Some(n);
            }
            if in_frames.is_none() && !animating(&h, 1) {
                in_frames = Some(n);
            }
            h.advance(STEP);
            n += 1;
        }
        let (out_frames, in_frames) = (out_frames.unwrap(), in_frames.unwrap());
        let base = motion(&MotionScale::baseline(), MotionRole::ExpandCollapse).0;
        let scoped = motion(&doubled(), MotionRole::ExpandCollapse).0;
        assert!(
            runs_for(out_frames, base) && runs_for(in_frames, scoped),
            "[w3-25] a with_theme scope's MotionScale must move the expand under it ({in_frames} frames, want {scoped:?}) \
             and leave its sibling on the window's scale ({out_frames} frames, want {base:?})"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=behavior; mechanism=under an instant MotionScale with the OS reduce-motion preference OFF every role reader (and the Switch spring) ends its transition in one frame — reduce motion needs no reader of its own, the scale carries it
#[test]
fn the_instant_scale_ends_every_transition_in_one_frame() {
    on_main(|| {
        let mut slow = Vec::new();
        let readers = TIMED.iter().copied().chain([(
            "Switch thumb",
            MotionRole::Feedback,
            switch_thumb as fn(Theme, bool) -> u32,
        )]);
        for (name, role, read) in readers {
            let frames = read(theme_with(MotionScale::instant()), false);
            if frames > 1 {
                slow.push(format!(
                    "{name} ({role:?}): ran {frames} frames under the instant scale"
                ));
            }
        }
        assert!(
            slow.is_empty(),
            "[w3-25] an instant MotionScale must end every transition in one frame:\n{}",
            slow.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=behavior; mechanism=with the OS reduce-motion preference ON (harness env) every role reader and the Switch spring ends its transition in one frame under the baseline app theme — adapted_for_accessibility collapses the scale
#[test]
fn reduce_motion_ends_every_transition_in_one_frame() {
    on_main(|| {
        let mut slow = Vec::new();
        let readers = TIMED.iter().copied().chain([(
            "Switch thumb",
            MotionRole::Feedback,
            switch_thumb as fn(Theme, bool) -> u32,
        )]);
        for (name, role, read) in readers {
            let frames = read(Theme::light(), true);
            if frames > 1 {
                slow.push(format!(
                    "{name} ({role:?}): ran {frames} frames under reduce motion"
                ));
            }
        }
        assert!(
            slow.is_empty(),
            "[w3-25] reduce motion must end every transition in one frame:\n{}",
            slow.join("\n")
        );
    });
}
