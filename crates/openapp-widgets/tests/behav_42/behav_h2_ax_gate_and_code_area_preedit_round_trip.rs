//! Heat 2 lane C — hunt U5-12 (RED-first; compiles at base).
//!
//! 1. **The producer runs once per publish and never for the action table.**
//!    The editor's model counts its full-buffer reads (`text_slice(0..len)`,
//!    what every editor's `accessibility_text` reads). Building the node's
//!    action table (`accessibility_actions(Node)`, what dispatch and the
//!    publisher both do) reads nothing; a full publish reads exactly what ONE
//!    `accessibility()` plus ONE `accessibility_text()` read. RED at base: the
//!    gate is `accessibility_text().is_none()`, so the table build runs the
//!    producer (rewriting the carving the AT minted its positions on) and the
//!    publish runs it twice.
//! 2. **An AT caret placed in CodeArea's composed run lands where the AT put
//!    it** (preservation arm). With "にほ" composing at byte 5 of "hello
//!    world", the published run reads "helloにほ world". The runtime's inbound
//!    protocol decodes the AT endpoints in that PUBLISHED text, COMMITS the
//!    composition, and re-maps against the committed text before CodeArea's
//!    binding runs, so the binding never sees a live preedit. The caret lands on
//!    the composed text's byte, and the model holds the committed text.
//!    Hunt 5's U5-12 item 2 (CodeArea's `apply_ax_selection` maps over the
//!    unspliced text) is therefore refuted on the heat-2 base: this arm was
//!    first written against the dropped-preedit reading and was RED for that
//!    wrong reason (heat-2 lane C RED run). It pins the real protocol, so a
//!    CodeArea-side splice mapping would double-correct and turn it red.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::borrow::Cow;
use std::cell::Cell;
use std::num::NonZeroU64;
use std::ops::Range;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_text::{BytePos, GapBuffer, TextError, TextModel};
use openapp_widget::{AxActionTarget, AxTextPosition, Runtime, Widget};
use openapp_widgets::{code_area, text_area, text_field, Accessible as _};
use openapp_widgets_testkit::{mount, on_main, queue_ax_selection};

const SIZE: Size = Size {
    width: 320.0,
    height: 120.0,
};

/// A GapBuffer that counts its full-buffer reads.
struct Counting {
    inner: GapBuffer,
    full_reads: Rc<Cell<u32>>,
}

impl TextModel for Counting {
    fn len(&self) -> BytePos {
        self.inner.len()
    }
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        if range.start.0 == 0 && range.end == self.inner.len() && range.end.0 > 0 {
            self.full_reads.set(self.full_reads.get() + 1);
        }
        self.inner.text_slice(range)
    }
    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
        self.inner.replace(range, with)
    }
    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        self.inner.set_composition(range, text);
    }
    fn commit_composition(&mut self) {
        self.inner.commit_composition();
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.composition_range()
    }
    fn abort_composition(&mut self) {
        self.inner.abort_composition();
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.prev_boundary(pos)
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.next_boundary(pos)
    }
    fn version(&self) -> u64 {
        self.inner.version()
    }
}

#[test]
fn the_action_table_runs_no_producer_and_a_publish_runs_it_once() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for (row, name) in ["TextField", "TextArea"].into_iter().enumerate() {
            let reads = Rc::new(Cell::new(0u32));
            let model = Counting {
                inner: GapBuffer::from("hello world".to_string()),
                full_reads: Rc::clone(&reads),
            };
            let mut rt = Runtime::new(WindowId::from_raw(
                NonZeroU64::new(0x5512_0000 + row as u64).unwrap(),
            ));
            let widget: Box<dyn Widget> = rt.scope_run(|| -> Box<dyn Widget> {
                if row == 0 {
                    Box::new(text_field(model).accessibility_label("probe").build())
                } else {
                    Box::new(text_area(model).accessibility_label("probe").build())
                }
            });
            let (id, _h) = rt.insert_dyn_scoped(widget);
            rt.set_root(id);
            rt.layout(SIZE);
            let reads_during = |f: &dyn Fn()| {
                let before = reads.get();
                f();
                reads.get() - before
            };
            let node = reads_during(&|| {
                let _ = rt.arena().get(id).expect("mounted").accessibility();
            });
            let text = reads_during(&|| {
                let _ = rt.arena().get(id).expect("mounted").accessibility_text();
            });
            assert!(
                text >= 1,
                "{name}: the producer reads the model (the counter is live)"
            );
            let table = reads_during(&|| {
                let _ = rt
                    .arena()
                    .get(id)
                    .expect("mounted")
                    .accessibility_actions(AxActionTarget::Node);
            });
            let publish = reads_during(&|| {
                let _ = rt.publish_full_ax_tree().into_accesskit();
            });
            assert_eq!(
                table, 0,
                "{name}: building the action table runs the AX text producer ({table} full read(s); one producer \
                 run reads {text}) — the gate must be a cheap predicate"
            );
            assert_eq!(
                publish,
                node + text,
                "{name}: one publish must run the producer once (node {node} + producer {text}); it read {publish}"
            );
        }
    });
}

/// Mount a focused CodeArea over "hello world" with "にほ" composing at byte
/// 5, place an AT caret at `character` of the composed run, and return the
/// model text and the caret byte it landed on.
fn at_caret_through_the_composition(character: usize) -> (String, usize) {
    let area = code_area(GapBuffer::from("hello world".to_string())).accessibility_label("editor");
    let handle = area.handle();
    let mut h = mount(SIZE, move || area);
    let w = h.window_id();
    let id = h
        .app()
        .runtime(w)
        .unwrap()
        .root()
        .expect("the editor is the root");
    h.app_mut().runtime_mut(w).unwrap().set_focus(Some(id));
    let _ = h.tick();
    handle.set_caret(5);
    let _ = h.tick();
    let _ = h.compose("にほ", Some((6, 6)));
    let published = h
        .app()
        .runtime(w)
        .unwrap()
        .arena()
        .get(id)
        .unwrap()
        .accessibility_text()
        .expect("CodeArea publishes text");
    assert_eq!(
        published.runs[0].text, "helloにほ world",
        "precondition: the run carries the spliced preedit"
    );
    let at = AxTextPosition::new(0, character);
    queue_ax_selection(h.app_mut().runtime_mut(w).unwrap(), id, at, at);
    let _ = h.tick();
    let _ = h.tick();
    (handle.text().to_string(), handle.caret())
}

#[test]
fn an_at_caret_in_code_areas_composed_run_lands_where_the_at_put_it() {
    on_main(|| {
        // Composed run "helloにほ world": h0 e1 l2 l3 o4 に5..8 ほ8..11 ␠11 w12.
        for (character, want, why) in [
            (3, 3, "before the composition"),
            (6, 8, "inside the composition (between に and ほ)"),
            (7, 11, "at the composition's end"),
            (8, 12, "after the composition"),
        ] {
            let (text, got) = at_caret_through_the_composition(character);
            assert_eq!(
                text, "helloにほ world",
                "the AT selection commits the composition (the runtime protocol)"
            );
            assert_eq!(
                got, want,
                "AT caret at composed character {character} — {why}; landed on byte {got}"
            );
        }
    });
}
