//! **w7-01b1 — a stored builder label reaches paint and publish** (card
//! `w7-01`, stage b1).
//!
//! Two builders stored a label that nothing read:
//!
//! * `Toast::action(label)` — the label was never painted and never
//!   published; the only reader asked `is_some()` to arm a FIXED 80 px
//!   trailing hit band that matched nothing on screen, and the message band
//!   ran underneath it. Ruled: the action is a button-like PART — painted in
//!   the kind's `on_*` ink, its hit zone IS its painted rect, published as an
//!   accessible Button item whose press fires `action_activated` and then
//!   dismisses (§36).
//! * `WizardPage::new(title, ..)` — the title was only counted. Ruled: the
//!   active page's title is painted as the step header ABOVE the page, and the
//!   wizard's accessible name is "Step N of M: <title>".
//!
//! Real runtime, real paint, the published accessibility tree. Every arm
//! collects its findings and is RED with the exact reason.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{LayoutDirection, Size};
use openapp_platform::app::AxTarget;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{text, wizard, Toast, ToastQueue, WizardPage};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Window>;

/// A window presenting `queue` (the detached toast overlay), in `direction`.
fn toast_window(queue: &ToastQueue, direction: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    let presenter = queue.clone();
    let app = {
        let detached_app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::container()));
        let window = detached_app.primary_window();
        detached_app.with_detached(window, openapp_widget::OverlayOrigin::Window, move || {
            presenter
        })
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Push `toast` and let it slide to rest.
fn show(h: &mut HeadlessHarness<WidgetApp>, queue: &ToastQueue, toast: Toast) {
    let queue = queue.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("main runtime")
        .scope_run(move || queue.push(toast));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.advance(Duration::from_millis(600));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn hit_named(
    h: &HeadlessHarness<WidgetApp>,
    role: openapp_a11y::AxRole,
    name: &str,
) -> Option<openapp_platform::app::AxHit> {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.node.role == role && hit.node.name.as_deref() == Some(name))
}

fn item_named(
    h: &HeadlessHarness<WidgetApp>,
    role: openapp_a11y::AxRole,
    name: &str,
) -> Option<openapp_platform::app::AxHit> {
    h.ax_hits().into_iter().find(|hit| {
        matches!(hit.target, AxTarget::Item { .. })
            && hit.node.role == role
            && hit.node.name.as_deref() == Some(name)
    })
}

/// The frame's RGBA and its device scale.
fn frame(h: &mut HeadlessHarness<WidgetApp>) -> (Vec<u8>, f32) {
    let rgba = h.framebuffer_rgba();
    let scale = ((rgba.len() / 4) as f32 / (VIEW.width * VIEW.height)).sqrt();
    (rgba, scale)
}

/// The pixels of `r` (logical) in a frame, row-major.
fn region(rgba: &[u8], scale: f32, r: Rect) -> Vec<[u8; 4]> {
    let w = (VIEW.width * scale) as usize;
    let (x0, y0) = (
        (r.origin.x * scale).floor() as usize,
        (r.origin.y * scale).floor() as usize,
    );
    let (x1, y1) = (
        ((r.origin.x + r.size.width) * scale).ceil() as usize,
        ((r.origin.y + r.size.height) * scale).ceil() as usize,
    );
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1.min(w) {
            let i = (y * w + x) * 4;
            out.push([rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]);
        }
    }
    out
}

/// How many pixels of `px` differ from its most common colour — a fill alone
/// is ~0, a painted label is dozens.
fn ink(px: &[[u8; 4]]) -> usize {
    let mut counts = std::collections::HashMap::new();
    for p in px {
        *counts.entry(*p).or_insert(0usize) += 1;
    }
    let ground = counts
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(c, _)| *c)
        .unwrap_or([0; 4]);
    px.iter()
        .filter(|p| {
            p.iter()
                .zip(ground.iter())
                .any(|(a, b)| a.abs_diff(*b) > 24)
        })
        .count()
}

/// The trailing 80 px of `pill` in `direction` — the retired fixed action band,
/// where the RED arms look when no part is published.
fn retired_band(pill: Rect, direction: LayoutDirection) -> Rect {
    let x = if direction == LayoutDirection::Rtl {
        pill.origin.x
    } else {
        pill.origin.x + pill.size.width - 80.0
    };
    Rect::new(x, pill.origin.y, 80.0, pill.size.height)
}

