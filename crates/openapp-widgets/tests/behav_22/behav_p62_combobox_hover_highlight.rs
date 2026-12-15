//! Phase 6.2 — Combobox results-list **menu-tracking pointer hover**.
//!
//! Industry-standard combobox behavior: the pointer moves the SAME
//! `highlighted_index` the keyboard arrows drive (NSMenu / Win32 combo dropdowns
//! / Downshift / React Select), so a hovered row IS the Enter target and hover +
//! arrow-nav share ONE highlight. Pre-fix `ComboboxBody::handle` had no
//! `MouseMove` arm — moving the pointer over the results highlighted nothing.
//!
//! Two defensive properties beyond "hover moves the highlight":
//! - **Hover does NOT scroll** (only keyboard does): auto-scrolling a hovered
//!   row into view would yank the list out from under the cursor.
//! - **Hover off the rows clears only a POINTER-set highlight** (card
//!   `w6-05b1`, ruling F2): a key-set highlight IS the keyboard's position /
//!   Enter target and stays; a per-pixel move within one row must not churn
//!   the signal.
//!
//! Band-aid-immune BEHAVIORAL witnesses: `highlighted_index_for_test()`, the
//! self-managed `scroll_offset_for_test()`, and the `EventResult` — never source
//! text. Card `w6-05b1` RE-POINT (not a weakening): the result rows are the
//! body's ITEMS — the RUNTIME resolves the row under the pointer and moves the
//! shared highlight (`ItemHost::moves_cursor`) — so the
//! pointer arms mount the body as a popup on a runtime (`PopupOnARuntime`).
//! AP#18 revert-replay: drop the body's `moves_cursor` → hover moves nothing
//! (RED); never take the published key back → `hover_off_the_rows_clears…` REDs;
//! drop the follow's "the pointer rests on it" skip → the declared follow
//! reveals the hovered, partially-clipped row (RED on `hover_does_not_scroll…`).
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{BoxConstraints, Size};
use openapp_widget::EventResult;
use openapp_widgets::ComboboxBody;

use crate::common::on_main;

#[path = "../support/popup_on_a_runtime.rs"]
mod popup_on_a_runtime;
use openapp_widgets_testkit::runtime_input;
use popup_on_a_runtime::PopupOnARuntime;

/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

/// The panel's top content inset (its 1 px border + the stock list padding):
/// row `i` spans `[INSET + i*h, INSET + (i+1)*h)` below the panel's top.
const INSET: f32 = 5.0;

fn labels(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Item {i}")).collect()
}

fn solve_layout<W: openapp_widget::Widget + 'static>(w: impl FnOnce() -> W, max: Size) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max,
    })
    .size(w)
}

/// An open 5-result list mounted as a popup at the window's top-left corner.
fn mounted_results(seed: u64) -> PopupOnARuntime {
    PopupOnARuntime::mount(
        seed,
        ComboboxBody::new_for_test(labels(5), 10),
        popup_on_a_runtime::Point::new(0.0, 0.0),
    )
}

/// The window point at the centre of row `row`'s band.
fn row_point(m: &PopupOnARuntime, row: usize) -> popup_on_a_runtime::Point {
    m.at(100.0, INSET + row_height() * (row as f32 + 0.5))
}

fn highlighted(m: &PopupOnARuntime) -> Option<usize> {
    m.with_body(|body: &ComboboxBody<String>| body.highlighted_index_for_test())
}

// ─────────────────────────────────────────────────────────────────────────
// Hover moves the SHARED highlighted_index (the Enter target).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hover_moves_shared_highlighted_index_and_is_passive() {
    on_main(|| {
        let mut m = mounted_results(22_6101);
        assert_eq!(highlighted(&m), None, "nothing hovered yet");

        let at = row_point(&m, 2);
        let r = runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            r,
            EventResult::Ignored,
            "hover tracking is passive — a MouseMove is not consumed"
        );
        assert_eq!(
            highlighted(&m),
            Some(2),
            "pointer over row 2 moves the shared highlight to Some(2)"
        );

        // Moving to another row re-maps it.
        let at = row_point(&m, 0);
        runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            highlighted(&m),
            Some(0),
            "moving up to row 0 re-maps the highlight to Some(0)"
        );

        // Hover OVERRIDES a prior keyboard highlight (shared index — whichever
        // input moved last wins).
        m.with_body(|body: &ComboboxBody<String>| body.set_highlighted_for_test(Some(4)));
        let at = row_point(&m, 1);
        runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            highlighted(&m),
            Some(1),
            "hover after a keyboard highlight moves the SAME index (shared)"
        );
    });
}

