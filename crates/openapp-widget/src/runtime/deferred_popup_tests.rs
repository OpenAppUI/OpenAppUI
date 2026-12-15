//! Private tests for the controller's existing deferred enqueue/drain bracket.
//! Moved from misc_6 without relaxing the three cross-window assertions.
#![forbid(unsafe_code)]

mod xwin_deferred_mount_owner_keying {
    //! The `request_deferred_popup_mount` TLS queue is KEYED by the
    //! owning window, so a closure enqueued OUTSIDE any layout/paint pass cannot
    //! hand itself to whichever runtime lays out next.
    //!
    //! `DEFERRED_LAYOUT_MOUNTS` is a process-thread-local FIFO of
    //! `FnOnce(&mut Runtime)`. Its only safety was a bracket invariant (enqueue +
    //! drain inside ONE window's synchronous pass). A `request_deferred_popup_mount`
    //! call made from OUTSIDE a pass — no `Renderable::layout` on the stack —
    //! left an un-owned closure in the shared queue. In release builds the NEXT
    //! window to lay out drained it with the WRONG `&mut Runtime`; in debug the
    //! `Runtime::layout`-entry tripwire (`debug_assert!` the queue is empty)
    //! instead PANICS that unrelated window's layout. Either way a stray enqueue
    //! corrupts a window that never asked for the mount.
    //!
    //! Fix: the enqueue stamps each closure with the window whose pass is
    //! active, and a drain consumes only its own window's entries. A call with no
    //! active owner is REFUSED (dropped + traced), so the queue stays empty
    //! between passes: the stray no longer poisons anyone.
    //!
    //! `stray_enqueue_outside_a_pass_is_refused_not_misdelivered` plants a stray
    //! enqueue, then runs an UNRELATED window's layout: pre-fix that layout panics
    //! on the tripwire (queue non-empty) AND the closure was queued for the wrong
    //! runtime; post-fix the enqueue is refused, the layout runs clean, and the
    //! closure never fires.
    //!
    //! `paint_time_mount_is_keyed_to_its_owning_window` is the positive twin: a
    //! closure enqueued during window A's pass runs under window A, and window B —
    //! which also runs a full layout+paint frame — never drains it.
    //!
    //! Run:
    //!   cargo nextest run -p openapp-widget \
    //!     -E 'test(xwin_deferred_mount_owner_keying::)'

    #![forbid(unsafe_code)]

    use std::cell::{Cell, RefCell};
    use std::num::NonZeroU64;
    use std::panic::AssertUnwindSafe;
    use std::rc::Rc;

    use crate::runtime::request_deferred_popup_mount;
    use crate::{PaintCtx, Popup, Renderable, Runtime, Widget};
    use openapp_geo::Size;
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::Painter;
    use openapp_platform::WindowId;

    // ── Singleton-worker thread pin (signal thread-affinity) ──────────────

    use openapp_test_worker::on_main;

    // ── Fixtures ──────────────────────────────────────────────────────────

    /// Inert root for both runtimes — never enqueues.
    struct InertRoot;
    impl Renderable for InertRoot {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for InertRoot {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    /// Ordinary popup content that enqueues from its actual paint callback.
    /// Layout/measurement are pure; the modern intrinsic declaration keeps the
    /// probe visible after the legacy popup layout fallback is removed.
    struct EnqueuingContent {
        ran_under: Rc<RefCell<Vec<WindowId>>>,
        painted_under: Rc<RefCell<Vec<WindowId>>>,
        enqueued: Cell<bool>,
    }
    impl Renderable for EnqueuingContent {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            assert!(
                bounds.size.width > 0.0 && bounds.size.height > 0.0,
                "the real popup solve must give the paint probe nonempty geometry"
            );
            self.painted_under.borrow_mut().push(ctx.window_id());
            if !self.enqueued.replace(true) {
                let ran_under = Rc::clone(&self.ran_under);
                assert!(request_deferred_popup_mount(move |rt: &mut Runtime| {
                    ran_under.borrow_mut().push(rt.window_id());
                }), "an actual popup paint callback must be inside its owning deferred-mount bracket");
            }
        }
    }
    impl Widget for EnqueuingContent {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(PROBE_SIZE.into())
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    const PROBE_SIZE: Size = Size {
        width: 100.0,
        height: 50.0,
    };

    fn wid(raw: u64) -> WindowId {
        WindowId::from_raw(NonZeroU64::new(raw).unwrap())
    }

    const VIEWPORT: Size = Size {
        width: 400.0,
        height: 300.0,
    };

    // ── A1-08 RED witness ─────────────────────────────────────────────────

