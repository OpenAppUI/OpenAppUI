//! Concrete widget library — everything an app composes its interface from.
//!
//! A few landmarks:
//!
//! - [`Button`] — the canonical widget: a hover / pressed / focused state
//!   machine whose looks come from the style cascade.
//! - [`Text`] — read-only text driven by `MaybeSignal<String>`; [`TextAlign`]
//!   is re-exported from `openapp-style`.
//! - [`ScrollController`] and [`ScrollArea`] — scroll state (offset, content
//!   size and viewport size signals) and the single-child scrollable
//!   container: vertical by default, horizontal on request, with an
//!   auto-hiding overlay scrollbar, wheel, keyboard and thumb-drag scrolling.
//! - The text editors: [`TextField`] and [`TextArea`] (plain text),
//!   [`RichTextField`] and [`RichTextArea`] (styled runs), `CodeArea` (a
//!   line-virtualized code editor) and `RichDocArea` (block-structured rich
//!   documents).
//! - [`Container`] / [`Column`] / [`Row`] / [`Spacer`] / [`Divider`] — the
//!   layout and styling primitives. Container is the styled box; Column and
//!   Row are flex containers; Spacer and Divider are leaf utilities. Child
//!   widgets live in framework-owned [`ChildList`] storage until the parent
//!   is inserted into a [`openapp_widget::WidgetArena`], after which the
//!   parent holds their ids ([`openapp_widget::Widget::children`]).
//!
//! # Foreign-type discipline
//!
//! Every public widget signature uses `openapp-*` types only. No
//! `skia_safe`, `winit`, `taffy`, `objc2`, `serde`, `thiserror`, `tracing`
//! types appear in any `pub` signature. Internal signal fields are private;
//! their addresses do not escape.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod avatar;
mod badge;

// P4.15 — Breadcrumb<T> per WIDGETS.md §39. Consumes P4.3 Popup<W>
// for the ellipsis-overflow dropdown (D4 BINDING). See module rustdoc
// for the collapse algorithm + popup wiring.
mod breadcrumb;

// i18n default — the compiled-in widget message catalogs + the framework
// default-translator install (`install_bundled_widget_catalog_if_absent`, the
// guarded auto-install `openapp::install_default_factories` calls so the
// `tr!`-authored built-in widget strings resolve out of the box).
mod bundled_i18n;

mod button;

// Phase 6.3 (p63-01) — CalendarView per WIDGETS.md §A.1.4 (the v0.1 ship set;
// module home per the phase6.3 INDEX). A self-painting month-grid day-selection
// leaf over a caller-owned `Signal<CalendarDate>` (the radio.rs idiom). Binds the
// civil family's `CalendarDate` and day arithmetic (heat 2 / U6-1); reuses the existing `AxRole::ListBox` (no a11y-layer edit). Header nav,
// keyboard roving, and the a11y publish are p63-02's deltas to this file.
mod calendar_view;

mod lazy_event;

// Clean caret/editing redesign (C4) — the ONE shared caret-editing core
// (`EditTarget` + `place_at` click-to-position; later cards add arrow-nav /
// edit-at-caret). The four editable widgets delegate here so caret movement is
// ONE mechanism. See `editor/caret_edit.rs` (w6-04a2a: under the editor
// substrate, `editor/`).
mod editor;

/// Feedback from the shared native editor byte-admission policy.
pub use editor::admission::TextInputRefusal;
#[cfg(any(test, feature = "__test-support"))]
pub use editor::caret_edit::caret_nav_platform_for_test;
/// The editors' one __test-support caret door (read through the
/// testkit's `EditorProbe::of`).
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use editor::probe::EditorProbeTarget;

// Phase 6.3 (p63-03) — DatePicker per WIDGETS.md §A.1.4 (the v0.1 ship set
// lists `DatePicker`). A closed trigger field over a caller-owned
// `Signal<Option<CalendarDate>>` (w7-11: `None` is no date) that hosts a
// `CalendarView` in a live `ctx.mount_popup`
// overlay (the Combobox idiom — self-managed `is_open`, NOT a reactive node);
// reuses `AxRole::ComboBox` (no a11y-layer edit). Depends on p63-01/02's
// `CalendarView` / `CalendarDate`.
mod date_picker;

// Phase 4.6 (P4.6.2) — Checkbox per WIDGETS.md §5 (module home per
// CRATES.md L1727 `├── checkbox.rs // Checkbox`). A signal-backed
// two/tri-state toggle leaf control on the controls-foundation paint
// preamble; reuses the existing `AxRole::Checkbox` (no a11y-layer edit).
// Chart heat (2026-10-22) — line, bar, scatter, pie / donut, sparkline. The public
// names are FLAT at the crate root (and the umbrella); the module itself is private.
// Under `test-support` the internal model is reachable as
// `openapp_widgets::chart_model::…` for test doors (e.g. `Chart::from_model_for_test`).
mod chart;

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use chart::model as chart_model;

// Launch-widgets heat — reserved re-export lines, one per lane (append only):
pub use alert::{alert, confirm, Alert, Confirm, ConfirmAnswer};

pub use search_field::{search_field, SearchField}; // lane A // lane B

// lane C: (no new widget: `Text` link runs + `ButtonVariant::Link`; `LinkTarget` rides the `text` line)
// lane D: the popover.
pub use chart::{
    bar_chart, line_chart, pie_chart, scatter_chart, sparkline, AxisFormat, Chart, ChartAxis,
    ChartDatum, ChartPoint, ChartRenderer, ChartState, ChartValue, CustomAxisFormat, DataPoint,
    HiddenSeries, IntoRows, LegendPlacement, PointKey, SerialEpoch, SeriesKey, SeriesKind,
    Trendline, TrendlineSpec, TypedChart, XValue,
};

pub use popover::{popover, Popover, PopoverSide};

// The popup panel and the popup bodies below are the framework's own popup
// internals: apps never build one, so they are reachable only through the
// test-support door (no app build can name them).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use popup_panel::PopupPanel;

mod checkbox;
mod control_geometry;
mod popup_viewport;

// Phase 6.3 (p63-07) — `ColorPicker`, the self-managing HSV color picker over
// a caller-owned `Signal<Color>` (the SV field as two overlaid LinearGradient
// fills + a hue strip + optional alpha + draggable thumbs). Composes EXISTING
// painter primitives; the only new a11y vocab is `AxRole::ColorWell`.
mod color_picker;

mod column;

// P4.15 — Combobox<T> per WIDGETS.md §41. Consumes P4.3 Popup<W> for
// the filtered-options dropdown (D4 BINDING). Deterministic filter
// (no HashMap on hot path); user-supplied option_label closure.
mod combobox;

// P4.11 — `command_palette` is `pub mod` so the determinism proptest
// at `crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`
// can reach `command_palette::rank::rank` directly. The user-facing
// surface (`CommandPalette<I>` + `PaletteItem` trait + free
// constructor) is still re-exported at the crate root below; the
// `pub mod` exposure is the proptest seam per the rank module's
// rustdoc.
pub mod command_palette;

// Menu buildout Tier 3b (2026-07-07) — the command-palette projection of
// the Tier-3a action registry (`action_palette()` / `CommandEntry`).
pub mod action_palette;

mod container;
mod context_menu;

// p6-09 — shared correction-menu composition (suggestions + Add/Ignore + the
// live-ctx default rows) for the editable-text widgets' right-click handlers.
// Internal (`pub(crate)`): composes already-public menu + spell-check machinery,
// adds no public symbol.
mod correction_menu;

// Phase 6.6 (p6-6-21, stream E-path-builder card E2) — `CustomPaint`, the
// closure-painting leaf widget: draws an arbitrary path/shape into a fixed-size
// box via a user-supplied `|painter, size|` paint body composing the
// already-wired `Painter::fill_path`/`stroke_path`/`fill_rect` ops. Stores the
// draw body as `Box<dyn Fn(&mut LocalPaintScope<'_>, Size)>` (the Container `ClickHandler`
// idiom), sizes via the EXISTING `Widget::layout_style()` hook (ZERO new
// runtime-dispatched trait methods). The closure is a paint body, not an `on_*`
// callback — reactive-by-design compliant.
mod custom_paint;

// Phase 6.3 (p63-12) — `Dial`, a rotary value-selection control (a `Slider`
// re-expressed in polar coordinates) over a caller-owned `Signal<f32>`; a
// self-managing leaf whose indicator angle is a pure function of the bound
// value (the ProgressSpinner `fill_rrect` blade-ring polar idiom — Path has no
// public arc builder, so no new Painter primitive). Reuses the existing
// `AxRole::Slider` + `AxNumeric` (no a11y-layer edit), no `slider.rs` edit
// (`clamp_quantize` re-implemented locally). DISTINCT from the `Dialog` family
// below (a different widget).
mod dial;

mod dialog;
// Where a modal dialog's card is, for all five modal dialogs. Internal.
mod modal_card;

// Phase 6.4 (p64-11) — AboutDialog, a templated OS-convention "About this app"
// box over the shipped `ModalDialog` substrate.
mod about_dialog;

// P4.15 — DisclosureGroup per WIDGETS.md §40. Consumes P4.1
// Animated<f32> for header expand/collapse height transitions
// (D2 BINDING). Reduce-motion seam reads
// AccessibilityPreferences::signal at toggle time.
mod disclosure_group;

mod divider;

// Phase 6.4 (p64-01) — DockArea, the dockable/floatable/tabify pane-manager
// keystone (WIDGETS.md §A.1.1). A NEW two-file module: the `DockLayout`
// split-tree + the recursive N-region docking solve via `structural_placement`
// (the `Splitter` self-managing precedent generalized to a TREE — NOT Taffy
// flex). Ships `Leaf` + `Split` (the enum is `#[non_exhaustive]`; tabify/float
// add variants in p64-02/03).
mod dock;

// Phase 6.2 (p62-03) — Dropdown<T> self-managing closed-list selector
// (WIDGETS.md §12). An OWN click-to-open picker (NOT a Combobox wrapper) on the
// shipped Popup primitive + the RadioGroup signal-selection idiom.
mod dropdown;

mod field_paragraph_cache;
pub mod find_bar;
mod findable_impls;
mod flex_helper;
mod prepared_find_query;

