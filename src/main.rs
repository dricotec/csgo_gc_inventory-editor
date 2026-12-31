#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod catalog;
mod contributors;
mod inspector;
mod inventory;
mod inventory_view;
mod kv;
mod library_view;
mod net;
mod queue;
mod sidebar;
mod steam;
mod theme;
mod tile;

use eframe::egui;

fn main() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.ico"))
        .map(|i| i.to_rgba8())
        .map(|i| egui::IconData {
            width: i.width(),
            height: i.height(),
            rgba: i.into_raw(),
        })
        .unwrap_or_default();
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CS:GO Inventory Editor")
            .with_inner_size([1560.0, 900.0])
            .with_min_inner_size([980.0, 620.0])
            .with_decorations(false)
            .with_icon(icon),
        centered: true,
        ..Default::default()
    };
    // Screenshots are taken out of sight, without taking over the keyboard.
    #[cfg(feature = "shots")]
    if std::env::var_os("CSGO_INV_EDITOR_SHOTS").is_some() {
        options.centered = false;
        options.viewport = options
            .viewport
            .with_position([-4000.0, 0.0])
            .with_active(false)
            .with_taskbar(false);
    }
    eframe::run_native(
        "CS:GO Inventory Editor",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))),
    )
}
