//! Persistent selection owner. A short-lived API wrapper never drops arboard.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use crate::clipboard::ClipboardBackend;
use crate::PlatformError;

thread_local! {
    static OWNER: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
}

pub(crate) struct LinuxClipboardBackend;

fn access<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, PlatformError> {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    access_dyn(&mut |clipboard| {
        out = Some((Option::take(&mut f)
            .expect("access_dyn runs its closure once"))(
            clipboard
        )?);
        Ok(())
    })?;
    Ok(out.expect("access_dyn ran its closure"))
}

#[cfg_attr(debug_assertions, inline(never))]
fn access_dyn(
    f: &mut dyn FnMut(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), PlatformError> {
    OWNER.with(|owner| {
        let mut owner = owner.borrow_mut();
        if owner.is_none() {
            *owner = Some(arboard::Clipboard::new().map_err(error)?);
        }
        f(owner.as_mut().expect("clipboard initialized above")).map_err(error)
    })
}

fn error(error: arboard::Error) -> PlatformError {
    log::warn!("Linux clipboard: {error}");
    PlatformError::ClipboardAccess {
        message: error.to_string(),
    }
}

impl ClipboardBackend for LinuxClipboardBackend {
    #[cfg(feature = "__test-support")]
    fn kind(&self) -> &'static str {
        "arboard"
    }
    fn set_primary_text(&self, text: &str) -> Result<(), PlatformError> {
        use arboard::SetExtLinux;
        access(|owner| {
            owner
                .set()
                .clipboard(arboard::LinuxClipboardKind::Primary)
                .text(text)
        })
    }
    fn get_primary_text(&self) -> Option<String> {
        use arboard::GetExtLinux;
        access(|owner| {
            owner
                .get()
                .clipboard(arboard::LinuxClipboardKind::Primary)
                .text()
        })
        .ok()
    }
    fn set_text(&self, text: &str) -> Result<(), PlatformError> {
        access(|owner| owner.set_text(text)).inspect(|()| {
            publish_formats(Formats {
                text: true,
                html: false,
            })
        })
    }
    fn set_html(&self, html: &str) -> Result<(), PlatformError> {
        access(|owner| owner.set_html(html, None)).inspect(|()| {
            publish_formats(Formats {
                text: false,
                html: true,
            })
        })
    }
    fn get_text(&self) -> Option<String> {
        access(|owner| owner.get_text()).ok()
    }
    fn get_html(&self) -> Option<String> {
        access(|owner| owner.get().html()).ok()
    }
    fn write_transfer(&self, plain: &str, html: Option<&str>) -> Result<(), PlatformError> {
        match html {
            Some(html) => access(|owner| owner.set_html(html, Some(plain))).inspect(|()| {
                publish_formats(Formats {
                    text: true,
                    html: true,
                })
            }),
            None => self.set_text(plain),
        }
    }
    fn has_text(&self) -> bool {
        capabilities().is_none_or(|formats| formats.text)
    }
    fn has_html(&self) -> bool {
        capabilities().is_none_or(|formats| formats.html)
    }
    fn has_text_or_html(&self) -> bool {
        capabilities().is_none_or(|formats| formats.text || formats.html)
    }
}

#[derive(Clone, Copy, Default)]
struct Formats {
    text: bool,
    html: bool,
}

impl Formats {
    fn advertised(formats: &[String]) -> Self {
        Self {
            text: formats.iter().any(|format| {
                matches!(format.as_str(), "UTF8_STRING" | "STRING" | "TEXT")
                    || format.starts_with("text/plain")
            }),
            html: formats.iter().any(|format| format.starts_with("text/html")),
        }
    }
}

// One bounded worker at a time, shared by all capability predicates. Neither
// X11's TARGETS wait nor Wayland's connection/offer round trips run on the UI
// thread. Expired/unknown snapshots enable Paste provisionally. Content reads
// still negotiate the current selection when the user actually invokes Paste.
#[derive(Default)]
struct ProbeState {
    snapshot: Option<(Instant, Formats)>,
    in_flight: bool,
    generation: u64,
}

#[derive(Default)]
struct FormatProbe(std::sync::Mutex<ProbeState>);

