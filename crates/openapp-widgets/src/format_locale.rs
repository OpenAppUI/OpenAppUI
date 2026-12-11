//! Format-locale precedence and dependency tracking; strings locale is separate.
#[derive(Clone, Copy)]
pub(crate) enum ReadMode {
    Tracked,
    Untracked,
}
pub(crate) fn resolve(
    explicit: Option<&crate::Locale>,
    fallback: impl FnOnce() -> crate::Locale,
    mode: ReadMode,
) -> crate::Locale {
    if let Some(locale) = explicit {
        return locale.clone();
    }
    match openapp_i18n::format_locale_signal() {
        Some(signal) => match mode {
            ReadMode::Tracked => signal.get(),
            ReadMode::Untracked => signal.peek(),
        },
        None => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    #[test]
    fn explicit_and_command_reads_do_not_subscribe_and_stored_fallback_survives() {
        openapp_test_worker::on_main(|| {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut registry,
                openapp_i18n::__test_resets(),
            )
            .unwrap();
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .unwrap();
            let fallback = crate::Locale::from_bcp47("ar-EG");
            assert_eq!(
                resolve(None, || fallback.clone(), ReadMode::Untracked),
                fallback
            );
            {
                let service = openapp_i18n::install_locale_service(crate::Locale::EN_US);
                let tracked = Rc::new(Cell::new(0));
                let command = Rc::new(Cell::new(0));
                let pinned = Rc::new(Cell::new(0));
                let runs = tracked.clone();
                let _tracked = openapp_signals::guarded_effect(move || {
                    let _ = resolve(None, Default::default, ReadMode::Tracked);
                    runs.set(runs.get() + 1);
                });
                let runs = command.clone();
                let _command = openapp_signals::guarded_effect(move || {
                    let _ = resolve(None, Default::default, ReadMode::Untracked);
                    runs.set(runs.get() + 1);
                });
                let runs = pinned.clone();
                let _pinned = openapp_signals::guarded_effect(move || {
                    assert_eq!(
                        resolve(
                            Some(&crate::Locale::FR),
                            Default::default,
                            ReadMode::Tracked
                        ),
                        crate::Locale::FR
                    );
                    runs.set(runs.get() + 1);
                });
                openapp_signals::SignalRuntime::flush();
                let before = (tracked.get(), command.get(), pinned.get());
                service.set_locale(crate::Locale::FR);
                openapp_signals::SignalRuntime::flush();
                assert_eq!(tracked.get(), before.0 + 1);
                assert_eq!(command.get(), before.1);
                assert_eq!(pinned.get(), before.2);
                assert_eq!(
                    resolve(None, Default::default, ReadMode::Untracked),
                    crate::Locale::FR
                );
            }
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .unwrap();
        });
    }
}
