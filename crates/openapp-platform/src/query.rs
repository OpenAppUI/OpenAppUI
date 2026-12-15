//! Test queries share the receiving widget runtime's lifecycle and structural walk.
use crate::{App, AxHit, WindowId};
use openapp_geo::WidgetId;
use std::any::TypeId;

/// The fact selected by a widget-tree query.
#[derive(Clone, Copy, Debug)]
pub enum By<'a> {
    /// Exact concrete widget type.
    Type(TypeId),
    /// Exact qualified declaration, or an unqualified Rust family basename.
    TypeName(&'a str),
    /// Actual announced accessibility name.
    AxLabel(&'a str),
    /// Actual published accessibility role.
    AxRole(openapp_a11y::AxRole),
}
/// Lifecycle scope, independent of bounds or accessibility publication.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Only the canonical shown lifecycle state.
    #[default]
    Shown,
    /// Every resident node, including hidden and queued teardown nodes.
    Mounted,
}
/// One selector, an explicit lifecycle scope, and an optional structural subtree.
#[derive(Clone, Copy, Debug)]
pub struct Query<'a> {
    /// Fact to match.
    pub by: By<'a>,
    /// Shown by default; mounted inspection must state its reason at the caller.
    pub scope: Scope,
    /// Restrict to this receiving-runtime subtree when supplied.
    pub root: Option<WidgetId>,
    /// Optional exact announced name alongside a role selector.
    pub name: Option<&'a str>,
}
impl<'a> Query<'a> {
    fn new(by: By<'a>) -> Self {
        Self {
            by,
            scope: Scope::Shown,
            root: None,
            name: None,
        }
    }
    /// Select an exact concrete type.
    pub fn of<T: 'static>() -> Self {
        Self::new(By::Type(TypeId::of::<T>()))
    }
    /// Select an exact qualified declaration or an unqualified family basename.
    /// Generic arguments are omitted only for an unqualified family selector.
    pub fn type_name(name: &'a str) -> Self {
        Self::new(By::TypeName(name))
    }
    /// Select actual announced accessibility metadata.
    pub fn label(name: &'a str) -> Self {
        Self::new(By::AxLabel(name))
    }
    /// Select an actual published accessibility role, optionally by name too.
    pub fn role(role: openapp_a11y::AxRole, name: Option<&'a str>) -> Self {
        Self {
            name,
            ..Self::new(By::AxRole(role))
        }
    }
    /// Inspect resident nodes explicitly, including pending teardown.
    pub fn mounted(mut self) -> Self {
        self.scope = Scope::Mounted;
        self
    }
    /// Restrict the structural walk to a receiving-runtime subtree.
    pub fn in_subtree(mut self, root: WidgetId) -> Self {
        self.root = Some(root);
        self
    }
}
/// A real owner and, for an AX selector, the exact published target metadata.
#[derive(Clone, Debug)]
pub struct QueryMatch {
    /// Owning arena node. Multiple synthetic item targets may share this owner.
    pub owner: WidgetId,
    /// Actual publication; its synthetic item key is never discarded.
    pub ax: Option<AxHit>,
}
/// Widget-tree query capability. Unsupported raw apps do not implement it.
pub trait QueryableApp: App {
    /// Match in exactly the receiving window's runtime; no primary-window fallback.
    fn query(&self, window: WindowId, query: Query<'_>) -> Vec<QueryMatch>;
}
/// Ordered query matches, retaining every distinct synthetic accessibility target.
#[derive(Clone, Debug)]
pub struct QueryMatches(Vec<QueryMatch>);
impl From<Vec<QueryMatch>> for QueryMatches {
    fn from(matches: Vec<QueryMatch>) -> Self {
        Self(matches)
    }
}
impl std::ops::Deref for QueryMatches {
    type Target = [QueryMatch];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl QueryMatches {
    /// The unique accessibility target, refusing an ambiguous publication.
    pub fn unique_ax(self) -> Option<AxHit> {
        assert!(
            self.0.len() <= 1,
            "ambiguous accessibility query: {} exact targets: {:?}",
            self.0.len(),
            self.0
        );
        self.0
            .into_iter()
            .next()
            .map(|m| m.ax.expect("AX query must carry publication"))
    }
    /// All exact accessibility targets, in publication order.
    pub fn into_ax(self) -> Vec<AxHit> {
        self.0
            .into_iter()
            .map(|m| m.ax.expect("AX query must carry publication"))
            .collect()
    }
}
