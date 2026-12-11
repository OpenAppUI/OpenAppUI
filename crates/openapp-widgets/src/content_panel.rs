//! Retained content and status recipes over the existing resource lifecycle.
use crate::bundled_i18n::tr;
use openapp_geo::space::{Committed, Rect};
use openapp_geo::WidgetId;
use openapp_platform_services::ActionHandle;
use openapp_signals::{derived, ReadSignal, ReflexiveEq};
use openapp_widget::{
    ChildSlot, LayoutStyle, Loadable, MaybeSignal, PaintCtx, Renderable, ScopedResource, Sizable,
    TaffyStyleContribution, TaskPhase, Widget, WidgetArena,
};

/// Presentation facts only; fetching, errors and cancellation remain resource-owned.
/// Derived by [`resource_content_status`] and shown by [`content_panel`]'s status strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentStatus {
    /// No work has started.
    Idle,
    /// No usable data yet.
    Loading,
    /// Usable content remains mounted during a refresh.
    Refreshing,
    /// Usable, nonempty content (or unknown counts).
    Ready,
    /// The authoritative source is known empty.
    Empty,
    /// The source is nonempty but its filtered projection is empty.
    FilteredEmpty,
    /// Failed read, optionally with usable prior content.
    Failed {
        /// Validator/backend diagnostic.
        message: String,
        /// Whether the last successful content is usable.
        has_content: bool,
    },
    /// Interrupted/cancelled read, optionally retaining prior content.
    Interrupted {
        /// Whether prior content exists.
        has_content: bool,
    },
    /// Owner has retired; retry is no longer meaningful.
    Retired,
}
impl ReflexiveEq for ContentStatus {}
/// Derive status without treating an empty filtered/paginated page as an empty source.
/// Unknown counts stay unknown; callers supply authoritative totals when available.
pub fn resource_content_status<
    T: Clone + Send + 'static,
    E: Clone + Send + std::fmt::Display + 'static,
>(
    resource: &ScopedResource<T, E>,
    source_count: ReadSignal<Option<usize>>,
    visible_count: ReadSignal<Option<usize>>,
) -> ReadSignal<ContentStatus> {
    let resource = resource.clone();
    derived(move || {
        let has_content = resource.latest_signal().get().is_some();
        match resource.phase_signal().get() {
            TaskPhase::Retired => return ContentStatus::Retired,
            TaskPhase::Interrupted | TaskPhase::Cancelled => {
                return ContentStatus::Interrupted { has_content }
            }
            _ => {}
        }
        match resource.state_signal().get() {
            Loadable::Idle => ContentStatus::Idle,
            Loadable::Loading | Loadable::Reloading(_) => {
                if has_content {
                    ContentStatus::Refreshing
                } else {
                    ContentStatus::Loading
                }
            }
            Loadable::Failed(error) => ContentStatus::Failed {
                message: error.to_string(),
                has_content,
            },
            Loadable::Ready(_) => match (source_count.get(), visible_count.get()) {
                (Some(0), _) => ContentStatus::Empty,
                (Some(n), Some(0)) if n > 0 => ContentStatus::FilteredEmpty,
                _ => ContentStatus::Ready,
            },
        }
    })
}
/// A status strip over retained content, returned by [`content_panel`]. It is
/// a widget: chain its setters and hand it to a parent like any other.
///
/// Each status shows a word from the widget catalog unless the app supplies
/// its own with the matching `*_text` setter; `Idle` and `Ready` show nothing
/// by default. A failed read also shows its diagnostic message under the words.
/// The words and the diagnostic are polite live regions: assistive technology
/// speaks each status change, without moving focus.
///
/// The strip is 72 logical pixels high and grows when its words, a diagnostic
/// and an action need more; the content takes the rest of the panel.
///
/// The panel is a front for the column it composes (the strip above the
/// content): mounting it mounts that column, with the panel's own size
/// declarations. A panel boxed by hand (`Box::new(panel)`) mounts the column
/// as its one child and is a pass-through around it, with no ink of its own.
pub struct ContentPanel {
    /// What the column is composed from; taken when it is composed, once.
    parts: Option<Parts>,
    /// The composed column of a hand-boxed panel.
    body: ChildSlot<crate::Column>,
    /// The panel's `Sizable` declarations, handed to the column with it.
    sizing: LayoutStyle,
}

struct Parts {
    content: Box<dyn Widget>,
    status: ReadSignal<ContentStatus>,
    blocking: MaybeSignal<bool>,
    words: StatusWords,
    retry: Option<ActionHandle>,
    clear_filter: Option<ActionHandle>,
}

