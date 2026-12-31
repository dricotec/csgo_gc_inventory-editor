//! Draws the main screens into PNG files: `--features shots`, with the target
//! folder in CSGO_INV_EDITOR_SHOTS.

use std::path::Path;

use eframe::egui::{Context, Event, UserData, ViewportCommand};

use super::{App, Dialog, Page};
use crate::queue::Wear;

#[derive(Default)]
pub struct Shots {
    step: usize,
    wait: u32,
    calm: u32,
    asked: bool,
}

const NAMES: [&str; 10] = [
    "inventory",
    "many",
    "library",
    "queue",
    "paste",
    "stickers",
    "contributors",
    "ask",
    "import",
    "unsaved",
];

impl App {
    pub fn shoot(&mut self, ctx: &Context) {
        let Some(dir) = std::env::var_os("CSGO_INV_EDITOR_SHOTS") else {
            return;
        };
        ctx.request_repaint();
        if self.loading || self.shots.step >= NAMES.len() {
            return;
        }
        let name = NAMES[self.shots.step];
        // Keep a real mouse over the window out of the pictures.
        ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(true));
        if self.shots.wait == 0 {
            self.stage(name);
        }
        if matches!(self.people, crate::contributors::People::Loading(_)) {
            // Start counting again once the list is here.
            self.shots.wait = 1;
            return;
        }
        self.shots.wait += 1;
        if !self.images.busy() {
            self.shots.calm += 1;
        }
        // Long enough for the last pictures to fade in.
        let settled = self.shots.calm > 60 || self.shots.wait > 900;
        if settled && !self.shots.asked {
            self.shots.asked = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
        }
        let taken = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = taken {
            let file = Path::new(&dir).join(format!("{name}.png"));
            let [w, h] = image.size;
            let _ = image::save_buffer(
                file,
                image.as_raw(),
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            );
            self.shots.step += 1;
            self.shots.wait = 0;
            self.shots.calm = 0;
            self.shots.asked = false;
            if self.shots.step == NAMES.len() {
                self.may_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn stage(&mut self, name: &str) {
        self.dialog = None;
        let skinned = |i: &&crate::inventory::Item| i.attr("6").is_some() && i.def() < 42;
        match name {
            "inventory" => {
                let first = self.doc.items.iter().find(skinned).map(|i| i.id.clone());
                self.selection = first.into_iter().collect();
            }
            "many" => {
                self.selection = self
                    .doc
                    .items
                    .iter()
                    .take(9)
                    .map(|i| i.id.clone())
                    .collect()
            }
            "ask" => self.dialog = Some(Dialog::Import(Box::default())),
            // Uses an answer from Steam saved as steam.json, when there is one.
            "import" => {
                self.page = Page::Inventory;
                let file = std::env::var_os("CSGO_INV_EDITOR_SHOTS").unwrap_or_default();
                let answer = std::fs::read(Path::new(&file).join("steam.json"));
                let import = answer
                    .ok()
                    .and_then(|b| crate::steam::Import::saved(&b, &self.catalog));
                self.dialog = import.map(|i| Dialog::Import(Box::new(i)));
            }
            "contributors" => self.page = Page::Contributors,
            "library" => self.page = Page::Library,
            "queue" => {
                self.page = Page::Library;
                self.library.search = "ak-47".into();
                self.library.stale = true;
                let text = "3x AK-47 | Redline (FT)\nKarambit | Doppler\nOperation Bravo Case x10\nStatTrak AWP | Asiimov (BS)\nAK-47 | Fire Serpent";
                self.queue.paste(text, &self.catalog, false);
                self.queue.rows[4].set_wear(Wear::Exact(0.0612));
            }
            "paste" => {
                let missed = vec!["AK-47 | Nothing".to_owned()];
                self.dialog = Some(Dialog::Paste {
                    text: missed.join("\n"),
                    missed,
                });
            }
            "stickers" => {
                self.page = Page::Inventory;
                let first = self.doc.items.iter().find(skinned).map(|i| i.id.clone());
                self.selection = first.into_iter().collect();
                self.dialog = Some(Dialog::Sticker {
                    attr: "113".into(),
                    search: "katowice 2014".into(),
                });
            }
            _ => {
                self.page = Page::Inventory;
                let items = self.queue.make(self.doc.next_id());
                self.add_items(items);
                self.dialog = Some(Dialog::Unsaved(super::Next::Close));
            }
        }
    }
}
