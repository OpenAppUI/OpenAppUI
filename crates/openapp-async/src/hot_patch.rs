//! Hot reload tier 3 — patch the app's Rust code while it runs.
//!
//! Under `dx serve --hot-patch` (dioxus-cli, Dioxus's `subsecond`), each save
//! recompiles the app crate into a patch library that the running process
//! loads; calls made through `subsecond` then run the new code. The widget
//! runtime runs every window body that way and rebuilds the bodies after a
//! patch (tier 2), so an edit to UI code shows in the running window while
//! state created outside the bodies survives.
//!
//! This module is the engine side:
//! - `connect` (feature `hot-patch`) joins the dev server the process was
//!   started by: each patch the dev server sends for this process is applied
//!   (through `dioxus_devtools::try_apply_changes`, so the one `unsafe` call
//!   stays in the Dioxus crates) when its library lies inside this build's
//!   target directory (the patch source rule below), a `subsecond` handler
//!   reports each applied patch and requests a rebuild, and a second,
//!   read-only connection reads the dev server's build status;
//! - the client posts [`HotPatchEvent`]s from its threads ([`post`]); the
//!   runtime takes them on the main thread ([`take_events`]) and folds them
//!   into a [`HotPatchStatus`] apps can show.
//!
//! # Development only
//!
//! A patch is machine code the dev server hands the process; it runs with the
//! app's full authority. So `hot-patch` does not compile without
//! `debug_assertions` (the condition `subsecond` patches under): a release
//! build with the feature on is a compile error that says why.
//!
//! # Patch source rule
//!
//! A patch library is loaded only from inside the build's own target
//! directory: `CARGO_TARGET_DIR` when it is set (`cargo xtask hot` sets it for
//! `dx`, and the app inherits it), else the directory `dx` built the running
//! executable in (`dx` builds into `<target>/dx/…` and writes every patch
//! beside the executable). Both paths are resolved first (symlinks and `..`
//! followed), and the resolved library path is what loads. A patch from
//! anywhere else is refused with a log line and not applied.

#[cfg(all(feature = "hot-patch", not(debug_assertions)))]
compile_error!(
    "openapp: the `hot-patch` feature is on in a release build (no debug_assertions). \
     Code hot patching loads machine code that a dev server (`dx serve --hot-patch`) sends into the \
     running process, where it runs with the app's full authority: it is a development-only tool and \
     must never ship. Build release without it: drop `--features hot-patch` from the release build, \
     enable the feature only for `dx serve` (an app forwards it as `hot-patch = [\"openapp/hot-patch\"]`), \
     and never list it in `default`."
);

use std::collections::VecDeque;
#[cfg(any(test, feature = "hot-patch"))]
use std::ffi::OsString;
#[cfg(any(test, feature = "hot-patch"))]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// What the patch client saw, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotPatchEvent {
    /// Connected to the dev server; edits now patch the running app.
    Connected,
    /// The dev server started compiling a patch for a save.
    BuildStarted,
    /// A patch was applied; the window bodies rebuild on the next turn.
    PatchApplied,
    /// The dev server could not build the edit (a compile error).
    BuildFailed,
    /// The dev server started a full rebuild; it relaunches the app.
    FullRebuildStarted,
    /// After a patch, a window body still runs its old code: the edit changed
    /// something a patch cannot carry (the shape of a type the body uses, or the
    /// body lives where the dev server does not patch). Restart the app.
    BodyNotPatched,
    /// The connection to the dev server ended.
    Disconnected,
}

/// The state of Rust code hot patching, as an app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotPatchStatus {
    /// Not running under `dx serve --hot-patch`, or the `hot-patch` feature is off.
    Off,
    /// Connected; `patches` patches applied so far.
    Ready {
        /// Patches applied since launch.
        patches: u32,
    },
    /// The dev server is compiling a patch.
    Building {
        /// Patches applied since launch.
        patches: u32,
    },
    /// The last edit did not compile; the app runs the last good code.
    BuildFailed {
        /// Patches applied since launch.
        patches: u32,
    },
    /// An edit cannot be patched in (a window body still runs the code it
    /// launched with — e.g. a type it keeps changed shape): restart to see it.
    /// Under `dx serve` (or `cargo xtask hot`), press `r` in its terminal for a
    /// full rebuild and relaunch.
    RestartNeeded {
        /// Patches applied since launch.
        patches: u32,
    },
    /// The dev server is rebuilding and relaunching the app.
    Restarting,
    /// The dev server went away; the app keeps running its current code.
    Disconnected {
        /// Patches applied since launch.
        patches: u32,
    },
}

