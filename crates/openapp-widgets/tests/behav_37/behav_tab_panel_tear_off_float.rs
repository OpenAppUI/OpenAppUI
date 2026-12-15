//! Tear-off (WIDGETS.md §A.1.7) — BEHAVIORAL acceptance witness for the
//! `TabPanel` `.detachable(true)` tab tear-off wired onto the drag substrate
//! (the `DockArea` float precedent, `tests/dock_float_and_rearrange.rs`).
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! The HEADLINE observable is a **drag-driven LAYOUT MUTATION**, not a trace:
//! a real `MouseDown → MouseMove(threshold-cross) → MouseUp` sequence routed
//! through the PRODUCTION `Runtime::dispatch_event` pipeline (the P4.7-fix1
//! pending-drag arm → the registered `TabTearPayload<T>` snapshot → the
//! runtime mouse-arm ERASED Drop translation → the registered
//! `register_drop_targets` handler) must push the torn tab's value into the
//! panel's `detached` set, so that after re-solving:
//!
//!   * `tab_tear_off_detaches_body_into_float` — the torn tab's body LEAVES
//!     the content box and its resolved arena rect becomes the deterministic
//!     FLOAT rect (read from `bounds_for_test_support`, the exact
//!     band-aid-immune observable the dock tear witness reads); the
//!     NEXT live tab's body takes over the content box; the caller-bound
//!     selection `Signal` auto-moved to that live tab; `on_detach` fired
//!     with the torn value.
//!   * `tear_release_on_bar_band_is_noop` — the SAME drag released back onto
//!     the bar band is rejected by the tear-zone `can_accept` gate: nothing
//!     detaches, no rect moves, the selection and `on_detach` spy are
//!     untouched (the drop-walk REFUSED path carries the payload past the
//!     panel and it drops unconsumed).
//!
//! This is a REAL signal-write → re-solve driven END-TO-END from raw mouse
//! events. The ONE shimmed step is press→header resolution
//! (`arm_tear_for_test`): the header hit-test needs paint-cached header
//! rects and this witness runs the paint-less layout harness (the dock
//! witness's shape); the arming path itself is covered by the widget-level
//! `behav_tab_panel_tear_semantics.rs` MouseDown witnesses against REAL
//! painted header rects.
//!
//! # AP#18 revert-replay
//!
//! Reverting the drop handler's `perform_detach` mutation (make the
//! registered `on_drop` a no-op) re-REDs the moved-rect assertion — the torn
//! body's resolved arena rect stays the content box. Reverting the
//! `can_accept` bar-band rejection re-REDs the no-op witness (the bar-band
//! release would detach). Reverting the `children()` float emit or the
//! `structural_placement` float stamp re-REDs the float-rect assertion (the
//! detached body would stop resolving anywhere).
//!
//! # Public-surface guards (source-presence — pin BOTH re-export sites)
//!
//! Per the planning doctrine, the new tear symbols (`TabTearPayload`,
//! `TabTearToken`) must be re-exported at the `openapp-widgets` crate root
//! AND inside the EXTRACTED umbrella `pub mod prelude { … }` body — plus a
//! mechanism guard pinning the registration tokens so a band-aid that keeps
//! the types but severs the arena registration cannot false-green.
//!
//! DO NOT delete, #[ignore], or weaken/invert this test. AP#15 acceptance
//! witness for the WIDGETS.md §A.1.7 tear-off wave.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::fs;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{tab_panel, TabPanel, TabPosition};

use common::{on_main, test_box};