// Phase 6.3 (p63-10) — `FontPicker`, a self-managing font-family picker that
// WRAPS the shipped `Combobox<String>` over a caller-owned `Signal<String>`.
// Its options are populated from the live host enumeration
// `openapp_text::available_font_families()` (p63-09 — NOT a hardcoded stub);
// each dropdown row previews the family in its own face via the inherited
// `ComboboxBody` `draw_paragraph` row renderer; a fired-from-select `on_change`
// is wired through the inner combobox's `on_select`. Reuses the existing
// `AxRole::ComboBox` (no a11y-layer edit), no `combobox.rs` edit, no new Painter
// primitive, self-managing via the live `ctx.mount_popup` overlay (no reactive
// node). `pub mod` (not the bare `mod` shape) so the surface witness pins
// `pub mod font_picker;` at the crate root; the `pub use font_picker::{...}`
// below lights up the umbrella.
pub mod font_picker;

mod form_dialog;

// P4.10.14 (Entry 14) — Grid container widget + its layout helper. The
// production consumer that makes the `LayoutCtx::grid()` col/row
// placement primitive reachable (the grid analogue of
// Column/Row + flex_helper). `grid_helper` is crate-private like
// `flex_helper` — its sole consumer is the `grid` widget below.
// GroupBox, the titled bordered grouping container: a box FRAME with an inset
// TITLE straddling the top border edge. COMPOSES Container's field set + paint
// sequence (does NOT wrap a Container) so its paint body controls the
// stroke_rrect frame → draw_paragraph title ordering; reuses the title-paragraph
// render + opt-in `accessibility()` idioms from DisclosureGroup. `pub mod`
// (not the bare `mod` shape) so the witness pins `pub mod group_box;` at the
// crate root; the `pub use group_box::{...}` below lights up the umbrella.
mod grid;

// Phase 7.7 in-cell editing. GR6 (`V02-B2R`): the shipped `GridCellEditor` host
// the runtime arena seam (`Runtime::reconcile_grid_editors`, V02-B1) mounts while
// an edit is live — a thin wrapper whose single child is a REAL, self-painting
// `TextField` (the shipped widget, configured single-line for cell editing). The
// host owns ONLY the cell-edit lifecycle grammar (Enter/Tab/Esc → commit/cancel
// through the ONE GR3 `GridEditController`); the TextField owns all text editing
// (caret / selection / IME) and paints itself through the runtime's grid-editor
// overlay pass. Nothing here is re-exported (no public API surface), so the
// module stays a private `mod`.
mod grid_cell_editor;

pub mod group_box;

// Phase 6.1 C1b (card p61-12) — the standalone vector-glyph display widget.
// `pub mod` (not the `mod image;` private-then-re-export shape) so the witness
// `spec_red_p61_icon_widget_surface.rs` can pin `pub mod icon` at the crate
// root; the `pub use icon::{icon, Icon};` below lights up the umbrella surface.
pub mod icon;

mod image;

// a11y-default-names Card C — the labeled(..) form-row primitive (label
// Text above a control + the labelled_by accessibility edge).
mod labeled;

// phase7.4 C5 — the async URL image loader substrate. An `ImageHash`-keyed,
// process-lifetime registry mapping an `ImageSource` to a
// `Signal<UrlImageState>` (`Loading`/`Ready(Image)`/`Failed`), plus the
// spawn_blocking + fetch_blocking + main_thread_post kick that decodes on the
// main thread at arrival (ARCH §13.5). The `Image`/`Avatar` `Url` paint paths
// consume `url_image_state`; the registry is byte-budget-bounded with reclaimable
// per-key cells (signal-lifetime refactor C-3).
pub mod url_image_loader;

// Phase 6.3 (p63-13) — `LcdDisplay`, a self-managing seven-segment / bar numeric
// readout over `impl Into<MaybeSignal<String>>`; a `SEGMENT_MAP` glyph→7-bit
// table drives per-segment lit/dim `fill_rrect` bars. Reuses the existing
// `AxRole::Paragraph` (no a11y-layer edit), adds no new Painter primitive.
pub mod lcd_display;

// Phase 4.15 (P4.15.6) — the measure-side `(content, style, width-bucket)
// → Size` shaping memo. Internal: serves both `Text::layout`'s single-leaf
// measure path and the connected-tree shadow measure closures
// (`Widget::measure_context`), so the connected tree's multiplied
// measure-callback count does not re-shape every text leaf from scratch.
mod measure_memo;

mod menu_bar;
mod menu_button;

// GAPS G83 — the menu family's shared TYPE + CHROME resolution point, read by
// `menu_widget` (rows + panel), `menu_bar` (strip titles) and
// `command_palette` (search input + result rows). Internal: the vocabulary is
// public as `openapp_style::MenuTheme`; this module is only the resolver.
mod menu_chrome;

mod menu_widget;

// Card glyph-icons — symbol glyphs (chevrons, separators, checks, crosses)
// drawn as template icons through the one icon colour ladder.
mod glyph_icon;

// Phase 6.4 (p64-12) — InlineFilePicker per WIDGETS.md §45. The embedded
// file-browser: a `Tree<FsPickerModel>` row stack over the shipped
// `openapp_platform_services::FileSystemService::read_dir` (lazy-on-expand) with
// a public `selected: Signal<PathBuf>` written on the genuine MouseDown path
// (the react-gap P0 fence). Consumes existing substrate only — NO new dep, NO
// `Tree`/`FileSystemService` prod edit.
mod inline_file_picker;

// Phase 6.4 (p64-09) — NotificationBanner per WIDGETS.md §47. A page-level
// inline severity banner (in-content-flow, distinct from the window-level
// `Toast` overlay) reusing the shipped `Severity` enum + palette accents +
// `AxRole::Alert` (no a11y-layer edit). Self-managing `visible: Signal<bool>`
// gate read in its own paint (the react-gap P0 fence).
mod notification_banner;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod memo_eq_impls;

// Phase 6.4 (p64-10) — SplashScreen per WIDGETS.md §A.1.8. A chromeless,
// always-on-top, programmatically-dismissed startup window — pure composition
// over the shipped `WindowChrome::None` + `WindowConfig` +
// `WindowHandle::open/close` platform substrate (ZERO openapp-platform prod
// edit). Static body handed to the framework with the open request and
// mounted by `WidgetApp` when the window is created (REACTIVE-SWAP P0-safe — no
// reactive node); the app routes nothing. The witness pins `pub mod splash;`.
pub mod splash;

// Phase 4.6 (P4.6.6) — ProgressBar + ProgressSpinner per WIDGETS.md §9
// (module home per CRATES.md L1731 `├── progress.rs // ProgressBar,
// ProgressSpinner`; D7 co-ship — both primitives in ONE module/commit). The
// two decorative / non-interactive progress leaves on the controls-
// foundation paint preamble; their indeterminate sweep / rotation ride the
// P3.5 `Animated<T>` tick driver (`Runtime::advance_animations`). Ships
// spec-minimal with NO AX role (D5 — `AxRole::ProgressIndicator` is a
// follow-on, not a blocker; no `openapp-a11y` edit).
mod progress;

// Phase 4.6 (P4.6.3) — RadioGroup<T> per WIDGETS.md §6 (module home per
// CRATES.md L1728 `├── radio.rs // RadioGroup, Radio`). A signal-backed,
// generic, mutually-exclusive selection leaf control on the controls-
// foundation paint preamble; consumes the shared `Orientation` (D6) and
// adds the net-new `AxRole::RadioButton` to `openapp-a11y` (D5) — the one
// Phase 4.6 card touching the a11y crate.
mod radio;

mod row;
pub mod scroll;

// The shared audible selection/size readout the virtualized collection
// containers (ListView / TableView / VirtualList) fold into their container AX
// node — see the module docs for why per-item child nodes are a v0.2 follow-on.
mod collection_a11y;

mod selectable_row;

// Text-selection campaign — the ONE shared selection-highlight paint path
// (theme-derived overlay color + paragraph-local `selection_rects` fill) the
// four editable text widgets call from their paint bodies, extending the
// `Text::selectable` highlight idiom to the caret-bound widgets.
mod selection_paint;

// Card UL-preedit-underline-render — the ONE composition (pre-edit) underline
// mechanism the four registered-model text widgets share (sibling of
// `squiggle`), drawn under exactly the model's `composition_range()` run.
mod preedit_underline;

mod sidebar;

// Phase 4.6 (P4.6.5) — Slider per WIDGETS.md §8 (module home per
// CRATES.md L1730 `├── slider.rs // Slider`). A signal-backed numeric-drag
// leaf control on the controls-foundation paint preamble; consumes the
// shared `Orientation` (D6) and reuses the existing `AxRole::Slider` (no
// a11y-layer edit).
// Phase 6.3 (p63-08) — `RangeSlider`, the two-handle min/max range selector
// over a combined `Signal<(f32, f32)>`; a self-managing dual-thumb leaf beside
// the single-value `Slider` (Slider's track/clamp/fraction geometry
// re-implemented LOCALLY — its helpers are private). Reuses the existing
// `AxRole::Slider` (no a11y-layer edit), adds no new Painter primitive.
mod range_slider;

mod slider;
mod spacer;

// Phase 5.4 (p5-4-01a) — Splitter, the N-pane resizable split layout
// W7-14 retires the separate binary implementation.
// Per `docs/build/phase5.4-splitter/`. Sizing = one `Signal<Vec<f32>>` of N
// weights; lands the de-risk `taffy_style_contribution` subscription edge first (card
// 01a), then the interaction surface (card 01b). Reuses the shared
// `Orientation` (`openapp_geo`) + the `HairlineStyle` divider part.
mod splitter;

// SplitButton — the two-action toolbar control: a latching primary + a caret
// that opens a command menu. Composite of a chromeless ToggleButton + a
// chromeless MenuButton (two arena children → two a11y nodes + independent hit
// regions) under one surface-pill wrapper.
mod split_button;

// Phase 6.1 (p61-01) — Stack, the z-layered overlap container (WIDGETS.md §16).
// Children occupy the SAME content-box rect and paint in declaration order
// (later child on top). Reuses the existing structural-placement template
// (`StructuralContainer` + `structural_placement`); adds no new mechanism/dep.
mod stack;

