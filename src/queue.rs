//! The multi-add queue: what to add, how many, and with which wear.

use std::sync::Arc;
use std::time::Instant;

use crate::catalog::{self, without_wear, Catalog, Entry, Kind, TIERS};
use crate::inventory::{Item, MUSIC, PAINT, SEED, STICKER, TINT, WEAR};
use crate::kv::Kv;

pub const MAX_QTY: u32 = 999;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wear {
    Random,
    Tier(usize),
    Exact(f32),
}

impl Wear {
    pub fn label(self) -> String {
        match self {
            Wear::Random => "Random wear".into(),
            Wear::Tier(t) => TIERS[t].0.into(),
            Wear::Exact(f) => format!("Float {f:.4}"),
        }
    }
}

#[derive(Clone)]
pub struct Row {
    pub entry: Arc<Entry>,
    pub qty: u32,
    pub wear: Wear,
    /// Empty means a random pattern for every copy.
    pub seed: String,
    pub kills: u32,
    pub name_tag: String,
    /// When it was queued, and when its count last went up by a click.
    pub born: Instant,
    pub bumped: Option<Instant>,
}

impl Row {
    /// The tier used for a skin that may not exist in the wanted one.
    fn tier(&self, wanted: usize) -> usize {
        let tiers = self.entry.tiers.iter().map(|t| t.0);
        tiers.min_by_key(|t| t.abs_diff(wanted)).unwrap_or(wanted)
    }

    pub fn set_wear(&mut self, wear: Wear) {
        self.wear = match wear {
            Wear::Tier(t) => Wear::Tier(self.tier(t)),
            Wear::Exact(f) => Wear::Exact(f.clamp(self.entry.min, self.entry.max)),
            Wear::Random => Wear::Random,
        };
    }

    pub fn make(&self, id: u64) -> Item {
        let e = &*self.entry;
        let mut item = Item::new(id, e.def);
        item.set_field("rarity", catalog::rarity_id(&e.rarity));
        match e.kind {
            Kind::Skin => {
                let (low, high) = match self.wear {
                    Wear::Random => (e.min, e.max),
                    Wear::Tier(t) => e.tier_range(t),
                    Wear::Exact(f) => (f, f),
                };
                // Stay just under the top, which belongs to the next tier.
                let wear = low + fastrand::f32() * (high - low) * 0.999;
                let seed = match self.seed.parse::<u32>() {
                    Ok(seed) => seed,
                    Err(_) => fastrand::u32(0..1000),
                };
                item.set_attr(PAINT, e.index.as_str());
                item.set_attr(SEED, seed.to_string());
                item.set_attr(WEAR, format!("{wear:.6}"));
            }
            Kind::Sticker | Kind::Patch => item.set_attr(STICKER, e.index.as_str()),
            Kind::Graffiti => {
                item.set_attr(STICKER, e.index.as_str());
                item.set_attr(TINT, e.tint.as_str());
            }
            Kind::Music => item.set_attr(MUSIC, e.index.as_str()),
            _ => {}
        }
        if e.stattrak {
            item.set_field("quality", "9");
            item.set_stattrak(true);
            item.set_attr(crate::inventory::STATTRAK, self.kills.to_string());
        } else if e.souvenir {
            item.set_field("quality", "12");
        }
        if catalog::is_knife(e.def) || catalog::is_glove(e.def) {
            item.set_field("quality", "3");
            item.set_field("rarity", "6");
        }
        if !self.name_tag.trim().is_empty() {
            item.node
                .set("custom_name", Kv::Str(self.name_tag.trim().to_owned()));
        }
        item
    }
}

pub struct Queue {
    pub rows: Vec<Row>,
    /// Wear given to newly queued skins.
    pub wear: Wear,
}

impl Default for Queue {
    fn default() -> Self {
        Queue {
            rows: Vec::new(),
            wear: Wear::Random,
        }
    }
}

impl Queue {
    pub fn total(&self) -> usize {
        self.rows.iter().map(|r| r.qty as usize).sum()
    }

    pub fn contains(&self, entry: &Entry) -> bool {
        self.rows.iter().any(|r| r.entry.key == entry.key)
    }

    pub fn row(&self, entry: &Arc<Entry>, wear: Wear) -> Row {
        let mut row = Row {
            entry: entry.clone(),
            qty: 1,
            wear: Wear::Random,
            seed: String::new(),
            kills: 0,
            name_tag: String::new(),
            born: Instant::now(),
            bumped: None,
        };
        row.set_wear(wear);
        row
    }

    /// Adds copies, or raises the count when the same thing is already queued.
    pub fn add(&mut self, entry: &Arc<Entry>, wear: Wear, qty: u32) {
        let mut new = self.row(entry, wear);
        let twin = self.rows.iter_mut().find(|r| {
            r.entry.key == entry.key
                && r.wear == new.wear
                && r.seed.is_empty()
                && r.name_tag.is_empty()
        });
        match twin {
            Some(row) => {
                row.qty = (row.qty + qty).min(MAX_QTY);
                row.bumped = Some(Instant::now());
            }
            None => {
                new.qty = qty.clamp(1, MAX_QTY);
                self.rows.push(new);
            }
        }
    }

