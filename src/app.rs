//! Application state, files, undo, the title bar and dialogs.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, vec2, Align, Align2, Color32, Context, CursorIcon, Frame, Key, Layout, Margin, Modifiers,
    Rect, ResizeDirection, RichText, Sense, Stroke, Ui, UiBuilder, ViewportCommand,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use crate::catalog::{self, Catalog, Load};
use crate::contributors::People;
use crate::inventory::{Doc, Item};
use crate::inventory_view::InventoryView;
use crate::library_view::LibraryView;
use crate::net::Images;
use crate::queue::Queue;
use crate::steam::Import;
use crate::theme::{self, muted, primary, title, ACCENT, LINE, MUTED, PANEL, RED};

const UNDO_STEPS: usize = 100;
const TITLE_HEIGHT: f32 = 48.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Inventory,
    Library,
    Contributors,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub last_file: Option<PathBuf>,
    pub scale: f32,
    pub cs2: bool,
    pub animations: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            last_file: None,
            scale: 1.0,
            cs2: false,
            animations: true,
        }
    }
}

#[derive(Clone)]
pub enum Next {
    Close,
    Pick,
    Open(PathBuf),
    New,
}

pub enum Dialog {
    Unsaved(Next),
    ChangedOnDisk,
    Paste {
        text: String,
        missed: Vec<String>,
    },
    /// Choosing a sticker for this attribute on the selected item.
    Sticker {
        attr: String,
        search: String,
    },
    Import(Box<Import>),
    About,
}

struct Toast {
    text: String,
    color: Color32,
    undo: bool,
    born: Instant,
    until: Instant,
}

pub struct Snapshot {
    doc: Doc,
    selection: BTreeSet<String>,
}

pub struct App {
    dir: PathBuf,
    pub settings: Settings,
    pub images: Images,
    pub catalog: Arc<Catalog>,
    loads: Receiver<Load>,
    pub loading: bool,

    pub doc: Doc,
    /// Goes up on every change, so views know when to rebuild their lists.
    pub rev: u64,
    path: Option<PathBuf>,
    disk_time: Option<SystemTime>,
    dirty: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(String, Instant)>,

    pub page: Page,
    pub selection: BTreeSet<String>,
    pub inventory: InventoryView,
    pub library: LibraryView,
    pub queue: Queue,
    pub people: People,
    pub dialog: Option<Dialog>,
    pub focus_search: bool,
    toast: Option<Toast>,
    may_close: bool,
    #[cfg(feature = "shots")]
    shots: shots::Shots,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        let dir = std::env::var_os("CSGO_INV_EDITOR_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::data_local_dir().map(|d| d.join("csgo-inventory-editor")))
            .unwrap_or_else(|| PathBuf::from("."));
        let mut app = App::offline(ctx, dir);
        app.load_catalog(ctx, false);
        app
    }

    /// Everything except downloading the item lists.
    fn offline(ctx: &Context, dir: PathBuf) -> Self {
        theme::install(ctx);
        let settings: Settings = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        ctx.set_zoom_factor(settings.scale.clamp(0.6, 1.6));
        theme::set_animations(ctx, settings.animations);
        let last = settings.last_file.clone().filter(|p| p.is_file());
        let mut app = App {
            images: Images::new(ctx, dir.join("images")),
            catalog: Arc::default(),
            loads: channel().1,
            loading: false,
            dir,
            settings,
            doc: Doc::default(),
            rev: 0,
            path: None,
            disk_time: None,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            page: Page::Inventory,
            selection: BTreeSet::new(),
            inventory: InventoryView::default(),
            library: LibraryView::default(),
            queue: Queue::default(),
            people: People::default(),
            dialog: None,
            focus_search: false,
            toast: None,
            may_close: false,
            #[cfg(feature = "shots")]
            shots: shots::Shots::default(),
        };
        if let Some(path) = last {
            app.open(&path);
            app.toast = None;
        }
        app
    }

    fn load_catalog(&mut self, ctx: &Context, force: bool) {
        let (tx, rx) = channel();
        self.loads = rx;
        self.loading = true;
        let (ctx, dir) = (ctx.clone(), self.dir.clone());
        std::thread::spawn(move || {
            catalog::load(&dir, force, |step| {
                let _ = tx.send(step);
                ctx.request_repaint();
            });
        });
    }

    pub fn save_settings(&self) {
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(json) = serde_json::to_vec_pretty(&self.settings) {
            let _ = std::fs::write(self.dir.join("settings.json"), json);
        }
    }

    // ---- Messages --------------------------------------------------------

