//! Copies the items of a public Steam inventory.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, vec2, Context, RichText, Ui};
use serde::Deserialize;

use crate::app::{plural, App, Page};
use crate::catalog::{is_csgo_kit, without_wear, Catalog, Entry};
use crate::inventory::{
    Item, MUSIC, OPEN_GRAFFITI_DEF, PAINT, SEED, SPRAYS_LEFT, STATTRAK, STICKER, TINT, WEAR,
};
use crate::inventory_view::right_side;
use crate::kv::Kv;
use crate::net;
use crate::queue::{Queue, Wear};
use crate::theme::{self, muted, primary, title, MUTED};
use crate::tile::{self, Tile};

/// The account number 0 as a SteamID64.
const FIRST_ID: u64 = 76_561_197_960_265_728;
const MAX_PAGES: usize = 50;

// ---- Who -------------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum Who {
    Id(u64),
    /// The custom part of a profile address.
    Name(String),
}

/// Reads a SteamID in any common form, a profile address, a trade link or a
/// custom profile name.
fn who(text: &str) -> Option<Who> {
    let text = text.trim();
    let account = |n: u64| (n > 0 && n <= u64::from(u32::MAX)).then(|| Who::Id(FIRST_ID + n));
    if let Some(rest) = text.strip_prefix("STEAM_") {
        let mut parts = rest.split(':').skip(1).map(str::parse::<u64>);
        let (low, high) = (parts.next()?.ok()?, parts.next()?.ok()?);
        return account(high.checked_mul(2)?.checked_add(low)?);
    }
    if let Some(rest) = text.strip_prefix("[U:1:") {
        return account(rest.strip_suffix(']')?.parse().ok()?);
    }
    let address = text.split_once("://").map_or(text, |(_, rest)| rest);
    let address = address.strip_prefix("www.").unwrap_or(address);
    let word = match address.split_once('/') {
        None => address,
        Some((host, path)) => {
            if !host.eq_ignore_ascii_case("steamcommunity.com") {
                return None;
            }
            if let Some((_, partner)) = path.split_once("partner=") {
                let digits = partner.split('&').next()?;
                return account(digits.parse().ok()?);
            }
            let mut parts = path.split(['/', '?', '#']);
            match (parts.next()?, parts.next()?) {
                ("profiles", id) if id.parse::<u64>().is_ok() => id,
                ("id", name) => return valid(name).then(|| Who::Name(name.to_owned())),
                _ => return None,
            }
        }
    };
    match word.parse::<u64>() {
        Ok(id) if id > FIRST_ID && word.len() == 17 => Some(Who::Id(id)),
        _ => valid(word).then(|| Who::Name(word.to_owned())),
    }
}

fn valid(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    (2..=32).contains(&name.len()) && name.bytes().all(plain)
}

// ---- Download --------------------------------------------------------------

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    assets: Vec<Asset>,
    #[serde(default)]
    descriptions: Vec<Description>,
    #[serde(default)]
    asset_properties: Vec<Properties>,
    #[serde(default)]
    more_items: Option<u32>,
    #[serde(default)]
    last_assetid: Option<String>,
}

#[derive(Deserialize)]
struct Asset {
    assetid: String,
    classid: String,
    instanceid: String,
}

#[derive(Deserialize)]
struct Description {
    classid: String,
    instanceid: String,
    #[serde(default)]
    market_hash_name: String,
    #[serde(default)]
    icon_url: String,
    #[serde(default)]
    actions: Vec<Action>,
}

#[derive(Deserialize)]
struct Action {
    #[serde(default)]
    link: String,
}

#[derive(Deserialize)]
struct Properties {
    assetid: String,
    #[serde(default)]
    asset_properties: Vec<Property>,
}

#[derive(Deserialize)]
struct Property {
    propertyid: u32,
    #[serde(default)]
    string_value: Option<String>,
}

const CERTIFICATE: u32 = 6;

/// One item as Steam describes it.
pub struct Raw {
    name: String,
    icon: String,
    cert: Option<Cert>,
}

