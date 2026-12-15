//! ══════════════════════════════════════════════════════════════════════════
//! SheetView IN-CELL EDITING (GR6 `V02-B2R`) — behavioral witness.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Pins the GENUINE card contract: the in-cell editor is a REAL, mounted
//! [`TextField`] (the shipped widget), NOT a hand-painted buffer. This witness
//! drives the real path — the Excel typing-starts-edit / Enter-F2 begin grammar,
//! the commit/cancel lifecycle routed EXCLUSIVELY through the ONE GR3
//! [`GridEditController`](openapp_grid::GridEditController) (`commit_edit` with
//! the model as the `CellWriter` — commit-before-navigate), TYPED RE-INFERENCE at
//! commit, the editor mounted via the `V02-B1` runtime arena seam
//! (`reconcile_grid_editors`) + the `V02-B2R` grid-editor overlay pass,
//! containment (arrows move the TextField's own caret, not the grid cursor), the
//! V02-C outside-pointer commit grammar (an outside click / a scroll commits the
//! live edit, then the action proceeds), and the committed-value + active-outline
//! paint suppression under a live edit.
//!
//! **Real-editor observables (V02-B2R).** The mounted editor is a
//! `GridCellEditor` HOST whose child is a genuine `TextField`. The witness reads
//! REAL state off the arena:
//!   * `grid_editor_mount_count` / `grid_editor_id_for_host` (the seam's mount);
//!   * the CHILD `TextField` is the focus target (focus is a descendant of the
//!     editor host — the real field receives focus), read by walking
//!     `Widget::children` off the editor host and comparing `focused()`;
//!   * the child field's `type_name() == "TextField"` — it is the SHIPPED widget,
//!     not a fork;
//!   * `SheetView::edit_buffer_peek_for_test()` — the shared buffer the child
//!     field writes back to (proving the real field received + processed input);
//!   * the committed cell content off the SheetView's model.
//!
//! **Band-aid immunity / AP#18.** Reverting the production wiring (the begin
//! arms, `as_grid_edit_control`, the host's commit/cancel grammar, the paint
//! suppression, the runtime mount seam or overlay pass) drops each assertion to
//! its pre-seam value: no editor ever mounts, no cell is ever written, the cursor
//! never advances on commit, the real field never receives focus/text — RED for
//! the right reason.

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// Install the framework text-model registry factory the mounted `TextField`
/// needs (the production `WidgetApp` calls this at init; a raw-`Runtime` witness
/// harness must too). Idempotent.
fn install_text_registry() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

// ── Geometry constants — MUST mirror sheet_view.rs. ─────────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;
const CELL_FONT_SIZE: f32 = 13.0;

const WINDOW: Size = Size {
    width: 500.0,
    height: 300.0,
};

// ── Event constructors. ─────────────────────────────────────────────────────

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

/// Pointer position at the centre of body cell `(row, col)` at scroll origin.
fn cell_center(row: usize, col: usize) -> (f32, f32) {
    (
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W * 0.5,
        COL_HEADER_H + row as f32 * cell_h() + cell_h() * 0.5,
    )
}

// ── Full-runtime fixture: a Runtime with a SheetView root, focused + ticked. ─
struct Rt {
    runtime: Runtime,
    host: WidgetId,
}

impl Rt {
    /// Mount `model` in a SheetView root, focus it, and tick once so the tree +
    /// paint bounds are established.
    fn mount(model: SparseGridModel<CellContent>) -> Self {
        // The mounted in-cell editor is a REAL `TextField` — install the
        // text-model registry factory the production `WidgetApp` installs.
        install_text_registry();
        let window = WindowId::from_raw(NonZeroU64::new(0xB2).unwrap());
        let mut runtime = Runtime::new(window);
        let (host, handle) = runtime.insert_dyn_scoped(Box::new(SheetView::new(model)));
        runtime.set_root(host);
        runtime.focus_mut().focus(handle);
        let mut p = MockPainter::default();
        runtime.tick(&[], WINDOW, &mut p);
        Rt { runtime, host }
    }

