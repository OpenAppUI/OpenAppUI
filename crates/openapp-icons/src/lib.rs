//! The in-house OpenApp icon set.
//!
//! A single flat [`OpenIcon`] enum names every glyph in the set; [`shared_icon`]
//! turns a name into a ready-to-draw [`openapp_paint::Icon`] resource,
//! parsing each glyph's embedded SVG source **once per thread** and sharing
//! the parsed resource (and therefore its per-`Icon` raster LRU) across all
//! callers via `Rc`.
//!
//! # Layout of this crate
//!
//! The glyph *sources* live one-module-per-category so glyph authors only
//! ever fill string literals in their own file and never touch shared files:
//!
//! - [`text_format`](self) — `src/text_format.rs` (alignment, emphasis,
//!   lists, indent, headings, code, links)
//! - `src/navigation.rs` (chevrons, arrows, expand/collapse, undo/redo,
//!   history, home)
//! - `src/objects.rs` (files, folders, security, time, search)
//! - `src/ui_chrome.rs` (window/panel chrome, sorting, grips, ellipses)
//! - `src/media_misc.rs` (transport, volume, day/night, status circles,
//!   share/copy/edit)
//!
//! Every glyph obeys the design grammar in `crates/openapp-icons/DESIGN.md`
//! (24x24 viewBox, 2px `currentColor` stroke, 1px safe margin, standard
//! metaphors). Read that file before authoring a glyph — it also records the
//! validated constraints of the SVG walker in
//! `crates/openapp-paint/src/icon.rs` (no gradients, no clip-paths, caps and
//! joins not yet forwarded, and so on).
//!
//! # Accessor shape (why `Rc`, and why an `owned_icon` sibling exists)
//!
//! [`shared_icon`] returns `Rc<openapp_paint::Icon>`: the SVG parser runs once per
//! glyph per thread, and every caller shares the same raster cache (a toolbar
//! drawing the same 16px glyph in ten places rasterizes it once). `Icon` holds a `RefCell`
//! (`!Sync`), so the cache is a `thread_local!`, not a `OnceLock` — in
//! practice the UI is main-thread-pinned, making "once per thread" and "once
//! per process" the same thing.
//!
//! For consumers that need an *owned* `Icon` — the by-value
//! `openapp_widgets::icon(resource)` embed, or anything calling the
//! consuming-self [`openapp_paint::Icon::tint`] builder — [`owned_icon`]
//! hands out a clone of that same shared resource. `openapp_paint::Icon` is
//! `Clone` with SHARED-handle semantics: a clone shares the parsed tree and
//! the raster cache, while its intent (`.tint`) and name stay per-clone
//! values. So no path re-runs the parser after the first use of a glyph.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

mod media_misc;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output.
mod memo_eq_impls;

mod navigation;
mod objects;
mod text_format;
mod ui_chrome;

/// The five authoring categories of the set. Each maps 1:1 to a source
/// module (`src/<category>.rs`) so glyph authors work file-disjointly.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IconCategory {
    /// Text-formatting glyphs (`src/text_format.rs`).
    TextFormat,
    /// Navigation glyphs (`src/navigation.rs`).
    Navigation,
    /// Object/document glyphs (`src/objects.rs`).
    Objects,
    /// Window/panel-chrome glyphs (`src/ui_chrome.rs`).
    UiChrome,
    /// Media-transport + status/miscellaneous glyphs (`src/media_misc.rs`).
    MediaMisc,
}

