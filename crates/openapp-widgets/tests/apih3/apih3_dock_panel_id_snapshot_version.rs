//! **Audit decision 12: the dock panel key is a named newtype, and a dock
//! layout blob from another format version is a typed outcome.**
//!
//! `DockPanelId` is the key a saved dock layout is persisted under, and
//! `LayoutSnapshot` blobs outlive the binary that wrote them. Three witnesses:
//!
//! - **(a) Old blobs still decode, byte for byte.** `TODAY` is the blob the
//!   encoder wrote before the newtype (captured from `DockPanelId = u64` with
//!   the ids below as raw `u64`s). It decodes, re-encodes to the same bytes,
//!   restores the tree an app builds with `DockPanelId::named`, and that tree
//!   encodes to the same bytes. The persisted encoding did not move.
//! - **(b) An unknown version is reported, not swallowed.** The same blob with
//!   version byte 2 yields `LayoutSnapshotError::Unsupported { found: 2,
//!   supported: 1 }` and one `dock::snapshot_unsupported` trace event.
//! - **(c) No bare `u64` becomes a `DockPanelId` outside the crate.** Source
//!   presence over `crates/openapp-widgets/src`: no `type DockPanelId` alias,
//!   the newtype's one field is not `pub`, no `From<integer>` impl, and no `pub`
//!   inherent fn on `DockPanelId` takes an integer. An app names a panel; the
//!   number is the framework's encoding.
#![forbid(unsafe_code)]

use openapp_widgets::{
    DockAxis, DockLayout, DockNode, DockPanelId, LayoutSnapshot, LayoutSnapshotError,
};

/// The pre-newtype encoding of `Split(H) [ Leaf(navigator) 0.25,
/// Float { inspector, (12, 34, 56, 78), base: Leaf(editor) } 0.75 ]`, with each
/// id the FNV-1a 64 hash of its name (`DockPanelId::named`'s encoding).
const TODAY: [u8; 62] = [
    0x4f, 0x41, 0x44, 0x4b, 0x01, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x3e, 0x00,
    0x9e, 0x7d, 0xaf, 0x03, 0x40, 0xf5, 0x70, 0x11, 0x00, 0x00, 0x40, 0x3f, 0x03, 0xce, 0x90, 0x44,
    0xc4, 0x37, 0x22, 0xc9, 0x0c, 0x00, 0x00, 0x40, 0x41, 0x00, 0x00, 0x08, 0x42, 0x00, 0x00, 0x60,
    0x42, 0x00, 0x00, 0x9c, 0x42, 0x00, 0x98, 0xa8, 0x9c, 0x32, 0x84, 0xc2, 0xf2, 0xbe,
];

const NAVIGATOR: DockPanelId = DockPanelId::named("navigator");
const INSPECTOR: DockPanelId = DockPanelId::named("inspector");
const EDITOR: DockPanelId = DockPanelId::named("editor");

fn the_tree() -> DockLayout {
    DockLayout::Split {
        axis: DockAxis::Horizontal,
        children: vec![
            DockNode::new(DockLayout::leaf(NAVIGATOR), 0.25),
            DockNode::new(
                DockLayout::Float {
                    panel: INSPECTOR,
                    rect: openapp_geo::space::Rect::new(12.0, 34.0, 56.0, 78.0),
                    base: Box::new(DockLayout::leaf(EDITOR)),
                },
                0.75,
            ),
        ],
    }
}

#[test]
fn a_snapshot_encoded_before_the_newtype_decodes_byte_for_byte() {
    let snap = LayoutSnapshot::from_bytes(&TODAY).expect("a pre-newtype blob must still decode");
    assert_eq!(
        snap.to_bytes(),
        TODAY,
        "re-encoding an old blob must give the same bytes"
    );
    assert_eq!(
        DockLayout::restore(&snap),
        the_tree(),
        "the old blob restores the tree an app now builds from panel names"
    );
    assert_eq!(
        the_tree().to_snapshot().to_bytes(),
        TODAY,
        "a tree keyed by DockPanelId::named encodes to the pre-newtype bytes"
    );
}

