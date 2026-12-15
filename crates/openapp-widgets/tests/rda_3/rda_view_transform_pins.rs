//! **Card A2 — RichDocArea doc↔view coordinate-seam PINS.**
//!
//! Card A2 centralizes the ~29 inlined copies of the linear document↔window
//! transform (`doc_y = pos.y − bounds.origin.y − PAD + scroll_y`;
//! `window_y = bounds.origin.y + PAD + entry.y − scroll_y`, `PAD = 16.0`)
//! behind ONE private, block-keyed seam (`DocViewTransform`) so Card A3 can
//! slot a paged (piecewise) implementation behind the same signatures without
//! touching the call sites again.
//!
//! This is a PURE-PARITY refactor: these pins assert the seam's outputs equal
//! the legacy linear formula on a SCROLLED multi-block document, with the
//! expected value computed straight from the index entry geometry + `scroll_y`
//! + `bounds` the probe reports — never from the seam under test. If A3 later
//! swaps the continuous map for a paged one, THESE pins become the paged-mode
//! parity boundary (continuous-mode blocks still map linearly).
//!
//! The seam itself is private; the pins observe it through the additive
//! `view_transform_probe_for_test` / `view_hit_for_test` /
//! `view_content_extent_for_test` / `view_visible_blocks_for_test` accessors
//! (the AP#15 additive-API RED idiom: pre-seam these do not exist, so the file
//! fails to COMPILE — that is the RED phase for a purely-additive seam).
//!
//! macOS-gated: the drive needs the real text-layout + headless windowing
//! stack (the sibling geometry witnesses gate identically); on the darwin gate
//! host these run and are visible.
//!
//! ## DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
mod view_transform_parity {
    use openapp_widgets_testkit::RichDocProbe as _;

    use openapp_widget::Styled as _;

    use openapp_geo::{Size, WidgetId};
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{Modifiers, ScrollPhase, UiEvent, WindowId};
    use openapp_text::{RichDocModel, RichStyle};
    use openapp_widget::WidgetApp;
    use openapp_widgets::{rich_doc_area_shared, RichDocArea};

    /// Production `RichDocArea::PAD` (content inset) — the transform constant
    /// the pins recompute the legacy formula against.
    const PAD: f32 = 16.0;

    /// A short window so an 8-paragraph document overflows and a wheel scroll
    /// leaves a real non-zero `scroll_y`.
    const WIN: Size = Size {
        width: 320.0,
        height: 160.0,
    };

    /// A multi-block document: `RichDocModel::new` seeds one paragraph (block
    /// 0); we append seven more so the stacked height exceeds `WIN.height`.
    fn multi_block_model() -> openapp_text::SharedRichDocModel {
        let mut m = RichDocModel::new();
        for i in 0..7 {
            m.push_paragraph(
                &format!("paragraph number {i} with enough text"),
                RichStyle::plain(),
            );
        }
        openapp_text::SharedRichDocModel::new(m)
    }

    fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
        let app = WidgetApp::new(move || {
            let area = rich_doc_area_shared(model.clone()).font_size(16.0);
            WidgetApp::root(area)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let root = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .root()
            .expect("root set");
        (h, root)
    }

    fn with_area<R>(
        h: &HeadlessHarness<WidgetApp>,
        root: WidgetId,
        f: impl FnOnce(&RichDocArea) -> R,
    ) -> R {
        let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .expect("root is a RichDocArea");
        f(area)
    }

    /// Mount, scroll the viewport down, and settle — the shared fixture: every
    /// pin runs against a genuinely-scrolled document (`scroll_y > 0`).
    fn scrolled_fixture() -> (HeadlessHarness<WidgetApp>, WidgetId) {
        let (mut h, root) = harness(multi_block_model());
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: ScrollPhase::Moved,
                pos: openapp_geo::space::Point::new(100.0, 80.0),
                delta_x: 0.0,
                delta_y: 90.0,
                modifiers: Modifiers::NONE,
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        (h, root)
    }

    #[test]
    fn block_window_origin_matches_legacy_linear_formula_when_scrolled() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            let n = a.model_rc_for_test().borrow().block_count();
            assert!(n >= 4, "fixture must be genuinely multi-block (got {n})");
            // NON-VACUITY: the wheel scroll left a real offset — the pins would
            // be trivially true at scroll_y == 0.
            let probe0 = a.probe_view_transform(0).expect("block 0 laid out");
            assert!(
                probe0.scroll_y > 0.0,
                "NON-VACUITY: the wheel scroll must leave scroll_y > 0 (got {})",
                probe0.scroll_y
            );
            for b in 0..n {
                let p = a
                    .probe_view_transform(b)
                    .unwrap_or_else(|| panic!("block {b} laid out"));
                // WINDOW-absolute text-origin — the hit-test / embed / object /
                // resize-handle sites' formula.
                let want: openapp_geo::space::Point<openapp_geo::space::Committed> =
                    openapp_geo::space::Point::new(
                        p.bounds.origin.x + PAD + p.entry_indent,
                        p.bounds.origin.y + PAD + p.entry_y - p.scroll_y,
                    );
                assert!(
                    (p.window_origin.x - want.x).abs() < 1e-3
                        && (p.window_origin.y - want.y).abs() < 1e-3,
                    "block {b}: window_origin {:?} != legacy {:?} \
                     (bounds.origin={:?} indent={} entry_y={} scroll={})",
                    p.window_origin,
                    want,
                    p.bounds.origin,
                    p.entry_indent,
                    p.entry_y,
                    p.scroll_y,
                );
            }
        });
    }

    #[test]
    fn block_local_origin_is_window_origin_minus_bounds_origin() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            let n = a.model_rc_for_test().borrow().block_count();
            for b in 0..n {
                let p = a
                    .probe_view_transform(b)
                    .unwrap_or_else(|| panic!("block {b} laid out"));
                // WIDGET-local text-origin — the paint / damage-band / a11y /
                // table-cell sites' formula (window − bounds.origin).
                let want: openapp_geo::space::Point<openapp_geo::space::Local> =
                    openapp_geo::space::Point::new(
                        PAD + p.entry_indent,
                        PAD + p.entry_y - p.scroll_y,
                    );
                assert!(
                    (p.local_origin.x - want.x).abs() < 1e-3
                        && (p.local_origin.y - want.y).abs() < 1e-3,
                    "block {b}: local_origin {:?} != legacy widget-local {:?}",
                    p.local_origin,
                    want,
                );
                assert!(
                    (p.local_origin.x - (p.window_origin.x - p.bounds.origin.x)).abs() < 1e-3
                        && (p.local_origin.y - (p.window_origin.y - p.bounds.origin.y)).abs()
                            < 1e-3,
                    "block {b}: widget-local must be window − bounds.origin",
                );
            }
        });
    }

    #[test]
    fn content_band_is_scroll_independent() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            let n = a.model_rc_for_test().borrow().block_count();
            for b in 0..n {
                let p = a
                    .probe_view_transform(b)
                    .unwrap_or_else(|| panic!("block {b} laid out"));
                // Scroll-independent content band — the scroll-to-caret /
                // scroll-match-into-view target space (`PAD + entry.y`).
                assert!(
                    (p.content_top - (PAD + p.entry_y)).abs() < 1e-3,
                    "block {b}: content_top {} != PAD + entry_y {}",
                    p.content_top,
                    PAD + p.entry_y,
                );
                assert!(
                    (p.content_bottom - (PAD + p.entry_y + p.entry_height)).abs() < 1e-3,
                    "block {b}: content_bottom {} != PAD + entry_y + height {}",
                    p.content_bottom,
                    PAD + p.entry_y + p.entry_height,
                );
            }
        });
    }

    #[test]
    fn hit_inverts_block_window_origin_for_a_visible_block() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            // The block whose row straddles the viewport mid-line is on-screen.
            let visible = a.view_visible_blocks_for_test(WIN.height);
            assert!(
                !visible.is_empty(),
                "a scrolled 8-paragraph doc must have visible blocks"
            );
            let b = visible.start;
            let p = a.probe_view_transform(b).expect("visible block laid out");
            // A point a few px into the block's text — the inverse map must
            // return this block plus that local delta (raw, unclamped).
            let (dx, dy) = (5.0_f32, 3.0_f32);
            let pos =
                openapp_geo::space::Point::new(p.window_origin.x + dx, p.window_origin.y + dy);
            let (hit_block, local) = a
                .view_hit_for_test(pos)
                .expect("a window point over a visible block resolves");
            assert_eq!(hit_block, b, "hit must land in the block it was aimed at");
            assert!(
                (local.x - dx).abs() < 1e-3 && (local.y - dy).abs() < 1e-3,
                "hit local {:?} must invert the window origin (+{dx},+{dy})",
                local,
            );
        });
    }

    #[test]
    fn content_extent_equals_last_content_band_plus_pad() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            let n = a.model_rc_for_test().borrow().block_count();
            let last = a.probe_view_transform(n - 1).expect("last block laid out");
            // content_extent = total_height + 2·PAD; the last block's
            // content_bottom is PAD + total_height, so extent = that + PAD.
            let extent = a.view_content_extent_for_test();
            assert!(
                (extent - (last.content_bottom + PAD)).abs() < 1e-3,
                "content_extent {} != last content_bottom + PAD {}",
                extent,
                last.content_bottom + PAD,
            );
        });
    }

    #[test]
    fn visible_blocks_matches_index_partition() {
        let (h, root) = scrolled_fixture();
        with_area(&h, root, |a| {
            let n = a.model_rc_for_test().borrow().block_count();
            let scroll = a.probe_view_transform(0).expect("block 0").scroll_y;
            // Recompute the paint-culling partition independently: the seam
            // culls against the content band `[scroll − PAD, scroll − PAD + vh)`
            // (block rows sorted by y; first/past are partition points).
            let vh = WIN.height;
            let lo = scroll - PAD;
            let hi = lo + vh;
            let mut first = n;
            let mut past = 0usize;
            for b in 0..n {
                let p = a.probe_view_transform(b).unwrap();
                // entry-space band [entry_y, entry_y + height].
                if p.entry_y + p.entry_height >= lo && b < first {
                    first = b;
                }
                if p.entry_y < hi {
                    past = b + 1;
                }
            }
            let expected = first.min(past)..past.max(first.min(past));
            let got = a.view_visible_blocks_for_test(vh);
            assert_eq!(
                got, expected,
                "seam visible range {got:?} must equal the index partition {expected:?}"
            );
        });
    }
}
