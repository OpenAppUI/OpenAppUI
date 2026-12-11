//! **INVARIANT A + B — BEHAVIORAL witness: a focused caret's blink toggle
//! damages the rect it actually draws into, at the caret's COMPUTED x.**
//!
//! ## What this pins
//!
//! Under engaged partial repaint the runtime clears + repaints ONLY the damage
//! region, so the raster surface persists across frames. Therefore every pixel
//! that toggles between two consecutive blink frames MUST lie inside that
//! frame's damage region. This is the general per-frame damage-correctness
//! invariant (Invariant A); Invariant B specialises it to the focused caret —
//! the on/off caret ink must toggle WITHIN the damage, at the caret's computed
//! draw x.
//!
//! ## Why it is RED on current HEAD (the caret-x bug)
//!
//! `Widget::__ime_caret_rect_local()` returns `Rect::new(PADDING.left, …)` in
//! all four leaf widgets — the x is PINNED at the field's left padding, it does
//! NOT follow the caret. But the caret is DRAWN at its real x
//! (`para.caret_rect(byte_pos).origin.x`, or `password_caret_x` (deleted in tt-3, now DisplayMap)). So once the
//! caret leaves position 0 (type anything), the blink damages a sliver at the
//! LEFT edge while the caret ink toggles HUNDREDS of px to the right → the
//! toggled caret pixels change OUTSIDE the damage. A scratch probe measured
//! exactly this: with "hello world" the damage rect sat at x=5..8 while ~39
//! strong caret pixels toggled at x≈72.
//!
//! ## What GREEN means (after the fix)
//!
//! `__ime_caret_rect_local()` returns the caret's REAL window-local rect (x =
//! the SAME `caret_rect`/`password_caret_x` (deleted in tt-3, now DisplayMap) the paint path uses), so the blink
//! damage (`focused_caret_window_rect` → `caret_blink_hint`) tracks the caret.
//! The OFF frame then clears the caret where it was drawn → ZERO significant
//! changes outside damage.
//!
//! ## DO NOT WEAKEN
//!
//! Do not widen `min_delta`/`tol` to admit the caret ink, accept a full
//! repaint, `#[ignore]`, or measure a non-blink frame. The witness asserts on
//! a frame whose ONLY repaint trigger is the blink toggle, requires
//! `partial_repaint_engaged()`, and requires `!full_repaint` (a full repaint
//! trivially covers everything — a false green). Theme colors are hard-coded
//! (SA31 light: white pill, black caret) so a theme read cannot perturb the
//! significance threshold.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, rich_text_area, row, text, text_field};

#[allow(unused_imports)]
use crate::common;
use common::damage_assert::{count_changed_pixels, significant_changes_outside_damage};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// Strong color-flip threshold (per-channel). The caret ink toggles between the
/// near-white pill background and the black caret — a delta of ~250. 1-LSB
/// re-clear/AA rounding noise is < 16. 32 is comfortably between the two.
const SIG_DELTA: u8 = 32;

fn f64f(fields: &[(String, OwnedFieldValue)], k: &str) -> Option<f64> {
    fields
        .iter()
        .find(|(kk, _)| kk == k)
        .and_then(|(_, v)| match v {
            OwnedFieldValue::F64(n) => Some(*n),
            OwnedFieldValue::U64(n) => Some(*n as f64),
            OwnedFieldValue::I64(n) => Some(*n as f64),
            _ => None,
        })
}

/// One captured blink transition: (prev_fb, cur_fb, damage_rects, full_repaint).
struct Transition {
    prev: Vec<u8>,
    cur: Vec<u8>,
    damage: Vec<Rect>,
    full_repaint: bool,
    rect_count: u64,
}

