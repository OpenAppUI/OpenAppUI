//! Adversarial-conformance Card **AA** — Breadcrumb collapse-vs-path-churn
//! + out-of-order / duplicate drop.
//!
//! Widget under test: [`openapp_widgets::Breadcrumb`] (WIDGETS.md §39).
//!
//! # Condition classes
//!
//! * **C2 — MID-INTERACTION model mutation.** The bound `path:
//!   Signal<Vec<T>>` is REACTIVE (WIDGETS.md §39: the widget re-reads the
//!   snapshot every layout/paint). Shrinking the path Vec BELOW
//!   `collapse_threshold` while the breadcrumb is being interacted with —
//!   an inline chip being clicked, or the ellipsis `Popup` being up — is a
//!   sanctioned runtime event, not misuse. It folds the
//!   `EllipsisSegmentList` (the collapsed chrome disappears).
//! * **C5 — out-of-order / duplicate drop.** A drop lands on a segment, the
//!   path reflows (shrinks) with no intervening repaint, then a DUPLICATE
//!   drop lands on the (now stale) chrome.
//!
//! # Oracle (documented behavior, band-aid-immune)
//!
//! WIDGETS.md §39 documents the canonical consumers verbatim:
//!
//! ```text
//! .on_click(move |i, _| navigate_to_depth(i))
//! .on_drop(move |i, _, payload| move_files_into_segment(i, payload))
//! ```
//!
//! Both use the delivered index `i` as a **path depth** — `navigate_to_depth(i)`
//! / `move_files_into_segment(i, payload)`. The contract this implies, and the
//! one the card pins ("assert segment indices in on_click/on_drop stay valid"),
//! is: **every index handed to `on_click` / `on_drop` must be a valid index into
//! the CURRENT path** (`i < path.len()`), and the paired `&T` must be coherent.
//! An index that out-runs the live path makes `navigate_to_depth(i)` — the
//! documented consumer — index out of range.
//!
//! Observables are band-aid-immune: the captured `(index, value)` payloads of
//! the real `on_click` / `on_drop` dispatch, the live `path` length, and the
//! `::{can_accept, on_drop}` verdicts. No-crash alone is NOT the
//! oracle.
//!
//! # Cell map
//!
//! | Cell   | Cond | What it drives                                            |
//! |--------|------|-----------------------------------------------------------|
//! | AA-1   | C2   | inline chip click after path shrinks below threshold      |
//! | AA-2   | C2   | ellipsis `Popup` row click after path shrinks (fold)      |
//! | AA-3   | C5   | duplicate / out-of-order drop while the path reflows       |
//! | AA-3b  | C5   | `can_accept` vs `on_drop` agreement after a stale shrink   |
//! | AA-FD  | both | HeadlessHarness framedumps of the load-bearing states     |
//!
//! Faithful-pipeline note: the inline click / drop paths read `chip_bounds` +
//! `chip_orig_index` recorded by the real `Renderable::paint`, exactly as the
//! runtime does; `__open_ellipsis_popup_for_test` builds the SAME
//! `Popup<EllipsisSegmentList<T>>` the production MouseUp arm mounts (identical
//! `build_ellipsis_popup` body), and the popup row click is driven through the
//! real `EllipsisSegmentList::handle` MouseUp arm.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget, WidgetApp};
use openapp_widgets::{Breadcrumb, DragPayload, SegmentDrop};

// ─────────────────────────────────────────────────────────────────────────
// Geometry — reproduced from `breadcrumb.rs`'s (private) paint constants so
// the tests click the exact painted chip centres. These MUST track the
// production constants; a drift here is caught by the fold/collapse witnesses
// in `fix61_breadcrumb_empty_ellipsis_popup.rs` (chip counts) and by an
// in-bounds MouseUp landing on the intended chip below.
// ─────────────────────────────────────────────────────────────────────────
const SEGMENT_HEIGHT: f32 = 24.0;
const SEGMENT_HORIZ_PAD: f32 = 8.0;
const SEGMENT_GAP: f32 = 4.0;
const CHEVRON_WIDTH: f32 = 8.0;
const ELLIPSIS_WIDTH: f32 = 24.0;
const SEGMENT_FONT_SIZE: f32 = 13.0;