#[test]
fn a_version_2_blob_is_a_typed_unsupported_outcome_and_a_trace_event() {
    crate::common::on_main(|| {
        let mut blob = TODAY.to_vec();
        blob[4] = 2;
        let mut trace = openapp_trace::TestSubscriber::install();
        trace.subscriber_mut().drain();
        let got = LayoutSnapshot::from_bytes(&blob);
        match got {
            Err(LayoutSnapshotError::Unsupported {
                found: 2,
                supported: 1,
                ..
            }) => {}
            other => panic!(
                "a version-2 blob must be Unsupported {{ found: 2, supported: 1 }}, got {other:?}"
            ),
        }
        let events = trace.subscriber().find(
            "dock::snapshot_unsupported",
            &[
                ("found", openapp_trace::OwnedFieldValue::U64(2)),
                ("supported", openapp_trace::OwnedFieldValue::U64(1)),
            ],
        );
        assert_eq!(
            events.len(),
            1,
            "one dock::snapshot_unsupported event per refused blob"
        );
        // A corrupt blob is a different outcome: not a version question at all.
        let mut corrupt = TODAY.to_vec();
        corrupt[0] = b'Z';
        assert!(matches!(
            LayoutSnapshot::from_bytes(&corrupt),
            Err(LayoutSnapshotError::Malformed)
        ));
        let err = LayoutSnapshot::from_bytes(&blob).unwrap_err();
        let shown = err.to_string();
        assert!(
            shown.contains('2') && shown.contains('1'),
            "Display names both versions: {shown}"
        );
        let _: &dyn std::error::Error = &err;
    });
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn names_dock_panel_id(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "DockPanelId"))
}

fn is_integer(ty: &syn::Type) -> bool {
    const INTS: [&str; 12] = [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
    ];
    matches!(ty, syn::Type::Path(p) if p.path.get_ident().is_some_and(|i| INTS.iter().any(|n| i == n)))
}

#[test]
fn dock_panel_id_is_not_constructible_from_a_bare_integer_outside_the_crate() {
    let mut files = Vec::new();
    rust_files(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let mut findings = Vec::new();
    let mut newtype_seen = false;
    for path in files {
        let src = std::fs::read_to_string(&path).expect("readable source");
        let file = syn::parse_file(&src).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let at = path.display().to_string();
        let mut items: Vec<&syn::Item> = file.items.iter().collect();
        while let Some(item) = items.pop() {
            match item {
                syn::Item::Mod(m) => items.extend(m.content.iter().flat_map(|(_, i)| i.iter())),
                syn::Item::Type(t) if t.ident == "DockPanelId" => {
                    findings.push(format!(
                        "{at}: `type DockPanelId = …` is an alias anyone can build"
                    ));
                }
                syn::Item::Struct(s) if s.ident == "DockPanelId" => {
                    newtype_seen = true;
                    for f in &s.fields {
                        if matches!(f.vis, syn::Visibility::Public(_)) {
                            findings.push(format!("{at}: DockPanelId's field is `pub`"));
                        }
                    }
                }
                syn::Item::Impl(i) if names_dock_panel_id(&i.self_ty) => {
                    if let Some((_, trait_path, _)) = &i.trait_ {
                        let last = trait_path.segments.last().expect("trait path");
                        if last.ident == "From" {
                            if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                                if args.args.iter().any(
                                    |a| matches!(a, syn::GenericArgument::Type(t) if is_integer(t)),
                                ) {
                                    findings.push(format!(
                                        "{at}: `impl From<integer> for DockPanelId`"
                                    ));
                                }
                            }
                        }
                        continue;
                    }
                    for member in &i.items {
                        let syn::ImplItem::Fn(f) = member else {
                            continue;
                        };
                        if !matches!(f.vis, syn::Visibility::Public(_)) {
                            continue;
                        }
                        let takes_int =
                            f.sig.inputs.iter().any(
                                |arg| matches!(arg, syn::FnArg::Typed(t) if is_integer(&t.ty)),
                            );
                        if takes_int {
                            findings.push(format!(
                                "{at}: `pub fn DockPanelId::{}` takes an integer",
                                f.sig.ident
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    assert!(
        newtype_seen,
        "`pub struct DockPanelId(..)` must exist in crates/openapp-widgets/src"
    );
    assert!(
        findings.is_empty(),
        "DockPanelId is reachable from a bare integer:\n{}",
        findings.join("\n")
    );
}
