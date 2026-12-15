//! **Card BC — `ColumnView<M>`: injectable/seedable `.selection()` (S3) +
//! `.cell_template()` (S2).** Band-aid-immune witnesses through the REAL paint
//! op-stream (`MockPainter`) + the public `selection_path` Signal, all under
//! `on_main` + `SignalScope::run`.
//!
//! # S3 — `.selection(Signal<Vec<NodeId>>)` SHARES a caller-owned signal
//!
//! Today `ColumnView` hard-codes its `selection_path: Signal::new(Vec::new())`
//! in the `column_view()` ctor and exposes only a *read* accessor
//! (`selection_path_signal()`), so the selection can be observed but NOT driven
//! or SEEDED from the outside. That is asymmetric with the sibling collection
//! widgets — `ListView::selection(Signal<Selection<usize>>)`
//! (`list_view.rs`) and `TableView::selected(Signal<Option<usize>>)`
//! (`table_view.rs`), both of which take a caller-owned signal and SHARE it.
//!
//! The two S3 arms pin the SHARE + SEED contracts:
//!
//! - **SHARE** (`..selection_shares_caller_signal`): after
//!   `column_view(model).selection(sig)`, a `sig.set(openapp_model::Selection::single(APPLES))` on the
//!   CALLER's handle is observed through the widget's own
//!   `selection_path_signal()` AND the next paint repopulates column 1 with
//!   `APPLES`' children. A COPY (fresh signal seeded from the caller's value)
//!   fails the observed-set assertion.
//! - **SEED** (`..selection_seeded_before_build_paints_seeded_column`): seeding
//!   `sig` to `vec![APPLES]` BEFORE `.selection(sig)` paints the seeded deeper
//!   column on the FIRST frame — no interaction required.
//!
//! # S2 — `.cell_template()` renders a richer cell than plain `to_string`
//!
//! Today each row is drawn Display-only via `model.item(child).to_string()` —
//! no leading icon, no disclosure affordance for expandable nodes. The
//! `.cell_template(Fn(&Item) -> TreeCell)` builder lets a caller supply a
//! focused [`TreeCell`] descriptor (the w6-07a name of the former `ColumnCell`) (leading icon + label); ColumnView draws a
//! model-driven disclosure chevron ([`COLUMN_DISCLOSURE_GLYPH`], a template
//! icon since card glyph-icons) for expandable
//! rows on the template path. The default (no template) path stays the plain
//! label.
//!
//! `..cell_template_renders_template_not_plain_label` pins, against the plain
//! baseline:
//!  1. the TEMPLATE's decorated label (`"» Apples"`) is the drawn paragraph and
//!     the plain `to_string` (`"Apples"`) is NOT — matched by the paragraph
//!     `cache_key` (which fingerprints the exact string) so a stub that keeps
//!     drawing the plain label re-REDs;
//!  2. the leading ICON draws once per column-0 row (3 `draw_image`
//!     destinations left of the disclosure band), zero on the plain path;
//!  3. the disclosure chevron is drawn for EXACTLY the 2 expandable rows
//!     (Apples, Cherries) and not for the leaf (Bananas): `draw_image`
//!     destinations centred in column 0's trailing disclosure band.
//!
//! # AP#18 revert-replay
//!
//! Neuter `.selection()` to a no-op (keep the internal signal) → the SHARE +
//! SEED arms re-RED. Neuter `paint_column`'s template branch (always take the
//! plain path) → all three S2 assertions re-RED. Replaying both greens them.
//!
//! DO NOT delete, `#[ignore]`, or weaken this test.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_model::MapTreeModel;
use openapp_paint::test_support::mock::{MockPainter, ParagraphRecord};
use openapp_paint::{Icon, PaintCacheKey, Paragraph};
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;
use openapp_widgets::column_view::{COLUMN_DISCLOSURE_WIDTH, COLUMN_WIDTH};
use openapp_widgets::{column_view, ColumnView, TreeCell};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Per-column geometry ─────────────────────────────────────────────────────
const COL_W: f32 = COLUMN_WIDTH;
const VIEW_W: f32 = COL_W * 3.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

