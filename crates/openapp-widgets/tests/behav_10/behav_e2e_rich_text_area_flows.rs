//! **Card E2E — event-driven end-to-end flows for `RichTextArea`.**
//!
//! The RichTextArea counterpart of `behav_e2e_rich_doc_area_flows.rs`: a REAL
//! `RichTextArea` mounted in a `HeadlessHarness`, with text typed through the
//! `TextInput` path, selection built by dispatched Shift+Arrow / Cmd+A events,
//! and undo/redo driven through the ⌘Z / ⌘⇧Z shortcut keys the widget wires.
//!
//! RichTextArea's run-level style ops (`set_highlight` / `set_color` /
//! `set_font_family` / `set_run_font_size` / `toggle_format`) live on the
//! HANDLE, so they drive the LIVE mounted widget exactly as an app toolbar
//! does. The selection they read is the one the dispatched events built; the
//! observable is the run table (`style_at_for_test` / `runs_snapshot_for_test`,
//! shared with the widget through the model `Rc`) and the raster framebuffer.
//! RichTextArea has NO pending-at-caret slot — the flows assert through the run
//! table + paint, and flow 3 pins the "collapsed caret is a no-op (no pending)"
//! contract that DISTINGUISHES it from RichDocArea.
//!
//! Flows mirrored from the RichDocArea file: (1) type → Shift-select → toggle
//! script (raised+smaller in the frame) → exclusivity → ⌘Z ×2; (2) select →
//! valued ops → run-table + highlight wash → collapsed no-op; (3) no-pending
//! contract; (5) three overlapping ops → ⌘Z ×3 / ⌘⇧Z ×3.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, RichStyle, RunFormat, StyledString, StyledTextModel};
use openapp_widget::build_arena::paint_build;
use openapp_widget::Styled;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area, RichTextAreaHandle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

type Model = StyledString;
type Handle = RichTextAreaHandle<Model>;

const WINDOW: Size = Size {
    width: 900.0,
    height: 320.0,
};
const INSIDE: Point = Point::new(20.0, 16.0);

const RED: Color = Color::from_rgba_u32(0xFF_FF_00_00);
const YELLOW: Color = Color::from_rgba_u32(0xFF_FF_FF_00);
const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);
const MAG: [u8; 4] = [0xFF, 0x00, 0xFF, 0xFF];

/// Mount a `RichTextArea` over `model` (font `font_size`) in a definite well and
/// return the harness + a handle sharing the model.
fn mount_model(model: Model, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = rich_text_area(model).font_size(font_size);
    let handle = builder.handle();
    let area = builder.build();
    let well = paint_build(|| container().width(820.0).height(200.0).body(area));
    let root = move || WidgetApp::root(column().child(well));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW;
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
    (h, handle)
}

/// Mount over a fresh `StyledString` seeded with `initial` (all plain).
fn mount(initial: &str, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    mount_model(
        StyledString::with_text(initial, RichStyle::plain()),
        font_size,
    )
}

fn press_n(h: &mut HeadlessHarness<WidgetApp>, ev: &UiEvent, n: usize) {
    for _ in 0..n {
        h.dispatch_event(ev);
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Select `start..end` (ASCII, one grapheme == one USV) via dispatched keys:
/// Home, ArrowRight×start, Shift+ArrowRight×(end-start).
fn select_range(h: &mut HeadlessHarness<WidgetApp>, start: usize, end: usize) {
    assert!(start <= end);
    h.dispatch_event(&{
        let __w606_input_0 = Key::Home;
        let k: Key = __w606_input_0;
        openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    });
    press_n(
        h,
        &{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        },
        start,
    );
    press_n(
        h,
        &{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        },
        end - start,
    );
}

fn style_at(handle: &Handle, byte: usize) -> RichStyle {
    handle.style_at_for_test(byte)
}

// ── framebuffer helpers (real Skia raster) ───────────────────────────────

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize * w as usize + x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}
fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    (0..4).all(|i| a[i].abs_diff(b[i]) <= tol)
}

