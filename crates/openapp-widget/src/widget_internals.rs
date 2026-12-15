//! **The framework probes, off the widget author's contract.**
//!
//! [`crate::Widget`] is what a custom widget supplies: layout, paint, events,
//! children, focus, text input, accessibility, find participation and its own
//! identity (the reviewed list is `tests/misc_13/widget_contract_items.txt`).
//! The fourteen methods here exist only so the runtime and the framework's own
//! widgets can reach one another: the menu-bar tracking session, the theme
//! scope's cascade bracket, the popup overlay pass, the cross-fade's child
//! opacity, the reactive rebuild drain, the find-bar presenter and the
//! context-menu binding the editor hosts share. The one-box erasure
//! `into_boxed_widget` is widget contract (API W2, owner ruling 2026-10-24):
//! a provided [`crate::Widget`] method an app reaches with the prelude alone.
//!
//! Workspace plumbing, not app API (API W2): the `openapp` umbrella neither
//! re-exports this trait nor puts it in its prelude (sealed stops
//! implementing, not calling). A framework crate that reads a probe imports
//! `openapp_widget::WidgetInternals` directly; the A20b census arm
//! (`xtask::audit_api_shape::contract_census`) keeps it umbrella-unreachable.
//!
//! [`WidgetInternals`] is SEALED (its supertrait is private) and implemented
//! once, by the blanket impl below, for every [`crate::Widget`] and for
//! `dyn Widget`. Its bodies are the old defaults unless the node's concrete
//! type registered a [`WidgetProbes`] answer through the workspace seam
//! (`openapp_widget::__private`): a framework widget implements
//! `WidgetProbes` with the bodies it used to write on `Widget` and calls
//! `__private::register_widget_probes::<Self>()` from its `mount` (and, where
//! a probe is read before mount, from its constructor). A type registers once
//! per thread; the lookup is by `TypeId`, so a generic widget (`Popup<W>`,
//! `CrossFade<K>`, `TextField<M>`) registers each instantiation it builds.
//!
//! A `Box<dyn Widget>` is transparent: every probe reaches the boxed widget.
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_style::ScopedTheme;

use crate::find_bar_overlay::{FindBarOverlayMut, FindBarOverlayRef};
use crate::popup::PopupAnchor;
use crate::reactive::Rebuildable;
use crate::{PopupRegion, Widget};

mod sealed {
    use std::any::Any;

    /// The private supertrait of [`super::WidgetInternals`]: the `Any` view the
    /// probe lookup reads, for a sized widget and for `dyn Widget` alike.
    pub trait Sealed {
        fn probe_any(&self) -> &dyn Any;
        fn probe_any_mut(&mut self) -> &mut dyn Any;
    }
    impl<T: crate::Widget> Sealed for T {
        fn probe_any(&self) -> &dyn Any {
            self
        }
        fn probe_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }
    impl Sealed for dyn crate::Widget {
        fn probe_any(&self) -> &dyn Any {
            self
        }
        fn probe_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }
}

/// The framework probes every widget answers (sealed; see the module docs).
///
/// Implemented for every [`Widget`] and for `dyn Widget`; nothing else
/// implements it, and a widget never does. Bring it into scope to read a
/// probe off `arena.get(id)`, a boxed widget or a generic `W: Widget`.
pub trait WidgetInternals: sealed::Sealed {
    /// Read-only context-menu capability inversion. The widgets crate owns the
    /// concrete shared binding (its request/default vocabulary is above this
    /// substrate); attachment carriers reuse it without inspecting widget types.
    /// `None` means this node has no native menu producer. Forwarded through
    /// `Box<dyn Widget>` so configuring a boxed editor retains its real defaults.
    fn context_menu_binding(&self) -> Option<&dyn Any>;

    /// **Menu-bar tracking-session membership (GAPS G64).** `true` for a
    /// top-level command-menu trigger (the widgets crate's `MenuButton` and a
    /// menu-bar entry with a submenu). While one trigger's menu is open, a
    /// press on a sibling trigger switches the open menu in the same click
    /// and a hover onto one slides the open menu to it; a press anywhere else
    /// is still eaten. Read as a cheap predicate on every popup-open pointer
    /// event (no signal subscription). Forwarded through `Box<dyn Widget>`.
    fn is_menu_bar_trigger(&self) -> bool;

    /// **Menu-bar tracking-session enrolment scope (GAPS G95).** `true` for a
    /// container that declares its whole subtree one menu-bar tracking session
    /// (`menu_bar_group(..)`, the menu bar). The runtime walks a candidate
    /// trigger's `parent_of` chain for the nearest such ancestor; its id is
    /// the trigger's group id. Forwarded through `Box<dyn Widget>`.
    fn is_menu_bar_group(&self) -> bool;

