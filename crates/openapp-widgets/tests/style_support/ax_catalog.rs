//! Shared constructor facet metadata; assertions remain in the AX suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Activatable leaf control — publishes an interactive role, a
    /// name (from content or intrinsic), and declares `Click` + `Focus`.
    Interactive,
    /// Numeric control — publishes a `Slider`/`SpinButton` role carrying an
    /// `AxNumeric` range and declares `Increment`/`Decrement`/`SetValue`.
    Adjustable,
    /// Collapsible / popup trigger — publishes an `expanded` tri-state and
    /// declares `Expand`/`Collapse`.
    Expandable,
    /// Editable text surface — publishes `TextField` / `MultilineTextField`
    /// carrying its content (or masked) `value`.
    TextInput,
    /// Collection container — publishes a structural container role AND its
    /// per-item nodes via `accessibility_items` (honest total + positions, and
    /// — once painted — each item's own on-screen `rect`, so the accessibility
    /// cursor can REACH the item and not just enumerate it).
    Collection,
    /// 2D grid / sheet — publishes a container node AND a nested
    /// `AxRole::Grid` → `Row` → `Cell` (+ `ColumnHeader`) subtree via
    /// `accessibility_grids` (NOT the flat `accessibility_items`): each cell
    /// carries `row_index` / `col_index` + `position_in_set` / `size_of_set`
    /// (ABSOLUTE model indices, so a virtualized window announces its true
    /// address) AND — once painted — its own on-screen `rect`, so the AX cursor
    /// can REACH the cell. The nested sibling of `Collection`.
    Grid,
    /// Static informative content — publishes a read-only role
    /// (`Paragraph` / `Alert` / `Generic` / `Navigation` / `Image` /
    /// `ProgressIndicator`) carrying its name/value; not operable. A read-only
    /// role may still carry an `AxNumeric` range (a determinate progress bar
    /// announces its fraction) WITHOUT becoming `Adjustable`: the translator
    /// gates `Increment`/`Decrement`/`SetValue` on `role_is_adjustable`, which
    /// is `false` for every role in this class, so no adjust action is
    /// declared that nothing handles.
    Informative,
    /// Composite picker trigger — publishes a node carrying the current
    /// selection as its spoken `value` (role may be `Generic`/`Button`); the
    /// popup surface is a separate overlay tree. Pinned by `behav_a11y_b2_*`.
    Trigger,
    /// Structural layout / transport wrapper — publishes `None` (semantics
    /// live in its children) OR a non-interactive structural role (a
    /// `Separator`, a `Dialog` container). Exempt from the operable facets.
    Structural,
    /// NOT a widget constructor — a re-exported installer / projection helper /
    /// `Signal` factory / side-effecting fn. Exempt from every widget facet.
    NonWidget,
}