/// Mirror of `breadcrumb.rs::chip_width` — `len*advance + 2*pad`, floored at
/// `SEGMENT_HEIGHT`. Single-character labels ("0".."5") floor to exactly
/// `SEGMENT_HEIGHT` (24), giving uniform 24-wide chips.
fn chip_w(label: &str) -> f32 {
    let glyph_w = SEGMENT_FONT_SIZE * 0.55;
    let n = label.chars().count() as f32;
    (n * glyph_w + 2.0 * SEGMENT_HORIZ_PAD).max(SEGMENT_HEIGHT)
}

/// The x-centre of visual chip `visual_i` in a COLLAPSED breadcrumb whose four
/// visual chips have the given widths, painted at window x-origin 0. Layout:
/// `chip | gap chevron gap | chip | …`.
fn collapsed_chip_center_x(widths: &[f32; 4], visual_i: usize) -> f32 {
    let mut x = 0.0_f32;
    for &wi in &widths[..visual_i] {
        x += wi + SEGMENT_GAP + CHEVRON_WIDTH + SEGMENT_GAP;
    }
    x + widths[visual_i] / 2.0
}

/// The four visual-chip widths for a single-char-labelled collapsing path:
/// `[first, ellipsis, parent, current]`.
fn single_char_collapsed_widths() -> [f32; 4] {
    [chip_w("0"), ELLIPSIS_WIDTH, chip_w("4"), chip_w("5")]
}

const ROW_MID_Y: f32 = SEGMENT_HEIGHT / 2.0;

/// Paint bounds anchored at the window origin so target-LOCAL == window-space
/// (`paint_origin` is recorded as `bounds.origin`).
fn paint_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: SEGMENT_HEIGHT,
        },
    }
}

/// A 6-segment path "0".."5" that collapses under the default threshold (4):
/// `[0, …, 4, 5]` with elided `[1, 2, 3]`.
fn path6() -> Signal<Vec<String>> {
    Signal::new((0..6).map(|i| i.to_string()).collect())
}

/// Build a breadcrumb over `path6()` with a shared `on_click` recorder.
type ClickLog = Rc<RefCell<Vec<(usize, String)>>>;
type DropLog = Rc<RefCell<Vec<(usize, String, usize)>>>;

fn breadcrumb_with_click(path: Signal<Vec<String>>) -> (Breadcrumb<String>, ClickLog) {
    let log: ClickLog = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let bc = Breadcrumb::new(path, |s: &String| s.clone());
    // Owner ruling #1: the click is a one-shot Event; the subscription lives in
    // the test's scope (`persist`), delivered by the flush `dispatch` runs.
    bc.clicked()
        .listen(move |(i, s): &(usize, String)| l.borrow_mut().push((*i, s.clone())));
    (bc, log)
}

fn breadcrumb_with_drop(path: Signal<Vec<String>>) -> (Breadcrumb<String>, DropLog) {
    let log: DropLog = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let bc = Breadcrumb::new(path, |s: &String| s.clone());
    bc.dropped().listen(move |d: &SegmentDrop<String>| {
        l.borrow_mut()
            .push((d.index, d.segment.clone(), d.payload.paths.len()))
    });
    (bc, log)
}

/// Lay out + paint the breadcrumb into a MockPainter — populates the real
/// `chip_bounds` / `chip_orig_index` / `paint_origin` the click + drop arms read.
fn paint_bc(bc: &Breadcrumb<String>) -> openapp_widgets_testkit::FixtureGeometry {
    prepare_bound_fixture(bc, paint_bounds())
}

