//! Native preference reads with WinRT activation deferred until the owner's STA.
//! Worker notifications carry plain snapshots through a bounded latest-value
//! queue; callbacks and reactive writes run only on their registration's owner.
use crate::accessibility::{sanitize_text_scale, AccessibilityPreferencesSnapshot as Snapshot};
use openapp_signals::EventSubscription;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use windows::core::{IInspectable, BOOL};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, SYS_COLOR_INDEX,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
use windows::UI::ViewManagement::UISettings;

type Callback = dyn Fn(Snapshot) + Send + Sync;
struct Delivery {
    callback: Box<Callback>,
    owner: std::thread::ThreadId,
    active: AtomicBool,
}
impl Delivery {
    fn deliver(&self, snapshot: Snapshot) {
        if self.active.load(Ordering::Acquire) && self.owner == std::thread::current().id() {
            (self.callback)(snapshot);
        }
    }
}
struct Pending {
    delivery: Arc<Delivery>,
    snapshot: Snapshot,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn enqueue(delivery: Arc<Delivery>, snapshot: Snapshot) {
    {
        let mut pending = PENDING.lock().unwrap();
        // Check under the queue lock so a detached old sender cannot overwrite
        // a new observer's pending value after replacement.
        if !delivery.active.load(Ordering::Acquire) {
            return;
        }
        *pending = Some(Pending { delivery, snapshot });
    }
    crate::wake_event_loop();
}
pub(crate) fn pump() {
    let pending = PENDING.lock().unwrap().take();
    if let Some(pending) = pending {
        if pending.delivery.owner == std::thread::current().id() {
            pending.delivery.deliver(pending.snapshot);
        } else if pending.delivery.active.load(Ordering::Acquire) {
            let mut slot = PENDING.lock().unwrap();
            if slot.is_none() {
                *slot = Some(pending);
            }
        }
    }
}

// Keep the native COLORREF encoding at this edge. The public carriers contain
// only RGB byte triples, and inactive/failed SPI reads never query the palette.
fn chosen_system_colors(
    active: bool,
    mut read: impl FnMut(SYS_COLOR_INDEX) -> u32,
) -> Option<[[u8; 3]; 6]> {
    if !active {
        return None;
    }
    Some(
        [
            COLOR_WINDOW,
            COLOR_WINDOWTEXT,
            COLOR_BTNFACE,
            COLOR_BTNTEXT,
            COLOR_HIGHLIGHT,
            COLOR_HIGHLIGHTTEXT,
        ]
        .map(|index| {
            let color = read(index);
            // GetSysColor returns 0x00BBGGRR, not an RGB-packed integer.
            [color as u8, (color >> 8) as u8, (color >> 16) as u8]
        }),
    )
}

fn read_with(settings: Option<&UISettings>) -> Snapshot {
    let mut snapshot = Snapshot::default();
    let mut contrast = HIGHCONTRASTW {
        cbSize: core::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut animation = BOOL(1);
    // SAFETY: both SPI queries write only into their valid local structures.
    // No OS preference is changed; failure leaves the documented defaults.
    unsafe {
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            snapshot.increase_contrast = (contrast.dwFlags & HCF_HIGHCONTRASTON).0 != 0;
        }
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animation as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            snapshot.reduce_motion = !animation.as_bool();
        }
    }
    snapshot.chosen_system_colors = chosen_system_colors(snapshot.increase_contrast, |index| {
        // SAFETY: these six documented indices query colors without changing OS state.
        unsafe { GetSysColor(index) }
    });
    if let Some(settings) = settings {
        snapshot.text_scale = settings
            .TextScaleFactor()
            .map(sanitize_text_scale)
            .unwrap_or(1.0);
        snapshot.reduce_transparency = settings
            .AdvancedEffectsEnabled()
            .map(|enabled| !enabled)
            .unwrap_or(false);
    }
    snapshot
}
pub(crate) fn read_current() -> Snapshot {
    // A seed read can precede run_app. Do not initialize WinRT/COM first in
    // an incompatible apartment; the startup hook refreshes after STA setup.
    let settings = if super::com::current_apartment() == Some(super::com::ApartmentKind::Sta) {
        UISettings::new().ok()
    } else {
        None
    };
    read_with(settings.as_ref())
}

