//! The inventory page: filters and the item grid.

use eframe::egui::{self, vec2, Align, ComboBox, Context, Frame, Layout, Margin, Ui};

use crate::app::{plural, App};
use crate::catalog::{has_skin, is_glove, is_knife, is_weapon, Kind, NO_RARITY};
use crate::inventory::{
    Item, GRAFFITI_DEF, MUSIC_DEF, OPEN_GRAFFITI_DEF, PAINT, PATCH_DEF, STICKER_DEF,
};
use crate::queue::words;
use crate::theme::{self, muted, primary, title};
use crate::tile::{self, Tile};

const KINDS: [&str; 15] = [
    "All",
    "Weapons",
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
    "Other",
];
const EQUIPPED: [&str; 4] = ["Any loadout", "Equipped", "CT equipped", "T equipped"];
const SORTS: [&str; 5] = [
    "Oldest first",
    "Newest first",
    "Name",
    "Rarity",
    "Lowest float",
];

pub const QUALITIES: [(&str, &str); 13] = [
    ("0", "Normal"),
    ("1", "Genuine"),
    ("2", "Vintage"),
    ("3", "Unusual (★)"),
    ("4", "Unique"),
    ("5", "Community"),
    ("6", "Developer"),
    ("7", "Selfmade"),
    ("8", "Customized"),
    ("9", "Strange (StatTrak)"),
    ("10", "Completed"),
    ("11", "Haunted"),
    ("12", "Tournament (Souvenir)"),
];

pub const RARITIES: [(&str, &str); 9] = [
    ("0", "Default"),
    ("1", "Consumer Grade"),
    ("2", "Industrial Grade"),
    ("3", "Mil-Spec Grade"),
    ("4", "Restricted"),
    ("5", "Classified"),
    ("6", "Covert"),
    ("7", "Contraband"),
    ("99", "Unusual"),
];

pub struct Shown {
    pub name: String,
    pub image: String,
    pub bar: [u8; 3],
    meta: [String; 2],
}

#[derive(Default)]
pub struct InventoryView {
    pub search: String,
    pub kind: usize,
    /// Items in each category.
    counts: [usize; KINDS.len()],
    rarity: Option<usize>,
    quality: Option<usize>,
    equipped: usize,
    sort: usize,
    /// One per item, in the order of the document.
    pub shown: Vec<Shown>,
    list: Vec<usize>,
    built: Option<u64>,
    stale: bool,
    anchor: Option<usize>,
    /// Every click adds to the selection, without holding Ctrl.
    pub multi: bool,
}

impl InventoryView {
    fn filtered(&self) -> bool {
        !self.search.trim().is_empty()
            || self.equipped > 0
            || self.rarity.is_some()
            || self.quality.is_some()
    }

    fn clear(&mut self) {
        self.search.clear();
        (self.rarity, self.quality, self.equipped) = (None, None, 0);
        self.stale = true;
    }

    pub fn categories(&self) -> Vec<(&'static str, &'static str, String, bool)> {
        let rows = KINDS.iter().zip(self.counts);
        rows.map(|(name, n)| ("", *name, n.to_string(), false))
            .collect()
    }

    /// Puts what was just added at the top.
    pub fn show_newest(&mut self) {
        self.clear();
        (self.kind, self.sort) = (0, 1);
    }

    pub fn pick(&mut self, kind: usize) {
        self.kind = kind;
        self.stale = true;
    }
}

/// A dropdown whose first choice is "any". Returns true when it changed.
fn filter(
    ui: &mut Ui,
    id: &str,
    any: &str,
    names: &[(&str, &str)],
    value: &mut Option<usize>,
) -> bool {
    let before = *value;
    ComboBox::from_id_salt(id)
        .selected_text(value.map_or(any, |i| names[i].1))
        .width(130.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, any);
            for (i, (_, name)) in names.iter().enumerate() {
                ui.selectable_value(value, Some(i), *name);
            }
        });
    before != *value
}

fn choice(ui: &mut Ui, id: &str, names: &[&str], value: &mut usize) -> bool {
    let before = *value;
    ComboBox::from_id_salt(id)
        .selected_text(names[*value])
        .width(110.0)
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                ui.selectable_value(value, i, *name);
            }
        });
    before != *value
}

impl App {
    fn describe(&self, item: &Item) -> Shown {
        let entry = self.catalog.resolve(item);
        let name = match entry {
            Some(e) => e.name.clone(),
            None => "Unknown item".into(),
        };
        let mut image = entry.map_or(String::new(), |e| e.image_at(item.wear()).to_owned());
        if image.is_empty() && is_glove(item.def()) {
            let base = [5029, 5028].iter().find_map(|d| self.catalog.base(*d));
            image = base.map_or(String::new(), |e| e.image.clone());
        }
        Shown {
            name,
            image,
            bar: entry.map_or(NO_RARITY, |e| e.color),
            meta: [
                format!("ID {}", item.id),
                format!("def_index {}", item.def()),
            ],
        }
    }

