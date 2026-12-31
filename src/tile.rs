//! The item slot. Sizes and colours are fixed: they copy the CS:GO inventory
//! tile and should not be restyled with the rest of the interface.

use eframe::egui::{
    self, epaint::Shadow, pos2, text::LayoutJob, vec2, Align2, Color32, CornerRadius, CursorIcon,
    FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::net::{Images, Thumb};
use crate::theme::{self, regular, semi};

pub const SIZE: Vec2 = vec2(188.0, 206.0);
const PAD: f32 = 13.0;
const THUMB: f32 = 118.0;

pub struct Tile<'a> {
    pub name: &'a str,
    pub meta: &'a [String],
    pub bar: [u8; 3],
    pub image: &'a str,
    pub selected: bool,
    /// Library tiles show the green + on hover, inventory tiles do not.
    pub library: bool,
    /// Equipped by (counter-terrorists, terrorists).
    pub equipped: Option<(bool, bool)>,
}

pub fn picture(ui: &Ui, images: &mut Images, url: &str, area: Rect) {
    let note = |text| {
        let grey = Color32::from_white_alpha(120);
        ui.painter().text(
            area.center(),
            Align2::CENTER_CENTER,
            text,
            regular(12.0),
            grey,
        );
    };
    match images.get(url) {
        Thumb::Ready(texture, since) => {
            let fade = theme::progress(ui.ctx(), since, 0.25);
            let size = texture.size_vec2();
            let size = size * (area.width() / size.x).min(area.height() / size.y);
            let rect = Rect::from_center_size(area.center(), size);
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), rect, uv, Color32::WHITE.gamma_multiply(fade));
        }
        Thumb::Loading if area.width() > 100.0 => note("Loading..."),
        Thumb::Missing if area.width() > 100.0 => note("No preview"),
        _ => {}
    }
}

fn text(
    ui: &Ui,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    shadow: bool,
    rows: usize,
) -> f32 {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, SIZE.x - PAD * 2.0);
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    if shadow {
        for (dx, dy, a) in [(1.0, 1.0, 150), (0.0, 1.0, 70), (2.0, 2.0, 60)] {
            let black = Color32::from_black_alpha(a);
            let at = at + vec2(dx, dy);
            ui.painter()
                .galley_with_override_text_color(at, galley.clone(), black);
        }
    }
    let height = galley.size().y;
    ui.painter().galley(at, galley, color);
    height
}

pub fn show(ui: &mut Ui, images: &mut Images, tile: &Tile) -> Response {
    let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let thumb = Rect::from_min_size(rect.min + vec2(PAD, 0.0), vec2(SIZE.x - PAD * 2.0, THUMB));
    let square = CornerRadius::ZERO;
    let painter = ui.painter();

    let shadow = |offset: i8, blur, spread, color| Shadow {
        offset: [offset, offset],
        blur,
        spread,
        color,
    };
    let shade = if tile.selected && tile.library {
        shadow(0, 12, 0, Color32::from_white_alpha(64))
    } else if hovered {
        shadow(-2, 8, 4, Color32::from_black_alpha(178))
    } else if tile.selected {
        shadow(
            0,
            16,
            0,
            Color32::from_rgba_unmultiplied(120, 150, 255, 115),
        )
    } else {
        shadow(-2, 4, 4, Color32::from_black_alpha(64))
    };
    painter.add(shade.as_shape(thumb, square));

    let mut mesh = Mesh::default();
    let top = Color32::from_rgb(61, 61, 62);
    let bottom = Color32::from_rgb(136, 136, 137);
    mesh.colored_vertex(thumb.left_top(), top);
    mesh.colored_vertex(thumb.right_top(), top);
    mesh.colored_vertex(thumb.right_bottom(), bottom);
    mesh.colored_vertex(thumb.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));

    let mut inner = thumb.shrink(1.0);
    inner.min.x += 6.0;
    picture(ui, images, tile.image, inner);

    let edge = if tile.selected && !tile.library {
        Color32::from_rgba_unmultiplied(120, 150, 255, 204)
    } else {
        Color32::from_black_alpha(64)
    };
    let painter = ui.painter();
    painter.rect_stroke(
        thumb,
        square,
        Stroke::new(1.0_f32, edge),
        StrokeKind::Inside,
    );
    if tile.selected {
        let white = Stroke::new(2.0_f32, Color32::from_white_alpha(89));
        painter.rect_stroke(thumb, square, white, StrokeKind::Inside);
    }

    let [r, g, b] = tile.bar;
    let bar = Rect::from_min_size(rect.min, vec2(6.0, THUMB));
    let soft = Color32::from_rgba_unmultiplied(65, 65, 65, 64);
    painter.add(shadow(-2, 4, 4, soft).as_shape(bar, square));
    painter.rect_filled(bar, square, Color32::from_rgb(r, g, b));

    if let Some((ct, t)) = tile.equipped {
        let dots = [
            (22.0, ct, Color32::from_rgb(90, 140, 255)),
            (6.0, t, Color32::from_rgb(255, 170, 60)),
        ];
        for (right, on, color) in dots {
            let center = pos2(thumb.right() - right - 6.0, thumb.top() + 12.0);
            let fade = if on { 1.0 } else { 0.5 };
            let ring = Color32::from_white_alpha(153).gamma_multiply(fade);
            painter.circle(
                center,
                5.5,
                color.gamma_multiply(0.85 * fade),
                Stroke::new(1.0_f32, ring),
            );
        }
    }

    let glow_in = theme::hover(ui, &response);
    if tile.library && glow_in > 0.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(glow_in);
        let cover = Rect::from_min_size(rect.min, vec2(SIZE.x, THUMB));
        let green = Color32::from_rgba_unmultiplied(30, 90, 40, 115);
        painter.rect_filled(cover, square, green);
        let glow = Color32::from_rgba_unmultiplied(70, 255, 120, 40);
        for d in [
            vec2(1.5, 0.0),
            vec2(-1.5, 0.0),
            vec2(0.0, 1.5),
            vec2(0.0, -1.5),
        ] {
            painter.text(
                cover.center() + d,
                Align2::CENTER_CENTER,
                "+",
                semi(28.0),
                glow,
            );
        }
        let plus = Color32::from_rgb(0x6d, 0xff, 0x8a);
        painter.text(cover.center(), Align2::CENTER_CENTER, "+", semi(28.0), plus);
    }

    let mut at = thumb.left_bottom() + vec2(0.0, 8.0);
    let rows = if tile.meta.len() > 1 { 2 } else { 3 };
    at.y += text(ui, at, tile.name, semi(14.0), Color32::WHITE, true, rows) + 2.0;
    let grey = Color32::from_rgba_unmultiplied(225, 230, 245, 204);
    for line in tile.meta {
        at.y += text(ui, at, line, regular(12.0), grey, false, 1) + 1.0;
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A scrolling grid of tiles that only draws the visible rows.
pub fn grid(
    ui: &mut Ui,
    id: &str,
    reset: bool,
    count: usize,
    mut draw: impl FnMut(&mut Ui, usize),
) {
    let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
    if reset {
        area = area.vertical_scroll_offset(0.0);
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let columns = (((ui.available_width() - 14.0) / SIZE.x) as usize).max(1);
        area.show_rows(ui, SIZE.y, count.div_ceil(columns), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for i in row * columns..((row + 1) * columns).min(count) {
                        draw(ui, i);
                    }
                });
            }
        });
    });
}