/// Per-status overrides; `None` keeps the catalog word.
#[derive(Clone, Default)]
struct StatusWords {
    idle: Option<MaybeSignal<String>>,
    loading: Option<MaybeSignal<String>>,
    refreshing: Option<MaybeSignal<String>>,
    ready: Option<MaybeSignal<String>>,
    empty: Option<MaybeSignal<String>>,
    filtered_empty: Option<MaybeSignal<String>>,
    failed: Option<MaybeSignal<String>>,
    interrupted: Option<MaybeSignal<String>>,
    retired: Option<MaybeSignal<String>>,
}
impl StatusWords {
    fn for_status(&self, status: &ContentStatus) -> MaybeSignal<String> {
        let (word, key) = match status {
            ContentStatus::Idle => (&self.idle, None),
            ContentStatus::Loading => (&self.loading, Some(CatalogWord::Loading)),
            ContentStatus::Refreshing => (&self.refreshing, Some(CatalogWord::Refreshing)),
            ContentStatus::Ready => (&self.ready, None),
            ContentStatus::Empty => (&self.empty, Some(CatalogWord::Empty)),
            ContentStatus::FilteredEmpty => {
                (&self.filtered_empty, Some(CatalogWord::FilteredEmpty))
            }
            ContentStatus::Failed { .. } => (&self.failed, Some(CatalogWord::Failed)),
            ContentStatus::Interrupted { .. } => {
                (&self.interrupted, Some(CatalogWord::Interrupted))
            }
            ContentStatus::Retired => (&self.retired, Some(CatalogWord::Retired)),
        };
        match (word, key) {
            (Some(word), _) => word.clone(),
            (None, Some(key)) => derived(move || key.word()).into(),
            (None, None) => MaybeSignal::from(String::new()),
        }
    }
}
/// The catalog word each status shows when the app supplies none.
#[derive(Clone, Copy)]
enum CatalogWord {
    Loading,
    Refreshing,
    Empty,
    FilteredEmpty,
    Failed,
    Interrupted,
    Retired,
}
impl CatalogWord {
    fn word(self) -> String {
        match self {
            CatalogWord::Loading => tr!("content-status-loading"),
            CatalogWord::Refreshing => tr!("content-status-refreshing"),
            CatalogWord::Empty => tr!("content-status-empty"),
            CatalogWord::FilteredEmpty => tr!("content-status-filtered-empty"),
            CatalogWord::Failed => tr!("content-status-failed"),
            CatalogWord::Interrupted => tr!("content-status-interrupted"),
            CatalogWord::Retired => tr!("content-status-retired"),
        }
        .into_owned()
    }
}

/// Keep `content` mounted across every status transition. Only the status strip
/// is reconciled. The strip never steals focus or overlays input.
///
/// ```ignore
/// content_panel(record_list, status)
///     .empty_text("No records yet")
///     .retry(retry_action)
///     .clear_filter(clear_filter_action)
/// ```
pub fn content_panel(
    content: impl Widget + 'static,
    status: ReadSignal<ContentStatus>,
) -> ContentPanel {
    ContentPanel {
        parts: Some(Parts {
            content: content.into_boxed_widget(),
            status,
            blocking: MaybeSignal::from(false),
            words: StatusWords::default(),
            retry: None,
            clear_filter: None,
        }),
        body: ChildSlot::default(),
        sizing: LayoutStyle::default(),
    }
}
impl ContentPanel {
    /// Apply a setter to the parts. A panel is configured before it mounts;
    /// one that already composed its column has nothing left to configure.
    fn with(mut self, set: impl FnOnce(&mut Parts)) -> Self {
        if let Some(parts) = self.parts.as_mut() {
            set(parts);
        }
        self
    }