    pub fn remove(&mut self, entry: &Entry) {
        self.rows.retain(|r| r.entry.key != entry.key);
    }

    pub fn set_all_wear(&mut self, wear: Wear) {
        self.wear = wear;
        for row in &mut self.rows {
            row.set_wear(wear);
        }
    }

    pub fn make(&self, mut next_id: u64) -> Vec<Item> {
        let mut out = Vec::with_capacity(self.total());
        for row in &self.rows {
            for _ in 0..row.qty {
                out.push(row.make(next_id));
                next_id += 1;
            }
        }
        out
    }

    /// Reads a pasted list such as "3x AK-47 | Redline (FT)", one item per
    /// line. Returns the lines that matched nothing.
    pub fn paste(&mut self, text: &str, catalog: &Catalog, cs2: bool) -> Vec<String> {
        let mut missed = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (qty, name) = split_qty(line);
            let (name, tier) = split_wear(name);
            match find(catalog, name, cs2) {
                Some(entry) => {
                    let wear = tier.map_or(self.wear, Wear::Tier);
                    self.add(&entry, wear, qty);
                }
                None => missed.push(line.to_owned()),
            }
        }
        missed
    }
}

/// "3x name", "3 x name" and "name x3" all mean three copies.
fn split_qty(line: &str) -> (u32, &str) {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        if let Some(rest) = line[digits..].trim_start().strip_prefix(['x', 'X', '×']) {
            if rest.starts_with(' ') {
                return (line[..digits].parse().unwrap_or(1), rest.trim());
            }
        }
    }
    if let Some((name, last)) = line.rsplit_once(' ') {
        if let Some(Ok(qty)) = last.strip_prefix(['x', 'X', '×']).map(str::parse) {
            return (qty, name.trim());
        }
    }
    (1, line)
}

fn split_wear(name: &str) -> (&str, Option<usize>) {
    if let Some((rest, last)) = name.strip_suffix(')').and_then(|n| n.rsplit_once('(')) {
        let last = last.trim();
        let tier = TIERS
            .iter()
            .position(|t| t.0.eq_ignore_ascii_case(last) || t.1.eq_ignore_ascii_case(last));
        if tier.is_some() {
            return (rest.trim(), tier);
        }
    }
    (without_wear(name), None)
}

pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['|', '★', '™'], " ")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn find(catalog: &Catalog, name: &str, cs2: bool) -> Option<Arc<Entry>> {
    let wanted = words(name);
    if wanted.is_empty() {
        return None;
    }
    // The shortest name holding every word is the plainest version of the item.
    catalog
        .entries
        .iter()
        .filter(|e| cs2 || !e.cs2)
        .filter(|e| wanted.iter().all(|w| e.search.contains(w.as_str())))
        .min_by_key(|e| (words(&e.name) != wanted, e.name.len()))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::sample;

    #[test]
    fn pasted_lists_are_understood() {
        let catalog = sample();
        let mut queue = Queue::default();
        let text = "3x AK-47 | Redline (FT)\n\nstattrak redline x2\nak-47\nKarambit | Doppler (Factory New)\nnope\nInheritance";
        let missed = queue.paste(text, &catalog, false);
        assert_eq!(missed, ["nope", "Inheritance"]);
        let rows: Vec<_> = queue
            .rows
            .iter()
            .map(|r| (r.entry.name.as_str(), r.qty))
            .collect();
        assert_eq!(
            rows,
            [
                ("AK-47 | Redline", 3),
                ("StatTrak™ AK-47 | Redline", 2),
                ("AK-47", 1),
                ("★ Karambit | Doppler", 1)
            ]
        );
        assert_eq!(queue.rows[0].wear, Wear::Tier(2));
    }

    #[test]
    fn made_items_respect_wear_and_ids() {
        let catalog = sample();
        let mut queue = Queue::default();
        queue.add(&catalog.entries[0], Wear::Tier(0), 40);
        // Redline has no Factory New, so it falls back to Minimal Wear.
        assert_eq!(queue.rows[0].wear, Wear::Tier(1));
        queue.add(&catalog.entries[2], Wear::Random, 1);
        let items = queue.make(10);
        assert_eq!((items.len(), items[40].id.as_str()), (41, "50"));
        assert!(items[..40].iter().all(|i| (0.1..0.15).contains(&i.wear())));
        assert_eq!(items[0].field("rarity"), "5");
        assert_eq!(items[40].field("quality"), "3");
    }

    #[test]
    fn queueing_twice_raises_the_count() {
        let catalog = sample();
        let mut queue = Queue::default();
        queue.add(&catalog.entries[0], Wear::Random, 1);
        queue.add(&catalog.entries[0], Wear::Random, 2);
        assert_eq!((queue.rows.len(), queue.total()), (1, 3));
    }
}
