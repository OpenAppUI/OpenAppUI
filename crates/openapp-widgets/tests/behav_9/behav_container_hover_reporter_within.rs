//! **Container hover-within — a [`HoverReporter`] flips `true` while the
//! pointer is anywhere inside the container's committed bounds, even when the
//! leaf-most hit is an INNER child.**
//!
//! # Seam
//!
//! Producer: synthetic `UiEvent::MouseMove { pos, .. }` routed through
//! `Runtime::dispatch_event`'s T1 pointer-hover arm, whose hover choke point
//! (`publish_physical_hover`) runs the runtime's HOVER_WITHIN producer
//! (`produce_hover_within_bits`, card `w5-56`). Consumer: the container's
//! pseudo-state source, bound at mount, which the [`HoverReporter`] reads
//! (`HOVER | HOVER_WITHIN`). No second channel: the reporter is a read-only
//! view of the runtime's bits.
//!
//! # Why this is the load-bearing witness (Path B over Path A)
//!
//! The leaf-only `:hover` pseudo-state BIT lands on `path.last()` — the inner
//! content child, NOT the wrapping interactive `Container`. So a plain
//! `container().on_click(..).child(row(..))` could never render a hover
//! response off the bit alone. HOVER_WITHIN fixes exactly this: it lands on
//! the CONTAINER (an ANCESTOR of the leaf) whenever the pointer is inside its
//! box. The pivotal assertion below dispatches a `MouseMove` OVER THE CHILD
//! (so the child is the hit-test leaf) and asserts the CONTAINER's reporter
//! reads `true`.
//!
//! # Mutation resistance (AP#18)
//!
//! Reverting the `self.produce_hover_within_bits()` call at the hover choke
//! point makes the pivotal assertion fail RED (the container never reads
//! hovered-within); dropping the leave clear makes the MouseLeave assertion
//! fail RED.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Point, Size, WidgetId};
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{container, HoverReporter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Generous viewport — the tree fits with slack; no shrink pressure perturbs
/// the placed rects the assertions read back.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// The child ids of `parent` in declaration order via the canonical
/// `Widget::children` walk.
fn children_of(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut buf);
    }
    buf
}

fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
    label: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!("hover-within witness — '{label}' (id {id:?}) has no bounds after layout")
        })
}

// This fixture has no scroll or transform; native and committed origins coincide.
// Construct the independent native click center from that explicit premise.
fn center(r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// LOAD-BEARING: pointer over the inner child flips the wrapping Container's
/// reporter; move-out clears it; re-enter re-flips it.
#[test]
fn hover_reporter_true_when_pointer_within_over_inner_child() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let hov = HoverReporter::new();

            let mut runtime = make_runtime(0x0A0A_0100);
            // container(reporter) { padding, child=test_box } — the child is a
            // real hit-test leaf; the container is its ANCESTOR and spans more
            // than the child (padding), so a point over the child is inside
            // BOTH, and the hit-test leaf is the CHILD.
            let root = runtime.scope_run(|| {
                container()
                    .with_hover_reporter(hov.clone())
                    .padding(Insets {
                        top: 12.0,
                        right: 12.0,
                        bottom: 12.0,
                        left: 12.0,
                    })
                    .body(test_box(60.0, 40.0))
            });
            let (container_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(container_id);
            runtime.layout(VIEWPORT);

            let container_rect = bounds_of(&runtime, container_id, "container");
            let child_ids = children_of(&runtime.arena(), container_id);
            assert_eq!(
                child_ids.len(),
                1,
                "hover-within witness — container must have exactly its single \
                 child registered; got {child_ids:?}"
            );
            let child_rect = bounds_of(&runtime, child_ids[0], "child");

            // Precondition: reporter starts false; the child is a STRICT inner
            // rect of the container (so the child is genuinely the leaf and the
            // container is a spanning ancestor, not a coincident rect).
            assert!(
                !hov.hovered_signal().peek(),
                "hover-within witness — reporter must be false before any MouseMove"
            );
            assert!(
                child_rect.origin.x > container_rect.origin.x
                    && child_rect.origin.y > container_rect.origin.y,
                "hover-within witness precondition — the child must be inset \
                 inside the container by the padding (container {container_rect:?}, \
                 child {child_rect:?}); otherwise the ancestor-vs-leaf distinction \
                 the test relies on is vacuous"
            );

            // ── Pivotal assertion: MouseMove OVER THE CHILD (child is the
            //    hit-test leaf) → the CONTAINER's reporter reads true.
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center(child_rect);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                hov.hovered_signal().peek(),
                "hover-within witness — the pointer is over the inner child (the \
                 hit-test leaf), yet the WRAPPING container's hover reporter must \
                 read true: hover-within lands on the ancestor, not just the leaf. \
                 This is the whole reason Path B exists."
            );

            // ── Move OUT of the container entirely → reporter clears to false.
            let out = openapp_geo::space::Point::new(
                container_rect.origin.x + container_rect.size.width + 50.0,
                container_rect.origin.y + container_rect.size.height + 50.0,
            );
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = out;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                !hov.hovered_signal().peek(),
                "hover-within witness — after the pointer leaves the container's \
                 bounds the reporter must clear to false (the leave arm of the \
                 path-membership diff)"
            );

            // ── Re-enter → reporter re-flips to true (diff is not one-shot).
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center(child_rect);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                hov.hovered_signal().peek(),
                "hover-within witness — re-entering the container must set the \
                 reporter true again (the enter arm fires on every real \
                 path-membership transition, not once)"
            );
        });
    });
}

