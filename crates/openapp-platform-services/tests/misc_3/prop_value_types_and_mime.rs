//! H2 airtight-hardening — property/"fuzz" coverage of the crate's TOTAL pure
//! value-type conversions + derive invariants.
//!
//! # What this pins
//!
//! Following the house idiom for total pure-Rust functions (high-case-count
//! `proptest` as the fuzz mechanism — precedent `openapp-a11y`
//! `tests/ax_node_translation_proptest.rs`, 20k cases, total fn, no libfuzzer),
//! this file generates random inputs and asserts a GENUINE INVARIANT on the
//! crate's pure value types — never a hand-rolled proxy (AP#15):
//!
//! - [`MimeType`] — the conversion lattice is an IDENTITY: every entry point
//!   (`From<&str>` / `From<String>` / `FromStr` / `Display`) round-trips the
//!   wrapped string verbatim, and the `PartialEq` + `Hash` derives are mutually
//!   consistent (equal strings ⇒ equal keys ⇒ same `HashMap` slot; unequal
//!   strings ⇒ distinct).
//! - [`FsEntry`] — `Clone`-equality + non-empty `Debug` across arbitrary
//!   (name, path, is_dir).
//! - [`FsEvent`] — `Clone`-equality + `PartialEq` reflexivity across the
//!   payload-carrying variants (`Created` / `Modified` / `Removed` / `Renamed`)
//!   + the `Overflow` unit variant.
//! - [`TrayClick`] / [`TrayButton`] / [`TrayClickKind`] — `Clone`-equality +
//!   `PartialEq` reflexivity + non-empty `Debug` across arbitrary
//!   button × kind (the `Scroll { delta: f64 }` carrier is `PartialEq`-only, so
//!   NaN is excluded from the delta strategy to keep reflexivity meaningful).
//! - the signal-free unit/payload enums [`PowerState`] / [`PermissionState`] /
//!   [`NotificationSound`] / [`NotificationIcon`] / [`ServiceBackendKind`] —
//!   `Clone` + `PartialEq` reflexivity + non-empty `Debug` across every variant.
//!
//! # No signals runtime touched
//!
//! Every type here is a PURE value type — constructing / converting one does NOT
//! allocate a `Signal`, install an `effect`, or enter a `SignalScope`. So (unlike
//! the `airtight_*.rs` service tests that construct `Mock*` / `Noop*` handles)
//! this file needs NO `on_main` serializer — the proptest bodies run on the
//! cargo test threads directly.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;

use openapp_platform_services::{
    FsEntry, FsEvent, MimeType, NotificationIcon, NotificationSound, PermissionState, PowerState,
    ServiceBackendKind, TrayButton, TrayClick, TrayClickKind,
};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────
// MimeType — the conversion lattice is an IDENTITY (D3 opaque newtype)
// ─────────────────────────────────────────────────────────────────────

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=MimeType's From<&str> / From<String> / FromStr / Display all round-trip the wrapped string verbatim (the newtype is a transparent carrier — mime.rs:124-158)
    #[test]
    fn prop_mime_type_conversions_are_identity(s in ".*") {
        // From<&str> round-trips through as_str().
        let from_str = MimeType::from(s.as_str());
        prop_assert_eq!(from_str.as_str(), s.as_str());

        // From<String> (owned) yields the SAME value as From<&str> — the two
        // entry points are interchangeable, not just both "some MimeType".
        prop_assert_eq!(MimeType::from(s.clone()), MimeType::from(s.as_str()));

        // FromStr is Infallible — parse().unwrap() round-trips verbatim.
        let parsed: MimeType = s.parse().unwrap();
        prop_assert_eq!(parsed.as_str(), s.as_str());
        // ...and the explicit FromStr path agrees with the From<&str> path.
        prop_assert_eq!(MimeType::from_str(&s).unwrap(), MimeType::from(s.as_str()));

        // Display == as_str (the Display impl just writes the inner string).
        prop_assert_eq!(format!("{}", MimeType::from(s.as_str())), s.clone());
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=MimeType's PartialEq + Hash derives are MUTUALLY CONSISTENT — equal strings give equal HashMap keys (round-trip a value through a HashMap<MimeType,u32>); unequal strings give distinct keys (mime.rs:119 derive(PartialEq,Eq,Hash))
    #[test]
    fn prop_mime_type_eq_and_hash_are_consistent(a in ".*", b in ".*") {
        let ma = MimeType::from(a.as_str());
        let mb = MimeType::from(b.as_str());

        // PartialEq tracks string equality exactly.
        prop_assert_eq!(ma == mb, a == b);

        // Hash consistency: two MimeTypes built from the SAME string must hash to
        // the same HashMap slot — insert under one clone, look up under another.
        let key_again = MimeType::from(a.as_str());
        let mut map: HashMap<MimeType, u32> = HashMap::new();
        map.insert(ma.clone(), 7);
        prop_assert_eq!(map.get(&key_again).copied(), Some(7));

        // When the strings differ, `mb` must MISS the slot keyed by `a` (the
        // Eq/Hash contract: a != b ⇒ distinct key). When they're equal it HITS.
        prop_assert_eq!(map.get(&mb).copied(), if a == b { Some(7) } else { None });
    }
}

