//! Start the process in the system allocator's space-efficient mode.
//!
//! By default the macOS allocator keeps freed memory: a freed large block
//! (a window's pixel store after a resize) stays in a cache, and freed pages
//! inside its small-block regions stay charged to the process. In an editor
//! session that roughly doubles the footprint over what is in use. The
//! allocator's space-efficient mode returns that memory, and is selected by
//! the `MallocSpaceEfficient` environment variable, which the allocator
//! reads once, when the process starts. A running process cannot switch.
//!
//! So an app that was started without the variable starts itself again with
//! it: [`relaunch`] replaces the process image in place (same process id,
//! same arguments, same standard streams) before the event loop or any
//! window exists.

use std::os::unix::process::CommandExt as _;
use std::process::Command;

/// The allocator's own switch. Any value the launcher set is respected,
/// including `0`.
const ALLOCATOR_MODE: &str = "MallocSpaceEfficient";

/// Framework opt-out: `OPENAPP_COMPACT_MEMORY=0` keeps the process as it
/// was started.
const OPT_OUT: &str = "OPENAPP_COMPACT_MEMORY";

/// Whether this process should start itself again in space-efficient mode.
fn wanted(mode_is_set: bool, enabled: bool) -> bool {
    enabled && !mode_is_set
}

/// Replace this process with itself in space-efficient mode, unless the
/// launcher already chose a mode or the app opted out. Returns when there is
/// nothing to do, and also when the system refuses, in which case the app
/// runs on in the default mode.
pub(crate) fn relaunch() {
    let mode_is_set = openapp_env::configured(ALLOCATOR_MODE);
    let enabled = openapp_env::env_flag(OPT_OUT, openapp_env::Default::On);
    if !wanted(mode_is_set, enabled) {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut args = std::env::args_os();
    let mut command = Command::new(program);
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    // The child sees the variable set, so it never comes back here.
    let refused = command.args(args).env(ALLOCATOR_MODE, "1").exec();
    log::warn!("could not restart in the allocator's space-efficient mode: {refused}");
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn relaunches_only_when_enabled_and_the_launcher_chose_no_mode() {
        assert!(wanted(false, true));
        // The launcher's choice stands, whatever its value: this is also
        // what stops the restarted process from restarting again.
        assert!(!wanted(true, true));
        assert!(!wanted(false, false));
        assert!(!wanted(true, false));
    }
}