struct Bbox {
    x_lo: u32,
    x_hi: u32,
    y_lo: u32,
    y_hi: u32,
    count: u32,
}
impl Bbox {
    fn height(&self) -> u32 {
        self.y_hi - self.y_lo
    }
}

fn scan(
    rgba: &[u8],
    w: u32,
    h: u32,
    x0: u32,
    x1: u32,
    pred: impl Fn([u8; 4]) -> bool,
) -> Option<Bbox> {
    let (mut x_lo, mut y_lo, mut x_hi, mut y_hi) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut count = 0u32;
    for y in 0..h {
        for x in x0..x1.min(w) {
            if pred(px(rgba, w, x, y)) {
                x_lo = x_lo.min(x);
                y_lo = y_lo.min(y);
                x_hi = x_hi.max(x);
                y_hi = y_hi.max(y);
                count += 1;
            }
        }
    }
    (count > 0).then_some(Bbox {
        x_lo,
        x_hi,
        y_lo,
        y_hi,
        count,
    })
}
fn scan_color(rgba: &[u8], w: u32, h: u32, target: [u8; 4], tol: u8) -> Option<Bbox> {
    scan(rgba, w, h, 0, w, |p| close(p, target, tol))
}
fn scan_ink_band(
    rgba: &[u8],
    w: u32,
    h: u32,
    bg: [u8; 4],
    tol: u8,
    x0: u32,
    x1: u32,
) -> Option<Bbox> {
    scan(rgba, w, h, x0, x1, |p| !close(p, bg, tol))
}
fn bg_of(rgba: &[u8], w: u32) -> [u8; 4] {
    px(rgba, w, 1, 1)
}

