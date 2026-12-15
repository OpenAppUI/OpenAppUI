# openapp-widgets crate-bundle catalog — en-US (the SOURCE language).
#
# This is the macro-time validation source: the `tr!` proc-macro
# (`openapp-i18n-macros`) parses THIS file at expansion time (the crate's
# `build.rs` points `OPENAPP_I18N_DIR` at `crates/openapp-widgets/i18n/`) and
# validates every `tr!(<key>[, <arg> = …])` call site against the message ids +
# `{ $var }` reference sets collected here. A typo'd key or a mismatched arg set
# is a COMPILE error at the call site.
#
# Registered as the LOWEST-priority crate-bundle layer BELOW app bundles through
# `FluentTranslator::from_roots`' ordered roots (app over crate). An app-level
# catalog that redefines any of these keys overrides the crate string; a
# crate-only key still resolves here.
#
# The keys are grouped by the widget that reads them (the comment above each
# group names it). The `find-bar-match-counter` message ("3/7") carries
# `$current` / `$total` as NUMBERS: NUMBER() writes them in the format locale's
# digits and grouping.

# DefaultTextContextMenu (context_menu.rs:270/:281/:295/:309)
context-menu-cut          = Cut
context-menu-copy         = Copy
context-menu-paste        = Paste
context-menu-select-all   = Select All

# Correction menu — Add to Dictionary / Ignore (correction_menu.rs)
context-menu-add-to-dictionary = Add to Dictionary
context-menu-ignore-spelling   = Ignore

# FormDialog action-row labels (form_dialog.rs:667/:704)
form-dialog-apply         = Apply
form-dialog-cancel        = Cancel

# FindBar placeholder + button labels (find_bar.rs:912/:971)
find-bar-placeholder      = Find
# REPLACE-MODE row-2 TEXT buttons. The find bar has no abbreviated plate
# labels; replace mode paints full-text
# buttons, so `find-bar-replace` / `find-bar-replace-all` carry the full words
# ("Replace" / "Replace all"). `find-bar-replace-with` is the row-2 replace-field
# placeholder hint. The previous / next / close buttons paint glyphs, not text.
find-bar-replace          = Replace
find-bar-replace-all      = Replace all
find-bar-replace-with     = Replace

# FindBar match counter (find_bar.rs:792/:796) — the entry-omitted strings.
find-bar-no-matches       = No matches
find-bar-match-counter    = { NUMBER($current) }/{ NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs) — the audible
# `value` string the ListView / TableView / VirtualList / Tree / open-list
# container node speaks (per-item AX child nodes cannot exist for a paint-only
# virtualized row; see the module rustdoc). `collection-readout-size` is the
# singular-aware collection-size floor spoken with nothing selected; `-row-of`
# locates a single selection (1-based); `-cardinality` counts a multi-selection.
collection-readout-size   = { $count ->
        [one] 1 item
       *[other] { $count } items
    }
collection-readout-row-of = Row { NUMBER($position) } of { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } of { NUMBER($total) } selected

# A sortable table column header speaks its sort order (table_view.rs).
table-header-sorted-ascending = Sorted ascending
table-header-sorted-descending = Sorted descending

# Named overlay container (toast.rs) — the accessible NAME of the singular
# overlay container node, so a VoiceOver crossing into the toast layer announces
# it by identity instead of a bare "group".
toast-overlay-container-label = Notifications

# Operable split divider (splitter.rs / split_view.rs) — the default accessible
# NAME of the divider a user moves (AxRole::Splitter), so VoiceOver
# announces "Divider, splitter" instead of an unnamed control.
split-divider-label = Divider

# DateTimePicker halves (date_time_picker.rs): each half names itself; the
# composite's own label names the group around them.
date-time-picker-date-label = Date
date-time-picker-time-label = Time

# TimePicker active field (time_picker.rs) — while the picker has
# the focus its spoken value names the field the keyboard types into, then the
# time: "Hour, 2:05 PM". The field names are CLDR's field display names
# (hour, minute, second, dayperiod), capitalized as a standalone label.
time-picker-field-hour = Hour
time-picker-field-minute = Minute
time-picker-field-second = Second
time-picker-field-day-period = AM/PM
time-picker-value = { $field }, { $time }