// ── The Miller fixture tree (a REAL `MapTreeModel`) ─────────────────────────
//
//   0 (root)
//   ├── 10  "Apples"   ──► children 100,101,102   (expandable)
//   ├── 11  "Bananas"  ──► (leaf)
//   └── 12  "Cherries" ──► children 120,121        (expandable)
const ROOT: u64 = 0;
const APPLES: u64 = 10;
const APPLES_CHILDREN: [u64; 3] = [100, 101, 102];

fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, 11, "Bananas".into()).unwrap();
    t.insert_child(ROOT, 12, "Cherries".into()).unwrap();
    t.insert_child(APPLES, APPLES_CHILDREN[0], "Granny Smith".into())
        .unwrap();
    t.insert_child(APPLES, APPLES_CHILDREN[1], "Fuji".into())
        .unwrap();
    t.insert_child(APPLES, APPLES_CHILDREN[2], "Gala".into())
        .unwrap();
    t.insert_child(12, 120, "Bing".into()).unwrap();
    t.insert_child(12, 121, "Rainier".into()).unwrap();
    t
}

// ── Op-stream helpers ───────────────────────────────────────────────────────

/// Count `DrawParagraph` ops whose `origin.x` lands in column `i`'s x-band.
fn paragraphs_in_column(mock: &MockPainter, i: usize) -> usize {
    let lo = i as f32 * COL_W;
    let hi = (i as f32 + 1.0) * COL_W;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|o| o.x >= lo && o.x < hi)
        .count()
}

/// The `ParagraphRecord`s whose `origin.x` lands in column `i`'s x-band.
fn records_in_column(mock: &MockPainter, i: usize) -> Vec<ParagraphRecord> {
    let lo = i as f32 * COL_W;
    let hi = (i as f32 + 1.0) * COL_W;
    mock.paragraph_records()
        .iter()
        .filter(|r| r.origin.x >= lo && r.origin.x < hi)
        .cloned()
        .collect()
}

/// The exact cache_key a ColumnView label/glyph for `text` carries, built
/// through the SAME production font size + root-default theme foreground the
/// mock paints under. Two paragraphs from the same (text,size,color) compare
/// equal (`behav_gr6` label-oracle idiom).
fn key(text: &str) -> Option<PaintCacheKey> {
    let color = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
    // Model-cell paragraphs are Content, while their exact text, Small recipe and ink
    // stay pinned.
    LaidOutParagraph::from_simple_string(
        text,
        openapp_style::TypeScale::baseline().small,
        color,
        openapp_geo::LayoutDirection::Ltr,
    )
    .with_text_kind(openapp_paint::TextKind::Content)
    .cache_key()
}

fn count_key(recs: &[ParagraphRecord], k: &Option<PaintCacheKey>) -> usize {
    recs.iter().filter(|r| &r.cache_key == k).count()
}

/// Image draws in column 0 whose centre lies LEFT of the trailing disclosure
/// band — the leading icons.
fn image_count(mock: &MockPainter) -> usize {
    let band = COL_W - COLUMN_DISCLOSURE_WIDTH;
    mock.image_rects
        .iter()
        .filter(|r| r.origin.x + r.size.width * 0.5 < band)
        .count()
}

/// Image draws centred in column 0's trailing disclosure band — the
/// [`COLUMN_DISCLOSURE_GLYPH`] chevrons.
fn chevron_count(mock: &MockPainter) -> usize {
    let band = (COL_W - COLUMN_DISCLOSURE_WIDTH)..=COL_W;
    mock.image_rects
        .iter()
        .filter(|r| band.contains(&(r.origin.x + r.size.width * 0.5)))
        .count()
}

const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

fn fixture_icon() -> Icon {
    Icon::template(GREEN_RECT_SVG).expect("fixture svg parses")
}

// ── S3: `.selection()` SHARES a caller-owned signal ─────────────────────────

