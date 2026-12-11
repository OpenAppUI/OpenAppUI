//! Card `w7-15c` — the scroll engine's rulings for the editor move, pinned.
//!
//! 1. **Ruling Q1 — a follow that MOVED the offset is scroll activity**: the
//!    autohiding bar re-arms (the controller's `scroll_activity` generation
//!    bumps), as NSScrollView flashes on any programmatic scroll; a follow
//!    whose rect is already shown moves nothing and notes nothing.
//! 2. **Ruling Q2 — the engine clamps the STORED offset** when the extent or
//!    the viewport moves (the editors' self-healing clamps are gone): a
//!    document that shrinks under a scrolled-down editor leaves no stale
//!    over-scroll in its controller.
//! 3. **Ruling Q2 — the commit ORDER**: extents → the stored clamp →
//!    `stick_to_end` / `anchor_leading` / `follow`. Each of the three reads
//!    the extents the commit just wrote, so no behavioural leg can tell the
//!    orders apart today; the order is pinned at the source (the AP#15
//!    source-presence idiom) so a reorder that WOULD let a clamp undo a stick
//!    or a follow fails here first.
//! 4. **Ruling (b) — a caret past every line seen so far is reachable**:
//!    typing at a long line's end in a narrow CodeArea keeps the caret inside
//!    the text view in the SAME frame as each key (the caret's x is learned
//!    into the declared extent before the follow is published).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::{code_area, column, container, rich_doc_area, ScrollController};

use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 300.0,
    height: 300.0,
};

/// The one node whose type is `name` (by the last path segment: CodeArea /
/// RichDocArea report their full generic path), focused through the runtime's
/// programmatic focus door.
fn focus_the(h: &mut HeadlessHarness<WidgetApp>, name: &str) -> WidgetId {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    let root = runtime.root().expect("mounted");
    let (generic, plain) = (format!("::{name}<"), format!("::{name}"));
    let ids: Vec<_> = {
        let arena = runtime.arena();
        runtime
            .descendants(root)
            .into_iter()
            .filter(|id| {
                arena.get(*id).is_some_and(|w| {
                    let tn = w.type_name();
                    tn == name || tn.contains(&generic) || tn.ends_with(&plain)
                })
            })
            .collect()
    };
    assert_eq!(ids.len(), 1, "one {name} in the fixture");
    runtime.set_focus(Some(ids[0]));
    h.tick_until_idle();
    ids[0]
}