# Percent readout (progress.rs / split_view.rs) — the spoken
# percent of a ProgressBar and a split divider. CLDR's percent pattern for the
# language places the sign; the number is formatted by the one number formatter
# for the format locale (its digits). en: "42%".
percent-readout = { NUMBER($value) }%

# Ranged-control readout (slider.rs / dial.rs / range_slider.rs)
# — the spoken value of a Slider, Dial or RangeSlider with its bounds (ranged
# controls keep the bounds, through this ONE message). `value`,
# `min` and `max` arrive already formatted for the format locale (its digits);
# a RangeSlider's two halves arrive as one `value` from `ranged-span-readout`.
ranged-readout = { $value } (min { $min }, max { $max })
ranged-span-readout = { $low } – { $high }
# Indeterminate ProgressBar readout (progress.rs) — spoken while
# the bar has no fraction.
progress-busy-readout = busy
progress-spinner-name = Loading
# Toolbar overflow chip (toolbar.rs) — the accessible name of
# the trailing button that opens the overflow drawer.
toolbar-overflow-label = More

# Chrome words the catalog owns:
# the Wizard's footer (wizard.rs — the primary reads Next, then Finish on the
# last page), the About dialog's OK and its spoken name (about_dialog.rs), the
# row of an empty dynamic submenu (menu_widget.rs), the colour picker's
# cleared-colour row (color_picker.rs), the split button's caret name
# (split_button.rs), both command palettes' placeholder and the palette's
# toggle action's display title (command_palette.rs, action_palette.rs).
wizard-back                  = Back
wizard-next                  = Next
wizard-finish                = Finish
wizard-cancel                = Cancel
# The Wizard's spoken name — the current step and the page count.
wizard-step-of               = Step { NUMBER($step) } of { NUMBER($count) }
wizard-step-titled           = Step { NUMBER($step) } of { NUMBER($count) }: { $title }
about-dialog-ok              = OK
about-dialog-name            = About
menu-empty-submenu           = No Items
color-picker-no-color        = No color
split-button-show-options    = Show options
command-palette-placeholder  = Type a command…
command-palette-toggle-title = Toggle Command Palette
# The command palette's search field (its accessible name).
command-palette-search-label = Search commands

# Platform menus — the platform-services words macOS does NOT supply:
# the ten predefined MenuRole rows, the standard menus' top level and the
# synthesized macOS application menu. Resolved through openapp-widgets'
# menu-word source (installed by openapp::install_default_factories); a bare
# openapp-widget app keeps platform-services' English fallback. `$app` is the
# process / bundle display name. Cut/Copy/Paste/Select All match their
# context-menu twins by translation, not by key (the twins stay theirs).
menu-undo            = Undo
menu-redo            = Redo
menu-cut             = Cut
menu-copy            = Copy
menu-paste           = Paste
menu-select-all      = Select All
menu-close-window    = Close Window
menu-minimize        = Minimize
menu-zoom            = Zoom
menu-quit            = Quit
menu-file            = File
menu-edit            = Edit
menu-window          = Window
menu-help            = Help
menu-app-about       = About { $app }
menu-app-hide        = Hide { $app }
menu-app-hide-others = Hide Others
menu-app-show-all    = Show All
menu-app-quit        = Quit { $app }

# SheetView — a Bool cell's words (the spreadsheet convention: TRUE / FALSE
# in the user's language). The edit buffer keeps the machine form; typed parse-back is
# a declared v2 seam.
sheet-true  = TRUE
sheet-false = FALSE