    /// **Menu-bar tracking-session participant capability (GAPS G95).** `true`
    /// for a widget that opens an overlay popup on a primary press (the popup
    /// triggers). A capability, not enrolment: a trigger takes part in a
    /// session only inside an [`Self::is_menu_bar_group`] scope (a
    /// [`Self::is_menu_bar_trigger`] is an unconditional member). Forwarded
    /// through `Box<dyn Widget>`.
    fn opens_popup_on_press(&self) -> bool;

    /// The cached [`ScopedTheme`] this widget re-roots both cascade channels
    /// on for its subtree, or `None` (nearly every widget; the sole production
    /// answer is the widgets crate's `ThemeScope`). A `Some(_)` makes the paint
    /// walk install the dual-channel bracket at this node.
    ///
    /// A PURE PEEK: it runs on every node of the paint walk under the
    /// per-widget `FieldTag::PaintOnly` guard, so an answer must not read
    /// signals; the scope's own effect writes the cache. Forwarded through
    /// `Box<dyn Widget>`.
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>>;

    /// A TRACKED read of the scope's layout-rev signal: the reconcile-side
    /// subscription [`Self::theme_scope`] deliberately does not perform.
    /// The reconcile calls
    /// it only for a covered scope node, under a per-scope
    /// `FieldTag::LayoutAffecting` guard; the value is also its per-pass change
    /// discriminant. Default `0`. Forwarded through `Box<dyn Widget>`.
    fn theme_scope_layout_rev(&self) -> u64;

    /// Tracked colour revision of an existing theme scope. The paint/style
    /// walk reads it even for a zero-sized declaring node; layout uses the
    /// separate layout revision, so a colour-only change never forces
    /// measurement. Default `0`. Forwarded through `Box<dyn Widget>`.
    fn theme_scope_paint_rev(&self) -> u64;

    /// **Popup-overlay paint anchor read.** `Popup<W>`
    /// answers its anchor signal's current value; the overlay-paint pass reads
    /// it on each `popup_stack` entry to resolve the paint rect against the
    /// viewport. Read on the concrete arena node only.
    fn popup_anchor_for_overlay_paint(&self) -> Option<PopupAnchor>;

    /// Owner-bound local popup attachment, resolved by the runtime. Read on
    /// the concrete arena node only.
    fn popup_anchor_region_for_overlay(&self) -> Option<PopupRegion>;

    /// **Popup-overlay paint anchor-target read.** `Popup<W>`
    /// answers its anchor target so directional anchors position the popup
    /// relative to the trigger's bounds; `None` falls back to the viewport
    /// origin. Read on the concrete arena node only.
    fn popup_anchor_target_for_overlay_paint(&self) -> Option<WidgetId>;

    /// A CrossFade's per-child group opacity: the runtime composites `child`'s
    /// subtree at this alpha (clamped to `[0.0, 1.0]`) while a cross-fade
    /// runs; `None` (every other widget) keeps the opaque recursion. Read on
    /// the concrete arena node only.
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32>;

    /// `Some(self)` iff this widget is a reactive node
    /// (implements [`Rebuildable`]). The Step-5 rebuild drain and the
    /// insert-time trigger install find reactive nodes through it, without a
    /// global registry. Read on the concrete arena node only.
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable>;

    /// The mounted find-bar presenter, as the opaque
    /// [`FindBarOverlayRef`] minted through `__private`. The runtime drives the
    /// find bar from its mounted-popup body without naming the widgets crate's
    /// `FindBar`. Read on the concrete arena node only.
    fn as_find_bar_overlay(&self) -> Option<FindBarOverlayRef<'_>>;

    /// The `&mut` counterpart of [`Self::as_find_bar_overlay`]: the runtime's
    /// resolving find-bar operations reach the mounted body through it.
    fn as_find_bar_overlay_mut(&mut self) -> Option<FindBarOverlayMut<'_>>;
}

