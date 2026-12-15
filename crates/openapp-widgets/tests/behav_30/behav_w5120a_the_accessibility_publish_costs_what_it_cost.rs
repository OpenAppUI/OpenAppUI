//! **The accessibility publish costs what it cost** (card `w5-120a`, the cost
//! gate).
//!
//! w5-120a runs `accessibility()` / `accessibility_items()` under a tracking
//! scope (tag `AccessibilityOnly`), so a signal read there becomes an edge
//! that republishes the widget's node. The keystroke path was made cheap by a
//! lazy publish (the paged-keystroke work: 134 ms → about 3 ms), and a list
//! publishes only what changed. Tracking must not undo either. These legs pin
//! the WORK — updates and nodes forwarded to the platform adapter, the node
//! ids, the list's signal edges — measured on the base before the card
//! (7d61e4c55 + w5-120b):
//!
//! - 20 keystrokes into a TextField, a CodeArea and a RichDocArea, each alone
//!   and beside a named 20-row ListView: 20 updates, 40 nodes (2.00 per
//!   keystroke: the editor and its text run), the same two node ids every
//!   time; the neighbouring list republishes NOTHING;
//! - an editor whose `accessibility()` reads its own text signal with `get()`
//!   (a probe): one update per keystroke — the tracked edge and the editor's
//!   own layout mark land on ONE republish;
//! - a named 1000-row list with a selection: an idle frame forwards 0 nodes,
//!   a selection flip 21 (the container and its 20 published visible rows), and
//!   its signal edges never grow with rows (20, 1000, 5000). The fix adds
//!   exactly its accessibility edges (tag `AccessibilityOnly`), named below.
//!
//! GREEN on the base; the fix keeps it green (the report shows the gate
//! unchanged across the fix commit).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widget::Sizable as _;
use openapp_widgets::Accessible as _;
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_model::{Selection, VecModel};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{FieldTag, Signal, SignalId, SignalRuntime, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{code_area, column, list_view, rich_doc_area, text_field, ListView};

use crate::common::on_main;

const VP: Size = Size {
    width: 640.0,
    height: 480.0,
};
const KEYSTROKES: usize = 20;

/// The platform adapter's side: every forwarded tree update.
struct Rec(Rc<RefCell<Vec<accesskit::TreeUpdate>>>);
impl openapp_widget::AdapterBackendSeal for Rec {}
impl AdapterBackend for Rec {
    fn update_if_active(&self, u: openapp_widget::AxTreeUpdate) {
        let u = u.into_accesskit();
        self.0.borrow_mut().push(u);
    }
}

/// A list row with no accessibility of its own.
struct Leaf;
impl openapp_widget::Renderable for Leaf {
    fn paint(
        &self,
        _c: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 18.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// A probe editor: typing appends to its text signal; its layout reads the
/// text and grows with it (10 px a character), so a keystroke relays it out
/// and moves its bounds — the layout path marks its accessibility, as an
/// editor that grows with its text is marked; its `accessibility()` reads the
/// SAME signal with `get()`. (Mounted in a column: a root takes the viewport's
/// tight size, its bounds would not move, and the post-layout retraction would
/// drop the mark.)
struct ProbeEditor {
    text: Signal<String>,
}
impl openapp_widget::Renderable for ProbeEditor {
    fn paint(
        &self,
        _c: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ProbeEditor {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0 + 10.0 * self.text.get().len() as f32,
            height: 18.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ProbeEditor"
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::TextInput { text } = event {
            self.text.update(|s| s.push_str(text));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::TextField)
                .with_name(Some("probe".to_owned()))
                .with_value(Some(self.text.get())),
        )
    }
}

fn list(n: usize) -> ListView<VecModel<String>, Leaf, String> {
    let sel = Signal::new(Selection::default());
    list_view(
        VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>()),
        |_: &String, _| Leaf,
    )
    .selection(sel, |s: &String| s.clone())
    .accessibility_label("rows")
}

fn frame(rt: &mut Runtime, ev: &[UiEvent]) {
    let mut p = MockPainter::new();
    rt.tick(ev, VP, &mut p as &mut dyn Painter);
}

fn wire(rt: &mut Runtime) -> Rc<RefCell<Vec<accesskit::TreeUpdate>>> {
    let u = Rc::new(RefCell::new(Vec::new()));
    let router = Arc::new(register_action_handler(|_r| {}));
    rt.set_adapter_handle(AdapterHandle::new(Box::new(Rec(Rc::clone(&u))), router));
    u
}

/// (updates, nodes, distinct node ids) forwarded over [`KEYSTROKES`]
/// keystrokes into the first focusable widget of `build`.
fn keystrokes(
    build: impl FnOnce() -> Box<dyn Widget>,
) -> (usize, usize, std::collections::BTreeSet<u64>) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5120A).unwrap()));
    let root = rt.scope_run(build);
    let root = rt.insert_dyn_scoped(root).0;
    rt.set_root(root);
    let u = wire(&mut rt);
    frame(&mut rt, &[]);
    frame(
        &mut rt,
        &[{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        }],
    );
    frame(&mut rt, &[]);
    u.borrow_mut().clear();
    let (mut updates, mut nodes, mut ids) = (0usize, 0usize, std::collections::BTreeSet::new());
    for i in 0..KEYSTROKES {
        frame(
            &mut rt,
            &[openapp_platform::input_recipe::TextInput {
                text: ((b'a' + (i % 26) as u8) as char).to_string(),
            }
            .build()],
        );
        for g in u.borrow_mut().drain(..) {
            updates += 1;
            nodes += g.nodes.len();
            ids.extend(g.nodes.iter().map(|(id, _)| id.0));
        }
    }
    (updates, nodes, ids)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=WORK — a keystroke into a TextField, a CodeArea or a RichDocArea (alone, and beside a named 20-row ListView) forwards one accessibility update of two nodes (the editor and its text run, the same ids every keystroke); the neighbouring list republishes nothing
