//! Async portal printing with an explicitly bounded CUPS command fallback.

use crate::{PrintFailure, PrintOutcome, PrintService, ServiceBackendKind};
use openapp_platform::{linux::bus, WindowId};
use openapp_signals::{ReadSignal, Signal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Seek, Write};
use std::os::fd::{AsFd, FromRawFd};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
static NEXT: AtomicU64 = AtomicU64::new(1);
type Results = HashMap<String, OwnedValue>;

/// Linux print service: the portal / CUPS backend behind
/// [`crate::PlatformPrintService`] on Linux hosts. A print job runs off the UI thread and
/// publishes its completion back on it, so the app observes one outcome signal exactly as on
/// the other hosts.
#[derive(Default)]
pub struct LinuxPrintService {
    jobs: RefCell<Vec<(Signal<PrintOutcome>, bus::SignalSubscription)>>,
}
impl LinuxPrintService {
    /// Construct a print service. No bus or printer is contacted until a job starts.
    pub fn new() -> Self {
        Self::default()
    }
}
fn failed(error: impl ToString) -> PrintOutcome {
    PrintOutcome::Failed(PrintFailure::Backend(error.to_string()))
}

/// Why a portal call failed: the portal runs with no backend for printing (its
/// Print interface is missing), or it refused.
fn call_failed(error: zbus::Error) -> PrintOutcome {
    const MISSING: [&str; 3] = [
        "org.freedesktop.DBus.Error.UnknownInterface",
        "org.freedesktop.DBus.Error.UnknownMethod",
        "org.freedesktop.DBus.Error.UnknownObject",
    ];
    match &error {
        zbus::Error::MethodError(name, ..) if MISSING.contains(&name.as_str()) => {
            PrintOutcome::Failed(PrintFailure::Unsupported)
        }
        _ => failed(error),
    }
}

async fn request(
    connection: &zbus::Connection,
    proxy: &zbus::Proxy<'_>,
    method: &str,
    parent: &str,
    pdf: Option<(&std::fs::File, u32)>,
) -> Result<Results, PrintOutcome> {
    use smol::stream::StreamExt;
    let token = format!("openapp_print_{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let sender = connection
        .unique_name()
        .ok_or_else(|| failed("missing bus name"))?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("{PATH}/request/{sender}/{token}");
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(PORTAL)
        .map_err(failed)?
        .path(path.as_str())
        .map_err(failed)?
        .interface("org.freedesktop.portal.Request")
        .map_err(failed)?
        .member("Response")
        .map_err(failed)?
        .build();
    let mut stream = zbus::MessageStream::for_match_rule(rule, connection, Some(8))
        .await
        .map_err(failed)?;
    let mut options = HashMap::from([
        (
            "handle_token",
            Value::from(token.as_str()).try_to_owned().map_err(failed)?,
        ),
        ("modal", OwnedValue::from(true)),
    ]);
    let returned: OwnedObjectPath = if let Some((file, token)) = pdf {
        options.insert("token", OwnedValue::from(token));
        proxy
            .call(
                method,
                &(parent, "OpenApp document", Fd::from(file.as_fd()), options),
            )
            .await
            .map_err(call_failed)?
    } else {
        proxy
            .call(
                method,
                &(
                    parent,
                    "OpenApp document",
                    Results::new(),
                    Results::new(),
                    options,
                ),
            )
            .await
            .map_err(call_failed)?
    };
    if returned.as_str() != path {
        return Err(failed("portal returned an unexpected request path"));
    }
    let response = smol::future::or(async { stream.next().await }, async {
        smol::Timer::after(Duration::from_secs(600)).await;
        None
    })
    .await;
    let Some(message) = response else {
        if let Ok(request) = zbus::Proxy::new(
            connection,
            PORTAL,
            returned,
            "org.freedesktop.portal.Request",
        )
        .await
        {
            let _: zbus::Result<()> = request.call("Close", &()).await;
        }
        return Err(failed("print dialog timed out"));
    };
    let (code, results): (u32, Results) = message
        .map_err(failed)?
        .body()
        .deserialize()
        .map_err(failed)?;
    match code {
        0 => Ok(results),
        1 => Err(PrintOutcome::Cancelled),
        _ => Err(failed("portal rejected printing")),
    }
}

fn portal(connection: &zbus::blocking::Connection, pdf: &[u8], parent: &str) -> PrintOutcome {
    // memfd keeps document bytes private and avoids a persistent temporary PDF.
    // SAFETY: a static C string and supported flags; ownership is transferred once.
    let fd = unsafe { libc::memfd_create(c"openapp-print".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return failed(std::io::Error::last_os_error());
    }
    // SAFETY: memfd_create returned a newly owned descriptor.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    if let Err(error) = file.write_all(pdf).and_then(|()| file.rewind()) {
        return failed(error);
    }
    smol::block_on(async {
        let connection = connection.inner();
        let proxy = match zbus::Proxy::new(connection, PORTAL, PATH, "org.freedesktop.portal.Print")
            .await
        {
            Ok(proxy) => proxy,
            Err(error) => return failed(error),
        };
        let prepared = match request(connection, &proxy, "PreparePrint", parent, None).await {
            Ok(results) => results,
            Err(outcome) => return outcome,
        };
        let Some(token) = prepared
            .get("token")
            .and_then(|token| u32::try_from(token).ok())
        else {
            return failed("missing print token");
        };
        match request(connection, &proxy, "Print", parent, Some((&file, token))).await {
            Ok(_) => PrintOutcome::Completed,
            Err(outcome) => outcome,
        }
    })
}

fn cups(pdf: Vec<u8>) -> PrintOutcome {
    let mut child = match Command::new("lp")
        .args(["-t", "OpenApp document", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return PrintOutcome::Failed(PrintFailure::Unsupported)
        }
        Err(error) => return failed(error),
    };
    let Some(mut stdin) = child.stdin.take() else {
        return failed("missing print input");
    };
    let writer = std::thread::spawn(move || stdin.write_all(&pdf));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match writer.join() {
                    Ok(Ok(())) if status.success() => PrintOutcome::Completed,
                    _ => failed(format!("lp failed: {status}")),
                }
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return failed(error);
            }
            _ if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return failed("lp timed out");
            }
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

