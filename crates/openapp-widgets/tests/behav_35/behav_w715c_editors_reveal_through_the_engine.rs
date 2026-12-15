//! Card `w7-15c` (RED-first) — the four editors' caret follow goes through
//! the scroll engine, and `ScrollController.offset` goes read-only.
//!
//! Each editor (CodeArea, TextArea, RichTextArea, RichDocArea) spells its own
//! caret follow straight onto its controller (`offset.set` / `scroll_to` —
//! the ten sites conf_w715's arm lists). Its own viewport scrolls, nothing
//! outside it does: a caret moved below the fold of an editor that sits in a
//! scrolled-away outer viewport stays off screen. Through
//! `MountedNode::reveal_content` (the caret rect) the follow CHAINS, as the
//! focus reveal and every other host's follow do since w7-15b.
//!
//! 1. **The follow chains** — per editor, Ltr and Rtl: the focused editor in
//!    a 200 px box at the top of an outer ScrollArea; the outer is scrolled
//!    away (offset 1000), then 40 Enters move the caret 40 lines down: the
//!    editor scrolls itself AND the outer brings the box's caret band back
//!    on screen.
//! 2. **The edge per R1** — a Contain editor (CodeArea) at its top edge
//!    swallows a latched wheel gesture; the outer stays (GREEN today, pinned
//!    for the move).
//! 3. **R2 — the offset is read-only** — `ScrollController.offset` is a
//!    public writable `Signal` (any widget or app can write an unclamped
//!    offset past the engine). Source-presence (the AP#15 idiom) until the
//!    field is a getter; then the compiler is the witness.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::space::Point as SpacePoint;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, ScrollPhase, UiEvent};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    code_area, column, container, rich_doc_area, rich_text_area_bound, scroll_area, spacer_of,
    text_area_bound, ScrollController,
};

use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 300.0,
    height: 200.0,
};
const BOX_H: f32 = 200.0;
/// The capped editors' rows (TextArea / RichTextArea scroll only past
/// `max_rows`).
const MAX_ROWS: usize = 6;
/// Enters — 40 new lines, far past every editor's fold.
const LINES: usize = 40;

type Harness = HeadlessHarness<WidgetApp>;

/// `editor` in a `BOX_H` box at the top of an outer ScrollArea with 2000 px
/// below it, in `dir`: the harness, the outer controller and the editor's id.
fn in_outer<W: Widget + 'static>(
    dir: LayoutDirection,
    type_name: &'static str,
    editor: impl FnOnce() -> W + 'static,
) -> (Harness, ScrollController, openapp_geo::WidgetId) {
    openapp_text::install_default_text_model_registry_factory();
    let outer = ScrollController::new();
    let oc = outer.clone();
    let mut h = common::mount(WINDOW, move || {
        scroll_area(
            column()
                .child(container().height(BOX_H).body(editor()))
                .child(spacer_of(2000.0)),
        )
        .with_controller(oc)
    });
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, dir);
    h.tick_until_idle();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    // By the type's last path segment: CodeArea / RichDocArea report their
    // full (generic) path (the `RuntimeProbe::find` rule).
    let ids: Vec<_> = {
        let root = runtime.root().expect("mounted");
        let arena = runtime.arena();
        let (generic, plain) = (format!("::{type_name}<"), format!("::{type_name}"));
        runtime
            .descendants(root)
            .into_iter()
            .filter(|id| {
                arena.get(*id).is_some_and(|w| {
                    let tn = w.type_name();
                    tn == type_name || tn.contains(&generic) || tn.ends_with(&plain)
                })
            })
            .collect()
    };
    assert_eq!(ids.len(), 1, "one {type_name} in the fixture");
    let id = ids[0];
    runtime.set_focus(Some(id));
    h.tick_until_idle();
    (h, outer, id)
}

/// Scroll the outer away (a test-side write), then move the caret `LINES`
/// lines down: the editor must scroll itself and the outer must bring the
/// box's band back (at most `BOX_H - 1`).
fn caret_follow_chains(
    name: &str,
    h: &mut Harness,
    outer: &ScrollController,
    editor: openapp_geo::WidgetId,
) {
    outer.scroll_to(SpacePoint::new(0.0, 1000.0));
    h.tick_until_idle();
    for _ in 0..LINES {
        h.press_key(Key::Enter);
    }
    h.tick_until_idle();
    let window = h.window_id();
    let inner = h
        .app()
        .runtime(window)
        .expect("the runtime")
        .scroll_viewport_offset_for_test(editor)
        .expect("the editor declares a viewport")
        .y;
    let o = outer.offset_signal().get().y;
    assert!(inner > 0.0, "{name}: the caret moved below the editor's fold, so the editor scrolled (inner offset.y {inner})");
    assert!(
        o < BOX_H - 1.0,
        "{name}: the caret must be ON SCREEN — the outer viewport has to bring the editor's caret band back (outer \
         offset.y {o}; the editor's box is 0..{BOX_H} in the outer content). An editor that writes its own controller \
         scrolls itself and nothing outside it"
    );
}

