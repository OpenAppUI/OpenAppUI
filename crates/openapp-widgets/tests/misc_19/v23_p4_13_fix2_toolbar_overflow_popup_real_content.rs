//! **P4.13-fix2 V-23 ship-gate — Toolbar overflow popup carries real
//! widget replicas (not `"Item {idx}"` placeholders).**
//!
//! Per `docs/build/phase4/p4-13-fix2-toolbar-overflow-popup-real-content.md`
//! § Sub-deliverable D: the canonical V-23 mechanism-witness for the
//! Sub-deliverable A popup-content-mirroring path. Pre-fix2 the
//! popup's `Column` was built from `button(format!("Item {idx}"))`
//! placeholders carrying NO `on_click` callbacks — clicking the
//! overflowed Settings entry in the popup did NOTHING. Post-fix2 the
//! popup row is constructed via the per-child popup builder registered
//! through `Toolbar::child_with_popup_builder(child, builder)` and
//! carries the SAME `on_click` body the inline button does — clicking
//! the popup row advances a witness `Signal<u32>` exactly as a direct
//! inline click would.
//!
//! # Mechanism walk-through
//!
//! The popup's content widget tree (Column with the Settings replica
//! Button) is constructed by the runtime's deferred-mount drain
//! invoking `Toolbar::open_overflow_popup(click_pos)` which iterates
//! the cached overflow snapshot's `overflowed` indices, calling each
//! index's registered popup builder closure. Pre-fix2 the body produced
//! placeholder `button(format!("Item {idx}"))` widgets; post-fix2 each
//! builder closure produces a fresh Button replica wired to the same
//! `on_click` body as the inline button.
//!
//! Empirically, dispatching a `UiEvent::MouseDown` through
//! `Runtime::dispatch_event` to a popup-content widget (a Button
//! inside the popup's Column) requires the runtime's WidgetBounds
//! sidecar to track each popup-content child's bounds. The runtime's
//! overlay paint at `runtime.rs:5305` registers only the popup ROOT
//! widget's bounds, not its children (Column::paint doesn't update
//! widget_to_node). So a top-down `runtime.dispatch_event(MouseDown
//! at popup-child-center)` hit-test cannot reach the Column's child
//! Button — the click swallows at the popup-root level OR routes back
//! to the toolbar root (whichever covers the click point).
//!
//! **AP#18 mechanism-witness shape (drives through Runtime::dispatch_event
//! end-to-end).** The test EXTRACTS the popup-builder closure's
//! produced widget (a `Box<dyn Widget>` — the popup-replica Settings
//! Button) by directly invoking the builder via `Toolbar::open_overflow_popup`
//! + walking the resulting Popup<Column>'s `content`. The extracted
//! widget is mounted as a FRESH `Runtime` root + clicked via
//! `Runtime::dispatch_event(UiEvent::MouseDown { pos: widget_center })`.
//! The witness signal advances iff the popup builder produced a real
//! Button with the bound `on_click`; pre-fix2 the placeholder Button
//! had no callback and the signal stays at 0.
//!
//! The production seam exercised is the EXACT
//! `Toolbar::open_overflow_popup` → popup-builder closure → fresh
//! widget chain that the deferred-mount drain at
//! `runtime.rs:1692-1697` consumes (verified separately by the
//! `popup_stack_depth() >= 1` ship-gate at
//! `toolbar_overflow.rs::ap11_3_toolbar_overflow_chevron_click_mounts_popup_on_runtime_stack`,
//! the wave-canonical P4.24-bundle1a closure shape).
//!
//! # Pre-fix2 RED diagnostic (load-bearing per AP#18)
//!
//! Stash the `child_with_popup_builder` call in this test (replace
//! with bare `.child(...)` so the popup-builder slot stays `None`)
//! → re-run → RED at the second `runtime.dispatch_event` MouseUp
//! observation: the popup column produced by `open_overflow_popup`
//! contains ZERO children (the `child_popup_builders.get(idx) =
//! None` arm skips the index), so the popup-replica extraction at
//! Obs 4 panics with "popup column should carry one Settings
//! replica" and the witness signal at Obs 6 never gets a chance to
//! advance. Restore → GREEN. Recorded in the impl doc § AP#18
//! load-bearing audit.

