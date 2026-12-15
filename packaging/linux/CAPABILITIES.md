# Flatpak capability audit

The hello-window manifest uses Wayland, fallback X11 and DRI. It grants no host
filesystem, unrestricted network, session/system bus or tray/global-menu access.
The desktop portals are available through Flatpak's default bus policy.

| Service / platform path | Sandbox behavior |
| --- | --- |
| File dialogs | FileChooser portal through rfd; selected files use document grants |
| URL open | OpenURI portal; host command fallback is disabled in a sandbox |
| Printing | PreparePrint + Print portal with a private PDF fd; `lp` is disabled |
| Notifications | Notification portal; no direct notification daemon permission |
| Clipboard / PRIMARY | Display protocols; unsupported primary-selection protocols report unavailable |
| Menus / context menus | Drawn menus; no registrar talk permission |
| Global DevTools shortcut | In-app on Wayland; X11 grab only when X11 is available |
| Filesystem, Preferences, app_dir | App-private XDG state and explicitly portal-granted files; no host home access |
| Volume information / disk scanner | Only mounts and paths visible inside the sandbox |
| MIME, locale, appearance | Runtime data and Settings portal; bounded host-setting fallbacks can be absent |
| Power | Optional logind access is unavailable; no system-bus permission added |
| Tray / LauncherEntry | Not requested by hello-window; unsupported or ignored without a permitted host |
| Single instance / deep links | Private runtime socket and `.desktop` URI routing |
| HTTPS | Not requested by hello-window; a network-using app must explicitly add `--share=network`; runtime native CA store |
| Accessibility | AccessKit/AT-SPI; full screen-reader acceptance needs a real desktop and its accessibility bus |

Build locally with the 24.08 Platform/Sdk and rust-stable extension installed:

```sh
cargo build -p hello-window
cargo xtask package-linux-meta --output target/linux-package
python3 scripts/prepare_linux_flatpak.py --skia /path/to/skia-vulkan.tar.gz
flatpak-builder --user --install --force-clean target/flatpak-build target/linux-flatpak/com.openapp.HelloWindow.json
flatpak run com.openapp.HelloWindow
```

Preparation verifies the Skia SHA-256 and vendors Cargo.lock dependencies before
the offline build. The checked-in manifest is x86_64 only; other architectures
need their matching archive and checksum. A Flatpak SDK build and portal dialogs
must be witnessed on a host with Flatpak installed before this packaging card's
acceptance can be marked complete. Local `.deb` validation is a separate path.