impl HotPatchStatus {
    /// Patches applied since launch.
    pub fn patches(&self) -> u32 {
        match *self {
            Self::Off | Self::Restarting => 0,
            Self::Ready { patches }
            | Self::Building { patches }
            | Self::BuildFailed { patches }
            | Self::RestartNeeded { patches }
            | Self::Disconnected { patches } => patches,
        }
    }

    /// The status after `event`.
    pub fn after(&self, event: &HotPatchEvent) -> Self {
        let patches = self.patches();
        match event {
            HotPatchEvent::Connected => Self::Ready { patches },
            HotPatchEvent::BuildStarted => Self::Building { patches },
            HotPatchEvent::PatchApplied => Self::Ready {
                patches: patches.saturating_add(1),
            },
            HotPatchEvent::BuildFailed => Self::BuildFailed { patches },
            HotPatchEvent::FullRebuildStarted => Self::Restarting,
            HotPatchEvent::BodyNotPatched => Self::RestartNeeded { patches },
            HotPatchEvent::Disconnected => Self::Disconnected { patches },
        }
    }
}

static EVENTS: Mutex<VecDeque<HotPatchEvent>> = Mutex::new(VecDeque::new());
static PENDING: AtomicBool = AtomicBool::new(false);

/// Queue `event` for the main thread and wake it. Callable from any thread.
pub fn post(event: HotPatchEvent) {
    EVENTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push_back(event);
    PENDING.store(true, Ordering::Release);
    let _ = crate::try_wake_main_thread();
}

/// Take every queued event, oldest first. The widget runtime calls it once
/// per event-loop turn; an empty queue costs one atomic load.
pub fn take_events() -> Vec<HotPatchEvent> {
    if !PENDING.swap(false, Ordering::AcqRel) {
        return Vec::new();
    }
    EVENTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .drain(..)
        .collect()
}

/// Join the dev server this process was started by (`dx serve --hot-patch`
/// sets `DIOXUS_DEVSERVER_IP` / `DIOXUS_DEVSERVER_PORT`). Without them — a
/// plain `cargo run` — nothing happens and the status stays
/// [`HotPatchStatus::Off`]. Idempotent; the widget runtime calls it when an
/// app is built.
#[cfg(feature = "hot-patch")]
pub fn connect() {
    static CONNECT: std::sync::Once = std::sync::Once::new();
    CONNECT.call_once(|| {
        let Some(endpoint) = devserver_endpoint() else {
            return;
        };
        // Patches: each one meant for this process, from inside this build's
        // target directory.
        dioxus_devtools::connect(|message| {
            if let dioxus_devtools::DevserverMsg::HotReload(reload) = message {
                let root = build_target_dir(
                    std::env::var_os("CARGO_TARGET_DIR"),
                    std::env::current_exe().ok(),
                );
                if let Err(why) = apply_patch_message(reload, root) {
                    log::warn!("hot patch: {why}");
                }
            }
        });
        subsecond::register_handler(std::sync::Arc::new(|| {
            post(HotPatchEvent::PatchApplied);
            crate::hot_reload::request_rebuild();
        }));
        // Status: a second connection that only reads. It sends no ASLR
        // reference or pid, so the dev server keeps the app's own.
        let spawned = std::thread::Builder::new()
            .name("openapp-hot-patch-status".into())
            .spawn(move || watch_status(&endpoint));
        if let Err(error) = spawned {
            log::warn!("hot patch: status thread did not start: {error}");
        }
    });
}

