//! **`Accessible` — the one accessibility builder**.
//!
//! A widget's accessibility DECLARATION, the part a builder sets before the
//! widget is mounted, is one small value, [`AxDecl`], carried by the widget
//! the way `StyleSlots` carries its style. Mount reads it ONCE at insert into
//! the arena's capability record. After that the arena owns the node's AX
//! attributes: the opt-out, the declared name and role, and the label /
//! description / error relations (`WidgetArena::set_accessibility_labelled_by`
//! and siblings). Nothing about them is stored per widget type any more.
//!
//! The builders are written once, here, as default methods: a widget
//! implements [`Accessible::ax_decl_mut`] (one line) and answers
//! [`crate::Widget::ax_decl`] (one line, `self.ax`). They replaced a field, an
//! `accessibility_hidden` builder and an `accessibility_suppressed` override
//! hand-copied into forty widgets, and a name field, an
//! `accessibility_label(impl Into<String>)` builder and a legacy
//! `accessibility(role, name)` spelling hand-copied into ~55.
//!
//! The declared name and role are FOLDED into the published node in one place
//! (`runtime::node_accessibility`, the read every publish path shares):
//! "explicit wins" — a declared role replaces the widget's own, a declared
//! name replaces whatever the widget names itself from (its label, its
//! content, its icon). The name is read with `get()` in the node's tracked
//! scope, so a live name (a translation, an app signal) republishes that node
//! in the frame it changes.

/// A widget's accessibility declaration: what its builder says about the
/// accessibility tree before the widget is mounted. The arena reads it ONCE
/// at insert (see [`crate::Widget::ax_decl`]); after that the arena owns the
/// node's opt-out, its declared name and role, and its label edge
/// ([`crate::WidgetArena::is_ax_suppressed`],
/// [`crate::WidgetArena::declared_ax_name`],
/// [`crate::WidgetArena::declared_ax_role`],
/// [`crate::WidgetArena::resolved_labelled_by`]).
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct AxDecl {
    /// Opted out of the accessibility tree ([`Accessible::accessibility_hidden`]).
    pub hidden: bool,
    /// The input must be completed (a declaration, not validation enforcement).
    pub required: bool,
    /// A DEFAULT label edge the widget declares for itself: a composite named
    /// by its own content child (a `SelectableRow` is labelled by its
    /// content). It goes into the arena's labelled_by sidecar at insert, and
    /// an explicit association written later (`labeled(..)`, `FormDialog`)
    /// replaces it.
    pub labelled_by: Option<openapp_geo::WidgetId>,
    /// The declared role ([`Accessible::accessibility_role`]): replaces the
    /// role the widget publishes.
    pub role: Option<openapp_a11y::AxRole>,
    /// The declared accessible name ([`Accessible::accessibility_label`]):
    /// replaces the name the widget publishes, read live.
    pub name: Option<crate::MaybeSignal<String>>,
    /// The app's id slot ([`Accessible::publish_id`]): the arena writes the
    /// widget's id into it at insert and `None` at removal. Crate-private:
    /// the slot is writable, and [`Accessible::publish_id`] is its only door.
    pub(crate) publish_id: Option<openapp_signals::Signal<Option<openapp_geo::WidgetId>>>,
}

impl std::fmt::Debug for AxDecl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AxDecl")
            .field("hidden", &self.hidden)
            .field("required", &self.required)
            .field("labelled_by", &self.labelled_by)
            .field("role", &self.role)
            .field("name", &self.name)
            .field(
                "publish_id",
                &self.publish_id.as_ref().map(|slot| slot.peek()),
            )
            .finish()
    }
}

impl AxDecl {
    /// Opt the widget out of (or back into) the accessibility tree.
    #[must_use]
    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
    /// Declare whether the input must be completed.
    #[must_use]
    pub fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    /// Set the default label edge.
    #[must_use]
    pub fn with_labelled_by(
        mut self,
        labelled_by: impl Into<Option<openapp_geo::WidgetId>>,
    ) -> Self {
        self.labelled_by = labelled_by.into();
        self
    }
    /// Set the declared role.
    #[must_use]
    pub fn with_role(mut self, role: impl Into<Option<openapp_a11y::AxRole>>) -> Self {
        self.role = role.into();
        self
    }
    /// Set the declared accessible name, read live.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<crate::MaybeSignal<String>>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The widget OPTED IN to the accessibility tree with a declared role or
    /// name. An opt-in widget (one that publishes no node by default — a
    /// `Text`, a container) publishes when this is `true`.
    #[must_use]
    pub fn opted_in(&self) -> bool {
        self.role.is_some() || self.name.is_some()
    }

    /// A WRAPPER hands its declaration to the widget that publishes for it:
    /// a wrapper whose node is its inner widget's (a
    /// `FontPicker` around its `Combobox`, an `InlineFilePicker` around its
    /// `Tree`) publishes nothing once mounted, so what its builder declared —
    /// hidden, a name, a role — is written onto the inner widget's declaration
    /// before the inner widget is inserted. The inner widget's own label edge
    /// stays its own.
    pub fn declare_onto(&self, inner: &mut AxDecl) {
        inner.hidden |= self.hidden;
        inner.required |= self.required;
        if self.role.is_some() {
            inner.role = self.role;
        }
        if self.name.is_some() {
            inner.name.clone_from(&self.name);
        }
        if self.publish_id.is_some() {
            inner.publish_id.clone_from(&self.publish_id);
        }
    }
}

