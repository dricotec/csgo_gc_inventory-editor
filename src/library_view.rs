//! The "Add items" page: every known item, and the queue of what to add.

use std::sync::Arc;

use eframe::egui::{
    self, vec2, Align2, ComboBox, Context, DragValue, Frame, Margin, PopupCloseBehavior, Rect,
    RichText, Sense, TextEdit, Ui, UiBuilder,
};
use egui_phosphor::regular as icon;

use crate::app::{plural, App, Dialog};
use crate::catalog::{is_glove, Entry, Kind, TIERS};
use crate::inspector::side_panel;
use crate::inventory_view::right_side;
use crate::queue::{words, Row, Wear, MAX_QTY};
use crate::theme::{self, label, muted, primary, title};
use crate::tile::{self, Tile};

const TABS: [&str; 14] = [
    "All",
    "Skins",
    "Knives",
    "Gloves",
    "Stickers",
    "Agents",
    "Cases",
    "Keys",
    "Music kits",
    "Collectibles",
    "Patches",
    "Graffiti",
    "Tools",
    "Vanilla",
];
const RARITIES: [&str; 16] = [
    "Any rarity",
    "Consumer Grade",
    "Industrial Grade",
    "Mil-Spec Grade",
    "Restricted",
    "Classified",
    "Covert",
    "Contraband",
    "High Grade",
    "Remarkable",
    "Exotic",
    "Extraordinary",
    "Distinguished",
    "Exceptional",
    "Superior",
    "Master",
];
const QUALITIES: [&str; 4] = ["Any quality", "Normal", "StatTrak™", "Souvenir"];
const ROW: f32 = 78.0;

#[derive(Default)]
pub struct LibraryView {
    pub search: String,
    pub tab: usize,
    /// Items in each category.
    counts: [usize; TABS.len()],
    rarity: usize,
    quality: usize,
    weapon: Option<u32>,
    popular: bool,
    list: Vec<Arc<Entry>>,
    weapons: Vec<(u32, String)>,
    built: Option<usize>,
    pub stale: bool,
    anchor: usize,
}

fn in_tab(tab: usize, e: &Entry) -> bool {
    let skin = e.kind == Kind::Skin;
    match TABS[tab] {
        "Skins" => skin && !e.is_knife() && !is_glove(e.def),
        "Knives" => e.is_knife(),
        "Gloves" => skin && is_glove(e.def),
        "Stickers" => e.kind == Kind::Sticker,
        "Agents" => e.kind == Kind::Agent,
        "Cases" => e.kind == Kind::Case,
        "Keys" => e.kind == Kind::Key,
        "Music kits" => e.kind == Kind::Music,
        "Collectibles" => e.kind == Kind::Collectible,
        "Patches" => e.kind == Kind::Patch,
        "Graffiti" => e.kind == Kind::Graffiti,
        "Tools" => e.kind == Kind::Tool,
        "Vanilla" => e.kind == Kind::Vanilla,
        _ => true,
    }
}

impl LibraryView {
    pub fn categories(&self) -> Vec<(&'static str, &'static str, String, bool)> {
        let rows = TABS.iter().zip(self.counts);
        rows.map(|(name, n)| ("", *name, n.to_string(), false))
            .collect()
    }

    pub fn pick(&mut self, tab: usize) {
        self.tab = tab;
        self.weapon = None;
        self.stale = true;
    }

    fn matches(&self, e: &Entry, cs2: bool, terms: &[String]) -> bool {
        if e.cs2 && !cs2 {
            return false;
        }
        let tab = in_tab(self.tab, e);
        let quality = match self.quality {
            1 => !e.stattrak && !e.souvenir,
            2 => e.stattrak,
            3 => e.souvenir,
            _ => true,
        };
        tab && quality
            && (self.rarity == 0 || e.rarity == RARITIES[self.rarity])
            && self.weapon.is_none_or(|w| w == e.def)
            && (!self.popular || e.is_popular())
            && terms.iter().all(|t| e.search.contains(t.as_str()))
    }
}

fn choice(ui: &mut Ui, id: &str, names: &[&str], value: &mut usize) -> bool {
    let before = *value;
    ComboBox::from_id_salt(id)
        .selected_text(names[*value])
        .width(125.0)
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                ui.selectable_value(value, i, *name);
            }
        });
    before != *value
}