    fn tick(&mut self, events: &[UiEvent]) {
        let mut p = MockPainter::default();
        self.runtime.tick(events, WINDOW, &mut p);
    }

    /// Tick through a recording [`MockPainter`] so the frame's paragraph draws
    /// (including the grid-editor OVERLAY pass painting the mounted `TextField`)
    /// are captured — the geometry oracle for "the real field painted its text".
    fn tick_into_mock(&mut self, events: &[UiEvent]) -> common::MockPainter {
        let mut m = common::MockPainter::new();
        self.runtime.tick(events, WINDOW, &mut m);
        m
    }

    fn mount_count(&self) -> usize {
        self.runtime.grid_editor_mount_count()
    }

    fn focused_is_host(&self) -> bool {
        self.runtime.focus().focused().map(|h| h.id()) == Some(self.host)
    }

    /// The arena id of the mounted editor host's child (the REAL `TextField`), or
    /// `None` when no editor is mounted. Walks `Widget::children` off the editor
    /// host — the same door the runtime overlay pass descends through.
    fn real_field_id(&self) -> Option<WidgetId> {
        let editor = self.runtime.grid_editor_id_for_host(self.host)?;
        let arena = self.runtime.arena();
        let w = arena.get(editor)?;
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        kids.first().copied()
    }

    /// True iff the mounted editor's child `TextField` is the runtime focus
    /// target — the real field (a descendant of the editor host) received focus.
    fn real_field_focused(&self) -> bool {
        match self.real_field_id() {
            Some(field) => self.runtime.focus().focused().map(|h| h.id()) == Some(field),
            None => false,
        }
    }

