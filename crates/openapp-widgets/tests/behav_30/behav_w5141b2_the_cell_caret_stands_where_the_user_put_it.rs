//! **The table cell's caret steps, never jumps, at a direction boundary — and
//! the IME anchor stands at it** (card `w5-141b2`; parent INDEX `w5-141b`).
//!
//! RichDocArea edits a table cell with its own caret (a byte into the cell's
//! flat text), not the document's. At a boundary between a left-to-right and
//! a right-to-left run one offset has two visual places (the affinity, card
//! `w5-141b1`); the cell caret carries none, so → across the left-to-right
//! run's last character paints the caret at the right-to-left run's far edge.
//! And the cell caret publishes no IME anchor: an input method composing in a
//! cell has no candidate window at the caret.
//!
//! The rig: a RichDocArea with a table, mounted on a real runtime; a click
//! into cell (0, 0) enters the cell edit; `"abc אבג"` is typed; Home. Then →
//! and ← one character at a time across the text. The oracle for each
//! character's edges is independent of the caret: the character frames the
//! cell edit publishes to accessibility (the real `accesskit_consumer`, as the
//! macOS adapter reads them). After each step:
//!
//! 1. the PAINTED cell caret stands on an edge of the character it crossed;
//! 2. the published IME anchor stands at the painted caret.
//!
//! RED before the card: → from offset 3 paints downstream (the far edge of the
//! right-to-left run), and no IME anchor is published during a cell edit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, WindowId};
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};
// The cell caret's offset is not read: the leg counts it (see `cell_arrows`).

use crate::common::on_main;

/// What the painter records (committed coordinates).
type Painted = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type H = HeadlessHarness<WidgetApp>;

/// A left-to-right run, a space, a right-to-left run: visually `a b c ␠ | ג ב א`.
const BOUNDARY: &str = "abc \u{05D0}\u{05D1}\u{05D2}";
const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `RichDocModel::new` seeds one paragraph (block 0); `insert_table_block`
/// splices the table after it.
const TABLE_BLOCK: usize = 1;
/// How far a painted caret may stand from an expected edge.
const SLACK: f32 = 0.75;

struct Rig {
    h: H,
    root: WidgetId,
    ime: Rc<Cell<Option<Rect>>>,
    /// The edited cell's window rect: the caret is the narrow fill inside it
    /// (the table's grid lines are narrow fills on its edges).
    cell: (f32, f32),
}

fn with_area<R>(rig: &Rig, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = rig.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(rig.root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

/// A table document, the IME anchor sink installed, cell (0, 0) in text edit
/// holding [`BOUNDARY`], the caret at its start.
fn rig() -> Rig {
    openapp_text::install_default_text_model_registry_factory();
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), 1, 2);
    let model = SharedRichDocModel::new(m);
    let app = WidgetApp::new(move || WidgetApp::root(rich_doc_area_shared(model.clone())));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .scale_factor(1.0)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    let ime = Rc::new(Cell::new(None));
    let sink = Rc::clone(&ime);
    let window = h.window_id();
    h.app_mut()
        .runtime_mut(window)
        .expect("the harness window's runtime")
        .bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |r| sink.set(Some(r)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
    let mut rig = Rig {
        h,
        root,
        ime,
        cell: (0.0, 0.0),
    };
    let cell = with_area(&rig, |a| a.table_cell_rect_for_test(TABLE_BLOCK, 0, 0))
        .expect("table cell rect published");
    rig.cell = (cell.origin.x + 1.5, cell.origin.x + cell.size.width - 1.5);
    rig.h.click_at(Point::new(
        cell.origin.x + cell.size.width / 2.0,
        cell.origin.y + cell.size.height / 2.0,
    ));
    for _ in 0..2 {
        let _ = rig.h.tick();
    }
    rig.h.type_str(BOUNDARY);
    rig.key(Key::Home);
    rig
}

impl Rig {
    fn key(&mut self, key: Key) {
        let _ = openapp_widgets_testkit::key_down(&mut self.h, key);
        let _ = self.h.tick();
    }

    /// The painted cell caret: the frame's last narrow (< 3 px) fill strictly
    /// inside the edited cell.
    fn painted(&mut self) -> Option<Painted> {
        let mut painter = MockPainter::new();
        openapp_widgets_testkit::paint_frame_into(&mut self.h, &mut painter);
        let (left, right) = self.cell;
        painter.calls.iter().rev().find_map(|c| match c {
            PaintCall::FillRect { rect, .. }
                if rect.size.width < 3.0
                    && rect.size.height > 4.0
                    && rect.origin.x > left
                    && rect.origin.x < right =>
            {
                Some(*rect)
            }
            _ => None,
        })
    }

    /// Each character's `(leading x, trailing x)` in the cell edit's published
    /// accessibility text — the character frames (the consumer's
    /// `Range::bounding_boxes`) of the text node whose runs spell
    /// [`BOUNDARY`], by each run's direction.
    fn char_edges(&self) -> Result<Vec<(f64, f64)>, String> {
        let rt = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let tree = accesskit_consumer::Tree::new(rt.publish_full_ax_tree().into_accesskit(), true);
        fn spells(n: &accesskit_consumer::Node<'_>) -> bool {
            let text: String = n
                .children()
                .filter(|c| c.role() == accesskit::Role::TextRun)
                .map(|c| c.data().value().unwrap_or("").to_string())
                .collect();
            n.supports_text_ranges() && text == BOUNDARY
        }
        fn find<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
            if spells(&n) {
                return Some(n);
            }
            n.children().find_map(find)
        }
        let node =
            find(tree.state().root()).ok_or("no accessible text node spells the cell's text")?;
        // Each character's run direction, in document order.
        let rtl: Vec<bool> = node
            .children()
            .filter(|c| c.role() == accesskit::Role::TextRun)
            .flat_map(|run| {
                let r = run.text_direction() == Some(accesskit::TextDirection::RightToLeft);
                std::iter::repeat_n(r, run.data().character_lengths().len())
            })
            .collect();
        let mut edges = Vec::new();
        let mut pos = node.document_start();
        for &rtl in &rtl {
            let end = pos.forward_to_character_end();
            let mut r = pos.to_degenerate_range();
            r.set_end(end);
            let f = r
                .bounding_boxes()
                .into_iter()
                .reduce(|a, b| a.union(b))
                .ok_or("a character has no frame")?;
            edges.push(if rtl { (f.x1, f.x0) } else { (f.x0, f.x1) });
            pos = end;
        }
        Ok(edges)
    }
}

