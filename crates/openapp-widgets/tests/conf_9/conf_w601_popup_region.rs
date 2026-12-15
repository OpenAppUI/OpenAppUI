#[test]
fn native_row_attachments_require_live_owner_frames_and_no_palette_replay() {
    // Whitespace-free, so a needle reads the same whatever rustfmt's layout.
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    let popup = squash(include_str!("../../../openapp-widget/src/popup.rs"));
    let runtime = squash(include_str!("../../../openapp-widget/src/runtime.rs"));
    let menu = include_str!("../../src/menu_widget.rs");
    let palette = squash(include_str!("../../src/command_palette.rs"));
    assert!(
        popup.contains(&squash(concat!("pub struct ", "PopupRegion"))),
        "row attachment has no owner-bound region"
    );
    assert!(
        popup.contains(&squash(concat!("self.bounds.to_window", "(&frame"))),
        "native lift must validate the geometry owner"
    );
    assert!(
        runtime.contains(&squash(concat!("region.resolve", "(&arena, &self.bounds)"))),
        "popup resolver bypasses owner frame"
    );
    assert!(
        runtime.contains(&squash(concat!("for id in ", "invalid_regions"))),
        "invalid attachments must dismiss old placement"
    );
    let lex = xtask::walk::lex(menu).expect("valid source");
    let menu = lex.code().split_whitespace().collect::<String>();
    assert!(
        menu.contains("menu_row_region(")
            && menu.contains(".trailing_point();")
            && menu.contains(".anchor_region(region.clone())"),
        "submenu must attach the canonical owner row region through its trailing point"
    );
    assert!(
        !palette.contains(&squash(concat!("self.body.paint", "(ctx, resolved)"))),
        "unmounted palette replays under foreign paint owner"
    );
}

#[test]
fn popup_region_source_follows_existing_attached_observer_and_retires_with_slot() {
    let source = include_str!("../../../openapp-widget/src/signal_mounted_popup.rs");
    assert!(
        source.contains(concat!(
            "region_source: Attached",
            "<Option<MaybeSignal<crate::PopupRegion>>>"
        )),
        "region source must share the existing attached mechanism"
    );
    assert_eq!(
        source.matches("let observer = guarded_root_effect").count(),
        1,
        "no second lifecycle observer"
    );
    assert!(
        source.contains(concat!(
            "slot.region_source.attach",
            "(overrides.region.clone())"
        )),
        "replacement host must rebind its source"
    );
    assert!(
        source.contains(concat!("slot.canonical_region.borrow_mut()", ".take()")),
        "closed slot must release the factory region"
    );
}