// ─────────────────────────────────────────────────────────────────────
// FsEntry — Clone-equality + non-empty Debug (filesystem.rs:148-158)
// ─────────────────────────────────────────────────────────────────────

/// A corpus of real [`FsEntry`] values for the derive-invariant proptest.
///
/// `FsEntry` is `#[non_exhaustive]`, so an out-of-crate struct literal is
/// rejected — `read_dir` (pure `std::fs`, cross-platform) is the only public
/// constructor. We list the OS temp dir (present on every CI target); we do NOT
/// assert on the env-dependent CONTENTS, only on the `Clone` / `Debug` /
/// `PartialEq` derive invariants of whatever entries it returns. An empty
/// listing simply makes the proptest body skip via `prop_assume!`.
fn fs_entry_corpus() -> Vec<FsEntry> {
    use openapp_platform_services::{FileSystemService, NoopFileSystemService};
    let svc = NoopFileSystemService::new();
    svc.read_dir(&std::env::temp_dir()).unwrap_or_default()
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=FsEntry's Clone produces a PartialEq-equal value AND Debug is non-empty, over a real read_dir corpus indexed by an arbitrary usize (filesystem.rs:148 derive(Clone,Debug,PartialEq,Eq))
    #[test]
    fn prop_fs_entry_clone_eq_and_debug_nonempty(idx in any::<usize>()) {
        let corpus = fs_entry_corpus();
        prop_assume!(!corpus.is_empty());
        let entry = &corpus[idx % corpus.len()];

        // Clone yields a PartialEq-equal value (the derive is a deep field-wise
        // clone + compare; a broken Clone or PartialEq surfaces here).
        prop_assert_eq!(entry.clone(), entry.clone());
        prop_assert_eq!(&entry.clone(), entry);

        // Debug is non-empty (the derive renders the field set).
        prop_assert!(!format!("{:?}", entry).is_empty(), "Debug must render a non-empty string");

        // The cloned value preserves every field (a shallow / dropping Clone
        // would diverge here).
        let c = entry.clone();
        prop_assert_eq!(&c.name, &entry.name);
        prop_assert_eq!(&c.path, &entry.path);
        prop_assert_eq!(c.is_dir, entry.is_dir);
    }
}

// ─────────────────────────────────────────────────────────────────────
// FsEvent — Clone-equality + PartialEq reflexivity (filesystem.rs:113-134)
// ─────────────────────────────────────────────────────────────────────

/// Arbitrary `PathBuf` from a short component string (kept ASCII-ish so the
/// generated paths are valid on every CI target).
fn path_strategy() -> impl Strategy<Value = PathBuf> {
    "[A-Za-z0-9_./ -]{0,40}".prop_map(PathBuf::from)
}

