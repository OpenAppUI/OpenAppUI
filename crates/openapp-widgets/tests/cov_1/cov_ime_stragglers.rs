//! COVERAGE witnesses — per-widget IME/edit STRAGGLER lines the campaign's
//! curated named-target set never exercises. Every assertion is band-aid-immune
//! (real runtime dispatch / the per-window `FocusManager` / the bound-model
//! plaintext / the REAL `accesskit_consumer` text-selection), never a source
//! string, and each is driven through the production path (never a synthetic
//! direct-`handle` call) so the covered line is the one production would run.
//!
//! ## `rich_text_field.rs:4066` / `rich_text_area.rs:4480` — the disabled
//! `handle` short-circuit (the RICH mirrors of the plain-widget gates already
//! pinned by `behav_ig_cov_disabled_click_gate_and_boxed_accepts`).
//!
//! The IG suite only covers `TextField`/`TextArea`. `RichTextField` and
//! `RichTextArea` carry SEPARATE `Widget::handle` impls with their own
//! `if self.is_disabled.peek() { return EventResult::Ignored }` gate. A disabled
//! rich widget is not focusable, so keyboard/IME (which route to the FOCUSED
//! widget) never reach `handle`; a plain left-click, however, hit-tests to it
//! (hit-testing is focus-independent) and IS dispatched — there the gate fires.
//! LOAD-BEARING: the normal `MouseDown` arm calls `ctx.request_focus(handle)`,
//! which the runtime applies UNCONDITIONALLY (only the auto-focus FALLBACK
//! checks focusability), so without the gate a disabled rich widget's OWN
//! `request_focus` would focus it. The paired ENABLED control focusing at the
//! same coordinates proves the click lands on the widget (non-vacuity).
//!
//! ## `text_area.rs:2122-2123` — the `display_string_for_test` SSOT accessor.
//!
//! The `text_transform` case-fold SSOT the paint body shapes for a non-empty
//! model. A `.text_transform(Uppercase)` area DISPLAYS the folded glyphs while
//! the bound model / `TextAreaHandle::text` stays the raw text — pinned against
//! the divergence of the two (folded display ≠ raw model).
//!
//! ## `code_area.rs:2974-2975` — the untrusted-IME-cursor char-boundary clamp.
//!
//! `CodeArea::accessibility_text` splices a live IME preedit into the caret line
//! and anchors the AX caret at the composition cursor. The composition cursor
//! END arrives from the platform IME and is untrusted; when it lands
//! mid-codepoint the code clamps it DOWN to the nearest preedit char boundary
//! before `&pre[..cursor_end]`. The existing `behav_ca_composition_ax_republish`
//! only ever sends a cursor AT a boundary (`PREEDIT.len()`), so the clamp loop
//! never runs. A mid-codepoint cursor exercises it — and it is doubly
//! load-bearing: without the loop `&pre[..cursor_end]` PANICS on the non-boundary
//! slice, and the asserted AX-caret index pins the DOWN direction (an UP-clamp
//! would land one grapheme further right).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalRuntime;
use openapp_style::TextTransform;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{code_area_shared, rich_text_area, rich_text_field, text_area, Styled};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Mount `widget` as the root of a fresh per-window [`Runtime`] and run the
/// first layout pass. Returns the runtime + the widget's canonical id.
fn mount(win: u64, widget: Box<dyn Widget>) -> (Runtime, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(wid(win));
    let (id, _handle) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(id);
    runtime.layout(WIN);
    (runtime, id)
}

fn focused_id(runtime: &Runtime) -> Option<WidgetId> {
    runtime.focus().focused().map(|h| h.id())
}

// ═══════════════════════════════════════════════════════════════════════
// rich_text_field.rs:4066 — the disabled `RichTextField::handle` gate.
// ═══════════════════════════════════════════════════════════════════════