// `with_theme` C6 (SPEC §Q2 / §Mechanism item 7) — `ThemeScope`, the cascade
// scope that re-roots BOTH theme channels for its wrapped subtree (dark chrome
// over a light window, a branded surface color, …). Arena-parented
// (Entry-1-safe) `StructuralContainer` wrapper + one widget-owned resolve
// effect + the `WidgetInternals::theme_scope()` pure-peek hook the runtime's
// `paint_subtree` dual-channel bracket keys off. Reuses the existing
// structural-placement template; adds no new dependency.
mod theme_scope;

// The theme's `surface` role as a fill (`surface_paint`) and the shared
// opaque-surface legibility floor (`solid_or_fallback` /
// `opaque_surface_or_floor`): the single source of truth for chrome widgets
// that fill from the `surface` role, so a theme with a fully transparent
// `surface` token never renders an occluding overlay panel see-through.
// Consolidates the former per-widget copies in `menu_bar` / `find_bar` /
// `menu_widget`.
mod typography;

#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use typography::label_paragraph_for_test;
mod surface_fallback;

// w3-38 — the panel a popup body paints, as a wrapper (DatePicker, ColorWell).
mod owner_popup;

mod popup_panel;

// w5-143 — the width rule for overlays that anchor to the window (FindBar, ToastQueue).
mod field_chrome;

mod window_overlay;

// STICKY-ON-SCROLL (v1) consumer surface — `Sticky`, the transparent
// single-child wrapper that declares its subtree sticky (top edge) inside the
// nearest enclosing `ScrollArea`. Carries NO pin logic of its own: the whole
// pin/z-order/hit-test/damage mechanism lives in the runtime paint-walk
// (`openapp_widget` sticky-on-scroll v1) and keys off the first-class
// `Widget::mapping()` reader this wrapper returns `Some(StickyEdge::Top)`
// from. Reuses the `ReactiveBranch`/`Container` transparent-FILL-wrapper shape.
mod sticky;

// GAPS G95 — `MenuBarGroup`, the transparent single-child wrapper that enrolls
// its whole subtree of popup triggers (MenuButton / FontPicker / Dropdown /
// ColorWell / SplitButton / Combobox) into ONE menu-bar tracking session (the
// NSMenu-bar one-click switch + hover-slide). Carries NO tracking logic of its
// own: the whole switch/slide/takeover mechanism lives in the runtime
// (`openapp_widget` G64/G95) and keys off the first-class
// `WidgetInternals::is_menu_bar_group()` reader this wrapper returns `true` from. Reuses
// the `Sticky`/`ReactiveBranch` transparent-FILL-wrapper shape.
mod menu_bar_group;

// Phase 6.4 (p64-07) — Wizard, the multi-step flow container (WIDGETS.md
// §A.1.5). Registers N pages and shows exactly ONE at a time, selected by a
// caller-owned `current_step: Signal<usize>` read in `structural_placement`
// under the LayoutAffecting guard (self-managing — NO reactive-swap node).
// Reuses the existing structural-placement template; adds no new mechanism/dep.
// The Back/Next/Finish chrome + validation + a11y + umbrella re-export are
// p64-08.
mod wizard;

// Form, the two-column label/field aligned layout. COMPOSES the shipped Grid (columns
// `[Auto, Fr(1)]`: col 0 Auto = the single shared label column across all rows,
// col 1 Fr(1) = the fields). a11y-transparent (no `AccessibilityNode`, mirror
// Stack/Grid); adds no new mechanism/dep.
mod form;

// Phase 6.2 (p62-01) — TabPanel, the selection-driven tab container (WIDGETS.md
// §27). N content bodies behind a clickable TabBar; the content switch is
// `Widget::children()` returning ONLY the active body id (the self-managing
// `Signal<T>` idiom, NOT the prod-dead reactive swap). Reuses the existing
// structural-placement template (`StructuralContainer` + `structural_placement`)
// + `InlineChildBuf`/`register_children`; adds no new mechanism/dep.
mod tab_panel;

// p6-10 — misspelled-word squiggle paint-overlay (D8). Internal (`pub(crate)`):
// a private `fill_rect` bristle-run helper the four text-widget paint bodies call
// to draw a wavy underline under the p6-08 misspelled byte ranges. Adds no public
// symbol. NOT a Skia text-decoration (link-underline collision; word-range
// independence — see the module docs).
mod squiggle;

// The production spell-check pass driver — the main-thread registry that joins
// p6-08's off-main worker to the `!Send` squiggle `Signal` (nothing in
// production ever called `apply_pending` before it, so a shipped app could not
// see a squiggle). Internal (`pub(crate)`): the public surface is the widget's
// `spell_provider` / `install_spell_provider` builders.
mod spell_runner;

pub use spell_runner::SpellcheckConfig;

// Phase 4.6 (P4.6.4) — Switch per WIDGETS.md §7 (module home per
// CRATES.md L1729 `├── switch.rs // Switch (on/off toggle)`). A
// signal-backed macOS-style on/off toggle leaf control on the controls-
// foundation paint preamble; reuses the existing `AxRole::Switch` (no
// a11y-layer edit).
mod switch;

// Launch-widgets heat (Phase 0): one file per lane; each lane adds its own
// crate-root `pub use` line in the reserved block below.
mod alert;

mod popover;
mod search_field;

// Gated on feature only (not cfg(test)) — test_support helpers call
// openapp_paint::SkiaPainter::image_cache() which is itself gated behind
// openapp-paint's `__test-support` feature. Under `cargo test --workspace`,
// the openapp-widgets lib gets cfg(test) but the openapp-paint dep does
// NOT (cfg(test) only applies to the crate being tested). The feature
// propagation `openapp-paint/__test-support` only activates when
// `openapp-widgets/__test-support` is requested. Integration tests in
// `tests/` activate the feature via dev-deps; gating the module here
// avoids a workspace lib-compile error in `cargo test --workspace`.
// (P4.25 introduced the image_cache() call; pre-P4.25 the helper
// returned hardcoded `true` so the gate-under-cfg(test) shape worked.)
#[cfg(feature = "__test-support")]
pub mod test_support;

#[cfg(test)]
mod test_worker;

// P4.22 — pseudo-state-bit-read helper shared by the 13 Phase 4
// widgets that pre-P4.22 had zero `pseudo_state_bits` reads in their
// paint bodies. Per `docs/build/phase4/p4-22-pseudo-state-bit-reads.md`
// the canonical pattern mirrors `button.rs:585-590` plus a small
// tint-overlay helper for HIG-subtle hover / pressed differentiation.
mod prepared_paint;

pub mod pseudo_state_paint;
pub mod text;

// Opt-in vertical placement of an editable-text widget's paragraph block inside
// a box taller than its content — shared by `TextField` + `TextArea` (default
// `Top`, byte-identical). See `vertical_align::VerticalAlign`.
mod vertical_align;

// Shared accesskit text-run packing (grapheme `character_lengths` + per-line
// `AxTextContent`) for the editable-text widgets — the SINGLE byte↔character
// packing source `CodeArea` + the field/area widgets share (a11y-airtight).
pub mod text_area;

mod text_ax;

// CodeArea — the code-editor tier of the text widgets (per-LINE layout +
// virtualization, where the field tier lays out the whole model). Consumes the
// openapp-text `line_layout` engine + public `Decoration` vocabulary.
pub mod code_area;

pub mod rich_doc_area;
mod text_field;

// p6-05a (Phase 6) — `RichTextField` single-line styled-text editor. Clones
// the `text_field` wiring retargeted at a `StyledTextModel` (D7: single-line,
// NO block-renderer param).
mod rich_text_field;

// p6-05b (Phase 6) — `RichTextArea<M>` multi-line styled-text editor. Clones the
// styled `rich_text_field` wiring, adds the multi-line Enter-inserts-`\n` arm.
// (Phase 8 / IE3 S4: the never-consumed block-renderer type param `B` was
// retired for the model-carried inline-object path.)
mod rich_text_area;

// P4.10 — `Tree<N>` widget + `BasicTreeModel` trait. See
// `tree::model` for the Phase-5 `TreeModel` migration seam.
pub mod tree;

// P5.3-14 — `VirtualList<M, W>` widget (Phase D, Model-view side). A single
// widget / single Taffy node that paints the visible row window of a
// `ListModel`-backed collection over the `openapp-model` `Subscription`
// channel (NOT `for_each`/Signals — the D3 boundary). Mirrors `Tree<N>`:
// `children()` empty, paint-only window. See
// `docs/build/phase5.3-ReactiveSubtree/p5-3-14-virtuallist-widget.md`.
pub mod virtual_list;

// P5.3-15 — `ListView<M, W>` widget (Phase D, Model-view side). The selection
// + scroll-into-view DELEGATE layered ON `VirtualList` (composition): adds
// view-side `Selection` (signal-wrapped) + `ScrollController::ensure_visible`
// scroll-into-view to the virtualized paint substrate. Single arena leaf
// (`children()` empty — mirrors `VirtualList`/`Tree<N>`); MODEL DATA stays on
// the `Subscription` channel (D3). See
// `docs/build/phase5.3-ReactiveSubtree/p5-3-15-listview-delegate.md`.
mod collection_heights;
mod collection_layout;
pub mod collection_view;
pub mod infinite_scroll;
pub mod list_view;
pub mod paged_collection;
pub use collection_view::{collection_view, CollectionView};
pub use infinite_scroll::{
    infinite_scroll, infinite_scroll_with, InfiniteScroll, ScrollableContent,
};
pub use paged_collection::{PageError, PagedCollection};

// P2 — `reorderable_column<T, K, W>` widget: a drag-to-reorder vertical list
// over a `Signal<Vec<T>>`. COMPOSES `for_each` for the keyed rows (a fixed-height
// wrap per row) and registers its OWN `DragSource<usize>` + `DropTarget<usize>`
// so a press on a descendant row leaf originates a container-level drag (the P1
// leaf→root drag-source walk) and a drop reorders the backing signal
// (`remove(from) + insert(to)`). Mirrors the `Tree` reorder repaint. See
// `reorderable_column.rs`.
mod reorderable_column;

