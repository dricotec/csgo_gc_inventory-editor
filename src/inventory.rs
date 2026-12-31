//! The inventory file. Items keep their whole KeyValues node, so anything the
//! editor does not know about survives a save.

use crate::kv::{self, Kv, Obj};

pub const PAINT: &str = "6";
pub const SEED: &str = "7";
pub const WEAR: &str = "8";
pub const STATTRAK: &str = "80";
pub const STATTRAK_TYPE: &str = "81";
pub const STICKER: &str = "113";
pub const MUSIC: &str = "166";
pub const TINT: &str = "233";
pub const SPRAYS_LEFT: &str = "232";
pub const STICKER_DEF: u32 = 1209;
pub const PATCH_DEF: u32 = 4609;
pub const GRAFFITI_DEF: u32 = 1348;
/// A graffiti that was unsealed.
pub const OPEN_GRAFFITI_DEF: u32 = 1349;
pub const MUSIC_DEF: u32 = 1314;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub node: Obj,
}

impl Item {
    pub fn new(id: u64, def: u32) -> Self {
        let mut node = Obj::default();
        for (key, value) in [
            ("inventory", "3"),
            ("def_index", &def.to_string()),
            ("level", "1"),
            ("quality", "0"),
            ("flags", "0"),
            ("origin", "8"),
            ("in_use", "0"),
            ("rarity", "0"),
        ] {
            node.set(key, Kv::Str(value.to_owned()));
        }
        Item {
            id: id.to_string(),
            node,
        }
    }

    pub fn field(&self, key: &str) -> &str {
        self.node.str(key).unwrap_or("")
    }

    pub fn set_field(&mut self, key: &str, value: impl Into<String>) {
        self.node.set(key, Kv::Str(value.into()));
    }

    pub fn def(&self) -> u32 {
        self.field("def_index").trim().parse().unwrap_or(0)
    }

    pub fn attrs(&self) -> &[(String, Kv)] {
        self.node.obj("attributes").map_or(&[], |o| &o.0)
    }

    pub fn attr(&self, id: &str) -> Option<&str> {
        self.node.obj("attributes")?.str(id)
    }

    /// Whole-number attributes are stored as "44.000000"; this gives "44".
    pub fn attr_int(&self, id: &str) -> String {
        whole(self.attr(id).unwrap_or(""))
    }

    /// An empty value removes the attribute.
    pub fn set_attr(&mut self, id: &str, value: impl Into<String>) {
        let value = value.into();
        let attrs = self.node.obj_mut("attributes");
        if value.trim().is_empty() {
            attrs.remove(id);
        } else {
            attrs.set(id, Kv::Str(value));
        }
        if attrs.0.is_empty() {
            self.node.remove("attributes");
        }
    }

    pub fn wear(&self) -> f32 {
        let wear = self.attr(WEAR).and_then(|v| v.trim().parse().ok());
        wear.filter(|w: &f32| w.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0)
    }

    pub fn is_stattrak(&self) -> bool {
        self.attr(STATTRAK).is_some()
    }

    pub fn set_stattrak(&mut self, on: bool) {
        for id in [STATTRAK, STATTRAK_TYPE] {
            if !on {
                self.set_attr(id, "");
            } else if self.attr(id).is_none() {
                self.set_attr(id, "0");
            }
        }
    }

    pub fn equipped(&self, class: &str) -> bool {
        self.node
            .obj("equipped_state")
            .is_some_and(|o| o.get(class).is_some())
    }

    pub fn is_equipped(&self) -> bool {
        self.node
            .obj("equipped_state")
            .is_some_and(|o| !o.0.is_empty())
    }
}

