//! ═══════════════════════════════════════════════════════════════════════════
//! Card K5 — a table cell edit gets a REAL in-cell cursor.
//! ═══════════════════════════════════════════════════════════════════════════
//!
//! The framework mirror of the consumer acceptance bar
//! `fw_cell_edit_paints_a_caret_in_the_cell`
//! (`CoWriterOA/tests/editing_bugsweep_shipgate.rs`) plus the byte-offset
//! editing story it implies. At HEAD the RichDocArea cell edit is APPEND-ONLY
//! (`type_into_cell` writes the cell's LAST paragraph end, `CellAddr` is
//! `(row,col)` only) and paints NO in-cell caret (the only caret fills are the
//! DOCUMENT caret, which does not gate on `cell_edit_active()`), so every arm
//! below is RED for a genuine BEHAVIOR reason (an assertion, never a compile /
//! setup proxy — the file uses only APIs that exist at HEAD).
//!
//! The witnesses assert USER-VISIBLE behavior, not implementation echoes:
//!   • a click mid-text seeds the caret AT the click, so typing inserts there
//!     (append would produce a different string);
//!   • Left/Right step by GRAPHEME (a combining-mark arm proves cluster, not
//!     byte/codepoint, steps);
//!   • Home/End move within the cell;
//!   • Backspace/Delete honor the offset (delete the grapheme before/after the
//!     caret, not always the last char);
//!   • the in-cell caret PAINTS inside the live cell (real pixels), while the
//!     parked DOCUMENT caret is not published (suppressed) and is restored
//!     EXACTLY on commit — in BOTH the continuous and paged views. Since card
//!     w5-141b2 (ruling Q2) the published caret during a cell edit is the CELL
//!     caret (the IME anchor stands at it).
//!
//! Registry: docs/build/phase7.7 / GAPS G54.
//! ═══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel, RichStyle, StyledParagraphCell, TABLE_CELL_PADDING};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// `RichDocModel::new` seeds one paragraph (block 0); `insert_table_block`
/// splices the table after it (block 1) plus a trailing paragraph (block 2).
const TABLE_BLOCK: usize = 1;

// ── model + harness scaffolding (mirrors gr5_doctable_cell_edit.rs) ──────────

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// Seed cell `(row,col)` of the table with a single PLAIN paragraph `text`.
fn seed_cell(model: &openapp_text::SharedRichDocModel, row: u32, col: u32, text: &str) {
    assert!(model.borrow_mut().set_table_cell(
        TABLE_BLOCK,
        CellAddr::new(row, col),
        StyledParagraphCell::with_text(text, RichStyle::plain()),
    ));
}