// P5.3-16 — `TableView<M>` widget (Phase D, Model-view side). The rows ×
// columns view: columns + headers layered ON the `VirtualList` (p5-3-14)
// visible-window substrate. Reuses VirtualList's virtualization + the ListView
// selection/scroll patterns; the ONLY net-new surface is the per-column
// x-extent layout (ColumnSpec/ColumnWidth) + the sticky header row. Single
// arena leaf (`children()` empty); MODEL DATA stays on the `Subscription`
// channel (D3). See
// `docs/build/phase5.3-ReactiveSubtree/p5-3-16-tableview-delegate.md`.
pub mod table_view;

// Phase 7.7 (GR6, p7-7-50) — `SheetView` — the Excel-class virtualized
// typed-value cell surface over `SparseGridModel` + the GR2 2D window. A
// single-arena-leaf sibling of `TableView`; frozen panes / headers / clipboard
// are the p7-7-51/52/53 layers on this core. See
// `docs/build/phase7.7/p7-7-50-sheetview-core.md`.
mod sheet_borders;

mod sheet_diagonals;
pub use sheet_borders::{
    SheetCellBorder, SheetCellBorderPattern, SheetCellBorderSide, SheetCellBorders,
};
pub use sheet_diagonals::{SheetCellDiagonal, SheetCellDiagonals};
pub mod sheet_view;

// Phase 6.4 (p64-05) — `ColumnView<M: TreeModel>` Miller-column (Finder-style)
// hierarchy navigator (WIDGETS.md §A.1.3). A self-managing paint-walking leaf
// (mirrors `Tree<N>`): reads a `selection_path: Signal<Vec<M::NodeId>>` in its
// OWN paint and walks `model.child()` to populate column `i+1` from column-`i`'s
// selection — NO dynamic/for_each/show reactive-swap node. See
// `docs/build/phase6.4-ProAppStructural/p64-05-column-view-core.md`.
pub mod column_view;

// P4.12 — Toast queue (window-level transient notifications with
// slide-in animation). Per `docs/build/phase4/p4-12-toast-queue.md` +
// Phase 4 INDEX D2 + D4 + D8 + AP#11 + AP#17.
mod toast;

// Phase 6.4 (p64-17) introduced the tooltip surfaces (WIDGETS.md §24).
// `TooltipOverlay` now mounts as an ordinary widget through the app facade
// in an explicit receiving window. Its mount-owned deadline controls dwell;
// the runtime binds the physical target a widget declares through
// `MountCtx::tooltip` (w5-31; `Button::tooltip` / `Avatar::tooltip`). Per
// `docs/build/phase6.4-ProAppStructural/p64-17-tooltip-primitive-and-button-tooltip.md`.
mod tooltip;

// P4.13 — Toolbar widget (second-batch widgets, Wave D). Per
// `docs/build/phase4/p4-13-toolbar-and-badge.md`. Consumes P4.3
// `Popup<W: Widget>` for its overflow drawer (D4 BINDING).
mod toolbar;

// P4.14 — second-batch widgets (NumberField, SegmentedControl,
// Chip / ChipGroup). Per `docs/build/phase4/p4-14-numberfield-segmented
// -chip.md` + Phase 4 INDEX D2 + D8 + AP#11 + AP#17.
pub mod chip;

pub mod number;
pub mod segmented_control;

// Phase 6.3 (p63-04) — `TimePicker`: a self-managing H/M(/S) field selector
// over a caller-owned `Signal<Time>` that WRAPS each segment (hour 23 → 0,
// minute/second 59 → 0) on a scroll tick. Reuses NumberField's per-segment
// scroll/paint/hit-test idiom but OWNS the wraparound modulus (NumberField
// saturates). Self-managing leaf — no reactive node.
pub mod time_picker;

// Phase 6.3 (p63-05) — `DateTimePicker`: a self-managing composite that hosts
// one `DatePicker` + one `TimePicker` over a SINGLE combined `Signal<DateTime>`
// (`CalendarDate` ⊕ `Time` — the civil family's `DateTime`, heat 2 / U6-1).
// Each half-edit recomposes the WHOLE combined value (preserving the un-edited
// half) and writes it back via `self.selected.set`. ChipGroup inline idiom,
// empty `children()`, `AxRole::Generic` — no new substrate, no reactive node.
pub mod date_time_picker;

// P4.5 diagnostic foundation — `Avatar` + `AvatarShape` + `AvatarStatus`
// + the `avatar()` free constructor (the canonical AP#11 production
// caller for `Image` per `docs/WIDGETS.md` §37). The P4.5 main maker
// fills the paint body; this re-export pins the public surface so the
// AP#11 reachability witness diagnostic
// (`tests/seam_p4_5_ap11_avatar_image_reachability.rs`) compiles.
pub use avatar::{avatar, Avatar, AvatarShape, AvatarStatus};

// Breadcrumb<T>; its ellipsis-popup body is crate-private (the test door is
// `Breadcrumb::__ellipsis_items_len_for_test`).
pub use breadcrumb::{breadcrumb, Breadcrumb, BreadcrumbSeparator, DragPayload, SegmentDrop};

// P3.5.2 — `ButtonVariant` joins the `Button` public surface per the
// per-variant palette cascade sub-axis closure (D7×L2). Re-exported
// here so users see `openapp_widgets::ButtonVariant` (umbrella
// `openapp::ButtonVariant` lights up via this re-export).
// Phase 4.6 (P4.6.1, D8) — `ToggleButton` + the `toggle_button()` free fn
// (D10; the documented `docs/WIDGETS.md:1323` example surface) join the
// `button` module's public surface. Re-exported here so users see
// `openapp_widgets::{ToggleButton, toggle_button}` (the umbrella
// `openapp::{ToggleButton, toggle_button}` lights up via this re-export).
// `Button::size` takes the shared `ControlSize` (re-exported with the
// segmented control below). The `openapp_platform::Shortcut` it pairs with is
// consumed from the platform crate directly (already umbrella-reachable).
pub use button::{
    action_button, action_toggle, button, toggle_button, Button, ButtonVariant, IconPosition,
    RefreshTarget, SubmitTarget, ToggleButton, WhileBusy,
};

// Phase 6.3 (p63-01) — `CalendarView` + the `CalendarDate` civil-date value +
// the `calendar_view()` free fn join the crate-root public surface. Re-exported
// here so users see `openapp_widgets::{CalendarView, CalendarDate,
// calendar_view}` (the umbrella `openapp::{...}` lights up via p63-02's
// umbrella/prelude deltas). Mirrors the `pub use radio::{radio_group,
// RadioGroup};` pattern.
pub use calendar_view::{calendar_view, CalendarDate, CalendarView};

// Phase 6.3 (p63-03) — `DatePicker` + the `date_picker()` free fn join the
// crate-root public surface. Re-exported here so users see
// `openapp_widgets::{DatePicker, date_picker}` (the umbrella `openapp::{...}`
// lights up via the p63-03 umbrella/prelude deltas). Mirrors the
// `pub use combobox::{Combobox, ComboboxBody};` picker-neighborhood pattern.
pub use date_picker::{date_picker, DatePicker};

// Phase 4.6 (P4.6.2, D8/D10) — `Checkbox` + the built `checkbox()` free fn
// (D10; the documented `docs/WIDGETS.md` §5 example surface
// `checkbox("Notify me")`) join the crate-root public surface. Re-exported
// here so users see `openapp_widgets::{Checkbox, checkbox}` (the umbrella
// `openapp::{Checkbox, checkbox}` lights up via this re-export). Mirrors
// the `pub use button::{button, ...};` pattern.
pub use checkbox::{checkbox, CheckValue, Checkbox, TriState};

pub use column::{column, Column};
pub use labeled::labeled;

// Phase 6.4 (p64-09) — `NotificationBanner` + the `notification_banner()` free
// fn (the documented `docs/WIDGETS.md` §47 example surface) join the crate-root
// public surface, so users see `openapp_widgets::{NotificationBanner,
// notification_banner}` (the umbrella `openapp::{...}` lights up via the p64-09
// umbrella/prelude deltas). Mirrors `pub use toast::{...};` (lib.rs:719).
// `Severity` is NOT re-listed here — it already comes from `pub use badge::{…,
// Severity, …};` (lib.rs:705); re-listing would E0252-collide.
pub use notification_banner::{notification_banner, NotificationBanner};

// Combobox<T>: the `combobox()` free fn + `MatchScore`, the public
// match-ranking type shared by `Combobox::matcher` (returns
// `Option<MatchScore>`) and `Combobox::option_renderer` (receives
// `&MatchScore`). The popup body `ComboboxBody<T>` is framework-internal;
// test-support code reaches it to drive a body built by hand.
pub use combobox::{combobox, Combobox, MatchScore};

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use combobox::ComboboxBody;

// Phase 6.3 (p63-10) — `FontPicker` + the `font_picker()` free fn. A thin
// self-managing wrapper over `Combobox<String>` (beside the `combobox`
// re-export above) whose options come from
// `openapp_text::available_font_families()`. The umbrella
// `openapp::{FontPicker, font_picker}` lights up via this re-export.
pub use font_picker::{font_picker, FontPicker};

// P4.11 — CommandPalette<I> per Phase 4 Wave C card
// `docs/build/phase4/p4-11-command-palette.md`, §30-reconciled to the
// WIDGETS.md closure model (2026-07-07): the `PaletteItem` trait is
// DELETED — items are plain `I: Clone + 'static` (labels via `Display`;
// keywords via a custom `matcher` + `rank::score_with_keywords`; icons
// via a custom `item_renderer`). `shortcut_palette` binds a global
// toggle chord. The widget is a `Popup<PaletteBody<I>>` per D4 BINDING.
// Determinism contract (no HashMap on the scoring path) is the
// load-bearing property witnessed by PLAN §8.5 test #24.
pub use action_palette::{
    action_palette, action_palette_in, action_palette_items_keyed, action_palette_items_keyed_in,
    shortcut_help, shortcut_help_in, ActionPaletteItems, CommandEntry,
};

pub use command_palette::{command_palette, shortcut_palette, CommandPalette, PaletteBody};
pub use container::{container, Container, HoverReporter, KeyClaim, SizeReporter};