    /// The `type_name()` of the mounted editor host's child — asserted to be the
    /// SHIPPED `"TextField"`, so a fork cannot pass.
    fn real_field_type_name(&self) -> Option<&'static str> {
        let field = self.real_field_id()?;
        let arena = self.runtime.arena();
        arena.get(field).map(|w| w.type_name())
    }

    /// The live edit buffer the mounted `TextField` writes back to (the text the
    /// real field currently holds).
    fn buffer(&self) -> String {
        self.with_sheet(|s| s.edit_buffer_peek_for_test())
    }

    /// Read the committed cell content out of the (downcast) SheetView's model.
    fn cell(&self, row: u32, col: u32) -> Option<CellContent> {
        self.with_sheet(|s| s.model().cell(CellAddr::new(row, col)))
    }

    /// The grid selection's active cell as `(row, col)`.
    fn active(&self) -> (usize, usize) {
        self.with_sheet(|s| {
            let a = s.selection_signal().get().active();
            (a.row as usize, a.col as usize)
        })
    }

    fn editing(&self) -> Option<CellAddr> {
        self.with_sheet(|s| s.editing_cell_signal().peek())
    }

    /// The live scroll offset (a test asserts a scroll moved the viewport).
    fn offset(&self) -> openapp_geo::space::Point<openapp_geo::space::Content> {
        self.with_sheet(|s| s.controller().offset_signal().get())
    }

    fn with_sheet<R>(&self, f: impl FnOnce(&SheetView) -> R) -> R {
        let arena = self.runtime.arena();
        let w = arena.get(self.host).expect("host resident");
        let any = w as &dyn std::any::Any;
        let sheet = any
            .downcast_ref::<SheetView>()
            .expect("host is a SheetView");
        f(sheet)
    }
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 1 — typing on the selected cell BEGINS an edit + mounts the editor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn typing_begins_edit_and_mounts_editor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            // Select (0,0), then type a printable char.
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 0, "no editor before typing");

            rt.tick(&[{
                let __w606_input_0 = "5";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(
                rt.editing(),
                Some(CellAddr::new(0, 0)),
                "typing must begin an edit at the selected cell"
            );
            assert_eq!(
                rt.mount_count(),
                1,
                "the runtime seam must mount exactly one in-cell editor"
            );
            // The mounted editor is the SHIPPED TextField (not a fork), and IT
            // (the real field, a descendant of the editor host) receives focus.
            assert_eq!(
                rt.real_field_type_name(),
                Some("TextField"),
                "the mounted in-cell editor must be the shipped TextField"
            );
            assert!(
                rt.real_field_focused(),
                "focus must route into the mounted real TextField while the edit is live"
            );
            // The seed char reached the real field's bound buffer.
            assert_eq!(
                rt.buffer(),
                "5",
                "the real TextField must be seeded with the typed char"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 2 — Enter commits (typed-reinferred) then moves DOWN + unmounts;
//             focus restores to the sheet.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn enter_commits_int_moves_down_and_restores_focus() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // Type "42": the first char begins the edit (seeds the buffer + mounts
            // the real field); the second routes to the now-focused TextField.
            rt.tick(&[{
                let __w606_input_0 = "4";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "2";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1);
            assert!(rt.real_field_focused(), "the real TextField holds focus");
            assert_eq!(
                rt.buffer(),
                "42",
                "the real TextField received the second char at the seeded caret \
                 (caret_to_end after the seed)"
            );

            rt.tick(&[{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);

            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(42))),
                "Enter must commit the typed-reinferred Int through commit_edit"
            );
            assert_eq!(rt.active(), (1, 0), "Enter moves the grid cursor DOWN");
            assert_eq!(
                rt.mount_count(),
                0,
                "commit ends the edit → editor unmounts"
            );
            assert_eq!(rt.editing(), None, "editing_cell cleared after commit");
            assert!(
                rt.focused_is_host(),
                "focus restores to the sheet after the edit ends"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 3 — Tab commits (Text) then moves RIGHT.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn tab_commits_text_moves_right() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "h";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "i";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);

            rt.tick(&[{
                let __w606_input_0 = Key::Tab;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);

            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Text("hi".to_string()))),
                "Tab commits the non-numeric buffer as Text"
            );
            assert_eq!(rt.active(), (0, 1), "Tab moves the grid cursor RIGHT");
            assert_eq!(rt.mount_count(), 0);
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 4 — a clean float re-infers to Float at commit.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn commit_reinfers_float() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(2, 3);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            for ch in ["3", ".", "2", "5"] {
                rt.tick(&[{
                    let __w606_input_0 = ch;
                    let s: &str = __w606_input_0;
                    openapp_platform::input_recipe::TextInput {
                        text: s.to_string(),
                    }
                    .build()
                }]);
            }
            rt.tick(&[{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);

            match rt.cell(2, 3) {
                Some(CellContent::Value(CellValue::Float(f))) => {
                    assert!((f - 3.25).abs() < 1e-9, "committed {f}, want 3.25");
                }
                other => panic!("clean f64 must re-infer to Float, got {other:?}"),
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 5 — Esc CANCELS: the model is left untouched.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn esc_cancels_model_untouched() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(5)));
            let mut rt = Rt::mount(model);
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // F2 begins from the existing value ("5"); type more, then Esc.
            rt.tick(&[{
                let __w606_input_0 = Key::F2;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "9";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1, "F2 mounts the editor");

            rt.tick(&[{
                let __w606_input_0 = Key::Escape;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);

            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(5))),
                "Esc must leave the model UNTOUCHED (no set_cell)"
            );
            assert_eq!(rt.mount_count(), 0, "Esc ends the edit → editor unmounts");
            assert_eq!(rt.active(), (0, 0), "Esc leaves the grid cursor put");
            assert!(
                rt.focused_is_host(),
                "focus restores to the sheet after cancel"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 6 — Enter/F2 begins seeded from the EXISTING value (caret at end).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn f2_begins_from_existing_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(7)));
            let mut rt = Rt::mount(model);
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // Enter begins seeded from "7" with the caret at the END; typing "5"
            // appends → "75". Commit re-infers Int(75).
            rt.tick(&[{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "5";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);

            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(75))),
                "Enter/F2 seeds from the existing value with the caret at the end"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 7 — CONTAINMENT: while editing, arrows move the IN-BUFFER caret, NOT
//             the grid cursor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn arrows_move_buffer_caret_not_grid_cursor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // Type "12", ArrowLeft (buffer caret between 1 and 2), type "3".
            // If the arrow moved the GRID cursor the "3" would append → 123; if
            // it moved the BUFFER caret it inserts → 132.
            rt.tick(&[{
                let __w606_input_0 = "1";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "2";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "3";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            // Still exactly one editor at the SAME cell — the arrow did not
            // navigate the grid.
            assert_eq!(
                rt.editing(),
                Some(CellAddr::new(0, 0)),
                "grid cursor stayed"
            );
            assert_eq!(rt.mount_count(), 1);

            rt.tick(&[{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }]);
            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(132))),
                "ArrowLeft moved the BUFFER caret (insert 3 → 132), not the grid cursor"
            );
            assert_eq!(
                rt.active(),
                (1, 0),
                "the grid cursor moved DOWN only on Enter"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 8 — scroll mid-edit KEEPS THE EDIT OPEN, tracking the scrolled cell
//             (owner live-play round 2, 2026-08-03 — Excel parity).
//
// OWNER LIVE-PLAY RULING (round 2, V02-D): the V02-C "a scroll commits the live
// edit then scrolls" grammar was the orchestrator card's OVER-EXTENSION and is
// now OWNER-CORRECTED. Excel's real grammar: while an edit is LIVE, scrolling
// scrolls the VIEW and the editor STAYS mounted, tracking its cell via the eager
// anchor seeding + the runtime force-pin (both already landed — B2R seeded the
// anchor on scroll precisely for this). Click-elsewhere still commits (V02-C's
// click grammar is UNTOUCHED — see WITNESS C1/C2). This is the ONE sanctioned
// witness-contract swap of V02-D: this arm REPLACES the V02-C
// `scroll_mid_edit_commits_then_scrolls` (which itself replaced the pre-V02-C
// `scroll_out_mid_edit_keeps_editor_mounted` — the owner has now reverted the
// ruling to the survive-scroll behavior). Nothing else may be weakened.
//
// AP#18: restoring the V02-C `commit_live_edit_no_nav()` call into the Scroll arm
// re-REDs this (the edit would end + the model would be written on scroll).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn scroll_mid_edit_keeps_editor_and_tracks_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "z";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1);
            assert_eq!(rt.editing(), Some(CellAddr::new(0, 0)));
            let before = rt.offset();
            // The editing cell's anchor rect BEFORE the scroll (its on-screen box).
            let anchor_before = rt
                .with_sheet(|s| s.edit_anchor_peek_for_test())
                .expect("a live editor has a committed anchor rect");

            // Scroll (a big downward wheel) dispatched over a DIFFERENT body cell
            // (not the ~80×20 editing-cell rect the editor overlay hit-tests), so
            // it reaches the SheetView's own Scroll arm.
            let (sx, sy) = cell_center(6, 3);
            rt.tick(&[UiEvent::Scroll {
                pos: openapp_geo::space::Point::new(sx, sy),
                delta_x: 0.0,
                delta_y: 100.0,
                modifiers: Modifiers::default(),
                phase: openapp_platform::ScrollPhase::Moved,
            }]);
            rt.tick(&[]);

            // Survive-then-track: the edit STAYS live, the buffer "z" is INTACT and
            // NOT written to the model, the editor is STILL mounted, the viewport
            // moved, AND the editor's anchor tracked the scrolled cell rect (its y
            // moved up by the scroll delta as the cell scrolled toward the top).
            assert_eq!(
                rt.editing(),
                Some(CellAddr::new(0, 0)),
                "a scroll mid-edit must KEEP the edit live (Excel parity — the edit \
                 is not ended by scrolling)"
            );
            assert_eq!(
                rt.mount_count(),
                1,
                "the editor stays mounted through the scroll (never torn down)"
            );
            assert_eq!(
                rt.buffer(),
                "z",
                "the live edit buffer is INTACT through the scroll (not committed)"
            );
            assert_eq!(
                rt.cell(0, 0),
                None,
                "the model is UNWRITTEN until a real commit — a scroll must NOT \
                 durably write the cell"
            );
            assert!(
                rt.offset().y > before.y,
                "the scroll must ALSO move the viewport (scroll-stays-editing)"
            );
            // The anchor force-pins to the cell: as the body scrolled DOWN (offset.y
            // increased), cell (0,0)'s on-screen box slid UP by the same delta, so
            // the tracked anchor's y is strictly less than before.
            let anchor_after = rt
                .with_sheet(|s| s.edit_anchor_peek_for_test())
                .expect("the editor keeps a committed anchor rect after the scroll");
            assert!(
                anchor_after.origin.y < anchor_before.origin.y - 1.0,
                "the editor's anchor must TRACK the scrolled cell (its on-screen y \
                 slid up with the scroll): before y={}, after y={}",
                anchor_before.origin.y,
                anchor_after.origin.y
            );
            assert!(
                rt.real_field_focused(),
                "the mounted TextField keeps focus through the scroll (edit still live)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 9a — DIRECT paint: the SheetView SUPPRESSES the committed value under a
//              live edit (it stops painting the cell's own value; the mounted
//              TextField overlay paints the live text in its place).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn editing_cell_suppresses_committed_value_in_sheet_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            // A WIDE committed value with a distinctive intrinsic width.
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("WWWWWWWW".to_string())),
            );
            let mut view = SheetView::new(model);

            // Establish paint bounds, then select + begin an edit seeded "i".
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds());
            let _ = paint_into_mock(&view, bounds());
            let (x, y) = cell_center(0, 0);
            dispatch(&scope, &view, &{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            dispatch(&scope, &view, &{
                let __w606_input_0 = "i";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });

            let committed_w = para_width("WWWWWWWW");
            common::refresh_widget_geometry(&view, bounds());
            let mock = paint_into_mock(&view, bounds());
            let drew_committed = mock
                .paragraph_calls()
                .any(|(_, s)| (s.width - committed_w).abs() < 0.5);

            assert!(
                !drew_committed,
                "the SheetView must SUPPRESS the committed value under a live \
                 in-cell edit (the mounted TextField paints the live text instead)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 9b — FULL RUNTIME paint (geometry oracle): the mounted REAL TextField
//              PAINTS its own buffer text in the editing cell through the runtime
//              grid-editor overlay pass, and the suppressed committed value is
//              NOT drawn.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn mounted_textfield_paints_buffer_via_overlay_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("WWWWWWWW".to_string())),
            );
            let mut rt = Rt::mount(model);
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // Begin an edit seeded "i" — mounts the real TextField, focuses it.
            // Capture the paragraph draws of THIS frame (the overlay pass paints
            // the mounted field).
            let mock = rt.tick_into_mock(&[{
                let __w606_input_0 = "i";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.buffer(), "i", "the real field holds the typed buffer");

            // Suppression: the WIDE committed value (8 'W's — a distinctive wide
            // intrinsic width) is not drawn anywhere.
            let committed_w = para_width("WWWWWWWW");
            let drew_committed = mock
                .paragraph_calls()
                .any(|(_, s)| (s.width - committed_w).abs() < 0.5);
            assert!(
                !drew_committed,
                "the committed value must be SUPPRESSED under a live in-cell edit"
            );
            // The mounted field painted its buffer: a paragraph draw lands INSIDE
            // the editing cell's body rect (the ONLY body-region text is the
            // TextField's — cell (0,0) is suppressed, every other cell is empty,
            // and header labels live in the header strips outside this rect).
            let cell_x0 = ROW_HEADER_W;
            let cell_x1 = ROW_HEADER_W + CELL_W;
            let cell_y0 = COL_HEADER_H;
            let cell_y1 = COL_HEADER_H + cell_h();
            let painted_in_cell = mock
                .paragraph_calls()
                .any(|(p, _)| p.x >= cell_x0 && p.x < cell_x1 && p.y >= cell_y0 && p.y < cell_y1);
            assert!(
                painted_in_cell,
                "the mounted real TextField must PAINT its live buffer text in the \
                 editing cell (through the runtime grid-editor overlay pass)"
            );
        });
    });
}

// ── direct-harness helpers (9a suppression witness). ────────────────────────
fn dispatch(scope: &SignalScope, view: &SheetView, e: &UiEvent<openapp_geo::space::Committed>) {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    view.handle(&mut ctx, e);
}
fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: WINDOW,
    }
}
fn para_width(s: &str) -> f32 {
    openapp_text::LaidOutParagraph::from_simple_string(
        s,
        CELL_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    )
    .intrinsic_size()
    .width
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 10 — Shift+Tab commits then moves LEFT.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn shift_tab_commits_moves_left() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 2);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "8";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = Key::Tab;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            }]);

            assert_eq!(
                rt.cell(0, 2),
                Some(CellContent::Value(CellValue::Int(8))),
                "Shift+Tab commits the buffer"
            );
            assert_eq!(rt.active(), (0, 1), "Shift+Tab moves the grid cursor LEFT");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// V02-C BUG 1 — an outside pointer (click / header / scroll) COMMITS the live