# Off-macOS standard application actions (lsvc-06).
menu-about = About
menu-preferences = Preferences…
# Required field marker, a separate label part at the label face.
form-field-required-marker = *

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = above
doc-field-below = below
doc-field-on-page = on page { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = Cell editor
## Charts. Data
# (x, y, labels, series names) arrives pre-formatted by the chart's axis
# formatters; counts go through NUMBER(). Slices reuse `percent-readout`.
chart-kind-line = Line chart
chart-kind-area = Area chart
chart-kind-bar = Bar chart
chart-kind-scatter = Scatter chart
chart-kind-bubble = Bubble chart
chart-kind-pie = Pie chart
chart-kind-donut = Donut chart
chart-kind-sparkline = Sparkline
chart-summary = { $kind }, { $series ->
        [one] 1 series
       *[other] { NUMBER($series) } series
    }
chart-summary-range = { $kind }, { $series ->
        [one] 1 series
       *[other] { NUMBER($series) } series
    }, { $from }–{ $to }
chart-summary-slices = { $kind }, { $count ->
        [one] 1 slice
       *[other] { NUMBER($count) } slices
    }
chart-point = { $x }: { $value }
# An axis' percentage (`AxisFormat::Percent`): the number arrives formatted
# (×100, its digits); place the percent sign as the locale writes it.
chart-percent = { $value }%
# An accounting axis (`AxisFormat::accounting`): a negative amount (the
# amount arrives formatted, without its sign) and zero, as the locale's
# accounting style writes them.
chart-accounting-negative = ({ $amount })
chart-accounting-zero = -
chart-point-series = { $x }, { $series }: { $value }
chart-point-size = { $point }, size { $size }
chart-slice = { $label }: { $share } ({ $value })
# A slice of one ring of several (a pie or donut over several series).
chart-slice-series = { $label }, { $series }: { $share } ({ $value })
# A trendline's accessible name: its kind (and, of several series, its series).
chart-trend-linear = Linear
chart-trend-exponential = Exponential
chart-trend-logarithmic = Logarithmic
chart-trend-power = Power
chart-trend-polynomial = Polynomial
chart-trend-moving-average = Moving average
chart-trendline = { $kind } trendline
chart-trendline-series = { $kind } trendline, { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }, { $r_squared }
chart-other = Other
chart-state-empty = No data
chart-state-loading = Loading data…
chart-state-error = Couldn't load the data
chart-table = Data table
chart-column-series = Series
chart-column-category = Category
chart-column-x = X
chart-column-value = Value
chart-column-share = Share
chart-column-size = Size
chart-legend = Legend
# A series on the secondary value axis, as the legend and the data table name it;
# and the separator between the series names that title an axis.
chart-legend-secondary = { $series } (secondary axis)
chart-list-separator = { ", " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = Search
# The search field's clear button (its accessible name).
search-field-clear = Clear search

## Alert / confirm.
alert-ok = OK
alert-cancel = Cancel

## Links.

## Popover.

# Accessible name of the native inline banner dismissal button.
notification-banner-dismiss = Dismiss

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = Invalid pattern
find-bar-incomplete-pattern = Incomplete pattern
find-bar-pattern-limit = Pattern too large

property-apply = Apply

property-cancel = Cancel

property-reset = Reset

property-mixed = Multiple values

filter-add-rule = Add rule

filter-add-group = Add group

filter-remove = Remove

filter-move-up = Move up

filter-move-down = Move down

filter-match = Match

filter-field = Field

filter-operator = Operator

filter-value = Value

filter-add-value = Add value

property-search = Search properties

filter-move-to-group = Move to group

# Read-only text comparison
diff-original = Original
diff-modified = Modified
diff-unified = Unified diff
diff-side-by-side = Side by side
diff-previous = Previous change
diff-next = Next change
diff-cancel = Cancel comparison
diff-pending = Comparing…
diff-executor-required = Large comparisons require an asynchronous executor.
diff-cancelled = Comparison cancelled
diff-size-limit = Inputs exceed the comparison size limit.
diff-work-limit = Comparison exceeds the work limit.
diff-hunk-summary = Change { NUMBER($current) } of { NUMBER($total) }: − original { $original }; + modified { $modified }
diff-change-count = { $count ->
    [one] { NUMBER($count) } change
   *[other] { NUMBER($count) } changes
}
diff-empty-range = after line { NUMBER($line) }
diff-line-range = lines { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = Timeline
timeline-ruler = Time ruler; drag to move the playhead
timeline-earlier = Move earlier
timeline-later = Move later
timeline-playhead = Playhead (ticks)
timeline-start = Start (ticks)
timeline-end = End (ticks)
timeline-track = Track ID
editor-zoom-in = Zoom in
editor-zoom-out = Zoom out
editor-cancel = Cancel edit
editor-no-selection = Select an editable object
editor-name = Name
timeline-marker-time = Marker tick
graph-title = Node graph
graph-node = Node
graph-input = Input
graph-output = Output
graph-edge = Connection
graph-port-help = Activate an output, then an input to connect; Escape cancels.
graph-connecting = Connecting from port
graph-connect-help = Choose an output and an input to connect without dragging.
graph-connect = Connect
graph-unlimited = Unlimited connections
graph-position-x = X
graph-position-y = Y
editor-locked = Locked
editor-delete = Delete selected
editor-copy = Copy node
editor-paste = Paste nodes

image-source-failed = Image could not be read or decoded.

scene-fit = Fit (Home)
scene-logical-size = 100% logical
scene-device-size = 1:1 device pixels
scene-rotate-left = Rotate left
scene-rotate-right = Rotate right
scene-reset-rotation = Reset rotation
scene-mode-fit = Fit
scene-mode-manual = Manual
scene-set-zoom = Set zoom (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = Expand or collapse row

# Physical print preview; page layout and output share the accepted document.
preview-title = Print preview
preview-previous = Previous page
preview-next = Next page
preview-page-status = Page { NUMBER($page) } of { NUMBER($count) }
preview-selected-page = { $page } (current)
preview-go-page = Go to page
preview-fit-page = Fit page
preview-fit-width = Fit width
preview-actual-size = 100%
preview-zoom-status = { NUMBER($percent) }%
preview-page-canvas = Print page. Page Up and Page Down navigate; arrow keys pan; plus and minus zoom.
preview-thumbnails = Page thumbnails
preview-export = Export PDF
preview-print = Print…
preview-print-pending = Printing…
preview-print-completed = Print job completed
preview-print-cancelled = Printing cancelled
preview-print-failed = Printing failed: { $reason }
preview-source-text = Document source text
preview-page-setup = Page setup
preview-setup-unavailable = Page setup requires an owned document and no pending print job.
preview-source-changed = The document changed; cancel to reload page setup.
preview-paper = Paper
preview-letter = US Letter
preview-a4 = A4
preview-custom = Custom
preview-orientation = Orientation
preview-portrait = Portrait
preview-landscape = Landscape
preview-width = Paper width
preview-height = Paper height
preview-margin-top = Top margin
preview-margin-right = Right margin
preview-margin-bottom = Bottom margin
preview-margin-left = Left margin
preview-units = Dimensions use document units; PDF points per unit are preserved on Apply. Section overrides remain part of the document.
preview-print-unsupported = Printing is unavailable on this platform.
preview-print-invalid-pdf = The printer could not open the prepared PDF.
preview-thumbnail = Page { NUMBER($page) }
preview-current-thumbnail = • Page { NUMBER($page) }
preview-page-hint = Page
preview-document-text = Document text

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = equals
filter-op-not-equals = not equals
filter-op-less = less than
filter-op-less-equal = at most
filter-op-greater = greater than
filter-op-greater-equal = at least
filter-op-between = between
filter-op-in = in
filter-op-contains = contains
filter-op-starts-with = starts with
filter-op-ends-with = ends with
filter-op-is-null = is null
filter-op-is-not-null = is not null
filter-logic-and = AND
filter-logic-or = OR
filter-group-name = Group { NUMBER($id) }
filter-value-numbered = Value { NUMBER($index) }
filter-rule-removed = Rule removed
filter-error-duplicate-field = Duplicate schema field ID
filter-error-choice-type = Choice type differs from field
filter-error-depth = Maximum nesting depth is 8
filter-error-duplicate-node = Duplicate node ID
filter-error-empty-group = This group needs a rule
filter-error-unknown-field = Unknown field
filter-error-operator-incompatible = Operator is incompatible with field
filter-error-operands-required = Complete the required operands
filter-error-operand-invalid = Invalid operand type or choice
filter-error-bounds-order = Lower bound exceeds upper bound
filter-error-size = Maximum filter size is 200 nodes
filter-error-applied-changed = The applied filter changed; cancel to reload
filter-error-ids-exhausted = Filter node IDs are exhausted
filter-error-no-fields = No fields available
filter-error-unknown-group = Unknown group
filter-error-unknown-node = Unknown node or root
filter-error-move-into-self = Cannot move a node into itself
filter-error-move-into-descendant = Cannot move a group into its descendant
filter-error-invalid-destination = Invalid destination position
filter-error-earlier-operand = Complete the earlier operand first
property-error-source-changed = The source changed; cancel to reload.
property-error-read-only = This property is read-only.
property-error-revision-changed = The target or source revision changed; cancel to reload.
property-error-unavailable = This property is unavailable.
property-error-no-default = No default is available.
property-error-duplicate-id = Duplicate inspector property ID: { $id }
editor-preparation-invalid = Correct the invalid value before applying.
editor-preparation-composing = Finish text composition before applying.
editor-preparation-disabled = This field is disabled.
number-field-mixed-values = Multiple values
number-field-no-selection = No selection
number-field-edit-not-applied = The edit could not be applied
number-field-value-required = A number is required
number-field-invalid-number = Invalid number
number-field-not-finite = Number must be finite
editor-error-document-unavailable = Document is unavailable
editor-error-finish-current-edit = Finish or cancel the current edit first
editor-error-document-changed = The document changed during this edit
editor-error-revision-exhausted = Document revision exhausted
editor-error-gesture-rejected = The gesture was rejected
editor-error-select-object = Select an object
editor-error-object-removed = Object was removed
graph-node-locked-label = { $label } (locked)
graph-error-finish-node-edit-first = Finish or cancel the node edit first
graph-error-node-edit-active = A node edit is already active
graph-error-finish-connection-first = Finish or cancel the connection first
graph-error-node-removed = Node was removed
graph-error-node-locked = Node is locked
graph-error-finish-node-edit = Finish the node edit first
graph-error-output-port-removed = Output port was removed
graph-error-input-port-removed = Input port was removed
graph-error-start-from-output = Start from an output port
graph-error-connection-changed = The graph changed during this connection
graph-error-graph-changed = The graph changed during this edit
graph-error-port-removed = Port was removed
graph-error-edge-removed = Edge was removed
graph-error-choose-output-port = Choose an output port first
graph-error-choose-output = Choose an output first
graph-error-select-node = Select a node
graph-error-clipboard-empty = Clipboard has no graph text
graph-error-no-active-move = No active node move
graph-error-size-limit = Graph size limit exceeded
graph-error-ids-unique = Graph IDs must be nonzero and unique
graph-error-invalid-node = Invalid node position or label
graph-error-invalid-port = A port needs an existing node and a bounded type key
graph-error-type-mismatch = Connect an output to an input of the same type
graph-error-duplicate-connection = This connection already exists
graph-error-port-capacity = Port capacity exceeded
graph-error-cycle = This graph does not permit directed cycles
graph-error-paste-offset = Paste offset must be finite
graph-error-ids-exhausted = Graph IDs exhausted
graph-error-clipboard-version = Unsupported graph clipboard version
graph-error-copy-selection = Select existing nodes to copy
graph-error-clipboard-size = Graph clipboard size limit exceeded
timeline-error-timebase = Invalid timebase or frame rate
timeline-error-timebase-inexact = The timebase cannot represent this frame exactly
timeline-error-time-overflow = Timeline time overflow
timeline-error-ticks-positive = Ticks per second must be positive
timeline-error-size-limit = Timeline size limit exceeded
timeline-error-ids-unique = Timeline IDs must be nonzero and unique
timeline-error-invalid-clip = A clip needs an existing track and a positive half-open interval
timeline-error-clip-duration-overflow = Clip duration overflow
timeline-error-duration-overflow = Duration overflow
timeline-error-clip-removed = Clip was removed
timeline-error-clip-locked = Clip or track is locked
timeline-error-track-removed = Track was removed
timeline-error-track-not-empty = Only empty unlocked tracks can be removed
timeline-error-target-track-locked = Target track is locked
timeline-error-track-locked = Track is locked
timeline-error-marker-removed = Marker was removed
timeline-error-coordinate-not-finite = Timeline coordinate is not finite
timeline-error-coordinate-overflow = Timeline coordinate overflow
timeline-error-finish-pointer-edit = Finish or cancel the pointer edit first
timeline-error-clip-edit-active = A clip edit is already active
timeline-error-edit-active = An edit is already active
timeline-error-no-target-track = No target track
timeline-error-select-clip = Select a clip
timeline-error-select-clip-or-marker = Select a clip or marker
timeline-error-no-active-clip-edit = No active clip edit
timeline-error-preview-active-clip = Preview must move or trim the active clip
timeline-error-snap-positive = Snap step must be positive
preview-error-unavailable = No prepared print pages are available
preview-error-busy = A print job is still pending
preview-error-retired = The print preview has been removed
preview-error-invalid-setup = Page setup requires a document and valid paper/margins
tree-grid-error-tree-column = The tree column must be one of the declared columns
tree-grid-error-duplicate-column = Column IDs must be unique

menu-shortcut-shadowed = Shortcut shadowed
menu-shortcut-focused-editor = Focused editor
menu-shortcut-unavailable = Shortcut unavailable

# Typed token selection
token-retired = This token field has been removed.
token-read-only = This field is read-only.
token-invalid-source = Selected keys and option keys must be unique.
token-duplicate = This item is already selected.
token-unavailable = This item is unavailable for this operation.
token-limit = The selection limit has been reached.
token-added = Added { $item }.
token-removed = Removed { $item }.
token-cleared = Removed all removable items.
token-title = Selected items
token-missing-label = Unavailable selection
token-clear = Clear removable items
token-query = Add item

# Native Kanban board
kanban-invalid-source = Board identities must be unique and reference existing columns.
kanban-card-missing = This card was removed.
kanban-column-missing = This column was removed.
kanban-locked = This card or column is locked.
kanban-target-missing = The destination card was removed or changed columns.
kanban-retired = This board has been removed.
kanban-read-only = This board is read-only.
kanban-conflict = The board changed during the move.
kanban-moved = Moved { $item } to { $column }.
kanban-title = Board
kanban-empty = No cards
kanban-to-column = Move to column
kanban-up = Move up
kanban-down = Move down
kanban-top = Move to top
kanban-bottom = Move to bottom
kanban-move = Move…
kanban-card-name = { $item }, { $column }
kanban-selected = Selected card
kanban-card = Card
kanban-before = Move before card

# Pivot aggregation and civil schedule controls.
pivot-title = Pivot table
pivot-total = Grand total
pivot-missing = Missing
pivot-error = Aggregation error
pivot-config = Configure pivot
pivot-conflict = The accepted pivot changed; cancel to reload.
pivot-rows = Row dimensions
pivot-columns = Column dimensions
pivot-measures = Measures
pivot-group = Group
pivot-drill = Show source records
pivot-retired = The pivot view is no longer mounted.
schedule-title = Schedule
schedule-limit = Schedule admission limit exceeded.
schedule-invalid = Invalid event or date range.
schedule-fold = This clock occurs twice. Choose an offset.
schedule-gap = This clock does not exist in the selected zone.
schedule-loading = Events are loading or this window is incomplete.
schedule-missing = This occurrence no longer exists.
schedule-locked = Locked occurrence
schedule-zone-error = Time zone error
schedule-retired = The schedule is no longer mounted.
schedule-read-only = This schedule is read-only.
schedule-conflict = The schedule changed; cancel to reload.
schedule-incomplete = Load this window before editing appointments.
schedule-finish-edit = Apply or cancel the current event draft first.
schedule-applied = Schedule updated.
schedule-new = New appointment
schedule-select = Select an appointment or create one.
schedule-empty = No appointments in this window.
schedule-skipped = This civil date was skipped in this zone.
schedule-day-ended = This local day has ended.
schedule-edit-event = Edit appointment
schedule-all-day = All day (exclusive end date)
schedule-event-title = Appointment title
schedule-start-date = Start date
schedule-start-time = Start time
schedule-end-date = End date (exclusive)
schedule-end-time = End time
schedule-start = Start
schedule-end = End
schedule-start-fold = Start clock occurrence
schedule-end-fold = End clock occurrence
schedule-require-choice = Choose if the clock repeats
schedule-earlier = Earlier instant
schedule-later = Later instant
schedule-delete = Delete appointment
schedule-previous = Previous period
schedule-next = Next period
schedule-date = Visible date
schedule-agenda = Agenda
schedule-day = Day
schedule-week = Week
schedule-mode = Schedule presentation
schedule-zone = Display time zone
schedule-create = Create appointment
schedule-move-previous = Move to previous date
schedule-move-next = Move to next date
schedule-extend = Extend by 15 minutes / one day
schedule-shorten = Shorten by 15 minutes / one day
schedule-selected = Selected appointment
# Composition of already-translated parts: order and separators.
pivot-column-name = { $path } · { $measure }
pivot-error-detail = { $label }: { $error }
# A validation summary row: the field's name, then its message.
form-validation-summary-row = { $label }: { $message }
schedule-instant = { $time } UTC{ $offset }
schedule-event-name = { $title } · { $range } · { $action }
schedule-range-all-day = { $label } · { $start } — { $end }
schedule-range-timed = { $start_date } { $start_time } — { $end_date } { $end_time } · { $zone } · { $duration }
schedule-day-header =
    { $date }
    { $hours }
schedule-caption = { $date } · { $zone }
schedule-selected-event = { $label } · { $name }
schedule-locked-title = { $label } · { $title }
schedule-fold-choice = { $label }: { $earlier } ({ $earlier_unix }) / { $later } ({ $later_unix })
pivot-invalid-spec = Invalid pivot specification.
pivot-unavailable = Source data is unavailable.
pivot-limit = Aggregation budget exceeded.
pivot-duplicate = Source record keys must be unique.
pivot-type = A source value has the wrong field type.
pivot-nonfinite = A numeric value is not finite.
pivot-overflow = Aggregate value exceeds its numeric range.
pivot-source-changed = Source changed during aggregation.
schedule-unknown-zone = Unknown time zone.
schedule-invalid-clock = Invalid civil date or clock.
schedule-out-of-range = Time is outside the supported range.

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } loaded
paging-loaded-total = { NUMBER($loaded) } of { NUMBER($total) } loaded
paging-loading = Loading
paging-failed = Loading failed
paging-retired = Loading stopped
paging-cancelled = Loading cancelled
paging-end = All items loaded
paging-limit = Retention limit reached
paging-more = More available
paging-load-more = Load more
paging-retry = Retry
paging-pause = Pause automatic loading
paging-resume = Resume automatic loading
paging-paused = Automatic loading paused

paging-retained = { NUMBER($retained) } retained in this window
paging-retention-blocked = Retained records are still in use. Finish editing or scroll past them, then retry

paging-load-before = Load earlier
paging-retry-before = Retry earlier records
paging-loading-before = Loading earlier records

# Content panel status strip: the default words per content status.
content-status-loading = Loading…
content-status-refreshing = Refreshing…
content-status-empty = Nothing here yet
content-status-filtered-empty = No items match the current filter
content-status-failed = Could not load
content-status-interrupted = Loading was interrupted
content-status-retired = No longer available

# The component preview runner's own toolbar.
preview-controls = Preview controls
preview-reset-fixture = Reset fixture
preview-appearance-light = Light
preview-appearance-dark = Dark
preview-appearance-system = System
# Document workflows: the Save and Save As actions, the close confirmation and
# the operation refusals it shows.
document-action-save = Save
document-action-save-as = Save As…
document-close-title = Save changes before closing?
document-close-save = Save changes
document-close-discard = Discard changes
document-close-cancel = Keep editing
document-untitled = Untitled
document-error-busy = Another document operation is in progress
document-error-unsettled = Finish composition or the edit preview before saving or closing
document-error-retired = This document has been closed
document-error-stale = The document changed; confirm the operation again
document-error-no-location = Choose a location with Save As
document-error-external-change = The file changed on disk; choose Save As or explicitly overwrite it