fn read(answer: Answer) -> Vec<Raw> {
    let certs: HashMap<_, _> = answer
        .asset_properties
        .into_iter()
        .filter_map(|p| {
            let mut all = p.asset_properties.into_iter();
            let cert = all.find(|p| p.propertyid == CERTIFICATE)?;
            Some((p.assetid, cert.string_value?))
        })
        .collect();
    let about: HashMap<_, _> = answer
        .descriptions
        .iter()
        .map(|d| ((&d.classid, &d.instanceid), d))
        .collect();
    let assets = answer.assets.iter();
    assets
        .filter_map(|a| {
            let d = about.get(&(&a.classid, &a.instanceid))?;
            // Items that are all alike have it in the inspect link instead.
            let link = || {
                let links = d.actions.iter();
                links
                    .filter_map(|a| a.link.split_once("econ_action_preview%20"))
                    .find_map(|(_, hex)| Cert::read(hex))
            };
            let own = certs.get(&a.assetid).and_then(|hex| Cert::read(hex));
            Some(Raw {
                name: d.market_hash_name.clone(),
                icon: d.icon_url.clone(),
                cert: own.or_else(link),
            })
        })
        .collect()
}

fn fetch(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    // Steam answers "too many requests" when a request accepts compression
    // without naming a language.
    let sent = agent.get(url).header("accept-language", "en").call();
    let mut response = sent.map_err(|e| match e {
        ureq::Error::StatusCode(401 | 403) => {
            "This inventory is private. Its owner has to make it public first.".to_owned()
        }
        ureq::Error::StatusCode(429) => {
            "Steam wants a break after too many requests. Try again in a few minutes.".to_owned()
        }
        ureq::Error::StatusCode(404) => "Steam does not know this profile.".to_owned(),
        ureq::Error::StatusCode(code) => format!("Steam had a problem (error {code}). Try again."),
        _ => "Could not reach Steam. Check your internet connection.".to_owned(),
    })?;
    let body = response.body_mut().with_config().limit(200 << 20);
    body.read_to_vec().map_err(|e| e.to_string())
}

fn download(who: Who) -> Result<Vec<Raw>, String> {
    let agent = net::agent();
    let id = match who {
        Who::Id(id) => id,
        Who::Name(name) => {
            let url = format!("https://steamcommunity.com/id/{name}?xml=1");
            let page = fetch(&agent, &url)?;
            let page = String::from_utf8_lossy(&page);
            let id = page
                .split_once("<steamID64>")
                .and_then(|(_, rest)| rest.split_once('<'))
                .and_then(|(id, _)| id.trim().parse().ok());
            id.ok_or("Steam does not know this profile.")?
        }
    };
    let mut out = Vec::new();
    let mut start = String::new();
    for page in 0..MAX_PAGES {
        if page > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        let url =
            format!("https://steamcommunity.com/inventory/{id}/730/2?l=english&count=2000{start}");
        // An empty inventory is answered with "null".
        let answer: Option<Answer> = serde_json::from_slice(&fetch(&agent, &url)?)
            .map_err(|_| "Steam sent something unexpected. Try again.")?;
        let Some(answer) = answer else { break };
        let next = answer.last_assetid.clone();
        let more = answer.more_items == Some(1);
        out.extend(read(answer));
        match next.filter(|n| more && n.bytes().all(|b| b.is_ascii_digit())) {
            Some(next) => start = format!("&start_assetid={next}"),
            None => break,
        }
    }
    Ok(out)
}

// ---- Certificates ------------------------------------------------------------

/// The exact item, as CS2 writes it into inspect links: a protobuf message
/// between a zero byte and a checksum, all mixed with the first byte.
#[derive(Debug, Default, PartialEq)]
struct Cert {
    def: u32,
    paint: u32,
    rarity: u32,
    quality: u32,
    wear: f32,
    seed: u32,
    kills: Option<u32>,
    name_tag: String,
    music: u32,
    stickers: Vec<Applied>,
}