/// The bar thickness `TabPanel` reserves (WIDGETS.md §27 visual constant) —
/// the tear witness derives its bar-band vs. tear-zone drop points from it.
/// The Top tab bar band: the Body label's R15 line box + 18, never under 32
/// (`tab_panel.rs` `tab_row_thickness`).
fn bar() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Borrow the mounted `TabPanel<u32>` back from the arena (the
/// `live_document_field` `&dyn Widget → &dyn Any` upcast idiom).
fn with_panel<R>(runtime: &Runtime, id: WidgetId, f: impl FnOnce(&TabPanel<u32>) -> R) -> R {
    let arena = runtime.arena();
    let widget = arena.get(id).expect("TabPanel root must be in the arena");
    let panel = (widget as &dyn std::any::Any)
        .downcast_ref::<TabPanel<u32>>()
        .expect("arena root is the mounted TabPanel<u32>");
    f(panel)
}

/// Read a tab body's resolved arena rect (the band-aid-immune observable —
/// the dock `panel_rect` idiom).
fn body_rect(runtime: &Runtime, panel_id: WidgetId, idx: usize) -> Rect {
    let node = TabPanel::<u32>::body_node_id_for_test_support(runtime, panel_id, idx)
        .expect("TabPanel must record a WidgetId for each registered tab body");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed tab body must have a resolved arena rect")
}

/// Mount a two-tab detachable panel as the runtime root: returns the
/// runtime, the panel's arena id, the caller-bound selection `Signal`, and
/// the `detached()` spy cell.
fn mount_detachable(window_raw: u64) -> (Runtime, WidgetId, Signal<u32>, Rc<Cell<Option<u32>>>) {
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).unwrap());
    let mut runtime = Runtime::new(window);
    let (panel, selected, spy) = runtime.scope_run(|| {
        let selected = Signal::new(0_u32);
        let spy = Rc::new(Cell::new(None::<u32>));
        let spy_in = Rc::clone(&spy);
        let panel = tab_panel(selected.clone())
            .position(TabPosition::Top)
            .detachable(true)
            .tab(0_u32, "Alpha", test_box(50.0, 50.0))
            .tab(1_u32, "Bravo", test_box(50.0, 50.0));
        // Owner ruling #1: the detach is the `detached()` one-shot; the
        // subscription is persisted into the runtime's scope.
        panel.detached().listen(move |v| spy_in.set(Some(*v)));
        (panel, selected, spy)
    });
    let (panel_id, _h) = runtime.insert_dyn_scoped(Box::new(panel));
    runtime.set_root(panel_id);
    runtime.layout(VIEWPORT);
    (runtime, panel_id, selected, spy)
}

/// Two rects differ materially on any origin/size axis (>1 logical px).
fn moved(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() > 1.0
        || (a.origin.y - b.origin.y).abs() > 1.0
        || (a.size.width - b.size.width).abs() > 1.0
        || (a.size.height - b.size.height).abs() > 1.0
}

