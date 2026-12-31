//! Every item that can be added, built from the public CS:GO item lists.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::inventory::{
    Item, GRAFFITI_DEF, MUSIC, MUSIC_DEF, OPEN_GRAFFITI_DEF, PAINT, PATCH_DEF, STICKER,
    STICKER_DEF, TINT,
};
use crate::net;

const API: &str =
    "https://raw.githubusercontent.com/ByMykel/CSGO-API/refs/heads/main/public/api/en";
const REFRESH_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
const CACHE_FILE: &str = "catalog-v2.json";

pub const NO_RARITY: [u8; 3] = [0x3a, 0x3f, 0x4f];
const WHITE: [u8; 3] = [255; 3];
const COVERT: [u8; 3] = [0xeb, 0x4b, 0x4b];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Vanilla,
    Skin,
    Sticker,
    Agent,
    Case,
    Key,
    Music,
    Collectible,
    Patch,
    Graffiti,
    Tool,
}

/// Wear tiers: name, short name, lowest float, highest float.
pub const TIERS: [(&str, &str, f32, f32); 5] = [
    ("Factory New", "FN", 0.0, 0.07),
    ("Minimal Wear", "MW", 0.07, 0.15),
    ("Field-Tested", "FT", 0.15, 0.38),
    ("Well-Worn", "WW", 0.38, 0.45),
    ("Battle-Scarred", "BS", 0.45, 1.0),
];

pub fn tier_of(wear: f32) -> usize {
    TIERS.iter().position(|t| wear < t.3).unwrap_or(4)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub def: u32,
    /// Paint, sticker or music kit number.
    pub index: String,
    /// Colour number of a graffiti, when it has one.
    pub tint: String,
    pub image: String,
    pub rarity: String,
    /// The coloured bar in the library.
    pub bar: [u8; 3],
    /// The coloured bar in the inventory.
    pub color: [u8; 3],
    pub stattrak: bool,
    pub souvenir: bool,
    pub min: f32,
    pub max: f32,
    /// Wear tiers that exist for a skin, each with its picture.
    pub tiers: Vec<(usize, String)>,
    /// Only exists in CS2.
    pub cs2: bool,
    #[serde(skip)]
    pub search: String,
}

impl Entry {
    fn new(kind: Kind, key: String, name: String, def: u32) -> Self {
        Entry {
            key,
            kind,
            name,
            def,
            index: String::new(),
            tint: String::new(),
            image: String::new(),
            rarity: String::new(),
            bar: WHITE,
            color: NO_RARITY,
            stattrak: false,
            souvenir: false,
            min: 0.0,
            max: 1.0,
            tiers: Vec::new(),
            cs2: false,
            search: String::new(),
        }
    }

    pub fn meta(&self) -> String {
        match self.kind {
            Kind::Skin => format!("Paint {}", self.index),
            Kind::Sticker => format!("Sticker {}", self.index),
            Kind::Patch => format!("Patch {}", self.index),
            Kind::Graffiti => format!("Graffiti {}", self.index),
            Kind::Music => format!("Kit {}", self.index),
            _ => format!("def_index {}", self.def),
        }
    }

    pub fn is_popular(&self) -> bool {
        const RARE: [&str; 5] = ["Covert", "Classified", "Contraband", "Master", "Superior"];
        const FINISHES: [&str; 6] = ["doppler", "fade", "marble", "sapphire", "ruby", "emerald"];
        RARE.contains(&self.rarity.as_str()) || FINISHES.iter().any(|f| self.search.contains(f))
    }

    /// The float range of a tier, limited to what this skin allows.
    pub fn tier_range(&self, tier: usize) -> (f32, f32) {
        let (_, _, low, high) = TIERS[tier];
        let low = low.max(self.min);
        (low, high.min(self.max).max(low))
    }

    pub fn image_at(&self, wear: f32) -> &str {
        let tier = tier_of(wear);
        let nearest = self.tiers.iter().min_by_key(|(t, _)| t.abs_diff(tier));
        nearest.map_or(&self.image, |(_, image)| image)
    }

    pub fn is_knife(&self) -> bool {
        is_knife(self.def)
    }
}

