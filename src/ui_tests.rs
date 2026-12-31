//! Drives the real interface with fake mouse and keyboard input.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    pos2, vec2, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect,
};

use super::{App, Dialog, Page};
use crate::catalog::sample;

const ADD_BUTTON: Pos2 = pos2(1190.0, 825.0);

const FILE: &str = "\"items\"\n{\n\t\"5\"\n\t{\n\t\t\"def_index\"\t\t\"7\"\n\t\t\"quality\"\t\t\"0\"\n\t\t\"custom_name\"\t\t\"tag\"\n\t\t\"attributes\"\n\t\t{\n\t\t\t\"6\"\t\t\"282.000000\"\n\t\t\t\"8\"\t\t\"0.2\"\n\t\t}\n\t}\n}\n\"default_equips\"\n{\n\t\"61\"\n\t{\n\t\t\"slot_id\"\t\t\"2\"\n\t}\n}\n";

struct Ui {
    ctx: Context,
    app: App,
    dir: PathBuf,
    time: f64,
}

impl Ui {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("csgo-inv-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("inventory.txt"), FILE).unwrap();
        let ctx = Context::default();
        let mut app = App::offline(&ctx, dir.clone());
        app.catalog = Arc::new(sample());
        app.open(&dir.join("inventory.txt"));
        let mut ui = Ui {
            ctx,
            app,
            dir,
            time: 0.0,
        };
        ui.frame(vec![], Modifiers::NONE);
        ui.frame(vec![], Modifiers::NONE);
        ui
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        // Far enough apart that two clicks are not a double click.
        self.time += 0.5;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
            time: Some(self.time),
            events,
            modifiers,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| self.app.frame(ctx));
    }

    fn click(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)], modifiers);
        for pressed in [true, false] {
            let button = PointerButton::Primary;
            self.frame(
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
                modifiers,
            );
        }
        self.frame(vec![], Modifiers::NONE);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event], modifiers);
        self.frame(vec![], Modifiers::NONE);
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.join("inventory.txt")).unwrap()
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn tile(column: usize) -> Pos2 {
    pos2(344.0 + 188.0 * column as f32, 200.0)
}

#[test]
fn queue_add_undo_and_save() {
    let mut ui = Ui::new("queue");
    ui.click(pos2(115.0, 128.0), Modifiers::NONE);
    assert!(ui.app.page == Page::Library);
    ui.key(Key::Num1, Modifiers::COMMAND);
    assert!(ui.app.page == Page::Inventory);
    ui.key(Key::Num2, Modifiers::COMMAND);
    assert!(ui.app.page == Page::Library);

    ui.click(tile(0), Modifiers::NONE);
    ui.click(tile(0), Modifiers::NONE);
    assert_eq!((ui.app.queue.rows.len(), ui.app.queue.total()), (1, 2));
    ui.click(tile(2), Modifiers::SHIFT);
    assert_eq!((ui.app.queue.rows.len(), ui.app.queue.total()), (3, 4));

    ui.click(ADD_BUTTON, Modifiers::NONE);
    assert_eq!((ui.app.doc.items.len(), ui.app.queue.total()), (5, 0));
    assert_eq!(ui.app.doc.items[4].id, "9");

    ui.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.app.doc.items.len(), 1);
    ui.key(Key::Y, Modifiers::COMMAND);
    assert_eq!(ui.app.doc.items.len(), 5);

    ui.key(Key::S, Modifiers::COMMAND);
    let saved = ui.file();
    assert!(!ui.app.dirty);
    assert!(saved.starts_with(FILE.split("\t}\n}").next().unwrap()));
    assert!(saved.contains("\"default_equips\"") && saved.contains("\"9\""));
    assert_eq!(
        std::fs::read_to_string(ui.dir.join("inventory.txt.bak")).unwrap(),
        FILE
    );
}

#[test]
fn select_duplicate_and_delete() {
    let mut ui = Ui::new("select");
    ui.click(tile(0), Modifiers::NONE);
    assert_eq!(ui.app.selection.len(), 1);
    assert!(!ui.app.dirty, "looking at an item must not change it");
    ui.key(Key::D, Modifiers::COMMAND);
    assert_eq!(ui.app.doc.items.len(), 2);
    ui.key(Key::A, Modifiers::COMMAND);
    assert_eq!(ui.app.selection.len(), 2);
    ui.key(Key::Delete, Modifiers::NONE);
    assert!(ui.app.doc.items.is_empty());
    ui.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.app.doc.items.len(), 2);
}

