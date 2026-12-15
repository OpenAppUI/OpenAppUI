//! PLAN §8.5 #55 — Hit-Test Replay propagation path.
//!
//! Asserts that the Hit-Test Replay pane:
//! 1. Surfaces the last N pointer events (default 50).
//! 2. Builds the propagation path by walking `widget::handle` parent
//!    spans outer-to-inner.
//! 3. Distinguishes the canonical pane (`HitTestPane`) from the
//!    audit-DT-1 promoted pane (`HitTestReplay`) — both compose over
//!    the same dispatch records.

use openapp_devtools::panes::{HitTestPane, HitTestReplay};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_HIT_TEST_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestReplay::dispatches builds propagation_path by walking widget::handle ancestors of event::dispatch records
#[test]
fn hit_test_replay_walks_widget_handle_ancestors_outer_to_inner() {
    if std::env::var("OPENAPP_DEVTOOLS_HIT_TEST_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_DEVTOOLS_HIT_TEST_REVERT=1 — hit-test replay revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // Build nested widget::handle spans:
    //   outer (widget::handle)
    //     mid (widget::handle)
    //       inner (widget::handle)
    //         event::dispatch (kind=PointerDown)
    let outer = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: outer,
        parent: None,
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 100,
    });
    let mid = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: mid,
        parent: Some(outer),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 110,
    });
    let inner = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: inner,
        parent: Some(mid),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 120,
    });
    let dispatch_fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: Some(inner),
        fields: &dispatch_fields,
        wall_time_ns: 130,
    });
    sub.on_trace(Trace::SpanExit {
        id: inner,
        duration_ns: 100,
    });
    sub.on_trace(Trace::SpanExit {
        id: mid,
        duration_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: outer,
        duration_ns: 300,
    });

    let dispatches = HitTestReplay::default().dispatches(&sub);
    assert_eq!(dispatches.len(), 1, "exactly one pointer dispatch");
    let d = &dispatches[0];
    assert_eq!(
        d.propagation_path,
        vec![outer, mid, inner],
        "propagation path walks outer→inner"
    );
    assert_eq!(d.kind.as_deref(), Some("mouse_down"));
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestReplay::dispatches, fed the PRODUCTION topology (event::dispatch SpanEnter as ANCESTOR of nested widget::handle spans), orders propagation_path outer→inner = shallower→deeper by hop-count — matching the synthesized Event branch and §15.5
#[test]
fn hit_test_replay_production_span_topology_orders_path_outer_to_inner() {
    if std::env::var("OPENAPP_DEVTOOLS_HIT_TEST_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_DEVTOOLS_HIT_TEST_REVERT=1 — hit-test replay revert active");
    }
    // PRODUCTION topology (dispatch.rs:139,287): `event::dispatch` is a
    // SPAN (SpanEnter) and the `widget::handle` spans nest UNDERNEATH it
    // (they are descendants — their parent chain reaches the dispatch
    // span). This is the INVERSE of the synthesized-Event topology the
    // tests above use. The production branch in `panes.rs` collects the
    // descendant `widget::handle`s and sorts by hop-count-to-dispatch.
    //
    //   event::dispatch (SpanEnter, kind=PointerDown)   ← dispatch root
    //     widget::handle outer   (parent=dispatch, hop=1)
    //       widget::handle mid   (parent=outer,    hop=2)
    //         widget::handle inner (parent=mid,    hop=3)
    //
    // outer→inner = shallower→deeper = ASCENDING hop-count. A descending
    // sort would yield [inner, mid, outer] — the inner→outer reversal
    // this test pins against (latent until multi-handle production paths
    // appear; single-handle paths are order-invariant).
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let dispatch = alloc_id();
    let dispatch_fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: None,
        name: "event::dispatch",
        fields: &dispatch_fields,
        wall_time_ns: 100,
    });
    let outer = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: outer,
        parent: Some(dispatch),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 110,
    });
    let mid = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: mid,
        parent: Some(outer),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 120,
    });
    let inner = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: inner,
        parent: Some(mid),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 130,
    });
    sub.on_trace(Trace::SpanExit {
        id: inner,
        duration_ns: 10,
    });
    sub.on_trace(Trace::SpanExit {
        id: mid,
        duration_ns: 30,
    });
    sub.on_trace(Trace::SpanExit {
        id: outer,
        duration_ns: 50,
    });
    sub.on_trace(Trace::SpanExit {
        id: dispatch,
        duration_ns: 70,
    });

    let dispatches = HitTestReplay::default().dispatches(&sub);
    assert_eq!(dispatches.len(), 1, "exactly one pointer dispatch");
    let d = &dispatches[0];
    assert_eq!(
        d.propagation_path,
        vec![outer, mid, inner],
        "production-topology propagation path must order outer→inner \
         (shallower→deeper hop-count): outer={outer:?} mid={mid:?} \
         inner={inner:?}; got {:?}. A descending sort would reverse this \
         to inner→outer.",
        d.propagation_path
    );
    assert_eq!(d.kind.as_deref(), Some("mouse_down"));
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=HitTestPane::dispatches and HitTestReplay::dispatches return byte-identical results (audit-DT-1 promotion preserves canonical behavior)
#[test]
fn canonical_and_audit_pane_emit_same_dispatch_path() {
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let handle = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handle,
        parent: None,
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 1,
    });
    let f: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: Some(handle),
        fields: &f,
        wall_time_ns: 2,
    });
    sub.on_trace(Trace::SpanExit {
        id: handle,
        duration_ns: 1,
    });

    let canonical = HitTestPane::default().dispatches(&sub);
    let audit = HitTestReplay::default().dispatches(&sub);
    assert_eq!(canonical.len(), audit.len(), "same dispatch count");
    assert_eq!(canonical[0].propagation_path, audit[0].propagation_path);
    assert_eq!(canonical[0].kind, audit[0].kind);
}

#[test]
fn lower_e_hit_test_accepts_canonical_ui_event_names() {
    let mut sub = DevToolsSubscriber::with_capacity(20);
    let event = openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::Point::new(12.0, 34.0),
        button: openapp_platform::MouseButton::Left,
        modifiers: openapp_platform::Modifiers::NONE,
        click_count: 1,
    }
    .build();
    let point = event.position().unwrap();
    let fields: [Field<'_>; 3] = [
        ("kind", FieldValue::Str(event.kind())),
        ("pos_x", FieldValue::F64(f64::from(point.x))),
        ("pos_y", FieldValue::F64(f64::from(point.y))),
    ];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        fields: &fields,
        parent: None,
        wall_time_ns: 100,
    });
    let dispatches = HitTestPane::default().dispatches(&sub);
    assert_eq!(dispatches.len(), 1);
    assert_eq!(dispatches[0].kind.as_deref(), Some("mouse_down"));
    assert_eq!(dispatches[0].click_point, Some(point));
}