const KNIVES: [u32; 20] = [
    500, 503, 505, 506, 507, 508, 509, 512, 514, 515, 516, 517, 518, 519, 520, 521, 522, 523, 525,
    526,
];
const GLOVES: [u32; 8] = [4725, 5027, 5030, 5031, 5032, 5033, 5034, 5035];

pub fn is_knife(def: u32) -> bool {
    KNIVES.contains(&def)
}

pub fn is_glove(def: u32) -> bool {
    GLOVES.contains(&def)
}

/// Guns, grenades and the default knives.
pub fn is_weapon(def: u32) -> bool {
    matches!(def, 1..=64)
}

pub fn has_skin(def: u32) -> bool {
    is_weapon(def) || is_knife(def) || is_glove(def)
}

pub fn rarity_id(name: &str) -> &'static str {
    match name {
        "Consumer Grade" | "Base Grade" => "1",
        "Industrial Grade" => "2",
        "Mil-Spec Grade" | "High Grade" | "Distinguished" => "3",
        "Restricted" | "Remarkable" | "Exceptional" => "4",
        "Classified" | "Exotic" | "Superior" => "5",
        "Covert" | "Extraordinary" | "Master" => "6",
        "Contraband" => "7",
        _ => "0",
    }
}

#[derive(Default)]
pub struct Catalog {
    pub entries: Vec<Arc<Entry>>,
    by_def: HashMap<u32, usize>,
    skins: HashMap<(u32, String), Vec<usize>>,
    kits: HashMap<(Kind, String), usize>,
}

impl Catalog {
    fn build(mut entries: Vec<Entry>) -> Self {
        let mut out = Catalog::default();
        for (i, e) in entries.iter_mut().enumerate() {
            e.search = format!("{} {} {}", e.name, e.index, e.def).to_lowercase();
            match e.kind {
                Kind::Skin => {
                    let key = (e.def, e.index.clone());
                    out.skins.entry(key).or_default().push(i);
                }
                Kind::Music => {
                    let key = format!("{}/{}", e.index, e.stattrak);
                    out.kits.insert((e.kind, key), i);
                    out.kits.entry((e.kind, e.index.clone())).or_insert(i);
                }
                Kind::Sticker | Kind::Patch => {
                    out.kits.insert((e.kind, e.index.clone()), i);
                }
                Kind::Graffiti => {
                    let tinted = format!("{}/{}", e.index, e.tint);
                    out.kits.insert((e.kind, tinted), i);
                    // Stands in when the colour is missing or unknown.
                    out.kits.entry((e.kind, e.index.clone())).or_insert(i);
                }
                _ => {
                    out.by_def.entry(e.def).or_insert(i);
                }
            }
        }
        out.entries = entries.into_iter().map(Arc::new).collect();
        out
    }

    pub fn sticker(&self, index: &str) -> Option<&Arc<Entry>> {
        let key = (Kind::Sticker, index.to_owned());
        self.kits.get(&key).map(|i| &self.entries[*i])
    }

    pub fn base(&self, def: u32) -> Option<&Arc<Entry>> {
        self.by_def.get(&def).map(|i| &self.entries[*i])
    }

    /// Plain finishes for one weapon, without the StatTrak and souvenir copies.
    pub fn finishes(&self, def: u32) -> Vec<Arc<Entry>> {
        let mut list: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Skin && e.def == def && !e.stattrak && !e.souvenir)
            .cloned()
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    /// Like `resolve`, but an unknown finish is not taken for the plain weapon.
    pub fn exact(&self, item: &Item) -> Option<&Arc<Entry>> {
        let entry = self.resolve(item)?;
        (item.attr(PAINT).is_none() || entry.kind == Kind::Skin).then_some(entry)
    }

