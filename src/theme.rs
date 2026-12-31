//! Colours, fonts and the few shared controls.

use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    self, emath::TSTransform, Align2, Button, Color32, Context, CornerRadius, CursorIcon, FontData,
    FontDefinitions, FontFamily, FontId, Margin, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextStyle, Ui, Vec2,
};
use egui_phosphor::regular as icon;

pub const BG: Color32 = Color32::from_rgb(9, 9, 10);
pub const BAR: Color32 = Color32::from_rgb(4, 4, 5);
pub const PANEL: Color32 = Color32::from_rgb(14, 14, 16);
pub const RAISED: Color32 = Color32::from_rgb(25, 25, 28);
pub const HOVER: Color32 = Color32::from_rgb(38, 38, 43);
pub const LINE: Color32 = Color32::from_rgb(33, 33, 37);
pub const TEXT: Color32 = Color32::from_rgb(228, 228, 231);
pub const MUTED: Color32 = Color32::from_rgb(147, 147, 156);
/// The only accent: the interface is black and white. Colour is left to wear,
/// rarity and errors.
pub const ACCENT: Color32 = Color32::WHITE;
pub const RED: Color32 = Color32::from_rgb(0xeb, 0x6b, 0x6b);

pub const TIER_COLORS: [Color32; 5] = [
    Color32::from_rgb(0x59, 0xd6, 0x6c),
    Color32::from_rgb(0x8d, 0xdd, 0x6f),
    Color32::from_rgb(0xd6, 0xc0, 0x5a),
    Color32::from_rgb(0xe3, 0x8a, 0x4f),
    Color32::from_rgb(0xe1, 0x67, 0x67),
];

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let base = fonts.families[&FontFamily::Proportional].clone();
    let dir = std::env::var_os("WINDIR").map(|d| std::path::PathBuf::from(d).join("Fonts"));
    let mut load = |name: &str, file: &str| {
        let bytes = dir.as_ref().and_then(|d| std::fs::read(d.join(file)).ok());
        bytes.map(|b| {
            let data = Arc::new(FontData::from_owned(b));
            fonts.font_data.insert(name.to_owned(), data);
            name.to_owned()
        })
    };
    let body = load("segoe", "segoeui.ttf");
    let semi = load("segoe-semi", "seguisb.ttf");
    let symbols = load("segoe-symbol", "seguisym.ttf");
    let family = |first: Option<String>| -> Vec<String> {
        first
            .into_iter()
            .chain(base.iter().cloned())
            .chain(symbols.clone())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Name("semi".into()), family(semi));
    fonts
        .families
        .insert(FontFamily::Proportional, family(body));
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, semi_id(20.0)),
            (TextStyle::Body, regular(14.0)),
            (TextStyle::Button, regular(14.0)),
            (TextStyle::Small, regular(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.animation_time = 0.14;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.35;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size = Vec2::new(40.0, 32.0);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.combo_height = 340.0;
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating: false,
            bar_inner_margin: 4.0,
            bar_outer_margin: 0.0,
            ..egui::style::ScrollStyle::solid()
        };

        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0_f32, HOVER);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = BAR;
        v.text_edit_bg_color = Some(BAR);
        v.faint_bg_color = PANEL;
        v.selection.bg_fill = Color32::from_rgb(0x4a, 0x4a, 0x52);
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        v.hyperlink_color = ACCENT;
        let radius = CornerRadius::same(4);
        let states = [
            (&mut v.widgets.noninteractive, PANEL, LINE, TEXT),
            (&mut v.widgets.inactive, RAISED, LINE, TEXT),
            (
                &mut v.widgets.hovered,
                HOVER,
                Color32::from_rgb(0x4a, 0x4a, 0x52),
                Color32::WHITE,
            ),
            (&mut v.widgets.active, HOVER, MUTED, Color32::WHITE),
            (&mut v.widgets.open, HOVER, MUTED, Color32::WHITE),
        ];
        for (w, fill, line, text) in states {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0_f32, line);
            w.fg_stroke = Stroke::new(1.0_f32, text);
            w.corner_radius = radius;
            w.expansion = 0.0;
        }
        // Checkboxes use this fill; plain buttons use the weak one.
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x41);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x50, 0x50, 0x59);
    });
}