/// One catalog row: `(constructor, kind, why)`. `constructor` is the exact
/// snake_case free-fn name re-exported at the crate root; `why` is the one-line
/// marker rationale (the house marker-comment idiom). EVERY free-fn constructor
/// in the crate-root census appears here EXACTLY ONCE — enforced by
/// [`catalog_is_an_exact_bijection_with_the_source_census`], so a new widget
/// FAILS the build until it is enrolled with a facet classification.
pub(crate) const CATALOG: &[(&str, Kind, &str)] = &[
    ("action_button", Kind::Interactive, "native Button with title, enabled state and activation projected from one action handle"),
    ("action_toggle", Kind::Interactive, "native ToggleButton with checked state and activation projected from one action handle"),
    ("action_palette_in", Kind::Collection, "window-owned command ListBox overlay; same semantics as action_palette"),
    ("action_palette_items_keyed_in", Kind::NonWidget, "window-owned keyed action projection returning one owning ActionPaletteItems"),
    ("collection_view", Kind::Collection, "ListView in grid mode: Grid + keyed tile item nodes; LIVE"),
    ("infinite_scroll", Kind::Structural, "wraps a collection and a status row; the collection and the native retry button carry semantics"),
    ("infinite_scroll_with", Kind::Structural, "infinite_scroll for content that shares its ScrollController; the content and the native retry button carry semantics"),
    ("pivot_view", Kind::Structural, "native Property configuration and TreeGrid carry interaction and table semantics"),
    ("scheduler_view", Kind::Structural, "retained native event controls, Property editor and ScrollArea carry semantics"),
    ("project_schedule", Kind::NonWidget, "pure civil-window occurrence projection"),
    ("resolve_schedule_local", Kind::NonWidget, "checked zone gap/fold resolution"),
    ("print_preview", Kind::Structural, "SceneView page and native preview controls carry semantics"),
    ("token_field", Kind::Structural, "native ChipGroup, Chips and Combobox carry interaction and text semantics"),
    ("multi_select", Kind::Structural, "TokenField convenience; same native descendants"),
    ("kanban_board", Kind::Structural, "retained native card children, move menus and ScrollArea carry semantics"),
    ("scene_toolbar", Kind::Structural, "existing Toolbar composition; named native buttons, numeric command input and live zoom readout carry semantics"),
    ("timeline_view", Kind::Structural, "SceneView collection and native property controls carry semantics; native timeline tests cover item actions and errors"),
    ("node_graph", Kind::Structural, "SceneView nodes/ports/edges and native controls carry semantics; native graph tests cover connection actions"),
    ("diff_view", Kind::Structural, "read-only CodeArea descendants carry source text and native text accessibility"),
    ("form_field", Kind::Structural, "label/control/help/error Column with native identity relationships"),
    ("keyed_form", Kind::Structural, "keyed child collection; descendants carry field semantics"),
    ("form_validation_summary", Kind::Structural, "keyed ordinary buttons carry issue semantics"),
    ("focus_first_invalid", Kind::NonWidget, "navigation over application-owned validation results"),
    ("form_error_summary", Kind::Informative, "selectable native text exposes validation errors"),
    ("property_inspector", Kind::NonWidget, "builder returning native form composition through build(), not a mounted widget itself"),
    ("filter_builder", Kind::NonWidget, "builder returning native form composition through build(), not a mounted widget itself"),
    ("validate_filter", Kind::NonWidget, "pure typed expression validation"),
    ("matches_filter", Kind::NonWidget, "pure typed expression evaluation"),
    ("validate_timeline", Kind::NonWidget, "pure integer timeline validation"),
    ("validate_graph", Kind::NonWidget, "pure typed graph validation"),
    // ── Interactive (Click + Focus, interactive role, named) ────────────
    ("button", Kind::Interactive, "Button; name-from-content; LIVE"),
    ("checkbox", Kind::Interactive, "Checkbox; checked state + name-from-content; LIVE"),
    ("switch", Kind::Interactive, "Switch; checked state, announces via role; LIVE"),
    ("toggle_button", Kind::Interactive, "Button + checked latch; name-from-content; LIVE"),
    ("color_well", Kind::Interactive, "ColorWell; announces the color string via value; LIVE"),
    ("color_picker", Kind::Interactive, "ColorWell trigger; pinned by behav_a11y_b2_pickers"),
    ("selectable_row", Kind::Interactive, "ListItem carrying selected state; pinned by behav_a11y_selectable_row_child_naming"),
    ("font_picker", Kind::Interactive, "font-selection trigger; pinned by behav_a11y_b2_pickers"),
    // ── Adjustable (numeric range + Increment/Decrement/SetValue) ───────
    ("dial", Kind::Adjustable, "Slider role + AxNumeric; LIVE"),
    ("range_slider", Kind::Adjustable, "Slider role + AxNumeric (two-thumb); LIVE"),
    ("number_field", Kind::Adjustable, "SpinButton + AxNumeric; pinned by behav_a11y_b1_inputs (arm f)"),
    ("slider", Kind::Adjustable, "A3-13 free fn == Slider::new; Slider role + AxNumeric(min/max/step) + disabled carry, handles Increment/Decrement/SetValue; LIVE (adjustable facet mounts Slider::new)"),
    // ── Expandable (expanded tri-state + Expand/Collapse) ───────────────
    ("dropdown", Kind::Expandable, "ComboBox + expanded tri-state; LIVE"),
    ("combobox", Kind::Expandable, "ComboBox + expanded; pinned by behav_a11y_b2_pickers"),
    ("menu_button", Kind::Expandable, "menu trigger + expanded; pinned by behav_a11y_menu_container_name (MenuDef scaffold)"),
    ("split_button", Kind::Expandable, "split trigger + expanded; pinned by behav_a11y_split_button_reachable_in_tree (MenuDef scaffold)"),
    ("disclosure_group", Kind::Expandable, "A3-13 free fn == DisclosureGroup::new; Button role + expanded tri-state + inbound expand/collapse; LIVE (expandable facet mounts DisclosureGroup::new)"),
    // ── TextInput (TextField/MultilineTextField carrying value) ─────────
    ("text_field", Kind::TextInput, "TextField; value = content, password masked; LIVE"),
    ("search_field", Kind::TextInput, "SearchField; value = the query, placeholder hint, clear button a Button item; pinned by behav_42 behav_search_field"),
    ("text_field_shared", Kind::TextInput, "Shared model constructor; same text input accessibility as text_field"),
    ("text_area_shared", Kind::TextInput, "Shared model constructor; same text input accessibility as text_area"),
    ("rich_text_field_shared", Kind::TextInput, "Shared model constructor; same text input accessibility as rich_text_field"),
    ("rich_text_area_shared", Kind::TextInput, "Shared model constructor; same text input accessibility as rich_text_area"),
    ("text_field_bound", Kind::TextInput, "TextField (Signal-bound); pinned by cov_a11y_zero_dev_effort_acceptance"),
    ("text_area", Kind::TextInput, "MultilineTextField; LIVE"),
    ("text_area_bound", Kind::TextInput, "MultilineTextField (Signal-bound); pinned by behav_a11y_text_area_multiline_semantics"),
    ("rich_text_field", Kind::TextInput, "TextField (styled); LIVE"),
    ("rich_text_field_bound", Kind::TextInput, "TextField (styled, bound); pinned by behav_a11y_secure_rich_text_field_semantics"),
    ("rich_text_area", Kind::TextInput, "MultilineTextField (styled); LIVE"),
    ("rich_text_area_bound", Kind::TextInput, "MultilineTextField (styled, bound); pinned by behav_a11y_rich_text_area_multiline_semantics"),
    ("code_area", Kind::TextInput, "MultilineTextField (editor tier); pinned by behav_a11y_editable_text_pixel_geometry"),
    ("code_area_shared", Kind::TextInput, "MultilineTextField (shared handle); pinned by behav_a11y_editable_text_pixel_geometry"),
    ("rich_doc_area", Kind::TextInput, "MultilineTextField (document tier); pinned by behav_a11y_rich_text_area_multiline_semantics"),
    ("rich_doc_area_shared", Kind::TextInput, "MultilineTextField (document, shared); pinned by behav_a11y_rich_text_area_multiline_semantics"),
    // ── Collection (container role + accessibility_items) ───────────────
    ("list_view", Kind::Collection, "ListBox + item nodes; LIVE"),
    ("virtual_list", Kind::Collection, "ListBox + virtualized item nodes; LIVE"),
    ("table_view", Kind::Collection, "ListBox/Generic + row item nodes; LIVE"),
    ("tree", Kind::Collection, "Tree + TreeItem nodes; LIVE"),
    ("segmented_control", Kind::Collection, "TabList + Tab item nodes; LIVE"),
    // Chart heat (lane D): a chart is a named Group publishing one flat ListItem
    // per point / slice (framed by its mark) and ONE Grid, the data table.
    ("line_chart", Kind::Collection, "Group named by title / catalog summary; ListItem per point; one data-table Grid; LIVE"),
    ("bar_chart", Kind::Collection, "Group named by title / catalog summary; ListItem per bar; one data-table Grid; LIVE"),
    ("pie_chart", Kind::Collection, "Group named by title / catalog summary; ListItem per slice (share in the name); one data-table Grid; LIVE"),
    ("scatter_chart", Kind::Collection, "Group named by title / catalog summary; ListItem per dot / bubble (size in the name); one data-table Grid; LIVE"),
    ("sparkline", Kind::Collection, "Group named by title / catalog summary; ListItem per point; one data-table Grid; LIVE"),
    ("calendar_view", Kind::Collection, "grid of day items; LIVE"),
    ("tab_panel", Kind::Collection, "TabList + Tab item nodes; LIVE"),
    ("column_view", Kind::Collection, "hierarchical column browser; pinned by cov_a11y_items_tree"),
    ("radio_group", Kind::Collection, "structural RadioGroup container + per-option RadioButton item nodes; pinned by radio_group_behavior + behav_g14b"),
    ("reorderable_column", Kind::Collection, "reorderable ListBox; pinned by cov_a11y_items_open_lists (generic scaffold)"),
    ("action_palette", Kind::Collection, "command ListBox overlay; pinned by cov_a11y_items_open_lists"),
    ("command_palette", Kind::Collection, "command ListBox overlay; pinned by cov_a11y_items_open_lists"),
    ("shortcut_palette", Kind::Collection, "shortcut ListBox overlay; pinned by cov_a11y_items_open_lists (generic scaffold)"),
    ("dock_area", Kind::Collection, "docked-panel container tree; pinned by airtight_p64 dock tests (DockLayout scaffold)"),
    ("inline_file_picker", Kind::Collection, "file-row ListBox; pinned by cov_a11y_items_open_lists (PathBuf scaffold)"),
    // ── Informative (read-only role carrying name/value) ────────────────
    ("text", Kind::Informative, "Paragraph; name-from-content; LIVE"),
    ("text_fn", Kind::Informative, "Paragraph (reactive content); pinned by behav_a11y_labeled_primitive"),
    ("text_spans", Kind::Informative, "attributed-span Text (a45b369c9); Paragraph, name-from-content like text"),
    ("avatar", Kind::Informative, "Generic; name-from-content; LIVE"),
    ("lcd_display", Kind::Informative, "Paragraph; announces logical value; LIVE"),
    ("chip", Kind::Informative, "single removable label (Generic); pinned by behav_a11y_default_on_emission_gate"),
    ("icon", Kind::Informative, "Decorative/named glyph; pinned by project_icon_follow_fg_tint tests"),
    ("notification_banner", Kind::Informative, "Alert live-region; pinned by behav_a11y_tooltip_live_region neighborhood"),
    ("badge", Kind::Informative, "Generic; name-from-content (count/label text), a bare decorative Dot publishes None per owner ruling; same class as chip"),
    ("image", Kind::Informative, "Image role (alt-texted imagery); DECORATIVE-BY-DEFAULT — publishes None until the dev supplies alt text via .accessibility_label / .accessibility (the documented P3.7.10 opt-in exception)"),
    ("breadcrumb", Kind::Informative, "Navigation landmark, opt-in (None until .accessibility_label/.accessibility); per-SEGMENT nodes are a declared v0.1 gap — segments are rect+label tuples in chip_bounds, not arena children (P4.23-fix1 follow-on)"),
    ("progress_spinner", Kind::Informative, "ProgressIndicator (read-only) busy indicator: named by its declaration else the catalogue's \"Loading\", the busy readout as value, numeric None; no Increment/Decrement/SetValue"),
    ("progress_bar", Kind::Informative, "ProgressIndicator (read-only) carrying a percent `value` + an AxNumeric 0..=1 fraction; role_is_adjustable(ProgressIndicator)==false so NO Increment/Decrement/SetValue is declared; indeterminate mode announces \"busy\" with numeric None"),
    // ── Trigger (composite picker; value = selection, popup separate) ────
    ("date_picker", Kind::Trigger, "date trigger; value = localized date; LIVE (value-only)"),
    ("time_picker", Kind::Trigger, "time trigger; value = localized time; LIVE (value-only)"),
    ("date_time_picker", Kind::Trigger, "datetime trigger (A3-13 canonical snake_case spelling of DateTimePicker); value = composite (Generic group, value = combined YYYY-MM-DD HH:MM); pinned by behav_a11y_date_time_picker_composite_value"),
    // ── Structural (None, or a non-interactive structural role) ─────────
    ("column", Kind::Structural, "vertical layout container; publishes None (children carry semantics); LIVE"),
    ("row", Kind::Structural, "horizontal layout container; publishes None; LIVE"),
    ("stack", Kind::Structural, "z-stack layout container; publishes None; LIVE"),
    ("grid", Kind::Structural, "grid layout container; publishes None; LIVE"),
    ("container", Kind::Structural, "single-child styled box; publishes None; LIVE"),
    ("scroll_area", Kind::Structural, "scroll VIEWPORT transport; publishes None (opt-in named); LIVE"),
    ("spacer", Kind::Structural, "flex spacer; publishes None; LIVE"),
    ("spacer_of", Kind::Structural, "fixed-size spacer; publishes None; LIVE"),
    ("divider", Kind::Structural, "Separator structural role, unnamed; LIVE"),
    ("divider_horizontal", Kind::Structural, "Separator (horizontal); same class as divider"),
    ("divider_vertical", Kind::Structural, "Separator (vertical); same class as divider"),
    ("form", Kind::Structural, "form layout container; publishes None; LIVE"),
    ("group_box", Kind::Structural, "titled group container; opt-in named group; pinned by seam_p3_7_10 neighborhood"),
    ("labeled", Kind::Structural, "label+control Column; the labelled_by relation carries the name; pinned by behav_a11y_labeled_primitive"),
    ("sidebar", Kind::Structural, "collapsible layout region; content carries semantics (generic scaffold)"),
    ("toolbar", Kind::Structural, "Toolbar landmark; children carry semantics; pinned by behav_button tests"),
    ("splitter", Kind::Structural, "resizable pane container; panes carry semantics (Vec scaffold)"),
    ("sticky", Kind::Structural, "sticky-position wrapper; child carries semantics"),
    ("menu_bar_group", Kind::Structural, "GAPS G95 menu-bar tracking-session enrolment wrapper; publishes None (transparent, child carries semantics); LIVE"),
    ("with_theme", Kind::Structural, "theme-scope wrapper; child carries semantics"),
    ("crossfade", Kind::Structural, "cross-fade transition wrapper; active child carries semantics"),
    ("crossfade_from", Kind::Structural, "cross-fade (Signal-keyed) transition wrapper; active child carries semantics"),
    ("custom_paint", Kind::Structural, "raw painter surface; publishes None (opt-in via .accessibility_label)"),
    ("dialog", Kind::Structural, "Dialog container; is_modal; content publishes independently; pinned by behav_a11y_dialog_modality_divergence"),
    ("modal_dialog", Kind::Structural, "modal Dialog container; pinned by behav_a11y_dialog_modality_divergence"),
    ("dock_panel", Kind::Structural, "single dock pane; content carries semantics"),
    ("find_bar", Kind::Structural, "find overlay; pinned by behav_c4_optout_default_findability"),
    ("about_dialog", Kind::Structural, "about Dialog; content publishes independently"),
    ("alert", Kind::Structural, "AlertDialog (modal) named by the title, described_by the message Text; the OK Button carries its own semantics; pinned by conf_8::conf_launch_b_alert_confirm"),
    ("confirm", Kind::Structural, "AlertDialog (modal) named by the title, described_by the message Text; Cancel / Confirm Buttons carry their own semantics; pinned by conf_8::conf_launch_b_alert_confirm"),
    ("splash_screen", Kind::Structural, "splash overlay; content carries semantics; pinned by airtight_p64_splash"),
    ("wizard", Kind::Structural, "multi-step form container; step content carries semantics"),
    ("menu", Kind::Structural, "Menu container role (non-interactive), published unconditionally with an optional name; the per-row MenuItem/Separator semantics live in its real MenuRow arena children"),
    ("form_dialog", Kind::Structural, "Dialog container + is_modal, name-from-title; same class as dialog/modal_dialog — the per-field input roles are owned by the real TextField/Checkbox children"),
    ("chip_group", Kind::Structural, "Generic grouping node published BY DEFAULT (container-default flip), non-interactive, no name requirement; per-CHIP nodes are a declared gap — ChipGroup paints its chips inline (children() is empty, no accessibility_items), so the group announces as a unit only"),
    // Launch-widgets heat, lane D: the popover node is a transparent wrapper
    // around its trigger; its panel (a separate overlay tree, built per open)
    // is the AX node.
    ("popover", Kind::Structural, "transparent popup host around its trigger, publishing no node (the trigger carries its own semantics); its open panel is a Group named by the trigger (a Dialog when it holds a form); pinned by behav_38::behav_launch_d_popover"),
    ("tree_grid", Kind::Structural, "TableView composition with shared TreeModel projection; TreeGrid -> Row/Cell and ColumnHeader, expansion through native disclosure controls and AX actions"),
    ("sheet_view", Kind::Grid, "virtualized sheet leaf (GR6); publishes a Grid → Row → Cell (+ ColumnHeader) AX subtree via accessibility_grids with ABSOLUTE-index stamps + real per-cell window geometry (A11Y-1, grid-a11y follow-on); LIVE"),
    // ── NonWidget (re-exported helper / installer / factory / side-effect) ──
    ("label_paragraph_for_test", Kind::NonWidget, "__test-support paragraph producer; not a widget"),
    ("chart_model", Kind::NonWidget, "__test-support re-export of the chart's internal model module (test doors); not a widget"),
    ("resource_content_status", Kind::NonWidget, "derived resource presentation facts; not a widget"),
    ("content_panel", Kind::Structural, "retained content with a status strip; child controls publish semantics"),
    ("announcement", Kind::Informative, "PR #230: nonvisual live region, AxRole::Alert named by its message with the live-region politeness state (Polite by default); zero extent, never focusable, kept in the tree by the publisher's zero-size live-region rule"),
    ("shortcut_help", Kind::Collection, "existing command palette with effective action metadata"),
    ("shortcut_help_in", Kind::Collection, "window-owned shortcut help; same semantics as shortcut_help"),
    ("toast", Kind::NonWidget, "side-effecting enqueue (returns ()); the Alert node is minted by the toast overlay"),
    ("action_palette_items_keyed", Kind::NonWidget, "owning ActionPaletteItems keyed projection helper, not a widget"),
    ("bundled_widget_catalog_translator", Kind::NonWidget, "i18n catalog translator fn, not a widget"),
    ("text_run", Kind::NonWidget, "attributed-span piece (TextRun) consumed by text_spans, not itself a widget"),
    ("url_image_state", Kind::NonWidget, "url-image registry state reader, not a widget"),
    ("url_image_evict", Kind::NonWidget, "url-image registry eviction fn, not a widget"),
    ("url_image_clear", Kind::NonWidget, "url-image registry clear fn, not a widget"),
    ("url_image_invalidate", Kind::NonWidget, "url-image registry invalidate fn (retry a failed load), not a widget"),
    ("install_bundled_widget_catalog", Kind::NonWidget, "i18n catalog installer, not a widget"),
    ("install_bundled_widget_catalog_if_absent", Kind::NonWidget, "idempotent i18n catalog installer, not a widget"),
    ("find_bar_surface", Kind::NonWidget, "window find-bar factory, not a widget"),
    ("install_menu_word_source", Kind::NonWidget, "platform-menu word source installer (w5-164), not a widget"),
    ("install_thread_local_queue", Kind::NonWidget, "toast queue installer, not a widget"),
    ("caret_nav_platform_for_test", Kind::NonWidget, "test-only caret-navigation platform pin (Windows-port plat-09), not a widget"),
    ("system_clipboard_has_text", Kind::NonWidget, "platform clipboard query fn, not a widget"),
    ("press_row", Kind::NonWidget, "the row collections' one click routine (a Selection write for a press on a row), not a widget"),
];