    fn show_toast(&mut self, text: String, color: Color32, undo: bool, seconds: u64) {
        let until = Instant::now() + Duration::from_secs(seconds);
        self.toast = Some(Toast {
            text,
            color,
            undo,
            born: Instant::now(),
            until,
        });
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.show_toast(text.into(), ACCENT, false, 4);
    }

    pub fn say_undo(&mut self, text: impl Into<String>) {
        self.show_toast(text.into(), ACCENT, true, 7);
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.show_toast(text.into(), RED, false, 9);
    }

    // ---- Editing ---------------------------------------------------------

    /// Call before changing the document. Repeated edits with the same key
    /// (typing in one box, dragging one slider) become a single undo step.
    pub fn checkpoint(&mut self, key: &str) {
        let now = Instant::now();
        let same = self.last_edit.as_ref().is_some_and(|(last, at)| {
            !key.is_empty() && last == key && now - *at < Duration::from_secs(2)
        });
        if !same {
            self.undo.push(self.snapshot());
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = Some((key.to_owned(), now));
        self.dirty = true;
        self.rev += 1;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            doc: self.doc.clone(),
            selection: self.selection.clone(),
        }
    }

    fn step(&mut self, back: bool) {
        let now = self.snapshot();
        let (from, to) = match back {
            true => (&mut self.undo, &mut self.redo),
            false => (&mut self.redo, &mut self.undo),
        };
        if let Some(state) = from.pop() {
            to.push(now);
            self.doc = state.doc;
            self.selection = state.selection;
            self.last_edit = None;
            self.dirty = true;
            self.rev += 1;
        }
    }

    pub fn add_items(&mut self, items: Vec<Item>) {
        if items.is_empty() {
            return;
        }
        self.checkpoint("");
        let count = items.len();
        self.selection = items.iter().map(|i| i.id.clone()).collect();
        self.doc.items.extend(items);
        self.say_undo(format!("Added {count} item{}", plural(count)));
    }

    pub fn remove_selected(&mut self) {
        let count = self.selection.len();
        if count == 0 {
            return;
        }
        self.checkpoint("");
        let gone = std::mem::take(&mut self.selection);
        self.doc.items.retain(|i| !gone.contains(&i.id));
        self.say_undo(format!("Removed {count} item{}", plural(count)));
    }

    pub fn duplicate_selected(&mut self) {
        let mut id = self.doc.next_id();
        let mut copies = Vec::new();
        for item in &self.doc.items {
            if self.selection.contains(&item.id) {
                let mut copy = item.clone();
                copy.id = id.to_string();
                // Two items cannot sit in the same loadout slot.
                copy.node.remove("equipped_state");
                copies.push(copy);
                id += 1;
            }
        }
        self.add_items(copies);
    }

    // ---- Files -----------------------------------------------------------