#[test]
fn a_keystroke_publishes_the_editor_and_its_text_run_and_nothing_else() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut failures = Vec::new();
            type Build = fn() -> Box<dyn Widget>;
            let legs: [(&str, Build); 6] = [
                ("TextField", || Box::new(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build())),
                ("CodeArea", || Box::new(code_area(openapp_text::GapBuffer::new()))),
                ("RichDocArea", || Box::new(rich_doc_area())),
                ("TextField beside a list", || {
                    Box::new(column().child(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build()).child(list(20)))
                }),
                ("CodeArea beside a list", || Box::new(column().child(code_area(openapp_text::GapBuffer::new()).min_height(40.0)).child(list(20)))),
                ("RichDocArea beside a list", || Box::new(column().child(rich_doc_area().min_height(40.0)).child(list(20)))),
            ];
            for (name, build) in legs {
                let (updates, nodes, ids) = keystrokes(build);
                if updates != KEYSTROKES || nodes != 2 * KEYSTROKES || ids.len() != 2 {
                    failures.push(format!(
                        "{name}: {KEYSTROKES} keystrokes forwarded {updates} updates, {nodes} nodes, {} distinct ids {ids:?} \
                         — want {KEYSTROKES} updates, {} nodes, 2 ids (the base)",
                        ids.len(),
                        2 * KEYSTROKES
                    ));
                }
            }
            assert!(failures.is_empty(), "[w5-120a cost gate: keystroke]\n{}", failures.join("\n"));
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=WORK — an editor whose accessibility() reads its own text signal with get() forwards one update of one node per keystroke: the tracked accessibility edge and the editor's own layout mark land on one republish
#[test]
fn an_editor_reading_its_own_text_in_accessibility_publishes_once_per_keystroke() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (updates, nodes, ids) = keystrokes(|| Box::new(column().child(ProbeEditor { text: Signal::new(String::new()) })));
            assert!(
                updates == KEYSTROKES && nodes == KEYSTROKES && ids.len() == 1,
                "[w5-120a cost gate: own text] {KEYSTROKES} keystrokes forwarded {updates} updates, {nodes} nodes, ids {ids:?} \
                 — want one update of the one probe node per keystroke"
            );
        });
    });
}

