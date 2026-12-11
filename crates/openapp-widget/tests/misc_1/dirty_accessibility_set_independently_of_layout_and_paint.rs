//! `dirty_accessibility_set_independently_of_layout_and_paint` — the
//! three-bit independence contract of `DirtyBits`, in three sub-cases.
//!
//! **Sub-case (a) — focus change:** clicking a focusable widget
//! that wasn't previously focused fires the auto-focus arm in
//! [`Runtime::dispatch_event`]; the post-dispatch focus-transition
//! block flips `paint_dirty + accessibility_dirty` on the focus
//! gainer but NOT `layout_dirty` (focus doesn't change widget size).
//!
//! **Sub-case (b) — a large layout change:** a LayoutAffecting signal
//! write flips all three bits.
//!
//! **Sub-case (c) — a layout change whose bounds do not move:** there is
//! no bounds-delta threshold for the accessibility republish. A
//! LayoutAffecting write whose relayout leaves the committed rect exactly
//! where it was still leaves `accessibility_dirty` set after the layout
//! pass and the widget in the window's accessibility publish set.
//!
//! # Mutation-resistance pins
//!
//! **Sub-case (a):** revert the focus-change arm's
//! `arena.with_dirty_bits(.., |bits| bits.mark_accessibility())` call
//! in [`Runtime::dispatch_event`]'s post-dispatch focus-transition
//! block. The `accessibility_dirty` assertion FAILS.
//!
//! **Sub-case (c):** drop the publish-set insert from the LayoutAffecting
//! arm of the signal-write propagation, or add a post-layout pass that
//! clears the accessibility bit for an unmoved widget. The publish-set or
//! the post-layout `accessibility_dirty` assertion FAILS.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Focusable widget that reads a width signal from its layout-feeding
/// surface — the `layout()` body (bridged walk) AND the per-pass
/// `taffy_style_contribution()` hook (the connected pass's read surface,
/// P4.15.14-a3 Class-1 mirror; `layout()` body UNCHANGED).
/// Used in cases (b) and (c) to subscribe a LayoutAffecting edge;
/// case (a) needs only the `is_focusable() -> true` property and
/// hit-testable bounds.
struct FocusableLayoutReader {
    width: Signal<u32>,
}

impl Renderable for FocusableLayoutReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableLayoutReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    // P4.15.14-a3 (ruling #12) — Class-1 mirror: the `layout()` body's
    // `width.get()` read + its 100×30 size on the connected pass's
    // per-pass `taffy_style_contribution → IntrinsicLeaf` hook, so the
    // LayoutAffecting edge registers under the re-homed `shadow.rs`
    // reconcile guard (cases (b)/(c)'s signal-write premise) and the
    // widget keeps hit-testable bounds for case (a)'s click.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let _ = self.width.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 100.0,
            height: 30.0,
        }))
    }
}

fn fresh_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

fn warmup_frame(rt: &mut Runtime) {
    rt.layout(Size {
        width: 200.0,
        height: 200.0,
    });
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.paint(&mut spy);
}

/// **Sub-case (a) — `dirty_focus_change_marks_paint_and_accessibility_not_layout`.**
///
/// Click on a focusable widget that has no prior focus. The
/// `dispatch_event(MouseDown)` arm fires auto-focus through the
/// `focus_request` mechanism; the post-dispatch focus-transition
/// arm then runs (pre_dispatch_focus = None; post_dispatch_focus =
/// Some(widget_id)). The transition flips `paint_dirty +
/// accessibility_dirty` on the gainer but NOT `layout_dirty`
/// (focus doesn't change widget size).
///
/// Single-widget shape avoids the multi-widget hit-test ambiguity
/// — `dispatch_event` walks the hit-test path from the root widget,
/// and the click coordinate inside the root widget's bounds is
/// guaranteed to leaf-target the root itself when no other widget
/// claims the point.
#[test]
fn dirty_focus_change_marks_paint_and_accessibility_not_layout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let width = Signal::new(100u32);
            let mut runtime = fresh_runtime();

            let widget = FocusableLayoutReader {
                width: width.clone(),
            };
            let (id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(widget) as Box<dyn Widget>);
            runtime.set_root(id);

            warmup_frame(&mut runtime);

            // Sanity: clean baseline post-warmup.
            {
                let bits = runtime.arena().dirty_bits_for(id).unwrap();
                assert!(
                    !bits.paint_dirty() && !bits.accessibility_dirty() && !bits.layout_dirty(),
                    "test4(a) setup: post-warmup must be clean"
                );
            }
            // Sanity: no prior focus.
            assert!(
                runtime.focus().focused().is_none(),
                "test4(a) setup: no widget initially focused"
            );

            // Click at a position inside the widget's bounds. The
            // dispatcher's auto-focus arm sets `focus_request =
            // Some(id)` (widget is focusable); after dispatch, the
            // post-comparison block fires for the gainer.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 10.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );

            // Confirm the click successfully focused the widget.
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(id),
                "test4(a): MouseDown click should auto-focus the widget"
            );

            // ── Load-bearing assertions on the gainer ──────────────
            let bits = runtime.arena().dirty_bits_for(id).unwrap();
            assert!(
                bits.paint_dirty(),
                "test4(a): focus gainer must have paint_dirty == true (focus ring repaint)"
            );
            assert!(
                bits.accessibility_dirty(),
                "test4(a) MUTATION-RESISTANCE PIN: focus gainer must have \
                 accessibility_dirty == true (AT-tree republish announces the \
                 newly-focused element). Revert the focus-change arm's \
                 `bits.mark_accessibility()` call in dispatch_event's \
                 post-comparison block → this assertion FAILS."
            );
            assert!(
                !bits.layout_dirty(),
                "test4(a): focus gainer must have layout_dirty == FALSE \
                 (focus doesn't change widget size — the three-bit independence \
                 contract per ARCH §12.3:4378-4382)"
            );

            // ── Publish-side propagation guard (R2 / ARCH §12.6 L4991) ──
            // The arena dirty bit asserted above is set at runtime.rs:4156
            // (`with_dirty_bits(new_id, |bits| bits.mark_accessibility())`).
            // That is a DIFFERENT line from the publish-side propagation at
            // runtime.rs:4159/4160. `dispatch_event` returns without calling
            // `publish_ax`, so nothing drains `ax_dirty_set` or clears
            // `focus_changed_this_frame` — these reads observe exactly what
            // the focus-gain arm pushed.
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().contains(&id),
                "test4(a) PUBLISH-SIDE PIN: focus gainer must be inserted into \
                 ax_state.ax_dirty_set() (runtime.rs:4159) so the publish step \
                 re-publishes the newly-focused node and recomputes \
                 TreeUpdate.focus per ARCH §12.6 L4991 / L5053-5058. Removing \
                 the 4159 insert leaves the arena bit (4156) intact, so the \
                 three-bit assertions above stay green — this assertion is the \
                 only guard on the publish-side propagation."
            );
            assert!(
                runtime.ax_state_for_test().focus_changed_this_frame(),
                "test4(a) PUBLISH-SIDE PIN: focus transition must set \
                 focus_changed_this_frame (runtime.rs:4160) so publish_ax \
                 recomputes TreeUpdate.focus per ARCH §12.6 L5053-5058."
            );
        });
    });
}