/// `MouseLeave` (pointer left the window) clears a within-reporter to false.
#[test]
fn hover_reporter_cleared_on_mouse_leave() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let hov = HoverReporter::new();
            let mut runtime = make_runtime(0x0B0B_0001);
            let root = runtime.scope_run(|| {
                container()
                    .with_hover_reporter(hov.clone())
                    .body(test_box(80.0, 50.0))
            });
            let (container_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(container_id);
            runtime.layout(VIEWPORT);

            let container_rect = bounds_of(&runtime, container_id, "container");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center(container_rect);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                hov.hovered_signal().peek(),
                "precondition — reporter true while the pointer is inside"
            );

            let _ = runtime.dispatch_event(&UiEvent::MouseLeave);
            assert!(
                !hov.hovered_signal().peek(),
                "hover-within witness — MouseLeave (pointer left the window) must \
                 clear every within-reporter to false"
            );
        });
    });
}

/// One channel (card `w5-56`): a container WITH a reporter reads the
/// pointer through the container's pseudo-state bits (the hover-reporter
/// registry it could have registered into is gone, card `w5-61`).
#[test]
fn a_hover_reporter_registers_no_second_channel() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let hov = HoverReporter::new();
            let mut runtime = make_runtime(0x0C0C_0002);
            let root = runtime.scope_run(|| {
                container()
                    .with_hover_reporter(hov.clone())
                    .body(test_box(40.0, 40.0))
            });
            let (container_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(container_id);
            runtime.layout(VIEWPORT);

            // w5-61: that no reporter signal is registered is pinned at the
            // source now (conf_3 `no_hover_reporter_door_in_the_widget_crates`:
            // the door itself is gone).

            // Control: the reporter still reads the pointer.
            let container_rect = bounds_of(&runtime, container_id, "container");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = center(container_rect);
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert!(
                hov.hovered(),
                "control: the reporter reads the pointer inside"
            );
        });
    });
}

/// **An app-held reporter follows its container across a rebuild** (w5-56 ×
/// w5-57). The reporter lives outside a `dynamic`; the rebuilt container
/// is a new node, mounted before the old one is removed. Found by probe: when
/// the reporter SHARED the container's mount-bound handle, the new mount bound
/// it while still bound (the w5-57 debug panic), and in release the old node's
/// removal unbound it under the new container, so the reporter went dead.
#[test]
fn a_reporter_follows_its_container_across_a_rebuild() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let hov = HoverReporter::new();
        let flip = openapp_signals::Signal::new(0u32);
        let (r, f) = (hov.clone(), flip.clone());
        let app = openapp_widget::WidgetApp::new(move || {
            let r = r.clone();
            openapp_widget::WidgetApp::root(openapp_widgets::column().child(
                openapp_widget::dynamic(
                    f.clone(),
                    (),
                    move |n: &u32, _| -> Box<dyn openapp_widget::Widget> {
                        Box::new(
                            container()
                                .with_hover_reporter(r.clone())
                                .body(test_box(80.0 + *n as f32, 50.0)),
                        )
                    },
                ),
            ))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 200.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(20.0, 20.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            hov.hovered(),
            "control: the reporter reads the pointer over the first container"
        );
        flip.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(21.0, 20.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            hov.hovered(),
            "after the rebuild the reporter reads the NEW container under the pointer"
        );
        // And it lets go when the pointer leaves.
        let _ = h.dispatch_event(&UiEvent::MouseLeave);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !hov.hovered(),
            "the reporter clears when the pointer leaves the window"
        );
    });
}