fn each_direction(
    name: &str,
    build: impl Fn(LayoutDirection) -> (Harness, ScrollController, openapp_geo::WidgetId),
) {
    for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
        let (mut h, outer, id) = build(dir);
        caret_follow_chains(&format!("{name} {dir:?}"), &mut h, &outer, id);
    }
}

#[test]
fn a_code_area_caret_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        each_direction("CodeArea", |dir| {
            in_outer(
                dir,
                "CodeArea",
                || code_area(openapp_text::GapBuffer::new()),
            )
        })
    });
}

#[test]
fn a_text_area_caret_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        each_direction("TextArea", |dir| {
            in_outer(dir, "TextArea", || {
                text_area_bound(Signal::new(String::new()))
                    .max_rows(Some(MAX_ROWS))
                    .build()
            })
        })
    });
}

#[test]
fn a_rich_text_area_caret_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        each_direction("RichTextArea", |dir| {
            in_outer(dir, "RichTextArea", || {
                rich_text_area_bound(Signal::new(String::new()))
                    .max_rows(Some(MAX_ROWS))
                    .build()
            })
        })
    });
}

#[test]
fn a_rich_doc_area_caret_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        each_direction("RichDocArea", |dir| {
            in_outer(dir, "RichDocArea", rich_doc_area)
        })
    });
}

/// R1: a Contain editor at its top edge swallows a latched wheel gesture
/// scrolling up — the outer (scrolled to 100, the editor's lower half under
/// the pointer) stays.
#[test]
fn at_its_edge_a_contain_editor_swallows_the_wheel() {
    on_main(|| {
        let (mut h, outer, editor) = in_outer(LayoutDirection::Ltr, "CodeArea", || {
            code_area(openapp_text::GapBuffer::new())
        });
        outer.scroll_to(SpacePoint::new(0.0, 100.0));
        h.tick_until_idle();
        let pos = Point::new(50.0, 50.0);
        for (phase, dy) in [
            (ScrollPhase::Started, -30.0),
            (ScrollPhase::Moved, -30.0),
            (ScrollPhase::Ended, 0.0),
        ] {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos,
                delta_x: 0.0,
                delta_y: dy,
                modifiers: Modifiers::NONE,
                phase,
            });
            h.tick();
        }
        h.tick_until_idle();
        let window = h.window_id();
        let inner = h
            .app()
            .runtime(window)
            .expect("the runtime")
            .scroll_viewport_offset_for_test(editor)
            .expect("a viewport")
            .y;
        assert!(
            inner.abs() <= 0.5,
            "precondition: the editor stays at its top edge"
        );
        let o = outer.offset_signal().get().y;
        assert!((o - 100.0).abs() <= 0.5, "Contain (CodeArea): at its edge the wheel is swallowed — the outer stays at 100; got {o}");
    });
}

/// R2 — `ScrollController.offset` goes read-only: a getter, writes only
/// through the clamped controller methods and the engine's doors.
#[test]
fn the_scroll_controllers_offset_is_not_a_public_writable_field() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-widget/src/scroll_viewport.rs"
    ))
    .expect("scroll_viewport.rs");
    let start = src
        .find("pub struct ScrollController {")
        .expect("the ScrollController struct");
    let body = &src[start..start + src[start..].find("\n}").expect("the struct's end")];
    assert!(
        !body.contains("pub offset: Signal<"),
        "R2: `ScrollController.offset` is a PUBLIC WRITABLE `Signal<Point>` — any widget or app can `offset.set(..)` \
         an unclamped offset past the scroll engine. w7-15c makes it read-only (a getter; writes only through the \
         clamped controller methods and the engine's doors)"
    );
}

// w7-04: the text/box sweep must not strand the last editor rows inside
// intentional viewports. Reuse the real caret/outer-engine contract at every
// requested reading scale; retain its LTR and RTL legs and original oracle.
#[test]
fn editor_last_rows_remain_revealable_at_every_reading_scale() {
    on_main(|| {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                openapp_style::__set_preferences_override(None);
            }
        }
        let _reset = Reset;
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut prefs = openapp_style::AccessibilityPreferences::default();
            prefs.text_scale = scale;
            openapp_style::__set_preferences_override(Some(prefs));
            each_direction(&format!("CodeArea reading={scale}"), |dir| {
                in_outer(
                    dir,
                    "CodeArea",
                    || code_area(openapp_text::GapBuffer::new()),
                )
            });
            each_direction(&format!("TextArea reading={scale}"), |dir| {
                in_outer(dir, "TextArea", || {
                    text_area_bound(Signal::new(String::new()))
                        .max_rows(Some(MAX_ROWS))
                        .build()
                })
            });
            each_direction(&format!("RichTextArea reading={scale}"), |dir| {
                in_outer(dir, "RichTextArea", || {
                    rich_text_area_bound(Signal::new(String::new()))
                        .max_rows(Some(MAX_ROWS))
                        .build()
                })
            });
            each_direction(&format!("RichDocArea reading={scale}"), |dir| {
                in_outer(dir, "RichDocArea", rich_doc_area)
            });
        }
    });
}