// ── HEADLINE behavioral witness: tear-off into the float layer ─────────────
#[test]
fn tab_tear_off_detaches_body_into_float() {
    on_main(|| {
        let (mut runtime, panel_id, selected, spy) = mount_detachable(0xA1_7E_A2_01);

        // Premise: tab 0's body occupies the content box (below the Top bar
        // band) — the docked placement the tear must move it off.
        let docked = body_rect(&runtime, panel_id, 0);
        assert!(
            (docked.origin.y - bar()).abs() < 1.0,
            "premise: the active tab body starts at the content box (below \
             the {}px bar band), got {docked:?}",
            bar()
        );

        // Production drag lifecycle from raw mouse events: press on the bar,
        // arm tab 0 (the one shimmed step — see the module doc), cross the
        // 4-px threshold, release over the CONTENT region (the tear zone).
        // The drop point is derived from the panel's own solved frame so the
        // witness holds under intrinsic-size changes.
        let frame = runtime
            .bounds_for_test_support()
            .get(panel_id)
            .expect("root panel has a resolved rect");
        let drop: openapp_geo::Point = openapp_geo::space::Point::new(
            frame.origin.x + frame.size.width * 0.5,
            frame.origin.y + bar() + (frame.size.height - bar()) * 0.5,
        );
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + 10.0;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        with_panel(&runtime, panel_id, |p| p.arm_tear_for_test(0));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = drop.x;
            let __w606_input_1 = drop.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = drop.x;
            let __w606_input_1 = drop.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });

        // Apply the drop handler's pending signal writes, then re-solve so
        // the panel re-reads `detached` in `structural_placement`.
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // THE WITNESS (band-aid-immune): the torn tab's resolved arena rect
        // MOVED off the content box into the float placement. A no-op drop
        // handler (the AP#18 revert) leaves it docked ⇒ RED.
        let floated = body_rect(&runtime, panel_id, 0);
        assert!(
            moved(floated, docked),
            "tearing tab 0 out must MOVE its resolved arena rect off the \
             content box into the float layer, but it was unchanged \
             ({docked:?} → {floated:?})"
        );
        assert!(
            floated.size.width < docked.size.width - 1.0,
            "the float rect is materially narrower than the content box \
             (TEAR_FLOAT_FRACTION), got content {docked:?} → float {floated:?}"
        );

        // The torn value is recorded, the on_detach callback fired with it.
        with_panel(&runtime, panel_id, |p| {
            assert_eq!(
                p.detached_values_for_test(),
                vec![0_u32],
                "the torn tab's value must join the detached set"
            );
        });
        let _ = runtime.flush_signals(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            spy.get(),
            Some(0_u32),
            "`detached` must fire with the torn tab's value"
        );

        // Selection auto-move: the torn tab WAS selected, so the bound
        // Signal moved to the first live tab (tab 1) and tab 1's body now
        // occupies the content box the torn body vacated.
        assert_eq!(
            selected.peek(),
            1_u32,
            "tearing the SELECTED tab must auto-move the bound selection to \
             the first live tab (the content pane must not silently blank)"
        );
        let promoted = body_rect(&runtime, panel_id, 1);
        // The panel HUGS (no declared width), and the hug floor is the
        // ON-BAR strip's natural extent (the hug-overflow fix, chip
        // task_a9682f5c) — tearing a tab out shrinks the strip, so the panel
        // legitimately RE-HUGS narrower. The mechanic this witness pins is
        // "the promoted body fills the panel's CURRENT content box" (docked,
        // not floating), not "the box width is invariant across the tear".
        assert_eq!(
            promoted.origin, docked.origin,
            "the next live tab's body must occupy the DOCKED content position \
             the torn body vacated (not the float layer), got {promoted:?}"
        );
        assert!(
            promoted.size.height >= docked.size.height - 1.0,
            "the promoted body keeps the full content height, got {promoted:?} \
             vs pre-tear {docked:?}"
        );
        assert!(
            promoted.size.width > floated.size.width + 1.0,
            "the promoted body is a DOCKED pane, materially wider than the \
             torn tab's float rect ({floated:?}), got {promoted:?}"
        );
    });
}

// ── The tear-zone gate: a release back onto the bar band is a no-op ────────
#[test]
fn tear_release_on_bar_band_is_noop() {
    on_main(|| {
        let (mut runtime, panel_id, selected, spy) = mount_detachable(0xA1_7E_A2_02);
        let docked = body_rect(&runtime, panel_id, 0);
        let frame = runtime
            .bounds_for_test_support()
            .get(panel_id)
            .expect("root panel has a resolved rect");

        // Press on the bar, arm, cross the threshold INTO the content
        // region… then release back ON the bar band. `can_accept` must
        // reject (the bar is not the tear zone) and nothing may change.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + 10.0;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        with_panel(&runtime, panel_id, |p| p.arm_tear_for_test(0));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + frame.size.width * 0.5;
            let __w606_input_1 = frame.origin.y + bar() + 20.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = frame.origin.x + frame.size.width * 0.5;
            let __w606_input_1 = frame.origin.y + 10.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = body_rect(&runtime, panel_id, 0);
        assert!(
            !moved(after, docked),
            "a tear released on the BAR BAND must not detach — the body's \
             resolved rect must stay the content box ({docked:?} → {after:?})"
        );
        with_panel(&runtime, panel_id, |p| {
            assert!(
                p.detached_values_for_test().is_empty(),
                "no value may join the detached set on a bar-band release"
            );
        });
        assert_eq!(selected.peek(), 0_u32, "selection must be untouched");
        let _ = runtime.flush_signals(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(spy.get(), None, "`detached` must not fire");
    });
}

// ── Public-surface guards (source-presence; pin BOTH re-export sites) ───────
//
// Mirrors `tests/dock_float_and_rearrange.rs` — comment-stripped so a
// doc-comment occurrence cannot false-green, prelude body EXTRACTED so a
// crate-root-only re-export cannot satisfy the prelude guard.

/// Read a workspace-relative source file, returning `""` if absent.
fn read_workspace_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push_str("/../../");
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc/comment occurrence can not
/// false-green a source-presence guard (the AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt
/// wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Slice the body of the umbrella `pub mod prelude { … }` block out of
/// `crates/openapp/src/lib.rs` (comment-stripped, normalized).
fn umbrella_prelude_body() -> String {
    let lib = normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp/src/lib.rs",
    )));
    let Some(open) = lib.find("pub mod prelude {") else {
        return String::new();
    };
    let after = &lib[open + "pub mod prelude {".len()..];
    let mut depth = 1_usize;
    let mut end = after.len();
    for (idx, ch) in after.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    after[..end].to_string()
}