/// → then ← across [`BOUNDARY`] in the cell: after each step the painted
/// cell caret stands on an edge of the character it crossed, and the IME
/// anchor stands at it.
fn cell_arrows() -> Vec<String> {
    let mut rig = rig();
    let edges = match rig.char_edges() {
        Ok(e) => e,
        Err(e) => return vec![format!("the cell edit: {e}")],
    };
    let n = BOUNDARY.chars().count();
    let mut failures = Vec::new();
    if edges.len() != n {
        return vec![format!(
            "the cell edit publishes {} character frames, want {n}",
            edges.len()
        )];
    }
    // The caret's offset, counted: Home put it at 0, and every character of
    // the fixture is one grapheme, so each arrow moves it by one.
    let mut at = 0usize;
    for (key, label) in [(Key::ArrowRight, "→"), (Key::ArrowLeft, "←")] {
        for _ in 0..n {
            let before = at;
            rig.key(key.clone());
            at = if label == "→" { at + 1 } else { at - 1 };
            let after = at;
            let Some(painted) = rig.painted() else {
                failures.push(format!(
                    "{label} from offset {before}: no cell caret painted"
                ));
                continue;
            };
            let (a, b) = edges[before.min(after)];
            let x = f64::from(painted.origin.x);
            if (x - a).abs() > f64::from(SLACK) && (x - b).abs() > f64::from(SLACK) {
                failures.push(format!(
                    "{label} from offset {before} to {after} paints the cell caret at x {x:.2}, off both edges of the character it crossed (x {:.2} / {:.2})",
                    a.min(b),
                    a.max(b)
                ));
            }
            match rig.ime.get() {
                None => failures.push(format!("{label} from offset {before}: no IME anchor published during the cell edit")),
                Some(anchor)
                    if (anchor.origin.x - painted.origin.x).abs() > SLACK || (anchor.origin.y - painted.origin.y).abs() > SLACK =>
                {
                    failures.push(format!(
                        "{label} from offset {before}: the IME anchor ({:.2}, {:.2}) is not at the painted cell caret ({:.2}, {:.2})",
                        anchor.origin.x, anchor.origin.y, painted.origin.x, painted.origin.y
                    ))
                }
                Some(_) => {}
            }
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=in a RichDocArea table cell edit holding "abc אבג", → then ← one character at a time: the painted cell caret stands on an edge of the character it crossed (edges from the cell edit's published accessibility character frames, read through accesskit_consumer), and the published IME anchor stands at the painted cell caret
#[test]
fn the_cell_caret_steps_across_a_direction_boundary_and_the_ime_follows() {
    on_main(|| {
        let failures = cell_arrows();
        assert!(
            failures.is_empty(),
            "[w5-141b2] the table cell caret: {} findings\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}