// P4.10.14 (Entry 14) — Grid container widget (WIDGETS.md §17). The
// production consumer of the `LayoutCtx::grid()` col/row placement
// primitive — the grid analogue of `Column`/`Row`.
pub use context_menu::{
    system_clipboard_has_text, ContextMenuWrapper, MenuDefaults, MenuRequest, MenuTarget,
    WidgetContextMenu,
};

pub(crate) use context_menu::{ContextMenuCtx, ContextMenuEntry, DefaultTextContextMenu};
pub use divider::{divider, divider_horizontal, divider_vertical, Divider};

// Dropdown<T> + the `dropdown()` free fn, re-exported beside the other
// control widgets. NOT a Combobox wrapper. Its popup body `DropdownBody<T>`
// is framework-internal (test-support reach only).
pub use dropdown::{dropdown, Dropdown};

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use dropdown::DropdownBody;

// Phase 6.2 (p62-04) — GroupBox titled bordered grouping container
// (WIDGETS.md §A.1.6), re-exported beside the other container widgets so
// `openapp_widgets::{group_box, GroupBox}` (and the umbrella `openapp::GroupBox`
// + the umbrella prelude) light up.
pub use grid::{grid, Grid};

// `GridTrack` (the `openapp_layout` `Px`/`Fr`/`Auto`/`MinMax` track enum) is the
// ONLY companion type `Grid::columns`/`Grid::rows` name in their signatures —
// re-export it beside `grid`/`Grid` so an `openapp_widgets`-only consumer can
// construct the `Vec<GridTrack>` those builders require (it lives in
// `openapp-layout`, otherwise unreachable from this crate root; the umbrella +
// prelude carry it onward, the `AlignItems`/`JustifyContent` precedent).
pub use group_box::{group_box, GroupBox};

pub use openapp_layout::GridTrack;

// P2.10 — FindBar widget + the `find_bar()` constructor. w5-148: the
// framework's `FindBarFactory` is `find_bar_surface` (what a window opens on
// ⌘F — `WidgetApp::with_find_bar`).
pub use find_bar::{find_bar, find_bar_surface, FindBar, FindBarBuilder};

// i18n default-translator surface (bundled_i18n.rs): the compiled-in widget
// catalogs + the install entry points. `install_bundled_widget_catalog_if_absent`
// is the guarded auto-install the umbrella bootstrap calls; `BUNDLED_WIDGET_CATALOGS`
// is the lowest-root an app layers its own catalog over via `from_static_roots`.
pub use bundled_i18n::{
    bundled_widget_catalog_translator, install_bundled_widget_catalog,
    install_bundled_widget_catalog_if_absent, install_menu_word_source, BUNDLED_WIDGET_CATALOGS,
    WIDGET_CATALOG_AR, WIDGET_CATALOG_DE, WIDGET_CATALOG_EN_US, WIDGET_CATALOG_ES,
    WIDGET_CATALOG_FR, WIDGET_CATALOG_IT, WIDGET_CATALOG_JA,
};

// findable-v2 (Card C3) — the ⌘F search-reach selector. Defined in
// `openapp-widget` (the findable module); re-exported here so apps configuring
// the find bar's scope (and witnesses) can name it from `openapp-widgets`.
pub use openapp_widget::FindParticipation;

pub use openapp_widget::FindScope;

// P1.8.5 — `FindBarController` is the user-facing programmatic
// FindBar API returned by `openapp_platform::WindowHandle::find_bar()`.
// Defined in `openapp-platform` (alongside `WindowHandle`) to avoid the
// `openapp-platform` ↔ `openapp-widgets` cycle that would otherwise
// arise from defining the controller in this crate. Re-exported here
// per the P1.8.5 atomic-spec-foldback so users see the controller
// "alongside FindBar" via this crate's surface — and the umbrella
// re-export chain (`openapp::FindBarController`) lights up via this
// `pub use`.
pub use openapp_platform::FindBarController;

pub use row::{row, Row};
pub use scroll::{scroll_area, ScrollArea, ScrollController, ScrollbarMode};

// Phase 6.1 (p61-01) — Stack z-layered overlap container (WIDGETS.md §16),
// re-exported beside the other container widgets so `openapp_widgets::{stack,
// Stack}` (and the umbrella `openapp::Stack`) light up.
pub use stack::{stack, Stack};

// `with_theme` C6 — the cascade scope `ThemeScope` + its `with_theme(spec,
// child)` free-fn constructor, re-exported beside the other container widgets so
// `openapp_widgets::{with_theme, ThemeScope}` (and the umbrella
// `openapp::with_theme`) light up.
pub use theme_scope::{with_theme, ThemeScope};

// `with_theme` C6 — surface the openapp-style styling substrate the scope +
// widgets consume (`StyleSlots` carrier, the `Styleable` consuming-builder
// trait, the resolved `ScopedTheme`) through the widget crate root so the whole
// vocabulary is reachable without a direct `openapp_style` dep at the call site.
pub use openapp_style::{ScopedTheme, StyleSlots, StyleTarget, Styleable, TextDecoration};

// STICKY-ON-SCROLL (v1) consumer surface — `Sticky` + the `sticky(child)` free
// fn, re-exported beside the other layout wrappers so `openapp_widgets::{sticky,
// Sticky}` (and the umbrella `openapp::sticky`) light up. `StickyEdge` (the
// `#[non_exhaustive]` edge enum) is re-surfaced from `openapp_widget` here too so
// the whole sticky vocabulary is reachable through the widget crate root without
// a direct `openapp_widget` dep at the call site.
pub use openapp_widget::StickyEdge;

pub use sticky::{sticky, Sticky};

// GAPS G95 — the menu-bar tracking-session enrolment scope, re-exported beside
// the other layout wrappers so `openapp_widgets::{menu_bar_group, MenuBarGroup}`
// (and the umbrella `openapp::menu_bar_group`) light up.
pub use menu_bar_group::{menu_bar_group, MenuBarGroup};

// Phase 6.4 (p64-07) — Wizard multi-step flow container (WIDGETS.md §A.1.5),
// re-exported beside the other container widgets so `openapp_widgets::{wizard,
// Wizard, WizardPage}` light up. The umbrella top-level + prelude re-export is
// p64-08.
pub use wizard::{wizard, Wizard, WizardPage};

// Form, the two-column label/field layout, re-exported beside the other container widgets so `openapp_widgets::
// {form, Form}` (and the umbrella `openapp::Form`) light up.
pub use form::{form, Form};

// Phase 6.2 (p62-01) — TabPanel selection-driven tab container (WIDGETS.md §27),
// re-exported beside the other container widgets so `openapp_widgets::{tab_panel,
// TabPanel, TabPosition}` (and the umbrella `openapp::TabPanel`) light up.
// Tear-off wave (WIDGETS.md §A.1.7) adds the `.detachable(true)` drag-channel
// types `TabTearPayload<T>` + `TabTearToken` (the tab-tear typed payload a
// tear-aware `DropTarget` names).
pub use tab_panel::{tab_panel, TabPanel, TabPosition, TabTearPayload, TabTearToken};

// P3.5.6 — SelectableRow widget (translucent macOS-HIG selection
// overlay primitive). Per the card
// `docs/build/phase3.5/p3-5-6-sidebar-nav-row-selection-translucent-chrome.md`
// Sub-deliverable A (Path A choice). Production consumer adoption
// (examples/todo sidebar filter row refactor) lands in P3.5.12.
pub use selectable_row::{selectable_row, SelectableRow};

pub use sidebar::{sidebar, Sidebar, SidebarPosition};

// W7-14: one Splitter for two or more panes; Sidebar shares its interaction.
pub use split_button::{split_button, SplitButton};

pub use splitter::{splitter, Splitter};

// Phase 6.4 (p64-01) — the DockArea core public surface. `DockArea` (host) +
// `DockPanel` (leaf) + the `DockLayout` split-tree + `DockNode` + the dock-target
// `DockAxis` vocabulary + the `dock_area`/`dock_panel` free fns.
// p64-04 adds the persist delta `LayoutSnapshot` (the serializable round-trip
// value — `DockLayout::to_snapshot()`/`restore()`). All NEW symbols — none collide
// with a prior catalog re-export.
pub use dock::{
    dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode, DockPanel, DockPanelId,
    DockRepairReport, LayoutSnapshot, LayoutSnapshotError,
};

// P3.12 — Dialog / ModalDialog / FormDialog widget surfaces. Per the
// card spec the three widgets live in two files (`dialog.rs` +
// `form_dialog.rs`). See `crates/openapp-widgets/src/dialog.rs` and
// `crates/openapp-widgets/src/form_dialog.rs` for the per-type
// rustdoc + binding contracts.
pub use dialog::{dialog, modal_dialog, Dialog, ModalDialog};

// Phase 6.4 (p64-11) — AboutDialog: a templated OS-convention "About this app"
// box (app name / version / copyright / credits) over the shipped `ModalDialog`
// chrome. The free-fn builder `about_dialog(visible)` + the non-generic
// `AboutDialog` type. Folded into the umbrella crate-root re-export AND the
// `pub mod prelude` block of `crates/openapp/src/lib.rs` (the dual+prelude
// discipline).
pub use about_dialog::{about_dialog, AboutDialog};

// Phase 6.4 (p64-10) — SplashScreen public surface (WIDGETS.md §A.1.8). The
// `splash_screen()` free-fn builder + the `SplashScreen` chromeless-window
// builder + the dismissable `SplashHandle` join the crate-root public surface;
// the umbrella `openapp::{...}` + prelude light up via the p64-10
// umbrella/prelude deltas. All NEW symbols — none clash with a prior
// re-export.
pub use splash::{splash_screen, SplashHandle, SplashScreen};

// P4.15 — DisclosureGroup + ChevronPosition enum per WIDGETS.md §40.
// `Animated<f32>` height-transition primitive consumer (D2 BINDING);
// reduce-motion seam reads
// `openapp_style::AccessibilityPreferences::signal()` at toggle
// time.
pub use disclosure_group::{disclosure_group, ChevronPosition, DisclosureGroup};

pub use form_dialog::{
    form_dialog, FormDialog, FormError, FormErrorTarget, FormField, FormFieldKind, FormFields,
};

