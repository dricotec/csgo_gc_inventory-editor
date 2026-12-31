//! The panel beside the inventory that edits the selected items.

use eframe::egui::{
    self, vec2, Align2, ComboBox, Context, CornerRadius, Frame, Grid, Margin, Pos2, Rect, RichText,
    Sense, Stroke, TextEdit, Ui,
};
use egui_phosphor::regular as icon;

use crate::app::{plural, App, Dialog};
use crate::catalog::{has_skin, is_glove, is_weapon, rarity_id, tier_of, Entry, TIERS};
use crate::inventory::{Item, PAINT, SEED, STATTRAK, STATTRAK_TYPE, STICKER, STICKER_DEF, WEAR};
use crate::inventory_view::{right_side, QUALITIES, RARITIES};
use crate::kv::Kv;
use crate::theme::{self, label, muted, title, TIER_COLORS};
use crate::tile::{self, Tile};

const WIDTH: f32 = 340.0;

type Change = Box<dyn Fn(&mut Item, Option<&Entry>)>;
const STICKER_SLOTS: [&str; 5] = [STICKER, "117", "121", "125", "129"];

pub fn side_panel(ctx: &Context, id: &'static str, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::new()
        .fill(theme::PANEL)
        .inner_margin(Margin::same(16));
    egui::SidePanel::right(id)
        .exact_width(WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame)
        .show(ctx, add);
}

fn digits(text: &mut String) {
    text.retain(|c| c.is_ascii_digit());
}

fn decimal(text: &mut String) {
    text.retain(|c| c.is_ascii_digit() || c == '.');
}

fn field(ui: &mut Ui, text: &mut String, clean: fn(&mut String)) -> bool {
    let edit = TextEdit::singleline(text).margin(Margin::symmetric(8, 6));
    let changed = ui.add(edit.desired_width(f32::INFINITY)).changed();
    if changed {
        clean(text);
    }
    changed
}

fn named(ui: &mut Ui, id: &str, value: &str, options: &[(&str, &str)]) -> Option<String> {
    let mut picked = None;
    let current = options.iter().find(|o| o.0 == value);
    ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text(current.map_or(format!("Custom ({value})"), |o| o.1.to_owned()))
        .show_ui(ui, |ui| {
            for (id, name) in options {
                if ui.selectable_label(*id == value, *name).clicked() {
                    picked = Some((*id).to_owned());
                }
            }
        });
    picked
}

fn section(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(theme::semi(14.0)));
}

/// A float slider coloured by wear, showing only what the skin allows.
fn wear_slider(ui: &mut Ui, wear: f32, limits: (f32, f32)) -> Option<f32> {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 8.0));
    let x = |v: f32| track.left() + v * track.width();
    for (tier, color) in TIERS.iter().zip(TIER_COLORS) {
        let piece = |from: f32, to: f32| {
            Rect::from_min_max(
                Pos2::new(x(from), track.top()),
                Pos2::new(x(to), track.bottom()),
            )
        };
        ui.painter().rect_filled(
            piece(tier.2, tier.3),
            CornerRadius::ZERO,
            color.gamma_multiply(0.25),
        );
        let (low, high) = (tier.2.max(limits.0), tier.3.min(limits.1));
        if low < high {
            ui.painter()
                .rect_filled(piece(low, high), CornerRadius::ZERO, color);
        }
    }
    let knob = Pos2::new(x(wear), track.center().y);
    let ring = Stroke::new(3.0_f32, theme::PANEL);
    ui.painter().circle(knob, 9.0, egui::Color32::WHITE, ring);
    ui.painter()
        .circle_filled(knob, 4.0, TIER_COLORS[tier_of(wear)]);
    let at = response.interact_pointer_pos()?;
    Some(((at.x - track.left()) / track.width()).clamp(limits.0, limits.1))
}

fn random_in(range: (f32, f32)) -> String {
    format!(
        "{:.6}",
        range.0 + fastrand::f32() * (range.1 - range.0) * 0.999
    )
}

fn range_of(entry: Option<&Entry>, tier: usize) -> (f32, f32) {
    entry.map_or((TIERS[tier].2, TIERS[tier].3), |e| e.tier_range(tier))
}

impl App {
    pub fn inspector(&mut self, ctx: &Context) {
        side_panel(ctx, "inspector", |ui| match self.selection.len() {
            0 => {
                ui.label(title("No item selected"));
                ui.label(muted("Click an item to edit it."));
                ui.add_space(4.0);
                ui.label(muted("Tick Select multiple or hold Ctrl to pick several items. Shift+click selects a range, and Ctrl+A selects everything shown."));
            }
            1 => self.edit_one(ui),
            n => self.edit_many(ui, n),
        });
    }