fn semi_id(size: f32) -> FontId {
    semi(size)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).font(semi(16.0)).color(Color32::WHITE)
}

pub fn label(ui: &mut Ui, text: &str) {
    ui.label(muted(text).size(12.5));
}

/// The one main action of a screen.
pub fn primary(text: impl Into<String>) -> Button<'static> {
    let text = RichText::new(text).font(semi(14.0)).color(Color32::BLACK);
    Button::new(text).fill(ACCENT).stroke(Stroke::NONE)
}

// ---- Animation -----------------------------------------------------------

static ANIMATE: AtomicBool = AtomicBool::new(true);

pub fn set_animations(ctx: &Context, on: bool) {
    ANIMATE.store(on, Ordering::Relaxed);
    ctx.all_styles_mut(|s| s.animation_time = secs(0.14));
}

/// A duration, or nothing at all when animations are turned off.
pub fn secs(time: f32) -> f32 {
    if ANIMATE.load(Ordering::Relaxed) {
        time
    } else {
        0.0
    }
}

/// How far an animation that began at `start` is, from 0 to 1, slowing down
/// towards the end. Keeps the screen refreshing until it is done.
pub fn progress(ctx: &Context, start: Instant, time: f32) -> f32 {
    let time = secs(time);
    let passed = start.elapsed().as_secs_f32();
    if passed >= time {
        return 1.0;
    }
    ctx.request_repaint();
    1.0 - (1.0 - passed / time).powi(3)
}

/// Fades and lifts content into place whenever `version` changes.
pub fn enter(ui: &mut Ui, id: &str, version: impl Hash, add: impl FnOnce(&mut Ui)) {
    let version = egui::Id::new(version);
    let store = egui::Id::new(("enter", id));
    let now = Instant::now();
    let start = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(store, || (version, now));
        if state.0 != version {
            *state = (version, now);
        }
        state.1
    });
    let t = progress(ui.ctx(), start, 0.24);
    let lift = TSTransform::from_translation(Vec2::new(0.0, (1.0 - t) * 16.0));
    ui.with_visual_transform(lift, |ui| {
        ui.multiply_opacity(t);
        add(ui);
    });
}

/// Moves a highlight smoothly from where it was to `target`.
pub fn glide(ui: &Ui, id: &str, target: Rect) -> Rect {
    // Measured from the parent, so scrolling does not drag it behind.
    let origin = ui.max_rect().min;
    let id = ui.id().with(("glide", id));
    let ease = |part: &str, value: f32| {
        ui.ctx()
            .animate_value_with_time(id.with(part), value, secs(0.16))
    };
    let min = target.min - origin;
    let min = origin + Vec2::new(ease("x", min.x), ease("y", min.y));
    let size = Vec2::new(ease("w", target.width()), target.height());
    Rect::from_min_size(min, size)
}

/// 0 to 1 as the pointer arrives, and back as it leaves.
pub fn hover(ui: &Ui, response: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), secs(0.14))
}

// ---- Controls --------------------------------------------------------------

