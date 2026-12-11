//! **The caret stands where the user put it — at a direction boundary and at
//! a soft wrap** (card `w5-141b1`; parent INDEX `w5-141b`).
//!
//! At a boundary between a left-to-right and a right-to-left run, and at a
//! soft wrap, ONE offset has TWO visual positions: the trailing edge of the
//! character before it (upstream) and the leading edge of the character after
//! it (downstream). A caret that is only a byte offset can stand at one of
//! them; w5-141 ruled the downstream one (C1). So a click at the end of the
//! left-to-right run, or past the end of a wrapped line, puts the caret
//! somewhere the user did not click, and → across the run's last character
//! makes the caret jump instead of step.
//!
//! The roster: TextField, RichTextField, TextArea, RichTextArea, and (card
//! `w5-141b2`, the six-editor roster closing the family) CodeArea and
//! RichDocArea, each mounted on a real runtime (clicks and keys through the
//! dispatcher), the caret read back twice — the PAINTED caret bar and the IME
//! candidate anchor the runtime publishes:
//!
//! 1. **Clicks across a direction boundary** (all six). `"abc אבג"` in a
//!    left-to-right line paints `a b c ␠ | ג ב א`. Every visual caret stop is
//!    measured first (the caret set to each offset, painted); then a click a
//!    quarter and three quarters between two neighbouring stops, and left and
//!    right of the line, must paint the caret on the stop NEAREST the click.
//! 2. **→ / ← step, never jump** (all six). After a one-character move the
//!    caret stands on an edge of the character it crossed.
//! 3. **A soft wrap** (the three wrapping areas — CodeArea's lines never
//!    wrap). A click past the end of a wrapped line
//!    and → across the line's last character leave the caret ON that line (at
//!    or after its last stop) — also when the caret already stands at that
//!    offset on the next line, so only the place changes, not the offset (the
//!    IME anchor must follow a move that keeps its offset); ← onto the next
//!    line's first offset puts it at the next line's start (the control).
//!    Home / End are not asked here: in the areas they move to the LOGICAL
//!    (`\n`) line's bounds, where no soft wrap stands.
//!
//! Every leg also asks that the IME anchor follows the painted caret.
//!
//! RED before the card: the caret carries no affinity, so the offset after a
//! crossed run end or a wrapped line's last character paints downstream. Leg 1
//! is green before the card (the byte model's C2 answers the boundary click
//! with the other offset that stands there, the end of the text) and is the
//! guard that the affinity keeps it so.
//!
//! w5-141b2 (RED before its card): CodeArea and RichDocArea keep a bare byte
//! (`Signal<usize>` / `DocCaret`) and hit-test, step and paint at the default
//! affinity — the same three legs over them.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Point, Rect, Size};

/// What the painter records (committed coordinates); the IME anchor is a
/// window [`Rect`]. The two are compared by their numbers.
type Painted = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_text::{
    BytePos, CaretPos, DocCaret, EditHistory, GapBuffer, RichDocModel, RichStyle,
    SharedRichDocModel, StyledString,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
};

use crate::common::on_main;

/// A left-to-right run, a space, a right-to-left run: visually `a b c ␠ | ג ב א`.
const BOUNDARY: &str = "abc \u{05D0}\u{05D1}\u{05D2}";
/// Wraps in a narrow area: every space ends a line.
const WRAPPED: &str = "aaaa bbbb cccc dddd";
const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const FIELD: Size = Size {
    width: 300.0,
    height: 40.0,
};
const AREA: Size = Size {
    width: 300.0,
    height: 200.0,
};
const NARROW_AREA: Size = Size {
    width: 80.0,
    height: 200.0,
};
/// How far a painted caret may stand from where the leg expects it.
const SLACK: f32 = 0.5;
/// The clock moves this far before every click, so no two clicks count as one
/// multi-click.
const CLICK_GAP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug)]
enum Editor {
    TextField,
    RichTextField,
    TextArea,
    RichTextArea,
    CodeArea,
    RichDocArea,
}

impl Editor {
    const ALL: [Editor; 6] = [
        Editor::TextField,
        Editor::RichTextField,
        Editor::TextArea,
        Editor::RichTextArea,
        Editor::CodeArea,
        Editor::RichDocArea,
    ];
    /// The editors whose lines soft-wrap (CodeArea's never do).
    const AREAS: [Editor; 3] = [Editor::TextArea, Editor::RichTextArea, Editor::RichDocArea];

    fn is_area(self) -> bool {
        !matches!(self, Editor::TextField | Editor::RichTextField)
    }
}