impl App {
    fn rebuild_library(&mut self) -> bool {
        let catalog = self.catalog.clone();
        let version = Arc::as_ptr(&catalog) as usize;
        let view = &mut self.library;
        let new = view.built != Some(version);
        if !new && !std::mem::take(&mut view.stale) {
            return false;
        }
        view.built = Some(version);
        if new {
            let skins = catalog
                .entries
                .iter()
                .filter(|e| matches!(e.kind, Kind::Skin | Kind::Vanilla));
            let mut weapons: Vec<_> = skins
                .filter_map(|e| {
                    let name = e.name.split(" |").next()?;
                    let name = name.replace("StatTrak™ ", "").replace("Souvenir ", "");
                    Some((e.def, name.trim_start_matches("★ ").to_owned()))
                })
                .collect();
            weapons.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
            weapons.dedup_by_key(|w| w.0);
            view.weapons = weapons;
        }
        let terms = words(&view.search);
        let cs2 = self.settings.cs2;
        let list = catalog
            .entries
            .iter()
            .filter(|e| view.matches(e, cs2, &terms));
        view.list = list.cloned().collect();
        let offered = |e: &&Arc<Entry>| cs2 || !e.cs2;
        let offered: Vec<_> = catalog.entries.iter().filter(offered).collect();
        view.counts = std::array::from_fn(|t| offered.iter().filter(|e| in_tab(t, e)).count());
        view.anchor = 0;
        true
    }