/// Apply the patch in `reload` when it is for this process and its library
/// lies inside this build's target directory (`root`, the patch source rule);
/// why not otherwise. A message for another process is ignored (`Ok`).
///
/// The apply itself is `dioxus_devtools::try_apply_changes`, so the one
/// `unsafe` call (`subsecond::apply_patch`) stays in the Dioxus crates. That
/// door also takes a Dioxus `VirtualDom` for template changes; OpenApp has no
/// Dioxus tree, so an empty one stands in. (Each `VirtualDom` registers a
/// `subsecond` handler that `subsecond` never removes: one small closure per
/// applied patch, which signals a dropped channel — a development session's
/// cost.)
#[cfg(feature = "hot-patch")]
fn apply_patch_message(
    mut reload: dioxus_devtools::HotReloadMsg,
    root: Option<PathBuf>,
) -> Result<(), String> {
    if reload.for_pid != Some(std::process::id()) {
        return Ok(());
    }
    let Some(table) = reload.jump_table.as_mut() else {
        return Ok(());
    };
    let Some(root) = root else {
        return Err(format!(
            "refused the patch {}: this build's target directory is unknown \
             (CARGO_TARGET_DIR is unset and the executable is not under a `dx` build folder)",
            table.lib.display()
        ));
    };
    table.lib =
        patch_library_inside(&table.lib, &root).map_err(|why| format!("refused a patch: {why}"))?;
    // One per patch, dropped here: a `VirtualDom` kept in a thread-local would
    // drop at thread exit, after the Dioxus runtime's own thread-locals, and
    // abort the process when the dev server disconnects.
    let dom = dioxus_core::VirtualDom::new(dioxus_core::VNode::empty);
    dioxus_devtools::try_apply_changes(&dom, &reload)
        .map_err(|error| format!("the patch did not apply: {error}"))
}

/// The resolved path of `lib` when it lies inside `root` (both resolved:
/// symlinks and `..` followed), or why it is refused.
#[cfg(any(test, feature = "hot-patch"))]
fn patch_library_inside(lib: &Path, root: &Path) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|error| {
        format!(
            "the target directory {} does not resolve: {error}",
            root.display()
        )
    })?;
    let resolved = lib.canonicalize().map_err(|error| {
        format!(
            "the patch library {} does not resolve: {error}",
            lib.display()
        )
    })?;
    if resolved != root && resolved.starts_with(&root) {
        Ok(resolved)
    } else {
        Err(format!(
            "the patch library {} (resolved {}) is outside this build's target directory {}",
            lib.display(),
            resolved.display(),
            root.display()
        ))
    }
}

/// This build's target directory: `cargo_target_dir` when set and not empty,
/// else the directory holding the `dx` build folder the executable `exe` lies
/// in (`<target>/dx/…`), else unknown.
#[cfg(any(test, feature = "hot-patch"))]
fn build_target_dir(cargo_target_dir: Option<OsString>, exe: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(dir) = cargo_target_dir.filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let exe = exe?;
    let dx = exe
        .parent()?
        .ancestors()
        .find(|dir| dir.file_name() == Some("dx".as_ref()))?;
    dx.parent().map(Path::to_path_buf)
}

#[cfg(feature = "hot-patch")]
fn devserver_endpoint() -> Option<String> {
    let ip = std::env::var("DIOXUS_DEVSERVER_IP").ok()?;
    let port = std::env::var("DIOXUS_DEVSERVER_PORT").ok()?;
    Some(format!("ws://{ip}:{port}/_dioxus"))
}

#[cfg(feature = "hot-patch")]
fn watch_status(endpoint: &str) {
    let mut socket = match tungstenite::connect(endpoint) {
        Ok((socket, _)) => socket,
        Err(error) => {
            log::warn!("hot patch: cannot reach the dev server at {endpoint}: {error}");
            return;
        }
    };
    post(HotPatchEvent::Connected);
    while let Ok(message) = socket.read() {
        if let tungstenite::Message::Text(text) = message {
            if let Some(event) = devserver_event(&text) {
                post(event);
            }
        }
    }
    post(HotPatchEvent::Disconnected);
}