/// **Sub-case (b) — `dirty_bounds_change_over_one_pixel_marks_all_three`.**
///
/// A LayoutAffecting signal write (the width signal goes from 100 to 200)
/// must flip all three bits on the subscribing widget.
#[test]
fn dirty_bounds_change_over_one_pixel_marks_all_three() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let width = Signal::new(100u32);

            let mut runtime = fresh_runtime();
            let widget = FocusableLayoutReader {
                width: width.clone(),
            };
            let (id, _) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            warmup_frame(&mut runtime);

            // Sanity: post-warmup is clean.
            let clean = runtime.arena().dirty_bits_for(id).unwrap();
            assert!(
                !clean.layout_dirty() && !clean.paint_dirty() && !clean.accessibility_dirty(),
                "test4(b) setup: post-warmup must be clean"
            );

            // Write the LayoutAffecting signal — propagation fires
            // `mark_layout` which flips all three bits eagerly.
            width.set(200u32); // a much-larger value; > 1px delta
            let _ = runtime.flush_signals();

            let bits = runtime.arena().dirty_bits_for(id).unwrap();
            assert!(
                bits.layout_dirty(),
                "test4(b): layout_dirty == true on LayoutAffecting write"
            );
            assert!(
                bits.paint_dirty(),
                "test4(b): paint_dirty == true on LayoutAffecting write"
            );
            assert!(
                bits.accessibility_dirty(),
                "test4(b): accessibility_dirty == true on LayoutAffecting write"
            );
        });
    });
}

/// **Sub-case (c) — `dirty_layout_change_with_unmoved_bounds_still_republishes_accessibility`.**
///
/// The widget's intrinsic size is a fixed 100 × 30 whatever its width
/// signal holds, so a write to that signal marks it for relayout while the
/// relayout commits the very rect it had — a bounds delta of zero, below
/// any sub-pixel threshold. No threshold exists: after the layout pass the
/// widget is still `accessibility_dirty` and still in the window's
/// accessibility publish set.
#[test]
fn dirty_layout_change_with_unmoved_bounds_still_republishes_accessibility() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let width = Signal::new(100u32);

            let mut runtime = fresh_runtime();
            let widget = FocusableLayoutReader {
                width: width.clone(),
            };
            let (id, _) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            warmup_frame(&mut runtime);

            let before = runtime
                .bounds_for_test_support()
                .get(id)
                .expect("test4(c) setup: the warm-up frame commits the widget's bounds");
            runtime.ax_state_for_test().ax_dirty_set_mut().clear();

            width.set(101u32);
            let _ = runtime.flush_signals();
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().contains(&id),
                "test4(c): a LayoutAffecting write must enter the widget into the \
                 window's accessibility publish set"
            );

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            let after = runtime
                .bounds_for_test_support()
                .get(id)
                .expect("test4(c): the relayout commits the widget's bounds");
            assert_eq!(
                after, before,
                "test4(c) premise: the relayout must leave the committed rect where it was"
            );
            let bits = runtime.arena().dirty_bits_for(id).unwrap();
            assert!(
                bits.accessibility_dirty(),
                "test4(c): an unmoved relayout must NOT retract accessibility_dirty \
                 (there is no bounds-delta threshold)"
            );
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().contains(&id),
                "test4(c): the widget must still be in the accessibility publish set \
                 after the layout pass"
            );
        });
    });
}
