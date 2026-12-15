//! **`DevToolsConfig` is buildable from OUTSIDE `openapp-devtools` through
//! its `with_<field>` setters.**
//!
//! `DevToolsConfig` is `#[non_exhaustive]`, so an app starts from `default()`
//! and chains `with_capacity` / `with_hotkey`. This witness builds it from this
//! external test crate and reads both fields back. The capacity probe differs
//! from the default ring size. `DevToolsHotkey` has ONE variant today
//! (`CmdShiftI`, also the default), so the hotkey read-back cannot tell a
//! dropped argument from a kept one until a second hotkey shape lands; it pins
//! that the setter compiles from outside the crate and keeps the value it was
//! given.

use openapp_devtools::{DevToolsConfig, DevToolsHotkey, DevToolsSubscriber};

#[test]
fn devtools_config_setters_build_capacity_and_hotkey_from_outside_the_crate() {
    let start = DevToolsConfig::default();
    assert_eq!(start.capacity, DevToolsSubscriber::DEFAULT_CAPACITY);
    assert_ne!(
        start.capacity, 64,
        "the probe capacity must differ from the default ring"
    );
    let built = start
        .with_capacity(64)
        .with_hotkey(DevToolsHotkey::CmdShiftI);
    assert_eq!(
        built.capacity, 64,
        "DevToolsConfig::with_capacity did not set capacity"
    );
    assert_eq!(
        built.hotkey,
        DevToolsHotkey::CmdShiftI,
        "DevToolsConfig::with_hotkey did not set hotkey"
    );
}