    /// What an inventory item is.
    pub fn resolve(&self, item: &Item) -> Option<&Arc<Entry>> {
        let def = item.def();
        let paint = item.attr_int(PAINT);
        if !paint.is_empty() && has_skin(def) {
            if let Some(list) = self.skins.get(&(def, paint)) {
                let (st, sv) = (item.is_stattrak(), item.field("quality") == "12");
                let same = |i: &&usize| {
                    let e = &self.entries[**i];
                    e.stattrak == st && e.souvenir == sv
                };
                let best = list.iter().find(same).or(list.first());
                return best.map(|i| &self.entries[*i]);
            }
        }
        let kit = |kind, index| {
            let found = self.kits.get(&(kind, index));
            found.map(|i| &self.entries[*i])
        };
        let art = item.attr_int(STICKER);
        let kit = match def {
            STICKER_DEF => kit(Kind::Sticker, art),
            PATCH_DEF => kit(Kind::Patch, art),
            MUSIC_DEF => {
                let index = item.attr_int(MUSIC);
                let exact = format!("{index}/{}", item.is_stattrak());
                kit(Kind::Music, exact).or_else(|| kit(Kind::Music, index))
            }
            GRAFFITI_DEF | OPEN_GRAFFITI_DEF => {
                let tinted = format!("{art}/{}", item.attr_int(TINT));
                kit(Kind::Graffiti, tinted).or_else(|| kit(Kind::Graffiti, art))
            }
            _ => None,
        };
        kit.or_else(|| self.base(def))
    }
}

/// Whether CS:GO has a sticker, or a patch on anything that is not a weapon.
pub fn is_csgo_kit(def: u32, index: &str) -> bool {
    let kind = if has_skin(def) || def == STICKER_DEF {
        Kind::Sticker
    } else {
        Kind::Patch
    };
    !is_cs2(kind, def, index)
}

// ---- Loading -------------------------------------------------------------

#[derive(Deserialize)]
struct Raw {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    def_index: serde_json::Value,
    #[serde(default)]
    paint_index: Option<String>,
    #[serde(default)]
    color_index: Option<u32>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    rarity: Option<RawRarity>,
    #[serde(default)]
    weapon: Option<RawWeapon>,
    #[serde(default)]
    wear: Option<RawWear>,
    #[serde(default)]
    min_float: Option<f32>,
    #[serde(default)]
    max_float: Option<f32>,
    #[serde(default)]
    stattrak: Option<bool>,
    #[serde(default)]
    souvenir: Option<bool>,
}