/// Every glyph in the OpenApp icon set, flat and PascalCase.
///
/// Variant order groups by [`IconCategory`] (the order of [`OpenIcon::ALL`]
/// and of the category modules). The canonical kebab-case name of each glyph
/// — used for contact-sheet filenames and diagnostics — is
/// [`OpenIcon::name`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum OpenIcon {
    // ── text_format ────────────────────────────────────────────────────────
    /// Text bars flush left, ragged right.
    AlignLeft,
    /// Text bars centered, ragged both sides.
    AlignCenter,
    /// Text bars flush right, ragged left.
    AlignRight,
    /// Full-width text bars (justified block).
    AlignJustify,
    /// Heavy double-stemmed capital B.
    Bold,
    /// Slanted capital I with top/bottom serifs.
    Italic,
    /// U-arch over a baseline rule.
    Underline,
    /// Letterform crossed by a horizontal mid-line.
    Strikethrough,
    /// Three dots with text bars to their right.
    ListBullet,
    /// Numbered ticks with text bars to their right.
    ListNumbered,
    /// Checked boxes with text bars to their right.
    ListChecklist,
    /// Text bars with a right-pointing arrow in the left margin.
    IndentIncrease,
    /// Text bars with a left-pointing arrow in the left margin.
    IndentDecrease,
    /// Large capital A beside a small capital A.
    TextSize,
    /// Capital H (two stems + crossbar).
    Heading,
    /// Double quotation mark (two comma tails).
    Quote,
    /// Opening and closing angle brackets.
    Code,
    /// Two interlocking chain links at 45 degrees.
    Link,
    /// Chain links broken apart with a gap.
    Unlink,
    /// Highlighter marker tip over a swiped stroke.
    Highlight,
    /// Text bars with a magnifier over the lower-right (find in text).
    TextSearch,
    /// Solid box below-left, dashed source box upper-right with a routing arrow (find & replace).
    Replace,
    // ── navigation ─────────────────────────────────────────────────────────
    /// Single chevron pointing up.
    ChevronUp,
    /// Single chevron pointing down.
    ChevronDown,
    /// Single chevron pointing left.
    ChevronLeft,
    /// Single chevron pointing right.
    ChevronRight,
    /// Double chevron pointing up.
    ChevronsUp,
    /// Double chevron pointing down.
    ChevronsDown,
    /// Double chevron pointing left.
    ChevronsLeft,
    /// Double chevron pointing right.
    ChevronsRight,
    /// Forward slash — a path separator (breadcrumbs).
    Slash,
    /// Shafted arrow pointing up.
    ArrowUp,
    /// Shafted arrow pointing down.
    ArrowDown,
    /// Shafted arrow pointing left.
    ArrowLeft,
    /// Shafted arrow pointing right.
    ArrowRight,
    /// Diagonal arrow to the top-right (external link).
    ArrowUpRight,
    /// Two outward diagonal arrows from center (grow).
    Expand,
    /// Two inward diagonal arrows toward center (shrink).
    Collapse,
    /// Circular arrow chasing its own tail.
    Refresh,
    /// Curved arrow sweeping back to the left.
    Undo,
    /// Curved arrow sweeping forward to the right.
    Redo,
    /// Clock face with a counter-clockwise return arrow.
    History,
    /// House silhouette: roof over walls with a door notch.
    Home,
    /// Top arrow pointing right over bottom arrow pointing left (exchange) —
    /// the find bar's replace idiom.
    SwapHorizontal,
    // ── objects ────────────────────────────────────────────────────────────
    /// Portrait page with a folded top-right dog-ear.
    File,
    /// Dog-eared page with a small plus.
    FilePlus,
    /// Folder silhouette with a top tab.
    Folder,
    /// Folder with its front panel tilted open.
    FolderOpen,
    /// Floppy-disk outline (notched square + label).
    Save,
    /// Waste bin with lid and handle.
    Trash,
    /// Gear: toothed ring around a hub circle.
    SettingsGear,
    /// Magnifier: lens circle + diagonal handle.
    Search,
    /// Magnifier with a plus inside the lens.
    ZoomIn,
    /// Magnifier with a minus inside the lens.
    ZoomOut,
    /// Closed padlock: body with shackle seated.
    Lock,
    /// Padlock with the shackle swung open.
    Unlock,
    /// Almond eye outline with a pupil dot.
    Eye,
    /// Eye crossed by a diagonal slash (hidden).
    EyeOff,
    /// Five-point star outline.
    Star,
    /// Five-point star, solid fill (no stroke).
    StarFilled,
    /// Bell body with a clapper hint at the base.
    Bell,
    /// Tilted price-tag with a punch hole.
    Tag,
    /// Ribbon rectangle with a V notch cut from the bottom.
    Bookmark,
    /// Bent wire paperclip at a slight angle.
    Paperclip,
    /// Month grid: rounded page, two binding posts, header rule.
    Calendar,
    /// Clock circle with hour and minute hands.
    Clock,
    /// Person: head circle above a shoulders arc.
    Person,
    // ── ui_chrome ──────────────────────────────────────────────────────────
    /// Diagonal cross (dismiss).
    CloseX,
    /// Single checkmark tick.
    Check,
    /// Two offset checkmark ticks.
    CheckDouble,
    /// Vertical + horizontal cross (add).
    Plus,
    /// Single horizontal bar (remove).
    Minus,
    /// Three dots in a row.
    EllipsisHorizontal,
    /// Three dots in a column.
    EllipsisVertical,
    /// Two columns of three grip dots.
    DragHandle,
    /// Four rounded squares in a 2x2 grid.
    Grid,
    /// Two stacked full-width rounded bars.
    Rows,
    /// Two side-by-side full-height rounded bars.
    Columns,
    /// Window frame with a left pane divider.
    SidebarLeft,
    /// Window frame with a right pane divider.
    SidebarRight,
    /// Window frame with a bottom pane divider.
    PanelBottom,
    /// Frame split into side-by-side panes by a center vertical divider.
    SplitHorizontal,
    /// Frame split into stacked panes by a center horizontal divider.
    SplitVertical,
    /// Frame with outward diagonal arrows at opposite corners.
    Maximize,
    /// Frame with inward diagonal arrows at opposite corners.
    Minimize,
    /// Pushpin: head disc with an angled shaft.
    Pin,
    /// Funnel outline (narrowing filter).
    Filter,
    /// Bars growing short-to-long with an up cue.
    SortAscending,
    /// Bars shrinking long-to-short with a down cue.
    SortDescending,
    /// Three full-width horizontal bars.
    MenuHamburger,
    // ── media_misc ─────────────────────────────────────────────────────────
    /// Right-pointing play triangle (optically right of center).
    Play,
    /// Two vertical pause bars.
    Pause,
    /// Rounded stop square.
    Stop,
    /// Solid record dot (filled circle, no stroke).
    Record,
    /// Forward triangle against a right end-bar.
    SkipForward,
    /// Backward triangle against a left end-bar.
    SkipBack,
    /// Speaker wedge with sound arcs.
    Volume,
    /// Speaker wedge with a mute cross.
    VolumeMute,
    /// Sun disc with radiating rays.
    Sun,
    /// Crescent moon.
    Moon,
    /// Circle enclosing an information "i".
    InfoCircle,
    /// Triangle enclosing an exclamation mark.
    AlertTriangle,
    /// Circle enclosing an exclamation mark.
    AlertCircle,
    /// Circle enclosing a question mark.
    HelpCircle,
    /// Down arrow descending into a tray.
    Download,
    /// Up arrow rising from a tray.
    Upload,
    /// Up arrow escaping through the top of a box (macOS share).
    Share,
    /// Two offset overlapping rounded rectangles.
    Copy,
    /// Clipboard: rounded board with a top clip tab.
    Clipboard,
    /// Crossed scissor blades with ring handles.
    Scissors,
    /// Diagonal pencil with its tip on a baseline.
    PencilEdit,
    /// Painter's palette with a thumb hole and paint dots.
    Palette,
    /// Beamed pair of eighth notes: two solid noteheads, stems joined by a
    /// rising beam.
    MusicNote,
    /// Disc/record: outer circle with a small center-hole circle.
    Disc,
}

