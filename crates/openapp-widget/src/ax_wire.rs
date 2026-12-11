//! The openapp-owned accessibility wire types (hazard A4).
//!
//! These newtypes carry accesskit's tree-update and action payloads
//! without naming the dependency: an app only ever moves them between the
//! runtime and an adapter handle. Tests inspect the payload through the
//! __test-support accessors (Q18); production code converts crate-privately.

/// An accessibility tree update bound for the window's platform adapter —
/// the per-frame incremental payload or a self-contained full tree
/// (`Runtime::publish_ax` / `Runtime::publish_full_ax_tree`).
#[derive(Clone, Debug)]
pub struct AxTreeUpdate(pub(crate) accesskit::TreeUpdate);

impl AxTreeUpdate {
    pub(crate) fn into_inner(self) -> accesskit::TreeUpdate {
        self.0
    }
}

/// An action request arriving from the platform adapter (on any thread),
/// routed to the main thread by an `ActionRequestRouter`.
#[derive(Clone, Debug)]
pub struct AxActionRequest(pub(crate) accesskit::ActionRequest);

impl AxActionRequest {
    pub(crate) fn from_accesskit(request: accesskit::ActionRequest) -> Self {
        Self(request)
    }
    pub(crate) fn into_inner(self) -> accesskit::ActionRequest {
        self.0
    }
}

/// An accessibility action a widget declares and handles
/// (`AxActionTable` / `AxActionDeclarations`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxAction {
    /// Activate the node (a click / press).
    Click,
    /// Move keyboard focus to the node.
    Focus,
    /// Scroll the node into view.
    ScrollIntoView,
    /// Increment a numeric value.
    Increment,
    /// Decrement a numeric value.
    Decrement,
    /// Set a numeric or textual value.
    SetValue,
    /// Expand a collapsible node.
    Expand,
    /// Collapse an expandable node.
    Collapse,
    /// Set the text selection of an editable node.
    SetTextSelection,
}

impl AxAction {
    pub(crate) fn to_accesskit(self) -> accesskit::Action {
        match self {
            Self::Click => accesskit::Action::Click,
            Self::Focus => accesskit::Action::Focus,
            Self::ScrollIntoView => accesskit::Action::ScrollIntoView,
            Self::Increment => accesskit::Action::Increment,
            Self::Decrement => accesskit::Action::Decrement,
            Self::SetValue => accesskit::Action::SetValue,
            Self::Expand => accesskit::Action::Expand,
            Self::Collapse => accesskit::Action::Collapse,
            Self::SetTextSelection => accesskit::Action::SetTextSelection,
        }
    }
}

/// Test-support accessors (Q18): the witnesses read the accesskit payload.
#[cfg(any(test, feature = "__test-support"))]
mod test_support {
    use super::{AxAction, AxActionRequest, AxTreeUpdate};

    impl AxTreeUpdate {
        /// The accesskit payload, by value.
        pub fn into_accesskit(self) -> accesskit::TreeUpdate {
            self.0
        }
        /// The accesskit payload, by reference.
        pub fn accesskit(&self) -> &accesskit::TreeUpdate {
            &self.0
        }
    }
    impl From<accesskit::TreeUpdate> for AxTreeUpdate {
        fn from(update: accesskit::TreeUpdate) -> Self {
            Self(update)
        }
    }
    impl From<AxTreeUpdate> for accesskit::TreeUpdate {
        fn from(update: AxTreeUpdate) -> Self {
            update.0
        }
    }
    impl std::ops::Deref for AxTreeUpdate {
        type Target = accesskit::TreeUpdate;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }
    impl std::ops::DerefMut for AxTreeUpdate {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.0
        }
    }

    impl AxActionRequest {
        /// The accesskit payload, by value.
        pub fn into_accesskit(self) -> accesskit::ActionRequest {
            self.0
        }
    }
    impl From<accesskit::ActionRequest> for AxActionRequest {
        fn from(request: accesskit::ActionRequest) -> Self {
            Self(request)
        }
    }
    impl From<AxActionRequest> for accesskit::ActionRequest {
        fn from(request: AxActionRequest) -> Self {
            request.0
        }
    }
    impl std::ops::Deref for AxActionRequest {
        type Target = accesskit::ActionRequest;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl AxAction {
        /// The accesskit action this declares.
        pub fn accesskit(self) -> accesskit::Action {
            self.to_accesskit()
        }
    }
}