    /// Disable the content subtree while `blocking` holds, through the existing
    /// disabled cascade (focus and IME semantics included). Not blocking by default.
    pub fn blocking(self, blocking: impl Into<MaybeSignal<bool>>) -> Self {
        let blocking = blocking.into();
        self.with(|parts| parts.blocking = blocking)
    }
    /// Offer `action` for failed and interrupted reads. It is drawn by
    /// `action_button`, so its title, enabled state and activation come from
    /// the action registry. An action whose button disappears after activation
    /// owns any focus fallback.
    pub fn retry(self, action: ActionHandle) -> Self {
        self.with(|parts| parts.retry = Some(action))
    }
    /// Offer `action` when the filtered projection is empty but the source is
    /// not, drawn like [`Self::retry`].
    pub fn clear_filter(self, action: ActionHandle) -> Self {
        self.with(|parts| parts.clear_filter = Some(action))
    }
    /// Words shown before any work starts. Nothing by default.
    pub fn idle_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.idle = Some(words))
    }
    /// Words shown while no usable data has arrived yet.
    pub fn loading_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.loading = Some(words))
    }
    /// Words shown while usable content refreshes.
    pub fn refreshing_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.refreshing = Some(words))
    }
    /// Words shown over usable content. Nothing by default.
    pub fn ready_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.ready = Some(words))
    }
    /// Words shown when the source is known empty.
    pub fn empty_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.empty = Some(words))
    }
    /// Words shown when the source has items but the filter shows none.
    pub fn filtered_empty_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.filtered_empty = Some(words))
    }
    /// Words shown when a read failed; the failure's diagnostic message is
    /// shown under them.
    pub fn failed_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.failed = Some(words))
    }
    /// Words shown when a read was interrupted or cancelled.
    pub fn interrupted_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.interrupted = Some(words))
    }
    /// Words shown once the owner has retired.
    pub fn retired_text(self, words: impl Into<MaybeSignal<String>>) -> Self {
        let words = words.into();
        self.with(|parts| parts.words.retired = Some(words))
    }
}

/// The height the status strip keeps when its content needs no more.
const STRIP_MIN_HEIGHT: f32 = 72.0;

impl Parts {
    /// Compose the strip and the retained content.
    fn compose(self, sizing: LayoutStyle) -> crate::Column {
        let strip = openapp_widget::dynamic(
            self.status,
            (self.words, self.retry, self.clear_filter),
            |status, (words, retry, clear)| {
                // Polite live regions: a status change is spoken as well as shown.
                let polite = openapp_a11y::AxLiveRegion::Polite;
                let mut column = crate::column()
                    .child(crate::text(words.for_status(status)).live_region(polite));
                if let ContentStatus::Failed { message, .. } = status {
                    if !message.is_empty() {
                        column = column.child(crate::text(message.clone()).live_region(polite));
                    }
                }
                let action = match status {
                    ContentStatus::Failed { .. } | ContentStatus::Interrupted { .. } => {
                        retry.as_ref()
                    }
                    ContentStatus::FilteredEmpty => clear.as_ref(),
                    _ => None,
                };
                match action {
                    Some(action) => column.child(crate::action_button(action.clone())),
                    None => column,
                }
            },
        );
        // The strip reserves `STRIP_MIN_HEIGHT` so the content does not move for
        // the common statuses, and is as tall as its words, a failure's
        // diagnostic and an action when they need more (a long message, a large
        // text scale). `hug` keeps it from sharing the panel's free height with
        // the content; `flex_shrink(0)` keeps tall content from squeezing it back
        // under what it shows.
        //
        // `min_height(0)`: a column child's automatic minimum is its content
        // height, so scrollable content (a table, a list) would otherwise grow to
        // all its rows and never scroll inside the panel.
        let mut column = crate::column()
            .child(
                crate::container()
                    .hug()
                    .flex_shrink(0.0)
                    .min_height(STRIP_MIN_HEIGHT)
                    .body(strip),
            )
            .child(
                crate::container()
                    .fill()
                    .min_height(0.0)
                    .disabled(self.blocking)
                    .body(self.content),
            );
        *column.sizing_mut() = sizing;
        column
    }
}

impl Sizable for ContentPanel {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

/// A hand-boxed panel has no ink of its own: the runtime paints its column.
impl Renderable for ContentPanel {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}

impl Widget for ContentPanel {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContentPanel"
    }

    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.body.id());
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.body.id()))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // The pass-through every hand-boxed front is: it takes its
        // column's flex-item style and the column fills it.
        Some(crate::chart::front_pass_through())
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(parts) = self.parts.take() {
            self.body = ChildSlot::deferred(parts.compose(LayoutStyle::default()));
        }
        self.body.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.body.forget(id);
    }

    // A front: every arena insert mounts the column it hands over (the
    // provided `into_boxed_widget` boxes what `handed_over` returns).
    fn handed_over(self: Box<Self>) -> Box<dyn Widget> {
        let panel = *self;
        match panel.parts {
            Some(parts) => Box::new(parts.compose(panel.sizing)),
            None => Box::new(panel),
        }
    }
}