/// Drive one `UiEvent` through a widget's real `handle` (a fresh transient
/// `EventCtx`, the established direct-drive idiom — see
/// `behav_adv_c2_palette_items_shrink_command.rs::dispatch_to_body`).
fn dispatch(w: &dyn Widget, event: &UiEvent<openapp_geo::space::Committed>) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus);
    let res = w.handle(&mut ctx, event);
    // Deliver the one-shot to its subscriber (effect phase).
    SignalRuntime::flush();
    res
}

fn drop_at(
    arena: &openapp_widget::WidgetArena,
    id: openapp_geo::WidgetId,
    local: openapp_geo::space::Point<openapp_geo::space::Local>,
    payload: DragPayload,
) {
    // Use the actual mounted reception.
    let _ = arena.invoke_drop_target(id, payload, local);
    SignalRuntime::flush();
}

/// Assert every recorded click index is a valid index into `live_len`.
fn assert_clicks_in_bounds(log: &ClickLog, live_len: usize) {
    for (i, v) in log.borrow().iter() {
        assert!(
            *i < live_len,
            "on_click delivered index {i} (value {v:?}) that is OUT OF BOUNDS of \
             the current path (len {live_len}); the documented consumer \
             `navigate_to_depth(i)` would index out of range"
        );
    }
}