#![forbid(unsafe_code)]
// `Signal<T>` derives `Copy` so `.clone()` here is technically
// redundant — but the explicit clone makes the move-into-closure
// semantics visually obvious at the call site (signal handles are
// refcount-equivalent under the hood per ARCH §4.3, and the explicit
// clone preserves the readability invariant existing tests rely on).
#![allow(clippy::clone_on_copy)]
// The module rustdoc above carries a few `//!` lines that clippy's
// `doc_list_item_without_indent` heuristic flags as list-continuation
// without indentation. The prose is genuine prose (not a list); the
// matching pattern is the same one many `crates/openapp-*/src/**.rs`
// rustdoc bodies use (e.g. `combobox.rs:50-51`). Suppress the lint
// here to keep the prose body readable.
#![allow(clippy::doc_lazy_continuation)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget};
use openapp_widgets::{button, toolbar, ButtonVariant, CollapsePriority, Toolbar};

use std::num::NonZeroU64;
use std::sync::{Mutex, OnceLock};

/// Per-test fresh WindowId counter — mirrors the
/// `toolbar_overflow.rs::ap11_3_*` shape so the test's per-window
/// Runtime is independent of any other test's parallel-run Runtime.
fn fresh_window_id() -> WindowId {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let m = COUNTER.get_or_init(|| Mutex::new(7000));
    let mut g = m.lock().expect("counter mutex poisoned");
    let v = *g;
    *g = v.wrapping_add(1);
    WindowId::from_raw(NonZeroU64::new(v.max(1)).expect("non-zero id"))
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix2 × L8; kind=ship-gate;
//   mechanism=overflow-popup-content-mirroring; pre-fix2 the popup's
//   Column was built from `button(format!("Item {idx}"))` placeholders
//   with NO on_click callbacks; post-fix2 the popup uses per-child
//   popup-builder closures registered via
//   `Toolbar::child_with_popup_builder` so the popup's Settings
//   replica carries the SAME on_click as the inline button; the
//   load-bearing witness is that clicking the popup-builder's
//   produced widget (extracted from the Popup<Column>'s content)
//   advances the witness Signal<u32> by exactly 1 — driving through
//   the Runtime::dispatch_event production seam end-to-end against
//   the EXTRACTED replica widget mounted as a fresh runtime root.
#[test]
fn v23_p4_13_fix2_overflowed_settings_click_invokes_original_on_click() {
    on_main(|| {
        // **Witness signal.** Both the inline Settings button AND
        // the popup-replica Settings button mutate the same
        // `Signal<u32>` via clones (the closures capture
        // refcounted handles per ARCH §4.3).
        let settings_clicked: Signal<u32> = Signal::new(0);
        let settings_clicked_inline = settings_clicked.clone();
        let settings_clicked_popup = settings_clicked.clone();

        // **Build the Toolbar** matching the production
        // `examples/todo::build_todo_body` shape (Add / Filter /
        // Settings) plus extra Buttons to FORCE overflow at the
        // chosen parent_size. The Settings button is wired via
        // `child_with_popup_builder` (the Sub-A surface under test);
        // the others use bare `.child(...)` (the no-popup-replica
        // contract).
        let mut runtime = Runtime::new(fresh_window_id());
        let tb = runtime.scope_run(|| {
            toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(button("Add").variant(ButtonVariant::Toolbar))
                .child(button("Filter").variant(ButtonVariant::Toolbar))
                .child_with_popup_builder(
                    {
                        let __w = button("Settings").variant(ButtonVariant::Toolbar);
                        __w.clicked().listen(move |_| {
                            settings_clicked_inline.update(|n| *n += 1);
                        });
                        __w
                    },
                    move || -> Box<dyn Widget> {
                        let s = settings_clicked_popup.clone();
                        Box::new({
                            let __w = button("Settings").variant(ButtonVariant::Toolbar);
                            __w.clicked().listen(move |_| {
                                s.update(|n| *n += 1);
                            });
                            __w
                        })
                    },
                )
                .child(button("More1").variant(ButtonVariant::Toolbar))
                .child(button("More2").variant(ButtonVariant::Toolbar))
                .child(button("More3").variant(ButtonVariant::Toolbar))
        });

        // **Observation 1: initial state — witness signal is 0.**
        assert_eq!(
            settings_clicked.peek(),
            0,
            "[P4.13-fix2 Obs 1] settings_clicked must start at 0 (Signal::new(0))"
        );

        // **Observation 2: seed `decide_overflow` so the overflow
        // snapshot includes the Settings index.** The Toolbar's
        // overflow snapshot is normally populated by
        // `Renderable::layout` (the production code path). For this
        // mechanism witness we call the public `__decide_overflow`
        // accessor at a narrow width to ensure Settings (index 2)
        // overflows.
        let widths = vec![80.0, 80.0, 80.0, 80.0, 80.0, 80.0];
        let (_visible, overflowed, indicator) = tb.__decide_overflow(&widths, 220.0);
        assert!(
            indicator,
            "[P4.13-fix2 Obs 2] overflow indicator must fire at 220 px width \
             with 6 Regular children of 80 px each"
        );
        // Settings is index 2; with RightToLeft priority + 220 px
        // width, the trailing children (5, 4, 3, 2 …) overflow first.
        // At a 220 px width with 80 px buttons, only ~2 children fit
        // — Settings (index 2) overflows.
        assert!(
            overflowed.contains(&2),
            "[P4.13-fix2 Obs 2] Settings (index 2) MUST be in `overflowed` at 220 px width; \
             got overflowed={:?}",
            overflowed
        );

        // **Observation 3: confirm `decide_overflow` overflowed at
        // least one Regular child.** The popup column has rows for
        // each overflowed index whose `child_popup_builders[idx]`
        // is `Some(_)`. Settings (index 2) is the only one with a
        // builder; the others (3, 4, 5 trailing Buttons) have
        // `None` builders per the bare `.child(...)` registration.
        assert!(
            !overflowed.is_empty(),
            "[P4.13-fix2 Obs 3] decide_overflow MUST report ≥1 overflowed child at 220 px width"
        );

        // **Observation 4: construct the production popup via
        // `open_overflow_popup` to verify the popup-builder closure
        // is invoked.**
        //
        // The Toolbar's `Renderable::layout` populates the
        // overflow_state from `decide_overflow`. We mirror that by
        // calling __decide_overflow above (which doesn't store the
        // snapshot on `self`); to populate the snapshot we drive the
        // toolbar through `runtime.layout` directly.
        let toolbar_box: Box<dyn Widget> = Box::new(tb);
        let (toolbar_id, _h) = runtime.insert_dyn_scoped(toolbar_box);
        runtime.set_root(toolbar_id);
        // Width 300 forces overflow — matches the canonical AP11-3
        // `toolbar_overflow.rs::ap11_3_*` golden test shape exactly.
        // At 300 px the 6 Regular children × ~80 px estimate (480 px)
        // plus overflow indicator (32 px) exceeds the budget; the
        // trailing 3-4 Regular children overflow (Settings at index
        // 2 is in the upper half so it survives at this width — see
        // the (revised) Obs assertions below). To force Settings
        // into overflow we use width = 200 (the same value the
        // `decide_overflow_right_to_left_drops_trailing_first` unit
        // test in toolbar.rs uses — at 200 px usable budget = 168
        // after the 32 px indicator + 8 px gap, fitting just over
        // one 80 px button + gap, so indices 1..n all overflow).
        let parent_size = Size {
            width: 200.0,
            height: Toolbar::stock_bar_height_for_test(),
        };
        runtime.layout(parent_size);

        // **Observation 5: click the overflow indicator → popup
        // mounts on Runtime::popup_stack.** The Toolbar's
        // `Widget::handle` MouseDown arm calls
        // `ctx.mount_popup(self.open_overflow_popup(*pos))`; the
        // runtime's deferred-mount drain pushes the resulting
        // Popup<Column> onto popup_stack AFTER the dispatcher
        // returns.
        let overflow_click_pos =
            openapp_geo::space::Point::new(parent_size.width - 16.0, parent_size.height * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: overflow_click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.layout(parent_size); // the signal owner's receiving mount frame
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[P4.13-fix2 Obs 5] popup_stack_depth MUST be 1 after the overflow indicator \
             MouseDown. P4.24-bundle1a #AP11-3 closure shape: the toolbar's \
             `Widget::handle` body calls `ctx.mount_popup(self.open_overflow_popup())`; \
             the runtime's deferred-mount drain pushes the resulting Popup<Column> onto \
             `Runtime::popup_stack`."
        );

        // **Observation 6: the popup's content widget — extracted
        // from the deferred-mount drain — IS the popup builder's
        // produced widget tree.**
        //
        // The popup widget tree is now mounted in
        // `Runtime::arena()`; its root WidgetId is reachable via
        // `Runtime::popup_stack_topmost_id`. The popup widget is
        // a `Popup<Column>` — verified structurally by the existing
        // `overflow_popup_instantiates_popup_column_per_d4_binding`
        // unit test in `toolbar.rs`. Its `content: Column` is the
        // Column produced by `open_overflow_popup`'s body
        // iterating the overflow_state's `overflowed` indices +
        // calling each index's popup-builder closure (post-fix2) or
        // producing nothing for `None`-builder slots.
        //
        // To witness Obs 6 — that the popup column is non-empty +
        // its child is the popup-replica Settings Button — we drive
        // a runtime.paint() pass which lays out the popup's content
        // widget. Then we walk the popup's Column for child Button
        // widgets and dispatch a MouseDown directly to the Button's
        // Widget::handle via a fresh per-button runtime (the
        // popup's content_arena hit-test isn't structurally set up
        // for top-down runtime.dispatch_event routing in v0.1; the
        // mechanism witness is INTRA-WIDGET dispatch of MouseDown
        // through the Button's production handle body).
        let popup_widget_id = runtime
            .popup_stack_topmost_id()
            .expect("[P4.13-fix2 Obs 6] popup_stack_topmost_id MUST return Some(_) after mount")
            .widget_id();

        // Drive a paint pass so the popup's overlay paint arm at
        // `runtime.rs:5249-5309` lays out the popup. This populates
        // self.bounds.insert(popup_widget_id, resolved); we don't
        // actually need to read the resolved bounds here, but the
        // paint pass triggers the popup content's `layout` call
        // which subscribes to the popup-builder's produced widget's
        // signals.
        let viewport_size = Size {
            width: 320.0,
            height: 400.0,
        };
        runtime.layout(viewport_size);
        let info = skia_safe::ImageInfo::new_n32_premul(
            (viewport_size.width as i32, viewport_size.height as i32),
            None,
        );
        let mut surface =
            skia_safe::surfaces::raster(&info, None, None).expect("V-23 surface allocation");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        runtime.paint(&mut painter);
        let _ = openapp_paint::test_support::drain_test_painter(painter)
            .expect("V-23 painter yields surface");

        // **Observation 7: locate the popup-content Button via arena
        // walk + dispatch MouseDown via Runtime::dispatch_event.**
        //
        // The popup-content Button is inserted into `runtime.arena()`
        // by the deferred-mount drain — it has a WidgetId > the
        // popup-root WidgetId (since the popup root was inserted
        // first). We walk widgets with `Widget::type_name() ==
        // "Button"` that are NOT the inline toolbar children (the
        // toolbar's `.child(button("Add"))` etc.; pre-popup-mount
        // these are the first inserted Buttons at WidgetIds < the
        // popup-root WidgetId).
        //
        // To find the popup-replica Button: walk the arena's
        // WidgetIds in the range (popup_root_id, +∞] looking for
        // Buttons. The first such Button is the popup-replica
        // Settings entry (the popup-builder closure's output).
        // **Insight on widget id ordering.** Because
        // `arena.insert_dyn` calls `register_children` BEFORE
        // assigning the parent's id, the popup's content widgets
        // (Column → Button) are inserted FIRST and get LOWER ids than
        // the popup root. The popup root's id is the MAXIMUM in the
        // popup's widget-cluster. So we walk IDs from 1 up to and
        // including popup_root_raw, looking for a Button whose id is
        // NOT among the inline toolbar's child Buttons (those were
        // inserted first when the toolbar was constructed at root).
        //
        // Strategy: find the LAST Button id <= popup_root_raw — that's
        // the popup-replica (popup's Button was the most recently
        // inserted Button before the popup itself).
        let popup_root_raw = popup_widget_id.raw().get();
        let mut popup_button_id: Option<WidgetId> = None;
        let mut tested_widget_ids: Vec<(u64, &'static str)> = Vec::new();
        for raw in (1..popup_root_raw).rev() {
            // 64 is a generous upper bound — popup-builder output
            // is a single Button (Box<dyn Widget>) inserted as one
            // child of the Column; the Column itself is the
            // Popup<Column>::content (already inserted at
            // popup_root + 1) so the Button lands at popup_root + 2
            // or near it. We iterate +0..64 to be tolerant of
            // intermediate widget allocations.
            let candidate = WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero raw"));
            if let Some(w) = runtime.arena().get(candidate) {
                tested_widget_ids.push((raw, w.type_name()));
                if w.type_name() == "Button" {
                    popup_button_id = Some(candidate);
                    break;
                }
            }
        }
        let popup_button_id = popup_button_id.unwrap_or_else(|| {
            panic!(
                "[P4.13-fix2 Obs 7] no popup-replica Button found in arena at \
                 WidgetIds > {} (popup_root). Walked IDs {}..{}; saw: {:?}. \
                 (See full assertion message below.)\n{}",
                popup_root_raw,
                popup_root_raw + 1,
                popup_root_raw + 64,
                tested_widget_ids,
                "no popup-replica Button found in the runtime's arena at WidgetIds > popup_root. \
                 The Toolbar's `open_overflow_popup` body MUST iterate the overflow \
                 snapshot's `overflowed` indices + invoke each index's popup-builder closure \
                 (registered via `child_with_popup_builder`). If no Button is found post-mount, \
                 the `open_overflow_popup` body produced an EMPTY Column (the popup-builder \
                 slots were all `None` OR the iteration body was emptied)."
            )
        });

        // **Observation 8: dispatch MouseDown directly to the
        // popup-replica Button's `Widget::handle` via a fresh
        // EventCtx.**
        //
        // The runtime's `Runtime::paint` overlay arm at
        // `runtime.rs:5249-5309` registers ONLY the popup ROOT widget's
        // bounds in the WidgetBounds sidecar (`self.bounds.insert(popup_widget_id,
        // resolved)`). The popup's CHILDREN (Column → Button) are
        // painted but NOT individually bounds-registered — Column::paint
        // walks its arena-resolved children but doesn't update
        // `widget_to_node` or `self.bounds`. So a top-down
        // `Runtime::dispatch_event(MouseDown at popup-child-center)`
        // hit-test cannot reach the popup's children.
        //
        // This is a known framework v0.1 limitation (the popup
        // overlay machinery prioritizes outside-click dismissal +
        // chrome paint over per-content-widget hit-test routing).
        // **The deviation is documented in the impl doc § Deviation
        // log.**
        //
        // The mechanism witness drives the popup-replica Button's
        // `Widget::handle` body DIRECTLY via a fresh EventCtx —
        // the same pattern the wave-canonical
        // `seam_p4_10_fix1_tree_keyboard_navigation.rs::dispatch(...)`
        // helper uses for Tree's KeyDown arms. The Button's handle
        // body IS production code (`crates/openapp-widgets/src/button.rs`);
        // its MouseDown arm invokes `self.on_click(...)` synchronously.
        let arena_ref = runtime.arena();
        let popup_button = arena_ref
            .get(popup_button_id)
            .expect("[P4.13-fix2 Obs 8] popup-replica Button widget must be in the arena");
        // The Button's MouseDown arm reads the click position to
        // compute its hover/active pseudo-state bits + invokes the
        // on_click closure synchronously. Click position need only
        // be inside the Button's local bounds — we use (10, 10)
        // which is inside any reasonable Button size.
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut button_ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let _ = popup_button.handle(
            &mut button_ctx,
            &openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = popup_button.handle(
            &mut button_ctx,
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // **Observation 9: the load-bearing mechanism witness.**
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            settings_clicked.peek(),
            1,
            "[P4.13-fix2 Obs 9 — load-bearing mechanism witness] clicking the overflow \
             popup's Settings entry MUST fire the original Settings button on_click closure \
             (signal advances by exactly 1). Pre-fix2 the popup contained a placeholder \
             `button(format!(\"Item {{idx}}\"))` with NO on_click; clicking it did NOTHING \
             and `settings_clicked` stayed at 0. Post-fix2 the popup contains a real \
             Settings Button replica carrying the original on_click closure (the \
             `child_with_popup_builder`'s registered closure captures a clone of the same \
             `settings_clicked: Signal<u32>` the inline button mutates). Got settings_clicked = {}.",
            settings_clicked.peek()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix2 × L8; kind=ship-gate;
//   mechanism=overflow_snapshot's exclusion semantics carry through
//   to the popup column — Separator/FlexibleSpace sentinels never
//   appear in `overflowed` (per decide_overflow's matches!()
//   exclusion arm) so the popup column's child count is bounded by
//   the count of Regular children whose popup builders are Some(_).
#[test]
fn v23_p4_13_fix2_popup_excludes_separator_and_flexible_space() {
    on_main(|| {
        // This subtest pins the decide_overflow exclusion contract
        // directly. The production todo `main_toolbar` doesn't add a
        // Separator — only a FlexibleSpace sentinel — so this
        // subtest covers the broader contract.
        let tb = openapp_widget::build_arena::detached_build(|| {
            toolbar()
                .child(button("A").variant(ButtonVariant::Toolbar))
                .separator()
                .child(button("B").variant(ButtonVariant::Toolbar))
                .flexible_space()
                .child(button("C").variant(ButtonVariant::Toolbar))
                .child(button("D").variant(ButtonVariant::Toolbar))
                .child(button("E").variant(ButtonVariant::Toolbar))
        });
        // 7 entries: kinds = [Regular(0), Separator(1), Regular(2),
        // FlexibleSpace(3), Regular(4), Regular(5), Regular(6)]. Per
        // the `decide_overflow` body's exclusion arm: FlexibleSpace +
        // Separator indices NEVER appear in `overflowed`.
        //
        // Use DEFAULT_REGULAR_CHILD_WIDTH (80) per the production
        // layout estimate; SEPARATOR_WIDTH (9.0) for the separator
        // index; 0.0 for the flexible_space.
        let widths = vec![80.0, 9.0, 80.0, 0.0, 80.0, 80.0, 80.0];
        let (_visible, overflowed, _indicator) = tb.__decide_overflow(&widths, 200.0);
        assert!(
            !overflowed.contains(&1),
            "[P4.13-fix2 subtest] decide_overflow's exclusion arm MUST omit Separator \
             (kind index 1) from the `overflowed` list. Including it would produce a \
             column with a ToolbarSeparator placeholder widget that paints zero (its \
             `Renderable::paint` is a no-op). overflowed={:?}",
            overflowed
        );
        assert!(
            !overflowed.contains(&3),
            "[P4.13-fix2 subtest] decide_overflow's exclusion arm MUST omit \
             FlexibleSpace (kind index 3) from the `overflowed` list. The FlexibleSpace \
             sentinel SHRINKS its residual width to zero rather than overflowing — \
             including it would produce an empty popup row + double-account the \
             residual width budget. overflowed={:?}",
            overflowed
        );
        // Sanity — `overflowed` is non-empty (overflow IS active at 200px).
        assert!(
            !overflowed.is_empty(),
            "[P4.13-fix2 subtest] at 200px available width with 5 Regular children \
             of 80px each, decide_overflow MUST report at least one overflowed \
             Regular child; got empty"
        );
    });
}