#[derive(Debug, Default, PartialEq)]
struct Applied {
    slot: u32,
    kit: u32,
    wear: f32,
    tint: u32,
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Float(f32),
}

impl Field<'_> {
    fn number(&self) -> u32 {
        match self {
            Field::Number(n) => u32::try_from(*n).unwrap_or(0),
            _ => 0,
        }
    }
}

/// Splits a protobuf message into its numbered fields.
fn fields(mut data: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    fn number(data: &mut &[u8]) -> Option<u64> {
        let mut out = 0;
        for shift in (0..64).step_by(7) {
            let (first, rest) = data.split_first()?;
            *data = rest;
            out |= u64::from(first & 127) << shift;
            if first & 128 == 0 {
                return Some(out);
            }
        }
        None
    }
    fn take<'a>(data: &mut &'a [u8], count: u64) -> Option<&'a [u8]> {
        let (part, rest) = data.split_at_checked(usize::try_from(count).ok()?)?;
        *data = rest;
        Some(part)
    }
    let mut out = Vec::new();
    while !data.is_empty() {
        let tag = number(&mut data)?;
        let field = match tag & 7 {
            0 => Field::Number(number(&mut data)?),
            1 => Field::Bytes(take(&mut data, 8)?),
            2 => {
                let count = number(&mut data)?;
                Field::Bytes(take(&mut data, count)?)
            }
            5 => Field::Float(f32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?)),
            _ => return None,
        };
        out.push((tag >> 3, field));
    }
    Some(out)
}

impl Cert {
    fn read(hex: &str) -> Option<Cert> {
        let hex = hex.trim().as_bytes();
        if hex.len() < 14 || !hex.len().is_multiple_of(2) {
            return None;
        }
        let digit = |b: u8| char::from(b).to_digit(16);
        let bytes = hex.chunks(2).map(|pair| {
            let byte = digit(pair[0])? * 16 + digit(pair[1])?;
            u8::try_from(byte).ok()
        });
        let bytes: Vec<u8> = bytes.collect::<Option<_>>()?;
        let plain: Vec<u8> = bytes.iter().map(|b| b ^ bytes[0]).collect();

        let mut cert = Cert::default();
        for (id, field) in fields(&plain[1..plain.len() - 4])? {
            match (id, &field) {
                (3, _) => cert.def = field.number(),
                (4, _) => cert.paint = field.number(),
                (5, _) => cert.rarity = field.number(),
                (6, _) => cert.quality = field.number(),
                (7, _) => cert.wear = f32::from_bits(field.number()),
                (8, _) => cert.seed = field.number(),
                (10, _) => cert.kills = Some(field.number()),
                (11, Field::Bytes(text)) => {
                    cert.name_tag = String::from_utf8_lossy(text).into_owned();
                }
                (12, Field::Bytes(data)) => {
                    let mut applied = Applied::default();
                    for (id, field) in fields(data)? {
                        match (id, &field) {
                            (1, _) => applied.slot = field.number(),
                            (2, _) => applied.kit = field.number(),
                            (3, Field::Float(wear)) => applied.wear = *wear,
                            (6, _) => applied.tint = field.number(),
                            _ => {}
                        }
                    }
                    cert.stickers.push(applied);
                }
                (17, _) => cert.music = field.number(),
                _ => {}
            }
        }
        (cert.def > 0).then_some(cert)
    }

