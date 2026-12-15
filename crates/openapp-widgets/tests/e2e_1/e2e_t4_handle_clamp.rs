//! Card T4 · finding **A4-15** — handle `select()` / `set_caret()` units differ
//! across widgets (USV vs bytes) and none clamp; documented as "caller's
//! responsibility" against the harden-regardless-of-docs rule.
//!
//! # What this pins (auditors #7 + clamp of Card T4)
//!
//! > no panic for any handle call; `select(0..usize::MAX)` on `é` selects
//! > `0..1` USV.
//!
//! `TextFieldHandle::select` writes `Caret::set_selection(CaretPos(start)..
//! CaretPos(end))` with no clamp — its own rustdoc says "It does NOT clamp
//! `range` to the content length; an out-of-range endpoint is the caller's
//! responsibility." So `select(0..usize::MAX)` stores an endpoint past the end
//! of the (1-USV) content.
//!
//! # Driving path — the REAL stack
//!
//! `HeadlessHarness<WidgetApp>` mounts the field, click-to-focus installs the
//! caret, then the public `TextFieldHandle::select` is exercised and the live
//! caret's own selection is read back. The call must not panic (auditor #7) AND
//! must land a content-clamped selection.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    column, container, rich_text_area_bound, rich_text_field_bound, text_area_bound,
    text_field_bound,
};

const WINDOW: Size = Size {
    width: 400.0,
    height: 200.0,
};
const INSIDE: Point = Point::new(30.0, 20.0);

/// **A4-15 auditors #7 + clamp — `select(0..usize::MAX)` on a 1-USV field must
/// not panic AND must clamp the selection to `0..1` USV.**
#[test]
fn handle_select_out_of_range_clamps_to_content() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        // Single scalar "é" (2 bytes, 1 USV).
        let value = Signal::new("é".to_string());
        let builder = text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(32.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Focus installs the caret.
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Auditor #7 — this public handle call must not panic.
        handle.select(0..usize::MAX);
        // A paint after the mutation must also not panic (the selection feeds
        // caret_rect / glyph slicing).
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(0..1),
            "[A4-15 auditor clamp] `select(0..usize::MAX)` on a 1-USV field must \
             clamp+snap the selection to the content (USV 0..1). \
             `TextFieldHandle::select` stores the raw `CaretPos(usize::MAX)` \
             endpoint (its rustdoc makes the out-of-range endpoint 'the caller's \
             responsibility'), so the selection extends past the content. \
             Observed {:?}.",
            caret.selection()
        );
    });
}

/// **Teeth control (GREEN) — the same auditor greens for an in-range select.**
/// `select(0..1)` on a 1-USV field is already within bounds, so no clamp is
/// needed and the selection reads back exactly. Proves the RED on the
/// out-of-range endpoint is a real discrimination, not a vacuous failure.
#[test]
fn handle_select_in_range_is_exact_control() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let value = Signal::new("é".to_string());
        let builder = text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(32.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        handle.select(0..1);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(0..1),
            "teeth control: an in-range select reads back exactly — proving the \
             out-of-range RED is a real clamp discrimination"
        );
    });
}

/// **A4-15 edge — a partially-out-of-range `select` on a multi-USV field clamps
/// ONLY the offending endpoint.** `select(2..99)` on a 3-USV field keeps the
/// in-range start (2) and snaps the end to the content length (3).
#[test]
fn handle_select_partial_out_of_range_clamps_only_end() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        // "abé" — 3 USV (a, b, é), 4 bytes.
        let value = Signal::new("abé".to_string());
        let builder = text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(32.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        handle.select(2..99);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(2..3),
            "[A4-15 edge] `select(2..99)` on a 3-USV field must keep the in-range \
             start (2) and clamp only the end to the content length (USV 3). \
             Observed {:?}.",
            caret.selection()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Card Y1 — sibling arms (TextArea / RichTextField / RichTextArea).
//
// A4-15 names TextField AND the three sibling field widgets: each handle's
// `select(range)` writes `Caret::set_selection(CaretPos(start)..CaretPos(end))`
// with the identical "does NOT clamp … the caller's responsibility" rustdoc.
// Card X4 clamped `TextFieldHandle::select`; these arms pin the same
// content-clamp on the three un-mirrored siblings (RED against the raw
// `set_selection` writes on 15dcfa8f1).
// ─────────────────────────────────────────────────────────────────────────

/// **A4-15 (TextArea) — `select(0..usize::MAX)` on a 1-USV area clamps to
/// `0..1` USV and does not panic.**
#[test]
fn text_area_handle_select_out_of_range_clamps_to_content() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let value = Signal::new("é".to_string());
        let builder = text_area_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(60.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        handle.select(0..usize::MAX);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(0..1),
            "[A4-15 TextArea] `select(0..usize::MAX)` on a 1-USV area must clamp \
             to the content (USV 0..1); the un-mirrored `TextAreaHandle::select` \
             stores the raw `CaretPos(usize::MAX)`. Observed {:?}.",
            caret.selection()
        );
    });
}

/// **A4-15 (RichTextField) — same clamp.**
#[test]
fn rich_text_field_handle_select_out_of_range_clamps_to_content() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let value = Signal::new("é".to_string());
        let builder = rich_text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(32.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        handle.select(0..usize::MAX);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(0..1),
            "[A4-15 RichTextField] `select(0..usize::MAX)` on a 1-USV field must \
             clamp to the content (USV 0..1). Observed {:?}.",
            caret.selection()
        );
    });
}

/// **A4-15 (RichTextArea) — same clamp, plus the partial-out-of-range edge on a
/// 3-USV area (in-range start kept, only the end snapped).**
#[test]
fn rich_text_area_handle_select_out_of_range_clamps_to_content() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let value = Signal::new("abé".to_string());
        let builder = rich_text_area_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(300.0).height(60.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        handle.select(2..99);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("caret installed after focus");
        assert_eq!(
            caret.selection(),
            Some(2..3),
            "[A4-15 RichTextArea] `select(2..99)` on a 3-USV area must keep the \
             in-range start (2) and clamp only the end to the content (USV 3). \
             Observed {:?}.",
            caret.selection()
        );
    });
}