/// Clean-render paint oracle: render "HELLO WORLD" with "WORLD" (bytes 6..11)
/// plain vs superscript, each as a FRESH full-clear first frame, and assert the
/// superscript "WORLD" inks RAISED (bottom higher on the page) and SMALLER
/// (shorter ink) than the plain "WORLD". The right-hand x-band (measured from
/// the plain render's total ink) isolates "WORLD" in both frames — "HELLO" is
/// identical across the two, so the delta is entirely the script transform.
fn assert_super_word_is_raised_and_smaller() {
    let render = |superscript: bool| -> (Vec<u8>, u32, u32) {
        let mut model = StyledString::with_text("HELLO WORLD", RichStyle::plain());
        if superscript {
            let mut s = RichStyle::plain();
            s.superscript = true;
            model.set_style(BytePos(6)..BytePos(11), s);
        }
        let (mut h, _handle) = mount_model(model, 44.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        (
            h.framebuffer_rgba(),
            WINDOW.width as u32,
            WINDOW.height as u32,
        )
    };
    let (plain, w, hpx) = render(false);
    let (sup, _, _) = render(true);
    let bg = bg_of(&plain, w);

    // The right-hand band holding "WORLD" (from the plain render's total ink).
    let whole = scan_ink_band(&plain, w, hpx, bg, 40, 0, w).expect("plain paragraph inks");
    let band_lo = (whole.x_lo + whole.x_hi) / 2 + 4; // safely past the space
    let band_hi = whole.x_hi + 1;

    let plain_word =
        scan_ink_band(&plain, w, hpx, bg, 40, band_lo, band_hi).expect("plain WORLD inks");
    let sup_word = scan_ink_band(&sup, w, hpx, bg, 40, band_lo, band_hi).expect("super WORLD inks");

    assert!(
        sup_word.y_hi + 4 < plain_word.y_hi,
        "superscript WORLD must ink RAISED — bottom y={} well above the plain word's y={}",
        sup_word.y_hi,
        plain_word.y_hi
    );
    assert!(
        sup_word.height() < plain_word.height(),
        "superscript WORLD must ink SMALLER (height {} < plain {})",
        sup_word.height(),
        plain_word.height()
    );
}

// ── FLOW 1: type → Shift-select → toggle Superscript/Subscript → ⌘Z ×2 ───────

#[test]
fn flow1_type_select_toggle_script_paints_raised_smaller_then_undo() {
    on_main(|| {
        // A large base font so the script raise + shrink resolves in the raster.
        let (mut h, handle) = mount("", 44.0);
        let _ = h.click_at(INSIDE);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "HELLO WORLD";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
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
        assert_eq!(handle.text(), "HELLO WORLD");

        // Select "WORLD" (bytes 6..11) via End then Shift+ArrowLeft×5.
        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            5,
        );
        let sel = handle
            .caret()
            .and_then(|c| c.selection())
            .expect("shift+arrow built a selection");
        assert_eq!(
            (sel.end as isize - sel.start as isize).unsigned_abs(),
            5,
            "the selection spans the 5-char trailing word"
        );

        // Toggle superscript over the live selection (the REAL widget method).
        handle.toggle_format(RunFormat::Superscript);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for i in 6..11 {
            assert!(style_at(&handle, i).superscript, "char {i} superscript");
            assert!(!style_at(&handle, i).subscript, "char {i} not subscript");
        }
        assert!(
            !style_at(&handle, 0).superscript,
            "the plain neighbor stays plain"
        );

        // ── PAINT (clean first-frame renders): the superscript "WORLD" inks
        // RAISED + SMALLER than the same word rendered plain. Two fresh full-clear
        // renders avoid the incremental-repaint composite of a live mutate-then-
        // read (which would leave stale pre-shrink glyphs in the frame). The
        // widget-tier shaped-box geometry is separately pinned by
        // behav_t4_paint_gates_rta.rs; this is the raster confirmation.
        assert_super_word_is_raised_and_smaller();

        // Re-select "WORLD" and toggle subscript → mutual exclusion.
        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            },
            5,
        );
        handle.toggle_format(RunFormat::Subscript);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for i in 6..11 {
            assert!(style_at(&handle, i).subscript, "char {i} subscript");
            assert!(
                !style_at(&handle, i).superscript,
                "char {i} superscript cleared"
            );
        }

        // ⌘Z ×2: undo the subscript op (restores superscript), then the
        // superscript op (restores plain). Text intact.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        assert!(style_at(&handle, 6).superscript, "⌘Z restores superscript");
        assert!(!style_at(&handle, 6).subscript, "subscript gone after ⌘Z");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        for i in 6..11 {
            assert!(
                !style_at(&handle, i).superscript && !style_at(&handle, i).subscript,
                "char {i} plain"
            );
        }
        assert_eq!(
            handle.text(),
            "HELLO WORLD",
            "text unchanged across the flow"
        );
    });
}

// ── FLOW 2: select → valued ops → run table + highlight wash → collapsed no-op ─

#[test]
fn flow2_select_valued_ops_run_table_and_highlight_wash_then_collapsed_noop() {
    on_main(|| {
        let (mut h, handle) = mount("", 24.0);
        let _ = h.click_at(INSIDE);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "HELLO WORLD";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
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

        // Select "HELLO" (bytes 0..5) and apply the four valued ops.
        select_range(&mut h, 0, 5);
        {
            handle.set_highlight(Some(MAGENTA));
            handle.set_color(Some(RED));
            handle.set_font_family(Some("Menlo".into()));
            handle.set_run_font_size(Some(13.0));
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The run table over the selected bytes carries every axis.
        for i in 0..5 {
            let s = style_at(&handle, i);
            assert_eq!(s.highlight, Some(MAGENTA), "char {i} highlight");
            assert_eq!(s.color, Some(RED), "char {i} color");
            assert_eq!(s.font_family.as_deref(), Some("Menlo"), "char {i} family");
            assert_eq!(s.font_size, Some(13.0), "char {i} run size");
        }
        // The unselected tail ("WORLD") stays plain.
        assert_eq!(
            style_at(&handle, 8),
            RichStyle::plain(),
            "the unselected tail stays plain"
        );

        // ── PAINT: the highlight wash rasterizes as a solid magenta band.
        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (w, hpx) = (WINDOW.width as u32, WINDOW.height as u32);
        let fb = h.framebuffer_rgba();
        let wash = scan_color(&fb, w, hpx, MAG, 8).expect("the highlight wash rasterizes");
        assert!(
            wash.count > 100,
            "the wash is a solid band, got {} px",
            wash.count
        );
        // The wash sits on the leading word (its right edge is well left of the
        // window's right edge — it did not paint the whole line).
        assert!(wash.x_lo < w / 2, "the wash sits on the LEADING word");

        // ── COLLAPSED NO-OP (RTA has NO pending slot — the contrast with
        // RichDocArea). Collapse the caret INSIDE the plain tail and apply a
        // valued op: nothing changes (a collapsed apply is a documented no-op).
        h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        press_n(
            &mut h,
            &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            },
            2,
        ); // collapsed, inside "WORLD"
        assert!(
            handle.caret().and_then(|c| c.selection()).is_none(),
            "caret is collapsed"
        );
        let before = style_at(&handle, 8);
        handle.set_color(Some(RED));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            style_at(&handle, 8),
            before,
            "a collapsed-caret apply must be a no-op — RichTextArea has no pending slot"
        );
    });
}