impl OpenIcon {
    /// Every glyph in the set, in category order (the order of the enum
    /// declaration). The iteration source for the contact sheet and the
    /// render/completeness tests.
    ///
    /// Keep in sync with the enum: adding a variant without listing it here
    /// hides it from the tests and the sheet (the exhaustive matches in
    /// [`OpenIcon::name`] / [`OpenIcon::category`] are the compile-time
    /// forcing function that flags a new variant).
    pub const ALL: &'static [OpenIcon] = &[
        // text_format
        OpenIcon::AlignLeft,
        OpenIcon::AlignCenter,
        OpenIcon::AlignRight,
        OpenIcon::AlignJustify,
        OpenIcon::Bold,
        OpenIcon::Italic,
        OpenIcon::Underline,
        OpenIcon::Strikethrough,
        OpenIcon::ListBullet,
        OpenIcon::ListNumbered,
        OpenIcon::ListChecklist,
        OpenIcon::IndentIncrease,
        OpenIcon::IndentDecrease,
        OpenIcon::TextSize,
        OpenIcon::Heading,
        OpenIcon::Quote,
        OpenIcon::Code,
        OpenIcon::Link,
        OpenIcon::Unlink,
        OpenIcon::Highlight,
        OpenIcon::TextSearch,
        OpenIcon::Replace,
        // navigation
        OpenIcon::ChevronUp,
        OpenIcon::ChevronDown,
        OpenIcon::ChevronLeft,
        OpenIcon::ChevronRight,
        OpenIcon::ChevronsUp,
        OpenIcon::ChevronsDown,
        OpenIcon::ChevronsLeft,
        OpenIcon::ChevronsRight,
        OpenIcon::Slash,
        OpenIcon::ArrowUp,
        OpenIcon::ArrowDown,
        OpenIcon::ArrowLeft,
        OpenIcon::ArrowRight,
        OpenIcon::ArrowUpRight,
        OpenIcon::Expand,
        OpenIcon::Collapse,
        OpenIcon::Refresh,
        OpenIcon::Undo,
        OpenIcon::Redo,
        OpenIcon::History,
        OpenIcon::Home,
        OpenIcon::SwapHorizontal,
        // objects
        OpenIcon::File,
        OpenIcon::FilePlus,
        OpenIcon::Folder,
        OpenIcon::FolderOpen,
        OpenIcon::Save,
        OpenIcon::Trash,
        OpenIcon::SettingsGear,
        OpenIcon::Search,
        OpenIcon::ZoomIn,
        OpenIcon::ZoomOut,
        OpenIcon::Lock,
        OpenIcon::Unlock,
        OpenIcon::Eye,
        OpenIcon::EyeOff,
        OpenIcon::Star,
        OpenIcon::StarFilled,
        OpenIcon::Bell,
        OpenIcon::Tag,
        OpenIcon::Bookmark,
        OpenIcon::Paperclip,
        OpenIcon::Calendar,
        OpenIcon::Clock,
        OpenIcon::Person,
        // ui_chrome
        OpenIcon::CloseX,
        OpenIcon::Check,
        OpenIcon::CheckDouble,
        OpenIcon::Plus,
        OpenIcon::Minus,
        OpenIcon::EllipsisHorizontal,
        OpenIcon::EllipsisVertical,
        OpenIcon::DragHandle,
        OpenIcon::Grid,
        OpenIcon::Rows,
        OpenIcon::Columns,
        OpenIcon::SidebarLeft,
        OpenIcon::SidebarRight,
        OpenIcon::PanelBottom,
        OpenIcon::SplitHorizontal,
        OpenIcon::SplitVertical,
        OpenIcon::Maximize,
        OpenIcon::Minimize,
        OpenIcon::Pin,
        OpenIcon::Filter,
        OpenIcon::SortAscending,
        OpenIcon::SortDescending,
        OpenIcon::MenuHamburger,
        // media_misc
        OpenIcon::Play,
        OpenIcon::Pause,
        OpenIcon::Stop,
        OpenIcon::Record,
        OpenIcon::SkipForward,
        OpenIcon::SkipBack,
        OpenIcon::Volume,
        OpenIcon::VolumeMute,
        OpenIcon::Sun,
        OpenIcon::Moon,
        OpenIcon::InfoCircle,
        OpenIcon::AlertTriangle,
        OpenIcon::AlertCircle,
        OpenIcon::HelpCircle,
        OpenIcon::Download,
        OpenIcon::Upload,
        OpenIcon::Share,
        OpenIcon::Copy,
        OpenIcon::Clipboard,
        OpenIcon::Scissors,
        OpenIcon::PencilEdit,
        OpenIcon::Palette,
        OpenIcon::MusicNote,
        OpenIcon::Disc,
    ];

    /// The canonical kebab-case glyph name (contact-sheet filenames,
    /// diagnostics, panic messages).
    pub fn name(self) -> &'static str {
        match self {
            OpenIcon::AlignLeft => "align-left",
            OpenIcon::AlignCenter => "align-center",
            OpenIcon::AlignRight => "align-right",
            OpenIcon::AlignJustify => "align-justify",
            OpenIcon::Bold => "bold",
            OpenIcon::Italic => "italic",
            OpenIcon::Underline => "underline",
            OpenIcon::Strikethrough => "strikethrough",
            OpenIcon::ListBullet => "list-bullet",
            OpenIcon::ListNumbered => "list-numbered",
            OpenIcon::ListChecklist => "list-checklist",
            OpenIcon::IndentIncrease => "indent-increase",
            OpenIcon::IndentDecrease => "indent-decrease",
            OpenIcon::TextSize => "text-size",
            OpenIcon::Heading => "heading",
            OpenIcon::Quote => "quote",
            OpenIcon::Code => "code",
            OpenIcon::Link => "link",
            OpenIcon::Unlink => "unlink",
            OpenIcon::Highlight => "highlight",
            OpenIcon::TextSearch => "text-search",
            OpenIcon::Replace => "replace",
            OpenIcon::ChevronUp => "chevron-up",
            OpenIcon::ChevronDown => "chevron-down",
            OpenIcon::ChevronLeft => "chevron-left",
            OpenIcon::ChevronRight => "chevron-right",
            OpenIcon::ChevronsUp => "chevrons-up",
            OpenIcon::ChevronsDown => "chevrons-down",
            OpenIcon::ChevronsLeft => "chevrons-left",
            OpenIcon::ChevronsRight => "chevrons-right",
            OpenIcon::Slash => "slash",
            OpenIcon::ArrowUp => "arrow-up",
            OpenIcon::ArrowDown => "arrow-down",
            OpenIcon::ArrowLeft => "arrow-left",
            OpenIcon::ArrowRight => "arrow-right",
            OpenIcon::ArrowUpRight => "arrow-up-right",
            OpenIcon::Expand => "expand",
            OpenIcon::Collapse => "collapse",
            OpenIcon::Refresh => "refresh",
            OpenIcon::Undo => "undo",
            OpenIcon::Redo => "redo",
            OpenIcon::History => "history",
            OpenIcon::Home => "home",
            OpenIcon::SwapHorizontal => "swap-horizontal",
            OpenIcon::File => "file",
            OpenIcon::FilePlus => "file-plus",
            OpenIcon::Folder => "folder",
            OpenIcon::FolderOpen => "folder-open",
            OpenIcon::Save => "save",
            OpenIcon::Trash => "trash",
            OpenIcon::SettingsGear => "settings-gear",
            OpenIcon::Search => "search",
            OpenIcon::ZoomIn => "zoom-in",
            OpenIcon::ZoomOut => "zoom-out",
            OpenIcon::Lock => "lock",
            OpenIcon::Unlock => "unlock",
            OpenIcon::Eye => "eye",
            OpenIcon::EyeOff => "eye-off",
            OpenIcon::Star => "star",
            OpenIcon::StarFilled => "star-filled",
            OpenIcon::Bell => "bell",
            OpenIcon::Tag => "tag",
            OpenIcon::Bookmark => "bookmark",
            OpenIcon::Paperclip => "paperclip",
            OpenIcon::Calendar => "calendar",
            OpenIcon::Clock => "clock",
            OpenIcon::Person => "person",
            OpenIcon::CloseX => "close-x",
            OpenIcon::Check => "check",
            OpenIcon::CheckDouble => "check-double",
            OpenIcon::Plus => "plus",
            OpenIcon::Minus => "minus",
            OpenIcon::EllipsisHorizontal => "ellipsis-horizontal",
            OpenIcon::EllipsisVertical => "ellipsis-vertical",
            OpenIcon::DragHandle => "drag-handle",
            OpenIcon::Grid => "grid",
            OpenIcon::Rows => "rows",
            OpenIcon::Columns => "columns",
            OpenIcon::SidebarLeft => "sidebar-left",
            OpenIcon::SidebarRight => "sidebar-right",
            OpenIcon::PanelBottom => "panel-bottom",
            OpenIcon::SplitHorizontal => "split-horizontal",
            OpenIcon::SplitVertical => "split-vertical",
            OpenIcon::Maximize => "maximize",
            OpenIcon::Minimize => "minimize",
            OpenIcon::Pin => "pin",
            OpenIcon::Filter => "filter",
            OpenIcon::SortAscending => "sort-ascending",
            OpenIcon::SortDescending => "sort-descending",
            OpenIcon::MenuHamburger => "menu-hamburger",
            OpenIcon::Play => "play",
            OpenIcon::Pause => "pause",
            OpenIcon::Stop => "stop",
            OpenIcon::Record => "record",
            OpenIcon::SkipForward => "skip-forward",
            OpenIcon::SkipBack => "skip-back",
            OpenIcon::Volume => "volume",
            OpenIcon::VolumeMute => "volume-mute",
            OpenIcon::Sun => "sun",
            OpenIcon::Moon => "moon",
            OpenIcon::InfoCircle => "info-circle",
            OpenIcon::AlertTriangle => "alert-triangle",
            OpenIcon::AlertCircle => "alert-circle",
            OpenIcon::HelpCircle => "help-circle",
            OpenIcon::Download => "download",
            OpenIcon::Upload => "upload",
            OpenIcon::Share => "share",
            OpenIcon::Copy => "copy",
            OpenIcon::Clipboard => "clipboard",
            OpenIcon::Scissors => "scissors",
            OpenIcon::PencilEdit => "pencil-edit",
            OpenIcon::Palette => "palette",
            OpenIcon::MusicNote => "music-note",
            OpenIcon::Disc => "disc",
        }
    }

    /// **GAPS G14 — the glyph's human, screen-reader-facing name.**
    ///
    /// The sentence-cased de-kebab of [`Self::name`]: `OpenIcon::AlignLeft` →
    /// `"Align left"`, `OpenIcon::Bold` → `"Bold"`, `OpenIcon::ChevronDown` →
    /// `"Chevron down"`. [`owned_icon`] threads this onto the produced
    /// [`openapp_paint::Icon`] as its `semantic_name`, so an icon-only control
    /// (`toggle_button("").icon(owned_icon(OpenIcon::Bold))`) names itself for
    /// assistive tech with no `.accessibility_label` call.
    ///
    /// This is the *generic* name of the glyph, a sensible floor that prevents
    /// the unnamed-control audit failure. A call site that means something more
    /// specific than the glyph — a chevron used as "Next page", a trash icon
    /// used as "Discard draft" — overrides it with the widget's
    /// `.accessibility_label(..)`, which always wins. (Localization of these
    /// names is a follow-on; this ships the English floor.)
    pub fn accessible_name(self) -> String {
        // Sentence case: capitalize the first word only ("Align left", not
        // "Align Left") — the AccessKit name convention for a control label.
        let kebab = self.name();
        let mut out = String::with_capacity(kebab.len());
        for (word_idx, word) in kebab.split('-').enumerate() {
            if word_idx > 0 {
                out.push(' ');
            }
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                if word_idx == 0 {
                    out.extend(first.to_uppercase());
                } else {
                    out.push(first);
                }
                out.push_str(chars.as_str());
            }
        }
        out
    }

    /// The category (= source module) a glyph belongs to.
    pub fn category(self) -> IconCategory {
        use OpenIcon::*;
        match self {
            AlignLeft | AlignCenter | AlignRight | AlignJustify | Bold | Italic | Underline
            | Strikethrough | ListBullet | ListNumbered | ListChecklist | IndentIncrease
            | IndentDecrease | TextSize | Heading | Quote | Code | Link | Unlink | Highlight
            | TextSearch | Replace => IconCategory::TextFormat,
            ChevronUp | ChevronDown | ChevronLeft | ChevronRight | ChevronsUp | ChevronsDown
            | ChevronsLeft | ChevronsRight | Slash | ArrowUp | ArrowDown | ArrowLeft
            | ArrowRight | ArrowUpRight | Expand | Collapse | Refresh | Undo | Redo | History
            | Home | SwapHorizontal => IconCategory::Navigation,
            File | FilePlus | Folder | FolderOpen | Save | Trash | SettingsGear | Search
            | ZoomIn | ZoomOut | Lock | Unlock | Eye | EyeOff | Star | StarFilled | Bell | Tag
            | Bookmark | Paperclip | Calendar | Clock | Person => IconCategory::Objects,
            CloseX | Check | CheckDouble | Plus | Minus | EllipsisHorizontal | EllipsisVertical
            | DragHandle | Grid | Rows | Columns | SidebarLeft | SidebarRight | PanelBottom
            | SplitHorizontal | SplitVertical | Maximize | Minimize | Pin | Filter
            | SortAscending | SortDescending | MenuHamburger => IconCategory::UiChrome,
            Play | Pause | Stop | Record | SkipForward | SkipBack | Volume | VolumeMute | Sun
            | Moon | InfoCircle | AlertTriangle | AlertCircle | HelpCircle | Download | Upload
            | Share | Copy | Clipboard | Scissors | PencilEdit | Palette | MusicNote | Disc => {
                IconCategory::MediaMisc
            }
        }
    }
}

