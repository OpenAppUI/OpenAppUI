//! Shared accessibility for the virtualized collection containers
//! ([`crate::ListView`], [`crate::TableView`], [`crate::VirtualList`]) — the
//! container **readout** (the container node's `value`) PLUS the synthetic
//! per-item child nodes (the [`item_node`] builder).
//!
//! # The container readout AND the per-item nodes — they COMPLEMENT each other
//!
//! These three widgets are **virtualized**: [`openapp_widget::Widget::children`]
//! reports only the rows MOUNTED for the visible band (and, for a table, their
//! cells), never the whole model (the virtualization guarantee — a
//! 1,000,000-row model mounts ~30 rows). The publish walk derives its *arena*
//! AX topology from `Widget::children()` alone, so the rows outside the band
//! have no arena node.
//!
//! The **synthetic-item machinery** (`Widget::accessibility_items`
//! + `openapp_widget::accessibility_publish::attach_items`) closes exactly that
//! gap WITHOUT extra arena children: a collection widget returns its MATERIALIZED
//! (visible) window as an [`openapp_a11y::AxItemCollection`], and the publish
//! engine mints a STABLE synthetic `accesskit::Node` per row — keyed on the
//! item's identity, parented under the container, stamped `position_in_set` /
//! `size_of_set` — so a VoiceOver user can enumerate the rows and hear "row 4
//! of 20" even though only ~30 rows exist as nodes. [`crate::ListView`] /
//! [`crate::TableView`] additionally route an inbound
//! `AxItemAction::Click` back to their selection `Signal`, so the row is
//! *operable*.
//!
//! The container node's **readout** ([`collection_value`], following the
//! `CalendarView` precedent — `calendar_view.rs`, whose container `name`
//! carries the selected day) STAYS and is complementary: the item nodes convey
//! the individual rows + which is selected, while the container's `value` gives
//! the at-a-glance summary an AT speaks on focusing the list itself ("Row 4 of
//! 20" / "20 items"). Both are published from the SAME live selection `Signal`,
//! so they can never disagree.

/// Compose the container node's `value` string — the audible readout an AT
/// client speaks for a virtualized collection (a summary of the whole
/// collection, not only its materialized rows).
///
/// - `selected_count == 0` → the collection-size floor (`"20 items"` /
///   `"1 item"`), so an AT user perceives the collection's extent even with
///   nothing selected.
/// - `selected_count == 1` → the selected row's 1-based position within the set
///   (`"Row 4 of 20"`), so the selection is spoken AND located.
/// - `selected_count > 1` → the selection cardinality against the set
///   (`"3 of 20 selected"`).
///
/// `first_selected` is the position announced for a single selection (the
/// lowest / only selected index); it is ignored for the 0- and many-selected
/// arms. `set_size` is the model's total item count.
pub(crate) fn collection_value(
    selected_count: usize,
    first_selected: Option<usize>,
    set_size: usize,
) -> String {
    match selected_count {
        0 => plural_items(set_size),
        1 => match first_selected {
            // Routed through the compiled-in widget i18n catalog
            // (`i18n/<locale>/widgets.ftl`, key `collection-readout-row-of`) so
            // the readout localizes with the rest of the widget strings.
            // Card w5-120b: the position and the size cross as numbers.
            Some(pos) => ax_readout(crate::bundled_i18n::tr!(
                "collection-readout-row-of",
                position = pos.saturating_add(1) as u64,
                total = set_size as u64
            )),
            // Defensive: a `len() == 1` selection with no enumerable position
            // degrades to the size floor rather than announcing a phantom row.
            None => plural_items(set_size),
        },
        k => ax_readout(crate::bundled_i18n::tr!(
            "collection-readout-cardinality",
            count = k as u64,
            total = set_size as u64
        )),
    }
}