/// The shared accessibility builders: [`Accessible::accessibility_hidden`],
/// [`Accessible::accessibility_label`] and [`Accessible::accessibility_role`],
/// written ONCE for every widget. A widget implements the one-line
/// [`Accessible::ax_decl_mut`] accessor over its [`AxDecl`] field and answers
/// [`crate::Widget::ax_decl`].
///
/// ```ignore
/// use openapp_widget::Accessible;
/// // A decorative flourish, silent to assistive technology:
/// let flourish = openapp_widgets::icon(glyph).accessibility_hidden();
/// // An icon-only button, named in the window's language:
/// let next = openapp_widgets::button("›").accessibility_label(derived(|| tr!("next-page").into_owned()));
/// // A paragraph announced as a heading:
/// let title = openapp_widgets::text("Settings").accessibility_role(AxRole::Heading);
/// ```
///
/// User-implementable: required `ax_decl_mut`; every other item has a default.
pub trait Accessible {
    /// This widget's declaration, for the shared builder to write.
    fn ax_decl_mut(&mut self) -> &mut AxDecl;

    /// **Opt this widget OUT of the accessibility tree.** The web's
    /// `aria-hidden="true"` / `role="presentation"`.
    ///
    /// Accessibility is opt-OUT: every widget is perceivable unless it says
    /// otherwise. A purely decorative or redundantly announced widget (a
    /// spacer, a background flourish, a duplicate of an adjacent labelled
    /// control) suppresses itself with this one call.
    ///
    /// SUPPRESSION DOES NOT CASCADE TO ARENA CHILDREN. An arena-resident
    /// child is its own widget with its own publish decision: a suppressed
    /// container still lets its children publish (they parent under the
    /// container's surviving parent). A container is a layout concern, not a
    /// semantic ancestor, and hiding the group box must not silence the
    /// operable controls inside it (the WCAG defect a blanket cascade would
    /// introduce). To hide a subtree, suppress each child or omit it.
    ///
    /// One case is not a cascade: a composite that is a single control to its
    /// user and publishes through its parts instead of a node of its own (a
    /// split button's primary and caret halves). There the call hides the
    /// control itself, so every part leaves the tree. Such a type says so on
    /// its `Accessible` impl.
    #[must_use]
    fn accessibility_hidden(mut self) -> Self
    where
        Self: Sized,
    {
        self.ax_decl_mut().hidden = true;
        self
    }

    /// **Name this widget for assistive technology**. The
    /// web's `aria-label`.
    ///
    /// The declared name WINS over the name the widget would publish from its
    /// own label, content or icon — the call site knows that a chevron glyph
    /// means "Next page". It is a live string: pass a signal (a translation,
    /// `derived(|| tr!(..).into_owned())`, an app value) and the published
    /// name follows it in the frame it changes; a plain `&str` / `String` is a
    /// constant. Declaring a name also opts a widget that publishes nothing by
    /// default (a plain container) into the tree ([`AxDecl::opted_in`]).
    #[must_use]
    fn accessibility_label(mut self, name: impl Into<crate::MaybeSignal<String>>) -> Self
    where
        Self: Sized,
    {
        self.ax_decl_mut().name = Some(name.into());
        self
    }

    /// **Give this widget a role for assistive technology**.
    /// The web's `role="…"`.
    ///
    /// Every widget publishes its natural role; declare one only when it is
    /// not what the widget IS to the reader — a paragraph that is a heading, a
    /// container that is a navigation region or a toolbar. The declared role
    /// replaces the widget's own. A role adds no actions: an assistive
    /// technology offers only the actions the widget itself binds. Declaring a role also opts a widget that publishes
    /// nothing by default into the tree ([`AxDecl::opted_in`]).
    #[must_use]
    fn accessibility_role(mut self, role: openapp_a11y::AxRole) -> Self
    where
        Self: Sized,
    {
        self.ax_decl_mut().role = Some(role);
        self
    }

    /// **Publish this widget's id into `slot`** — the id an app hands to a
    /// [`crate::FocusRequester`] (or any door that names a widget by id).
    ///
    /// When the widget is mounted the slot reads `Some(id)`; when it is
    /// removed, `None`. A wrapper whose node is its inner widget's (a picker
    /// around its field) publishes the inner widget's id. One slot names one
    /// mounted widget: a slot shared by two widgets names the one mounted
    /// last.
    ///
    /// ```ignore
    /// let save_id = Signal::new(None);
    /// let save = button("Save").publish_id(&save_id);
    /// // later, from app code:
    /// if let Some(id) = save_id.get() { focus.request(id); }
    /// ```
    #[must_use]
    fn publish_id(mut self, slot: &openapp_signals::Signal<Option<openapp_geo::WidgetId>>) -> Self
    where
        Self: Sized,
    {
        self.ax_decl_mut().publish_id = Some(slot.clone());
        self
    }
}