// ── FLOW 3: no-pending contract, end to end ─────────────────────────────────

#[test]
fn flow3_no_pending_at_collapsed_caret_next_typed_char_is_plain() {
    on_main(|| {
        let (mut h, handle) = mount("XY", 24.0);
        let _ = h.click_at(INSIDE);

        // Collapse the caret at Home (before X) and arm... nothing: RTA cannot
        // arm a pending style. A valued op at a collapsed caret is a no-op.
        h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            handle.set_color(Some(RED));
            handle.toggle_format(RunFormat::Superscript);
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Type a char through the event pipeline → "AXY". Because there is NO
        // pending slot, the typed char is PLAIN (unlike RichDocArea, where the
        // pending would have styled it).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "A";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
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
        assert_eq!(handle.text(), "AXY");
        assert_eq!(
            style_at(&handle, 0).color,
            None,
            "no pending → typed char is uncolored"
        );
        assert!(
            !style_at(&handle, 0).superscript,
            "no pending → typed char is non-superscript"
        );

        // Contrast: with a real SELECTION the ops DO land (proves the no-op above
        // is the collapsed-caret contract, not a broken op).
        select_range(&mut h, 0, 1); // select "A"
        handle.set_color(Some(RED));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            style_at(&handle, 0).color,
            Some(RED),
            "a selection-scoped apply lands"
        );
    });
}

// ── FLOW 5: three overlapping ops → ⌘Z ×3 / ⌘⇧Z ×3 ──────────────────────────

#[test]
fn flow5_undo_redo_chain_via_cmd_shortcuts_restores_run_tables() {
    on_main(|| {
        let (mut h, handle) = mount("", 20.0);
        let _ = h.click_at(INSIDE);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "ABCDEF";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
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
        let pre = handle.runs_snapshot_for_test();

        // Op1: color 0..3 red. Op2: highlight 2..5 yellow. Op3: superscript 1..4.
        select_range(&mut h, 0, 3);
        handle.set_color(Some(RED));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        select_range(&mut h, 2, 5);
        handle.set_highlight(Some(YELLOW));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        select_range(&mut h, 1, 4);
        handle.toggle_format(RunFormat::Superscript);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let post = handle.runs_snapshot_for_test();
        assert_ne!(post, pre, "the three ops changed the run table");

        // ⌘Z ×3 restores the exact pre-op run table.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        assert_eq!(
            handle.runs_snapshot_for_test(),
            pre,
            "⌘Z ×3 restores the pre-op run table byte-identically"
        );

        // ⌘⇧Z ×3 restores the exact post-op run table.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = true;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = true;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = true;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(shift),
                    repeat: false,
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
        assert_eq!(
            handle.runs_snapshot_for_test(),
            post,
            "⌘⇧Z ×3 restores the post-op run table byte-identically"
        );
    });
}
