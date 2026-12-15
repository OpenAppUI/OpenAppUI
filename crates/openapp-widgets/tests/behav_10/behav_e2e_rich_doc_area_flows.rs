//! **Card E2E — event-driven end-to-end flows for `RichDocArea`.**
//!
//! Unlike the T2/T3/T4 witnesses (which reach the model/handle ops directly),
//! these drive the REAL widget pipeline: a `RichDocArea` mounted in a
//! `HeadlessHarness`, selection + caret motion synthesized through dispatched
//! `UiEvent`s (Shift+Arrow, mouse drag, Home/End), text typed through the
//! `TextInput` path, and clipboard/undo driven through the ⌘C/⌘V/⌘Z shortcut
//! keys the widget itself wires. The observables are the toolbar read-back
//! (`caret_format()`), the stored run styles read straight off the model
//! (band-aid-immune — independent of the read-back under test), and the RASTER
//! framebuffer (real Skia) where the flow has a visual consequence.
//!
//! Each flow is one isolated test:
//!  1. type → Shift+Arrow select a word → toggle Superscript (raised+smaller in
//!     the frame) → toggle Subscript (mutual exclusion) → undo ×2 back to plain.
//!  2. mouse-DRAG select → valued ops (highlight/color/family/run-size) → uniform
//!     read-back → collapse the caret inside the range → left-neighbor read-back.
//!  3. pending style armed at a collapsed caret → type TWO chars through the
//!     event pipeline → both carry it, pre-existing neighbors do not → move → plain.
//!  4. style a span → Shift-select it → ⌘C → move caret → ⌘V: the pasted run
//!     carries EVERY axis (PartialEq) → ⌘Z restores.
//!  5. three overlapping-range ops → undo ×3 to the exact pre-op run table →
//!     redo ×3 to the post-op table.
//!  6. mixed selection: a uniform axis reads its value, a half-set axis reads
//!     `Mixed`.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent};
use openapp_text::{BytePos, RichDocModel, RichStyle, RunFormat, StyledTextModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// rich_doc_area::PAD (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

const RED: Color = Color::from_rgba_u32(0xFF_FF_00_00);
const YELLOW: Color = Color::from_rgba_u32(0xFF_FF_FF_00);
/// Opaque magenta highlight wash — a color no glyph ink or theme surface uses,
/// so its presence in the frame is unambiguous.
const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);
const MAG: [u8; 4] = [0xFF, 0x00, 0xFF, 0xFF];

fn model_of(text: &str) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Mount `model` at `font_size` and return the harness plus a handle sharing its
/// state. The handle is grabbed BEFORE the builder moves into the app closure.
fn mount_sized(
    model: openapp_text::SharedRichDocModel,
    font_size: f32,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle) {
    let area = rich_doc_area_shared(model).font_size(font_size);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    // Focus the widget (keyboard/text events route only to the focused widget);
    // the click also lands the caret in the leading paragraph.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}

fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle) {
    mount_sized(model, 16.0)
}