/// The expected number of catalog rows — a SECONDARY cross-check on top of the
/// primary runtime census bijection. Bump it (deliberately, together with the
/// new [`CATALOG`] row) when a widget lands. 99 as of the a11y-airtight final
/// coverage wave; 105 after enrolling the p7-7-50 `sheet_view` constructor
/// (Phase 7.7 GR6); 116 after enrolling the eleven A3-13 / OWNER-RULING-#7
/// free-fn constructors (`badge`, `breadcrumb`, `chip_group`,
/// `date_time_picker`, `disclosure_group`, `form_dialog`, `image`, `menu`,
/// `progress_bar`, `progress_spinner`, `slider`); +1 after enrolling the
/// GAPS G95 `menu_bar_group` menu-bar tracking-session enrolment wrapper
/// (Structural — publishes None, child carries semantics); +4 for the shared
/// text-model-owner constructors and −2 for the two retired tooltip installer
/// functions (codex/mounted-capabilities); −2 for the deleted
/// `action_palette_items` + `projection_keeper_count_for_test` (w3-01 item 5).
/// 139 at the shared merge-base, +8 from the base branch (pivot, scheduler,
/// print preview, token field, kanban), +9 from the document-lifecycle work:
/// action_button/action_toggle, the two window action projections,
/// form_validation_summary/focus_first_invalid, resource_content_status/content_panel
/// and shortcut_help. +1 from PR #230: announcement. +1 for `shortcut_help_in`, the
/// explicit-window twin of `shortcut_help`.
pub(crate) const EXPECTED_CATALOG_LEN: usize = 161;
