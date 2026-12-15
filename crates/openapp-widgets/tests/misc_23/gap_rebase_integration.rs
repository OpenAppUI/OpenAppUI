//! Gap features must consume the same geometry contracts as existing variants.
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_widgets::Menu;
use openapp_widgets_testkit::{on_main, paint_prepared_fixture, MockPainter, PaintFixture};

fn submenu_origin_parity(width: f32) {
    on_main(move || {
        let static_menu = Menu::new(vec![MenuItem::Submenu(MenuDef::new("More", vec![]))]);
        let dynamic_menu = Menu::new(vec![MenuItem::submenu_dynamic(
            "More",
            Signal::new_shared_payload(vec![]),
        )]);
        let b = openapp_geo::space::Rect::new(17.0, 23.0, width, 40.0);
        let origin = |menu: &Menu| {
            let mut painter = MockPainter::new();
            paint_prepared_fixture(
                (menu, b, &PaintFixture::new(&openapp_style::Theme::light())),
                &mut painter,
            );
            painter
                .calls
                .iter()
                .find_map(|call| call.paragraph_origin())
                .expect("submenu label must be painted")
        };
        assert_eq!(
            origin(&static_menu),
            origin(&dynamic_menu),
            "static and dynamic submenus must use the same bounded content origin"
        );
    });
}
#[test]
fn gap_rebase_dynamic_submenu_ordinary_content_parity() {
    submenu_origin_parity(200.0);
}
#[test]
fn gap_rebase_dynamic_submenu_tiny_content_parity() {
    submenu_origin_parity(1.0);
}
