//! WinRT foreground toast route. Installer owns the AUMID shortcut.
//! Constructor/query do not provision, register or repair an installation.
//!
//! # SAFETY
//! The Shell getter returns an allocated NUL-terminated PWSTR: copy it while
//! owned and free it exactly once with CoTaskMemFree, including conversion
//! failure. The setter's allocation lifetime is documented in windows/aumid.
//! WinRT event Ref arguments are borrowed only during Invoke and copied into
//! owned DTOs before queuing. No Ref, raw pointer, Rc or Signal crosses threads.
//! A ToastOwner records its construction thread; rich post checks that thread
//! and spawner_installed before any native operation/event registration/Show.
//! The successful check guarantees the process-global proxy's OnceLock exists
//! for every subsequent callback; it is never removed at runtime shutdown.
//! Every complete callback body also catches Rust unwinding (including a custom
//! dispatcher waker panic), returning E_FAIL instead of unwinding across SDK
//! extern system Invoke. Delivery resolves only the UI-thread weak owner ledger.
use crate::windows_toast_policy::{self, ActionLedger};
use crate::{Notification, NotificationActionEvent, NotificationId, PermissionState};
use openapp_platform::PlatformError;
use openapp_signals::Signal;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::{IInspectable, Interface, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    NotificationSetting, ToastActivatedEventArgs, ToastDismissedEventArgs, ToastFailedEventArgs,
    ToastNotification, ToastNotificationManager, ToastNotifier,
};

static NEXT: AtomicU64 = AtomicU64::new(1);
#[cfg(any(test, feature = "__test-support"))]
static NATIVE_POST_ENTRIES: AtomicU64 = AtomicU64::new(0);

#[cfg(any(test, feature = "__test-support"))]
/// Count actual rich-post entries past the dispatcher guard before native query.
pub(super) fn native_post_entries_for_test() -> u64 {
    NATIVE_POST_ENTRIES.load(Ordering::Relaxed)
}
thread_local! {
    // Only the owner UI thread resolves the !Send Rc/Signal. Worker callbacks
    // carry integers/Strings, and never touch this ledger directly.
    static OWNERS: RefCell<HashMap<u64, Weak<ToastOwner>>> = RefCell::new(HashMap::new());
}

fn unsupported(capability: &'static str) -> PlatformError {
    PlatformError::Unsupported {
        capability,
        backend: "windows-toast",
    }
}

fn next() -> Result<u64, PlatformError> {
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        value.checked_add(1)
    })
    .map_err(|_| unsupported("notification-id-exhausted"))
}

fn current_identity() -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
    // SAFETY: Shell allocates the returned NUL-terminated string using the COM
    // task allocator. It is copied synchronously and freed exactly once below;
    // no pointer is retained across callbacks or threads.
    let pointer = unsafe { GetCurrentProcessExplicitAppUserModelID() }.ok()?;
    if pointer.is_null() {
        return None;
    }
    // SAFETY: successful Shell result is a valid allocated NUL-terminated PWSTR.
    let value = unsafe { pointer.to_string() }.ok();
    // SAFETY: pointer came from the documented COM allocator-owned Shell API.
    unsafe { CoTaskMemFree(Some(pointer.0.cast())) };
    value.filter(|id| openapp_platform::identity::validate_aumid(id).is_ok())
}

struct LiveToast {
    notifier: ToastNotifier,
    toast: ToastNotification,
    activated: Option<i64>,
    dismissed: Option<i64>,
    failed: Option<i64>,
}
impl Drop for LiveToast {
    fn drop(&mut self) {
        // Revocation plus ledger removal makes callbacks already queued harmless.
        // Every handle/token here belongs to this post, never a foreign toast.
        if let Some(token) = self.activated.take() {
            let _ = self.toast.RemoveActivated(token);
        }
        if let Some(token) = self.dismissed.take() {
            let _ = self.toast.RemoveDismissed(token);
        }
        if let Some(token) = self.failed.take() {
            let _ = self.toast.RemoveFailed(token);
        }
        if let Err(error) = self.notifier.Hide(&self.toast) {
            log::debug!("owned Windows toast cleanup rejected: {error}");
        }
    }
}