    fn item(&self) -> Item {
        let mut item = Item::new(0, self.def);
        item.set_field("rarity", self.rarity.to_string());
        item.set_field("quality", self.quality.to_string());
        if self.paint > 0 {
            item.set_attr(PAINT, self.paint.to_string());
            item.set_attr(SEED, self.seed.to_string());
            let wear = if self.wear.is_finite() {
                self.wear
            } else {
                0.0
            };
            item.set_attr(WEAR, format!("{:.9}", wear.clamp(0.0, 1.0)));
        }
        if let Some(kills) = self.kills {
            item.set_stattrak(true);
            item.set_attr(STATTRAK, kills.to_string());
        }
        // The file has no way to write a quote inside a text.
        let tag = self.name_tag.replace(['"', '\n', '\r'], "");
        if !tag.trim().is_empty() {
            item.node.set("custom_name", Kv::Str(tag));
        }
        if self.music > 0 {
            item.set_attr(MUSIC, self.music.to_string());
        }
        if self.def == OPEN_GRAFFITI_DEF {
            // Steam does not say how many are left, so it starts full.
            item.set_attr(SPRAYS_LEFT, "50");
        }
        // CS2 lets several stickers share a place, CS:GO does not.
        let mut free: Vec<u32> = (0..SLOTS).collect();
        for sticker in self.stickers.iter().filter(|s| s.kit > 0) {
            let wanted = free.iter().position(|s| *s == sticker.slot);
            if free.is_empty() {
                break;
            }
            let slot = free.remove(wanted.unwrap_or(0));
            item.set_attr(&slot_attr(slot), sticker.kit.to_string());
            if sticker.wear > 0.0 {
                item.set_attr(&wear_attr(slot), format!("{:.6}", sticker.wear));
            }
            if sticker.tint > 0 {
                item.set_attr(TINT, sticker.tint.to_string());
            }
        }
        item
    }
}

const SLOTS: u32 = 5;

fn slot_attr(slot: u32) -> String {
    (STICKER.parse::<u32>().unwrap_or(0) + slot * 4).to_string()
}

fn wear_attr(slot: u32) -> String {
    (STICKER.parse::<u32>().unwrap_or(0) + slot * 4 + 1).to_string()
}

// ---- Matching ----------------------------------------------------------------

pub struct Found {
    item: Item,
    entry: Arc<Entry>,
    chosen: bool,
}

impl Found {
    /// The item to add. Without CS2 items, CS2 stickers come off as well.
    fn copy(&self, id: u64, cs2: bool) -> Item {
        let mut item = self.item.clone();
        item.id = id.to_string();
        if !cs2 {
            for slot in 0..SLOTS {
                let attr = slot_attr(slot);
                let kit = item.attr_int(&attr);
                if !kit.is_empty() && !is_csgo_kit(item.def(), &kit) {
                    item.set_attr(&attr, "");
                    item.set_attr(&wear_attr(slot), "");
                }
            }
        }
        item
    }
}

/// Finds the items in the catalog. The second part counts the unknown ones.
fn find(raw: Vec<Raw>, catalog: &Catalog) -> (Vec<Found>, usize) {
    let mut icons = HashMap::new();
    let mut names = HashMap::new();
    for e in &catalog.entries {
        let icon = e.image.rsplit('/').next().unwrap_or("");
        icons.entry(icon).or_insert(e);
        names.entry(e.name.to_lowercase()).or_insert(e);
    }
    let total = raw.len();
    let queue = Queue::default();
    let mut found = Vec::new();
    // Steam lists the newest first, the inventory file the oldest.
    for raw in raw.into_iter().rev() {
        let (item, entry) = match &raw.cert {
            Some(cert) => {
                let item = cert.item();
                let entry = catalog.exact(&item).cloned();
                (item, entry)
            }
            None => {
                let by_icon = icons
                    .get(raw.icon.as_str())
                    .filter(|_| !raw.icon.is_empty());
                let name = without_wear(&raw.name).to_lowercase();
                let entry = by_icon.or_else(|| names.get(&name));
                let Some(entry) = entry else { continue };
                let item = queue.row(entry, Wear::Random).make(0);
                (item, Some(Arc::clone(entry)))
            }
        };
        if let Some(entry) = entry {
            found.push(Found {
                item,
                entry,
                chosen: true,
            });
        }
    }
    let unknown = total - found.len();
    (found, unknown)
}

// ---- Window --------------------------------------------------------------------