    fn actions(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let size = vec2((ui.available_width() - 8.0) / 2.0, 32.0);
            let copy = egui::Button::new("Duplicate").min_size(size);
            if ui.add(copy).on_hover_text("Ctrl+D").clicked() {
                self.duplicate_selected();
            }
            if ui
                .add(egui::Button::new("Remove").min_size(size))
                .on_hover_text("Delete")
                .clicked()
            {
                self.remove_selected();
            }
        });
    }

    fn edit_one(&mut self, ui: &mut Ui) {
        let Some(id) = self.selection.first().cloned() else {
            return;
        };
        let Some(at) = self.doc.items.iter().position(|i| i.id == id) else {
            self.selection.clear();
            return;
        };
        let before = self.doc.items[at].clone();
        let mut item = before.clone();
        let entry = self.catalog.resolve(&item).cloned();
        let mut changed = "";

        if let Some(shown) = self.inventory.shown.get(at) {
            let (area, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
            ui.painter().rect_filled(area, 6.0, theme::BAR);
            tile::picture(ui, &mut self.images, &shown.image, area.shrink(10.0));
            let [r, g, b] = shown.bar;
            let line = Rect::from_min_max(area.left_bottom() - vec2(0.0, 3.0), area.right_bottom());
            ui.painter()
                .rect_filled(line, 0.0, egui::Color32::from_rgb(r, g, b));
            ui.label(title(&shown.name));
        }
        self.actions(ui);

        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_max_width(WIDTH - 46.0);
                if has_skin(item.def()) {
                    if let Some(what) = self.edit_skin(ui, &mut item, entry.as_deref()) {
                        changed = what;
                    }
                }
                // 42 to 59 are the default knives, grenades and the bomb.
                let gun = is_weapon(item.def()) && !matches!(item.def(), 42..=59);
                if gun || item.def() == STICKER_DEF {
                    self.edit_stickers(ui, &mut item);
                }

                section(ui, "Name tag");
                let mut name = item.field("custom_name").to_owned();
                if field(ui, &mut name, |t| t.retain(|c| c != '"' && !c.is_control())) {
                    if name.is_empty() {
                        item.node.remove("custom_name");
                    } else {
                        item.set_field("custom_name", name);
                    }
                    changed = "name";
                }

                ui.add_space(10.0);
                let mut stattrak = item.is_stattrak();
                if ui.checkbox(&mut stattrak, "StatTrak™ counter").changed() {
                    item.set_stattrak(stattrak);
                    // Knives and gloves keep their star quality.
                    match item.field("quality") {
                        "0" | "4" if stattrak => item.set_field("quality", "9"),
                        "9" if !stattrak => item.set_field("quality", "0"),
                        _ => {}
                    }
                }
                if stattrak {
                    ui.columns(2, |ui| {
                        for (ui, (attr, text)) in ui
                            .iter_mut()
                            .zip([(STATTRAK, "Count"), (STATTRAK_TYPE, "Counter type")])
                        {
                            label(ui, text);
                            let mut value = item.attr_int(attr);
                            if field(ui, &mut value, digits) {
                                item.set_attr(
                                    attr,
                                    if value.is_empty() { "0".into() } else { value },
                                );
                                changed = attr;
                            }
                        }
                    });
                }

                section(ui, "Details");
                if let Some(quality) = labelled(ui, "Quality", |ui| {
                    named(ui, "quality", item.field("quality"), &QUALITIES)
                }) {
                    item.set_field("quality", quality);
                }
                if let Some(rarity) = labelled(ui, "Rarity", |ui| {
                    named(ui, "rarity", item.field("rarity"), &RARITIES)
                }) {
                    item.set_field("rarity", rarity);
                }
                ui.columns(2, |columns| {
                    let fields = [
                        ("def_index", "def_index"),
                        ("inventory", "Inventory slot"),
                        ("level", "Level"),
                        ("flags", "Flags"),
                        ("origin", "Origin"),
                    ];
                    for (i, (key, text)) in fields.into_iter().enumerate() {
                        let ui = &mut columns[i % 2];
                        label(ui, text);
                        let mut value = item.field(key).to_owned();
                        if field(ui, &mut value, digits) {
                            item.set_field(key, value);
                            changed = key;
                        }
                    }
                    let ui = &mut columns[1];
                    label(ui, "Item ID");
                    self.edit_id(ui, at);
                });

                ui.add_space(6.0);
                ui.collapsing("All attributes", |ui| {
                    raw_attributes(ui, &mut item, &mut changed)
                });
                ui.add_space(12.0);
            });

        // The ID box may have renamed the item while the panel was drawn.
        if item != before && self.doc.items.get(at).is_some_and(|i| i.id == before.id) {
            let key = match changed {
                "" => String::new(),
                what => format!("{id}/{what}"),
            };
            self.checkpoint(&key);
            self.doc.items[at] = item;
        }
    }

    /// IDs must stay unique, so a new one is applied when the box is left.
    fn edit_id(&mut self, ui: &mut Ui, at: usize) {
        let old = self.doc.items[at].id.clone();
        let store = ui.id().with(("id", &old));
        let mut text = ui
            .data(|d| d.get_temp::<String>(store))
            .unwrap_or(old.clone());
        let edit = TextEdit::singleline(&mut text).margin(Margin::symmetric(8, 6));
        let response = ui.add(edit.desired_width(f32::INFINITY));
        digits(&mut text);
        if !response.lost_focus() {
            ui.data_mut(|d| d.insert_temp(store, text));
            return;
        }
        ui.data_mut(|d| d.remove::<String>(store));
        let new = text.parse::<u32>().unwrap_or(0).to_string();
        if new == old || new == "0" {
            return;
        }
        if self.doc.items.iter().any(|i| i.id == new) {
            self.fail(format!("Item ID {new} is already used"));
            return;
        }
        self.checkpoint("");
        self.doc.items[at].id = new.clone();
        self.selection = [new].into();
    }

    fn edit_skin(
        &mut self,
        ui: &mut Ui,
        item: &mut Item,
        entry: Option<&Entry>,
    ) -> Option<&'static str> {
        let mut changed = None;
        let skin = entry.filter(|e| !e.tiers.is_empty());
        section(ui, "Finish");
        let shown = match (skin, item.attr(PAINT)) {
            (Some(e), _) => e.name.rsplit("| ").next().unwrap_or(&e.name).to_owned(),
            (None, Some(paint)) => format!("Paint {paint}"),
            _ => "None (vanilla)".into(),
        };
        let (catalog, cs2, def) = (self.catalog.clone(), self.settings.cs2, item.def());
        ComboBox::from_id_salt("finish")
            .width(ui.available_width())
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(item.attr(PAINT).is_none(), "None (vanilla)")
                    .clicked()
                {
                    for attr in [PAINT, SEED, WEAR] {
                        item.set_attr(attr, "");
                    }
                }
                let current = item.attr_int(PAINT);
                for e in catalog.finishes(def).iter().filter(|e| cs2 || !e.cs2) {
                    let name = e.name.rsplit("| ").next().unwrap_or(&e.name);
                    let name = format!("{name}  ({})", e.index);
                    if ui.selectable_label(e.index == current, name).clicked() {
                        let wear = item.wear().clamp(e.min, e.max);
                        item.set_attr(PAINT, e.index.as_str());
                        item.set_attr(WEAR, format!("{wear:.6}"));
                        if item.attr(SEED).is_none() {
                            item.set_attr(SEED, fastrand::u32(0..1000).to_string());
                        }
                        if is_weapon(def) {
                            item.set_field("rarity", rarity_id(&e.rarity));
                        }
                    }
                }
            });
        item.attr(PAINT)?;

        let wear = item.wear();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            label(ui, "Wear");
            right_side(ui, |ui| {
                let color = TIER_COLORS[tier_of(wear)];
                ui.label(RichText::new(TIERS[tier_of(wear)].0).color(color));
            });
        });
        let limits = skin.map_or((0.0, 1.0), |e| (e.min, e.max));
        if let Some(new) = wear_slider(ui, wear, limits) {
            item.set_attr(WEAR, format!("{new:.6}"));
            changed = Some("wear");
        }
        if let Some(tier) = theme::segments(ui, &TIERS.map(|t| t.1), Some(tier_of(wear))) {
            let has = skin.is_none_or(|e| e.tiers.iter().any(|t| t.0 == tier));
            if has {
                item.set_attr(WEAR, random_in(range_of(skin, tier)));
            } else {
                self.fail(format!("This skin does not exist in {}", TIERS[tier].0));
            }
        }
        ui.columns(2, |ui| {
            let float = |ui: &mut Ui| {
                label(ui, "Float");
                let mut value = item.attr(WEAR).unwrap_or("0").to_owned();
                field(ui, &mut value, decimal).then_some(value)
            };
            if let Some(value) = float(&mut ui[0]) {
                item.set_attr(WEAR, if value.is_empty() { "0".into() } else { value });
                changed = Some("float");
            }
            label(&mut ui[1], "Pattern");
            ui[1].horizontal(|ui| {
                if theme::icon_button(ui, icon::SHUFFLE, "Random pattern").clicked() {
                    item.set_attr(SEED, fastrand::u32(0..1000).to_string());
                }
                let mut seed = item.attr_int(SEED);
                if field(ui, &mut seed, digits) {
                    item.set_attr(SEED, seed);
                    changed = Some("seed");
                }
            });
        });
        changed
    }

    fn edit_stickers(&mut self, ui: &mut Ui, item: &mut Item) {
        let single = item.def() == STICKER_DEF;
        section(ui, if single { "Sticker" } else { "Stickers" });
        let slots = if single {
            &STICKER_SLOTS[..1]
        } else {
            &STICKER_SLOTS[..]
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for attr in slots {
                let kit = item.attr_int(attr);
                let (rect, response) = ui.allocate_exact_size(vec2(53.0, 46.0), Sense::click());
                let t = theme::hover(ui, &response);
                let fill = theme::BAR.lerp_to_gamma(theme::HOVER, t);
                ui.painter().rect_filled(rect, 4.0, fill);
                let entry = self.catalog.sticker(&kit).cloned();
                match &entry {
                    Some(e) => tile::picture(ui, &mut self.images, &e.image, rect.shrink(3.0)),
                    None => {
                        let text = if kit.is_empty() { icon::PLUS } else { &kit };
                        let font = theme::regular(13.0);
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            text,
                            font,
                            theme::MUTED,
                        );
                    }
                }
                let tip = entry.map_or("Choose a sticker".into(), |e| {
                    format!("{}\nRight-click to remove", e.name)
                });
                let response = response.on_hover_text(tip);
                if response.clicked() {
                    let attr = (*attr).to_owned();
                    self.dialog = Some(Dialog::Sticker {
                        attr,
                        search: String::new(),
                    });
                }
                if response.secondary_clicked() && !kit.is_empty() && !single {
                    let first: u32 = attr.parse().unwrap_or(0);
                    // Kit, wear, scale and rotation belong together.
                    for part in first..first + 4 {
                        item.set_attr(&part.to_string(), "");
                    }
                }
            }
        });
    }

    pub fn sticker_dialog(&mut self, ui: &mut Ui, attr: &str, search: &mut String) -> bool {
        let mut open = true;
        let screen = ui.ctx().content_rect();
        ui.set_width((screen.width() - 200.0).min(980.0));
        ui.set_height(screen.height() - 180.0);
        ui.horizontal(|ui| {
            ui.label(title("Choose a sticker"));
            right_side(ui, |ui| open &= !ui.button("Cancel").clicked());
        });
        let focus = search.is_empty() && !ui.ctx().wants_keyboard_input();
        let changed = theme::search_box(ui, search, "Search stickers", 320.0, focus);
        let terms = crate::queue::words(search);
        let (catalog, cs2) = (self.catalog.clone(), self.settings.cs2);
        let list: Vec<_> = catalog
            .entries
            .iter()
            .filter(|e| e.kind == crate::catalog::Kind::Sticker && (cs2 || !e.cs2))
            .filter(|e| terms.iter().all(|t| e.search.contains(t.as_str())))
            .collect();
        let mut picked = None;
        tile::grid(ui, "sticker-grid", changed, list.len(), |ui, i| {
            let e = list[i];
            let tile = Tile {
                name: &e.name,
                meta: &[e.meta()],
                bar: e.bar,
                image: &e.image,
                selected: false,
                library: true,
                equipped: None,
            };
            if tile::show(ui, &mut self.images, &tile).clicked() {
                picked = Some(e.index.clone());
            }
        });
        if let Some(kit) = picked {
            open = false;
            let id = self.selection.first().cloned();
            if let Some(at) = self
                .doc
                .items
                .iter()
                .position(|i| Some(&i.id) == id.as_ref())
            {
                self.checkpoint("");
                self.doc.items[at].set_attr(attr, kit);
            }
        }
        open
    }

    fn edit_many(&mut self, ui: &mut Ui, count: usize) {
        ui.label(title(format!("{count} items selected")));
        self.actions(ui);
        section(ui, "Change all of them");
        let mut edit: Option<Change> = None;

        label(ui, "Wear");
        if let Some(tier) = theme::segments(ui, &TIERS.map(|t| t.1), None) {
            edit = Some(Box::new(move |item, entry| {
                let entry = entry.filter(|e| !e.tiers.is_empty());
                if item.attr(PAINT).is_some() {
                    // Skins without this tier get the closest one they have.
                    let tiers = entry.into_iter().flat_map(|e| e.tiers.iter().map(|t| t.0));
                    let tier = tiers.min_by_key(|t| t.abs_diff(tier)).unwrap_or(tier);
                    item.set_attr(WEAR, random_in(range_of(entry, tier)));
                }
            }));
        }
        ui.horizontal(|ui| {
            if ui.button("Random patterns").clicked() {
                edit = Some(Box::new(|item, _| {
                    if item.attr(PAINT).is_some() {
                        item.set_attr(SEED, fastrand::u32(0..1000).to_string());
                    }
                }));
            }
        });
        label(ui, "StatTrak™ (weapons and knives)");
        if let Some(choice) = theme::segments(ui, &["Add", "Remove"], None) {
            edit = Some(Box::new(move |item, _| {
                let def = item.def();
                if !has_skin(def) || is_glove(def) {
                    return;
                }
                let on = choice == 0;
                item.set_stattrak(on);
                match item.field("quality") {
                    "0" | "4" if on => item.set_field("quality", "9"),
                    "9" if !on => item.set_field("quality", "0"),
                    _ => {}
                }
            }));
        }
        label(ui, "Quality");
        if let Some(value) = named_many(ui, "all-quality", &QUALITIES) {
            edit = Some(Box::new(move |item, _| item.set_field("quality", value)));
        }
        label(ui, "Rarity");
        if let Some(value) = named_many(ui, "all-rarity", &RARITIES) {
            edit = Some(Box::new(move |item, _| item.set_field("rarity", value)));
        }

        if let Some(edit) = edit {
            self.checkpoint("");
            let mut done = 0;
            for item in &mut self.doc.items {
                if self.selection.contains(&item.id) {
                    let before = item.clone();
                    let entry = self.catalog.resolve(item).cloned();
                    edit(item, entry.as_deref());
                    done += usize::from(*item != before);
                }
            }
            self.say_undo(format!("Changed {done} item{}", plural(done)));
        }
    }
}