pub(super) struct ToastOwner {
    generation: u64,
    owner_thread: std::thread::ThreadId,
    action: Signal<Option<NotificationActionEvent>>,
    posts: RefCell<HashMap<u64, LiveToast>>,
    actions: RefCell<ActionLedger>,
}

enum Delivery {
    Activated(String),
    Finished(String),
}

#[cfg_attr(debug_assertions, inline(never))]
fn deliver(generation: u64, token: u64, delivery: Delivery) {
    let owner = OWNERS.with(|owners| owners.borrow().get(&generation).and_then(Weak::upgrade));
    let Some(owner) = owner else {
        return;
    };
    let event = match &delivery {
        Delivery::Activated(arguments) => {
            let event = owner.actions.borrow_mut().activate(token, arguments);
            if event.is_none() && arguments != &format!("openapp:{token}:body") {
                return;
            }
            event
        }
        Delivery::Finished(reason) => {
            log::debug!("owned Windows toast {token} {reason}");
            None
        }
    };
    let record = owner.posts.borrow_mut().remove(&token);
    let Some(record) = record else {
        return;
    }; // cancelled/stale/duplicate event
    owner.actions.borrow_mut().remove(token);
    drop(record); // revoke before publishing Signal (effects may reenter service)
    if let Some(event) = event {
        owner.action.set(Some(event));
    }
}

impl ToastOwner {
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn new(action: Signal<Option<NotificationActionEvent>>) -> Option<Rc<Self>> {
        let generation = next().ok()?;
        let owner = Rc::new(Self {
            generation,
            owner_thread: std::thread::current().id(),
            action,
            posts: RefCell::new(HashMap::new()),
            actions: RefCell::new(ActionLedger::default()),
        });
        OWNERS.with(|owners| {
            let mut owners = owners.borrow_mut();
            owners.retain(|_, owner| owner.strong_count() != 0);
            owners.insert(generation, Rc::downgrade(&owner));
        });
        Some(owner)
    }

