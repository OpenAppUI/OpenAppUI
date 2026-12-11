//! ══════════════════════════════════════════════════════════════════════════
//! FT-2 (Phase 7.7 fix-tail, council correctness finding 2) — in-cell edit
//! STYLED-RUN FIDELITY. RED-first behavioral witness.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! THE BUG this pins: `RichDocArea::type_into_cell` / `backspace_in_cell`
//! rebuild the WHOLE cell as `StyledString::with_text(new_text,
//! RichStyle::plain())`. So the first keystroke into (or Backspace within) a
//! cell that was SEEDED WITH STYLED RUNS destroys ALL pre-existing styling —
//! a bold cell silently goes plain the instant it is edited.
//!
//! WHAT THE FIX MUST DO (root mechanism): edit WITHIN the existing
//! `StyledString` (via the §9.10 `StyledTextModel::replace_styled` seam),
//! preserving the pre-existing runs — only the NEWLY typed span carries the
//! plain style (the v1 in-cell typing convention).
//!
//! ── The contract this witness PINS ──────────────────────────────────────────
//!   (1) Typing into a bold-seeded cell KEEPS the seeded run bold; only the
//!       newly typed tail is plain.
//!   (2) Backspacing a bold+plain cell removes the last char and KEEPS the
//!       surviving bold prefix bold.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! Each arm seeds a cell with a REAL bold run, drives a REAL cell edit (the
//! `begin_cell_edit` path via a click), types/backspaces, and reads the REAL
//! stored `StyledParagraphCell` styling back:
//!   • type   → the seeded prefix's `style_at(0).bold` is `false` under the
//!     bug (whole cell rebuilt plain) → the `== true` assertion FAILS.
//!   • backspace → same: the surviving prefix goes plain → FAILS.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the `replace_styled` in-place edit (restoring the
//! `StyledString::with_text(.., plain())` whole-cell rebuild) re-REDs both
//! arms — the seeded run's style is destroyed on the first edit again.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, or invert these assertions. Green them ONLY by
//! landing the in-place styled edit in `rich_doc_area.rs`.
//!
//! macOS-gated: the drive needs the real text-layout + headless windowing stack
//! (the sibling `behav_gr5_ft1_cell_edit_key_containment.rs` gates identically).
//! ══════════════════════════════════════════════════════════════════════════

use openapp_widget::Styled as _;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{
    BytePos, DocCaret, RichDocModel, RichStyle, StyledParagraphCell, StyledTextModel,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// The table block index (`RichDocModel::new` seeds paragraph block 0,
/// `insert_table_block` splices the table at block 1 + a trailing paragraph).
const TABLE_BLOCK: usize = 1;

fn bold() -> RichStyle {
    RichStyle::plain().with_bold(true)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1, with cell
/// `(seed_row, seed_col)` pre-seeded with a fully-BOLD styled paragraph
/// carrying `seed_text` — the styling that must survive an in-cell edit.
fn model_with_bold_cell(
    rows: u32,
    cols: u32,
    seed_row: u32,
    seed_col: u32,
    seed_text: &str,
) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    assert!(m.set_table_cell(
        TABLE_BLOCK,
        CellAddr::new(seed_row, seed_col),
        StyledParagraphCell::with_text(seed_text, bold()),
    ));
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        WidgetApp::root(area)
    });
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
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// Read a table cell's stored styled-paragraph text back from the model.
fn cell_text(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> String {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .map(|c| c.flat_text())
        .unwrap_or_default()
}

/// The owned `RichStyle` covering byte `at` of the stored cell's styled text.
fn cell_style_at(
    model: &openapp_text::SharedRichDocModel,
    row: u32,
    col: u32,
    at: usize,
) -> RichStyle {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .and_then(|c| {
            c.paras
                .first()
                .map(|p| p.text.style_at(BytePos(at)).clone())
        })
        .unwrap_or_else(RichStyle::plain)
}

/// Typing into a bold-seeded cell preserves the seeded bold run and extends
/// it to the newly typed tail through the shared boundary-style contract.
#[test]
fn typing_into_bold_cell_preserves_seeded_run() {
    let model = model_with_bold_cell(3, 2, 1, 1, "X");
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 1, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "y";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert_eq!(
        cell_text(&model, 1, 1),
        "Xy",
        "typed text appended to the cell"
    );
    // The pre-existing bold run at byte 0 must survive the edit.
    assert!(
        cell_style_at(&model, 1, 1, 0).bold,
        "seeded bold run preserved after typing (bug rebuilds the cell plain)"
    );
    // The shared editing contract inherits the run at the insertion boundary.
    assert!(
        cell_style_at(&model, 1, 1, 1).bold,
        "newly typed span inherits the active bold run"
    );
}

/// Backspacing a bold-seeded cell removes the last char and keeps the
/// surviving prefix bold.
#[test]
fn backspacing_bold_cell_preserves_surviving_run() {
    let model = model_with_bold_cell(3, 2, 0, 0, "AB");
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Backspace;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert_eq!(
        cell_text(&model, 0, 0),
        "A",
        "Backspace removed the last char"
    );
    assert!(
        cell_style_at(&model, 0, 0, 0).bold,
        "surviving prefix stays bold after Backspace (bug rebuilds the cell plain)"
    );
}