/// A named `n`-row list with a selection, activated like an assistive client
/// does (the full tree is built once — the publish that registers every
/// accessibility read), then an idle frame and a selection flip. Returns
/// (nodes forwarded idle, nodes forwarded by the flip, the list's edges, the
/// handles the edges are named by).
type Edges = Vec<(SignalId, FieldTag)>;

fn list_leg(raw: u64, n: usize) -> (usize, usize, Edges, Vec<(SignalId, &'static str)>) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let sel = Signal::new(Selection::default());
    let lv: ListView<VecModel<String>, Leaf, String> = list_view(
        VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>()),
        |_: &String, _| Leaf,
    )
    .selection(sel.clone(), |s: &String| s.clone())
    .accessibility_label("rows");
    let c = lv.controller().clone();
    let id: WidgetId = rt.insert_dyn_scoped(Box::new(lv)).0;
    rt.set_root(id);
    let u = wire(&mut rt);
    frame(&mut rt, &[]);
    let _activation = rt.publish_full_ax_tree().into_accesskit();
    u.borrow_mut().clear();
    frame(&mut rt, &[]);
    let idle: usize = u.borrow_mut().drain(..).map(|g| g.nodes.len()).sum();
    sel.update(|s| s.click("row 3".to_string()));
    frame(&mut rt, &[]);
    let flip: usize = u.borrow_mut().drain(..).map(|g| g.nodes.len()).sum();
    let names = vec![
        (
            openapp_i18n::strings_locale_signal()
                .expect("a locale service")
                .id(),
            "the strings locale",
        ),
        (
            openapp_i18n::format_locale_signal()
                .expect("a locale service")
                .id(),
            "the format locale",
        ),
        (sel.id(), "the selection"),
        (c.offset_signal().id(), "the scroll offset"),
        (c.content_size_signal().id(), "the content size"),
        (c.viewport_size_signal().id(), "the viewport size"),
        // Card `w3-24` — the rows' pitch is their type × the density, the type
        // under the reading scale: a text-scale change re-lays the rows.
        (
            openapp_style::AccessibilityPreferences::signal().id(),
            "the reading scale",
        ),
    ];
    (
        idle,
        flip,
        SignalRuntime::widget_edges_for(Some(raw), id),
        names,
    )
}