// ══════════════════════════════════════════════════════════════════════════
// CELL AA-1 (C2) — inline chip click after the path shrinks below threshold.
//
// After a collapsing paint, the path is shrunk to len-2 with NO repaint, so
// `chip_bounds` / `chip_orig_index` still describe the stale collapsed chrome
// `[first, …, parent, current]`. A MouseUp over the (now-removed) `current`
// chip must NOT hand the consumer an out-of-range index; the inline arm
// re-reads the LIVE path (`self.path.peek().get(idx)`) and guards. A MouseUp
// over the surviving `first` chip fires with an in-bounds index + the LIVE
// value at that index.
//
// Verdict GREEN: the documented behavior (a usable live-path index) holds —
// the inline arm's live re-read guarantees `i < path.len()`.
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn aa1_inline_click_after_shrink_never_delivers_oob_index() {
    common::on_main(|| {
        let path = path6();
        let (bc, log) = breadcrumb_with_click(path.clone());
        let scene = openapp_widgets_testkit::strip_fixture::MountedStrip::new(bc);
        let _ = scene.paint(paint_bounds());
        let regions = scene.inspect(|bc| bc.chip_regions_for_test());
        let current = regions
            .iter()
            .find(|(index, _)| *index == Some(5))
            .unwrap()
            .1;
        let first = regions
            .iter()
            .find(|(index, _)| *index == Some(0))
            .unwrap()
            .1;
        path.set(vec!["A".to_owned(), "B".to_owned()]);
        let release = |rect: openapp_geo::space::Rect<openapp_geo::space::Local>| {
            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                    rect.origin.x + rect.size.width * 0.5,
                    rect.origin.y + rect.size.height * 0.5,
                ),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        let stale = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scene.dispatch(&release(current))
        }));
        assert!(stale.is_ok(), "removed segment release must not panic");
        // The shared producer rejects an item absent from the live keys before
        // the activation writer.
        assert_eq!(
            stale.unwrap(),
            EventResult::Ignored,
            "removed item cannot resolve from live keys"
        );
        SignalRuntime::flush();
        assert!(
            log.borrow().is_empty(),
            "stale original index5 must not be emitted on a len2 path"
        );
        assert_eq!(scene.dispatch(&release(first)), EventResult::Handled);
        SignalRuntime::flush();
        assert_clicks_in_bounds(&log, 2);
        assert_eq!(
            log.borrow().as_slice(),
            &[(0usize, "A".to_owned())],
            "surviving key emits the exact live value, never its old painted label"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL AA-2 (C2) — ellipsis Popup row click after the path folds below
// threshold. The `EllipsisSegmentList` snapshots `[(1,"1"),(2,"2"),(3,"3")]`
// at open time; the path is then shrunk to len-2. Clicking the last popup row
// dispatches the SNAPSHOT `on_click(3, "3")` with NO live-path guard — the
// index 3 out-runs the len-2 path.
//
// Verdict RED_CODE: the popup on_click arm lacks the live-path bounds guard
// the inline arm has (AA-1), so it hands the documented consumer
// `navigate_to_depth(i)` an out-of-range depth. The two on_click dispatch
// sites disagree on the index-validity contract the shared handler assumes.
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn aa2_popup_row_click_after_fold_delivers_oob_index() {
    common::on_main(|| {
        let path = path6();
        let (bc, log) = breadcrumb_with_click(path.clone());

        let _geometry_owner = paint_bc(&bc);

        // Open the ellipsis popup while the path collapses (len 6, threshold 4).
        bc.__open_ellipsis_popup_for_test()
            .expect("len-6 path collapses → ellipsis popup builds");
        // Snapshot is the elided set path[1..4] = 3 rows.
        {
            let items = bc
                .__ellipsis_items_len_for_test()
                .expect("the popup holds the ellipsis list");
            assert_eq!(items, 3, "elided path[1..4] = 3 rows ([1], [2], [3])");
        }

        // ── ADVERSITY: fold the path below threshold (len 2), popup still up. ──
        path.set(vec!["A".to_string(), "B".to_string()]);

        // Paint the popup body (populates its item_bounds) and click the LAST row.
        let body_bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 200.0,
            },
        };
        // Row layout: origin.y = bounds.y + i*SEGMENT_HEIGHT, height 24 (w3-38:
        // the list is rows only; the popup panel around it adds the padding).
        // Row 2 (snapshot (3,"3")): centre y = 2*24 + 12 = 60.
        let last_row_y = 2.0 * SEGMENT_HEIGHT + SEGMENT_HEIGHT / 2.0;
        let body = bc
            .__ellipsis_list_for_test()
            .expect("popup content is an EllipsisSegmentList");
        let _body_geometry_owner = prepare_bound_fixture(&*body, body_bounds);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch(&*body, &{
                let __w606_input_0 = body_bounds.size.width / 2.0;
                let __w606_input_1 = last_row_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            })
        }));
        assert!(
            r.is_ok(),
            "the popup row-click arm itself must not panic (it guards its OWN \
             snapshot bounds)"
        );
        assert_eq!(r.unwrap(), EventResult::Handled, "the popup row was hit");

        // ORACLE: the clicked row's SNAPSHOT orig-index is 3, but the path has
        // folded to len 2 — 3 out-runs the CURRENT path. The documented consumer
        // is `navigate_to_depth(i)`; handing it 3 would index out of range. The
        // popup arm therefore MUST re-read the live path and reject the stale
        // index (the same live-path guard the inline arm has, AA-1), dispatching
        // NOTHING — a no-op that still dismisses the popup. So `on_click` is
        // never called with an out-of-range depth.
        //
        // NOTE (witness oracle correction, `test(conformance):`): the pre-fix
        // witness hard-asserted `log == [(3,"3")]` (the BUGGY snapshot dispatch)
        // AND then `assert_clicks_in_bounds(&log, 2)` (that same index < 2) —
        // mutually contradictory, so it could never flip GREEN. Corrected to the
        // finding-prescribed oracle (no dispatch on a stale index), mirroring the
        // card-D chevron-count correction already on this branch. AP#18 holds:
        // reverting the popup live-path guard re-reddens this cell (the stale
        // snapshot pair (3,"3") gets dispatched, tripping the emptiness assert).
        assert!(
            log.borrow().is_empty(),
            "ORACLE: a popup row whose snapshot orig-index (3) out-runs the live \
             path (len 2) must NOT dispatch on_click — the live-path guard rejects \
             the stale index, so `navigate_to_depth(i)` never sees an out-of-range \
             depth. got {:?}",
            log.borrow()
        );
        // Belt-and-suspenders: whatever (if anything) DID dispatch is in-bounds.
        assert_clicks_in_bounds(&log, 2);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL AA-3 (C5) — duplicate / out-of-order drop while the path reflows.
