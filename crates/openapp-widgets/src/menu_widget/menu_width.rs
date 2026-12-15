//! Menu width uses the same shaped font and insets as row painting.
use super::Menu;
impl Menu {
    pub(super) fn content_width(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        let font = crate::menu_chrome::menu_row_type(&self.row_style, cascade);
        let padding = openapp_style::defaults::menu_row_padding_x(&cascade.spacing);
        let row_width = self
            .items
            .iter()
            .map(|item| super::menu_item_width(item, cascade, font, padding))
            .fold(0_f32, f32::max);
        (row_width + self.panel_insets().horizontal()).max(200.)
    }
}