    pub fn library_page(&mut self, ctx: &Context) {
        let reset = self.rebuild_library();
        self.sidebar(ctx);
        self.queue_panel(ctx);
        let margin = Margin {
            left: 20,
            right: 6,
            top: 14,
            bottom: 0,
        };
        let frame = Frame::new().fill(theme::BG).inner_margin(margin);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            self.library_filters(ui);
            ui.add_space(6.0);
            let version = ("library", self.library.tab);
            theme::enter(ui, "page", version, |ui| self.library_grid(ui, reset));
        });
    }

    fn library_filters(&mut self, ui: &mut Ui) {
        let view = &mut self.library;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let hint = "Search all items";
            changed |= theme::search_box(ui, &mut view.search, hint, 250.0, self.focus_search);
            changed |= choice(ui, "lib-rarity", &RARITIES, &mut view.rarity);
            changed |= choice(ui, "lib-quality", &QUALITIES, &mut view.quality);
            let current = view.weapons.iter().find(|w| Some(w.0) == view.weapon);
            let before = view.weapon;
            ComboBox::from_id_salt("lib-weapon")
                .selected_text(current.map_or("Any weapon", |w| w.1.as_str()))
                .width(130.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut view.weapon, None, "Any weapon");
                    for (def, name) in &view.weapons {
                        ui.selectable_value(&mut view.weapon, Some(*def), name);
                    }
                });
            changed |= before != view.weapon;
            changed |= ui.checkbox(&mut view.popular, "Popular").changed();
            let cs2 = ui.checkbox(&mut self.settings.cs2, "CS2 items");
            changed |= cs2
                .on_hover_text("Items added after CS:GO. They may not work in CS:GO.")
                .changed();
        });
        view.stale |= changed;
        ui.horizontal(|ui| {
            let count = self.library.list.len();
            ui.label(muted(format!("{count} item{}", plural(count))));
            let narrowed = !self.library.search.trim().is_empty() || count <= 2000;
            if count > 0 && narrowed && ui.button(format!("Queue all {count}")).clicked() {
                let list = self.library.list.clone();
                self.enqueue(&list);
            }
        });
    }

    fn enqueue(&mut self, list: &[Arc<Entry>]) {
        // Only items that are not queued yet, so pressing twice does no harm.
        let queued: std::collections::HashSet<String> = self
            .queue
            .rows
            .iter()
            .map(|r| r.entry.key.clone())
            .collect();
        let wear = self.queue.wear;
        for entry in list.iter().filter(|e| !queued.contains(&e.key)) {
            let row = self.queue.row(entry, wear);
            self.queue.rows.push(row);
        }
    }

    fn library_grid(&mut self, ui: &mut Ui, reset: bool) {
        let list = std::mem::take(&mut self.library.list);
        if list.is_empty() {
            ui.add_space(60.0);
            let text = match self.loading {
                true => "Downloading the item lists. This takes a moment the first time.",
                false => "Nothing matches these filters.",
            };
            ui.vertical_centered(|ui| ui.label(muted(text)));
        }
        let mut clicked = None;
        let mut now: Option<(Arc<Entry>, Wear)> = None;
        tile::grid(ui, "library", reset, list.len(), |ui, i| {
            let e = &list[i];
            let tile = Tile {
                name: &e.name,
                meta: &[e.meta()],
                bar: e.bar,
                image: &e.image,
                selected: self.queue.contains(e),
                library: true,
                equipped: None,
            };
            let response = tile::show(ui, &mut self.images, &tile);
            if response.clicked() {
                clicked = Some(i);
            }
            response.context_menu(|ui| {
                ui.set_min_width(180.0);
                if ui.button("Add now").clicked() {
                    now = Some((e.clone(), self.queue.wear));
                }
                if e.tiers.len() > 1 {
                    ui.menu_button("Add now with wear", |ui| {
                        for (tier, _) in &e.tiers {
                            if ui.button(TIERS[*tier].0).clicked() {
                                now = Some((e.clone(), Wear::Tier(*tier)));
                                ui.close();
                            }
                        }
                    });
                    if ui.button("Queue one of every wear").clicked() {
                        for (tier, _) in &e.tiers {
                            self.queue.add(e, Wear::Tier(*tier), 1);
                        }
                    }
                }
                if ui.button("Queue 10").clicked() {
                    self.queue.add(e, self.queue.wear, 10);
                }
                if self.queue.contains(e) && ui.button("Remove from queue").clicked() {
                    self.queue.remove(e);
                }
            });
        });
        if let Some(i) = clicked {
            if ui.input(|i| i.modifiers.shift) {
                let from = self.library.anchor.min(list.len() - 1);
                self.enqueue(&list[from.min(i)..=from.max(i)]);
            } else {
                self.queue.add(&list[i], self.queue.wear, 1);
            }
            self.library.anchor = i;
        }
        self.library.list = list;
        if let Some((entry, wear)) = now {
            let item = self.queue.row(&entry, wear).make(self.doc.next_id());
            self.add_items(vec![item]);
        }
    }

    fn queue_panel(&mut self, ctx: &Context) {
        side_panel(ctx, "queue", |ui| {
            let total = self.queue.total();
            ui.horizontal(|ui| {
                ui.label(title("Queue"));
                right_side(ui, |ui| {
                    if total > 0 && ui.button("Clear").clicked() {
                        self.queue.rows.clear();
                    }
                    if ui
                        .button("Paste list")
                        .on_hover_text("Queue many items by name")
                        .clicked()
                    {
                        let (text, missed) = Default::default();
                        self.dialog = Some(Dialog::Paste { text, missed });
                    }
                });
            });
            label(ui, "Wear for every skin");
            let active = match self.queue.wear {
                Wear::Tier(t) => Some(t + 1),
                _ => Some(0),
            };
            let names = ["Random", "FN", "MW", "FT", "WW", "BS"];
            if let Some(i) = theme::segments(ui, &names, active) {
                let wear = if i == 0 {
                    Wear::Random
                } else {
                    Wear::Tier(i - 1)
                };
                self.queue.set_all_wear(wear);
            }
            ui.add_space(4.0);

            let footer = 52.0;
            let height = ui.available_height() - footer;
            let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
            let mut child = ui.new_child(UiBuilder::new().max_rect(area));
            if total == 0 {
                child.add_space(20.0);
                child.label("Click items to queue them.");
                child.label(muted("Click again for another copy. Shift+click queues everything in between. Right-click for more."));
            } else {
                self.queue_rows(&mut child);
            }
            ui.advance_cursor_after_rect(area);

            ui.add_space(6.0);
            let text = match total {
                0 => "Add to inventory".to_owned(),
                n => format!("Add {n} item{} to inventory", plural(n)),
            };
            let size = vec2(ui.available_width(), 38.0);
            let add = ui.add_enabled_ui(total > 0, |ui| ui.add_sized(size, primary(text)));
            if add.inner.clicked() {
                let items = self.queue.make(self.doc.next_id());
                self.queue.rows.clear();
                self.add_items(items);
            }
        });
    }

    fn queue_rows(&mut self, ui: &mut Ui) {
        let mut remove = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink(false)
            .show_rows(ui, ROW, self.queue.rows.len(), |ui, range| {
                for i in range {
                    let size = vec2(ui.available_width() - 4.0, ROW);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let row = &mut self.queue.rows[i];
                    // New rows slide in; a raised count flashes.
                    let t = theme::progress(ui.ctx(), row.born, 0.22);
                    let rect = rect.translate(vec2((1.0 - t) * 28.0, 0.0));
                    if let Some(at) = row.bumped {
                        let left = 1.0 - theme::progress(ui.ctx(), at, 0.5);
                        let flash = theme::ACCENT.gamma_multiply(0.22 * left);
                        ui.painter().rect_filled(rect, 4.0, flash);
                    }
                    let before = ui.opacity();
                    ui.set_opacity(before * t);
                    let line = egui::Stroke::new(1.0_f32, theme::LINE);
                    ui.painter().hline(rect.x_range(), rect.bottom(), line);

                    let thumb = Rect::from_min_size(rect.min + vec2(0.0, 13.0), vec2(68.0, 52.0));
                    ui.painter().rect_filled(thumb, 4.0, theme::BAR);
                    let image = match row.wear {
                        Wear::Tier(t) => row.entry.image_at(TIERS[t].2),
                        Wear::Exact(f) => row.entry.image_at(f),
                        Wear::Random => &row.entry.image,
                    };
                    tile::picture(ui, &mut self.images, image, thumb.shrink(4.0));
                    let [r, g, b] = row.entry.bar;
                    let bar = Rect::from_min_size(thumb.min, vec2(3.0, thumb.height()));
                    ui.painter()
                        .rect_filled(bar, 0.0, egui::Color32::from_rgb(r, g, b));

                    let mut body = rect.shrink2(vec2(0.0, 10.0));
                    body.min.x += 78.0;
                    let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt(i));
                    child.spacing_mut().interact_size.y = 26.0;
                    child.spacing_mut().button_padding = vec2(8.0, 4.0);
                    if queue_row(&mut child, row) {
                        remove = Some(i);
                    }
                    ui.set_opacity(before);
                }
            });
        if let Some(i) = remove {
            self.queue.rows.remove(i);
        }
    }

    pub fn paste_dialog(
        &mut self,
        ui: &mut Ui,
        text: &mut String,
        missed: &mut Vec<String>,
    ) -> bool {
        let mut open = true;
        ui.set_width(520.0);
        ui.label(title("Paste a list of items"));
        ui.label(muted(
            "One item per line. Add a count or a wear if you want one.",
        ));
        let hint =
            "3x AK-47 | Redline (FT)\nKarambit | Doppler (Factory New)\nOperation Bravo Case x10";
        let edit = TextEdit::multiline(text)
            .hint_text(muted(hint))
            .desired_rows(12);
        egui::ScrollArea::vertical()
            .max_height(300.0)
            .show(ui, |ui| {
                ui.add(edit.desired_width(f32::INFINITY).margin(Margin::same(10)));
            });
        if !missed.is_empty() {
            let text = format!(
                "No match for {} line{}. Check the spelling, or turn on CS2 items.",
                missed.len(),
                plural(missed.len())
            );
            ui.label(RichText::new(text).color(theme::RED));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!text.trim().is_empty(), primary("Add to queue"))
                .clicked()
            {
                let before = self.queue.total();
                *missed = self.queue.paste(text, &self.catalog, self.settings.cs2);
                let added = self.queue.total() - before;
                if added > 0 {
                    self.say(format!("Queued {added} item{}", plural(added)));
                }
                // Lines that failed stay in the box, ready to be fixed.
                *text = missed.join("\n");
                open = !missed.is_empty();
            }
            open &= !ui.button("Cancel").clicked();
        });
        open
    }
}