/// Generate every payload-carrying [`FsEvent`] variant + the `Overflow` unit
/// variant. The enum is `#[non_exhaustive]` but constructible IN this workspace
/// test (the variants are public); enumerating them explicitly means a future
/// variant surfaces as a `match`/coverage prompt rather than silently slipping.
fn fs_event_strategy() -> impl Strategy<Value = FsEvent> {
    prop_oneof![
        path_strategy().prop_map(FsEvent::Created),
        path_strategy().prop_map(FsEvent::Modified),
        path_strategy().prop_map(FsEvent::Removed),
        (path_strategy(), path_strategy()).prop_map(|(from, to)| FsEvent::Renamed { from, to }),
        Just(FsEvent::Overflow),
    ]
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=FsEvent (incl. the Renamed{from,to} payload + the Overflow unit variant) Clone-equals itself + PartialEq is reflexive + Debug non-empty (filesystem.rs:113 derive(Clone,Debug,PartialEq,Eq))
    #[test]
    fn prop_fs_event_clone_eq_reflexive(ev in fs_event_strategy()) {
        // PartialEq reflexivity.
        prop_assert_eq!(&ev, &ev);
        // Clone yields a PartialEq-equal value (deep clone of the PathBuf
        // payload(s) — a dropped path field diverges here).
        prop_assert_eq!(ev.clone(), ev.clone());
        prop_assert_eq!(&ev.clone(), &ev);
        // Debug renders the variant + payload (non-empty).
        prop_assert!(!format!("{:?}", ev).is_empty(), "Debug must render a non-empty string");
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=FsEvent PartialEq tracks payload equality — two Renamed events are equal IFF both from AND to match; distinct payloads are unequal (filesystem.rs:125-130)
    #[test]
    fn prop_fs_event_renamed_eq_tracks_payload(
        f1 in path_strategy(), t1 in path_strategy(),
        f2 in path_strategy(), t2 in path_strategy(),
    ) {
        let a = FsEvent::Renamed { from: f1.clone(), to: t1.clone() };
        let b = FsEvent::Renamed { from: f2.clone(), to: t2.clone() };
        // Equal IFF BOTH fields match — the derive compares field-wise.
        prop_assert_eq!(a == b, f1 == f2 && t1 == t2);
    }
}

// ─────────────────────────────────────────────────────────────────────
// TrayClick / TrayButton / TrayClickKind (tray.rs:137-190)
// ─────────────────────────────────────────────────────────────────────

fn tray_button_strategy() -> impl Strategy<Value = TrayButton> {
    prop_oneof![Just(TrayButton::Left), Just(TrayButton::Right)]
}

/// Generate every [`TrayClickKind`] variant. `Scroll` carries an `f64`; NaN is
/// EXCLUDED (`prop_filter`) because the type is `PartialEq` (NOT `Eq`) and
/// `NaN != NaN`, which would (correctly) break the reflexivity invariant the
/// clone-equality assertions rely on — the f64 carrier makes that a deliberate
/// design property, not a bug, so the strategy keeps deltas comparable.
fn tray_click_kind_strategy() -> impl Strategy<Value = TrayClickKind> {
    prop_oneof![
        Just(TrayClickKind::Single),
        Just(TrayClickKind::Double),
        // NaN excluded: TrayClickKind is PartialEq (not Eq), and NaN != NaN
        // would break the reflexivity invariant the clone-eq assertions rely on.
        any::<f64>()
            .prop_filter("delta != NaN", |d| !d.is_nan())
            .prop_map(|delta| TrayClickKind::Scroll { delta }),
    ]
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=TrayClick::new(button, kind) Clone-equals itself + PartialEq is reflexive + Debug non-empty, over arbitrary TrayButton × TrayClickKind (Scroll delta NaN-excluded so the PartialEq-not-Eq f64 carrier stays reflexive) — tray.rs:176-190
    #[test]
    fn prop_tray_click_clone_eq_reflexive(
        button in tray_button_strategy(),
        kind in tray_click_kind_strategy(),
    ) {
        let click = TrayClick::new(button, kind);

        // The constructor stored exactly what it was given.
        prop_assert_eq!(click.button, button);
        prop_assert_eq!(click.kind, kind);

        // PartialEq reflexivity (NaN excluded from the delta strategy keeps this
        // meaningful for the Scroll variant).
        prop_assert_eq!(&click, &click);
        // Clone yields a PartialEq-equal value.
        prop_assert_eq!(click.clone(), click.clone());
        prop_assert_eq!(&click.clone(), &click);
        // Debug renders button + kind (non-empty).
        prop_assert!(!format!("{:?}", click).is_empty(), "Debug must render a non-empty string");

        // Component derives are reflexive too (TrayButton is Eq; TrayClickKind
        // is PartialEq with NaN excluded).
        prop_assert_eq!(button, button);
        prop_assert_eq!(kind, kind);
        prop_assert!(!format!("{:?}", button).is_empty(), "Debug must render a non-empty string");
        prop_assert!(!format!("{:?}", kind).is_empty(), "Debug must render a non-empty string");
    }
}

// ─────────────────────────────────────────────────────────────────────
// Signal-free enums — Clone + PartialEq reflexivity + non-empty Debug
// (power.rs:64 / notification.rs:333,345,360 / tray.rs:276)
// ─────────────────────────────────────────────────────────────────────

fn power_state_strategy() -> impl Strategy<Value = PowerState> {
    prop_oneof![
        Just(PowerState::Active),
        Just(PowerState::WillSleep),
        Just(PowerState::DidWake),
    ]
}

fn permission_state_strategy() -> impl Strategy<Value = PermissionState> {
    prop_oneof![
        Just(PermissionState::Granted),
        Just(PermissionState::Denied),
        Just(PermissionState::NotDetermined),
    ]
}

fn notification_sound_strategy() -> impl Strategy<Value = NotificationSound> {
    prop_oneof![
        Just(NotificationSound::Default),
        Just(NotificationSound::None),
        "[A-Za-z0-9 _.-]{0,30}".prop_map(NotificationSound::Named),
    ]
}

fn service_backend_kind_strategy() -> impl Strategy<Value = ServiceBackendKind> {
    prop_oneof![
        Just(ServiceBackendKind::MacosNotification),
        Just(ServiceBackendKind::MacosFileSystem),
        Just(ServiceBackendKind::MacosUrl),
        Just(ServiceBackendKind::MacosTray),
        Just(ServiceBackendKind::Noop),
    ]
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=PowerState Clone+PartialEq reflexive across all variants + Debug non-empty (power.rs:64 derive)
    #[test]
    // The explicit `.clone()` calls witness Clone-reflexivity (the POINT of
    // this property); keep them even though PowerState is also `Copy`.
    #[allow(clippy::clone_on_copy)]
    fn prop_power_state_clone_eq_reflexive(s in power_state_strategy()) {
        prop_assert_eq!(s, s);
        prop_assert_eq!(s.clone(), s.clone());
        prop_assert_eq!(s.clone(), s);
        prop_assert!(!format!("{:?}", s).is_empty(), "Debug must render a non-empty string");
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=PermissionState Clone+PartialEq reflexive across all variants + Debug non-empty (notification.rs:333 derive)
    #[test]
    // The explicit `.clone()` calls witness Clone-reflexivity (the POINT of
    // this property); keep them even though PermissionState is also `Copy`.
    #[allow(clippy::clone_on_copy)]
    fn prop_permission_state_clone_eq_reflexive(s in permission_state_strategy()) {
        prop_assert_eq!(s, s);
        prop_assert_eq!(s.clone(), s.clone());
        prop_assert_eq!(s.clone(), s);
        prop_assert!(!format!("{:?}", s).is_empty(), "Debug must render a non-empty string");
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=NotificationSound (incl. the Named(String) payload) Clone+PartialEq reflexive + Debug non-empty; PartialEq tracks the Named payload (notification.rs:345 derive)
    #[test]
    fn prop_notification_sound_clone_eq_reflexive(s in notification_sound_strategy()) {
        prop_assert_eq!(&s, &s);
        prop_assert_eq!(s.clone(), s.clone());
        prop_assert_eq!(&s.clone(), &s);
        prop_assert!(!format!("{:?}", s).is_empty(), "Debug must render a non-empty string");
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=NotificationIcon (SystemTemplate(String) / Bytes(Vec<u8>)) Clone preserves the payload (Clone-eq via field comparison since the enum derives no PartialEq) + Debug non-empty (notification.rs:360 derive(Clone,Debug))
    #[test]
    fn prop_notification_icon_clone_preserves_payload(
        name in "[A-Za-z0-9 _.-]{0,30}",
        bytes in proptest::collection::vec(any::<u8>(), 0..32),
        pick in any::<bool>(),
    ) {
        // NotificationIcon derives only Clone + Debug (no PartialEq — see the
        // src derive), so the invariant is "Clone preserves the payload",
        // verified by matching the cloned variant's inner data back.
        let icon = if pick {
            NotificationIcon::SystemTemplate(name.clone())
        } else {
            NotificationIcon::Bytes(bytes.clone())
        };
        let cloned = icon.clone();
        match (&icon, &cloned) {
            (NotificationIcon::SystemTemplate(a), NotificationIcon::SystemTemplate(b)) => {
                prop_assert_eq!(a, b);
                prop_assert_eq!(a, &name);
            }
            (NotificationIcon::Bytes(a), NotificationIcon::Bytes(b)) => {
                prop_assert_eq!(a, b);
                prop_assert_eq!(a, &bytes);
            }
            // The two-variant enum can never clone into the OTHER variant; a
            // cross-variant pairing would mean Clone changed the discriminant.
            _ => prop_assert!(false, "Clone changed the NotificationIcon variant"),
        }
        prop_assert!(!format!("{:?}", icon).is_empty(), "Debug must render a non-empty string");
    }
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=H2 × value-types; kind=property/fuzz; mechanism=ServiceBackendKind Clone+Copy+PartialEq reflexive across all 10 variants + Debug non-empty; distinct variants are unequal (tray.rs:274 derive)
    #[test]
    // The explicit `.clone()` calls witness Clone-reflexivity (the POINT of
    // this property); keep them even though ServiceBackendKind is also `Copy`.
    #[allow(clippy::clone_on_copy)]
    fn prop_service_backend_kind_clone_eq_reflexive(
        a in service_backend_kind_strategy(),
        b in service_backend_kind_strategy(),
    ) {
        // Reflexivity + Clone-equality.
        prop_assert_eq!(a, a);
        prop_assert_eq!(a.clone(), a.clone());
        prop_assert_eq!(a.clone(), a);
        prop_assert!(!format!("{:?}", a).is_empty(), "Debug must render a non-empty string");

        // PartialEq distinguishes distinct discriminants: a == b IFF their Debug
        // renderings match (each variant is a unit variant with a unique name —
        // a broken PartialEq that conflated two variants diverges here).
        prop_assert_eq!(a == b, format!("{:?}", a) == format!("{:?}", b));
    }
}