// P4.5 diagnostic foundation — `Image` widget + `ImageFit` enum per
// `docs/WIDGETS.md` §20. The P4.5 main maker fills the paint body;
// this re-export pins the public surface so user code (Avatar's
// internal Image composition + downstream consumers) can name the
// types via the umbrella `openapp::Image`.
pub use image::{image, ImageFit, ImageLoadState, ImageMetadata, ImageWidget};

// phase7.4 C5 + signal-lifetime C-3 — the URL image loader substrate surface:
// the published state enum + the paint-read entry point ([`url_image_state`],
// which returns the state by value so no bare `Signal` escapes) + the explicit
// eviction APIs ([`url_image_evict`] / [`url_image_clear`]) +
// [`url_image_invalidate`](url_image_loader::invalidate).
// The `Image`/`Avatar` `Url` paint paths read `url_image_state` to bypass the
// eager sync-decode fallback; downstream apps can name them via the umbrella
// `openapp::*`. `invalidate` is re-exported under the `url_image_*` naming
// convention of its siblings (A3-12 naming-drift fix).
pub use url_image_loader::{
    invalidate as url_image_invalidate, url_image_clear, url_image_evict, url_image_state,
    UrlImageState,
};

// Phase 6.1 C1b (card p61-12) — re-export the standalone `Icon` display widget
// + its `icon(...)` free-fn constructor at the crate root, mirroring the
// `image`/`Image` shape above so user code names them via the umbrella
// `openapp::{icon, Icon}`. The widget consumes the `openapp_paint::Icon`
// RESOURCE (p61-11); they are distinct same-named types in distinct crates
// (the `Image` precedent).
pub use icon::{icon, Icon};

// Phase 6.2 icon-sweep (card p62-08) — re-export the `openapp_paint::Icon`
// RESOURCE + its parse error `IconError` from the widgets surface so the
// `.icon()` builders (ToggleButton/Chip/DisclosureGroup, mirroring
// `Button::icon`) can name their argument type from `openapp_widgets`. The
// resource is RENAMED to `PaintIcon` to avoid colliding with the `Icon`
// *display widget* re-exported just above (`pub use icon::{icon, Icon};`,
// the distinct same-named type, mirroring the `Image` precedent). The
// builders themselves write the argument path-qualified as
// `openapp_paint::Icon` (exactly as `Button::icon` does), so the rename is a
// reachability convenience for downstream callers, not a builder dependency.
pub use openapp_paint::{Icon as PaintIcon, IconError};

// Phase 6.6 Stream A (card A1) — re-export `openapp_style::Dimension` at the
// widgets crate root so the A4 `Container`/`Row`/`Column` `.width(200.0)` /
// `.height(100)` call sites + the A6 sweep reach `Dimension` widgets-locally,
// without forcing a caller to import it from `openapp-style`. `Pct` rides
// beside it so `.width(40.pct())` needs only the `openapp-widgets` import.
pub use openapp_style::{Dimension, Pct};

// Card `padding-defaults` — `column().gap(SpacingStep::Md)`: the spacing token
// a container gap takes, reachable widgets-locally like `Dimension`.
pub use openapp_style::{
    FontSize, IntoFontSize, IntoRadius, IntoSpacingInsets, Radius, RadiusStep, Spacing,
    SpacingInsets, SpacingStep, TypeStep,
};

// P4.8 — MenuBar + Menu in-canvas widgets per D4 BINDING (the `W` in
// `Popup<MenuBar>` / `Popup<Menu>`). ContextMenuWidget is the
// canonical Sub-deliverable E surface — wraps Menu in `Popup<Menu>`
// with `PopupAnchor::AtPoint(click_point)` for right-click consumers.
// The widget is DISTINCT from the Phase-2 `ContextMenu` trait
// (`context_menu.rs:179`); the trait describes "entries on right-
// click" policy, this widget renders the produced entries.
pub use menu_bar::MenuBar;

pub use menu_button::{menu_button, MenuButton, MenuDismiss};
pub use menu_widget::{menu, Menu};
/// Shared horizontal/vertical axis selector: a single exported type
/// consumed by `RadioGroup`, `Slider` and `Divider`. Its home is
/// `openapp-geo` (hairline-parts: the shared rule geometry beside
/// `HairlineStyle` names it); this re-export keeps `openapp_widgets::Orientation`.
pub use openapp_geo::Orientation;

// Phase 4.6 (P4.6.6, D8/AP#11) — `ProgressBar` + `ProgressSpinner` join the
// crate-root public surface. Re-exported here so users see
// `openapp_widgets::{ProgressBar, ProgressSpinner}` (the umbrella
// `openapp::{ProgressBar, ProgressSpinner}` lights up via this re-export).
// Both progress primitives co-ship from `progress.rs` (D7). Landing the two
// `pub struct`s + `pub enum Progress {` (card `w7-11`: the bar's ONE value)
// / the exact `fn size (self, size: f32)` signature greens the `c48`
// (ProgressBar) + `c48b` (ProgressSpinner) source-presence guards. Per owner ruling #7 (the dual `widget()` free fn +
// type for every public widget), the `progress_bar()` / `progress_spinner()`
// free fns ship alongside the types and are re-exported below.
pub use progress::{
    progress_bar, progress_spinner, Progress, ProgressBar, ProgressSpinner, ProgressValue,
};

// Phase 4.6 (P4.6.3, D8/D10) — `RadioGroup` + the built `radio_group()`
// free fn (D10; the documented `docs/WIDGETS.md` §6 example surface
// `radio_group(size.clone())`) join the crate-root public surface.
// Re-exported here so users see `openapp_widgets::{RadioGroup, radio_group}`
// (the umbrella `openapp::{RadioGroup, radio_group}` lights up via this
// re-export). Mirrors the `pub use checkbox::{checkbox, Checkbox};` pattern.
pub use radio::{radio_group, RadioGroup};

// Phase 4.6 (P4.6.5, D8) — `Slider` + its `slider()` free fn join the
// crate-root public surface. Re-exported here so users see
// `openapp_widgets::{Slider, slider}` (the umbrella `openapp::{Slider, slider}`
// lights up via this re-export). Mirrors the
// `pub use switch::{switch, Switch};` pattern. Landing `struct Slider` +
// `impl Slider` + the seven builders greens the C46/C47 source-presence
// guards. Per owner ruling #7 (the dual `widget()` free fn + type for every
// public widget), the `slider()` free fn now ships and is re-exported below.
// Phase 6.3 (p63-08) — the `RangeSlider` two-handle range selector + its
// `range_slider()` free fn join the crate-root public surface beside the
// single-value `Slider`. Re-exported here so users see
// `openapp_widgets::{RangeSlider, range_slider}` (the umbrella
// `openapp::{RangeSlider, range_slider}` lights up via this re-export). Mirrors
// the dual-element `pub use switch::{switch, Switch};` pattern.
// Phase 6.3 (p63-12) — the `Dial` rotary value control + its `dial()` free fn
// join the crate-root public surface beside the linear `Slider`. Re-exported
// here so users see `openapp_widgets::{Dial, dial}` (the umbrella
// `openapp::{Dial, dial}` lights up via this re-export). Mirrors the
// dual-element `pub use switch::{switch, Switch};` pattern (the GENERAL house
// free-fn convention — like `Slider`, which now ships its own `slider()`).
pub use dial::{dial, Dial};

// Phase 6.3 (p63-13) — `LcdDisplay` (the seven-segment numeric readout) + its
// `lcd_display()` free fn join the catalog public surface (the SEGMENT_MAP
// glyph table is private to the module). Self-managing leaf, reuses
// `AxRole::Paragraph`.
pub use lcd_display::{lcd_display, LcdDisplay};

// Phase 6.3 (p63-07) — the `ColorPicker` HSV color picker + its `color_picker()`
// free fn join the crate-root public surface. Re-exported here (BOTH the free fn
// AND the type — the house dual-form convention) so users see
// `openapp_widgets::{ColorPicker, color_picker}` (the umbrella
// `openapp::{ColorPicker, color_picker}` lights up via this re-export). Mirrors
// the dual-element `pub use switch::{switch, Switch};` pattern.
//
// G9/G6 (UI-parity) — `ColorWell` (the compact swatch that opens the HSV panel
// in a popup) + its `color_well()` free fn join the same re-export.
pub use color_picker::{color_picker, color_well, ColorPicker, ColorWell};

pub use range_slider::{range_slider, RangeHandle, RangeSlider};
pub use slider::{slider, Slider};
pub use spacer::{spacer, spacer_of, Spacer};

// Phase 4.6 (P4.6.4, D8/D10) — `Switch` + the built `switch()` free fn
// (D10; the documented `docs/WIDGETS.md` §7 example surface
// `switch().value(...).label(...)`) join the crate-root public surface.
// Re-exported here so users see `openapp_widgets::{Switch, switch}` (the
// umbrella `openapp::{Switch, switch}` lights up via this re-export).
// Mirrors the `pub use checkbox::{checkbox, Checkbox};` pattern. Landing
// `struct Switch` + `impl Switch` + `fn value` greens the C44/C45
// source-presence guards.
pub use switch::{switch, Switch};

pub use text::{
    text, text_fn, text_run, text_spans, FontStyle, FontWeight, LinkTarget, Text, TextAlign,
    TextRun, TruncationMode,
};

// P4.10 — `Tree<N>` widget over the one tree model contract,
// `openapp_model::TreeModel` (card w6-07a). `TreeCell` is the row
// descriptor Tree and ColumnView share. Generic monomorphization (Path A).
pub use tree::{
    tree, Tree, TreeCell, TreeDrop, TreeMove, TreeNode, TreeNodeId, TreeNodeModel, TreeNodeRow,
};

// P5.3-14 — `VirtualList<M, W>` + the `virtual_list(model, item_template)`
// free constructor.
pub use virtual_list::{virtual_list, VirtualList};

// P5.3-15 — `ListView<M, W>` + the `list_view(model, item_template)` free
// constructor. Also re-export `Selection` / `SelectionMode` from `openapp-model`
// at the widgets surface so `ListView::selection_mode(SelectionMode::Single)`
// is reachable without a direct `openapp-model` import.
pub use list_view::{list_view, ListView};

// P2 — the `reorderable_column(items, key, view)` free constructor + its
// `ReorderableColumn<K>` builder (mirrors `pub use list_view::{list_view,
// ListView};`). The drag-to-reorder list primitive over a `Signal<Vec<T>>`.
pub use reorderable_column::{reorderable_column, ReorderableColumn};