impl FormatProbe {
    fn snapshot_or_request(
        self: &std::sync::Arc<Self>,
        fetch: impl FnOnce() -> Formats + Send + 'static,
    ) -> Option<Formats> {
        let mut state = self.0.lock().expect("clipboard probe lock");
        if let Some((at, formats)) = state.snapshot {
            if at.elapsed() < Duration::from_millis(250) {
                return Some(formats);
            }
        }
        if !state.in_flight {
            state.in_flight = true;
            let generation = state.generation;
            let probe = std::sync::Arc::clone(self);
            if let Err(error) = std::thread::Builder::new()
                .name("clipboard-formats".into())
                .spawn(move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch));
                    let mut state = probe.0.lock().expect("clipboard probe lock");
                    if state.generation == generation {
                        state.snapshot = result.ok().map(|formats| (Instant::now(), formats));
                    }
                    state.in_flight = false;
                })
            {
                state.in_flight = false;
                log::warn!("clipboard format probe: {error}");
            }
        }
        None
    }
}

fn format_probe() -> &'static std::sync::Arc<FormatProbe> {
    static PROBE: std::sync::OnceLock<std::sync::Arc<FormatProbe>> = std::sync::OnceLock::new();
    PROBE.get_or_init(Default::default)
}

fn publish_formats(formats: Formats) {
    let mut state = format_probe().0.lock().expect("clipboard probe lock");
    state.generation = state.generation.wrapping_add(1);
    state.snapshot = Some((Instant::now(), formats));
}

fn capabilities() -> Option<Formats> {
    format_probe().snapshot_or_request(|| Formats::advertised(&formats()))
}

// Availability probes request only advertised MIME types, never the contents.
fn formats() -> Vec<String> {
    if openapp_env::configured("WAYLAND_DISPLAY") {
        if let Ok(formats) = wl_clipboard_rs::paste::get_mime_types(
            wl_clipboard_rs::paste::ClipboardType::Regular,
            wl_clipboard_rs::paste::Seat::Unspecified,
        ) {
            return formats.into_iter().collect();
        }
    }
    x11_formats().unwrap_or_default()
}

fn x11_formats() -> Option<Vec<String>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass};
    use x11rb::protocol::Event;
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let window = connection.generate_id().ok()?;
    connection
        .create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .ok()?
        .check()
        .ok()?;
    let atom = |name: &[u8]| {
        connection
            .intern_atom(false, name)
            .ok()?
            .reply()
            .ok()
            .map(|reply| reply.atom)
    };
    let selection = atom(b"CLIPBOARD")?;
    let targets = atom(b"TARGETS")?;
    let property = atom(b"OPENAPP_CLIPBOARD_FORMATS")?;
    connection
        .convert_selection(window, selection, targets, property, x11rb::CURRENT_TIME)
        .ok()?;
    connection.flush().ok()?;
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if let Some(Event::SelectionNotify(event)) = connection.poll_for_event().ok()? {
            if event.property == 0 {
                return None;
            }
            let reply = connection
                .get_property(
                    true,
                    window,
                    property,
                    x11rb::protocol::xproto::AtomEnum::ATOM,
                    0,
                    1024,
                )
                .ok()?
                .reply()
                .ok()?;
            return Some(
                reply
                    .value32()?
                    .filter_map(|atom| {
                        connection
                            .get_atom_name(atom)
                            .ok()?
                            .reply()
                            .ok()
                            .and_then(|reply| String::from_utf8(reply.name).ok())
                    })
                    .collect(),
            );
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Arc};

    #[test]
    fn unresponsive_owner_never_blocks_menu_or_starts_duplicate_requests() {
        let probe = Arc::new(FormatProbe::default());
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        assert!(probe
            .snapshot_or_request(move || {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap(); // An unresponsive selection owner.
                Formats {
                    text: false,
                    html: true,
                }
            })
            .is_none());
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The worker is blocked until AFTER both UI capability checks return.
        assert!(probe
            .snapshot_or_request(|| panic!("duplicate TARGETS request"))
            .is_none());
        assert!(probe
            .snapshot_or_request(|| panic!("duplicate TARGETS request"))
            .is_none());
        release_tx.send(()).unwrap();
        // Join the result through the shared state without a timing assertion.
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some((_, formats)) = probe.0.lock().unwrap().snapshot {
                assert!(!formats.text && formats.html);
                break;
            }
            assert!(Instant::now() < limit, "worker did not finish");
            std::thread::yield_now();
        }
        let formats = probe
            .snapshot_or_request(|| panic!("fresh snapshot must be reused"))
            .unwrap();
        assert!(!formats.text && formats.html);
    }

    #[test]
    fn one_advertised_snapshot_answers_both_predicates() {
        let formats =
            Formats::advertised(&["UTF8_STRING".into(), "text/html;charset=utf-8".into()]);
        assert!(formats.text && formats.html);
        let formats = Formats::advertised(&["image/png".into()]);
        assert!(!formats.text && !formats.html);
    }
}
