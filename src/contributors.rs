//! The people behind the editor, read from GitHub.

use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{
    self, vec2, Align2, Context, CursorIcon, Frame, Margin, OpenUrl, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use egui_phosphor::regular as icon;
use serde::Deserialize;

use crate::app::{plural, App};
use crate::net::{self, Thumb};
use crate::theme::{self, muted, title, MUTED};

const LIST: &str =
    "https://api.github.com/repos/dricotec/csgo_gc_inventory-editor/contributors?per_page=100";
const OWNER: &str = "dricotec";
const CARD: egui::Vec2 = vec2(290.0, 84.0);

#[derive(Clone, Deserialize)]
pub struct Person {
    login: String,
    avatar_url: String,
    html_url: String,
    #[serde(default)]
    contributions: usize,
}

#[derive(Default)]
pub enum People {
    #[default]
    NotAsked,
    Loading(Receiver<Option<Vec<Person>>>),
    Failed,
    Ready(Vec<Person>),
}

fn download() -> Option<Vec<Person>> {
    let bytes = net::get(&net::agent(), LIST).ok()?;
    let mut people: Vec<Person> = serde_json::from_slice(&bytes).ok()?;
    // The sort is stable, so the others keep GitHub's order.
    people.sort_by_key(|p| !p.login.eq_ignore_ascii_case(OWNER));
    Some(people)
}

impl App {
    fn load_people(&mut self, ctx: &Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(download());
            ctx.request_repaint();
        });
        self.people = People::Loading(rx);
    }

    pub fn contributors_page(&mut self, ctx: &Context) {
        if matches!(self.people, People::NotAsked) {
            self.load_people(ctx);
        }
        if let People::Loading(rx) = &self.people {
            if let Ok(result) = rx.try_recv() {
                self.people = result.map_or(People::Failed, People::Ready);
            }
        }
        self.sidebar(ctx);
        let frame = Frame::new().fill(theme::BG).inner_margin(Margin::same(28));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let ready = matches!(self.people, People::Ready(_));
            theme::enter(ui, "page", ("contributors", ready), |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.people(ctx, ui));
            });
        });
    }

    fn people(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.label(title("Contributors").size(24.0));
        ui.add_space(12.0);
        let people = match &self.people {
            People::Ready(people) => people.clone(),
            People::Failed => {
                ui.label("Could not load the contributors from GitHub.");
                if ui.button("Try again").clicked() {
                    self.load_people(ctx);
                }
                return;
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(MUTED));
                    ui.label(muted("Loading contributors"));
                });
                return;
            }
        };
        let owner = |p: &&Person| p.login.eq_ignore_ascii_case(OWNER);
        ui.label(muted("Main developer"));
        for person in people.iter().filter(owner) {
            self.person(ui, person, "Main developer".into());
        }
        ui.add_space(16.0);
        ui.label(muted("Contributors"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for person in people.iter().filter(|p| !owner(p)) {
                let n = person.contributions;
                self.person(ui, person, format!("{n} contribution{}", plural(n)));
            }
        });
    }

    fn person(&mut self, ui: &mut Ui, person: &Person, role: String) {
        let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
        let t = theme::hover(ui, &response);
        let fill = theme::PANEL.lerp_to_gamma(theme::RAISED, t);
        let line = Stroke::new(1.0_f32, theme::LINE.lerp_to_gamma(MUTED, t));
        ui.painter().rect(rect, 8.0, fill, line, StrokeKind::Inside);

        let center = rect.left_center() + vec2(44.0, 0.0);
        let face = Rect::from_center_size(center, vec2(52.0, 52.0));
        ui.painter().circle_filled(center, 26.0, theme::HOVER);
        match self.images.get(&person.avatar_url) {
            Thumb::Ready(texture, since) => {
                let fade = theme::progress(ui.ctx(), since, 0.25);
                let tint = egui::Color32::WHITE.gamma_multiply(fade);
                egui::Image::from_texture((texture.id(), face.size()))
                    .corner_radius(26)
                    .tint(tint)
                    .paint_at(ui, face);
            }
            _ => {
                let font = theme::regular(22.0);
                ui.painter()
                    .text(center, Align2::CENTER_CENTER, icon::USER, font, MUTED);
            }
        }
        let at = rect.left_center() + vec2(86.0, 0.0);
        let white = egui::Color32::WHITE;
        let painter = ui.painter();
        painter.text(
            at + vec2(0.0, -1.0),
            Align2::LEFT_BOTTOM,
            &person.login,
            theme::semi(16.0),
            white,
        );
        painter.text(
            at + vec2(0.0, 2.0),
            Align2::LEFT_TOP,
            role,
            theme::regular(13.0),
            MUTED,
        );
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Open the GitHub profile");
        if response.clicked() && person.html_url.starts_with("https://github.com/") {
            ui.ctx().open_url(OpenUrl::new_tab(&person.html_url));
        }
    }
}
