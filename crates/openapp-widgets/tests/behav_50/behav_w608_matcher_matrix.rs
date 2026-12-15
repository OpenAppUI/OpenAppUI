//! Explicit-platform controls share the actual platform matcher, not a local oracle.
use openapp_geo::Platform;
use openapp_platform::{Key, ModifierMatch, Modifiers, Shortcut};
const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Windows, Platform::Linux];
fn primary(platform: Platform) -> Modifiers {
    if platform == Platform::MacOs {
        Modifiers::CMD
    } else {
        Modifiers::CTRL
    }
}
fn other(platform: Platform) -> Modifiers {
    if platform == Platform::MacOs {
        Modifiers::CTRL
    } else {
        Modifiers::CMD
    }
}
fn chord(modifiers: Modifiers) -> Shortcut {
    Shortcut::new(modifiers, Key::Character("k".into()))
}
#[test]
fn exact_native_twin_and_all_equivalent_spellings_match_each_platform() {
    // This assignment proves the widget re-export is the identical enum.
    let mode: openapp_widget::ModifierMatch = ModifierMatch::Exact;
    for platform in PLATFORMS {
        let native = primary(platform) | Modifiers::ACCELERATOR;
        for wanted in [primary(platform), Modifiers::ACCELERATOR, native] {
            assert!(
                chord(wanted).matches(&Key::Character("K".into()), native, platform, mode),
                "{platform:?}: physical + virtual twin must match {wanted:?}"
            );
        }
    }
}
#[test]
fn exact_keeps_shift_alt_and_the_other_physical_primary_as_extra_bits() {
    for platform in PLATFORMS {
        let native = primary(platform) | Modifiers::ACCELERATOR;
        assert!(chord(Modifiers::ACCELERATOR).matches(
            &Key::Character("k".into()),
            native,
            platform,
            ModifierMatch::Exact
        ));
        for extra in [Modifiers::SHIFT, Modifiers::ALT, other(platform)] {
            assert!(
                !chord(Modifiers::ACCELERATOR).matches(
                    &Key::Character("k".into()),
                    native | extra,
                    platform,
                    ModifierMatch::Exact
                ),
                "{platform:?}: Exact dropped extra {extra:?}"
            );
        }
    }
}
#[test]
fn superset_requires_every_requested_bit_and_permits_unrequested_bits() {
    for platform in PLATFORMS {
        let wanted = Modifiers::ACCELERATOR | Modifiers::SHIFT | Modifiers::ALT;
        let native = primary(platform) | wanted;
        assert!(chord(wanted).matches(
            &Key::Character("k".into()),
            native | other(platform),
            platform,
            ModifierMatch::Superset
        ));
        for held in [
            primary(platform) | Modifiers::SHIFT,
            primary(platform) | Modifiers::ALT,
            Modifiers::SHIFT | Modifiers::ALT,
        ] {
            assert!(
                !chord(wanted).matches(
                    &Key::Character("k".into()),
                    held,
                    platform,
                    ModifierMatch::Superset
                ),
                "{platform:?}: Superset accepted missing requested bits in {held:?}"
            );
        }
    }
}
#[test]
fn unicode_character_case_folds_but_named_keys_keep_identity() {
    for platform in PLATFORMS {
        let native = primary(platform) | Modifiers::ACCELERATOR;
        assert!(
            Shortcut::new(Modifiers::ACCELERATOR, Key::Character("É".into())).matches(
                &Key::Character("é".into()),
                native,
                platform,
                ModifierMatch::Exact
            )
        );
        assert!(
            !Shortcut::new(Modifiers::ACCELERATOR, Key::ArrowLeft).matches(
                &Key::ArrowRight,
                native,
                platform,
                ModifierMatch::Exact
            )
        );
    }
}
#[test]
fn existing_exact_command_guard_allows_shift_but_rejects_alt_and_other_primary() {
    for platform in PLATFORMS {
        let native = primary(platform) | Modifiers::ACCELERATOR;
        assert!(native.is_accelerator_chord(platform));
        assert!((native | Modifiers::SHIFT).is_accelerator_chord(platform));
        assert!(!(native | Modifiers::ALT).is_accelerator_chord(platform));
        assert!(!(native | other(platform)).is_accelerator_chord(platform));
    }
}