    fn is_kind(&self, category: usize, item: &Item) -> bool {
        let def = item.def();
        let kind = self.catalog.resolve(item).map(|e| e.kind);
        match KINDS[category] {
            "All" => true,
            "Weapons" => is_weapon(def),
            "Knives" => is_knife(def),
            "Gloves" => is_glove(def),
            "Stickers" => def == STICKER_DEF,
            "Agents" => kind == Some(Kind::Agent),
            "Cases" => kind == Some(Kind::Case),
            "Keys" => kind == Some(Kind::Key),
            "Music kits" => def == MUSIC_DEF,
            "Collectibles" => kind == Some(Kind::Collectible),
            "Patches" => def == PATCH_DEF,
            "Graffiti" => matches!(def, GRAFFITI_DEF | OPEN_GRAFFITI_DEF),
            "Tools" => kind == Some(Kind::Tool),
            "Vanilla" => {
                let paint = item.attr_int(PAINT);
                has_skin(def) && (paint.is_empty() || paint == "0")
            }
            // Whatever has no category of its own.
            _ => !(1..KINDS.len() - 1).any(|k| self.is_kind(k, item)),
        }
    }

    fn matches(&self, item: &Item, shown: &Shown, terms: &[String]) -> bool {
        let view = &self.inventory;
        let def = item.def();
        let ok = self.is_kind(view.kind, item);
        let equipped = match view.equipped {
            1 => item.is_equipped(),
            2 => item.equipped("3"),
            3 => item.equipped("2"),
            _ => true,
        };
        if !ok
            || !equipped
            || view
                .rarity
                .is_some_and(|i| item.field("rarity") != RARITIES[i].0)
            || view
                .quality
                .is_some_and(|i| item.field("quality") != QUALITIES[i].0)
        {
            return false;
        }
        let text = format!(
            "{} {} {} {def}",
            shown.name,
            item.field("custom_name"),
            item.id
        );
        let text = text.to_lowercase();
        terms.iter().all(|t| text.contains(t.as_str()))
    }

    /// Refreshes the names and the filtered list. True when the list changed
    /// because of a filter, so the grid should go back to the top.
    fn rebuild(&mut self) -> bool {
        let stale = std::mem::take(&mut self.inventory.stale);
        let old = self.inventory.built != Some(self.rev);
        if old {
            self.inventory.shown = self.doc.items.iter().map(|i| self.describe(i)).collect();
            let items = &self.doc.items;
            let counts =
                std::array::from_fn(|k| items.iter().filter(|i| self.is_kind(k, i)).count());
            self.inventory.counts = counts;
            self.inventory.built = Some(self.rev);
        }
        if !old && !stale {
            return false;
        }
        let terms = words(&self.inventory.search);
        let items = &self.doc.items;
        let shown = &self.inventory.shown;
        let mut list: Vec<usize> = (0..items.len())
            .filter(|i| self.matches(&items[*i], &shown[*i], &terms))
            .collect();
        match self.inventory.sort {
            1 => list.reverse(),
            2 => list.sort_by(|a, b| shown[*a].name.cmp(&shown[*b].name)),
            3 => list.sort_by_key(|i| {
                std::cmp::Reverse(items[*i].field("rarity").parse::<u32>().unwrap_or(0))
            }),
            4 => list.sort_by(|a, b| {
                let float = |i: &usize| match items[*i].attr(PAINT) {
                    Some(_) => items[*i].wear(),
                    None => 2.0,
                };
                float(a).total_cmp(&float(b))
            }),
            _ => {}
        }
        self.inventory.list = list;
        self.inventory.anchor = None;
        stale
    }

    pub fn select_visible(&mut self) {
        let ids = self
            .inventory
            .list
            .iter()
            .filter_map(|i| self.doc.items.get(*i));
        self.selection = ids.map(|i| i.id.clone()).collect();
    }