#[test]
fn bc_column_view_selection_shares_caller_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = miller_tree();
            let expected = model.child_count(APPLES);
            let sig: Signal<openapp_model::Selection<u64>> =
                Signal::new(openapp_model::Selection::default());
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(model, openapp_widgets::TreeCell::display).selection(sig.clone());

            assert!(
                cv.path_for_test().is_empty(),
                "precondition: the injected selection signal starts empty"
            );

            // A set on the CALLER's handle must be visible through the WIDGET's
            // accessor — proving `.selection(sig)` SHARES (not copies).
            sig.set(openapp_model::Selection::single(APPLES));
            assert_eq!(
                cv.path_for_test(),
                vec![APPLES],
                "S3 SHARE: a `set` on the caller's handle must be observed through the \
                 widget's own selection_path_signal() — .selection(sig) must SHARE the \
                 caller-owned signal, not copy it."
            );

            // And the paint reflects the shared write: column 1 shows Apples' children.
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            assert_eq!(
                paragraphs_in_column(&mock, 1),
                expected,
                "S3 SHARE: after a set on the SHARED selection signal, the next paint must \
                 repopulate column 1 with Apples' {expected} children."
            );
        });
    });
}

#[test]
fn bc_column_view_selection_seeded_before_build_paints_seeded_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = miller_tree();
            let expected = model.child_count(APPLES);
            // SEED the selection BEFORE build.
            let sig: Signal<openapp_model::Selection<u64>> =
                Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(model, openapp_widgets::TreeCell::display).selection(sig);

            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            assert_eq!(
                paragraphs_in_column(&mock, 0),
                3,
                "col 0 must show the root's 3 children"
            );
            assert_eq!(
                paragraphs_in_column(&mock, 1),
                expected,
                "S3 SEED: seeding the selection signal to [APPLES] BEFORE build must paint \
                 the seeded deeper column (Apples' {expected} children) on the FIRST frame."
            );
        });
    });
}

// ── S2: `.cell_template()` renders the template output, not plain to_string ──

#[test]
fn bc_column_view_cell_template_renders_template_not_plain_label() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Plain baseline (NO template): plain `to_string` labels only.
            let plain_cv = column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let plain_cv = MountedColumns::new(plain_cv);
            let plain_mock = paint_columns(&plain_cv, bounds());
            let plain_recs = records_in_column(&plain_mock, 0);
            assert_eq!(
                plain_recs.len(),
                3,
                "baseline: the plain path draws the root's 3 labels in column 0"
            );
            assert_eq!(
                image_count(&plain_mock),
                0,
                "baseline: the plain path draws NO leading icons"
            );
            // Card w6-07b (D2) — one cell path for every row: the display
            // cell draws the disclosure chevron on the expandable rows too.
            assert_eq!(
                chevron_count(&plain_mock),
                2,
                "baseline: the display cell marks the 2 expandable rows (Apples, Cherries) \
                 with the disclosure chevron, as every cell does"
            );

            // ── Template path: decorated label + leading icon per row.
            let tmpl_cv = column_view(miller_tree(), |item: &String| {
                TreeCell::new(format!("» {item}")).icon(fixture_icon())
            });
            let tmpl_cv = MountedColumns::new(tmpl_cv);
            let tmpl_mock = paint_columns(&tmpl_cv, bounds());
            let tmpl_recs = records_in_column(&tmpl_mock, 0);

            // (1) The TEMPLATE's decorated label is drawn; the plain to_string is NOT.
            assert_eq!(
                count_key(&tmpl_recs, &key("» Apples")),
                1,
                "S2: the cell_template output '» Apples' must be the drawn label."
            );
            assert_eq!(
                count_key(&tmpl_recs, &key("Apples")),
                0,
                "S2: the plain to_string 'Apples' must NOT be drawn once a cell_template is set."
            );

            // (2) The leading icon draws once per column-0 row.
            assert_eq!(
                image_count(&tmpl_mock),
                3,
                "S2: the template's leading icon must blit once per column-0 row (3 rows)."
            );

            // (3) The disclosure chevron marks EXACTLY the 2 expandable rows.
            assert_eq!(
                chevron_count(&tmpl_mock),
                2,
                "S2: the disclosure chevron must mark the 2 expandable rows (Apples, Cherries) \
                 and NOT the leaf (Bananas)."
            );
        });
    });
}

use openapp_model::TreeNavigation as _;

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