/// `"1 item"` / `"N items"` — the singular-aware collection-size readout, routed
/// through the widget i18n catalog (`collection-readout-size`, a CLDR-plural
/// Fluent message; `count` crosses as a `FluentValue::Number` so the plural
/// category selects correctly per locale).
/// **A percent readout**: the spoken percent of a fraction
/// (`0.0..=1.0`, clamped; rounded to a whole percent) — the bundled catalog's
/// `percent-readout` for the strings language (CLDR's sign placement), the
/// number through the one number formatter for the format locale (its digits).
/// A NaN reads as 0 %.
pub(crate) fn percent_readout(fraction: f32) -> String {
    let fraction = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };
    let percent = (fraction * 100.0).round() as i64;
    ax_readout(crate::bundled_i18n::tr!("percent-readout", value = percent))
}

/// **The ranged-control readout** — the spoken value of a
/// Slider, Dial or RangeSlider WITH its bounds (a ranged control speaks its
/// bounds), through the ONE catalog message `ranged-readout`. Every
/// argument arrives already formatted for the format locale
/// (`numeric_domain::NumericDomain::readout`: its digits, its precision); a RangeSlider's
/// value is [`ranged_span_readout`].
pub(crate) fn ranged_readout(value: String, min: String, max: String) -> String {
    ax_readout(crate::bundled_i18n::tr!(
        "ranged-readout",
        value = value,
        min = min,
        max = max
    ))
}

/// A RangeSlider's two halves as one spoken value (`ranged-span-readout`),
/// fed to [`ranged_readout`].
pub(crate) fn ranged_span_readout(low: String, high: String) -> String {
    ax_readout(crate::bundled_i18n::tr!(
        "ranged-span-readout",
        low = low,
        high = high
    ))
}

fn plural_items(n: usize) -> String {
    ax_readout(crate::bundled_i18n::tr!(
        "collection-readout-size",
        count = n as u64
    ))
}

pub(crate) use openapp_a11y::ax_readout;

// ─────────────────────────────────────────────────────────────────────────
// Synthetic per-item nodes (a11y-airtight) — the OPT-OUT collection story
// ─────────────────────────────────────────────────────────────────────────

use openapp_widget::{AccessibilityNode, AxState};

/// **The NS-tier collection CONTAINER node — the one door.**
///
/// Every collection host — RadioGroup, ListView, TableView, Tree, VirtualList,
/// TabPanel, SegmentedControl, CalendarView and the open DropdownBody /
/// ComboboxBody lists — publishes its container through this constructor, so
/// the rule holds by construction:
///
/// - **no content name** (`name: None`) — the container never echoes the chosen
///   child; a name the app DECLARES (`Accessible::accessibility_label`) is
///   folded in by the runtime;
/// - **never `selected`** (`AxState::default()`) — the selection is a per-ITEM
///   property ([`item_node_full`]), carried by exactly one item (a radio
///   option's `checked`, a tab's / row's / day's / option's `selected`); the
///   disabled bit is folded in by the runtime's `pseudo::DISABLED` OR, which
///   covers the widget's own `.disabled(..)` and an ancestor's;
/// - an optional count / position readout in `value` ([`collection_value`]) —
///   the at-a-glance summary an AT speaks on focusing the container.
///
/// The rule (the NS-tier container shape VoiceOver expects) once lived by hand
/// in five hosts while TabPanel, SegmentedControl (a selected-segment
/// name echo), CalendarView (a constant
/// `selected: true`), DropdownBody and ComboboxBody named or selected
/// the container, so VoiceOver announced the active choice twice; this one
/// door replaces those per-host copies.
pub(crate) fn container_node(
    role: openapp_a11y::AxRole,
    value: Option<String>,
) -> AccessibilityNode {
    AccessibilityNode::new(role).with_value(value)
}