/// The event a dev-server message means for the status, if any. Patch
/// payloads (`{"HotReload": ..}`) are not read here: `subsecond` reports a
/// patch once it is applied.
#[cfg(feature = "hot-patch")]
fn devserver_event(text: &str) -> Option<HotPatchEvent> {
    let serde_json::Value::String(kind) = serde_json::from_str(text).ok()? else {
        return None;
    };
    match kind.as_str() {
        "HotPatchStart" => Some(HotPatchEvent::BuildStarted),
        "FullReloadStart" => Some(HotPatchEvent::FullRebuildStarted),
        "FullReloadFailed" => Some(HotPatchEvent::BuildFailed),
        "Shutdown" => Some(HotPatchEvent::Disconnected),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The patch source rule: a patch library loads only from inside the
    //! build's own target directory, every path resolved first.

    use super::{build_target_dir, patch_library_inside};
    use std::path::{Path, PathBuf};

    /// A fresh directory for one test, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("openapp-hot-patch-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("scratch dir");
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("parent dir");
        std::fs::write(path, b"").expect("file");
    }

    /// Where `dx` writes a patch: beside the executable it built, under
    /// `<target>/dx/`.
    const PATCH: &str = "dx/app/debug/macos/App.app/Contents/MacOS/libapp-patch-1.dylib";

    #[test]
    fn a_patch_inside_the_target_directory_is_accepted_resolved() {
        let scratch = Scratch::new("inside");
        let target = scratch.0.join("target");
        let lib = target.join(PATCH);
        touch(&lib);
        let accepted =
            patch_library_inside(&lib, &target).expect("a patch inside the target directory");
        assert_eq!(accepted, lib.canonicalize().expect("resolves"));
    }

    #[test]
    fn a_patch_outside_the_target_directory_is_refused() {
        let scratch = Scratch::new("outside");
        let target = scratch.0.join("target");
        std::fs::create_dir_all(&target).expect("target dir");
        let lib = scratch.0.join("elsewhere/libpatch.dylib");
        touch(&lib);
        let refused =
            patch_library_inside(&lib, &target).expect_err("outside the target directory");
        assert!(
            refused.contains("libpatch.dylib"),
            "the refusal names the library: {refused}"
        );
    }

    #[test]
    fn a_dot_dot_path_out_of_the_target_directory_is_refused() {
        let scratch = Scratch::new("dotdot");
        let target = scratch.0.join("target");
        std::fs::create_dir_all(target.join("dx")).expect("target dir");
        touch(&scratch.0.join("elsewhere/libpatch.dylib"));
        let lib = target.join("dx/../../elsewhere/libpatch.dylib");
        assert!(
            patch_library_inside(&lib, &target).is_err(),
            "`..` leaves the target directory"
        );
    }

    #[test]
    fn a_library_that_does_not_exist_is_refused() {
        let scratch = Scratch::new("missing");
        let target = scratch.0.join("target");
        std::fs::create_dir_all(&target).expect("target dir");
        assert!(
            patch_library_inside(&target.join(PATCH), &target).is_err(),
            "nothing to resolve"
        );
    }

    // Symlinks need privileges on Windows; the rule is the same there.
    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_that_points_outside_is_refused() {
        let scratch = Scratch::new("symlink");
        let target = scratch.0.join("target");
        let outside = scratch.0.join("elsewhere/libpatch.dylib");
        touch(&outside);
        let link = target.join(PATCH);
        std::fs::create_dir_all(link.parent().expect("a parent")).expect("link dir");
        std::os::unix::fs::symlink(&outside, &link).expect("symlink");
        assert!(
            patch_library_inside(&link, &target).is_err(),
            "the link resolves outside the target directory"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_target_directory_still_accepts_its_own_patches() {
        let scratch = Scratch::new("linked-target");
        let real = scratch.0.join("real-target");
        let lib = real.join(PATCH);
        touch(&lib);
        let target = scratch.0.join("target");
        std::os::unix::fs::symlink(&real, &target).expect("symlink");
        assert!(
            patch_library_inside(&target.join(PATCH), &target).is_ok(),
            "both sides resolve to the same place"
        );
    }

    #[test]
    fn the_target_directory_is_cargo_target_dir_else_the_parent_of_the_dx_build_folder() {
        let exe = PathBuf::from("/w/app/target/dx/app/debug/macos/App.app/Contents/MacOS/app");
        assert_eq!(
            build_target_dir(Some("/elsewhere/target".into()), Some(exe.clone())),
            Some(PathBuf::from("/elsewhere/target")),
            "CARGO_TARGET_DIR wins when set"
        );
        assert_eq!(
            build_target_dir(None, Some(exe.clone())),
            Some(PathBuf::from("/w/app/target"))
        );
        assert_eq!(
            build_target_dir(Some("".into()), Some(exe)),
            Some(PathBuf::from("/w/app/target")),
            "empty = unset"
        );
        assert_eq!(
            build_target_dir(None, Some(PathBuf::from("/w/app/target/debug/dx"))),
            None,
            "an executable named dx is no build folder"
        );
        assert_eq!(
            build_target_dir(None, Some(PathBuf::from("/usr/local/bin/app"))),
            None,
            "not built by dx"
        );
        assert_eq!(build_target_dir(None, None), None);
    }

    /// The whole apply path, with the feature on: the source rule runs before
    /// Dioxus's apply door, and a patch that passes it reaches `subsecond`'s
    /// loader (an empty file is no library, so the load fails — and says so).
    #[cfg(feature = "hot-patch")]
    mod apply {
        use super::super::apply_patch_message;
        use super::{touch, Scratch, PATCH};
        use dioxus_devtools::HotReloadMsg;
        use std::path::PathBuf;

        fn reload(lib: PathBuf, for_pid: Option<u32>) -> HotReloadMsg {
            HotReloadMsg {
                templates: Vec::new(),
                assets: Vec::new(),
                ms_elapsed: 0,
                jump_table: Some(subsecond::JumpTable {
                    lib,
                    map: Default::default(),
                    aslr_reference: 0,
                    new_base_address: 0,
                    ifunc_count: 0,
                }),
                for_build_id: Some(dioxus_cli_config_build_id()),
                for_pid,
            }
        }

        /// The build id this process answers to (`DIOXUS_BUILD_ID`, 0 unset).
        fn dioxus_cli_config_build_id() -> u64 {
            std::env::var("DIOXUS_BUILD_ID")
                .ok()
                .and_then(|id| id.parse().ok())
                .unwrap_or(0)
        }

        #[test]
        fn a_patch_from_outside_never_reaches_the_loader() {
            let scratch = Scratch::new("apply-outside");
            let target = scratch.0.join("target");
            std::fs::create_dir_all(&target).expect("target dir");
            let lib = scratch.0.join("elsewhere/libpatch.dylib");
            touch(&lib);
            let why = apply_patch_message(reload(lib, Some(std::process::id())), Some(target))
                .expect_err("outside the target directory");
            assert!(
                why.starts_with("refused a patch:"),
                "refused by the source rule: {why}"
            );
        }

        #[test]
        fn an_unknown_target_directory_refuses_every_patch() {
            let scratch = Scratch::new("apply-unknown");
            let lib = scratch.0.join("target").join(PATCH);
            touch(&lib);
            let why = apply_patch_message(reload(lib, Some(std::process::id())), None)
                .expect_err("no root");
            assert!(why.contains("target directory is unknown"), "{why}");
        }

        #[test]
        fn a_patch_from_inside_reaches_the_loader() {
            let scratch = Scratch::new("apply-inside");
            let target = scratch.0.join("target");
            let lib = target.join(PATCH);
            touch(&lib);
            let why = apply_patch_message(reload(lib, Some(std::process::id())), Some(target))
                .expect_err("an empty file is no library");
            assert!(
                why.contains("Failed to load library"),
                "the loader ran and refused the file: {why}"
            );
        }

        #[test]
        fn a_patch_for_another_process_is_ignored() {
            let scratch = Scratch::new("apply-other-pid");
            let lib = scratch.0.join("elsewhere/libpatch.dylib");
            touch(&lib);
            let other = std::process::id().wrapping_add(1);
            assert_eq!(apply_patch_message(reload(lib, Some(other)), None), Ok(()));
        }
    }
}