#[derive(Deserialize)]
struct RawRarity {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
struct RawWeapon {
    #[serde(default)]
    weapon_id: Option<u32>,
}

#[derive(Deserialize)]
struct RawWear {
    #[serde(default)]
    name: Option<String>,
}

fn number(value: &serde_json::Value) -> Option<u32> {
    match value {
        serde_json::Value::String(s) => s.parse().ok(),
        other => other.as_u64().and_then(|n| u32::try_from(n).ok()),
    }
}

fn color(hex: &str) -> Option<[u8; 3]> {
    let n = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    let [_, r, g, b] = n.to_be_bytes();
    Some([r, g, b])
}

/// The numbers of everything in CS:GO itself, so that whatever is not listed
/// came with CS2.
#[derive(Default)]
struct Game {
    items: HashSet<u32>,
    kits: HashSet<u32>,
    /// Kits that are patches. CS2 gave some of their numbers to stickers.
    patches: HashSet<u32>,
    music: HashSet<u32>,
    skins: HashSet<(u32, u32)>,
}

static GAME: LazyLock<Game> = LazyLock::new(|| {
    let mut game = Game::default();
    for line in include_str!("../assets/csgo_items.txt").lines() {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap_or("");
        let mut numbers = words.flat_map(|word| {
            let (from, to) = word.split_once('-').unwrap_or((word, word));
            from.parse::<u32>().unwrap_or(1)..=to.parse::<u32>().unwrap_or(0)
        });
        match name {
            "items" => game.items.extend(numbers),
            "kits" => game.kits.extend(numbers),
            "patches" => game.patches.extend(numbers),
            "music" => game.music.extend(numbers),
            "skin" => {
                let weapon = numbers.next().unwrap_or(0);
                game.skins.extend(numbers.map(|paint| (weapon, paint)));
            }
            _ => {}
        }
    }
    game
});

pub fn without_wear(name: &str) -> &str {
    let name = name.trim_end();
    for (tier, ..) in TIERS {
        if let Some(short) = name.strip_suffix(&format!("({tier})")) {
            return short.trim_end();
        }
    }
    name
}

fn is_cs2(kind: Kind, def: u32, index: &str) -> bool {
    let index = index.parse().unwrap_or(0);
    let known = match kind {
        Kind::Skin => GAME.skins.contains(&(def, index)),
        Kind::Sticker => GAME.kits.contains(&index) && !GAME.patches.contains(&index),
        Kind::Patch | Kind::Graffiti => GAME.kits.contains(&index),
        Kind::Music => GAME.music.contains(&index),
        _ => GAME.items.contains(&def),
    };
    !known
}

fn convert(kind: Kind, raw: Vec<Raw>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut groups: HashMap<(u32, String, bool, bool), usize> = HashMap::new();
    for r in raw {
        let full = r.name.unwrap_or_default();
        let image = r.image.unwrap_or_default();
        let (st, sv) = (r.stattrak.unwrap_or(false), r.souvenir.unwrap_or(false));
        let def = match kind {
            Kind::Skin => r.weapon.and_then(|w| w.weapon_id),
            Kind::Sticker => Some(STICKER_DEF),
            Kind::Music => Some(MUSIC_DEF),
            Kind::Patch => Some(PATCH_DEF),
            Kind::Graffiti => Some(GRAFFITI_DEF),
            _ => number(&r.def_index),
        };
        let index = match kind {
            Kind::Skin => r.paint_index,
            Kind::Sticker | Kind::Music | Kind::Patch | Kind::Graffiti => {
                number(&r.def_index).map(|n| n.to_string())
            }
            _ => Some(String::new()),
        };
        let (Some(def), Some(index)) = (def, index) else {
            continue;
        };
        let tier = r.wear.and_then(|w| w.name).and_then(|name| {
            let name = name.to_lowercase();
            TIERS.iter().position(|t| t.0.to_lowercase() == name)
        });
        if kind == Kind::Skin {
            let group = (def, index.clone(), st, sv);
            if let Some(&i) = groups.get(&group) {
                if let Some(tier) = tier {
                    if tier == 0 {
                        out[i].image = image.clone();
                    }
                    out[i].tiers.push((tier, image));
                }
                continue;
            }
            groups.insert(group, out.len());
        }

        let mut e = Entry::new(kind, r.id, without_wear(&full).to_owned(), def);
        e.cs2 = is_cs2(kind, def, &index);
        // Its number was already in CS:GO, but the kit is about CS2.
        e.cs2 |= kind == Kind::Music && full.contains("Counter-Strike 2");
        e.index = index;
        e.tint = r.color_index.map_or(String::new(), |c| c.to_string());
        let rarity_color = r
            .rarity
            .as_ref()
            .and_then(|r| r.color.as_deref())
            .and_then(color);
        e.rarity = r.rarity.and_then(|r| r.name).unwrap_or_default();
        match kind {
            Kind::Vanilla => {
                if is_knife(def) {
                    e.bar = COVERT;
                    e.rarity = "Covert".into();
                }
            }
            Kind::Sticker => {}
            Kind::Case | Kind::Key => e.bar = rarity_color.unwrap_or(NO_RARITY),
            _ => {
                e.color = rarity_color.unwrap_or(NO_RARITY);
                e.bar = if is_knife(def) { COVERT } else { e.color };
            }
        }
        e.stattrak = st || (kind == Kind::Music && full.contains("StatTrak"));
        e.souvenir = sv;
        e.min = r.min_float.unwrap_or(0.0);
        e.max = r.max_float.unwrap_or(1.0);
        e.tiers.extend(tier.map(|t| (t, image.clone())));
        e.image = image;
        out.push(e);
    }
    for e in &mut out {
        e.tiers.sort_by_key(|t| t.0);
    }
    out
}

fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

fn assemble(mut entries: Vec<Entry>) -> Catalog {
    // The agents come with the editor, for a start without internet.
    if !entries.iter().any(|e| e.kind == Kind::Agent) {
        let agents =
            read(include_bytes!("../assets/agents.json")).expect("bundled agents are valid");
        entries.extend(convert(Kind::Agent, agents));
    }
    Catalog::build(entries)
}

pub enum Load {
    Ready(Catalog),
    /// Finished, with the lists that could not be downloaded.
    Done(Vec<&'static str>),
}

/// Shows the saved lists at once, then downloads new ones when they are old.
pub fn load(dir: &Path, force: bool, send: impl Fn(Load)) {
    let file = dir.join(CACHE_FILE);
    let saved: Vec<Entry> = std::fs::read(&file)
        .ok()
        .and_then(|b| read(&b).ok())
        .unwrap_or_default();
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < REFRESH_AFTER);
    if !saved.is_empty() || !fresh {
        send(Load::Ready(assemble(saved.clone())));
    }
    if fresh && !force && !saved.is_empty() {
        return send(Load::Done(Vec::new()));
    }

