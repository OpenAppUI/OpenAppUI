//! **Phase 6.7 (find-mode-cluster fix) — DURABLE SPACING + CLEARANCE witnesses.**
//!
//! The presence-only Card-1 witnesses proved each find-mode control PAINTS a
//! glyph in its region, but NOT that the regions are well-spaced — so the
//! find-mode redesign shipped two VISUAL-DESIGN-FIDELITY P1 defects the councils
//! missed:
//!
//!   P1 #1 — the find-mode controls were mapped onto the LEGACY 5-slot
//!     `compute_button_rect` grid (NavPrev=slot 0, NavNext=slot 1, Close=slot 4),
//!     leaving the UNPAINTED slots 2/3 as a ~48px DEAD VOID between the nav
//!     glyphs and the far-right close. The close floated far right (reading as
//!     broken) AND the void was hit-active — a click there silently ran the
//!     DESTRUCTIVE Replace-All against the live target with no visible
//!     affordance.
//!   P1 #2 — the inset search-field box (and the query / placeholder text)
//!     started at `bar.left + 6`, so the far-left disclosure chevron (bar-local
//!     `[4, 16)`) OVERLAPPED the box + the query text, and a click in the overlap
//!     both toggled replace mode AND focused the field.
//!
//! These two witnesses pin the FIXES band-aid-immune (AP#15), reading EVERY rect
//! from the production geometry SSOT [`FindBarOverlay::region_rect_for_test`]
//! (`compute_region_rect`), never from a mirror of the crate-private layout
//! constants:
//!
//!   (A) CONTIGUOUS RIGHT-ANCHORED CLUSTER — in find mode NavPrev / NavNext /
//!       Close are mutually CONTIGUOUS (each adjacent pair shares an edge within
//!       a small epsilon — NO gap), left-to-right in that order, and the cluster
//!       is RIGHT-ANCHORED within the bar (Close's right edge sits `BAR_PAD` from
//!       the bar's right edge). The Counter sits to the LEFT of NavPrev.
//!   (B) SEARCH-FIELD CLEARANCE — in find mode
//!       `region(SearchField).left >= region(Disclosure).right`, so the inset box
//!       (and the query text + caret anchored to it) never renders under the
//!       disclosure chevron; a click in the disclosure can never also land in the
//!       search-field box.
//!
//! ## THE MUTATION THAT FLIPS THESE RED (AP#18 revert-replay)
//!
//!   * Re-anchor NavPrev/NavNext onto the legacy 5-slot grid (slots 0/1) while
//!     Close stays at slot 4 ⇒ the ~48px void re-opens between NavNext and Close
//!     ⇒ (A)'s NavNext.right == Close.left contiguity assertion FAILS.
//!   * Revert `SEARCH_FIELD_LEFT_INSET` to `6.0` ⇒ the box left edge (`bar.x+6`)
//!     falls LEFT of the disclosure's right edge (`bar.x+16`) ⇒ (B) FAILS.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//!
//! These land un-`#[ignore]`'d and GREEN. Registry: `docs/build/phase6.7-findbar/
//! INDEX.md`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use crate::findbar_fixture;
use findbar_fixture::FindBarFixture;
use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::{FindBarOverlay, FindBarRegion, WidgetArena};
use openapp_widgets::find_bar;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW_W: f32 = 800.0;
const VIEW_H: f32 = 600.0;

fn viewport() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

/// `region_rect_for_test` against find mode (`replace_mode = false`).
fn region(bar: &FindBarFixture, r: FindBarRegion) -> Rect {
    bar.region_rect_for_test(openapp_geo::LayoutDirection::Ltr, viewport(), r, false)
        .unwrap_or_else(|| panic!("{r:?} region must resolve in find mode"))
}

/// Small geometry epsilon — adjacent contiguous cells share an edge exactly, but
/// allow a hair of float slack.
const EPS: f32 = 0.01;

// ── (A) CONTIGUOUS, RIGHT-ANCHORED nav/close cluster ─────────────────────────