pub fn whole(value: &str) -> String {
    let value = value.trim();
    match value.split_once('.') {
        Some((int, frac)) if frac.bytes().all(|b| b == b'0') => int.to_owned(),
        _ => value.to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    /// The file with the items taken out.
    shell: Obj,
    /// Keys leading from the top of the file to the item list.
    path: Vec<String>,
    pub items: Vec<Item>,
}

impl Default for Doc {
    fn default() -> Self {
        Doc {
            shell: Obj::default(),
            path: vec!["items".into()],
            items: Vec::new(),
        }
    }
}

impl Doc {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut shell = kv::parse(text)?;
        let find = |o: &Obj| {
            ["items", "Items"]
                .into_iter()
                .find(|k| o.obj(k).is_some())
                .map(str::to_owned)
        };
        let mut path = Vec::new();
        if let Some(key) = find(&shell) {
            path.push(key);
        } else if let [(root, Kv::Obj(inner))] = shell.0.as_slice() {
            if let Some(key) = find(inner) {
                path = vec![root.clone(), key];
            }
        }
        if path.is_empty() {
            let bare = |(k, v): &(String, Kv)| {
                k.parse::<u64>().is_ok() && matches!(v, Kv::Obj(o) if o.get("def_index").is_some())
            };
            if !shell.0.iter().all(bare) {
                return Err("this does not look like a csgo_gc inventory".into());
            }
            // csgo_gc only reads items inside "items", so the block is added.
            let mut fixed = Obj::default();
            fixed.set("items", Kv::Obj(shell));
            shell = fixed;
            path.push("items".into());
        }

        let list = path.iter().fold(&mut shell, |o, k| o.obj_mut(k));
        let mut items = Vec::new();
        list.0.retain(|(key, value)| match value {
            Kv::Obj(node) => {
                items.push(Item {
                    id: key.clone(),
                    node: node.clone(),
                });
                false
            }
            Kv::Str(_) => true,
        });
        items.sort_by_key(|i| i.id.parse::<u64>().unwrap_or(u64::MAX));
        Ok(Doc { shell, path, items })
    }

    pub fn serialize(&self) -> String {
        let mut root = self.shell.clone();
        let list = self.path.iter().fold(&mut root, |o, k| o.obj_mut(k));
        for item in &self.items {
            list.0.push((item.id.clone(), Kv::Obj(item.node.clone())));
        }
        kv::write(&root)
    }

    pub fn next_id(&self) -> u64 {
        let ids = self.items.iter().filter_map(|i| i.id.parse::<u64>().ok());
        ids.max().unwrap_or(0) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#""items"
{
	"2"
	{
		"def_index"		"507"
		"custom_name"		"my knife"
		"attributes"
		{
			"6"		"38.000000"
		}
	}
}
"default_equips"
{
	"61"
	{
		"class_id"		"3"
	}
}
"#;

    #[test]
    fn saving_keeps_name_tags_and_default_equips() {
        assert_eq!(Doc::parse(SAMPLE).unwrap().serialize(), SAMPLE);
    }

    #[test]
    fn edits_only_touch_what_changed() {
        let mut doc = Doc::parse(SAMPLE).unwrap();
        assert_eq!(doc.items[0].attr_int(PAINT), "38");
        assert_eq!(doc.next_id(), 3);
        doc.items[0].set_stattrak(true);
        doc.items[0].set_stattrak(false);
        assert_eq!(doc.serialize(), SAMPLE);
    }

    #[test]
    fn reads_wrapped_and_bare_files() {
        for text in [
            "\"inventory\" { \"items\" { \"1\" { \"def_index\" \"7\" } } }",
            "\"1\" { \"def_index\" \"7\" }",
            "{ \"1\" { \"def_index\" \"7\" } }",
        ] {
            let doc = Doc::parse(text).unwrap();
            assert_eq!(doc.items[0].def(), 7);
            assert_eq!(Doc::parse(&doc.serialize()).unwrap(), doc);
            assert!(doc.serialize().contains("\"items\""));
        }
        assert!(Doc::parse("").unwrap().items.is_empty());
        assert!(Doc::parse("\"settings\" { \"a\" \"1\" }").is_err());
    }
}