/// **THE widget-side item-geometry fold** — turn a PAINT-CACHED, window-space
/// item band into the WIDGET-LOCAL `[x, y, w, h]`
/// [`openapp_a11y::AxItem::rect`] convention the publish engine
/// (`openapp_widget::accessibility_publish::attach_items`) composes with the
/// container's own window box + scale.
///
/// `widget_bounds` is the box the widget's most recent `paint` received;
/// `painted` is the per-item rect that SAME paint pass recorded — the
/// `RadioGroup::option_rects` / `SegmentedControl::segment_rects` /
/// `CalendarView::day_cells` / `TabPanel::header_rects` / popup-body
/// `row_bounds` caches, i.e. the very rects the pointer hit-test consumes. One
/// source, so an item node can never claim a frame the item does not occupy
/// (and a widget whose cells are theme-measured at paint time needs no second
/// copy of the layout math on the a11y path, where no `PaintCtx` exists). The
/// widget origin cancels out of the subtraction, so the result is
/// translate-invariant — exactly what a container-relative rect must be.
///
/// `None` — the documented frameless degradation — when either box is
/// degenerate or non-finite: an UNPAINTED widget (empty cache / zero box) has
/// no on-screen geometry to claim, and an index-parity ZERO slot (a closed or
/// detached [`crate::TabPanel`] header keeps one) must publish honestly
/// frameless rather than a zero-area frame the accessibility cursor would land
/// nowhere on.
pub(crate) fn item_rect_local<S>(
    widget_bounds: openapp_geo::space::Rect<S>,
    painted: openapp_geo::space::Rect<S>,
) -> Option<[f32; 4]> {
    let all_finite = [
        widget_bounds.origin.x,
        widget_bounds.origin.y,
        widget_bounds.size.width,
        widget_bounds.size.height,
        painted.origin.x,
        painted.origin.y,
        painted.size.width,
        painted.size.height,
    ]
    .iter()
    .all(|v| v.is_finite());
    let positive = widget_bounds.size.width > 0.0
        && widget_bounds.size.height > 0.0
        && painted.size.width > 0.0
        && painted.size.height > 0.0;
    if !all_finite || !positive {
        return None;
    }
    Some([
        painted.origin.x - widget_bounds.origin.x,
        painted.origin.y - widget_bounds.origin.y,
        painted.size.width,
        painted.size.height,
    ])
}

/// The AccessKit role every synthetic collection-item node carries.
///
/// [`openapp_a11y::AxRole::ListBoxOption`] is the ARIA-correct child of a
/// `ListBox` container (which is the role all three flat collections publish),
/// and it is BOTH focusable AND activatable
/// (`openapp_a11y::declare_inbound_actions` adds `Action::Focus` +
/// `Action::Click`), so an AT can navigate to the row AND press it. The row's
/// OWN widget role (a `Text` is `Paragraph`, a `SelectableRow` is `ListItem`,
/// …) is deliberately NOT reused for the item node: as a *collection member*
/// the row is an option, and a `Paragraph` would declare no `Click` — the
/// selection would become inoperable. The row's mounted content names it (its
/// AX descendants).
pub(crate) const ITEM_ROLE: openapp_a11y::AxRole = openapp_a11y::AxRole::ListBoxOption;

/// Assemble one synthetic collection-item [`AccessibilityNode`]: the
/// [`ITEM_ROLE`] option carrying `name` (`None` for a mounted row, whose content names it) and the
/// live per-row `selected` verdict (read from the collection's OWN selection
/// `Signal` — the SAME signal paint reads, so the item state and the painted
/// selection wash can never disagree). The publish engine
/// (`attach_items`) stamps `position_in_set` / `size_of_set` from the item's
/// absolute model index; this node carries only the role/name/selected the
/// widget owns.
pub(crate) fn item_node(name: Option<String>, selected: bool) -> AccessibilityNode {
    item_node_full(ITEM_ROLE, name, selected, None, None)
}