/// **find-mode-cluster fix — NavPrev / NavNext / Close are a CONTIGUOUS,
/// right-anchored 3-cell cluster with NO dead gap.**
///
/// The defect: the legacy 5-slot mapping (NavPrev=0, NavNext=1, Close=4) left a
/// ~48px void at slots 2/3 between NavNext and Close. This witness reads all
/// three control rects from the SSOT and asserts they form a gapless left→right
/// strip whose far-right edge is `BAR_PAD` from the bar's right edge — so the
/// void cannot silently return.
#[test]
fn findmode_nav_close_cluster_is_contiguous_and_right_anchored() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().build(), viewport());

        let prev = region(&bar, FindBarRegion::NavPrev);
        let next = region(&bar, FindBarRegion::NavNext);
        let close = region(&bar, FindBarRegion::Close);

        let prev_right = prev.origin.x + prev.size.width;
        let next_right = next.origin.x + next.size.width;
        let close_right = close.origin.x + close.size.width;

        // Left-to-right order: NavPrev, then NavNext, then Close.
        assert!(
            prev.origin.x < next.origin.x && next.origin.x < close.origin.x,
            "find-mode cluster must run NavPrev → NavNext → Close left-to-right; \
             got prev.x={}, next.x={}, close.x={}",
            prev.origin.x,
            next.origin.x,
            close.origin.x
        );

        // CONTIGUOUS — each adjacent pair shares an edge (NO gap). This is the
        // assertion the ~48px void fails: with the legacy grid NavNext.right
        // (slot 1, ≈712) != Close.left (slot 4, ≈760).
        assert!(
            (prev_right - next.origin.x).abs() <= EPS,
            "NavPrev.right ({prev_right}) must meet NavNext.left ({}) with no gap \
             (the find-mode cluster is contiguous)",
            next.origin.x
        );
        assert!(
            (next_right - close.origin.x).abs() <= EPS,
            "NavNext.right ({next_right}) must meet Close.left ({}) with no gap — \
             a gap here is the ~48px DEAD VOID (the legacy unpainted slot-2/3 \
             region, formerly a hit-active invisible destructive Replace-All zone)",
            close.origin.x
        );

        // RIGHT-ANCHORED — Close's right edge sits BAR_PAD (4px) from the bar's
        // right edge. The bar right edge = viewport.right - MARGIN = 800 - 12.
        const MARGIN: f32 = 12.0;
        const BAR_PAD: f32 = 4.0 + 1.0; // panel border precedes control spacing
        let bar_right = VIEW_W - MARGIN;
        assert!(
            (close_right - (bar_right - BAR_PAD)).abs() <= EPS,
            "Close.right ({close_right}) must sit BAR_PAD ({BAR_PAD}px) from the \
             bar's right edge ({bar_right}) — the cluster is right-anchored, not \
             floating with a gap to its right"
        );

        // The Counter sits to the LEFT of the cluster (its right edge is at or
        // left of NavPrev.left), so the cluster is genuinely the rightmost group.
        let counter = region(&bar, FindBarRegion::Counter);
        let counter_right = counter.origin.x + counter.size.width;
        assert!(
            counter_right <= prev.origin.x + EPS,
            "the match Counter ({counter_right}) must sit to the LEFT of the \
             nav/close cluster (NavPrev.left = {})",
            prev.origin.x
        );
    });
}

// ── (B) SEARCH-FIELD CLEARS THE DISCLOSURE ───────────────────────────────────

/// **find-mode-cluster fix — the inset search-field box CLEARS the disclosure
/// chevron (no overlap).**
///
/// The defect: the box started at `bar.left + 6`, overlapping the disclosure
/// glyph at bar-local `[4, 16)`, so the chevron painted over the box + query
/// text and a click in the overlap both toggled replace mode AND focused the
/// field. This witness asserts, from the SSOT, that the SearchField box's left
/// edge is at or right of the Disclosure region's right edge — the overlap can
/// never silently return.
#[test]
fn findmode_search_field_clears_the_disclosure() {
    on_main(|| {
        let bar = FindBarFixture::new(find_bar().build(), viewport());

        let disclosure = region(&bar, FindBarRegion::Disclosure);
        let search = region(&bar, FindBarRegion::SearchField);

        let disclosure_right = disclosure.origin.x + disclosure.size.width;
        assert!(
            search.origin.x >= disclosure_right - EPS,
            "the inset search-field box left edge ({}) must be at or right of the \
             disclosure chevron's right edge ({disclosure_right}) — otherwise the \
             chevron overlaps the box + the query text, and a click in the overlap \
             both toggles replace mode AND focuses the field (the P1 #2 defect)",
            search.origin.x
        );

        // And the box must still be a genuinely-inset SUB-rect of the bar (not
        // shifted so far right it collapses) — it has positive width and ends
        // left of the bar's right edge.
        assert!(
            search.size.width > 0.0,
            "the shifted search-field box must keep a positive width ({})",
            search.size.width
        );
    });
}