/// The raw embedded SVG source for a glyph, exactly as authored in its
/// category module. **An empty string means the glyph is an unauthored
/// placeholder** — the tests and the contact-sheet harness use this to skip
/// (and count) placeholders; [`shared_icon`]/[`owned_icon`] panic on them.
pub fn svg_source(which: OpenIcon) -> &'static str {
    match which.category() {
        IconCategory::TextFormat => text_format::svg(which),
        IconCategory::Navigation => navigation::svg(which),
        IconCategory::Objects => objects::svg(which),
        IconCategory::UiChrome => ui_chrome::svg(which),
        IconCategory::MediaMisc => media_misc::svg(which),
    }
}

thread_local! {
    /// The parse-once glyph cache: `OpenIcon` → shared parsed resource.
    /// `openapp_paint::Icon` is `!Sync` (interior-mutable raster LRU), so
    /// this is a `thread_local!` rather than a `OnceLock` map; the UI is
    /// main-thread-pinned, so this is process-wide in practice.
    static PARSED: RefCell<HashMap<OpenIcon, Rc<openapp_paint::Icon>>> =
        RefCell::new(HashMap::new());
}

/// An owned [`openapp_paint::Icon`] for `which` — a clone of the shared,
/// parse-once resource [`shared_icon`] returns.
///
/// Call it when you need an *owned* `Icon` (the by-value
/// `openapp_widgets::icon(resource)` embed, or the consuming-self
/// [`openapp_paint::Icon::tint`] builder). The clone shares the parsed tree
/// and the raster cache with every other handle to the glyph; restyling it
/// (`.tint`) changes only this value and evicts nothing.
///
/// # Panics
///
/// Panics if the glyph is an unauthored empty-string placeholder or if its
/// embedded SVG fails to parse — a bad embedded glyph is a crate bug, not a
/// runtime condition. The message names the glyph.
pub fn owned_icon(which: OpenIcon) -> openapp_paint::Icon {
    (*shared_icon(which)).clone()
}