/// A framework widget's answers to the probes (the workspace seam behind
/// [`WidgetInternals`]; reached as `openapp_widget::__private::WidgetProbes`).
///
/// Every method defaults to the answer a plain widget gives. A framework
/// widget implements the ones it answers and registers the type with
/// [`register_widget_probes`] from its `mount` (and from its constructor when
/// a probe is read before mount). Workspace-only plumbing, outside semver: the
/// umbrella does not re-export it, and it is hidden from the documented
/// surface so the framework widgets' impls of it render nowhere.
#[doc(hidden)]
pub trait WidgetProbes: 'static {
    /// See [`WidgetInternals::context_menu_binding`].
    fn context_menu_binding(&self) -> Option<&dyn Any> {
        None
    }
    /// See [`WidgetInternals::is_menu_bar_trigger`].
    fn is_menu_bar_trigger(&self) -> bool {
        false
    }
    /// See [`WidgetInternals::is_menu_bar_group`].
    fn is_menu_bar_group(&self) -> bool {
        false
    }
    /// See [`WidgetInternals::opens_popup_on_press`].
    fn opens_popup_on_press(&self) -> bool {
        false
    }
    /// See [`WidgetInternals::theme_scope`].
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>> {
        None
    }
    /// See [`WidgetInternals::theme_scope_layout_rev`].
    fn theme_scope_layout_rev(&self) -> u64 {
        0
    }
    /// See [`WidgetInternals::theme_scope_paint_rev`].
    fn theme_scope_paint_rev(&self) -> u64 {
        0
    }
    /// See [`WidgetInternals::popup_anchor_for_overlay_paint`].
    fn popup_anchor_for_overlay_paint(&self) -> Option<PopupAnchor> {
        None
    }
    /// See [`WidgetInternals::popup_anchor_region_for_overlay`].
    fn popup_anchor_region_for_overlay(&self) -> Option<PopupRegion> {
        None
    }
    /// See [`WidgetInternals::popup_anchor_target_for_overlay_paint`].
    fn popup_anchor_target_for_overlay_paint(&self) -> Option<WidgetId> {
        None
    }
    /// See [`WidgetInternals::child_group_opacity`].
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32> {
        let _ = child;
        None
    }
    /// See [`WidgetInternals::as_rebuildable`].
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        None
    }
    /// See [`WidgetInternals::as_find_bar_overlay`].
    fn as_find_bar_overlay(&self) -> Option<FindBarOverlayRef<'_>> {
        None
    }
    /// See [`WidgetInternals::as_find_bar_overlay_mut`].
    fn as_find_bar_overlay_mut(&mut self) -> Option<FindBarOverlayMut<'_>> {
        None
    }
}

// A `Box<dyn Widget>` is transparent: every probe reaches the boxed widget
// (the arena's detached rebuild and the find-bar factory read probes off a
// `Box`; a default here would make a boxed reactive node unrebuildable).
impl WidgetProbes for Box<dyn Widget> {
    fn context_menu_binding(&self) -> Option<&dyn Any> {
        WidgetInternals::context_menu_binding(&**self)
    }
    fn is_menu_bar_trigger(&self) -> bool {
        WidgetInternals::is_menu_bar_trigger(&**self)
    }
    fn is_menu_bar_group(&self) -> bool {
        WidgetInternals::is_menu_bar_group(&**self)
    }
    fn opens_popup_on_press(&self) -> bool {
        WidgetInternals::opens_popup_on_press(&**self)
    }
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>> {
        WidgetInternals::theme_scope(&**self)
    }
    fn theme_scope_layout_rev(&self) -> u64 {
        WidgetInternals::theme_scope_layout_rev(&**self)
    }
    fn theme_scope_paint_rev(&self) -> u64 {
        WidgetInternals::theme_scope_paint_rev(&**self)
    }
    fn popup_anchor_for_overlay_paint(&self) -> Option<PopupAnchor> {
        WidgetInternals::popup_anchor_for_overlay_paint(&**self)
    }
    fn popup_anchor_region_for_overlay(&self) -> Option<PopupRegion> {
        WidgetInternals::popup_anchor_region_for_overlay(&**self)
    }
    fn popup_anchor_target_for_overlay_paint(&self) -> Option<WidgetId> {
        WidgetInternals::popup_anchor_target_for_overlay_paint(&**self)
    }
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32> {
        WidgetInternals::child_group_opacity(&**self, child)
    }
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        WidgetInternals::as_rebuildable(&**self)
    }
    fn as_find_bar_overlay(&self) -> Option<FindBarOverlayRef<'_>> {
        WidgetInternals::as_find_bar_overlay(&**self)
    }
    fn as_find_bar_overlay_mut(&mut self) -> Option<FindBarOverlayMut<'_>> {
        WidgetInternals::as_find_bar_overlay_mut(&mut **self)
    }
}

type Cast = fn(&dyn Any) -> Option<&dyn WidgetProbes>;
type CastMut = fn(&mut dyn Any) -> Option<&mut dyn WidgetProbes>;

fn cast<T: WidgetProbes>(widget: &dyn Any) -> Option<&dyn WidgetProbes> {
    widget.downcast_ref::<T>().map(|w| w as &dyn WidgetProbes)
}
fn cast_mut<T: WidgetProbes>(widget: &mut dyn Any) -> Option<&mut dyn WidgetProbes> {
    widget
        .downcast_mut::<T>()
        .map(|w| w as &mut dyn WidgetProbes)
}