fn is_ax(t: &FieldTag) -> bool {
    *t == FieldTag::AccessibilityOnly
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=WORK — a named 1000-row list with a selection forwards 0 nodes on an idle frame and 21 on a selection flip (the container and its 20 published visible rows); its accessibility edges are the same at 20, 1000 and 5000 rows and its edges the same at 1000 and 5000 (never growing with rows); the tracked publish adds exactly seven accessibility edges — the strings and format locales, the scroll offset, two signals the list already paints from, two it reads only to publish — and changes no paint or layout edge
#[test]
fn a_long_list_publishes_nothing_idle_and_its_edges_do_not_grow_with_rows() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let _svc = openapp_i18n::install_locale_service(openapp_geo::Locale::EN_US);
            let mut failures = Vec::new();
            let (idle, flip, edges, names) = list_leg(0x5120B, 1000);
            let (_, _, edges_20, _) = list_leg(0x5120E, 20);
            let (_, _, edges_5000, _) = list_leg(0x5120F, 5000);
            // The flip forwards exactly the container and the published visible
            // rows: 1 + 20.
            if idle != 0 || flip != 21 {
                failures.push(format!(
                    "1000 rows: an idle frame forwarded {idle} nodes (want 0), a selection flip {flip} (want 21)"
                ));
            }
            // The invariant is that nothing grows with rows; the reads the tracked
            // publish adds are named and pinned exactly below.
            let ax = |e: &[(SignalId, FieldTag)]| e.iter().filter(|(_, t)| is_ax(t)).count();
            if ax(&edges_20) != ax(&edges) || ax(&edges_5000) != ax(&edges) || edges_5000.len() != edges.len() {
                failures.push(format!(
                    "the edges grow with rows: accessibility edges {} / {} / {} at 20 / 1000 / 5000 rows, \
                     all edges {} / {} at 1000 / 5000",
                    ax(&edges_20),
                    ax(&edges),
                    ax(&edges_5000),
                    edges.len(),
                    edges_5000.len()
                ));
            }
            let name = |s: &SignalId| names.iter().find(|(i, _)| i == s).map(|(_, n)| *n);
            let painted: Vec<SignalId> = edges.iter().filter(|(_, t)| !is_ax(t)).map(|(s, _)| *s).collect();
            let ax_named: Vec<&str> = edges.iter().filter(|(s, t)| is_ax(t) && name(s).is_some()).map(|(s, _)| name(s).unwrap()).collect();
            let ax_painted = edges.iter().filter(|(s, t)| is_ax(t) && name(s).is_none() && painted.contains(s)).count();
            let ax_only = edges.iter().filter(|(s, t)| is_ax(t) && name(s).is_none() && !painted.contains(s)).count();
            let mut want_named = vec!["the strings locale", "the format locale", "the scroll offset"];
            let mut got_named = ax_named.clone();
            want_named.sort_unstable();
            got_named.sort_unstable();
            if got_named != want_named || ax_painted != 2 || ax_only != 2 || ax(&edges) != 7 {
                failures.push(format!(
                    "1000 rows: the accessibility edges are {got_named:?} + {ax_painted} on signals the list also paints \
                     from + {ax_only} read only to publish ({} in all) — want {want_named:?} + 2 (the model's read \
                     channels: row count and row content) + 2 = 7",
                    ax(&edges)
                ));
            }
            let mut base: Vec<String> = edges
                .iter()
                .filter(|(_, t)| !is_ax(t))
                .map(|(s, t)| format!("{}:{t:?}", name(s).unwrap_or("a model channel")))
                .collect();
            let mut want_base = [
                "a model channel:LayoutAffecting",
                // Card `w6-05b2-i` — the rows are mounted nodes. The list's
                // layout reads its BAND GATE (a memo: a key entered or left
                // the band) and the model's CONTENT channel (an item changed
                // under a mounted key: the band is minted again); and since
                // the runtime translates and clips the rows, the viewport's
                // published mapping reads the extents and the layout
                // direction. None grows with rows.
                "a model channel:LayoutAffecting",
                "a model channel:LayoutAffecting",
                "a model channel:PaintOnly",
                // The published scroll mapping reads the extents and the
                // offset content-scoped: a scroll moves content and marks no
                // node paint-dirty (the runtime moves or repaints the
                // pixels). The list's own paint still reads the offset to
                // choose its rows, so that edge stays a paint edge.
                "the content size:ContentScoped",
                "the viewport size:ContentScoped",
                "the scroll offset:ContentScoped",
                "a model channel:PaintOnly",
                "a model channel:PaintOnly",
                "the selection:PaintOnly",
                "the scroll offset:PaintOnly",
                // Card `w3-24`: the row pitch is the row type (under the
                // reading scale) × the density, so layout and paint read the
                // reading scale once each.
                "the reading scale:LayoutAffecting",
                "the reading scale:PaintOnly",
            ];
            // This cost gate pins which reads exist and their multiplicities;
            // preparation may register the same extent reads before painting.
            // Sort both vectors, never deduplicate (the two model paint edges
            // remain two separately required occurrences).
            base.sort_unstable();
            want_base.sort_unstable();
            if base != want_base {
                failures.push(format!("1000 rows: the paint and layout edges are {base:?}, want the base {want_base:?}"));
            }
            assert!(failures.is_empty(), "[w5-120a cost gate: list]\n{}", failures.join("\n"));
        });
    });
}