fn stored_offset(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
) -> openapp_geo::space::Point<openapp_geo::space::Content> {
    h.app()
        .runtime(h.window_id())
        .expect("the runtime")
        .scroll_viewport_offset_for_test(id)
        .expect("the editor declares a viewport")
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-ENGINE × L8; kind=mechanism-witness; mechanism=ruling Q1 — a declared follow that moved the offset bumps scroll_activity (the bar re-arms); one whose rect is already shown moves nothing and bumps nothing
#[test]
fn a_follow_that_moves_the_view_shows_the_bar_and_one_that_does_not_stays_quiet() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = common::mount(WINDOW, move || {
            column().child(container().height(200.0).body(rich_doc_area().scroll(c)))
        });
        focus_the(&mut h, "RichDocArea");
        let quiet = controller.scroll_activity_signal().peek();
        for _ in 0..40 {
            h.press_key(Key::Enter);
        }
        h.tick_until_idle();
        let moved = controller.offset_signal().peek();
        assert!(moved.y > 0.0, "precondition: 40 Enters move the caret below the fold, the follow scrolls (offset {moved:?})");
        assert!(
            controller.scroll_activity_signal().peek() > quiet,
            "[Q1] a follow that MOVED the offset is scroll activity — the autohiding bar re-arms; activity stayed at {quiet}"
        );

        // The caret stays on its (shown) line: the follow's rect changes, the
        // reveal moves nothing.
        let shown = controller.scroll_activity_signal().peek();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "x".to_string(),
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            controller.offset_signal().peek(),
            moved,
            "precondition: a caret move on a shown line scrolls nothing"
        );
        assert_eq!(
            controller.scroll_activity_signal().peek(),
            shown,
            "[Q1] a follow whose rect is already shown moves nothing and notes no activity (the bar does not flash)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-ENGINE × L8; kind=mechanism-witness; mechanism=ruling Q2 — the engine's extent commit clamps the stored offset when the extent shrinks under a scrolled-down editor
#[test]
fn a_shrinking_document_clamps_the_stored_offset() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let body = (0..200)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let area = code_area(openapp_text::GapBuffer::from(body));
        let handle = area.handle();
        let mut h = common::mount(WINDOW, move || {
            column().child(container().height(200.0).body(area))
        });
        let id = focus_the(&mut h, "CodeArea");
        handle.scroll_to_line(190);
        h.tick_until_idle();
        let deep = stored_offset(&h, id);
        assert!(
            deep.y > 1000.0,
            "precondition: the editor is scrolled deep into its 200 lines ({deep:?})"
        );

        handle.set_text("short");
        h.tick_until_idle();
        let after = stored_offset(&h, id);
        assert_eq!(
            after.y, 0.0,
            "[Q2] a one-line document fits its viewport: the engine's extent commit clamps the STORED offset to 0 — a \
             stale over-scroll {after:?} is left in the controller"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-ENGINE × L8; kind=source-presence; mechanism=ruling Q2's commit order — extents → the stored clamp → stick_to_end / anchor_leading / follow (each reads the just-committed extents, so the order is pinned at the source)
#[test]
fn the_stored_clamp_runs_after_the_extents_and_before_stick_anchor_and_follow() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-widget/src/scroll_viewport.rs"
    ))
    .expect("scroll_viewport.rs");
    let start = src
        .find("pub(crate) fn commit(&self, ctx: &crate::GeometryCtx<'_>, bounds: Rect) {")
        .expect("the extent commit");
    // One line per statement whatever rustfmt's split: no space inside
    // `( … )`, no trailing comma.
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace(", )", ")")
            .replace("( ", "(")
            .replace(" )", ")")
    };
    let body = norm(&src[start..start + src[start..].find("\n    }\n").expect("the commit's end")]);
    let at = |needle: &str| {
        body.find(&norm(needle))
            .unwrap_or_else(|| panic!("the commit no longer contains `{needle}`"))
    };
    let extents = at("c.content_size.set(content);");
    let clamp = at("c.offset.set_if_changed(clamp_scroll_offset(cur, c.content_size.peek(), c.viewport_size.peek()));");
    let stick = at("if self.stick.as_ref().is_some_and(|stick| stick.stuck.get())");
    let anchor = at("if let Some(anchor) = &self.anchor {");
    let follow = at("if let Some(follow) = &self.follow {");
    assert!(
        extents < clamp && clamp < stick && clamp < anchor && clamp < follow,
        "[Q2] the commit order is extents → the stored clamp → stick_to_end / anchor_leading / follow (a clamp after them \
         could undo a stick or a follow, or fight an anchor); positions: extents {extents}, clamp {clamp}, stick {stick}, \
         anchor {anchor}, follow {follow}"
    );
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-ENGINE × L8; kind=mechanism-witness; mechanism=ruling (b) — a CodeArea learns the caret's x into its declared extent before publishing the follow, so typing at a long line's end keeps the caret inside the text view in the same frame as each key
#[test]
fn typing_at_a_long_lines_end_reveals_the_caret_in_the_same_frame() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        const BOX_W: f32 = 150.0;
        let mut h = common::mount(WINDOW, || {
            column().child(
                container()
                    .width(BOX_W)
                    .height(60.0)
                    .body(code_area(openapp_text::GapBuffer::new())),
            )
        });
        let id = focus_the(&mut h, "CodeArea");
        let mut overflowed = false;
        for i in 0..60 {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "m".to_string(),
                }
                .build(),
            );
            // ONE frame after the key.
            h.tick();
            let caret = h
                .app()
                .runtime(h.window_id())
                .expect("the runtime")
                .arena()
                .caret_view_for(id, |view| view.local_rect())
                .flatten()
                .expect("the focused editor's caret");
            assert!(
                caret.origin.x >= -0.5 && caret.origin.x + caret.size.width <= BOX_W + 0.5,
                "[ruling b] after key {i} the caret must be inside the {BOX_W} px editor in the SAME frame; its local x \
                 is {} .. {}",
                caret.origin.x,
                caret.origin.x + caret.size.width
            );
            overflowed |= stored_offset(&h, id).x > 0.0;
        }
        assert!(overflowed, "precondition: 60 characters run past the {BOX_W} px view, so the editor scrolls horizontally");
    });
}