/// `TypeId` already hashes to a well-mixed integer; fold it, do not re-hash.
#[derive(Default)]
struct TypeIdHasher(u64);
impl Hasher for TypeIdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 ^= n;
    }
    fn write_u128(&mut self, n: u128) {
        self.0 ^= (n as u64) ^ ((n >> 64) as u64);
    }
}

thread_local! {
    static PROBES: RefCell<HashMap<TypeId, (Cast, CastMut), BuildHasherDefault<TypeIdHasher>>> = RefCell::new(HashMap::default());
}

/// Register `T`'s [`WidgetProbes`] answers for this thread. Idempotent; call
/// it from the widget's `mount`, and from its constructor when a probe is
/// read before mount (the context-menu hosts).
pub fn register_widget_probes<T: WidgetProbes + Widget>() {
    register(TypeId::of::<T>(), cast::<T>, cast_mut::<T>);
}

/// The registration under [`register_widget_probes`], outside its generic body
/// (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn register(id: TypeId, cast: Cast, cast_mut: CastMut) {
    PROBES.with(|probes| {
        probes.borrow_mut().entry(id).or_insert((cast, cast_mut));
    });
}

#[cfg_attr(debug_assertions, inline(never))]
fn registered(id: TypeId) -> Option<(Cast, CastMut)> {
    PROBES.with(|probes| probes.borrow().get(&id).copied())
}

/// The registered answers for `widget`'s concrete type, if any.
fn probes(widget: &dyn Any) -> Option<&dyn WidgetProbes> {
    if let Some(boxed) = widget.downcast_ref::<Box<dyn Widget>>() {
        return Some(boxed as &dyn WidgetProbes);
    }
    let (cast, _) = registered(widget.type_id())?;
    cast(widget)
}

fn probes_mut(widget: &mut dyn Any) -> Option<&mut dyn WidgetProbes> {
    if widget.is::<Box<dyn Widget>>() {
        return widget
            .downcast_mut::<Box<dyn Widget>>()
            .map(|boxed| boxed as &mut dyn WidgetProbes);
    }
    let (_, cast_mut) = registered((*widget).type_id())?;
    cast_mut(widget)
}

impl<T: Widget + sealed::Sealed + ?Sized> WidgetInternals for T {
    fn context_menu_binding(&self) -> Option<&dyn Any> {
        probes(self.probe_any()).and_then(|p| p.context_menu_binding())
    }
    fn is_menu_bar_trigger(&self) -> bool {
        probes(self.probe_any()).is_some_and(|p| p.is_menu_bar_trigger())
    }
    fn is_menu_bar_group(&self) -> bool {
        probes(self.probe_any()).is_some_and(|p| p.is_menu_bar_group())
    }
    fn opens_popup_on_press(&self) -> bool {
        probes(self.probe_any()).is_some_and(|p| p.opens_popup_on_press())
    }
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>> {
        probes(self.probe_any()).and_then(|p| p.theme_scope())
    }
    fn theme_scope_layout_rev(&self) -> u64 {
        probes(self.probe_any()).map_or(0, |p| p.theme_scope_layout_rev())
    }
    fn theme_scope_paint_rev(&self) -> u64 {
        probes(self.probe_any()).map_or(0, |p| p.theme_scope_paint_rev())
    }
    fn popup_anchor_for_overlay_paint(&self) -> Option<PopupAnchor> {
        probes(self.probe_any()).and_then(|p| p.popup_anchor_for_overlay_paint())
    }
    fn popup_anchor_region_for_overlay(&self) -> Option<PopupRegion> {
        probes(self.probe_any()).and_then(|p| p.popup_anchor_region_for_overlay())
    }
    fn popup_anchor_target_for_overlay_paint(&self) -> Option<WidgetId> {
        probes(self.probe_any()).and_then(|p| p.popup_anchor_target_for_overlay_paint())
    }
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32> {
        probes(self.probe_any()).and_then(|p| p.child_group_opacity(child))
    }
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        probes(self.probe_any()).and_then(|p| p.as_rebuildable())
    }
    fn as_find_bar_overlay(&self) -> Option<FindBarOverlayRef<'_>> {
        probes(self.probe_any()).and_then(|p| p.as_find_bar_overlay())
    }
    fn as_find_bar_overlay_mut(&mut self) -> Option<FindBarOverlayMut<'_>> {
        probes_mut(self.probe_any_mut()).and_then(|p| p.as_find_bar_overlay_mut())
    }
}