// P5.3-16 — `TableView<M>` + the `table_view(model)` free constructor. The
// `HEADER_HEIGHT` / `AUTO_FALLBACK_WIDTH` consts stay reachable via the
// `table_view::*` path.
pub use openapp_model::{Selection, SelectionMode};

pub use table_view::{table_view, TableRow, TableView};

// Phase 7.7 (GR6, p7-7-50) — `SheetView` + the `sheet_view(model)` free
// constructor (mirrors `table_view`). The Excel-class virtualized sheet surface.
pub use editor::clipboard::{
    CellPasteRefused, PasteDecision, PasteOutcome, PastePolicy, RejectedCell,
};

pub use sheet_view::{
    sheet_view, CellRef, SheetCellAction, SheetCellActions, SheetCellAlignment, SheetCellBar,
    SheetCellPresentation, SheetCellVerticalAlignment, SheetContext, SheetContextTarget,
    SheetDirection, SheetEditSession, SheetInteractionPolicy, SheetJump, SheetModel,
    SheetMoveCommand, SheetMoveMode, SheetStep, SheetTextFit, SheetView,
};

// Phase 6.4 (p64-05) — the `ColumnView` Miller-column navigator + its
// `column_view()` free constructor (mirrors `pub use table_view::{table_view,
// TableView};`). `COLUMN_WIDTH`/`COLUMN_ROW_HEIGHT` stay module-private layout
// constants. NEW symbols — none clash with the `column.rs` vertical-flex
// `Column`/`column` (distinct names).
pub use column_view::{column_view, ColumnView};

// Phase 6.4 (p64-12) — the `InlineFilePicker` embedded file-browser + its
// `inline_file_picker()` free constructor (mirrors `pub use tree::{tree, Tree}`).
// The picker COMPOSES `Tree<FsPickerModel>` over the shipped `FileSystemService`;
// `FsPickerModel`/`FsPickerNode`/`FsNodeId` stay module-private (the public
// surface is the picker + its free fn). Folded into the umbrella crate-root
// re-export AND the `pub mod prelude` block of `crates/openapp/src/lib.rs` (the
// triple re-export). NEW symbols — none clash (the file-explorer example's
// `FsTreeModel` carries no `InlineFilePicker` token).
pub use inline_file_picker::{inline_file_picker, InlineFilePicker, SelectionStatus};

// P1.8.3 — `TextAreaHandle` is the programmatic-mutation handle
// returned by `text_area(model).handle()`. Re-exported alongside the
// widget's other public surface.
pub use text_area::{
    text_area, text_area_bound, text_area_shared, FindOptions, TextArea, TextAreaBuilder,
    TextAreaHandle,
};

// Opt-in vertical alignment of the editable-text paragraph block inside a box
// taller than its content — the `.vertical_align(..)` builder arg on both
// `TextField` and `TextArea` (default `Top`).
pub use vertical_align::VerticalAlign;

// CodeArea SCAFFOLD (see `pub mod code_area` above).
pub use code_area::{code_area, code_area_shared, CodeArea, CodeAreaHandle};

pub use openapp_text::{FormatState, NumberStyle};

// Card R6 — the embed-renderer surface the RichDocArea embed builders
// (`embed_renderer` fallback + `embed_renderer_for::<P>` typed) speak: the
// `EmbedRendererRegistry` the widget owns plus the traits/outcome an app
// implements, re-exported so an embed app stays widgets-only.
// `TypedDocEmbedRenderer<P>` is what `embed_renderer_for::<P>` takes (key
// and payload type bound together); `DocEmbedRenderer` is the object-safe
// trait the untyped `embed_renderer` fallback slot takes.
pub use openapp_text::{
    DocEmbedEvent, DocEmbedRenderer, EmbedRendererRegistry, TypedDocEmbedRenderer,
};

pub use rich_doc_area::{
    rich_doc_area, rich_doc_area_shared, BlockFragmentRect, BlockOverlayCtx, CaretFormat,
    ChromeAnchor, ChromeZ, DocBlockEdge, DocBlockMove, DocChromeLayer, DocDragRequest,
    DocEmbedGeometry, DocFindMatch, DocFindMode, DocHoverReporter, DocHoverTarget, DocInputRead,
    DocInputReadStatus, DocInputSnapshot, DocLineTarget, DocLineTargetError, DocLinkEditTarget,
    DocMenuTarget, DocPageViewTarget, DocPrintedPageMap, DocTableEdge, DocTableInsert,
    DocViewTarget, EmbedCorner, PageChromeCtx, PdfFontPolicy, PreparedTableBorder,
    PreparedTableCell, PreparedTableFragment, PresentationSettings, RichDocArea, RichDocAreaHandle,
    RichDocPageContent, RichDocPdfError, RichDocPdfSnapshot, RichDocPdfStyle, RichDocPreview,
};

// E2 context-menu/hover seams — the block-kind discriminant the
// `DocMenuTarget` / `DocHoverTarget` payloads speak, re-exported so a
// document app's menu policy stays widgets-only.
pub use openapp_text::DocBlockKind;

// Card B3 — the block identity the `block_rects` query + `block_overlay` hook
// speak, re-exported so an AI-review-diff / thumbnail consumer keying by block
// id stays widgets-only.
pub use openapp_text::BlockId;

// Card A4 — the pagination engine the RichDocArea page-exposure surface
// (`with_page_layout` / `page_rect` / `page_count`) speaks, re-exported from
// `openapp-text` so a thumbnail-sidebar / scroll-to-page consumer stays
// widgets-only.
pub use openapp_text::{DocPageLayout, PageRegionLayoutError};

// Card A5 — the page geometry the A5 chrome hooks' `PageChromeCtx.setup` field
// carries, re-exported so a page-decoration consumer (deriving column / margin
// rects) stays widgets-only.
pub use openapp_text::PageSetup;

// P2.7 — TextField widget (single-line plain-text editor) per ARCH
// §3.2 / §9.1 / §9.3 / §9.4 / §3.8.
// P1.8.3 — `TextFieldHandle` (programmatic-mutation seam).
pub use text_field::{
    text_field, text_field_bound, text_field_shared, TextField, TextFieldBuilder, TextFieldHandle,
};

// p6-05a (Phase 6) — `RichTextField` single-line styled-text editor + its free
// `rich_text_field(model)` constructor + builder + programmatic-mutation
// handle. The styled analogue of `TextField` (D7: single-line, NO block
// param).
pub use rich_text_field::{
    rich_text_field, rich_text_field_bound, rich_text_field_shared, RichTextField,
    RichTextFieldBuilder, RichTextFieldHandle,
};

// p6-05b (Phase 6) — `RichTextArea<M>` multi-line styled-text editor + its free
// `rich_text_area(model)` constructor + builder + programmatic-mutation handle.
// The multi-line styled analogue of `TextArea`. (Phase 8 / IE3 S4: the never-
// consumed inline-block renderer param `B = NoBlockRenderer` was RETIRED —
// superseded by the model-carried inline-object path, S1-S4 `DocObjectRenderer`.)
pub use rich_text_area::{
    rich_text_area, rich_text_area_bound, rich_text_area_shared, RichTextArea, RichTextAreaBuilder,
    RichTextAreaHandle,
};

// P4.13 — Toolbar + Badge widgets per
// `docs/build/phase4/p4-13-toolbar-and-badge.md` § Sub-deliverables A
// + B. Toolbar overflow drawer consumes P4.3 `Popup<W>` (D4 BINDING);
// Badge `WidgetBadge::badge` is a blanket-impl extension trait. The
// `Severity` enum is additive sugar that does
// NOT replace or shadow any WIDGETS.md-declared method.
pub use badge::{badge, Badge, BadgePosition, BadgedWidget, Severity, WidgetBadge};

#[cfg(any(test, feature = "__test-support"))]
pub use toolbar::ToolbarOverflowResolve;
pub use toolbar::{toolbar, CollapsePriority, Toolbar};

// Toast widget surfaces. `Toast` is the user-facing type (its severity is
// the shared `Severity`); `ToastQueue` is the per-window state container the
// application holds as a resource; `ToastPosition` is the queue's anchor (the
// inline button is `Toast::action(label)` + the `action_activated()` event);
// `ToastShowError` is returned by `Toast::show()` when no thread-local queue
// is installed; `install_thread_local_queue` is the application-side startup
// hook (the inherent `ToastQueue::install(self)` spelling is the same door);
// `toast` is the convenience free function (`toast("Saved.")`).
pub use toast::{
    install_thread_local_queue, toast, Toast, ToastPosition, ToastQueue, ToastShowError,
};

// Test-support hooks for the two thread-local Toast dispatch slots
// (the `Toast::show` default queue + the §36 per-window registry) so
// integration tests can reset them between test fns sharing the
// `on_main` singleton worker thread.

// TooltipOverlay mounts as an ordinary widget through WidgetApp::with_detached
// (the app's own window) or WidgetApp::with_per_window_detached (later windows).
pub use tooltip::TooltipOverlay;

// P4.14 — second-batch widgets (NumberField, SegmentedControl,
// Chip + ChipGroup) per `docs/build/phase4/p4-14-numberfield-segmented
// -chip.md` § Sub-deliverables A-D. The `Number` trait is co-located with
// NumberField (per-maker decision A). `Segment<T>` is the value-type for
// SegmentedControl segments.
//
// C8b (p5i18n-16): the Phase-5 ICU4X infrastructure HAS landed — the numeric
// `Locale` carrier is now `openapp_geo::Locale` (the geo-homed BCP-47 type,
// behavior-driven by `openapp-i18n`), re-exported below from `number` (itself a
// same-item re-export of `openapp_geo::Locale`). The 3-variant
// `System/EnUs/EuropeanComma` stand-in enum is RETIRED; `openapp_widgets::Locale`
// SURVIVES as a name now pointing at the SAME geo `DefId` (D-C8.4). The
// `Number::parse`/`format` separators + digits are CLDR-driven via
// `openapp_i18n::number`, NOT a 2-arm match (`fr` → `,`, `ar` → Arabic-Indic).
pub use chip::{chip, chip_group, Chip, ChipGroup, ChipVariant};