impl crate::service_sealed::Sealed for LinuxPrintService {}
impl PrintService for LinuxPrintService {
    fn print_pdf(&self, pdf: &[u8], window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        if crate::print::admit_pdf(pdf).is_err() {
            return Signal::new(PrintOutcome::Failed(PrintFailure::InvalidPdf)).read_only();
        }
        let outcome = Signal::new(PrintOutcome::Pending);
        let signal = outcome.clone();
        let (sender, guard) = bus::main_thread_channel(move |result| signal.set(result));
        self.jobs
            .borrow_mut()
            .retain(|(signal, _)| matches!(signal.peek(), PrintOutcome::Pending));
        self.jobs.borrow_mut().push((outcome.clone(), guard));
        let parent = openapp_platform::linux::portal_parent::PortalParent::for_window(window);
        let pdf = pdf.to_vec();
        std::thread::spawn(move || {
            let connection = bus::session();
            let available = connection.as_ref().is_some_and(|connection| {
                zbus::blocking::fdo::DBusProxy::new(connection)
                    .ok()
                    .is_some_and(|proxy| {
                        proxy
                            .name_has_owner(PORTAL.try_into().expect("constant bus name"))
                            .unwrap_or(false)
                    })
            });
            let printed = available.then(|| {
                // Export on this worker, retaining the window and Wayland token
                // through both portal responses. The UI keeps drawing meanwhile.
                let parent = parent.export();
                portal(
                    connection.as_ref().expect("checked"),
                    &pdf,
                    parent.identifier(),
                )
            });
            let result = match printed {
                // A portal with no printing is no portal for this job.
                None | Some(PrintOutcome::Failed(PrintFailure::Unsupported))
                    if !bus::is_sandboxed() =>
                {
                    cups(pdf)
                }
                Some(outcome) => outcome,
                None => PrintOutcome::Failed(PrintFailure::Unsupported),
            };
            sender.send(result);
        });
        outcome.read_only()
    }
    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::LinuxPrint
    }
}