/// Repeat a dispatched key event `n` times (with a tick between).
fn press_n(h: &mut HeadlessHarness<WidgetApp>, ev: &UiEvent, n: usize) {
    for _ in 0..n {
        {
            let _ = h.dispatch_event(ev);
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Select the block-0 byte range `start..end` purely through dispatched
/// keyboard events: Home, ArrowRight×start (collapse the caret to `start`),
/// then Shift+ArrowRight×(end-start) (extend to `end`). ASCII single-paragraph,
/// so one grapheme == one byte.
fn select_range(h: &mut HeadlessHarness<WidgetApp>, start: usize, end: usize) {
    assert!(start <= end);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    press_n(
        h,
        &{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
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

/// The stored run style of the char at byte `i` in block 0 — read straight off
/// the model, independent of the read-back under test.
fn style_at(model: &openapp_text::SharedRichDocModel, i: usize) -> RichStyle {
    model
        .borrow()
        .paragraph(0)
        .text()
        .style_at(BytePos(i))
        .clone()
}

fn para_text(model: &openapp_text::SharedRichDocModel) -> String {
    model.borrow().paragraph(0).text().as_str().to_string()
}

/// The whole block-0 run table as `(byte, style)` pairs — the pre/post snapshot
/// undo/redo must restore byte-identically.
fn run_table(model: &openapp_text::SharedRichDocModel, len: usize) -> Vec<RichStyle> {
    (0..len).map(|i| style_at(model, i)).collect()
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

/// Bbox+count of pixels matching `target` within `tol`.
fn scan_color(rgba: &[u8], w: u32, h: u32, target: [u8; 4], tol: u8) -> Option<Bbox> {
    scan(rgba, w, h, 0, w, |p| close(p, target, tol))
}
/// Bbox+count of pixels DIFFERING from `bg` by more than `tol`, restricted to
/// the physical x-band `[x0, x1)` — the painted ink in that band.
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

fn bg_of(rgba: &[u8], w: u32) -> [u8; 4] {
    px(rgba, w, 1, 1)
}

// ── FLOW 1: type → Shift+Arrow select → toggle Superscript/Subscript ─────────

#[test]
fn flow1_select_word_toggle_script_paints_raised_smaller_then_undo() {
    // A large font so the superscript raise + shrink resolves clearly in the
    // raster. Seed "HELLO WORLD" — "HELLO" (left) is the plain neighbor, "WORLD"
    // (right) becomes superscript.
    let model = model_of("HELLO WORLD");
    let (mut h, handle) = mount_sized(model.clone(), 44.0);

    // Select "WORLD" (bytes 6..11) via End then Shift+ArrowLeft×5 — pure events.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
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
    assert_eq!(
        handle.selected_text().map(|t| t.to_string()).as_deref(),
        Some("WORLD"),
        "Shift+ArrowLeft×5 from End must select the trailing word"
    );

    // Toggle Superscript over the selection.
    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 6..11 {
        assert!(style_at(&model, i).superscript, "char {i} superscript");
        assert!(!style_at(&model, i).subscript, "char {i} not subscript");
    }
    let fmt = handle.caret_format();
    assert!(fmt.superscript.is_on(), "read-back: superscript on");
    assert!(!fmt.subscript.is_on(), "read-back: subscript off");

    // ── PAINT: the superscript right cluster inks RAISED + SMALLER vs the plain
    // left cluster. Collapse the caret FIRST (Home) so no selection wash pollutes
    // the ink scan, then split the frame at the horizontal midpoint of the total
    // glyph ink. "HELLO" (left) is plain; "WORLD" (right) is superscript.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (w, hpx) = (WIN.width as u32, WIN.height as u32);
    let fb = h.framebuffer_rgba();
    let bg = bg_of(&fb, w);
    let whole = scan_ink_band(&fb, w, hpx, bg, 40, 0, w).expect("the paragraph inks");
    let mid = (whole.x_lo + whole.x_hi) / 2;
    let left =
        scan_ink_band(&fb, w, hpx, bg, 40, whole.x_lo, mid).expect("left (plain) cluster inks");
    let right = scan_ink_band(&fb, w, hpx, bg, 40, mid, whole.x_hi + 1)
        .expect("right (super) cluster inks");
    // RAISED: the superscript cluster's BOTTOM sits well above the plain
    // baseline (its bottom pixel is higher on the page → smaller y).
    assert!(
        right.y_hi + 4 < left.y_hi,
        "superscript cluster must ink RAISED — its bottom y={} should be well \
         above the plain neighbor's bottom y={}",
        right.y_hi,
        left.y_hi
    );
    // SMALLER: the superscript glyphs are ~0.65× the plain ones → shorter ink.
    assert!(
        right.height() < left.height(),
        "superscript cluster must ink SMALLER (height {} < plain height {})",
        right.height(),
        left.height()
    );

    // Re-select "WORLD" for the subscript exclusivity step.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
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
    assert_eq!(
        handle.selected_text().map(|t| t.to_string()).as_deref(),
        Some("WORLD"),
        "re-selected the word"
    );

    // Toggle Subscript over the same (still-live) selection: mutual exclusion —
    // subscript ON, superscript CLEARED, in ONE undo step.
    handle.toggle_format(RunFormat::Subscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 6..11 {
        assert!(style_at(&model, i).subscript, "char {i} subscript");
        assert!(
            !style_at(&model, i).superscript,
            "char {i} superscript cleared"
        );
    }
    let fmt = handle.caret_format();
    assert!(fmt.subscript.is_on(), "read-back: subscript on");
    assert!(!fmt.superscript.is_on(), "read-back: superscript cleared");

    // Undo ×2: peel the subscript op (restoring superscript) then the
    // superscript op (restoring plain). Text intact throughout.
    assert!(handle.undo(), "undo the subscript op");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(style_at(&model, 6).superscript, "undo restores superscript");
    assert!(!style_at(&model, 6).subscript, "subscript gone after undo");
    assert!(handle.undo(), "undo the superscript op");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 6..11 {
        assert!(
            !style_at(&model, i).superscript && !style_at(&model, i).subscript,
            "char {i} plain"
        );
    }
    assert_eq!(
        para_text(&model),
        "HELLO WORLD",
        "text unchanged across the whole flow"
    );
}

// ── FLOW 2: mouse-DRAG select → valued ops → uniform + collapsed read-back ───

#[test]
fn flow2_mouse_drag_select_valued_ops_uniform_then_collapsed_readback() {
    let model = model_of("HELLO WORLD");
    let (mut h, handle) = mount(model.clone());

    // Drag-select from the content's left inset rightward: MouseDown at the
    // start, a MouseMove (button held) well to the right, MouseUp. The drag
    // starts at byte 0, so byte 0 is guaranteed inside the resulting selection.
    let y = PAD + 8.0;
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(PAD + 0.5, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(PAD + 70.0, y),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(PAD + 70.0, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let selected = handle
        .selected_text()
        .expect("the mouse drag formed a selection")
        .to_string();
    assert!(!selected.is_empty(), "drag selection is non-empty");
    assert!(
        "HELLO WORLD".starts_with(&selected),
        "the drag started at byte 0, so the selection is a leading prefix (got {selected:?})"
    );

    // Apply the four valued run ops over the live drag selection.
    handle.set_highlight(Some(YELLOW));
    handle.set_color(Some(RED));
    handle.set_font_family(Some("Menlo".into()));
    handle.set_run_font_size(Some(11.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Uniform read-back over the still-live selection reflects every op.
    let fmt = handle.caret_format();
    assert_eq!(fmt.highlight, Some(YELLOW), "uniform highlight read-back");
    assert_eq!(fmt.color, Some(RED), "uniform color read-back");
    assert_eq!(
        fmt.font_family.as_deref(),
        Some("Menlo"),
        "uniform family read-back"
    );
    assert_eq!(fmt.run_font_size, Some(11.0), "uniform run-size read-back");

    // Byte 0 (definitely inside the drag) carries all four in the model.
    let s0 = style_at(&model, 0);
    assert_eq!(s0.highlight, Some(YELLOW));
    assert_eq!(s0.color, Some(RED));
    assert_eq!(s0.font_family.as_deref(), Some("Menlo"));
    assert_eq!(s0.font_size, Some(11.0));

    // Collapse the caret INSIDE the styled range (Home, then ArrowRight×2 → the
    // caret sits after byte 1, whose left neighbor is a styled char). The
    // collapsed read-back follows the left-neighbor convention → still styled.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    press_n(
        &mut h,
        &{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        },
        2,
    );
    assert_eq!(handle.selected_text(), None, "the caret is collapsed");
    let fmt = handle.caret_format();
    assert_eq!(
        fmt.color,
        Some(RED),
        "collapsed read-back inherits the left neighbor's color"
    );
    assert_eq!(
        fmt.highlight,
        Some(YELLOW),
        "collapsed read-back inherits the left neighbor's highlight"
    );
}

// ── FLOW 3: pending style at a collapsed caret → type TWO chars ──────────────

#[test]
fn flow3_pending_style_at_caret_styles_typed_chars_not_neighbors() {
    // Seed "XY" (pre-existing, unstyled neighbors). Caret to Home (before X).
    let model = model_of("XY");
    let (mut h, handle) = mount(model.clone());
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Arm pending color+superscript at the collapsed caret (no selection).
    handle.set_color(Some(RED));
    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_eq!(fmt.color, Some(RED), "pending color reflects before typing");
    assert!(
        fmt.superscript.is_on(),
        "pending superscript reflects before typing"
    );

    // Type TWO chars through the event pipeline → "ABXY". Both carry red+super
    // (A from the pending patch, B by continuing A's boundary style).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
            );
            h.tick()
        };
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
        let __w606_input_1 = "B";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(para_text(&model), "ABXY");
    for i in 0..2 {
        assert_eq!(
            style_at(&model, i).color,
            Some(RED),
            "typed char {i} is red"
        );
        assert!(
            style_at(&model, i).superscript,
            "typed char {i} is superscript"
        );
    }
    // The pre-existing neighbors X (byte 2) and Y (byte 3) stay plain.
    for i in 2..4 {
        assert_eq!(
            style_at(&model, i).color,
            None,
            "neighbor {i} stays uncolored"
        );
        assert!(
            !style_at(&model, i).superscript,
            "neighbor {i} stays non-superscript"
        );
    }

    // Move the caret to the END (left neighbor Y is plain) and type: plain.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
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
        let __w606_input_1 = "C";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(para_text(&model), "ABXYC");
    let c = para_text(&model).find('C').unwrap();
    assert_eq!(
        style_at(&model, c).color,
        None,
        "text typed elsewhere is plain"
    );
    assert!(
        !style_at(&model, c).superscript,
        "text typed elsewhere is non-superscript"
    );
}

// ── FLOW 4: styled span → ⌘C → move → ⌘V → ⌘Z, through the shortcut keys ─────

#[test]
fn flow4_copy_paste_via_cmd_shortcuts_round_trips_every_axis_and_undo_restores() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear clipboard");

        // One paragraph "STYLED tail"; style the leading "STYLED" run via the
        // handle ops over a Shift-selected span.
        let model = model_of("STYLED tail");
        let (mut h, handle) = mount(model.clone());

        select_range(&mut h, 0, 6); // select "STYLED"
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("STYLED")
        );
        handle.set_color(Some(RED));
        handle.set_highlight(Some(YELLOW));
        handle.set_font_family(Some("Menlo".into()));
        handle.set_run_font_size(Some(22.0));
        handle.set_link(Some("https://example.test/x".into()));
        handle.toggle_format(RunFormat::Superscript);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let original = style_at(&model, 0);
        assert!(original.color.is_some() && original.superscript && original.link.is_some());

        // Re-select "STYLED" and COPY through the ⌘C key (the shortcut the widget
        // wires) — not handle.copy().
        select_range(&mut h, 0, 6);
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("STYLED")
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "c";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: primary().with_shift(shift),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Move the caret to the paragraph END and PASTE through ⌘V.
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::End;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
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
            let __w606_input_1 = "v";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: primary().with_shift(shift),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            para_text(&model),
            "STYLED tailSTYLED",
            "⌘V pasted the styled run at the paragraph end"
        );

        // The pasted run (bytes 11..17) carries EVERY axis verbatim.
        let pasted = style_at(&model, 11);
        assert_eq!(
            pasted, original,
            "pasted run PartialEq the copied run (all axes)"
        );
        assert_eq!(pasted.color, original.color, "color survived");
        assert_eq!(pasted.highlight, original.highlight, "highlight survived");
        assert_eq!(
            pasted.superscript, original.superscript,
            "superscript survived"
        );
        assert_eq!(pasted.font_family, original.font_family, "family survived");
        assert_eq!(pasted.font_size, original.font_size, "run size survived");
        assert_eq!(pasted.link, original.link, "link survived");

        // ⌘Z undoes the paste (one step) back to "STYLED tail".
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = false;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let shift: bool = __w606_input_2;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: primary().with_shift(shift),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            para_text(&model),
            "STYLED tail",
            "⌘Z restores the pre-paste text"
        );
    });
}

// ── FLOW 5: three overlapping-range ops → undo ×3 / redo ×3 ──────────────────

#[test]
fn flow5_undo_redo_chain_restores_exact_run_tables() {
    let model = model_of("ABCDEF");
    let (mut h, handle) = mount(model.clone());
    let pre = run_table(&model, 6);

    // Op1: color 0..3 red. Op2: highlight 2..5 yellow (overlaps op1). Op3:
    // superscript 1..4 (overlaps both).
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
    let post = run_table(&model, 6);
    assert_ne!(post, pre, "the three ops changed the run table");

    // Undo ×3 restores the exact pre-op run table.
    for _ in 0..3 {
        assert!(handle.undo(), "an op is on the undo stack");
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    assert_eq!(
        run_table(&model, 6),
        pre,
        "undo ×3 restores the pre-op run table byte-identically"
    );

    // Redo ×3 restores the exact post-op run table.
    for _ in 0..3 {
        assert!(handle.redo(), "an op is on the redo stack");
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    assert_eq!(
        run_table(&model, 6),
        post,
        "redo ×3 restores the post-op run table byte-identically"
    );
}

// ── FLOW 6: mixed-selection tri-state read-back ──────────────────────────────

#[test]
fn flow6_mixed_selection_reads_uniform_value_and_mixed_flag() {
    let model = model_of("ABCD");
    let (mut h, handle) = mount(model.clone());

    // Color ALL of "ABCD" red (a UNIFORM valued axis), then superscript only the
    // first HALF (0..2) — a HALF-SET flag axis.
    select_range(&mut h, 0, 4);
    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    select_range(&mut h, 0, 2);
    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Read the format over the WHOLE selection.
    select_range(&mut h, 0, 4);
    let fmt = handle.caret_format();
    // The uniformly-set color reads its value.
    assert_eq!(
        fmt.color,
        Some(RED),
        "a uniform valued axis reads its value across the selection"
    );
    // The half-set superscript reads Mixed (not On, not Off).
    assert!(
        fmt.superscript.is_mixed(),
        "a half-set flag axis reads Mixed"
    );
    assert!(
        !fmt.superscript.is_on(),
        "Mixed is not On (the toolbar renders indeterminate)"
    );
    // An untouched axis is uniformly Off.
    assert!(
        !fmt.bold.is_on() && !fmt.bold.is_mixed(),
        "an untouched axis is uniformly Off"
    );
    // A never-set valued axis is None across the mix.
    assert_eq!(fmt.highlight, None, "a never-set valued axis reads None");

    // Sanity: the model really is half-superscript.
    assert!(
        style_at(&model, 0).superscript && !style_at(&model, 3).superscript,
        "half the run is superscript"
    );
}

// ── highlight paints behind exactly the drag-selected run (visual close-out) ──

#[test]
fn flow2b_highlight_from_events_paints_a_following_wash() {
    // Complements flow 2: prove the highlight applied over an EVENT-formed
    // selection actually rasterizes as a wash that FOLLOWS the styled run
    // (left-run wash left of right-run wash), driving the full paint pipeline.
    let render = |sel: (usize, usize)| -> (Vec<u8>, u32, u32) {
        let model = model_of("HELLO WORLD FRIEND");
        let (mut h, handle) = mount_sized(model, 24.0);
        select_range(&mut h, sel.0, sel.1);
        handle.set_highlight(Some(MAGENTA));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        (h.framebuffer_rgba(), WIN.width as u32, WIN.height as u32)
    };
    let (left, w, hpx) = render((0, 5)); // "HELLO"
    let (right, _, _) = render((12, 18)); // "FRIEND"

    let lb = scan_color(&left, w, hpx, MAG, 8).expect("left-run wash rasterizes");
    let rb = scan_color(&right, w, hpx, MAG, 8).expect("right-run wash rasterizes");
    assert!(
        lb.count > 100 && rb.count > 100,
        "each wash is a solid band"
    );
    let l_cx = (lb.x_lo + lb.x_hi) / 2;
    let r_cx = (rb.x_lo + rb.x_hi) / 2;
    assert!(
        l_cx < r_cx,
        "left-run wash ({l_cx}) is left of right-run wash ({r_cx})"
    );
    assert!(
        rb.x_lo > lb.x_hi,
        "the two washes do not overlap (wash follows its run)"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