// Phase 6.6 (p6-6-21, stream E-path-builder card E2) — the `CustomPaint`
// closure-painting leaf: the `custom_paint` free fn (catalog idiom) + the
// `CustomPaint` widget type. Draws via a `Box<dyn Fn(&mut LocalPaintScope<'_>, Size)>`
// paint body; sizes via the existing `Widget::layout_style()` hook.
pub use custom_paint::custom_paint;

pub use custom_paint::CustomPaint;
pub use number::{
    number_field, Locale, Number, NumberBinding, NumberField, NumberInputError,
    NumberInputErrorKind, NumberInputPolicy,
};
pub use segmented_control::{segmented_control, ControlSize, Segment, SegmentedControl};

// Phase 6.3 (p63-04) — the `TimePicker` surface: the `time_picker` free fn, the
// `TimePicker` builder type, and the bound `Time` value type.
pub use time_picker::{time_picker, Time, TimePicker};

// Phase 6.3 (p63-05) — the `DateTimePicker` composite surface: the
// `date_time_picker` free fn, the `DateTimePicker` builder type, and the combined
// `DateTime` value type (`CalendarDate` ⊕ `Time`). Self-managing composite over
// one combined `Signal<DateTime>`; mirrors the `pub use segmented_control::{...}`
// self-managing-container re-export pattern.
pub use date_time_picker::{date_time_picker, DateTime, DateTimePicker};

// P1.6.4: `ClickEvent` was migrated from `openapp-widgets/src/button.rs`
// to `openapp-widget/src/event.rs` (alongside `EventCtx`) per ARCH §3.2
// / §5.1 type-ownership story (widget-derived events live in
// `openapp-widget`; OS-level events live in `openapp-platform::UiEvent`).
// This re-export preserves the `openapp_widgets::ClickEvent` path for
// backward compat — the umbrella `openapp::ClickEvent` chain still
// resolves through here unchanged. Canonical type is
// `openapp_widget::ClickEvent`.
pub use openapp_widget::ClickEvent;

// `KeyEvent` — the keyboard sibling of `ClickEvent`, the payload of
// `Container::on_key`. Lives in `openapp-widget` alongside `ClickEvent` /
// `EventCtx` per the same type-ownership story (widget-derived events live in
// `openapp-widget`; the raw OS event is `openapp_platform::UiEvent::KeyDown`).
// Re-exported here so `openapp_widgets::KeyEvent` and the umbrella
// `openapp::KeyEvent` chain resolve through this crate, matching `ClickEvent`.
pub use openapp_widget::KeyEvent;

// W5 (A6-15): the ARCH §11.3 action identity every context-menu row carries
// and every `activated()` / `context_menu_activated()` event fires — the SAME
// type `MenuItem::Command(id)` / the action registry key on.
pub use openapp_platform_services::ActionId;

// phase5.8 (p58-09b): the cross-fade reactive surface — the `crossfade` /
// `crossfade_from` constructors + the `CrossFade<K>` node they return — lives
// in `openapp-widget` (the lower arena/Runtime crate where the node needs
// `Runtime` + arena, the same home as `Dynamic`). `openapp-widgets` depends on
// `openapp-widget`, so this pull-up makes the type + builders reachable from a
// `use openapp_widgets::*;` import path too, matching the `ClickEvent` story
// above. Canonical home is `openapp_widget::CrossFade`.
pub use openapp_widget::{crossfade, crossfade_from, CrossFade};

// CARD A6 / `style-one-storage` — the PROPERTIES-axis style trait `Styled`
// (a blanket over `Styleable`) + the declaration `StyleProps` it writes,
// surfaced here so a `use openapp_widgets::Styled;` reaches the standardized
// per-instance `.background(...)` / `.padding(...)` / `.font_size(...)` / …
// builders on every styleable widget — the `Sizable` reachability story. A
// custom widget reads them back through `openapp_style::resolve_style_slots`.
pub use openapp_widget::{StyleProps, Styled};

// Card `w5-08` — the shared accessibility builder (`.accessibility_hidden()`)
// and the declaration it writes.
pub use openapp_widget::{Accessible, AxDecl};

// Re-export the inline-child-buffer alias for the doc-link in the
// crate-level rustdoc above. Internal/transient (drained on first
// arena registration); user code does not name the type.
#[doc(hidden)]
pub use openapp_widget::{ChildList, ChildSlot};

#[cfg(test)]
mod numeric_characterization;

mod numeric_domain;

pub use openapp_model::{TreeChildren, TreeNavigation};
/// Per-window FindBar part configuration (boxes + text runs), consumed by Runtime.
pub use openapp_widget::FindBarStyles;

mod row_cursor;
mod row_keys;

// D-03 — the row collections' one click routine, open to a list the app draws
// itself (the DevTools Event Log): click / Shift-extend / accelerator-toggle.
pub use row_keys::press_row;

mod range_style;

// Directional text/alignment policy only; geometry uses typed owner transports.
mod mirror;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        url_image_loader::register_resets(registry)?;
        toast::register_resets(registry)?;
        editor::caret_edit::register_resets(registry)?;
        rich_doc_area::register_resets(registry)
    })
}

// Common application tools can use the canonical handle of either plain editor.
mod plain_text_editor;

pub use plain_text_editor::PlainTextEditorHandle;
/// api-h1-census (public-API policy P6): a widget builder is `!Send` by design: it holds `MaybeSignal` labels and an `Rc` click event, all bound to the UI thread.
/// The pin is a doctest pair: the first block names the type and compiles; the
/// second asks for `Send` and must not compile.
///
/// ```
/// fn named(_: Option<&openapp_widgets::Button>) {}
/// ```
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<openapp_widgets::Button>();
/// ```
#[allow(dead_code)]
mod auto_traits_not_send_button {}

/// api-h1-census (public-API policy P6): a widget's control handle is `!Send` by design: it shares the widget's `Rc` state on the UI thread.
/// The pin is a doctest pair: the first block names the type and compiles; the
/// second asks for `Send` and must not compile.
///
/// ```
/// fn named(_: Option<&openapp_widgets::RichDocAreaHandle>) {}
/// ```
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<openapp_widgets::RichDocAreaHandle>();
/// ```
#[allow(dead_code)]
mod auto_traits_not_send_rich_doc_area_handle {}

/// Workspace-only initial viewport integration; outside the public umbrella API.
#[doc(hidden)]
#[cfg(all(
    feature = "__runtime-internal",
    any(feature = "wgpu-compositor", feature = "wgpu-vulkan")
))]
#[path = "gpu_viewport.rs"]
pub mod __private;
mod flex_config;

mod adjustment_gesture;
mod format_locale;
mod row_window;

mod button_content;
mod control_activation;
mod item_choice;

mod form_support;
pub use form_support::{
    focus_first_invalid, form_error_summary, form_field, form_validation_summary, keyed_form,
    EditorPreparation, EditorPreparationError, FieldTarget, FieldValidation, FormIssue,
    PrepareEditor, ValidationFocus, ValidationSeverity,
};

pub mod property_inspector;
pub use property_inspector::{
    property_inspector, Property, PropertyError, PropertyErrorKind, PropertyInspector,
    PropertyValueState,
};

pub mod filter_builder;
pub use filter_builder::{
    filter_builder, matches_filter, validate_filter, FilterBuilder, FilterBuilderHandle,
    FilterError, FilterField, FilterGroup, FilterLogic, FilterNode, FilterNodeId, FilterOperator,
    FilterRule,
};

pub mod diff_view;
pub use diff_view::{diff_view, DiffPresentation, DiffState, DiffView, DiffViewHandle};

mod canvas_editor;

pub mod timeline_view;
pub use timeline_view::{
    timeline_view, validate_timeline, TimelineClip, TimelineClipId, TimelineDocument,
    TimelineDragMode, TimelineEdit, TimelineMarker, TimelineMarkerId, TimelineObject,
    TimelineTimebase, TimelineTrack, TimelineTrackId, TimelineView, TimelineViewHandle,
};

mod edge_scroll;

/// Typed node graph canvas and document commands.
pub mod node_graph;
pub use node_graph::{
    node_graph, validate_graph, GraphDocument, GraphEdge, GraphEdgeId, GraphEdit, GraphFragment,
    GraphNode, GraphNodeId, GraphObject, GraphPort, GraphPortId, GraphRules, NodeGraph,
    NodeGraphHandle, PortDirection,
};

mod scene_toolbar;
pub use scene_toolbar::scene_toolbar;

mod table_source;
pub mod tree_grid;
pub use table_source::TableViewSource;
pub use tree_grid::{tree_grid, TreeGrid, TreeGridCell, TreeGridError, TreeGridSource};
mod form_draft;
pub use form_draft::{EditableForm, FormDraft};

mod print_preview;
pub use print_preview::{print_preview, PrintPreview, PrintPreviewError, PrintPreviewHandle};

pub use rich_doc_area::{RichDocument, RichDocumentSavepoint};

mod content_panel;
pub use content_panel::{content_panel, resource_content_status, ContentPanel, ContentStatus};
mod roving_focus;
pub use roving_focus::RovingFocus;

mod announcement;
pub use announcement::{announcement, Announcement};

mod token_field;
pub use token_field::{
    multi_select, token_field, TokenField, TokenFieldError, TokenFieldHandle, TokenOption,
};

mod document_session;
mod item_move;

mod kanban_board;
pub use kanban_board::{
    kanban_board, KanbanBoard, KanbanBoardHandle, KanbanCard, KanbanCardId, KanbanColumn,
    KanbanColumnId, KanbanDocument, KanbanMove,
};

mod pivot_view;
pub use pivot_view::{pivot_view, PivotColumnKey, PivotView, PivotViewHandle};

mod schedule_model;
mod scheduler_view;
pub use scheduler_view::{
    project_schedule, resolve_schedule_local, scheduler_view, CivilTimeZone, ScheduleCoverage,
    ScheduleDocument, ScheduleDraft, ScheduleEdit, ScheduleEvent, ScheduleEventId, ScheduleFold,
    ScheduleMode, ScheduleProjection, ScheduleRange, ScheduleSegment, ScheduleWindow,
    SchedulerView, SchedulerViewHandle,
};