    #[test]
    fn stray_enqueue_outside_a_pass_is_refused_not_misdelivered() {
        on_main(|| {
            let mut runtime_a = Runtime::new(wid(1));
            let mut runtime_b = Runtime::new(wid(2));
            let (root_a, _) = runtime_a.arena_mut().insert(Box::new(InertRoot));
            runtime_a.set_root(root_a);
            let (root_b, _) = runtime_b.arena_mut().insert(Box::new(InertRoot));
            runtime_b.set_root(root_b);

            // Enqueue OUTSIDE any layout/paint pass — no `Renderable::layout` is
            // on the stack, so there is no owning window.
            let ran_under: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
            {
                let ran_under = Rc::clone(&ran_under);
                let accepted = request_deferred_popup_mount(move |rt: &mut Runtime| {
                    ran_under.borrow_mut().push(rt.window_id());
                });
                assert!(!accepted, "an enqueue outside a pass must report refusal");
            }

            // Now run an UNRELATED window's layout. Pre-fix the stray closure sat
            // in the shared queue, so window B's layout-entry tripwire panicked
            // (queue non-empty); post-fix the enqueue was refused, so B's layout
            // runs clean.
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                runtime_b.layout(VIEWPORT);
            }));

            assert!(
                result.is_ok(),
                "a stray `request_deferred_popup_mount` (enqueued outside any pass) \
                 must NOT crash an unrelated window's layout — pre-fix window B's \
                 deferred-mount tripwire panicked on the leaked closure"
            );
            assert!(
                ran_under.borrow().is_empty(),
                "a stray mount closure has no owning window and must never run — \
                 it ran under {:?}",
                ran_under.borrow()
            );
        });
    }

    // ── A1-08 positive twin (keyed delivery) ──────────────────────────────

    #[test]
    fn paint_time_mount_is_keyed_to_its_owning_window() {
        on_main(|| {
            let mut runtime_a = Runtime::new(wid(11));
            let mut runtime_b = Runtime::new(wid(22));
            let (root_a, _) = runtime_a.arena_mut().insert(Box::new(InertRoot));
            runtime_a.set_root(root_a);
            let (root_b, _) = runtime_b.arena_mut().insert(Box::new(InertRoot));
            runtime_b.set_root(root_b);

            // Mount ordinary popup content on A. Only its paint callback may
            // enqueue; measurement and placement must leave the queue untouched.
            let ran_under: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
            let painted_under: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
            let popup = Popup::new(EnqueuingContent {
                ran_under: Rc::clone(&ran_under),
                painted_under: Rc::clone(&painted_under),
                enqueued: Cell::new(false),
            });
            let _id = runtime_a.push_popup(popup, crate::OverlayOrigin::Window);

            // Preparation is a negative control: no paint, enqueue or drain yet.
            runtime_a.layout(VIEWPORT);
            runtime_a.prepare_geometry();
            assert!(painted_under.borrow().is_empty());
            assert!(
                ran_under.borrow().is_empty(),
                "measurement must not impersonate the paint bracket"
            );
            let mut painter_a = MockPainter::new();
            runtime_a.paint(&mut painter_a as &mut dyn Painter);
            assert!(
                !painted_under.borrow().is_empty(),
                "the probe's paint callback actually ran"
            );
            assert!(painted_under
                .borrow()
                .iter()
                .all(|window| *window == wid(11)));
            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(11)],
                "A drains before B starts"
            );

            // Window B's full frame runs AFTER A's. With A1-08 keying, B's
            // layout+paint drains only B-owned closures, so it never runs A's.
            runtime_b.layout(VIEWPORT);
            let mut painter_b = MockPainter::new();
            runtime_b.paint(&mut painter_b as &mut dyn Painter);

            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(11)],
                "a mount enqueued during window A's pass must run under window A \
                 exactly once — never under window B's subsequent frame"
            );
            let paints_before = painted_under.borrow().len();
            assert!(runtime_a.mark_root_paint_dirty_window_scoped());
            runtime_a.paint(&mut painter_a as &mut dyn Painter);
            assert!(
                painted_under.borrow().len() > paints_before,
                "replay control must run a second actual paint callback"
            );
            assert!(painted_under
                .borrow()
                .iter()
                .all(|window| *window == wid(11)));
            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(11)],
                "a later repaint cannot replay the one-shot mount closure"
            );
        });
    }
}

mod xwin_deferred_mount_paint_bracket {
    //! Cross-window isolation (P2 #4) — a deferred popup-mount closure
    //! enqueued during PAINT drains in the SAME window's pass.
    //!
    //! `DEFERRED_LAYOUT_MOUNTS` is an unkeyed thread-local FIFO of
    //! `FnOnce(&mut Runtime)`. Its safety is a bracket invariant: enqueue
    //! and drain inside ONE window's synchronous pass. `Runtime::layout`
    //! drains at its end — but `Runtime::paint`'s popup-overlay measure
    //! ALSO runs mounted popups' `Renderable::layout` (detached content is
    //! never visited by the connected tree walk), AFTER that drain. Pre-fix
    //! a closure enqueued there (a `CommandPalette` nested in popup
    //! content) survived the frame and the NEXT `Runtime::layout` on the
    //! thread — a DIFFERENT window's in a multi-window frame — executed it
    //! with the WRONG `&mut Runtime`: window A's palette mounted into
    //! window B's arena/popup stack.
    //!
    //! Fix: the same re-entrancy-tolerant drain now also runs at the END of
    //! `Runtime::paint`. This witness now plants a probe whose actual `paint`
    //! callback enqueues a closure recording the `Runtime` it is handed,
    //! then runs window B's layout and asserts
    //! the closure ran under WINDOW A — with the pre-fix code it ran under
    //! B (or not at all by A's paint end).