/// Advance one blink period, capturing the framebuffer before/after and the
/// damage rects + the `paint::damage_rect` trace flags of the AFTER frame.
fn capture_blink_transition(
    h: &mut HeadlessHarness<WidgetApp>,
    sub: &mut TestSubscriber,
) -> Transition {
    // Anchor on a settled ON/OFF frame first so `prev` is steady-state.
    let _ = h.advance(Duration::from_millis(600));
    let prev = h.framebuffer_rgba();

    let _ = sub.drain();
    let _ = h.advance(Duration::from_millis(600));
    let cur = h.framebuffer_rgba();

    let recs = sub.records();
    let dmg_event = recs
        .iter()
        .find(|r| r.kind == TraceKind::Event && r.name == "paint::damage_rect");
    let full_repaint = dmg_event
        .and_then(|r| f64f(&r.fields, "full_repaint"))
        .map(|v| v != 0.0)
        .unwrap_or(false);
    let rect_count = dmg_event
        .and_then(|r| f64f(&r.fields, "rect_count"))
        .map(|v| v as u64)
        .unwrap_or(0);

    let damage = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_rects_for_test();

    Transition {
        prev,
        cur,
        damage,
        full_repaint,
        rect_count,
    }
}

/// The core assertion shared by every variant: on a single blink transition,
/// (1) significant pixels DID toggle (sanity — the caret actually blinks),
/// (2) `!full_repaint` (defeat the trivial-cover false green), and
/// (3) ZERO significant toggled pixels lie OUTSIDE the damage region.
fn assert_caret_toggle_within_damage(
    label: &str,
    h: &mut HeadlessHarness<WidgetApp>,
    sub: &mut TestSubscriber,
    scale: f32,
) {
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged for this invariant to be meaningful"
    );
    let (pw, ph) = h.physical_size();

    let t = capture_blink_transition(h, sub);

    let changed = count_changed_pixels(&t.prev, &t.cur);
    assert!(
        changed > 0,
        "[{label}] no pixels changed between two blink frames — the caret is not \
         toggling, so the invariant would be vacuously green"
    );
    assert!(
        !t.full_repaint,
        "[{label}] blink frame reported full_repaint=true — a full repaint \
         trivially covers every changed pixel (false green). Damage must be the \
         caret sliver. (rect_count={})",
        t.rect_count
    );

    let (n_out, bbox) = significant_changes_outside_damage(
        &t.prev, &t.cur, pw, ph, scale, &t.damage, 2.0, SIG_DELTA,
    );

    assert_eq!(
        n_out,
        0,
        "[{label}] DAMAGE-CORRECTNESS VIOLATION (caret-x bug): {n_out} strong \
         (>{SIG_DELTA}/ch) caret pixels toggled OUTSIDE the damage region, in \
         physical bbox {bbox:?}. Damage rects (logical) = {dmg:?}, scale={scale}. \
         The caret is DRAWN at its real x (para.caret_rect / a masked field's bullet edge) \
         but __ime_caret_rect_local() pins damage at PADDING.left, so the toggle \
         repaints the wrong place and the caret freezes at non-zero positions. \
         Fix: __ime_caret_rect_local must return the caret's REAL x.",
        dmg = t.damage,
    );
}

#[test]
fn textfield_caret_blink_toggle_is_within_damage_scale1() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        // Move the caret well off position 0.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggle_within_damage(
            "textfield/scale1",
            &mut h,
            installed.subscriber_mut(),
            1.0,
        );
    });
}

#[test]
fn textfield_caret_blink_toggle_is_within_damage_scale2() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            let __w606_mount_scale = 2.0;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .scale_factor(__w606_mount_scale)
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggle_within_damage(
            "textfield/scale2",
            &mut h,
            installed.subscriber_mut(),
            2.0,
        );
    });
}

#[test]
fn password_field_caret_blink_toggle_is_within_damage() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new())).password(true);
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        // Password draw uses password_caret_x (deleted in tt-3, now DisplayMap) (bullet space) — a different x
        // computation, so the hook fix must cover this path too.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "secret";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggle_within_damage(
            "password/scale1",
            &mut h,
            installed.subscriber_mut(),
            1.0,
        );
    });
}

#[test]
fn rich_text_area_caret_blink_toggle_is_within_damage() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        // rich_text_area uses BOTH a caret-relative x AND y — the strongest
        // coverage of the hook fix. Seed with text so the click lands the caret
        // at a non-zero position, then type more to push it further right.
        let builder = rich_text_area(StyledString::with_text("hello world", RichStyle::default()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " more";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggle_within_damage(
            "rich_text_area/scale1",
            &mut h,
            installed.subscriber_mut(),
            1.0,
        );
    });
}