/// A left-click at a disabled `RichTextField`'s rect reaches its `handle`
/// (hit-test is focus-independent) and MUST short-circuit to
/// `EventResult::Ignored`: it does not focus and its model is untouched. The
/// paired ENABLED control focusing at the same coordinates proves the click
/// lands on the widget (non-vacuity), so the disabled field genuinely executes
/// line 4066.
#[test]
fn disabled_rich_text_field_click_short_circuits_handle_no_focus() {
    on_main(|| {
        // ── Control: an ENABLED rich field focuses on a click at (12,12).
        let enabled = rich_text_field(StyledString::with_text("", RichStyle::default())).build();
        let (mut rt_e, id_e) = mount(0x71A1, Box::new(enabled));
        let _ = rt_e.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            focused_id(&rt_e),
            Some(id_e),
            "[cov #4066] control: an ENABLED RichTextField must focus on a click \
             at (12,12) — proves the click reaches `handle`"
        );

        // ── The disabled field at the same coordinates must be click-inert.
        let builder =
            rich_text_field(StyledString::with_text("seed", RichStyle::default())).disabled(true);
        let handle = builder.handle();
        let field = builder.build();
        let (mut rt_d, id_d) = mount(0x71A2, Box::new(field));

        let _ = rt_d.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        SignalRuntime::flush();

        assert_ne!(
            focused_id(&rt_d),
            Some(id_d),
            "[cov #4066] a disabled RichTextField must NOT focus on a click — its \
             `handle` short-circuits before the MouseDown arm's `request_focus`"
        );
        assert_eq!(
            focused_id(&rt_d),
            None,
            "[cov #4066] nothing else is focusable, so focus stays empty"
        );
        assert_eq!(
            handle.text(),
            "seed",
            "[cov #4066] a click on a disabled RichTextField must not mutate its model"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// rich_text_area.rs:4480 — the disabled `RichTextArea::handle` gate.
// ═══════════════════════════════════════════════════════════════════════

/// Mirror of the field gate for the multi-line rich area (a separate `handle`
/// impl with its own disabled short-circuit).
#[test]
fn disabled_rich_text_area_click_short_circuits_handle_no_focus() {
    on_main(|| {
        // ── Control: an ENABLED rich area focuses on a click at (12,12).
        let enabled = rich_text_area(StyledString::with_text("", RichStyle::default())).build();
        let (mut rt_e, id_e) = mount(0x71B1, Box::new(enabled));
        let _ = rt_e.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            focused_id(&rt_e),
            Some(id_e),
            "[cov #4480] control: an ENABLED RichTextArea must focus on a click at \
             (12,12) — proves the click reaches `handle`"
        );

        // ── The disabled area at the same coordinates must be click-inert.
        let builder =
            rich_text_area(StyledString::with_text("seed", RichStyle::default())).disabled(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut rt_d, id_d) = mount(0x71B2, Box::new(area));

        let _ = rt_d.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        SignalRuntime::flush();

        assert_ne!(
            focused_id(&rt_d),
            Some(id_d),
            "[cov #4480] a disabled RichTextArea must NOT focus on a click — its \
             `handle` short-circuits before the MouseDown arm's `request_focus`"
        );
        assert_eq!(
            focused_id(&rt_d),
            None,
            "[cov #4480] nothing else is focusable, so focus stays empty"
        );
        assert_eq!(
            handle.text(),
            "seed",
            "[cov #4480] a click on a disabled RichTextArea must not mutate its model"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// text_area.rs:2122-2123 — the `display_string_for_test` fold SSOT.
// ═══════════════════════════════════════════════════════════════════════

/// A `.text_transform(Uppercase)` area DISPLAYS the folded glyphs while the
/// bound model stays the raw lowercase text — the divergence pins the fold
/// (`display_string_for_test` is the SSOT the paint body shapes).
#[test]
fn text_area_display_string_folds_via_text_transform_while_model_stays_raw() {
    on_main(|| {
        install_defaults();
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from("hello")))
            .text_transform(TextTransform::Uppercase);
        let handle = builder.handle();
        let area = builder.build();

        assert_eq!(
            area.display_string_for_test(),
            "HELLO",
            "[cov #2122] the DISPLAY SSOT folds the model via text_transform"
        );
        assert_eq!(
            handle.text(),
            "hello",
            "[cov #2122] the bound model stays the RAW lowercase text — the fold is \
             display-only (folded display ≠ raw model)"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// code_area.rs:2974-2975 — the untrusted-IME-cursor char-boundary clamp.
// ═══════════════════════════════════════════════════════════════════════

/// Role-descent to the editor node in a built consumer tree.
fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

/// Mount a focused, AX-published `code_area` over `model` with the caret parked
/// at byte `caret`. (`code_area` has no `auto_focus` builder, so focus is set
/// explicitly — IME events route to the focused widget's `Widget::handle`.)
fn mount_focused_code_area(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
) -> (Runtime, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(wid(win));
    let area = code_area_shared(model).accessibility_label("editor");
    let handle = area.handle();
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(id);
    runtime.layout(WIN);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    runtime.layout(WIN);
    // Park the caret, then paint so `last_bounds` is set (the composition's
    // caret-line damage band needs it) and flush.
    handle.set_caret(caret);
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
    (runtime, id)
}

/// The global-USV index of the published AX text-selection caret (through the
/// REAL `accesskit_consumer`), i.e. the position `accessibility_text` anchored.
fn ax_caret_usv(runtime: &mut Runtime) -> usize {
    let full = runtime.publish_full_ax_tree().into_accesskit();
    let tree = accesskit_consumer::Tree::new(full, true);
    let editor = find_editor(tree.state().root()).expect("editor node accepted by the consumer");
    let focus = editor
        .text_selection_focus()
        .expect("composition caret visible to the consumer");
    focus.to_global_usv_index()
}

// `に` = bytes 0..3, `ほ` = bytes 3..6. Char boundaries: {0, 3, 6}.
// Non-boundaries (mid-codepoint): {1, 2, 4, 5}.
const PREEDIT: &str = "にほ";

/// A composition cursor END that lands MID-CODEPOINT (untrusted IME input) must
/// be clamped DOWN to the nearest preedit char boundary before the AX splice
/// slices `&pre[..cursor_end]`. Model "hello world", caret at byte 5 (after
/// "hello" — 5 graphemes). The AX caret sits at `5 model + N preedit graphemes`
/// where N is the grapheme count of the preedit up to the CLAMPED cursor.
///
/// Doubly load-bearing: without the clamp loop the non-boundary slice PANICS;
/// and the exact index pins the DOWN direction (an UP-clamp of byte 4 would land
/// at byte 6 = 2 graphemes → 7, not 3 = 1 grapheme → 6).
#[test]
fn code_area_ime_preedit_midcodepoint_cursor_clamps_ax_caret_down_to_boundary() {
    on_main(|| {
        // (a) cursor END mid-FIRST-char (byte 1, inside `に`) → clamps DOWN to
        //     boundary 0 → 0 preedit graphemes → AX caret at the 5 model graphemes.
        let (mut rt_a, _id_a) = mount_focused_code_area(
            0x71C1,
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
                "hello world".to_string(),
            )),
            5,
        );
        let _ = rt_a.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((1, 1)), // NON-boundary — mid-`に`
        });
        let _ = rt_a.flush_signals();
        assert_eq!(
            ax_caret_usv(&mut rt_a),
            5,
            "[cov #2974] a mid-FIRST-char cursor (byte 1) clamps DOWN to preedit \
             boundary 0 → 5 model + 0 preedit graphemes (an UP-clamp would give 6)"
        );

        // (b) cursor END mid-SECOND-char (byte 4, inside `ほ`) → clamps DOWN to
        //     boundary 3 → 1 preedit grapheme (`に`) → 5 + 1 = 6.
        let (mut rt_b, _id_b) = mount_focused_code_area(
            0x71C2,
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
                "hello world".to_string(),
            )),
            5,
        );
        let _ = rt_b.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((4, 4)), // NON-boundary — mid-`ほ`
        });
        let _ = rt_b.flush_signals();
        assert_eq!(
            ax_caret_usv(&mut rt_b),
            6,
            "[cov #2974] a mid-SECOND-char cursor (byte 4) clamps DOWN to preedit \
             boundary 3 → 5 model + 1 preedit grapheme (an UP-clamp would give 7)"
        );

        // (c) CONTROL — cursor END already ON boundary 3 (after `に`): the clamp
        //     loop body does NOT run, and the result matches (b)'s clamped 4→3,
        //     confirming byte 4 snapped to boundary 3 (not up to 6).
        let (mut rt_c, _id_c) = mount_focused_code_area(
            0x71C3,
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
                "hello world".to_string(),
            )),
            5,
        );
        let _ = rt_c.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((3, 3)), // ON boundary — clamp loop is skipped
        });
        let _ = rt_c.flush_signals();
        assert_eq!(
            ax_caret_usv(&mut rt_c),
            6,
            "[cov #2974] control: a boundary cursor (byte 3) needs no clamp — 5 + 1 \
             graphemes; matches (b)'s 4→3 down-clamp"
        );
    });
}
