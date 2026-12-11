//! Private ownership wrapper for fixtures whose existing API exposes MAIN's
//! Runtime. Construction and detached installation stay on WidgetApp itself.
use openapp_platform::WindowId;
use openapp_widget::{Runtime, WidgetApp};
use std::ops::{Deref, DerefMut};

pub(crate) struct MountedApp(pub WidgetApp);
impl Deref for MountedApp {
    type Target = Runtime;
    fn deref(&self) -> &Self::Target {
        self.0
            .runtime(WindowId::MAIN)
            .expect("fixture owns a MAIN runtime")
    }
}
impl DerefMut for MountedApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0
            .runtime_mut(WindowId::MAIN)
            .expect("fixture owns a MAIN runtime")
    }
}