    fn notifier(&self) -> Result<ToastNotifier, PlatformError> {
        let id =
            current_identity().ok_or_else(|| unsupported("notification-installer-identity"))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id)).map_err(|error| {
            log::debug!("Windows toast notifier unavailable: {error}");
            unsupported("notification-toast-unavailable")
        })
    }

    pub(super) fn permission(&self) -> PermissionState {
        if !self.dispatch_ready() {
            return PermissionState::Unavailable {
                reason: "owner-thread notification dispatcher unavailable",
            };
        }
        match self.notifier().and_then(|notifier| {
            notifier
                .Setting()
                .map_err(|_| unsupported("notification-toast-setting"))
        }) {
            Ok(NotificationSetting::Enabled) => PermissionState::Granted,
            Ok(
                NotificationSetting::DisabledForApplication
                | NotificationSetting::DisabledForUser
                | NotificationSetting::DisabledByGroupPolicy
                | NotificationSetting::DisabledByManifest,
            ) => PermissionState::Denied,
            Ok(_) => PermissionState::Unavailable {
                reason: "unknown Windows toast setting",
            },
            Err(_) => PermissionState::Unavailable {
                reason: "installer identity or WinRT toast notifier unavailable",
            },
        }
    }

    /// Ok(Some(id)) = Show accepted (visibility remains OS policy); Ok(None) =
    /// disabled/unavailable rich route and caller may try its owned balloon floor.
    /// Representation or native Show errors are explicit, never silently dropped.
    pub(super) fn post(
        &self,
        notification: &Notification,
    ) -> Result<Option<NotificationId>, PlatformError> {
        // Construction legitimately precedes runtime installation; check at
        // post time. Bare services can still use the representable tray floor.
        if !self.dispatch_ready() {
            return Ok(None);
        }
        #[cfg(any(test, feature = "__test-support"))]
        NATIVE_POST_ENTRIES.fetch_add(1, Ordering::Relaxed);
        let notifier = match self.notifier() {
            Ok(value) => value,
            Err(_) => return Ok(None),
        };
        match notifier.Setting() {
            Ok(NotificationSetting::Enabled) => {}
            Ok(_) | Err(_) => return Ok(None),
        }
        if self.posts.borrow().len() >= 1024 {
            return Err(unsupported("notification-active-limit"));
        }
        let token = next()?;
        let document = XmlDocument::new().map_err(|_| unsupported("notification-xml-runtime"))?;
        document
            .LoadXml(&HSTRING::from(windows_toast_policy::xml(
                notification,
                token,
            )?))
            .map_err(|_| unsupported("notification-xml-rejected"))?;
        let toast = ToastNotification::CreateToastNotification(&document)
            .map_err(|_| unsupported("notification-toast-create"))?;
        let id = NotificationId::new(format!("win-toast:{}:{token}", std::process::id()));
        let mut live = LiveToast {
            notifier,
            toast,
            activated: None,
            dismissed: None,
            failed: None,
        };
        let generation = self.generation;
        live.activated = Some(
            live.toast
                .Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                    move |_, args| {
                        callback_result(|| {
                            let arguments = args
                                .as_ref()
                                .and_then(|args| args.cast::<ToastActivatedEventArgs>().ok())
                                .and_then(|args| args.Arguments().ok())
                                .map(|value| value.to_string());
                            if let Some(arguments) = arguments {
                                openapp_async::main_thread_post(move || {
                                    deliver(generation, token, Delivery::Activated(arguments))
                                });
                            }
                        })
                    },
                ))
                .map_err(|_| unsupported("notification-activation-registration"))?,
        );
        live.dismissed = Some(
            live.toast
                .Dismissed(&TypedEventHandler::<
                    ToastNotification,
                    ToastDismissedEventArgs,
                >::new(move |_, args| {
                    callback_result(|| {
                        let reason = args
                            .as_ref()
                            .and_then(|args| args.Reason().ok())
                            .map(|reason| format!("dismissed: {reason:?}"))
                            .unwrap_or_else(|| "dismissed: no reason".into());
                        openapp_async::main_thread_post(move || {
                            deliver(generation, token, Delivery::Finished(reason))
                        });
                    })
                }))
                .map_err(|_| unsupported("notification-dismiss-registration"))?,
        );
        live.failed = Some(
            live.toast
                .Failed(
                    &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(
                        move |_, args| {
                            callback_result(|| {
                                let reason = args
                                    .as_ref()
                                    .and_then(|args| args.ErrorCode().ok())
                                    .map(|error| format!("failed: {error:?}"))
                                    .unwrap_or_else(|| "failed: no error code".into());
                                openapp_async::main_thread_post(move || {
                                    deliver(generation, token, Delivery::Finished(reason))
                                });
                            })
                        },
                    ),
                )
                .map_err(|_| unsupported("notification-failure-registration"))?,
        );
        let toast = live.toast.clone();
        let notifier = live.notifier.clone();
        self.posts.borrow_mut().insert(token, live);
        self.actions
            .borrow_mut()
            .insert(token, id.clone(), notification);
        if let Err(error) = notifier.Show(&toast) {
            self.posts.borrow_mut().remove(&token);
            self.actions.borrow_mut().remove(token);
            log::warn!("Windows toast Show rejected: {error}");
            return Err(unsupported("notification-toast-show"));
        }
        Ok(Some(id))
    }

    pub(super) fn cancel(&self, id: &NotificationId) -> bool {
        let token = self.actions.borrow().token(id);
        if let Some(token) = token {
            self.actions.borrow_mut().remove(token);
        }
        let record = token.and_then(|token| self.posts.borrow_mut().remove(&token));
        let removed = record.is_some();
        drop(record);
        removed
    }

    fn dispatch_ready(&self) -> bool {
        let current = std::thread::current().id();
        debug_assert_eq!(
            self.owner_thread, current,
            "toast service used off its construction thread"
        );
        windows_toast_policy::dispatch_if_ready(
            self.owner_thread,
            current,
            openapp_async::spawner_installed(),
            || (),
        )
        .is_some()
    }
}