#[test]
fn a_toast_action_is_a_painted_published_button() {
    on_main(|| {
        let mut findings = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let queue = ToastQueue::new();
            let mut h = toast_window(&queue, direction);
            show(&mut h, &queue, Toast::info("Saved").action("Undo"));
            let pill = hit_named(&h, openapp_a11y::AxRole::Alert, "Saved")
                .and_then(|hit| hit.bounds)
                .expect("the toast is published as an Alert with bounds");
            let Some(part) =
                item_named(&h, openapp_a11y::AxRole::Button, "Undo").and_then(|hit| hit.bounds)
            else {
                findings.push(format!(
                    "{direction:?}: the action \"Undo\" is not published as a Button item \
                    (the label is stored and never read)"
                ));
                continue;
            };
            let inside = part.origin.x >= pill.origin.x
                && part.origin.y >= pill.origin.y
                && part.origin.x + part.size.width <= pill.origin.x + pill.size.width
                && part.origin.y + part.size.height <= pill.origin.y + pill.size.height;
            if !inside {
                findings.push(format!(
                    "{direction:?}: the action part {part:?} is not inside its pill {pill:?}"
                ));
            }
            let trailing = if direction == LayoutDirection::Rtl {
                part.origin.x - pill.origin.x < pill.size.width * 0.5
            } else {
                pill.origin.x + pill.size.width - (part.origin.x + part.size.width)
                    < pill.size.width * 0.5
            };
            if !trailing {
                findings.push(format!("{direction:?}: the action part {part:?} is not on the pill's trailing side {pill:?}"));
            }
            let (rgba, scale) = frame(&mut h);
            let painted = ink(&region(&rgba, scale, part));
            if painted < 12 {
                findings.push(format!(
                    "{direction:?}: the action's label is not painted in its part {part:?} \
                    ({painted} ink pixels)"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "a toast's action must be a painted, published button:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn an_accessible_press_on_the_action_fires_it_then_dismisses() {
    on_main(|| {
        let queue = ToastQueue::new();
        let mut h = toast_window(&queue, LayoutDirection::Ltr);
        let fired = Rc::new(Cell::new(0u32));
        let count = fired.clone();
        let toast = Toast::info("Saved").action("Undo");
        let _sub = toast
            .action_activated()
            .subscribe(move |_| count.set(count.get() + 1));
        show(&mut h, &queue, toast);
        assert!(
            item_named(&h, openapp_a11y::AxRole::Button, "Undo").is_some(),
            "the action \"Undo\" is not published as a Button item, so no assistive technology can press it"
        );
        assert!(
            h.ax_press("Undo").is_ok(),
            "the press on \"Undo\" is routable"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            (fired.get(), queue.visible_count()),
            (1, 0),
            "an accessible press fires `action_activated` once, then dismisses the toast (§36)"
        );
    });
}

#[test]
fn the_message_band_ends_before_the_action() {
    on_main(|| {
        let mut findings = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let capture = |message: &str| {
                let queue = ToastQueue::new();
                let mut h = toast_window(&queue, direction);
                show(
                    &mut h,
                    &queue,
                    Toast::info(message.to_string()).action("Undo"),
                );
                let pill = hit_named(&h, openapp_a11y::AxRole::Alert, message)
                    .and_then(|hit| hit.bounds)
                    .expect("pill");
                let part = item_named(&h, openapp_a11y::AxRole::Button, "Undo")
                    .and_then(|hit| hit.bounds)
                    .unwrap_or_else(|| retired_band(pill, direction));
                let (rgba, scale) = frame(&mut h);
                region(&rgba, scale, part)
            };
            let short = capture("Hi");
            let long = capture(
                "A very long message that runs on well past the width of any toast pill at all",
            );
            let differing = short.iter().zip(&long).filter(|(a, b)| a != b).count();
            if differing > 0 {
                findings.push(format!(
                    "{direction:?}: a long message paints {differing} px into the action's part"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "the message band must end before the action part:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// A three-page wizard showing `step`, in `direction`.
fn wizard_window(step: usize, direction: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let current = Signal::new(step);
        WidgetApp::root(
            wizard(current)
                .page(WizardPage::new("Account", text("Body of account")))
                .page(WizardPage::new("Payment", text("Body of payment")))
                .page(WizardPage::new("Confirm", text("Body of confirm"))),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

#[test]
fn the_wizard_names_its_step_with_the_active_title() {
    on_main(|| {
        let h = wizard_window(1, LayoutDirection::Ltr);
        let name = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.node.role == openapp_a11y::AxRole::Generic
                    && hit
                        .node
                        .name
                        .as_deref()
                        .is_some_and(|n| n.starts_with("Step "))
            })
            .and_then(|hit| hit.node.name)
            // The catalog isolates each placeable (U+2068 … U+2069): invisible
            // to the reader, not part of what is said.
            .map(|n| n.replace(['\u{2068}', '\u{2069}'], ""));
        assert_eq!(
            name.as_deref(),
            Some("Step 2 of 3: Payment"),
            "the wizard's accessible name is the step count AND the active page's title"
        );
    });
}

#[test]
fn the_active_title_is_painted_as_a_header_above_the_page() {
    on_main(|| {
        let mut findings = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let capture = |step: usize, body: &str| {
                let mut h = wizard_window(step, direction);
                let wizard_box = h
                    .ax_hits()
                    .into_iter()
                    .find(|hit| {
                        hit.node.role == openapp_a11y::AxRole::Generic
                            && hit
                                .node
                                .name
                                .as_deref()
                                .is_some_and(|n| n.starts_with("Step "))
                    })
                    .and_then(|hit| hit.bounds)
                    .expect("the wizard publishes its bounds");
                let page = h
                    .ax_hits()
                    .into_iter()
                    .find(|hit| hit.node.name.as_deref() == Some(body))
                    .and_then(|hit| hit.bounds)
                    .expect("the active page's body is published");
                let (rgba, scale) = frame(&mut h);
                let band = Rect::new(
                    wizard_box.origin.x,
                    wizard_box.origin.y,
                    wizard_box.size.width,
                    (page.origin.y - wizard_box.origin.y).max(0.0),
                );
                (band, region(&rgba, scale, band))
            };
            let (band0, px0) = capture(0, "Body of account");
            let (_, px1) = capture(1, "Body of payment");
            if band0.size.height < 1.0 {
                findings.push(format!(
                    "{direction:?}: the page starts at the wizard's top — no header band \
                    ({band0:?})"
                ));
                continue;
            }
            if ink(&px0) < 12 {
                findings.push(format!(
                    "{direction:?}: the header band {band0:?} paints no title"
                ));
            }
            if px0 == px1 {
                findings.push(format!(
                    "{direction:?}: the header does not change with the step \
                    (\"Account\" and \"Payment\" paint the same band)"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "the active page's title is the wizard's header:\n  {}",
            findings.join("\n  ")
        );
    });
}