/// Draws the name and controls of one queued item. True means remove it.
fn queue_row(ui: &mut Ui, row: &mut Row) -> bool {
    let mut remove = false;
    let top = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), 22.0));
    let cross = Rect::from_center_size(top.right_center() - vec2(10.0, 0.0), vec2(22.0, 22.0));
    let response = ui.interact(cross, ui.id().with("remove"), Sense::click());
    let color = if response.hovered() {
        theme::ACCENT
    } else {
        theme::MUTED
    };
    let font = theme::regular(14.0);
    ui.painter()
        .text(cross.center(), Align2::CENTER_CENTER, icon::X, font, color);
    remove |= response.on_hover_text("Remove from queue").clicked();

    let name = RichText::new(&row.entry.name).font(theme::semi(13.0));
    let space = top.with_max_x(cross.left() - 4.0);
    ui.scope_builder(UiBuilder::new().max_rect(space), |ui| {
        ui.add(egui::Label::new(name).truncate())
            .on_hover_text(&row.entry.name);
    });

    let line = Rect::from_min_max(
        egui::pos2(top.left(), top.bottom() + 6.0),
        ui.max_rect().max,
    );
    ui.scope_builder(UiBuilder::new().max_rect(line), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(row.qty > 1, egui::Button::new(icon::MINUS))
                .clicked()
            {
                row.qty -= 1;
            }
            let count = DragValue::new(&mut row.qty).range(1..=MAX_QTY).speed(0.1);
            ui.add_sized(vec2(38.0, 26.0), count);
            if ui
                .add_enabled(row.qty < MAX_QTY, egui::Button::new(icon::PLUS))
                .clicked()
            {
                row.qty += 1;
            }
            ui.add_space(2.0);
            let text = match row.entry.kind {
                Kind::Skin => row.wear.label(),
                _ => "Options".into(),
            };
            let button =
                egui::Button::new(RichText::new(format!("{text} {}", icon::CARET_DOWN)).size(13.0));
            let config = egui::containers::menu::MenuConfig::new()
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
            egui::containers::menu::MenuButton::from_button(button)
                .config(config)
                .ui(ui, |ui| row_options(ui, row));
        });
    });
    remove
}

