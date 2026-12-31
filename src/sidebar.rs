//! The left sidebar: pages, categories and the small controls at the bottom.

use eframe::egui::{
    self, vec2, Align, Context, Frame, Layout, Margin, RichText, ScrollArea, Sense, Shape, Ui,
};
use egui_phosphor::regular as icon;

use crate::app::{App, Dialog, Page};
use crate::theme::{self, muted, MUTED};

const WIDTH: f32 = 230.0;

/// A column of choices with a highlight that glides to the active one.
fn choices<'a>(
    ui: &mut Ui,
    id: &str,
    height: f32,
    active: usize,
    items: impl Iterator<Item = (&'a str, &'a str, String, bool)>,
) -> Option<usize> {
    let mut clicked = None;
    let under = ui.painter().add(Shape::Noop);
    let mut target = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    for (i, (glyph, text, note, strong)) in items.enumerate() {
        let response = theme::nav(ui, glyph, text, &note, strong, i == active, height);
        if i == active {
            target = Some(response.rect);
        }
        if response.clicked() {
            clicked = Some(i);
        }
    }
    if let Some(rect) = target {
        let pill = theme::glide(ui, id, rect);
        let mark = egui::Rect::from_center_size(
            pill.left_center() + vec2(1.5, 0.0),
            vec2(3.0, pill.height() * 0.5),
        );
        let shapes = vec![
            Shape::rect_filled(pill, 6.0, theme::HOVER),
            Shape::rect_filled(mark, 2.0, theme::ACCENT),
        ];
        ui.painter().set(under, Shape::Vec(shapes));
    }
    clicked
}

impl App {
    pub fn go_to(&mut self, page: Page) {
        self.page = page;
    }

    pub fn sidebar(&mut self, ctx: &Context) {
        let frame = Frame::new()
            .fill(theme::BAR)
            .inner_margin(Margin::symmetric(10, 12));
        egui::SidePanel::left("sidebar")
            .exact_width(WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(frame)
            .show(ctx, |ui| {
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    self.sidebar_footer(ctx, ui);
                    ui.add_space(6.0);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| self.sidebar_top(ui));
                });
            });
    }

    fn sidebar_top(&mut self, ui: &mut Ui) {
        let queued = self.queue.total();
        let count = |n: usize| if n > 0 { n.to_string() } else { String::new() };
        const PAGES: [Page; 3] = [Page::Inventory, Page::Library, Page::Contributors];
        let pages = [
            (
                icon::PACKAGE,
                "Inventory",
                count(self.doc.items.len()),
                false,
            ),
            (icon::PLUS_CIRCLE, "Add items", count(queued), true),
            (icon::USERS, "Contributors", String::new(), false),
        ];
        let active = PAGES.iter().position(|p| *p == self.page).unwrap_or(0);
        if let Some(i) = choices(ui, "pages", 46.0, active, pages.into_iter()) {
            self.go_to(PAGES[i]);
        }
        if self.page == Page::Contributors {
            return;
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(muted("Categories").size(13.5));
        });
        ui.add_space(2.0);
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| match self.page {
                Page::Inventory => {
                    let view = &mut self.inventory;
                    let items = view.categories();
                    let picked = choices(ui, "inventory-kinds", 35.0, view.kind, items.into_iter());
                    if let Some(i) = picked {
                        view.pick(i);
                    }
                }
                Page::Library => {
                    let view = &mut self.library;
                    let items = view.categories();
                    let picked = choices(ui, "library-kinds", 35.0, view.tab, items.into_iter());
                    if let Some(i) = picked {
                        view.pick(i);
                    }
                }
                Page::Contributors => {}
            });
    }

    /// Laid out from the bottom up.
    fn sidebar_footer(&mut self, ctx: &Context, ui: &mut Ui) {
        let credit = egui::Label::new(muted("Made by drico").size(13.5)).sense(Sense::click());
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            if ui.add(credit).on_hover_text("About").clicked() {
                self.dialog = Some(Dialog::About);
            }
        });
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = vec2(6.0, 4.0);
                ui.spacing_mut().interact_size.y = 26.0;
                ui.add_space(10.0);
                ui.label(muted("Size").size(13.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let scale = self.settings.scale;
                    let up = ui.button(icon::PLUS).on_hover_text("Larger").clicked();
                    let text = RichText::new(format!("{:.0}%", scale * 100.0)).size(13.5);
                    let reset = egui::Button::new(text.color(MUTED)).frame(false);
                    let reset = ui.add(reset).on_hover_text("Back to 100%").clicked();
                    let down = ui.button(icon::MINUS).on_hover_text("Smaller").clicked();
                    let new = match (down, reset, up) {
                        (true, ..) => scale - 0.1,
                        (_, true, _) => 1.0,
                        (.., true) => scale + 0.1,
                        _ => return,
                    };
                    self.settings.scale = ((new * 10.0).round() / 10.0).clamp(0.6, 1.6);
                    ctx.set_zoom_factor(self.settings.scale);
                    self.save_settings();
                });
            },
        );
        if self.loading {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                ui.label(muted("Updating item lists").size(13.5));
            });
        }
    }
}