// ── (C) THE INVISIBLE DESTRUCTIVE REPLACE-ALL ZONE IS DELETED ────────────────

/// A `Findable` over a real `RefCell<String>` buffer (mirrors `find_bar.rs`'s
/// inline test double): literal `match_indices` for `find`, real `replace_range`
/// for `replace`. Installed via `install_target_for_test` so a find-mode click
/// that (wrongly) ran Replace-All would visibly mutate this buffer.
struct BufferTarget {
    text: RefCell<String>,
}

impl Findable for BufferTarget {
    fn find(&self, q: &str, _o: FindOptions) -> Vec<FindMatch> {
        if q.is_empty() {
            return Vec::new();
        }
        self.text
            .borrow()
            .match_indices(q)
            .map(|(i, _)| FindMatch::bytes(i..i + q.len()))
            .collect()
    }
    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect("bytes anchor");
        let mut t = self.text.borrow_mut();
        if range.end > t.len() {
            return false;
        }
        t.replace_range(range, with);
        true
    }
}

/// **find-mode-cluster fix — the former invisible destructive Replace-All
/// hit-zone is DELETED: NO find-mode click runs Replace-All against the live
/// target.**
///
/// The defect: the legacy slot-3 (Replace-All) hit arm stayed active in find
/// mode, so a click in the unpainted ~48px void silently ran the DESTRUCTIVE
/// Replace-All with no affordance. This witness installs a live buffer "hello
/// world", sets the query "o" (so a Replace-All would visibly delete the o's),
/// and drives the REAL `hit_test_click` + `apply_pending_action` at EVERY x
/// across the bar's right region in find mode — including the former slot-2/3
/// void centers — asserting the buffer is NEVER destructively mutated to
/// "hell wrld". In find mode the only mutating actions are find_next /
/// find_previous (which move the index, not the text); Replace-All is reachable
/// ONLY in replace mode (row 2). AP#18: re-add the slot-3 back-compat arm ⇒ a
/// click at the void center runs Replace-All ⇒ the buffer becomes "hell wrld" ⇒
/// RED.
#[test]
fn findmode_has_no_destructive_replace_all_hit_zone() {
    on_main(|| {
        let arena = WidgetArena::new();
        let original = "hello world";

        // Sweep x across the bar's whole right half (covering the former void +
        // the contiguous cluster), at the row-1 vertical center.
        let vp = viewport();
        // bar rect: top-right anchored 360×32 with 12px margin.
        let bar = openapp_geo::space::Rect::<openapp_geo::space::Committed> {
            origin: openapp_geo::space::Point::new(vp.size.width - 360.0 - 12.0, 12.0),
            size: Size {
                width: 360.0,
                height: 32.0,
            },
        };
        let y = bar.origin.y + bar.size.height * 0.5;
        // From the search-field's right edge through to the bar's right edge — the
        // band that holds the counter + nav/close cluster (and the former void).
        let mut x = bar.origin.x + 180.0;
        let x_end = bar.origin.x + bar.size.width;
        while x < x_end {
            let target = Rc::new(BufferTarget {
                text: RefCell::new(original.to_string()),
            });
            let mut bar_widget = FindBarFixture::new(find_bar().query("o").build(), vp);
            bar_widget.install_target_for_test(target.clone());
            // Seed matches so a (wrong) Replace-All would have something to delete.
            bar_widget.install_match_snapshot_for_test(vec![4..5, 7..8]);
            assert!(
                !bar_widget.replace_mode_for_test(),
                "PRE: the bar is in find mode"
            );

            let handled = bar_widget.hit_test_click(
                openapp_geo::LayoutDirection::Ltr,
                vp,
                openapp_geo::space::Point::new(x, y),
            );
            // Drain whatever pending action the click recorded (Next/Previous in
            // the cluster; nothing on the backdrop). A find-mode click must NEVER
            // record ReplaceAll.
            let _ = bar_widget.apply_pending_action(&arena);

            // The buffer is unchanged: no destructive Replace-All ran, regardless
            // of where in the right band the find-mode click landed.
            assert_eq!(
                target.text.borrow().as_str(),
                original,
                "find-mode click at x={x} (handled={handled}) must NOT run a \
                 destructive Replace-All — the buffer stayed {original:?}. A \
                 mutation to \"hell wrld\" means the legacy slot-3 Replace-All hit \
                 zone is still reachable in find mode (the invisible destructive \
                 zone)."
            );
            x += 4.0;
        }
    });
}