#[derive(Default)]
pub struct Import {
    text: String,
    cs2: bool,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Asking,
    Loading(Receiver<Result<Vec<Raw>, String>>),
    Failed(String),
    Ready {
        found: Vec<Found>,
        unknown: usize,
    },
}

impl Import {
    fn start(&mut self, ctx: &Context) {
        let Some(who) = who(&self.text) else {
            let text = "This is not a Steam profile. Paste a profile link or a SteamID.";
            self.state = State::Failed(text.into());
            return;
        };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(download(who));
            ctx.request_repaint();
        });
        self.state = State::Loading(rx);
    }

    /// Shows a saved answer from Steam.
    #[cfg(feature = "shots")]
    pub fn saved(bytes: &[u8], catalog: &Catalog) -> Option<Self> {
        let raw = read(serde_json::from_slice(bytes).ok()?);
        let (found, unknown) = find(raw, catalog);
        Some(Import {
            text: "https://steamcommunity.com/id/example".into(),
            cs2: false,
            state: State::Ready { found, unknown },
        })
    }
}

impl App {
    pub fn import_dialog(&mut self, ui: &mut Ui, import: &mut Import) -> bool {
        let mut open = true;
        let ready = matches!(import.state, State::Ready { .. });
        if ready {
            let screen = ui.ctx().content_rect();
            ui.set_width((screen.width() - 200.0).min(980.0));
            ui.set_height(screen.height() - 180.0);
        } else {
            ui.set_width(520.0);
        }
        ui.horizontal(|ui| {
            ui.label(title("Import a CS2 inventory"));
            right_side(ui, |ui| open &= !ui.button("Cancel").clicked());
        });
        ui.label(muted(
            "Paste a Steam profile link or a SteamID. The inventory has to be public.",
        ));

        let result = match &import.state {
            State::Loading(rx) => rx.try_recv().ok(),
            _ => None,
        };
        match result {
            Some(Ok(raw)) if raw.is_empty() => {
                import.state = State::Failed("This inventory has no CS2 items.".into());
            }
            Some(Ok(raw)) => {
                let (found, unknown) = find(raw, &self.catalog);
                import.state = State::Ready { found, unknown };
            }
            Some(Err(text)) => import.state = State::Failed(text),
            None => {}
        }

        let loading = matches!(import.state, State::Loading(_));
        // Without the item lists nothing could be recognised.
        let usable = !loading && self.catalog.entries.len() > 100;
        ui.horizontal(|ui| {
            let width = ui.available_width() - 110.0;
            let edit = egui::TextEdit::singleline(&mut import.text)
                .hint_text(muted("steamcommunity.com/id/name"))
                .margin(egui::Margin::symmetric(10, 7));
            let edit = ui.add_enabled(!loading, edit.desired_width(width - 20.0));
            if matches!(import.state, State::Asking) && import.text.is_empty() {
                edit.request_focus();
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let find = if ready {
                egui::Button::new("Look up")
            } else {
                primary("Look up")
            };
            let find = find.min_size(vec2(100.0, 32.0));
            let can = usable && !import.text.trim().is_empty();
            let clicked = ui.add_enabled(can, find).clicked();
            if can && (clicked || enter) {
                import.start(ui.ctx());
            }
        });

        match &mut import.state {
            State::Asking => {
                ui.checkbox(&mut import.cs2, "Include CS2 items");
                if self.loading && !usable {
                    ui.label(muted("Waiting for the item lists to download."));
                }
            }
            State::Loading(_) => {
                ui.checkbox(&mut import.cs2, "Include CS2 items");
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(MUTED));
                    ui.label(muted("Reading the inventory from Steam"));
                });
            }
            State::Failed(text) => {
                ui.checkbox(&mut import.cs2, "Include CS2 items");
                ui.label(RichText::new(text.as_str()).color(theme::RED));
            }
            State::Ready { found, unknown } => {
                let changed = ui
                    .checkbox(&mut import.cs2, "Include CS2 items")
                    .on_hover_text("They may not work in CS:GO.")
                    .changed();
                if self.import_list(ui, found, *unknown, import.cs2, changed) {
                    open = false;
                }
            }
        }
        open
    }

    /// The items that were found. True once they have been added.
    fn import_list(
        &mut self,
        ui: &mut Ui,
        found: &mut [Found],
        unknown: usize,
        cs2: bool,
        reset: bool,
    ) -> bool {
        let shown: Vec<usize> = (0..found.len())
            .filter(|i| cs2 || !found[*i].entry.cs2)
            .collect();
        let chosen = shown.iter().filter(|i| found[**i].chosen).count();
        let skipped = found.len() - shown.len();
        let mut notes = Vec::new();
        if skipped > 0 {
            notes.push(format!("{skipped} CS2 item{} skipped", plural(skipped)));
        }
        if unknown > 0 {
            notes.push(format!("{unknown} that cannot be copied, such as charms"));
        }
        let mut done = false;
        ui.horizontal(|ui| {
            let text = format!("{} item{} found", shown.len(), plural(shown.len()));
            ui.label(text);
            ui.label(muted(notes.join(", ")));
            right_side(ui, |ui| {
                let text = format!("Add {chosen} item{}", plural(chosen));
                let add = primary(text).min_size(vec2(130.0, 32.0));
                done = ui.add_enabled(chosen > 0, add).clicked();
                let all = chosen == shown.len();
                let text = if all { "Select none" } else { "Select all" };
                if ui
                    .add_enabled(!shown.is_empty(), egui::Button::new(text))
                    .clicked()
                {
                    for i in &shown {
                        found[*i].chosen = !all;
                    }
                }
            });
        });
        if shown.is_empty() {
            ui.add_space(40.0);
            let text = "Nothing in this inventory exists in CS:GO.";
            ui.vertical_centered(|ui| ui.label(muted(text)));
        }
        let mut clicked = None;
        tile::grid(ui, "import", reset, shown.len(), |ui, i| {
            let one = &found[shown[i]];
            let paint = one.item.attr(PAINT).is_some();
            let meta = match paint {
                true => format!("Float {:.4}", one.item.wear()),
                false => one.entry.meta(),
            };
            let tile = Tile {
                name: &one.entry.name,
                meta: &[meta],
                bar: one.entry.bar,
                image: one.entry.image_at(one.item.wear()),
                selected: one.chosen,
                library: false,
                equipped: None,
            };
            if tile::show(ui, &mut self.images, &tile).clicked() {
                clicked = Some(shown[i]);
            }
        });
        if let Some(i) = clicked {
            found[i].chosen = !found[i].chosen;
        }
        if done {
            let first = self.doc.next_id();
            let chosen = shown.iter().map(|i| &found[*i]).filter(|f| f.chosen);
            let items = (first..).zip(chosen).map(|(id, f)| f.copy(id, cs2));
            let items: Vec<Item> = items.collect();
            debug_assert_eq!(
                items.iter().map(|i| &i.id).collect::<HashSet<_>>().len(),
                items.len()
            );
            self.add_items(items);
            self.page = Page::Inventory;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_every_kind_of_profile() {
        let id = |n| Some(Who::Id(n));
        let name = |n: &str| Some(Who::Name(n.into()));
        let gabe = 76561197960287930;
        for text in [
            "76561197960287930",
            " https://steamcommunity.com/profiles/76561197960287930/inventory/#730 ",
            "http://www.steamcommunity.com/profiles/76561197960287930",
            "steamcommunity.com/profiles/76561197960287930?l=english",
            "https://steamcommunity.com/tradeoffer/new/?partner=22202&token=abc",
            "STEAM_0:0:11101",
            "[U:1:22202]",
        ] {
            assert_eq!(who(text), id(gabe), "{text}");
        }
        for text in ["some-name", "https://steamcommunity.com/id/some-name/"] {
            assert_eq!(who(text), name("some-name"), "{text}");
        }
        for text in [
            "",
            "https://example.com/id/some-name",
            "https://steamcommunity.com.example.com/id/some-name",
            "https://steamcommunity.com/market",
            "steamcommunity.com/id/a?b=../..",
            "two words",
        ] {
            assert_eq!(who(text), None, "{text}");
        }
    }

    /// Writes a certificate the way Steam does.
    fn hex(message: &[u8]) -> String {
        let bytes = [&[0], message, &[1, 2, 3, 4]].concat();
        bytes.iter().map(|b| format!("{:02X}", b ^ 0x5A)).collect()
    }

    fn redline(paint: u16) -> String {
        let mut m = vec![0x18, 7, 0x20, paint as u8 & 127 | 128, (paint >> 7) as u8];
        m.extend([0x28, 5, 0x30, 9, 0x38]);
        let mut bits = 0.2_f32.to_bits();
        while bits > 127 {
            m.push(bits as u8 & 127 | 128);
            bits >>= 7;
        }
        m.push(bits as u8);
        m.extend([0x40, 42, 0x48, 0, 0x50, 64]);
        m.extend(b"\x5A\x04a\"bc");
        // A CS:GO sticker with wear, a CS2 one, and one in a used place.
        m.extend([0x62, 9, 8, 2, 16, 76, 0x1D]);
        m.extend(0.5_f32.to_le_bytes());
        m.extend([0x62, 5, 8, 1, 16, 0x8A, 0x43]);
        m.extend([0x62, 4, 8, 2, 16, 60]);
        hex(&m)
    }

    #[test]
    fn copies_an_item_exactly() {
        let answer = format!(
            r#"{{"assets":[{{"assetid":"3","classid":"c","instanceid":"0"}},
              {{"assetid":"2","classid":"b","instanceid":"0"}},
              {{"assetid":"1","classid":"a","instanceid":"0"}}],
             "descriptions":[{{"classid":"a","instanceid":"0","market_hash_name":"x","icon_url":"i"}},
              {{"classid":"b","instanceid":"0","market_hash_name":"y","icon_url":"i"}},
              {{"classid":"c","instanceid":"0","market_hash_name":"Unheard of","icon_url":"i"}}],
             "asset_properties":[
              {{"assetid":"1","asset_properties":[{{"propertyid":6,"string_value":"{}"}}]}},
              {{"assetid":"2","asset_properties":[{{"propertyid":6,"string_value":"{}"}}]}}]}}"#,
            redline(282),
            redline(1171)
        );
        let raw = read(serde_json::from_str(&answer).unwrap());
        let (found, unknown) = find(raw, &crate::catalog::sample());
        assert_eq!((found.len(), unknown), (2, 1));
        assert!(!found[0].entry.cs2 && found[0].entry.stattrak);
        assert!(found[1].entry.cs2);

        let item = found[0].copy(12, false);
        assert_eq!((item.id.as_str(), item.def()), ("12", 7));
        assert_eq!((item.field("quality"), item.field("rarity")), ("9", "5"));
        assert_eq!(item.field("custom_name"), "abc");
        let attr = |id| item.attr(id).unwrap_or("");
        assert_eq!(
            (attr(PAINT), attr(SEED), attr(STATTRAK)),
            ("282", "42", "64")
        );
        assert_eq!(item.wear(), 0.2);
        // Places 0, 1 and 2: the CS2 sticker is gone.
        assert_eq!((attr("113"), attr("117"), attr("121")), ("60", "", "76"));
        assert_eq!(attr("122"), "0.500000");
        let with = found[0].copy(12, true);
        assert_eq!(with.attr("117"), Some("8586"));
    }

    #[test]
    fn damaged_certificates_are_ignored() {
        let good = redline(282);
        for end in 0..good.len() {
            let _ = Cert::read(&good[..end]);
        }
        for bad in ["", "zz", "%propid:6%", "FFFFFFFFFFFFFFFFFFFF", "ééééééééé"] {
            assert_eq!(Cert::read(bad), None);
        }
    }
}