// edit, then the action proceeds. The prior behavior: a mid-edit click "went
// dead" (the edit stayed live, the click never committed it), forcing the owner
// to press Enter first.
// ════════════════════════════════════════════════════════════════════════════

/// Pointer position over row `row`'s ROW-HEADER strip (a whole-row select hit).
fn row_header_pos(row: usize) -> (f32, f32) {
    (
        ROW_HEADER_W * 0.5,
        COL_HEADER_H + row as f32 * cell_h() + cell_h() * 0.5,
    )
}

// ── WITNESS C1 — clicking ANOTHER cell mid-edit commits + selects it; the
//    editor remounts only when the user next types (no dangling editor). ──────
#[test]
fn click_other_cell_mid_edit_commits_selects_and_remounts_only_on_type() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "4";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "2";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1, "editing (0,0)");

            // Click a DIFFERENT cell (2,1) while the edit is live.
            let (cx, cy) = cell_center(2, 1);
            rt.tick(&[{
                let __w606_input_0 = cx;
                let __w606_input_1 = cy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[]); // let the reconcile unmount the editor

            // The prior edit committed durably to (0,0)…
            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(42))),
                "the mid-edit click must COMMIT the prior edit to (0,0)"
            );
            // …the clicked cell is selected (the click chose the next cursor)…
            assert_eq!(rt.active(), (2, 1), "the click selects the clicked cell");
            // …the edit ended, no dangling editor, focus restored to the sheet.
            assert_eq!(rt.editing(), None, "the edit ended on the outside click");
            assert_eq!(
                rt.mount_count(),
                0,
                "no dangling editor after the commit-on-click"
            );
            assert!(rt.focused_is_host(), "focus restored to the sheet");

            // The editor remounts ONLY when the user next types.
            rt.tick(&[{
                let __w606_input_0 = "9";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(
                rt.editing(),
                Some(CellAddr::new(2, 1)),
                "typing begins a NEW edit at the clicked cell"
            );
            assert_eq!(rt.mount_count(), 1, "exactly one editor after re-begin");
        });
    });
}