    fn open(&mut self, path: &Path) {
        let read = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| String::from_utf8(b).map_err(|_| "it is not a text file".to_owned()))
            .and_then(|text| Doc::parse(&text));
        match read {
            Err(e) => self.fail(format!("Could not open {}: {e}", file_name(path))),
            Ok(doc) => {
                let count = doc.items.len();
                self.reset(doc);
                self.path = Some(path.to_owned());
                self.disk_time = modified(path);
                self.settings.last_file = Some(path.to_owned());
                self.save_settings();
                self.say(format!("Opened {count} item{}", plural(count)));
            }
        }
    }

    fn reset(&mut self, doc: Doc) {
        self.doc = doc;
        self.path = None;
        self.disk_time = None;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.selection.clear();
        self.page = Page::Inventory;
        self.rev += 1;
    }

    /// Returns true once the file is written.
    fn save(&mut self, choose: bool, overwrite: bool) -> bool {
        let path = match self.path.clone().filter(|_| !choose) {
            Some(path) => path,
            None => {
                let picked = rfd::FileDialog::new()
                    .set_title("Save inventory")
                    .set_file_name("inventory.txt")
                    .add_filter("Inventory", &["txt", "vdf"])
                    .save_file();
                let Some(path) = picked else { return false };
                path
            }
        };
        let current = self.path.as_ref() == Some(&path);
        if current && !overwrite && path.exists() && modified(&path) != self.disk_time {
            self.dialog = Some(Dialog::ChangedOnDisk);
            return false;
        }
        if let Err(e) = write_safely(&path, &self.doc.serialize()) {
            self.fail(format!("Could not save: {e}"));
            return false;
        }
        self.disk_time = modified(&path);
        self.settings.last_file = Some(path.clone());
        self.path = Some(path);
        self.dirty = false;
        self.last_edit = None;
        self.save_settings();
        self.say("Saved");
        true
    }

    fn ask(&mut self, ctx: &Context, next: Next) {
        if self.dirty {
            self.dialog = Some(Dialog::Unsaved(next));
        } else {
            self.go(ctx, next);
        }
    }

    fn go(&mut self, ctx: &Context, next: Next) {
        match next {
            Next::Close => {
                self.may_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Next::Open(path) => self.open(&path),
            Next::New => {
                self.reset(Doc::default());
                self.settings.last_file = None;
                self.save_settings();
            }
            Next::Pick => {
                let picked = rfd::FileDialog::new()
                    .set_title("Open inventory.txt")
                    .add_filter("Inventory", &["txt", "vdf"])
                    .pick_file();
                if let Some(path) = picked {
                    self.open(&path);
                }
            }
        }
    }

    pub fn ask_open(&mut self, ctx: &Context) {
        self.ask(ctx, Next::Pick);
    }

    // ---- Frame -----------------------------------------------------------

    fn poll(&mut self, ctx: &Context) {
        self.images.poll(ctx);
        while let Ok(step) = self.loads.try_recv() {
            match step {
                Load::Ready(catalog) => {
                    self.catalog = Arc::new(catalog);
                    self.rev += 1;
                }
                Load::Done(failed) => {
                    self.loading = false;
                    if !failed.is_empty() {
                        let list = failed.join(", ");
                        self.fail(format!(
                            "Could not download: {list}. Try Refresh item lists."
                        ));
                    }
                }
            }
        }
    }

    fn keys(&mut self, ctx: &Context) {
        if self.dialog.is_some() {
            return;
        }
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let ctrl = Modifiers::COMMAND;
        if pressed(ctrl | Modifiers::SHIFT, Key::S) {
            self.save(true, false);
        }
        if pressed(ctrl, Key::S) {
            self.save(false, false);
        }
        if pressed(ctrl, Key::O) {
            self.ask(ctx, Next::Pick);
        }
        if pressed(ctrl, Key::F) {
            self.focus_search = true;
        }
        if pressed(ctrl, Key::Num1) {
            self.go_to(Page::Inventory);
        }
        if pressed(ctrl, Key::Num2) {
            self.go_to(Page::Library);
        }
        if pressed(ctrl, Key::Num3) {
            self.go_to(Page::Contributors);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if pressed(ctrl | Modifiers::SHIFT, Key::Z) || pressed(ctrl, Key::Y) {
            self.step(false);
        }
        if pressed(ctrl, Key::Z) {
            self.step(true);
        }
        if self.page == Page::Inventory {
            if pressed(ctrl, Key::A) {
                self.select_visible();
            }
            if pressed(ctrl, Key::D) {
                self.duplicate_selected();
            }
            if pressed(Modifiers::NONE, Key::Delete) {
                self.remove_selected();
            }
            if pressed(Modifiers::NONE, Key::Escape) {
                self.selection.clear();
            }
        }
    }

    fn title_bar(&mut self, ctx: &Context) {
        let frame = Frame::new().fill(theme::BAR);
        egui::TopBottomPanel::top("title")
            .exact_height(TITLE_HEIGHT)
            .frame(frame)
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let drag = ui.interact(bar, ui.id().with("drag"), Sense::click_and_drag());
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if drag.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }

                let mut left = ui.new_child(
                    UiBuilder::new()
                        .max_rect(bar.with_min_x(bar.left() + 16.0))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left.label(RichText::new("CS:GO Inventory Editor").font(theme::semi(14.0)));
                let mut right = ui.new_child(
                    UiBuilder::new()
                        .max_rect(bar)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                right.spacing_mut().item_spacing.x = 0.0;
                if window_button(&mut right, icon::X, true) {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                let glyph = if maximized {
                    icon::CORNERS_IN
                } else {
                    icon::SQUARE
                };
                if window_button(&mut right, glyph, false) {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if window_button(&mut right, icon::MINUS, false) {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                right.add_space(12.0);
                right.spacing_mut().item_spacing.x = 8.0;
                self.file_buttons(ctx, &mut right);
            });
    }

    fn file_buttons(&mut self, ctx: &Context, ui: &mut Ui) {
        let menu = egui::Button::new(RichText::new(icon::GEAR_SIX).size(16.0));
        let menu = menu.min_size(vec2(32.0, 32.0));
        egui::containers::menu::MenuButton::from_button(menu)
            .config(
                egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
            )
            .ui(ui, |ui| self.settings_menu(ctx, ui));

        let save = match self.dirty {
            true => primary("Save"),
            false => egui::Button::new("Save"),
        };
        let can_save = self.dirty || self.path.is_none();
        if ui
            .add_enabled(can_save, save)
            .on_hover_text("Ctrl+S")
            .clicked()
        {
            self.save(false, false);
        }
        if ui.button("Open").on_hover_text("Ctrl+O").clicked() {
            self.ask(ctx, Next::Pick);
        }
        let import = ui.button("Import from Steam");
        let import = import.on_hover_text("Copy the CS2 inventory of any public profile");
        if import.clicked() {
            self.dialog = Some(Dialog::Import(Box::default()));
        }
        ui.add_space(4.0);
        ui.add_enabled_ui(!self.redo.is_empty(), |ui| {
            if theme::icon_button(ui, icon::ARROW_U_UP_RIGHT, "Redo (Ctrl+Y)").clicked() {
                self.step(false);
            }
        });
        ui.add_enabled_ui(!self.undo.is_empty(), |ui| {
            if theme::icon_button(ui, icon::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)").clicked() {
                self.step(true);
            }
        });
        ui.add_space(4.0);
        let name = self
            .path
            .as_deref()
            .map_or("New inventory".into(), file_name);
        let text = if self.dirty {
            format!("{name}, not saved")
        } else {
            name
        };
        let color = if self.dirty { ACCENT } else { MUTED };
        let shown = ui.label(RichText::new(text).color(color));
        if let Some(path) = &self.path {
            shown.on_hover_text(path.display().to_string());
        }
    }

    fn settings_menu(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.set_min_width(230.0);
        if ui.button("New inventory").clicked() {
            self.ask(ctx, Next::New);
            ui.close();
        }
        if ui.button("Save as...").clicked() {
            ui.close();
            self.save(true, false);
        }
        if ui
            .add_enabled(!self.loading, egui::Button::new("Refresh item lists"))
            .clicked()
        {
            self.load_catalog(ctx, true);
            ui.close();
        }
        let animations = ui.checkbox(&mut self.settings.animations, "Animations");
        if animations.changed() {
            theme::set_animations(ctx, self.settings.animations);
            self.save_settings();
        }
        ui.separator();
        if ui.button("About").clicked() {
            self.dialog = Some(Dialog::About);
            ui.close();
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut open = true;
        let mut then = None;
        let frame = Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, theme::HOVER))
            .corner_radius(8)
            .inner_margin(Margin::same(20));
        let modal = egui::Modal::new(egui::Id::new("dialog"))
            .frame(frame)
            .show(ctx, |ui| match &mut dialog {
                Dialog::Unsaved(next) => {
                    ui.set_width(380.0);
                    ui.label(title("Save your changes?"));
                    ui.label(muted("This inventory has changes that are not saved yet."));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(primary("Save")).clicked() {
                            open = false;
                            then = Some((true, next.clone()));
                        }
                        if ui.add(egui::Button::new("Discard changes")).clicked() {
                            open = false;
                            then = Some((false, next.clone()));
                        }
                        open &= !ui.button("Cancel").clicked();
                    });
                }
                Dialog::ChangedOnDisk => {
                    ui.set_width(430.0);
                    ui.label(title("The file changed since you opened it"));
                    ui.label(muted(
                        "The game probably saved it. Saving now replaces what the game wrote. \
                         Close CS:GO before you edit to avoid this.",
                    ));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Replace the file").clicked() {
                            open = false;
                            self.save(false, true);
                        }
                        if ui
                            .add(egui::Button::new("Discard my changes and reload"))
                            .clicked()
                        {
                            open = false;
                            if let Some(path) = self.path.clone() {
                                self.open(&path);
                            }
                        }
                        open &= !ui.button("Cancel").clicked();
                    });
                }
                Dialog::Paste { text, missed } => open = self.paste_dialog(ui, text, missed),
                Dialog::Sticker { attr, search } => open = self.sticker_dialog(ui, attr, search),
                Dialog::Import(import) => open = self.import_dialog(ui, import),
                Dialog::About => {
                    ui.set_width(400.0);
                    ui.label(title("CS:GO Inventory Editor"));
                    ui.label(muted(concat!("Version ", env!("CARGO_PKG_VERSION"))));
                    ui.label("Made by drico");
                    ui.label("Edits the inventory.txt used by csgo_gc.");
                    ui.hyperlink_to(
                        "Source code",
                        "https://github.com/dricotec/csgo_gc_inventory-editor",
                    );
                    ui.hyperlink_to(
                        "Item data by ByMykel",
                        "https://github.com/ByMykel/CSGO-API",
                    );
                    ui.add_space(8.0);
                    open &= !ui.button("Close").clicked();
                }
            });
        open &= !modal.should_close();
        if open && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
        if let Some((save, next)) = then {
            if !save || self.save(false, false) {
                self.dirty = false;
                self.go(ctx, next);
            }
        }
    }

    fn toast(&mut self, ctx: &Context) {
        const FADE: f32 = 0.25;
        let Some(toast) = &self.toast else { return };
        let left = toast.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.toast = None;
            return;
        }
        // Wait quietly until it is time to fade out.
        let fade = Duration::from_secs_f32(theme::secs(FADE));
        ctx.request_repaint_after(left.saturating_sub(fade).max(Duration::from_millis(8)));
        let leaving = match left < fade {
            true => left.as_secs_f32() / FADE,
            false => 1.0,
        };
        let t = theme::progress(ctx, toast.born, FADE).min(leaving);
        let (mut undo, mut view) = (false, false);
        egui::Area::new("toast".into())
            .anchor(Align2::LEFT_BOTTOM, vec2(250.0, -20.0 + (1.0 - t) * 24.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.set_opacity(t);
                Frame::new()
                    .fill(theme::RAISED)
                    .stroke(Stroke::new(1.0_f32, theme::HOVER))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(560.0);
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4.0, toast.color);
                            ui.label(&toast.text);
                            undo = toast.undo && ui.button("Undo").clicked();
                            let away = toast.undo && self.page == Page::Library;
                            view = away && ui.button("View").clicked();
                        });
                    });
            });
        if undo {
            self.step(true);
        }
        if view {
            self.page = Page::Inventory;
            self.inventory.show_newest();
        }
        if undo || view {
            self.toast = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.frame(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_settings();
    }
}