/// The byte of USV offset `usv` in `text`.
fn byte_of(text: &str, usv: usize) -> usize {
    text.char_indices().nth(usv).map_or(text.len(), |(b, _)| b)
}

/// The USV offset of byte `byte` in `text`.
fn usv_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

/// One mounted editor: the harness, its caret (set / read as a USV offset —
/// each editor through its own door), the last IME anchor.
struct Rig {
    name: &'static str,
    h: HeadlessHarness<WidgetApp>,
    set_caret: Box<dyn Fn(usize)>,
    caret_usv: Box<dyn Fn() -> usize>,
    ime: Rc<Cell<Option<Rect>>>,
    size: Size,
}

/// Mount `editor` over `text` at the window's top-left in a `size` box,
/// focused by a click near its start.
fn rig(editor: Editor, text: &str, size: Size) -> Rig {
    openapp_text::install_default_text_model_registry_factory();
    let text = text.to_owned();
    type Setter = Box<dyn Fn(usize)>;
    type Reader = Box<dyn Fn() -> usize>;
    // The four `EditorCore` editors: their `openapp_text::Caret`.
    fn by_caret(caret: impl Fn() -> openapp_text::Caret + Clone + 'static) -> (Setter, Reader) {
        let read = caret.clone();
        (
            Box::new(move |usv| caret().set_position(CaretPos(usv))),
            Box::new(move || read().peek_position().0),
        )
    }
    let (name, (set_caret, caret_usv), h): (
        &'static str,
        (Setter, Reader),
        HeadlessHarness<WidgetApp>,
    ) = match editor {
        Editor::TextField => {
            let builder = text_field(EditHistory::new(GapBuffer::from(text)));
            let handle = builder.handle();
            let w = builder.build();
            (
                "TextField",
                by_caret(move || handle.caret().expect("caret")),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
        Editor::RichTextField => {
            let builder = rich_text_field(StyledString::with_text(&text, RichStyle::plain()));
            let handle = builder.handle();
            let w = builder.build();
            (
                "RichTextField",
                by_caret(move || handle.caret().expect("caret")),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
        Editor::TextArea => {
            let builder = text_area(EditHistory::new(GapBuffer::from(text)));
            let handle = builder.handle();
            let w = builder.build();
            (
                "TextArea",
                by_caret(move || handle.caret().expect("caret")),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
        Editor::RichTextArea => {
            let builder = rich_text_area(StyledString::with_text(&text, RichStyle::plain()));
            let handle = builder.handle();
            let w = builder.build();
            (
                "RichTextArea",
                by_caret(move || handle.caret().expect("caret")),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
        // CodeArea's caret is a byte (`CodeAreaHandle::set_caret` / `caret`).
        Editor::CodeArea => {
            let w = code_area(EditHistory::new(GapBuffer::from(text.clone())));
            let handle = w.handle();
            let read = handle.clone();
            let (t1, t2) = (text.clone(), text.clone());
            let set: Setter = Box::new(move |usv| handle.set_caret(byte_of(&t1, usv)));
            let get: Reader = Box::new(move || usv_of(&t2, read.caret()));
            (
                "CodeArea",
                (set, get),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
        // RichDocArea's caret is a `DocCaret` — block 0 holds the paragraph
        // (`push_paragraph` replaces the pristine seed).
        Editor::RichDocArea => {
            let mut m = RichDocModel::new();
            m.push_paragraph(&text, RichStyle::plain());
            let w = rich_doc_area_shared(SharedRichDocModel::new(m));
            let handle = w.handle();
            let read = handle.clone();
            let (t1, t2) = (text.clone(), text.clone());
            let set: Setter = Box::new(move |usv| {
                handle.set_caret(DocCaret {
                    block: 0,
                    pos: BytePos(byte_of(&t1, usv)),
                })
            });
            let get: Reader = Box::new(move || usv_of(&t2, read.caret().pos.0));
            (
                "RichDocArea",
                (set, get),
                openapp_widgets_testkit::mount_at(WINDOW, size, move || w),
            )
        }
    };
    let ime = Rc::new(Cell::new(None));
    let mut rig = Rig {
        name,
        h,
        set_caret,
        caret_usv,
        ime,
        size,
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = rig.h.now();
        for _ in 0..__w606_frame_count {
            let _ = rig.h.tick();
        }
    };
    let sink = Rc::clone(&rig.ime);
    let window = rig.h.window_id();
    rig.h
        .app_mut()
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
    rig.h.click_at(Point::new(4.0, 8.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = rig.h.now();
        for _ in 0..__w606_frame_count {
            let _ = rig.h.tick();
        }
    };
    rig
}

impl Rig {
    /// The painted caret bar: the frame's last narrow (< 3 px) fill.
    fn painted(&mut self) -> Option<Painted> {
        let mut painter = MockPainter::new();
        openapp_widgets_testkit::paint_frame_into(&mut self.h, &mut painter);
        painter.calls.iter().rev().find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 && rect.size.height > 4.0 => {
                Some(*rect)
            }
            _ => None,
        })
    }

    fn set(&mut self, usv: usize) {
        (self.set_caret)(usv);
        {
            let __w606_frame_count: u64 = 2;
            let _ = self.h.now();
            for _ in 0..__w606_frame_count {
                let _ = self.h.tick();
            }
        };
    }

    fn position(&self) -> usize {
        (self.caret_usv)()
    }

    fn key(&mut self, key: Key) {
        let _ = openapp_widgets_testkit::key_down(&mut self.h, key);
        {
            let __w606_frame_count: u64 = 1;
            let _ = self.h.now();
            for _ in 0..__w606_frame_count {
                let _ = self.h.tick();
            }
        };
    }

    /// The painted caret after an action, and the IME anchor checked against
    /// it. `Err` names what is missing or apart.
    fn caret_after(&mut self, what: &str) -> Result<Painted, String> {
        let painted = self.painted_after(what)?;
        self.ime_at(what, painted)
    }

    /// The painted caret after an action, the IME anchor not asked.
    fn painted_after(&mut self, what: &str) -> Result<Painted, String> {
        self.painted()
            .ok_or_else(|| format!("{} {what}: no caret painted", self.name))
    }

    /// `painted`, when the last published IME anchor stands at it.
    fn ime_at(&self, what: &str, painted: Painted) -> Result<Painted, String> {
        match self.ime.get() {
            None => Err(format!("{} {what}: no IME anchor published", self.name)),
            Some(anchor) if (anchor.origin.x - painted.origin.x).abs() > SLACK
                || (anchor.origin.y - painted.origin.y).abs() > SLACK =>
            {
                Err(format!(
                    "{} {what}: the IME anchor ({:.2}, {:.2}) is not at the painted caret ({:.2}, {:.2})",
                    self.name, anchor.origin.x, anchor.origin.y, painted.origin.x, painted.origin.y
                ))
            }
            Some(_) => Ok(painted),
        }
    }

    /// Every offset's painted caret, the caret set to it (the default
    /// affinity): the measured visual stops.
    fn stops(&mut self, text: &str) -> Result<Vec<Painted>, String> {
        let mut stops = Vec::new();
        for usv in 0..=text.chars().count() {
            self.set(usv);
            stops.push(self.caret_after(&format!("{text:?} offset {usv} (set)"))?);
        }
        Ok(stops)
    }
}

fn mid_y(r: &Painted) -> f32 {
    r.origin.y + r.size.height / 2.0
}

/// Leg 1: clicks across the direction boundary land on the nearest stop.
fn boundary_clicks(editor: Editor) -> Vec<String> {
    let size = if editor.is_area() { AREA } else { FIELD };
    let mut rig = rig(editor, BOUNDARY, size);
    let stops = match rig.stops(BOUNDARY) {
        Ok(stops) => stops,
        Err(e) => return vec![e],
    };
    let y = mid_y(&stops[0]);
    let mut xs: Vec<f32> = stops.iter().map(|r| r.origin.x).collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < SLACK);
    let mut clicks = vec![
        (xs[0] - 4.0).max(1.0),
        (xs[xs.len() - 1] + 4.0).min(rig.size.width - 2.0),
    ];
    for pair in xs.windows(2) {
        let gap = pair[1] - pair[0];
        clicks.push(pair[0] + gap * 0.25);
        clicks.push(pair[0] + gap * 0.75);
    }
    let mut failures = Vec::new();
    for x in clicks {
        rig.h.advance(CLICK_GAP);
        rig.h.click_at(Point::new(x, y));
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let nearest = xs
            .iter()
            .copied()
            .min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
            .expect("stops");
        match rig.caret_after(&format!("{BOUNDARY:?} click at x {x:.2}")) {
            Err(e) => failures.push(e),
            Ok(painted) if (painted.origin.x - nearest).abs() > SLACK => failures.push(format!(
                "{} {BOUNDARY:?}: a click at x {x:.2} paints the caret at x {:.2} (offset {}); the nearest caret stop is x {nearest:.2}",
                rig.name,
                painted.origin.x,
                rig.position()
            )),
            Ok(_) => {}
        }
    }
    failures
}

/// The two edges of the character at `usv` in [`BOUNDARY`], off the measured
/// stops: `a b c ␠` are left-to-right (`[x(i), x(i+1)]`, the space ending
/// where the end caret stands, `x(7)`); `א ב ג` are right-to-left
/// (`[x(i+1), x(i)]`).
fn boundary_edges(stops: &[Painted], usv: usize) -> (f32, f32) {
    let x = |i: usize| stops[i].origin.x;
    match usv {
        0..=2 => (x(usv), x(usv + 1)),
        3 => (x(3), x(7)),
        _ => (x(usv + 1), x(usv)),
    }
}

/// Leg 2: → / ← across [`BOUNDARY`] step onto an edge of the crossed character.
fn boundary_arrows(editor: Editor) -> Vec<String> {
    let size = if editor.is_area() { AREA } else { FIELD };
    let mut rig = rig(editor, BOUNDARY, size);
    let stops = match rig.stops(BOUNDARY) {
        Ok(stops) => stops,
        Err(e) => return vec![e],
    };
    let n = BOUNDARY.chars().count();
    let mut failures = Vec::new();
    rig.set(0);
    for (key, label) in [(Key::ArrowRight, "→"), (Key::ArrowLeft, "←")] {
        for _ in 0..n {
            let before = rig.position();
            rig.key(key.clone());
            let after = rig.position();
            let crossed = before.min(after);
            match rig.caret_after(&format!("{BOUNDARY:?} {label} from offset {before}")) {
                Err(e) => failures.push(e),
                Ok(painted) => {
                    let (a, b) = boundary_edges(&stops, crossed);
                    let x = painted.origin.x;
                    if (x - a).abs() > SLACK && (x - b).abs() > SLACK {
                        failures.push(format!(
                            "{} {BOUNDARY:?}: {label} from offset {before} to {after} paints the caret at x {x:.2}, off both edges of the character it crossed (x {:.2} / {:.2})",
                            rig.name,
                            a.min(b),
                            a.max(b)
                        ));
                    }
                }
            }
        }
    }
    failures
}

/// Leg 3: at every soft wrap of [`WRAPPED`] in a narrow area, the upstream
/// side stays on its line; the downstream side starts the next one.
fn wrap_legs(editor: Editor) -> Vec<String> {
    let mut rig = rig(editor, WRAPPED, NARROW_AREA);
    let stops = match rig.stops(WRAPPED) {
        Ok(stops) => stops,
        Err(e) => return vec![e],
    };
    let wraps: Vec<usize> = (1..stops.len())
        .filter(|&w| stops[w].origin.y > stops[w - 1].origin.y + 1.0)
        .collect();
    if wraps.is_empty() {
        return vec![format!(
            "{} {WRAPPED:?}: the fixture does not wrap at width {}",
            rig.name, NARROW_AREA.width
        )];
    }
    let mut failures = Vec::new();
    for &w in &wraps {
        let above = stops[w - 1];
        let below = stops[w];
        let mut upstream = |rig: &mut Rig, what: String, ime: bool| match if ime {
            rig.caret_after(&what)
        } else {
            rig.painted_after(&what)
        } {
            Err(e) => failures.push(e),
            Ok(painted) => {
                if (painted.origin.y - above.origin.y).abs() > SLACK
                    || painted.origin.x < above.origin.x - SLACK
                {
                    failures.push(format!(
                        "{} {WRAPPED:?}: {what} paints the caret at ({:.2}, {:.2}), offset {} — not on the line it ends (y {:.2}, at or after x {:.2})",
                        rig.name,
                        painted.origin.x,
                        painted.origin.y,
                        rig.position(),
                        above.origin.y,
                        above.origin.x
                    ));
                }
            }
        };
        rig.h.advance(CLICK_GAP);
        rig.h
            .click_at(Point::new(NARROW_AREA.width - 2.0, mid_y(&above)));
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        upstream(
            &mut rig,
            format!("a click past the end of the line ending at offset {w}"),
            true,
        );
        rig.set(w - 1);
        rig.key(Key::ArrowRight);
        upstream(
            &mut rig,
            format!("→ from offset {} across the line's last character", w - 1),
            true,
        );
        // One offset, two places: the caret already AT offset `w` (the next
        // line's start) and a click past the end of the line above — the
        // offset does not change, the place does. The IME anchor's half of
        // this move is its own test
        // ([`an_affinity_only_move_republishes_the_ime_anchor`]).
        rig.set(w);
        rig.h.advance(CLICK_GAP);
        rig.h
            .click_at(Point::new(NARROW_AREA.width - 2.0, mid_y(&above)));
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        upstream(
            &mut rig,
            format!(
                "a click past the end of the line ending at offset {w}, the caret already at {w}"
            ),
            false,
        );

        let mut downstream = |rig: &mut Rig, what: String| match rig.caret_after(&what) {
            Err(e) => failures.push(e),
            Ok(painted) => {
                if (painted.origin.y - below.origin.y).abs() > SLACK
                    || (painted.origin.x - below.origin.x).abs() > SLACK
                {
                    failures.push(format!(
                        "{} {WRAPPED:?}: {what} paints the caret at ({:.2}, {:.2}), offset {} — not at the next line's start ({:.2}, {:.2})",
                        rig.name,
                        painted.origin.x,
                        painted.origin.y,
                        rig.position(),
                        below.origin.x,
                        below.origin.y
                    ));
                }
            }
        };
        rig.set(w + 1);
        rig.key(Key::ArrowLeft);
        downstream(
            &mut rig,
            format!("← from offset {} onto the line's first offset", w + 1),
        );
    }
    failures
}

/// The IME half of the one-offset, two-places move: the caret at a soft
/// wrap's offset on the next line, a click past the end of the line above —
/// the painted caret moves up (the soft-wrap leg asks that), and the IME
/// anchor must follow it although the offset did not change.
fn affinity_only_ime(editor: Editor) -> Vec<String> {
    let mut rig = rig(editor, WRAPPED, NARROW_AREA);
    let stops = match rig.stops(WRAPPED) {
        Ok(stops) => stops,
        Err(e) => return vec![e],
    };
    let mut failures = Vec::new();
    for w in (1..stops.len()).filter(|&w| stops[w].origin.y > stops[w - 1].origin.y + 1.0) {
        rig.set(w);
        if let Err(e) = rig.caret_after(&format!("offset {w} (set)")) {
            failures.push(e);
            continue;
        }
        rig.h.advance(CLICK_GAP);
        rig.h
            .click_at(Point::new(NARROW_AREA.width - 2.0, mid_y(&stops[w - 1])));
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        let what = format!("{WRAPPED:?}: a click past the end of the line ending at offset {w}, the caret already at {w}");
        if let Err(e) = rig.caret_after(&what) {
            failures.push(e);
        }
    }
    failures
}

fn report(leg: &str, failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "[w5-141b1 / w5-141b2] {leg}: {} findings\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=in TextField, RichTextField, TextArea, RichTextArea, CodeArea and RichDocArea mounted on a runtime, a click a quarter / three quarters between two measured caret stops of "abc אבג" (and left / right of the line) paints the caret on the stop nearest the click, and the IME anchor stands at the painted caret
#[test]
fn a_click_at_a_direction_boundary_puts_the_caret_where_it_landed() {
    on_main(|| {
        report(
            "clicks across a direction boundary",
            Editor::ALL.into_iter().flat_map(boundary_clicks).collect(),
        )
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=in the six editors, → then ← one character at a time across "abc אבג": after each step the painted caret stands on an edge of the character it crossed, and the IME anchor follows
#[test]
fn arrows_step_across_a_direction_boundary() {
    on_main(|| {
        report(
            "→ / ← across a direction boundary",
            Editor::ALL.into_iter().flat_map(boundary_arrows).collect(),
        )
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=in TextArea, RichTextArea and RichDocArea at every soft wrap of a narrow paragraph: a click past the line's end and → across its last character leave the caret on that line; ← onto the next line's first offset puts it at that line's start (the control); the IME anchor follows
#[test]
fn at_a_soft_wrap_the_caret_stays_on_the_line_the_user_meant() {
    on_main(|| {
        report(
            "a soft wrap",
            Editor::AREAS.into_iter().flat_map(wrap_legs).collect(),
        )
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=in TextArea, RichTextArea and RichDocArea, the caret at a soft wrap's offset on the next line and a click past the end of the line above: the offset stays, the caret moves up a row, and the published IME anchor must follow it (the runtime's IME edge is the caret OFFSET today — its re-registration on the caret's placement is keep-out runtime/mount/arena work, w5-141b1's closer step)
#[test]
fn an_affinity_only_move_republishes_the_ime_anchor() {
    on_main(|| {
        report(
            "the IME anchor after an affinity-only move",
            Editor::AREAS
                .into_iter()
                .flat_map(affinity_only_ime)
                .collect(),
        )
    });
}