#[test]
fn never_overwrites_a_file_the_game_changed() {
    let mut ui = Ui::new("conflict");
    ui.click(tile(0), Modifiers::NONE);
    ui.key(Key::D, Modifiers::COMMAND);
    let theirs = FILE.replace("tag", "from the game");
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(ui.dir.join("inventory.txt"), &theirs).unwrap();
    ui.key(Key::S, Modifiers::COMMAND);
    assert!(matches!(ui.app.dialog, Some(Dialog::ChangedOnDisk)));
    assert_eq!(ui.file(), theirs);
}

#[test]
fn a_damaged_file_leaves_the_open_one_alone() {
    let mut ui = Ui::new("damaged");
    let bad = ui.dir.join("bad.txt");
    std::fs::write(&bad, "\"items\" { \"1\" {").unwrap();
    ui.app.open(&bad);
    assert_eq!(ui.app.doc.items.len(), 1);
    assert_eq!(ui.app.path, Some(ui.dir.join("inventory.txt")));
}

#[test]
fn animations_run_and_then_let_the_app_rest() {
    let mut ui = Ui::new("animation");
    let next = |ui: &mut Ui| {
        ui.time += 0.02;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
            time: Some(ui.time),
            ..Default::default()
        };
        let output = ui.ctx.run(input, |ctx| ui.app.frame(ctx));
        output.viewport_output[&eframe::egui::ViewportId::ROOT].repaint_delay
    };
    ui.app.images = crate::net::Images::idle();
    ui.app.toast = None;
    ui.app.go_to(Page::Library);
    next(&mut ui);
    assert!(next(&mut ui).is_zero(), "the page should be fading in");
    std::thread::sleep(std::time::Duration::from_millis(700));
    for _ in 0..40 {
        next(&mut ui);
    }
    assert!(
        !next(&mut ui).is_zero(),
        "nothing moves, so nothing should redraw"
    );
}

/// Fills the inventory with this many items, numbered from 1.
fn fill(ui: &mut Ui, count: u64) {
    let items = (1..=count).map(|i| crate::inventory::Item::new(i, 7));
    ui.app.doc.items = items.collect();
    ui.app.rev += 1;
    ui.frame(vec![], Modifiers::NONE);
}

#[test]
fn select_multiple_without_holding_a_key() {
    let mut ui = Ui::new("multiple");
    fill(&mut ui, 6);
    ui.click(tile(0), Modifiers::NONE);
    ui.click(tile(2), Modifiers::NONE);
    assert_eq!(ui.app.selection.len(), 1);
    ui.app.inventory.multi = true;
    ui.click(tile(0), Modifiers::NONE);
    ui.click(tile(1), Modifiers::NONE);
    assert_eq!(ui.app.selection.len(), 3);
    ui.click(tile(1), Modifiers::NONE);
    assert_eq!(ui.app.selection.len(), 2);
    ui.key(Key::Delete, Modifiers::NONE);
    let left: Vec<_> = ui.app.doc.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(left, ["2", "4", "5", "6"]);
}

#[test]
fn deleting_keeps_the_scroll_position() {
    let mut ui = Ui::new("scroll");
    fill(&mut ui, 400);
    let wheel = Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -6000.0),
        modifiers: Modifiers::NONE,
    };
    ui.frame(vec![Event::PointerMoved(tile(0)), wheel], Modifiers::NONE);
    for _ in 0..20 {
        ui.frame(vec![], Modifiers::NONE);
    }
    let pick = |ui: &mut Ui| -> u64 {
        ui.click(tile(0), Modifiers::NONE);
        ui.app.selection.first().unwrap().parse().unwrap()
    };
    let before = pick(&mut ui);
    assert!(before > 40, "the list should have scrolled, got {before}");
    ui.key(Key::Delete, Modifiers::NONE);
    assert_eq!(ui.app.doc.items.len(), 399);
    // The next item moved up into the place of the deleted one.
    assert_eq!(pick(&mut ui), before + 1);
}