/// Parse `which`'s embedded SVG — the one parse per glyph per thread behind
/// [`icon`]. Every bundled glyph is `currentColor`-only, so it is a
/// [`openapp_paint::Icon::template`].
fn parse_glyph(which: OpenIcon) -> openapp_paint::Icon {
    let src = svg_source(which);
    assert!(
        !src.is_empty(),
        "openapp-icons: glyph `{}` is an unauthored placeholder (empty SVG source in its \
         category module)",
        which.name()
    );
    openapp_paint::Icon::template(src)
        // GAPS G14 — carry the glyph's accessible name onto the resource so an
        // icon-only control can name itself for AT (Icon::semantic_name).
        .map(|icon| icon.with_semantic_name(which.accessible_name()))
        .unwrap_or_else(|e| {
            panic!(
                "openapp-icons: embedded SVG for glyph `{}` is invalid ({e}) — this is a bug in the \
                 glyph's category module, fix the source",
                which.name()
            )
        })
}

/// Bridge an [`OpenIcon`] into an owned [`openapp_paint::Icon`], so the widget
/// `.icon(..)` builders (which take `impl Into<openapp_paint::Icon>`) accept a
/// bundled glyph directly — `button("Refresh").icon(OpenIcon::Refresh)`, no
/// `owned_icon(..)` wrapper at the call site. Delegates to [`owned_icon`];
/// identical panic contract (unauthored placeholder / invalid embedded SVG is a
/// crate bug). Legal here (not orphan-blocked): `OpenIcon` is this crate's own
/// type, and `openapp-icons` already depends on `openapp-paint`.
impl From<OpenIcon> for openapp_paint::Icon {
    fn from(which: OpenIcon) -> Self {
        owned_icon(which)
    }
}