fn callback_result(work: impl FnOnce()) -> windows::core::Result<()> {
    if windows_toast_policy::callback_boundary(work) {
        Ok(())
    } else {
        Err(windows::core::Error::from_hresult(windows::core::HRESULT(
            0x80004005u32 as i32,
        )))
    }
}

impl Drop for ToastOwner {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // The weak ledger may have gone before a graph-held owner. Missing
        // TLS means no future delivery can resolve it; owned posts still clean up.
        let registration = OWNERS.try_with(|owners| owners.borrow_mut().remove(&self.generation));
        drop(registration); // Release the ledger borrow before any owned cleanup.
                            // LiveToast fields revoke events and hide only this owner's posts.
        self.posts.get_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    #[test]
    fn owner_drop_survives_ledger_destroyed_before_last_owner() {
        const CHILD: &str = "OPENAPP_TEST_TOAST_TLS_DROP_CHILD_V1";
        if std::env::var_os(CHILD).as_deref() != Some(std::ffi::OsStr::new("owned-single-case")) {
            // Signals has process-global affinity. Give this teardown witness its
            // own exact-case process, as the existing bare-service witness does.
            use std::os::windows::process::CommandExt;
            let name = concat!(
                module_path!(),
                "::owner_drop_survives_ledger_destroyed_before_last_owner"
            );
            let selector = name.split_once("::").expect("crate-qualified test name").1;
            let mut child = std::process::Command::new(
                std::env::current_exe().expect("existing libtest binary"),
            )
            .args(["--exact", selector, "--nocapture", "--test-threads=1"])
            .env(CHILD, "owned-single-case")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .creation_flags(0x08000000)
            .spawn()
            .expect("owned exact-case helper");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(20))
                    }
                    other => {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("owned teardown helper timeout/poll failure: {other:?}");
                    }
                }
            }
            let output = child.wait_with_output().expect("owned helper reaped");
            assert!(
                output.status.success(),
                "stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("OWNED_TOAST_TLS_DROP_V1_PASS"),
                "exact selector must execute the witness, not zero tests"
            );
            return;
        }

        struct LateOwner {
            owner: Option<Rc<ToastOwner>>,
            ledger_dead: Arc<AtomicBool>,
            completed: Arc<AtomicBool>,
        }
        impl Drop for LateOwner {
            #[cfg_attr(debug_assertions, inline(never))]
            fn drop(&mut self) {
                self.ledger_dead
                    .store(OWNERS.try_with(|_| ()).is_err(), Ordering::SeqCst);
                drop(self.owner.take()); // Real ToastOwner Drop; posts are empty: no WinRT work.
                self.completed.store(true, Ordering::SeqCst);
            }
        }
        thread_local! {
            static LATE_OWNER: RefCell<Option<LateOwner>> = const { RefCell::new(None) };
        }
        let dead = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));
        let (d, c) = (dead.clone(), completed.clone());
        std::thread::spawn(move || {
            LATE_OWNER.with(|slot| assert!(slot.borrow().is_none()));
            let owner = ToastOwner::new(Signal::new(None)).expect("unexhausted task generation");
            OWNERS.with(|ledger| assert!(ledger.borrow().contains_key(&owner.generation)));
            LATE_OWNER.with(|slot| {
                *slot.borrow_mut() = Some(LateOwner {
                    owner: Some(owner),
                    ledger_dead: d,
                    completed: c,
                })
            });
        })
        .join()
        .expect("production ToastOwner must survive destroyed OWNERS");
        assert!(
            dead.load(Ordering::SeqCst),
            "false-green: ledger must be destroyed before owner Drop"
        );
        assert!(completed.load(Ordering::SeqCst));
        println!("OWNED_TOAST_TLS_DROP_V1_PASS");
    }
}