impl App {
    fn frame(&mut self, ctx: &Context) {
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.may_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Unsaved(Next::Close));
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(path) = dropped {
            self.ask(ctx, Next::Open(path));
        }
        self.keys(ctx);
        self.title_bar(ctx);
        match self.page {
            Page::Inventory => self.inventory_page(ctx),
            Page::Library => self.library_page(ctx),
            Page::Contributors => self.contributors_page(ctx),
        }
        self.focus_search = false;
        self.dialogs(ctx);
        self.toast(ctx);
        resize_edges(ctx);
        #[cfg(feature = "shots")]
        self.shoot(ctx);
    }
}

pub fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Keeps the old file as .bak and never leaves a half-written inventory.
fn write_safely(path: &Path, text: &str) -> std::io::Result<()> {
    let with = |extra: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(extra);
        PathBuf::from(name)
    };
    let temp = with(".tmp");
    std::fs::write(&temp, text)?;
    if path.exists() {
        std::fs::copy(path, with(".bak"))?;
    }
    std::fs::rename(&temp, path)
}

fn window_button(ui: &mut Ui, glyph: &str, close: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(46.0, TITLE_HEIGHT), Sense::click());
    if response.hovered() {
        let fill = if close { theme::HOVER } else { theme::RAISED };
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let color = if response.hovered() {
        Color32::WHITE
    } else {
        MUTED
    };
    let font = theme::regular(15.0);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, glyph, font, color);
    response.clicked()
}

/// The window has no system frame, so its edges are made draggable here.
fn resize_edges(ctx: &Context) {
    let (maximized, pointer, pressed) = ctx.input(|i| {
        let maximized = i.viewport().maximized.unwrap_or(false);
        (
            maximized,
            i.pointer.hover_pos(),
            i.pointer.primary_pressed(),
        )
    });
    let screen = ctx.content_rect();
    let border = Stroke::new(1.0_f32, LINE);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "edge".into()));
    if maximized {
        return;
    }
    painter.rect_stroke(screen, 0.0, border, egui::StrokeKind::Inside);
    let Some(at) = pointer.filter(|p| screen.contains(*p)) else {
        return;
    };
    let inner: Rect = screen.shrink(5.0);
    let (w, e) = (at.x < inner.left(), at.x > inner.right());
    let (n, s) = (at.y < inner.top(), at.y > inner.bottom());
    let (direction, cursor) = match (n, s, w, e) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (ResizeDirection::North, CursorIcon::ResizeVertical),
        (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeVertical),
        (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeHorizontal),
        (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeHorizontal),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

#[cfg(feature = "shots")]
#[path = "shots.rs"]
mod shots;

#[cfg(test)]
#[path = "ui_tests.rs"]
mod ui_tests;