/// Look up the shared, parse-once [`openapp_paint::Icon`] for `which`.
///
/// The first call per glyph (per thread) parses the embedded SVG via
/// [`openapp_paint::Icon::template`] and caches the resource; every
/// subsequent call is a map hit returning the same `Rc` — the parser never
/// re-runs, and all callers share one per-glyph raster LRU. See the crate
/// docs for why this returns `Rc<Icon>` and [`owned_icon`] for the
/// owned-value path. (`Icon` itself is `Clone` with shared-handle semantics —
/// clones share the parsed tree and the raster cache — so `(*shared_icon(g)).clone()`
/// is cheap too.)
///
/// # Panics
///
/// Same contract as [`owned_icon`]: panics, naming the glyph, on an
/// unauthored placeholder or invalid embedded SVG (a crate bug).
#[cfg_attr(debug_assertions, inline(never))]
pub fn shared_icon(which: OpenIcon) -> Rc<openapp_paint::Icon> {
    PARSED.with(|cache| {
        cache
            .borrow_mut()
            .entry(which)
            .or_insert_with(|| Rc::new(parse_glyph(which)))
            .clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `owned_icon` hands out a clone of the shared, parse-once resource: a
    /// raster minted through the owned value is resident in the shared one's
    /// cache (a private re-parse would leave it empty), and tinting the owned
    /// clone evicts nothing.
    #[test]
    fn owned_icon_is_a_clone_of_the_shared_resource() {
        let shared = shared_icon(OpenIcon::Search);
        assert_eq!(shared.raster_cache_len_for_test(), 0);
        let owned = owned_icon(OpenIcon::Search);
        let _ = owned
            .rasterize_to_rgba_for_test(16.0, 16.0, 1.0)
            .expect("glyph rasterizes");
        assert_eq!(
            shared.raster_cache_len_for_test(),
            1,
            "owned_icon re-parsed a private copy instead of cloning the shared resource"
        );
        let _tinted = owned_icon(OpenIcon::Search).tint(openapp_paint::Color::rgb(0xFF, 0, 0));
        assert_eq!(
            shared.raster_cache_len_for_test(),
            1,
            "a tint evicted the shared raster"
        );
        assert_eq!(
            owned.semantic_name(),
            shared.semantic_name(),
            "the owned clone keeps the glyph's accessible name"
        );
    }

    /// `ALL` must enumerate every variant exactly once (the exhaustive
    /// `name()` match is the compile-time net for *new* variants; this pins
    /// the count and uniqueness of the runtime list).
    #[test]
    fn all_list_is_unique_and_complete() {
        let mut seen = std::collections::HashSet::new();
        for &g in OpenIcon::ALL {
            assert!(seen.insert(g), "duplicate entry in OpenIcon::ALL: {g:?}");
        }
        assert_eq!(
            OpenIcon::ALL.len(),
            114,
            "glyph count drifted — update ALL and the docs"
        );
    }

    /// Names are kebab-case (lowercase ascii + digits + dashes) and unique —
    /// they become contact-sheet filenames.
    #[test]
    fn names_are_kebab_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for &g in OpenIcon::ALL {
            let n = g.name();
            assert!(
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "glyph name `{n}` is not kebab-case"
            );
            assert!(seen.insert(n), "duplicate glyph name `{n}`");
        }
    }

    /// The category dispatch in `svg_source` must route every variant to the
    /// module that owns it — a mis-routed variant hits the module's
    /// `unreachable!` arm. Calling it for every glyph proves the routing.
    #[test]
    fn svg_source_routes_every_glyph() {
        for &g in OpenIcon::ALL {
            let _ = svg_source(g); // must not panic (placeholders return "")
        }
    }
}