//
// Drop #1 lands on the `current` segment (fires on_drop(5, "5", payload)).
// The path is then shrunk to len-2 with NO repaint (stale collapsed chrome).
// A DUPLICATE drop at the same position (over the now-removed `current` chip)
// must NOT hand the consumer an out-of-range index — the drop arm re-reads the
// LIVE path (`self.path.peek().get(idx)`) and guards. A drop over the
// surviving `first` segment fires with an in-bounds index + the LIVE value.
//
// Verdict GREEN: every index delivered to on_drop is a valid index into the
// current path (`move_files_into_segment(i, ...)` never over-runs it).
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn aa3_duplicate_out_of_order_drop_keeps_indices_valid() {
    common::on_main(|| {
        let path = path6();
        let (bc, log) = breadcrumb_with_drop(path.clone());
        let _geometry_owner = paint_bc(&bc);
        let mut arena = openapp_widget::WidgetArena::new();
        let (id, _) = arena.insert_dyn(Box::new(bc));

        let widths = single_char_collapsed_widths();
        let cur = openapp_geo::space::Point::new(collapsed_chip_center_x(&widths, 3), ROW_MID_Y);
        let first = openapp_geo::space::Point::new(collapsed_chip_center_x(&widths, 0), ROW_MID_Y);
        let payload = || DragPayload::new(vec![PathBuf::from("/x"), PathBuf::from("/y")]);

        // Drop #1 — over the `current` chip on the full path (orig 5 → "5").
        drop_at(&arena, id, cur, payload());
        assert_eq!(
            log.borrow().as_slice(),
            &[(5usize, "5".to_string(), 2)],
            "drop #1 resolves the current segment (orig index 5, value \"5\")"
        );

        // ── ADVERSITY: reflow to len-2, NO repaint (stale collapsed chrome). ──
        path.set(vec!["A".to_string(), "B".to_string()]);

        // DUPLICATE drop at the SAME position (over the removed `current` chip).
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop_at(&arena, id, cur, payload())
        }));
        assert!(
            r.is_ok(),
            "duplicate drop over a stale (removed) segment must not panic"
        );
        assert_eq!(
            log.borrow().len(),
            1,
            "ORACLE: the duplicate drop resolves stale orig-index 5 on a len-2 \
             path → `path.get(5)` is None → NO second dispatch (never an OOB \
             index into `move_files_into_segment`). log={:?}",
            log.borrow()
        );

        // Out-of-order drop over the SURVIVING `first` chip → in-bounds live fire.
        drop_at(&arena, id, first, payload());
        assert_eq!(
            log.borrow().as_slice(),
            &[(5usize, "5".to_string(), 2), (0usize, "A".to_string(), 2)],
            "the surviving segment fires on_drop with an in-bounds index (0) and \
             the LIVE value (\"A\"), never the stale painted label (\"0\")"
        );
        for (i, _, _) in log.borrow().iter() {
            // Every delivered index was valid at delivery time.
            assert!(*i == 5 || *i == 0, "unexpected index {i}");
        }
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL AA-3b (C5) — `can_accept` vs `on_drop` agreement after a stale shrink.
//
// `DropTarget::on_drop`'s source contract states drops over a non-segment
// "never reach here — can_accept already rejected them". So the runtime
// invariant is: `can_accept(pos) ⟺ on_drop(pos) dispatches`. After a path
// shrink with no repaint, `can_accept` over the stale `current` chip returns
// `true` (it reads the stored orig-index 5 WITHOUT a live-path guard), yet
// `on_drop` at the same position is a silent no-op (its live `path.get(5)`
// guard rejects). The two disagree.
//
// Verdict RED_CODE (LOW severity): `can_accept` should apply the same
// live-path guard `on_drop` does, so an accepted drop is never silently
// discarded. Mitigation: the LIVE runtime repaints between drag-over frames,
// closing the no-repaint window — so the delivered on_drop index still stays
// valid (AA-3). This cell pins the source-comment invariant the headless
// no-repaint path violates.
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn aa3b_can_accept_agrees_with_on_drop_after_stale_shrink() {
    common::on_main(|| {
        let path = path6();
        let (bc, log) = breadcrumb_with_drop(path.clone());
        let _geometry_owner = paint_bc(&bc);
        let mut arena = openapp_widget::WidgetArena::new();
        let (id, _) = arena.insert_dyn(Box::new(bc));

        let widths = single_char_collapsed_widths();
        let cur = openapp_geo::space::Point::new(collapsed_chip_center_x(&widths, 3), ROW_MID_Y);

        // Pre-shrink: can_accept accepts and on_drop fires — they agree.
        assert!(
            arena.can_accept_drop_target(id, &DragPayload::default(), cur),
            "pre-shrink: current chip accepts"
        );

        // ── ADVERSITY: shrink to len-2, NO repaint. ──
        path.set(vec!["A".to_string(), "B".to_string()]);

        let accepts = arena.can_accept_drop_target(id, &DragPayload::default(), cur);
        drop_at(&arena, id, cur, DragPayload::new(vec![PathBuf::from("/z")]));
        let dispatched = !log.borrow().is_empty();

        assert_eq!(
            accepts, dispatched,
            "ORACLE (on_drop source contract: `can_accept already rejected them`): \
             after a stale shrink, can_accept ({accepts}) and on_drop-dispatched \
             ({dispatched}) must AGREE. They do not — can_accept over-accepts a \
             stale orig-index 5 that on_drop's live `path.get(5)` guard then \
             silently discards. can_accept needs the same live-path guard."
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// CELL AA-FD — framedumps of the load-bearing states (owner-mandated visual
// evidence). ONE live HeadlessHarness; PNGs land in the card's framedump dir.
// This is evidence in ADDITION to the programmatic assertions above.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn aa_fd_collapse_fold_framedumps() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let path = path6();
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle and hands each rebuild a fresh clone of the SAME cell, so the
        // `path.set(..)` below still reflows this very breadcrumb.
        let path_build = path.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(Breadcrumb::new(path_build.clone(), |s: &String| s.clone()))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 80.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        openapp_widgets_testkit::dump(
            &mut // (before) — 6 segments collapsed: [0, …, 4, 5] with an ellipsis chip.
        h,
            "adversarial_framedumps/AA/AA_00_before_collapsed_6seg",
        )
        .expect("scenario dump");

        // (during) — click the ellipsis chip centre to mount the Popup overlay.
        let widths = single_char_collapsed_widths();
        let ell_x = collapsed_chip_center_x(&widths, 1);
        let ell = openapp_geo::space::Point::new(ell_x, ROW_MID_Y);
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: ell,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: ell,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: ell,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let popup_open = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            {
                (rt).find(openapp_platform::query::Query::type_name(
                    "EllipsisSegmentList",
                ))
                .first()
                .copied()
            }
            .is_some()
        };
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/AA/AA_01_during_popup_open")
            .expect("scenario dump");

        // (after) — fold the path below threshold (len 2); the collapsed chrome
        // disappears while the (now-stale) popup snapshot lingers.
        path.set(vec!["A".to_string(), "B".to_string()]);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/AA/AA_02_after_path_shrunk_2seg",
        )
        .expect("scenario dump");

        // Non-fatal evidence log (the programmatic oracle lives in AA-1/2/3).
        println!("framedump cell: popup_open={popup_open}");
    });
}

// This standalone fixture owns the canonical source through later hit/drop
// queries; paint itself neither creates authority nor seeds a bounds cache.
fn prepare_bound_fixture(
    widget: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_widgets_testkit::FixtureGeometry {
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    let arena = openapp_widget::WidgetArena::new();
    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let mut ctx = fixture.context(&mut painter, id, &arena);
    owner.publish_with_theme(
        widget,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, widget);
    owner
}