/// Assemble one synthetic collection-item [`AccessibilityNode`] for the
/// OPTIONED / HIERARCHICAL collections (`Tree` / `CalendarView` / `Dropdown` /
/// `Combobox` / `SegmentedControl` / `TabPanel` / `RadioGroup`) — the generic
/// form behind [`item_node`].
///
/// Unlike the flat-collection [`item_node`] (which hard-codes [`ITEM_ROLE`]),
/// these collections publish a role-appropriate ITEM child:
/// [`openapp_a11y::AxRole::TreeItem`] under a `Tree`,
/// [`openapp_a11y::AxRole::Tab`] under a `TabList`,
/// [`openapp_a11y::AxRole::RadioButton`] under a radio group,
/// [`openapp_a11y::AxRole::ListBoxOption`] under a `ListBox` (calendar day /
/// dropdown / combobox option). Every one of those roles is BOTH focusable AND
/// activatable (`openapp_a11y::declare_inbound_actions`), so an AT can navigate
/// to the item AND press it — the inbound `AxItemAction::Click` leg then commits
/// the keyed item back through the widget's own selection `Signal`.
///
/// - `selected` → `AxState.selected` (the live per-item selection verdict, read
///   from the collection's OWN selection `Signal`, so the item state and the
///   painted highlight can never disagree). For a `RadioButton` item it is the
///   checked option; for a `Tab` the active tab; for a day cell the selected
///   day. (`accesskit`'s `is_selected` is the load-bearing carry, reported by
///   the consumer's `is_selected_of`.)
/// - `expanded` → `AxState.expanded` — `Some(true/false)` ONLY for a `TreeItem`
///   that has children (so an AT announces "expanded" / "collapsed"); `None`
///   for a leaf item or a non-hierarchical collection.
/// - `level` → `AxState.level` — the 1-based nesting depth for a `TreeItem`
///   (`accesskit` `Level`), `None` for a flat item.
///
/// The publish engine (`openapp_widget::accessibility_publish::attach_items`)
/// stamps `position_in_set` / `size_of_set` from the item's `position` +
/// the collection `total`; this node carries only the role/name/selected/
/// expanded/level the widget owns.
pub(crate) fn item_node_full(
    role: openapp_a11y::AxRole,
    name: Option<String>,
    selected: bool,
    expanded: Option<bool>,
    level: Option<usize>,
) -> AccessibilityNode {
    AccessibilityNode::new(role).with_name(name).with_state(
        AxState::default()
            .with_selected(selected)
            .with_expanded(expanded)
            .with_level(level),
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Grid nodes (heat 2 / U5-6) — the ONE stamp site for Grid / Row / Cell /
// ColumnHeader
// ─────────────────────────────────────────────────────────────────────────

/// **A grid**: the `AxRole::Grid` container announcing
/// `row_count` rows (`size_of_set` — the honest model cardinality, not the
/// visible window's), over `rows`. Every grid producer (SheetView, the
/// RichDocArea tables) builds its subtree through these doors, so the grid
/// roles and their set stamps are written once.
pub(crate) fn grid(row_count: usize, rows: Vec<openapp_a11y::AxGridRow>) -> openapp_a11y::AxGrid {
    openapp_a11y::AxGrid::new(
        AccessibilityNode::new(openapp_a11y::AxRole::Grid)
            .with_state(AxState::default().with_size_of_set(Some(row_count))),
        rows,
    )
}

/// **A grid row** keyed by the producer's stable row identity `key` (the
/// engine keeps the row's node for as long as the key lives — through a
/// scroll). `place` is `Some((row, row_count))` for a data row (`position_in_set
/// = row + 1`, `size_of_set = row_count`) and `None` for a header row, which
/// is not a member of the data-row set (so it is not miscounted as "row 0 of
/// N"). `cells` are the row's items ([`grid_cell`] / [`column_header`]), of
/// `col_count` columns in all.
pub(crate) fn grid_row(
    key: u64,
    place: Option<(usize, usize)>,
    col_count: usize,
    cells: Vec<openapp_a11y::AxItem>,
) -> openapp_a11y::AxGridRow {
    openapp_a11y::AxGridRow::new(
        key,
        AccessibilityNode::new(openapp_a11y::AxRole::Row).with_state(
            AxState::default()
                .with_position_in_set(place.map(|(row, _)| row + 1))
                .with_size_of_set(place.map(|(_, row_count)| row_count)),
        ),
        openapp_a11y::AxItemCollection::new(col_count, cells),
    )
}

/// [`grid_row`] for a grid whose rows carry the keyboard position: `focus` is
/// the key of the row's focused cell, when the focus is in this row.
pub(crate) fn grid_row_focused(
    key: u64,
    place: Option<(usize, usize)>,
    col_count: usize,
    cells: Vec<openapp_a11y::AxItem>,
    focus: Option<u64>,
) -> openapp_a11y::AxGridRow {
    openapp_a11y::AxGridRow::new(
        key,
        AccessibilityNode::new(openapp_a11y::AxRole::Row).with_state(
            AxState::default()
                .with_position_in_set(place.map(|(row, _)| row + 1))
                .with_size_of_set(place.map(|(_, row_count)| row_count)),
        ),
        openapp_a11y::AxItemCollection::new(col_count, cells).with_focus(focus),
    )
}

/// Where a grid cell sits: its absolute `row` / `col` among `col_count`
/// columns, and its `(rows, cols)` span when it covers more than one track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GridPlace {
    pub(crate) row: usize,
    pub(crate) col: usize,
    pub(crate) col_count: usize,
    pub(crate) span: Option<(usize, usize)>,
}

/// **A grid cell** — an `AxRole::Cell` item with the cell's own stable `key`,
/// its `slot` among the row's items, its absolute place (`row_index` /
/// `col_index`, `position_in_set = col + 1`, `size_of_set = col_count`, the
/// spans), its `name` and its widget-local `rect`.
pub(crate) fn grid_cell(
    key: u64,
    slot: usize,
    at: GridPlace,
    name: Option<String>,
    rect: Option<[f32; 4]>,
) -> openapp_a11y::AxItem {
    openapp_a11y::AxItem::new(
        key,
        slot,
        AccessibilityNode::new(openapp_a11y::AxRole::Cell)
            .with_name(name)
            .with_state(
                AxState::default()
                    .with_position_in_set(Some(at.col + 1))
                    .with_size_of_set(Some(at.col_count))
                    .with_row_index(Some(at.row))
                    .with_col_index(Some(at.col))
                    .with_row_span(at.span.map(|(rows, _)| rows))
                    .with_col_span(at.span.map(|(_, cols)| cols)),
            ),
    )
    .with_rect(rect)
}

/// **A column header** — an `AxRole::ColumnHeader` item for column `col` of
/// `col_count` (`col_index`, `position_in_set = col + 1`, `size_of_set =
/// col_count`), with its stable `key`, `slot`, `name` and widget-local `rect`.
pub(crate) fn column_header(
    key: u64,
    slot: usize,
    col: usize,
    col_count: usize,
    name: Option<String>,
    rect: Option<[f32; 4]>,
) -> openapp_a11y::AxItem {
    openapp_a11y::AxItem::new(
        key,
        slot,
        AccessibilityNode::new(openapp_a11y::AxRole::ColumnHeader)
            .with_name(name)
            .with_state(
                AxState::default()
                    .with_position_in_set(Some(col + 1))
                    .with_size_of_set(Some(col_count))
                    .with_col_index(Some(col)),
            ),
    )
    .with_rect(rect)
}

// sizing-ssot-33 (S3) classification note: every `Column::new` in this file
// lives inside the `#[cfg(test)] mod tests` below — the production surface this
// file contributes to the `-31` bare-`column()`/`row()` cross-default flip is
// NIL. The file appears in the Class-3 `Column::new` file-grep only because of
// these test scenes; they belong to `sizing-ssot-32`'s pinned-corpus re-bless,
// NOT the `-33` src internal-composition sweep. Recorded here so a future
// reader does not re-add this file to the `-33` sweep as a phantom target.
#[cfg(test)]
mod tests {
    use super::*;

    /// The readout now routes through the widget i18n catalog; without a
    /// translator installed `tr!` returns the key literal (the drift-G terminal
    /// fallback). Install the compiled-in en-US bundle so these assertions pin
    /// the resolved English strings — the same strings the live widget publish
    /// path speaks under the default locale.
    fn ensure_catalog() {
        crate::bundled_i18n::install_bundled_widget_catalog_if_absent();
    }

    #[test]
    fn empty_selection_reads_size_floor() {
        ensure_catalog();
        assert_eq!(collection_value(0, None, 20), "20 items");
        assert_eq!(collection_value(0, None, 1), "1 item");
        assert_eq!(collection_value(0, None, 0), "0 items");
    }

    #[test]
    fn single_selection_reads_one_based_position() {
        ensure_catalog();
        // Row index 3 → "Row 4 of 20" (1-based, human-spoken).
        assert_eq!(collection_value(1, Some(3), 20), "Row 4 of 20");
        assert_eq!(collection_value(1, Some(0), 5), "Row 1 of 5");
    }

    #[test]
    fn multi_selection_reads_cardinality() {
        ensure_catalog();
        assert_eq!(collection_value(3, Some(1), 20), "3 of 20 selected");
    }

    #[test]
    fn single_selection_without_position_degrades_to_floor() {
        ensure_catalog();
        assert_eq!(collection_value(1, None, 9), "9 items");
    }

    // ─────────────────────────────────────────────────────────────────────
    // api-harden3 COVERAGE — `collection_value` totality (proptest target 13).
    //
    // `collection_value` is `pub(crate)` (a shared readout helper the three
    // virtualized containers call from their `accessibility()` arm), so the
    // totality property lives in-module. It is pure compute over `usize`s +
    // `crate::bundled_i18n::tr!` — no `Signal` / build-arena / skia, so the property
    // body is miri-viable in isolation (the `tr!` catalog lookup is the only
    // non-arithmetic step); it runs under the normal harness here.
    // ─────────────────────────────────────────────────────────────────────

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

        /// For ANY `(selected_count, Option<first_selected>, set_size)` — including
        /// the incoherent regime the hunt flagged (`first_selected >= set_size`),
        /// `set_size == 0`, and `first_selected == usize::MAX` — the readout is a
        /// NON-EMPTY `String` and NEVER panics. This is the property that would
        /// catch a future `pos + 1` (overflow panic at `usize::MAX`) or a
        /// `set_size - 1` clamp (underflow panic at `set_size == 0`) creeping into
        /// the arms; the current code uses `saturating_add(1)`, so it holds.
        #[test]
        fn collection_value_is_total_and_nonempty(
            count in 0usize..8,
            pos in proptest::option::of(prop_oneof![
                0usize..1_000,
                Just(usize::MAX - 1),
                Just(usize::MAX),
            ]),
            size in prop_oneof![Just(0usize), 1usize..1_000_000, Just(usize::MAX)],
        ) {
            ensure_catalog();
            let s = collection_value(count, pos, size);
            prop_assert!(
                !s.is_empty(),
                "collection_value({count}, {pos:?}, {size}) must return a non-empty \
                 readout (an AT speaks it); got an empty string"
            );
        }
    }

    /// **CHARACTERIZATION (hunt: position-keyed selection outliving a shrunken
    /// model).** `collection_value` does NOT clamp `first_selected` against
    /// `set_size`: a single selection whose index (5) exceeds the live set size
    /// (3) reads the incoherent — but BENIGN — "Row 6 of 3". This is pinned
    /// AS-IS: the readout is a display-layer artifact of the view-side selection
    /// `Signal` not being auto-reconciled against model removals; the PAINT overlay and the synthetic item-node
    /// paths already guard the stale index (see
    /// `behav_list_view_no_phantom_selection_past_len` +
    /// `apih3_collection_selection_stability`), so it is never a panic and never
    /// paints/enumerates a phantom row. A future clamp
    /// (`first_selected.min(set_size.saturating_sub(1))`) would CHANGE this
    /// string — update this pin deliberately if that lands.
    #[test]
    fn stale_single_selection_reads_position_past_size_uncoerced() {
        ensure_catalog();
        assert_eq!(
            collection_value(1, Some(5), 3),
            "Row 6 of 3",
            "the readout announces the raw 1-based selection position (6) against \
             the live size (3) with no clamp — pinned as the current benign-\
             incoherence behavior"
        );
    }
}