    let api = |name: &str| format!("{API}/{name}.json");
    let sources = [
        (Kind::Vanilla, "weapons", api("base_weapons")),
        (Kind::Skin, "skins", api("skins_not_grouped")),
        (Kind::Sticker, "stickers", api("stickers")),
        (Kind::Case, "cases", api("crates")),
        (Kind::Key, "keys", api("keys")),
        (Kind::Music, "music kits", api("music_kits")),
        (Kind::Collectible, "collectibles", api("collectibles")),
        (Kind::Agent, "agents", api("agents")),
        (Kind::Patch, "patches", api("patches")),
        (Kind::Graffiti, "graffiti", api("graffiti")),
        (Kind::Tool, "tools", api("tools")),
    ];
    let agent = net::agent();
    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|(kind, _, url)| {
                let agent = &agent;
                scope.spawn(move || {
                    let raw: Vec<Raw> = read(&net::get(agent, url)?)?;
                    Ok::<_, String>(convert(*kind, raw))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("crashed".into())))
            .collect()
    });

    let mut entries = Vec::new();
    let mut failed = Vec::new();
    for ((kind, name, _), result) in sources.iter().zip(results) {
        match result {
            Ok(list) if !list.is_empty() => entries.extend(list),
            _ => {
                failed.push(*name);
                entries.extend(saved.iter().filter(|e| e.kind == *kind).cloned());
            }
        }
    }
    // A partial result is not saved, so the next start tries again.
    if failed.is_empty() {
        if let Ok(json) = serde_json::to_vec(&entries) {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&file, json);
        }
    }
    send(Load::Ready(assemble(entries)));
    send(Load::Done(failed));
}