    #![forbid(unsafe_code)]

    use std::cell::{Cell, RefCell};
    use std::num::NonZeroU64;
    use std::rc::Rc;

    use crate::runtime::request_deferred_popup_mount;
    use crate::{PaintCtx, Popup, Renderable, Runtime, Widget};
    use openapp_geo::Size;
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::Painter;
    use openapp_platform::WindowId;

    // ── Singleton-worker thread pin (signal thread-affinity) ──────────────

    use openapp_test_worker::on_main;

    // ── Fixtures ──────────────────────────────────────────────────────────

    /// Inert root for both runtimes.
    struct InertRoot;
    impl Renderable for InertRoot {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for InertRoot {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    /// Ordinary popup content that enqueues during PAINT, after layout-end
    /// draining. The intrinsic size declares geometry without side effects.
    struct EnqueuingContent {
        /// Records the window the drained closure ran under. `enqueued`
        /// makes the mount request one-shot across repeated paint callbacks.
        ran_under: Rc<RefCell<Vec<WindowId>>>,
        painted_under: Rc<RefCell<Vec<WindowId>>>,
        enqueued: Cell<bool>,
    }
    impl Renderable for EnqueuingContent {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            assert!(
                bounds.size.width > 0.0 && bounds.size.height > 0.0,
                "the real popup solve must give the paint probe nonempty geometry"
            );
            self.painted_under.borrow_mut().push(ctx.window_id());
            if !self.enqueued.replace(true) {
                let ran_under = Rc::clone(&self.ran_under);
                assert!(request_deferred_popup_mount(move |rt: &mut Runtime| {
                    ran_under.borrow_mut().push(rt.window_id());
                }), "an actual popup paint callback must be inside its owning deferred-mount bracket");
            }
        }
    }
    impl Widget for EnqueuingContent {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(PROBE_SIZE.into())
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    const PROBE_SIZE: Size = Size {
        width: 100.0,
        height: 50.0,
    };

    fn wid(raw: u64) -> WindowId {
        WindowId::from_raw(NonZeroU64::new(raw).unwrap())
    }

    const VIEWPORT: Size = Size {
        width: 400.0,
        height: 300.0,
    };

    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=xwin-paint-time-deferred-mount-drains-in-the-enqueuing-window
    #[test]
    fn paint_time_deferred_mount_drains_in_the_enqueuing_window() {
        on_main(|| {
            let mut runtime_a = Runtime::new(wid(1));
            let mut runtime_b = Runtime::new(wid(2));
            let (root_a, _) = runtime_a.arena_mut().insert(Box::new(InertRoot));
            runtime_a.set_root(root_a);
            let (root_b, _) = runtime_b.arena_mut().insert(Box::new(InertRoot));
            runtime_b.set_root(root_b);

            // Mount ordinary popup content on A; only actual paint enqueues.
            let ran_under: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
            let painted_under: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
            let popup = Popup::new(EnqueuingContent {
                ran_under: Rc::clone(&ran_under),
                painted_under: Rc::clone(&painted_under),
                enqueued: Cell::new(false),
            });
            let _id = runtime_a.push_popup(popup, crate::OverlayOrigin::Window);

            // All layout/preparation must finish without enqueuing anything.
            runtime_a.layout(VIEWPORT);
            runtime_a.prepare_geometry();
            assert!(painted_under.borrow().is_empty());
            assert!(
                ran_under.borrow().is_empty(),
                "measurement must not impersonate the paint bracket"
            );
            let mut painter = MockPainter::new();
            runtime_a.paint(&mut painter as &mut dyn Painter);
            assert!(
                !painted_under.borrow().is_empty(),
                "the real paint path reaches the probe"
            );
            assert!(painted_under
                .borrow()
                .iter()
                .all(|window| *window == wid(1)));
            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(1)],
                "paint-end drain finishes before B begins"
            );

            // Window B's frame begins. Pre-fix, B's layout drained A's
            // closure and handed it B's &mut Runtime (the wrong window) —
            // and the layout-entry tripwire would flag the leaked bracket
            // in debug builds.
            runtime_b.layout(VIEWPORT);

            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(1)],
                "a mount closure enqueued during window A's actual PAINT \
                 callback must drain in window A's own pass — \
                 pre-fix it ran under window B's next layout"
            );
            let paints_before = painted_under.borrow().len();
            assert!(runtime_a.mark_root_paint_dirty_window_scoped());
            runtime_a.paint(&mut painter as &mut dyn Painter);
            assert!(
                painted_under.borrow().len() > paints_before,
                "replay control must run a second actual paint callback"
            );
            assert!(painted_under
                .borrow()
                .iter()
                .all(|window| *window == wid(1)));
            assert_eq!(
                ran_under.borrow().as_slice(),
                &[wid(1)],
                "a later repaint cannot replay the one-shot mount closure"
            );
        });
    }
}