fn labelled<T>(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui) -> T) -> T {
    label(ui, text);
    add(ui)
}

fn named_many(ui: &mut Ui, id: &str, options: &[(&'static str, &str)]) -> Option<&'static str> {
    let mut picked = None;
    ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text("Leave as is")
        .show_ui(ui, |ui| {
            for (id, name) in options {
                if ui.selectable_label(false, *name).clicked() {
                    picked = Some(*id);
                }
            }
        });
    picked
}

fn raw_attributes(ui: &mut Ui, item: &mut Item, changed: &mut &'static str) {
    let rows: Vec<(String, String)> = item
        .attrs()
        .iter()
        .filter_map(|(k, v)| match v {
            Kv::Str(s) => Some((k.clone(), s.clone())),
            Kv::Obj(_) => None,
        })
        .collect();
    Grid::new("attributes").num_columns(3).show(ui, |ui| {
        for (key, mut value) in rows {
            ui.label(&key);
            let edit = TextEdit::singleline(&mut value).margin(Margin::symmetric(8, 6));
            if ui.add(edit.desired_width(170.0)).changed() && !value.trim().is_empty() {
                item.set_attr(&key, value);
                *changed = "raw";
            }
            if theme::icon_button(ui, icon::TRASH, "Remove this attribute").clicked() {
                item.set_attr(&key, "");
            }
            ui.end_row();
        }
    });
    let store = ui.id().with("new-attribute");
    let mut key = ui.data(|d| d.get_temp::<String>(store)).unwrap_or_default();
    ui.horizontal(|ui| {
        let edit = TextEdit::singleline(&mut key)
            .hint_text("Number")
            .margin(Margin::symmetric(8, 6));
        ui.add(edit.desired_width(80.0));
        digits(&mut key);
        let usable = !key.is_empty() && item.attr(&key).is_none();
        if ui
            .add_enabled(usable, egui::Button::new("Add attribute"))
            .clicked()
        {
            item.set_attr(&key, "0");
            key.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(store, key));
}