// SOURCE-PRESENCE (a): the tear symbols are re-exported at the
// `openapp-widgets` CRATE ROOT.
#[test]
fn tear_symbols_reexported_at_widgets_crate_root() {
    let src = normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp-widgets/src/lib.rs",
    )));
    for sym in ["TabTearPayload", "TabTearToken"] {
        assert!(
            src.contains(sym),
            "the §A.1.7 tear-off wave requires `{sym}` re-exported at the \
             `openapp-widgets` crate root (beside `pub use tab_panel::{{…}}`) \
             — checked comment-stripped."
        );
    }
}

// SOURCE-PRESENCE (b): the tear symbols ALSO appear inside the EXTRACTED
// umbrella `pub mod prelude` body.
#[test]
fn tear_symbols_reexported_in_umbrella_prelude_body() {
    let body = umbrella_prelude_body();
    assert!(
        !body.is_empty(),
        "could not locate the `pub mod prelude {{ … }}` block in \
         crates/openapp/src/lib.rs"
    );
    for sym in ["TabTearPayload", "TabTearToken"] {
        assert!(
            body.contains(sym),
            "the §A.1.7 tear-off wave requires `{sym}` re-exported INSIDE the \
             umbrella `pub mod prelude` block (Doctrine rule 9 — reachability \
             is BOTH crates); a crate-root-only re-export does not satisfy \
             this."
        );
    }
}

// SOURCE-PRESENCE (c): the drag-substrate REGISTRATION mechanism is live in
// `tab_panel.rs` — a band-aid that keeps the payload types but severs the
// arena registration (or the shared detach mutation) re-REDs this guard.
#[test]
fn tear_registration_mechanism_present_in_tab_panel_source() {
    // There is one typed source declaration and one typed reception; both
    // routes consume them.
    let file = syn::parse_file(&read_workspace_src(
        "crates/openapp-widgets/src/tab_panel.rs",
    ))
    .unwrap();
    struct Wiring {
        sources: usize,
        drops: usize,
        payloads: usize,
        helpers: Vec<String>,
    }
    impl<'a> syn::visit::Visit<'a> for Wiring {
        fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
            if let syn::Expr::Path(p) = &*c.func {
                if p.path.segments.last().is_some_and(|s| s.ident == "new") {
                    self.sources +=
                        usize::from(p.path.segments.iter().any(|s| s.ident == "DragSourceDecl"));
                    self.drops +=
                        usize::from(p.path.segments.iter().any(|s| s.ident == "DropDecl"));
                }
            }
            syn::visit::visit_expr_call(self, c);
        }
        fn visit_expr_struct(&mut self, e: &'a syn::ExprStruct) {
            self.payloads += usize::from(
                e.path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "TabTearPayload"),
            );
            syn::visit::visit_expr_struct(self, e);
        }
        fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
            self.helpers.push(f.sig.ident.to_string());
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            self.helpers.push(f.sig.ident.to_string());
            syn::visit::visit_impl_item_fn(self, f);
        }
    }
    let mut wiring = Wiring {
        sources: 0,
        drops: 0,
        payloads: 0,
        helpers: Vec::new(),
    };
    syn::visit::Visit::visit_file(&mut wiring, &file);
    assert_eq!((wiring.sources, wiring.drops), (1, 1));
    assert!(
        wiring.payloads > 0,
        "typed tear payload is actually constructed"
    );
    for helper in ["perform_detach", "in_bar_band", "tear_float_rect"] {
        assert!(
            wiring.helpers.iter().any(|h| h == helper),
            "missing tear mechanism {helper}"
        );
    }
}