fn mount(
    model: openapp_text::SharedRichDocModel,
    paged: bool,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let base = rich_doc_area_shared(model).font_size(16.0);
    let area = if paged { base.paged(true) } else { base };
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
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
    (h, handle, root)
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

fn cell_rect(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published")
}

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let r = cell_rect(h, root, row, col);
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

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

fn editing(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

/// Count "ink" (dark) logical pixels in a band — the caret is the only dark
/// mark over an EMPTY cell's background, so an ink delta there is the caret
/// (mirrors the acceptance test's `row_profile` ink measure).
fn band_ink(h: &mut HeadlessHarness<WidgetApp>, x0: f32, y0: f32, w: f32, hgt: f32) -> u32 {
    let mut ink = 0u32;
    let mut yy = y0;
    while yy < y0 + hgt {
        let mut xx = x0;
        while xx < x0 + w {
            let [r, g, b, _] = h.pixel_at_logical(xx, yy);
            if (r as u32 + g as u32 + b as u32) < 600 {
                ink += 1;
            }
            xx += 1.0;
        }
        yy += 1.0;
    }
    ink
}

// ════════════════════════════════════════════════════════════════════════════
// (a)+(b)+(d) — click-to-offset seeds the caret AT the click; typing inserts
// there, NOT at the cell end.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_click_seeds_offset_at_click_not_append() {
    let model = model_with_table(2, 2);
    seed_cell(&model, 0, 0, "BC");
    let (mut h, _handle, root) = mount(model.clone(), false);

    // Click at the cell's left TEXT edge → the caret seeds BEFORE "B" (offset
    // 0), not at the append end. The click lands at the padded text origin
    // (`cell.x + TABLE_CELL_PADDING`), which `cell_offset_at_point` clamps to
    // offset 0 for a point at-or-left-of the first glyph.
    //
    // G86: the table's LEFT outer border is now a resize grab strip — the
    // leftmost `EDGE_SLOP` (4px) of column 0's slot arms a `ColOuterLeading`
    // resize, exactly as every interior column border (and the top/right/bottom
    // borders) arms one, and a press there is claimed by the resize story
    // BEFORE cell entry. That strip sits in the cell's left border+padding
    // (text begins one `TABLE_CELL_PADDING` = 6px in), so it never overlaps a
    // glyph-adjacent caret target — a caret before the first glyph is placed by
    // clicking at the text edge, past the strip. The pre-G86 coordinate here
    // (`+ 2.0`) was inside that border strip — it was clicking on the table's
    // left border decoration, not "the cell's left text edge" as this test
    // intends — so it now correctly arms the resize. Clicking the actual text
    // edge (`+ TABLE_CELL_PADDING`, 2px past the strip) restores the intended
    // gesture and still seeds offset 0. The caret-at-the-very-start of the
    // first cell is thus reached by clicking the glyph edge, not the border
    // line — uniform with every other cell's near-border behaviour.
    let r = cell_rect(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = openapp_geo::space::Point::new(
            r.origin.x + TABLE_CELL_PADDING,
            r.origin.y + r.size.height / 2.0,
        );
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(editing(&h, root), Some(CellAddr::new(0, 0)), "TEXT mode");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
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
        cell_text(&model, 0, 0),
        "ABC",
        "typing inserts AT the clicked offset (0); an append-only cell edit \
         would produce \"BCA\""
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (c) — Left/Right step by GRAPHEME CLUSTER (a combining-mark arm proves it is
// not a byte / codepoint step).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_arrows_step_by_grapheme_including_combining_mark() {
    // "e" + COMBINING ACUTE (U+0301) is ONE grapheme spanning THREE bytes,
    // then "b". A grapheme-correct Left from the end lands before "b" then
    // before the whole é-cluster; a byte/codepoint step would stall mid-cluster.
    let seed = "e\u{0301}b";
    let model = model_with_table(2, 2);
    seed_cell(&model, 1, 1, seed);
    let (mut h, _handle, root) = mount(model.clone(), false);

    let __c = cell_center(&h, root, 1, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = __c;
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // seed at the append end
    assert_eq!(editing(&h, root), Some(CellAddr::new(1, 1)), "TEXT mode");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowLeft;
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
    }; // → before "b"
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowLeft;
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
    }; // → before the é-cluster (skips 3 bytes as ONE)
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Z";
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
        "Ze\u{0301}b",
        "two grapheme-Lefts from the end land before the combining cluster; a \
         codepoint step would have split it (\"eZ\u{0301}b\")"
    );

    // And a Right steps back over the cluster as one unit.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowRight;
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
    }; // over the é-cluster
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Q";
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
        "Ze\u{0301}Qb",
        "Right steps over the whole grapheme cluster, landing before \"b\""
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (c) — Home / End move within the cell.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_home_end_move_within_cell() {
    let model = model_with_table(2, 2);
    seed_cell(&model, 0, 1, "mid");
    let (mut h, _handle, root) = mount(model.clone(), false);

    let __c = cell_center(&h, root, 0, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = __c;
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Home;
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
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
    }; // → "Amid"
    assert_eq!(
        cell_text(&model, 0, 1),
        "Amid",
        "Home moved to the cell start"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::End;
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Z";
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
    }; // → "AmidZ"
    assert_eq!(
        cell_text(&model, 0, 1),
        "AmidZ",
        "End moved to the cell end"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (d) — Backspace / Delete honor the offset.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_backspace_and_delete_honor_the_offset() {
    // Backspace: caret between B and C deletes B (not the last char).
    let model = model_with_table(2, 2);
    seed_cell(&model, 0, 0, "ABC");
    let (mut h, _handle, root) = mount(model.clone(), false);
    let __c = cell_center(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = __c;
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }; // seed at end (after C)
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowLeft;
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
    }; // → between B and C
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
    }; // deletes B
    assert_eq!(
        cell_text(&model, 0, 0),
        "AC",
        "Backspace deleted the grapheme BEFORE the caret (B), not the last char"
    );

    // Delete (forward): the caret is now between A and C (Backspace left it
    // where B was), so Delete removes the grapheme AFTER it (C).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Delete;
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
        "Delete removed the grapheme AFTER the caret (C)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (e)+(f) — the in-cell caret PAINTS inside the live cell; the parked DOCUMENT
// caret is SUPPRESSED while the cell edit is live and RESTORED EXACTLY on
// commit. Continuous presentation.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn incell_caret_paints_and_doc_caret_suppressed_continuous() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone(), false);

    // Land the DOCUMENT caret in the leading paragraph (block 0), then paint.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = openapp_geo::space::Point::new(20.0, 24.0);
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let parked = with_area(&h, root, |a| a.probe().doc_caret());
    let parked_rect = with_area(&h, root, |a| a.probe().caret_local_rect());
    assert!(
        parked_rect.is_some(),
        "the document caret publishes a rect before the cell edit begins"
    );

    // Enter the cell — a live in-cell edit.
    let r = cell_rect(&h, root, 0, 0);
    let ink_before = band_ink(&mut h, r.origin.x + 4.0, r.origin.y + 3.0, 6.0, 14.0);
    let __c = cell_center(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = __c;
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(editing(&h, root), Some(CellAddr::new(0, 0)), "TEXT mode");
    let ink_after = band_ink(&mut h, r.origin.x + 4.0, r.origin.y + 3.0, 6.0, 14.0);

    assert!(
        ink_after > ink_before,
        "an in-cell caret paints INSIDE the empty cell's first-column band \
         (ink {ink_before} → {ink_after})"
    );
    let published = with_area(&h, root, |a| a.probe().caret_local_rect());
    assert!(
        published.is_some_and(|c| {
            let (cx, cy) = (c.origin.x, c.origin.y + c.size.height / 2.0);
            cx >= r.origin.x
                && cx <= r.origin.x + r.size.width
                && cy >= r.origin.y
                && cy <= r.origin.y + r.size.height
        }) && published != parked_rect,
        "the parked DOCUMENT caret is SUPPRESSED while a cell edit is live: the \
         published caret is the cell caret, inside the cell {r:?} (got {published:?}, \
         the parked document caret {parked_rect:?})"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        parked,
        "the parked document caret POSITION is preserved (only its paint is \
         suppressed)"
    );

    // Commit — the document caret is restored EXACTLY.
    assert!(handle.commit_cell_edit(), "a live edit was ended");
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        with_area(&h, root, |a| a.probe().caret_local_rect()).is_some(),
        "the document caret paints again after commit (restore-on-commit)"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        parked,
        "commit restores the parked document caret EXACTLY"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (e) — the in-cell caret PAINTS in the PAGED presentation too, with the
// document caret suppressed.
// ════════════════════════════════════════════════════════════════════════════

/// A compact page so the leading paragraph + a small table fit on page 1
/// (mirrors the paged FT-9 shipgate fixture).
fn compact_setup() -> openapp_text::PageSetup {
    (openapp_text::PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

/// The window-space top-left of table cell (0,0) in PAGED mode: col 0 / row 0
/// sit at the table's paged fragment paint origin, so the fragment origin IS the
/// cell's top-left (the shipgate `paged_cell00` convention).
fn paged_cell00_origin(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    with_area(h, root, |a| {
        a.probe_paged_block_fragments(TABLE_BLOCK)
            .first()
            .map(|f| f.paint_origin)
    })
    .expect("the table has a paged fragment")
}

#[test]
fn incell_caret_paints_in_paged_presentation() {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()), "page setup accepted");
    m.insert_table_block(DocCaret::start(), 2, 2);
    let model = openapp_text::SharedRichDocModel::new(m);
    let (mut h, _handle, root) = mount(model.clone(), true);
    assert!(
        with_area(&h, root, |a| a.presentation_is_paged_for_test()),
        "mounted paged"
    );

    let origin = paged_cell00_origin(&h, root);
    let size = cell_rect(&h, root, 0, 0).size; // presentation-independent size
    let parked_rect = with_area(&h, root, |a| a.probe().caret_local_rect());
    let ink_before = band_ink(&mut h, origin.x + 4.0, origin.y + 3.0, 6.0, 14.0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = openapp_geo::space::Point::new(
            origin.x + size.width * 0.4,
            origin.y + size.height * 0.4,
        );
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        editing(&h, root),
        Some(CellAddr::new(0, 0)),
        "TEXT mode (paged)"
    );
    let ink_after = band_ink(&mut h, origin.x + 4.0, origin.y + 3.0, 6.0, 14.0);

    assert!(
        ink_after > ink_before,
        "the paged view paints the in-cell caret INSIDE the cell \
         (ink {ink_before} → {ink_after})"
    );
    let published = with_area(&h, root, |a| a.probe().caret_local_rect());
    assert!(
        published.is_some() && published != parked_rect,
        "the document caret is suppressed during a paged cell edit: the published \
         caret is the cell caret (got {published:?}, the parked document caret {parked_rect:?})"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// FRAMEDUMP (visual evidence): edit a MID-CELL position; the raster shows
// exactly one caret, INSIDE the cell, at the clicked position.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn framedump_incell_caret_mid_cell() {
    let model = model_with_table(2, 2);
    // A seeded cell whose text is wide enough to place a caret clearly mid-text.
    seed_cell(&model, 0, 0, "Hello world");
    let (mut h, _handle, root) = mount(model.clone(), false);

    // Click a short way into the cell's text (~after "Hello") → a MID-text
    // caret, well inside the glyph run rather than clamped to the end.
    let r = cell_rect(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 =
            openapp_geo::space::Point::new(r.origin.x + 34.0, r.origin.y + r.size.height / 2.0);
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(editing(&h, root), Some(CellAddr::new(0, 0)), "TEXT mode");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let dir = openapp_platform::headless::dump_dir("behav_k5_incell_caret");
    std::fs::create_dir_all(&dir).ok();
    let png = dir.join("k5_incell_caret_mid_cell/frame.png");
    openapp_widgets_testkit::dump(&mut h, "behav_k5_incell_caret/k5_incell_caret_mid_cell")
        .expect("scenario dump");
    assert!(
        std::fs::metadata(&png)
            .map(|m| m.len() > 0)
            .unwrap_or(false),
        "framedump PNG must be written and non-empty"
    );
}