#[cfg(test)]
pub fn sample() -> Catalog {
    let skins = r##"[
      {"id":"a_0","name":"AK-47 | Redline (Field-Tested)","weapon":{"weapon_id":7},"paint_index":"282",
       "min_float":0.1,"max_float":0.7,"wear":{"name":"Field-Tested"},"rarity":{"name":"Classified","color":"#d32ce6"},"image":"ft"},
      {"id":"a_1","name":"AK-47 | Redline (Minimal Wear)","weapon":{"weapon_id":7},"paint_index":"282",
       "min_float":0.1,"max_float":0.7,"wear":{"name":"Minimal Wear"},"image":"mw"},
      {"id":"b_0","name":"StatTrak™ AK-47 | Redline (Field-Tested)","weapon":{"weapon_id":7},"paint_index":"282",
       "min_float":0.1,"max_float":0.7,"wear":{"name":"Field-Tested"},"stattrak":true,"image":"ft"},
      {"id":"k_0","name":"★ Karambit | Doppler (Factory New)","weapon":{"weapon_id":507},"paint_index":"418",
       "min_float":0.0,"max_float":0.08,"wear":{"name":"Factory New"},"rarity":{"name":"Covert","color":"#eb4b4b"},"image":"fn"},
      {"id":"c_0","name":"AK-47 | Inheritance (Factory New)","weapon":{"weapon_id":7},"paint_index":"1171",
       "wear":{"name":"Factory New"},"image":"x"}]"##;
    let base = r#"[{"id":"w","name":"AK-47","def_index":7,"image":"ak"}]"#;
    let mut entries = convert(Kind::Skin, read(skins.as_bytes()).unwrap());
    entries.extend(convert(Kind::Vanilla, read(base.as_bytes()).unwrap()));
    assemble(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_wears_and_flags_cs2() {
        let catalog = sample();
        let redline = &catalog.entries[0];
        assert_eq!(redline.name, "AK-47 | Redline");
        assert_eq!(redline.tiers.len(), 2);
        assert_eq!(redline.image_at(0.12), "mw");
        assert_eq!(redline.tier_range(1), (0.1, 0.15));
        assert!(!redline.cs2);
        assert!(catalog.entries.iter().any(|e| e.cs2 && e.index == "1171"));
    }

    #[test]
    fn the_game_file_separates_cs2_from_csgo() {
        let csgo = [
            (Kind::Skin, 7, "282"),
            (Kind::Skin, 5034, "10033"),
            (Kind::Sticker, STICKER_DEF, "7232"),
            (Kind::Patch, PATCH_DEF, "4580"),
            (Kind::Graffiti, GRAFFITI_DEF, "6732"),
            (Kind::Music, MUSIC_DEF, "69"),
            (Kind::Case, 4001, ""),
            (Kind::Key, 1393, ""),
            (Kind::Agent, 4613, ""),
            (Kind::Tool, 1200, ""),
            (Kind::Vanilla, 507, ""),
        ];
        for (kind, def, index) in csgo {
            assert!(!is_cs2(kind, def, index), "{kind:?} {def} {index}");
        }
        let cs2 = [
            (Kind::Skin, 7, "1171"),
            // An old finish on a knife that only got it in CS2.
            (Kind::Skin, 518, "418"),
            // Falcons, from issue 27.
            (Kind::Sticker, STICKER_DEF, "8586"),
            // A CS2 sticker with the number of a CS:GO patch.
            (Kind::Sticker, STICKER_DEF, "4580"),
            (Kind::Graffiti, GRAFFITI_DEF, "7354"),
            (Kind::Music, MUSIC_DEF, "71"),
            (Kind::Case, 4904, ""),
            (Kind::Key, 7002, ""),
            (Kind::Collectible, 4906, ""),
            (Kind::Tool, 4950, ""),
            (Kind::Vanilla, 526, ""),
        ];
        for (kind, def, index) in cs2 {
            assert!(is_cs2(kind, def, index), "{kind:?} {def} {index}");
        }
    }

    #[test]
    fn names_patches_and_graffiti() {
        let list = r#"[{"id":"g1","name":"Axes (Red)","def_index":"1697","color_index":1},
            {"id":"g2","name":"Axes (Blue)","def_index":"1697","color_index":2}]"#;
        let mut all = convert(Kind::Graffiti, read(list.as_bytes()).unwrap());
        let list = r#"[{"id":"p","name":"Patch | Banana","def_index":"4550"}]"#;
        all.extend(convert(Kind::Patch, read(list.as_bytes()).unwrap()));
        let list = r#"[{"id":"m","name":"Music Kit | Moments","def_index":"9"},
            {"id":"ms","name":"StatTrak™ Music Kit | Moments","def_index":"9"}]"#;
        all.extend(convert(Kind::Music, read(list.as_bytes()).unwrap()));
        let catalog = Catalog::build(all);
        let name = |def, tint: &str, art: &str| {
            let mut item = Item::new(1, def);
            item.set_attr(STICKER, art);
            item.set_attr(TINT, tint);
            catalog.resolve(&item).map(|e| e.name.clone())
        };
        assert_eq!(name(GRAFFITI_DEF, "2", "1697").unwrap(), "Axes (Blue)");
        assert_eq!(name(OPEN_GRAFFITI_DEF, "9", "1697").unwrap(), "Axes (Red)");
        assert_eq!(name(PATCH_DEF, "", "4550").unwrap(), "Patch | Banana");
        // What the queue writes is read back as the same item.
        let queue = crate::queue::Queue::default();
        for e in &catalog.entries {
            let item = queue.row(e, crate::queue::Wear::Random).make(1);
            assert_eq!(catalog.resolve(&item).unwrap().key, e.key);
        }
    }

    #[test]
    fn resolves_items() {
        let catalog = sample();
        let mut item = Item::new(1, 7);
        assert_eq!(catalog.resolve(&item).unwrap().name, "AK-47");
        item.set_attr(PAINT, "282.000000");
        assert_eq!(catalog.resolve(&item).unwrap().name, "AK-47 | Redline");
        item.set_stattrak(true);
        assert!(catalog.resolve(&item).unwrap().stattrak);
        assert_eq!(
            catalog.resolve(&Item::new(2, 4613)).unwrap().kind,
            Kind::Agent
        );
    }

    #[test]
    fn wear_tiers_match_the_game() {
        assert_eq!(
            [0.0, 0.07, 0.15, 0.38, 0.45, 1.0].map(tier_of),
            [0, 1, 2, 3, 4, 4]
        );
    }
}