// ── WITNESS C2 — a ROW-HEADER click mid-edit commits, then whole-row-selects. ─
#[test]
fn header_click_mid_edit_commits_and_selects_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "7";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1);

            // Click row-3's header while editing (0,0).
            let (hx, hy) = row_header_pos(3);
            rt.tick(&[{
                let __w606_input_0 = hx;
                let __w606_input_1 = hy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[]);

            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(7))),
                "the header click must COMMIT the live edit"
            );
            assert_eq!(rt.editing(), None, "the edit ended");
            assert_eq!(rt.mount_count(), 0, "no dangling editor");
            // The whole-row selection landed (the header action proceeded).
            let sel = rt.with_sheet(|s| s.selection_signal().get());
            assert_eq!(
                sel.active().row,
                3,
                "the row-header action proceeded → row 3 selected"
            );
        });
    });
}

// ── WITNESS C3 — rapid click / click / type keeps exactly one editor. ────────
#[test]
fn rapid_click_click_type_keeps_one_editor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[{
                let __w606_input_0 = "1";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1);

            // Click (1,0) — commits (0,0), selects (1,0), no editor.
            let (c1x, c1y) = cell_center(1, 0);
            rt.tick(&[{
                let __w606_input_0 = c1x;
                let __w606_input_1 = c1y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[]);
            assert_eq!(
                rt.mount_count(),
                0,
                "no editor after the first click-commit"
            );
            assert_eq!(
                rt.cell(0, 0),
                Some(CellContent::Value(CellValue::Int(1))),
                "(0,0) committed on the first click"
            );

            // Click (2,0) — nothing to commit (no live edit), selects (2,0).
            let (c2x, c2y) = cell_center(2, 0);
            rt.tick(&[{
                let __w606_input_0 = c2x;
                let __w606_input_1 = c2y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            rt.tick(&[]);
            assert_eq!(
                rt.mount_count(),
                0,
                "still no editor after the second click"
            );
            assert_eq!(rt.active(), (2, 0), "(2,0) selected");

            // Type — begins exactly ONE editor at (2,0).
            rt.tick(&[{
                let __w606_input_0 = "x";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            assert_eq!(rt.mount_count(), 1, "exactly one editor after typing");
            assert_eq!(rt.editing(), Some(CellAddr::new(2, 0)));
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// V02-C BUG 2 — the SheetView SUPPRESSES the active-cell heavy outline on the
// cell under a live in-cell edit. The mounted editor is a `TextField` whose
// ROUNDED-rect chrome is the cell frame; a SQUARE outline painted underneath
// pokes stray blue corner ticks past the rounding (the typing-start glitch).
// ════════════════════════════════════════════════════════════════════════════

/// Count the active-outline EDGE STRIPS the sheet drew at cell `(0,0)`: a
/// `fill_rect` whose thin dimension equals `ACTIVE_OUTLINE_THICKNESS` (2.0 —
/// gridlines are 1.0) and which lies at the (0,0) body-cell rect. The outline
/// paints exactly four such strips; every other sheet fill (wash, gridlines,
/// header bands) fails one of the two predicates.
fn active_outline_strip_count(mock: &common::MockPainter, bands: (f32, f32)) -> usize {
    const T: f32 = 2.0; // ACTIVE_OUTLINE_THICKNESS
    let x0 = bands.0;
    let y0 = bands.1;
    let x1 = bands.0 + CELL_W;
    let y1 = bands.1 + cell_h();
    mock.rect_fill_calls()
        .filter(|(r, _)| {
            let thin = (r.size.width - T).abs() < 0.01 || (r.size.height - T).abs() < 0.01;
            let within = r.origin.x >= x0 - 0.5
                && r.origin.y >= y0 - 0.5
                && r.origin.x <= x1 + 0.5
                && r.origin.y <= y1 + 0.5;
            thin && within
        })
        .count()
}

#[test]
fn editing_cell_suppresses_active_outline() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            // Establish paint bounds, then select (0,0).
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds());
            let _ = paint_into_mock(&view, bounds());
            let (x, y) = cell_center(0, 0);
            dispatch(&scope, &view, &{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });

            // CONTROL: a SELECTED (not editing) active cell paints its 4 heavy
            // outline edge strips.
            common::refresh_widget_geometry(&view, bounds());
            let selected = paint_into_mock(&view, bounds());
            assert_eq!(
                active_outline_strip_count(&selected, view.header_bands_for_test()),
                4,
                "the selected active cell must paint its 4 heavy-outline edge strips"
            );

            // Begin an edit on the same cell.
            dispatch(&scope, &view, &{
                let __w606_input_0 = "5";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });

            // While editing, the sheet must SUPPRESS the outline entirely (the
            // mounted TextField's rounded chrome is the frame; a square outline
            // underneath pokes stray corner ticks).
            common::refresh_widget_geometry(&view, bounds());
            let editing = paint_into_mock(&view, bounds());
            assert_eq!(
                active_outline_strip_count(&editing, view.header_bands_for_test()),
                0,
                "the sheet must paint NO active-cell outline under a live in-cell edit"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// V02-D BUG (owner live-play round 2) — the EDITING-CELL HEAVY FRAME.
//
// The owner's framedump complaint: the live editor rendered as a BORDERLESS WHITE
// PATCH that erased local grid structure — the sheet suppressed the active
// outline (V02-C) and nothing replaced it. V02-D delivers the Excel look: the
// mounted editor's chrome is SQUARE (corner_radius 0), and the runtime grid-editor
// overlay pass draws a HEAVY square frame (theme primary, 2px) AROUND the editing
// cell, ON TOP of the editor — so the cell reads as a spreadsheet cell being
// edited. This is FULL-runtime paint (the overlay pass runs), NOT the sheet's own
// paint (WITNESS 11 pins the sheet still draws no outline — the frame is the
// overlay's, not the sheet's).
//
// AP#18: deleting the runtime overlay frame drops the frame-strip count to 0;
// deleting the editor's `.corner_radius(0.0)` re-rounds the chrome (radius != 0).
// ════════════════════════════════════════════════════════════════════════════

/// Count the HEAVY-FRAME edge strips (thin dimension ≈ 2.0) the FULL runtime paint
/// drew AT the editing cell `(0,0)` rect — the Excel frame the overlay pass paints
/// around the live editor. Mirrors `active_outline_strip_count` but reads the full
/// runtime mock (which includes the grid-editor overlay pass).
fn editing_frame_strip_count(mock: &common::MockPainter, bands: (f32, f32)) -> usize {
    const T: f32 = 2.0; // GRID_EDITOR_FRAME_THICKNESS
    let x0 = bands.0;
    let y0 = bands.1;
    let x1 = bands.0 + CELL_W;
    let y1 = bands.1 + cell_h();
    mock.rect_fill_calls()
        .filter(|(r, _)| {
            let thin = (r.size.width - T).abs() < 0.01 || (r.size.height - T).abs() < 0.01;
            let within = r.origin.x >= x0 - 0.5
                && r.origin.y >= y0 - 0.5
                && r.origin.x <= x1 + 0.5
                && r.origin.y <= y1 + 0.5;
            thin && within
        })
        .count()
}

#[test]
fn editing_cell_gets_heavy_square_frame_and_square_chrome() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Rt::mount(SparseGridModel::new());
            let (x, y) = cell_center(0, 0);
            rt.tick(&[{
                let __w606_input_0 = x;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }]);
            // Begin an edit + settle a frame so the overlay pass + anchor commit.
            rt.tick(&[{
                let __w606_input_0 = "5";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }]);
            let mock = rt.tick_into_mock(&[]);

            // (1) The heavy frame: the overlay pass drew the 4 primary edge strips
            // (2px) around the editing cell — the Excel frame the borderless white
            // patch lacked.
            assert_eq!(
                editing_frame_strip_count(&mock, rt.with_sheet(|s| s.header_bands_for_test())),
                4,
                "the runtime grid-editor overlay must draw a HEAVY 4-edge frame \
                 around the editing cell (the Excel look the owner asked for)"
            );

            // (2) The SQUARE chrome: the mounted TextField's background pill was
            // painted at corner_radius 0 (a FillRrect with radius ≈ 0 at the editing
            // cell rect) — so no rounded-vs-square corner mismatch under the frame.
            let (x0, y0) = rt.with_sheet(|s| s.header_bands_for_test());
            let square_chrome = mock.calls.iter().any(|c| match c {
                common::PaintCall::FillRrect { rect, radius, .. } => {
                    let at_cell = (rect.origin.x - x0).abs() < 1.0
                        && (rect.origin.y - y0).abs() < 1.0
                        && (rect.size.width - CELL_W).abs() < 1.0
                        && (rect.size.height - cell_h()).abs() < 1.0;
                    at_cell && radius.abs() < 0.01
                }
                _ => false,
            });
            assert!(
                square_chrome,
                "the mounted editor's chrome must be SQUARE (corner_radius 0) at the \
                 editing cell rect — a rounded pill would mismatch the heavy frame"
            );
        });
    });
}