/// One line of the sidebar. A strong note is drawn as a badge.
pub fn nav(
    ui: &mut Ui,
    glyph: &str,
    text: &str,
    note: &str,
    strong: bool,
    active: bool,
    height: f32,
) -> Response {
    let size = Vec2::new(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let t = hover(ui, &response);
    let painter = ui.painter();
    if !active {
        painter.rect_filled(rect, 6.0, RAISED.gamma_multiply(t));
    }
    let color = MUTED.lerp_to_gamma(Color32::WHITE, if active { 1.0 } else { t });
    let mut left = rect.left() + 14.0;
    if !glyph.is_empty() {
        let at = egui::pos2(left + 8.0, rect.center().y);
        let tint = if active { ACCENT } else { color };
        painter.text(at, Align2::CENTER_CENTER, glyph, regular(21.0), tint);
        left += 32.0;
    }
    let size = if glyph.is_empty() { 15.0 } else { 16.0 };
    let font = if active || !glyph.is_empty() {
        semi(size)
    } else {
        regular(size)
    };
    let at = egui::pos2(left, rect.center().y);
    painter.text(at, Align2::LEFT_CENTER, text, font, color);
    if !note.is_empty() {
        let tint = if strong { Color32::BLACK } else { MUTED };
        let font = if strong { semi(13.0) } else { regular(13.0) };
        let galley = painter.layout_no_wrap(note.to_owned(), font, tint);
        let center = egui::pos2(rect.right() - 12.0 - galley.size().x / 2.0, rect.center().y);
        let area = Rect::from_center_size(center, galley.size());
        if strong {
            let badge = area.expand2(Vec2::new(6.0, 1.0));
            painter.rect_filled(badge, badge.height() / 2.0, ACCENT);
        }
        painter.galley(area.min, galley, tint);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Joined buttons where one is chosen. Returns the clicked position.
pub fn segments(ui: &mut Ui, options: &[&str], active: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    // Longer words get a wider share.
    let share = |text: &str| text.chars().count() as f32 + 3.0;
    let total: f32 = options.iter().map(|t| share(t)).sum();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
    let line = Stroke::new(1.0_f32, LINE);
    ui.painter().rect(rect, 5.0, BAR, line, StrokeKind::Inside);
    let under = ui.painter().add(egui::Shape::Noop);
    let mut left = rect.left();
    for (i, text) in options.iter().enumerate() {
        let size = Vec2::new(rect.width() * share(text) / total, rect.height());
        let cell = Rect::from_min_size(egui::pos2(left, rect.top()), size);
        left += size.x;
        let response = ui.interact(cell, ui.id().with(("segment", i, *text)), Sense::click());
        let on = active == Some(i);
        let t = hover(ui, &response);
        if on {
            let pill = glide(ui, options[0], cell.shrink(3.0));
            let shape = egui::Shape::rect_filled(pill, 4.0, HOVER);
            ui.painter().set(under, shape);
        } else {
            let fill = RAISED.gamma_multiply(t);
            ui.painter().rect_filled(cell.shrink(3.0), 4.0, fill);
        }
        let color = MUTED.lerp_to_gamma(Color32::WHITE, if on { 1.0 } else { t });
        let font = if on { semi(13.0) } else { regular(13.0) };
        ui.painter()
            .text(cell.center(), Align2::CENTER_CENTER, *text, font, color);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A square button that holds only an icon.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    ui.add(Button::new(RichText::new(glyph).size(16.0)).min_size(Vec2::splat(32.0)))
        .on_hover_text(tip)
}

pub fn search_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32, focus: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let edit = egui::TextEdit::singleline(text)
        .hint_text(muted(hint))
        .margin(Margin {
            left: 32,
            right: 28,
            top: 7,
            bottom: 6,
        })
        .desired_width(width);
    let response = child.add_sized(rect.size(), edit);
    if focus {
        response.request_focus();
    }
    let at = rect.left_center() + Vec2::new(16.0, 0.0);
    ui.painter().text(
        at,
        Align2::CENTER_CENTER,
        icon::MAGNIFYING_GLASS,
        regular(16.0),
        MUTED,
    );
    let mut changed = response.changed();
    if !text.is_empty() {
        let at = egui::Rect::from_center_size(
            rect.right_center() - Vec2::new(16.0, 0.0),
            Vec2::splat(20.0),
        );
        let clear = ui.interact(at, ui.id().with((hint, "clear")), Sense::click());
        let color = if clear.hovered() {
            Color32::WHITE
        } else {
            MUTED
        };
        ui.painter().text(
            at.center(),
            Align2::CENTER_CENTER,
            icon::X,
            regular(14.0),
            color,
        );
        if clear.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            text.clear();
            changed = true;
        }
    }
    changed
}