    pub fn inventory_page(&mut self, ctx: &Context) {
        let reset = self.rebuild();
        self.sidebar(ctx);
        self.inspector(ctx);
        let frame = Frame::new().fill(theme::BG).inner_margin(Margin {
            left: 20,
            right: 6,
            top: 14,
            bottom: 0,
        });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if self.doc.items.is_empty() {
                return self.empty_inventory(ctx, ui);
            }
            self.inventory_filters(ui);
            ui.add_space(6.0);
            let version = ("inventory", self.inventory.kind);
            theme::enter(ui, "page", version, |ui| self.inventory_grid(ui, reset));
        });
    }

    fn empty_inventory(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.36);
            ui.label(title("This inventory is empty").size(22.0));
            ui.label(muted(
                "Open the inventory.txt in your csgo_gc folder, or drop it on this window.",
            ));
            ui.add_space(10.0);
            if ui
                .add(primary("Open inventory.txt").min_size(vec2(190.0, 38.0)))
                .clicked()
            {
                self.ask_open(ctx);
            }
            if ui
                .add(egui::Button::new("Add items").min_size(vec2(190.0, 38.0)))
                .clicked()
            {
                self.page = crate::app::Page::Library;
            }
            if ui
                .add(egui::Button::new("Import from Steam").min_size(vec2(190.0, 38.0)))
                .clicked()
            {
                self.dialog = Some(crate::app::Dialog::Import(Box::default()));
            }
        });
    }

    fn inventory_filters(&mut self, ui: &mut Ui) {
        let view = &mut self.inventory;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let hint = "Search name, tag or ID";
            changed |= theme::search_box(ui, &mut view.search, hint, 250.0, self.focus_search);
            changed |= filter(ui, "inv-rarity", "Any rarity", &RARITIES, &mut view.rarity);
            changed |= filter(
                ui,
                "inv-quality",
                "Any quality",
                &QUALITIES,
                &mut view.quality,
            );
            changed |= choice(ui, "inv-equipped", &EQUIPPED, &mut view.equipped);
            changed |= choice(ui, "inv-sort", &SORTS, &mut view.sort);
            let multi = ui.checkbox(&mut view.multi, "Select multiple");
            multi.on_hover_text("Click items to add or remove them from the selection");
            let (some, all) = (view.list.len(), self.doc.items.len());
            if view.filtered() {
                if ui.button("Clear filters").clicked() {
                    view.clear();
                }
                ui.label(muted(format!("{some} of {all}")));
            } else {
                ui.label(muted(format!("{all} item{}", plural(all))));
            }
        });
        view.stale |= changed;
    }

    fn inventory_grid(&mut self, ui: &mut Ui, reset: bool) {
        let list = std::mem::take(&mut self.inventory.list);
        if list.is_empty() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.label(muted("Nothing matches these filters.")));
        }
        let mut clicked = None;
        let mut menu = None;
        tile::grid(ui, "inventory", reset, list.len(), |ui, at| {
            let (Some(item), Some(shown)) = (
                self.doc.items.get(list[at]),
                self.inventory.shown.get(list[at]),
            ) else {
                return;
            };
            let equipped = item.is_equipped();
            let tile = Tile {
                name: &shown.name,
                meta: &shown.meta,
                bar: shown.bar,
                image: &shown.image,
                selected: self.selection.contains(&item.id),
                library: false,
                equipped: equipped.then(|| (item.equipped("3"), item.equipped("2"))),
            };
            let response = tile::show(ui, &mut self.images, &tile);
            if response.clicked() {
                clicked = Some(at);
            }
            if response.secondary_clicked() && !self.selection.contains(&item.id) {
                self.selection = [item.id.clone()].into();
                self.inventory.anchor = Some(at);
            }
            let (count, name) = (self.selection.len(), &shown.name);
            response.context_menu(|ui| {
                ui.set_min_width(170.0);
                let many = |text: &str| match count {
                    0 | 1 => text.to_owned(),
                    n => format!("{text} {n} items"),
                };
                if ui.button(many("Duplicate")).clicked() {
                    menu = Some("duplicate");
                }
                if ui.add(egui::Button::new(many("Remove"))).clicked() {
                    menu = Some("remove");
                }
                ui.separator();
                for (text, value) in [
                    ("Copy name", name.clone()),
                    ("Copy item ID", item.id.clone()),
                    ("Copy def_index", item.def().to_string()),
                ] {
                    if ui.button(text).clicked() {
                        ui.ctx().copy_text(value);
                    }
                }
            });
        });
        if let Some(at) = clicked {
            let keys = ui.input(|i| i.modifiers);
            let id = |i: usize| self.doc.items[list[i]].id.clone();
            if keys.shift {
                let from = self.inventory.anchor.unwrap_or(at).min(list.len() - 1);
                let range = (from.min(at)..=from.max(at)).map(id);
                if keys.command || self.inventory.multi {
                    self.selection.extend(range);
                } else {
                    self.selection = range.collect();
                }
            } else {
                let id = id(at);
                if !keys.command && !self.inventory.multi {
                    self.selection = [id].into();
                } else if !self.selection.remove(&id) {
                    self.selection.insert(id);
                }
                self.inventory.anchor = Some(at);
            }
        }
        self.inventory.list = list;
        match menu {
            Some("duplicate") => self.duplicate_selected(),
            Some(_) => self.remove_selected(),
            None => {}
        }
    }
}

/// Lays out controls from the right edge inward.
pub fn right_side(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), add);
}