fn row_options(ui: &mut Ui, row: &mut Row) {
    ui.set_width(270.0);
    ui.spacing_mut().item_spacing.y = 6.0;
    if row.entry.kind == Kind::Skin {
        label(ui, "Wear");
        let tiers: Vec<usize> = row.entry.tiers.iter().map(|t| t.0).collect();
        let mut names = vec!["Random"];
        names.extend(tiers.iter().map(|t| TIERS[*t].1));
        let active = match row.wear {
            Wear::Random => Some(0),
            Wear::Tier(t) => tiers.iter().position(|x| *x == t).map(|i| i + 1),
            Wear::Exact(_) => None,
        };
        if let Some(i) = theme::segments(ui, &names, active) {
            row.wear = if i == 0 {
                Wear::Random
            } else {
                Wear::Tier(tiers[i - 1])
            };
        }
        let (min, max) = (row.entry.min, row.entry.max);
        label(ui, &format!("Exact float ({min} to {max})"));
        let mut float = match row.wear {
            Wear::Exact(f) => f,
            Wear::Tier(t) => row.entry.tier_range(t).0,
            Wear::Random => min,
        };
        let drag = DragValue::new(&mut float)
            .range(min..=max)
            .speed(0.001)
            .max_decimals(6);
        if ui
            .add_sized(vec2(ui.available_width(), 28.0), drag)
            .changed()
        {
            row.wear = Wear::Exact(float);
        }
        label(ui, "Pattern");
        let edit = TextEdit::singleline(&mut row.seed).hint_text("Random for each copy");
        ui.add(
            edit.desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 6)),
        );
        row.seed.retain(|c| c.is_ascii_digit());
        row.seed.truncate(4);
    }
    if row.entry.stattrak {
        label(ui, "StatTrak™ count");
        let drag = DragValue::new(&mut row.kills).range(0..=999_999);
        ui.add_sized(vec2(ui.available_width(), 28.0), drag);
    }
    label(ui, "Name tag");
    let edit = TextEdit::singleline(&mut row.name_tag).hint_text("None");
    ui.add(
        edit.desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    );
    row.name_tag.retain(|c| c != '"' && !c.is_control());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_apply_to_vanilla_items() {
        let catalog = crate::catalog::sample();
        let vanilla = catalog.entries.iter().find(|e| e.kind == Kind::Vanilla);
        let ak = vanilla.unwrap();
        let shown = |set: fn(&mut LibraryView)| {
            let mut view = LibraryView::default();
            set(&mut view);
            view.matches(ak, false, &[])
        };
        assert!(shown(|v| v.tab = TABS.len() - 1));
        assert!(shown(|v| v.weapon = Some(7)));
        assert!(!shown(|v| v.weapon = Some(1)));
        assert!(!shown(|v| v.rarity = 1));
        assert!(!shown(|v| v.quality = 2));
    }
}