// Card `w6-05b1` CONTRACT CHANGE (ruling F2, named in the card report): one
// rule for every menu-shaped list — a POINTER-set highlight leaves with the
// pointer, a KEY-set one stays (the runtime takes back only the key it
// published).
#[test]
fn hover_off_the_rows_clears_a_pointer_set_highlight_but_keeps_a_key_set_one() {
    on_main(|| {
        let mut m = mounted_results(22_6102);
        let at = row_point(&m, 2);
        runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            highlighted(&m),
            Some(2),
            "precondition: the pointer set the highlight"
        );

        // Move into the panel's top inset (above row 0): NOT a row. The
        // pointer-set highlight leaves with the pointer.
        let inset = m.at(100.0, 2.0);
        runtime_input::hover(&mut m.rt, inset);
        assert_eq!(
            highlighted(&m),
            None,
            "a pointer-set highlight leaves with the pointer"
        );

        // A KEY-set highlight stays when the pointer comes and goes elsewhere.
        assert_eq!(
            runtime_input::key(&mut m.rt, openapp_platform::Key::ArrowDown),
            EventResult::Handled,
            "precondition: the keys move the highlight"
        );
        let keyed = highlighted(&m);
        assert!(keyed.is_some(), "precondition: ArrowDown highlighted a row");
        runtime_input::hover(&mut m.rt, popup_on_a_runtime::far_away());
        assert_eq!(
            highlighted(&m),
            keyed,
            "a key-set highlight stays when the pointer moves off the rows"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Hover does NOT scroll-into-view; keyboard DOES (the defensive contrast).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hover_does_not_scroll_but_keyboard_does() {
    on_main(|| {
        // w7-15b — the highlight follow is the engine's declared `follow`
        // (it skips a POINTER-set highlight), so both bodies are MOUNTED and the
        // pointer goes through the real dispatcher. 30 rows in a ten-row
        // viewport plus insets. Row 10 is bottom-clipped:
        // only its top shows — a genuine partially-visible row that
        // scroll-into-view WOULD pull in.
        let size = solve_layout(
            || ComboboxBody::new_for_test(labels(30), 30),
            Size {
                width: 200.0,
                height: 600.0,
            },
        );
        let (mut hover, hover_scroll) = mounted_body(size);
        assert!(
            hover_scroll.offset_signal().peek().y < 0.5,
            "starts at the top"
        );

        // HOVER the bottom-clipped row 10: 2 px into its rect, still inside
        // the popup (10 rows tall plus the insets).
        // 4 + 10 stock Small rows + 2.
        let row_10_y = 4.0 + 10.0 * row_height() + 2.0;
        assert!(
            row_10_y < size.height,
            "row 10 is bottom-clipped by the popup"
        );
        let _ = hover.mouse_move(openapp_geo::Point::new(50.0, row_10_y));
        hover.tick_until_idle();
        assert_eq!(
            with_body(&hover, |body| body.highlighted_index_for_test()),
            Some(10),
            "hovering the bottom-clipped row moves the highlight to it"
        );
        assert!(
            hover_scroll.offset_signal().peek().y < 0.5,
            "HOVER must NOT scroll the partially-visible row into view (offset \
             stays 0); got {}",
            hover_scroll.offset_signal().peek().y
        );

        // CONTROL — a fresh body where the SAME row 10 is reached by KEYBOARD
        // scrolls it into view (bottom-align: row_bot 272 - viewport 248 =
        // 24). This proves row 10 genuinely needs scrolling, so the hover
        // body's "stayed at 0" is real suppression, not a row that fit anyway.
        let (mut keyed, keyed_scroll) = mounted_body(size);
        with_body(&keyed, |body| body.set_highlighted_for_test(Some(10)));
        keyed.tick_until_idle();
        assert!(
            (keyed_scroll.offset_signal().peek().y - row_height()).abs() < 0.5,
            "KEYBOARD highlight of row 10 scrolls it into view (offset one row); \
             got {}",
            keyed_scroll.offset_signal().peek().y
        );
    });
}

type Harness = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;

/// A 30-row `ComboboxBody` mounted at `size` (the window's top-left), settled:
/// the harness and the list's controller.
fn mounted_body(size: Size) -> (Harness, openapp_widget::ScrollController) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let mut h = openapp_widgets_testkit::mount_at(
        Size {
            width: 600.0,
            height: 800.0,
        },
        size,
        move || {
            let body = ComboboxBody::new_for_test(labels(30), 30);
            *sink.borrow_mut() = Some(body.scroll_controller_for_test());
            body
        },
    );
    h.tick_until_idle();
    let scroll = slot.borrow_mut().take().expect("the body was built");
    (h, scroll)
}

/// Read the MOUNTED body (a test hook on the widget the runtime owns).
fn with_body<R>(h: &Harness, f: impl FnOnce(&ComboboxBody<String>) -> R) -> R {
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    f(
        rt.find(openapp_platform::query::Query::of::<ComboboxBody<String>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| {
                (widget as &dyn std::any::Any).downcast_ref::<ComboboxBody<String>>()
            })
            .expect("the body is mounted"),
    )
}
