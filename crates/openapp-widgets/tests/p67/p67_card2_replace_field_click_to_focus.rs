//! **Phase 6.7 Card 2 — REPLACE-FIELD CLICK-TO-FOCUS (runtime path).**
//!
//! Card 2 opens the find bar's second row in replace mode, hosting an embedded
//! replace `TextField`. A real `MouseDown` inside that row-2 replace-field box
//! must move focus to the embedded replace field — the symmetric counterpart of
//! the row-1 search-field click-to-focus (`behav_fb_live_keystroke_search`).
//!
//! This drives the GENUINE production path end to end:
//!   1. ⌘F surfaces the bar (auto-focusing its embedded SEARCH field).
//!   2. The disclosure chevron is clicked (a real MouseDown at its region
//!      center) → `toggle_replace_mode` → the bar grows to two rows and the
//!      replace field is now revealed.
//!   3. A real `MouseDown` at the CENTER of the replace-field SUB-rect (sourced
//!      from the bar's LIVE region SSOT, not a constant mirror) must move
//!      `FocusManager::focused()` to the embedded REPLACE field id.
//!
//! ## THE MUTATION THAT FLIPS THIS RED (AP#18 revert-replay)
//!
//! Reverting the runtime's row-2 click-to-focus branch (the
//! `overlay_replace_field_rect` / `overlay_replace_field_id` consult +
//! `focus_replace_id` apply) leaves the in-bar click consumed as `Handled` with
//! NO focus side-effect → focus stays on the document (or search field) and the
//! assertion fails. Reverting `compute_region_rect`'s replace arm makes
//! `overlay_replace_field_rect` return `None` even in replace mode → the click
//! never resolves the replace field → RED.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md` (Card 2).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime, Widget, WidgetHandle};
use openapp_widgets::{text_field, TextField};

// ── on_main singleton-worker serializer (verbatim idiom from the sibling
//    p67_fb3 witness). Every #[test] touches the main-thread-pinned
//    openapp-signals runtime; cargo runs each test on a fresh OS thread, so the
//    bodies are serialized onto one persistent worker thread. ───────────────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Install both registry factories once per test binary: the text-model factory
/// backs the embedded fields' caret + model registration, the findable factory
/// backs the live-search bridge.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a per-window `Runtime` rooted at a single document `TextField`.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// A real `MouseDown` in the row-2 replace-field box must focus the embedded
/// replace field.
#[test]
fn replace_field_click_focuses_embedded_replace_field() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(674), "alpha beta alpha");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // (1) Surface the bar (⌘F). Read the embedded REPLACE field id off the
        //     mounted overlay (drained by overlay_register_children alongside the
        //     search field).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let replace_id = runtime
            .find_bar_mut()
            .expect("⌘F must surface the find bar")
            .overlay_replace_field_id()
            .expect("the surfaced bar must have drained + recorded its replace field id");

        // Run one paint pass so the bar's committed content-bounds materialize.
        {
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.paint(&mut painter);
        }

        // (2) Open replace mode by clicking the DISCLOSURE region (a real
        //     MouseDown at its center). Source the geometry from the LIVE region
        //     SSOT. Find mode → request the find-mode disclosure rect.
        let disc = runtime
            .find_bar_region_rect_for_test(FindBarRegion::Disclosure, false)
            .expect("Disclosure region resolves on the surfaced bar");
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center(disc).x;
            let __w606_input_1 = center(disc).y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        // The bar is now in replace mode (row 2 revealed). Repaint so the taller
        // content-bounds + row-2 geometry are committed.
        {
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.paint(&mut painter);
        }

        // Move focus to the DOCUMENT first, to prove the click MOVES focus.
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "pre-condition: focus is on the document before the replace-field click"
        );

        // (3) Dispatch a REAL MouseDown at the CENTER of the replace-field
        //     SUB-rect (replace-mode geometry, from the LIVE region SSOT).
        let rf = runtime
            .find_bar_region_rect_for_test(FindBarRegion::ReplaceField, true)
            .expect("ReplaceField region resolves in replace mode");
        let click = center(rf);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = click.x;
            let __w606_input_1 = click.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        // ── ASSERT: the click moved focus to the EMBEDDED replace field.
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(replace_id),
            "Card 2: a click in the bar's row-2 replace-field region must focus \
             the embedded replace field — the runtime's row-2 click-to-focus \
             branch (overlay_replace_field_rect / _id) must move focus there."
        );
    });
}