struct Observer {
    delivery: Arc<Delivery>,
    settings: Option<UISettings>,
    scale_token: Option<i64>,
    effects_token: Option<i64>,
    _setting_changes: EventSubscription,
}
impl Observer {
    fn bind(&mut self) {
        if self.settings.is_some()
            || super::com::current_apartment() != Some(super::com::ApartmentKind::Sta)
        {
            return;
        }
        let Ok(settings) = UISettings::new() else {
            log::warn!(
                "Windows UISettings unavailable; preference observer retains SPI notifications"
            );
            return;
        };
        let weak = Arc::downgrade(&self.delivery);
        let scale = TypedEventHandler::<UISettings, IInspectable>::new(move |sender, _| {
            if let Some(delivery) = weak.upgrade() {
                enqueue(delivery, read_with(sender.as_ref()));
            }
            Ok(())
        });
        self.scale_token = settings.TextScaleFactorChanged(&scale).ok();
        let weak = Arc::downgrade(&self.delivery);
        let effects = TypedEventHandler::<UISettings, IInspectable>::new(move |sender, _| {
            if let Some(delivery) = weak.upgrade() {
                enqueue(delivery, read_with(sender.as_ref()));
            }
            Ok(())
        });
        self.effects_token = settings.AdvancedEffectsEnabledChanged(&effects).ok();
        self.settings = Some(settings);
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        self.delivery.active.store(false, Ordering::Release);
        if let Some(settings) = &self.settings {
            if let Some(token) = self.scale_token {
                let _ = settings.RemoveTextScaleFactorChanged(token);
            }
            if let Some(token) = self.effects_token {
                let _ = settings.RemoveAdvancedEffectsEnabledChanged(token);
            }
        }
    }
}
thread_local! {
    static OBSERVER: std::cell::RefCell<Option<Observer>> = const { std::cell::RefCell::new(None) };
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn install_change_observer(callback: Box<Callback>) {
    uninstall_change_observers();
    let delivery = Arc::new(Delivery {
        callback,
        owner: std::thread::current().id(),
        active: AtomicBool::new(true),
    });
    let weak = Arc::downgrade(&delivery);
    let subscription = super::message_window::setting_changes().subscribe(move |_| {
        if let Some(delivery) = weak.upgrade() {
            delivery.deliver(read_current());
        }
    });
    let mut observer = Observer {
        delivery,
        settings: None,
        scale_token: None,
        effects_token: None,
        _setting_changes: subscription,
    };
    observer.bind();
    OBSERVER.with(|slot| *slot.borrow_mut() = Some(observer));
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn uninstall_change_observers() {
    let observer = OBSERVER.with(|slot| slot.borrow_mut().take());
    drop(observer);
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn refresh() {
    let delivery = OBSERVER.with(|slot| slot.borrow().as_ref().map(|o| o.delivery.clone()));
    if let Some(delivery) = delivery {
        delivery.deliver(read_current());
    }
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn on_main_sta_ready() {
    OBSERVER.with(|slot| {
        if let Some(observer) = slot.borrow_mut().as_mut() {
            observer.bind();
        }
    });
    // Deliver outside the registry borrow: callbacks may replace/uninstall.
    refresh();
}
#[cfg(feature = "__test-support")]
pub(crate) fn observer_live_for_test() -> bool {
    OBSERVER.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|o| o.scale_token.is_some() && o.effects_token.is_some())
    })
}
#[cfg(feature = "__test-support")]
pub(crate) fn queue_snapshot_for_test(snapshot: Snapshot) {
    let delivery = OBSERVER.with(|slot| {
        slot.borrow()
            .as_ref()
            .expect("installed observer")
            .delivery
            .clone()
    });
    std::thread::spawn(move || enqueue(delivery, snapshot))
        .join()
        .unwrap();
}

#[cfg(test)]
mod chosen_system_color_tests {
    use super::*;

    #[test]
    fn inactive_high_contrast_does_not_read_system_colors() {
        assert_eq!(
            chosen_system_colors(false, |_| panic!("inactive palette queried")),
            None
        );
    }

    #[test]
    fn active_palette_queries_six_ordered_indices_and_decodes_bgr() {
        let mut indices = Vec::new();
        let colors = chosen_system_colors(true, |index| {
            indices.push(index);
            0x0073_4521
        });
        assert_eq!(
            indices,
            [
                COLOR_WINDOW,
                COLOR_WINDOWTEXT,
                COLOR_BTNFACE,
                COLOR_BTNTEXT,
                COLOR_HIGHLIGHT,
                COLOR_HIGHLIGHTTEXT
            ]
        );
        assert_eq!(colors, Some([[0x21, 0x45, 0x73]; 6]));
    }
}
