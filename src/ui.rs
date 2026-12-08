//! Tema oscuro, fuentes del sistema y widgets propios (iconos dibujados,
//! barra fina, filas de lista).

use eframe::egui::{
    self, epaint::Mesh, pos2, vec2, Align2, Color32, CursorIcon, FontData, FontFamily, FontId, Label,
    Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, TextureId, Ui, Vec2,
};
use std::f32::consts::TAU;
use std::process::Command;

pub const BG: Color32 = Color32::from_rgb(11, 11, 13);
pub const SURFACE: Color32 = Color32::from_rgb(23, 23, 26);
pub const HOVER: Color32 = Color32::from_rgb(33, 33, 37);
pub const FAINT: Color32 = Color32::from_rgb(50, 50, 56);
pub const MUTED: Color32 = Color32::from_rgb(136, 136, 145);
pub const TEXT: Color32 = Color32::from_rgb(236, 236, 239);
pub const HEART: Color32 = Color32::from_rgb(255, 77, 109);
pub const ERROR: Color32 = Color32::from_rgb(255, 125, 125);

// ---------------------------------------------------------------- tema

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(13.5));
        s.text_styles.insert(Button, FontId::proportional(13.5));
        s.text_styles.insert(Small, FontId::proportional(11.5));
        s.text_styles.insert(Heading, FontId::proportional(16.0));
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(6.0);

        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = SURFACE;
        v.faint_bg_color = SURFACE;
        v.window_stroke = Stroke::new(1.0_f32, FAINT);
        v.window_rounding = 12.0.into();
        v.menu_rounding = 12.0.into();
        v.popup_shadow = egui::epaint::Shadow {
            offset: vec2(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_black_alpha(140),
        };
        v.selection.bg_fill = HOVER;
        v.selection.stroke = Stroke::new(1.0_f32, FAINT);
        v.text_cursor.stroke = Stroke::new(1.5_f32, TEXT);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.rounding = 10.0.into();
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.0;
            w.fg_stroke.color = TEXT;
        }
        v.widgets.noninteractive.fg_stroke.color = MUTED;
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.inactive.bg_fill = SURFACE;
        v.widgets.hovered.weak_bg_fill = HOVER;
        v.widgets.hovered.bg_fill = HOVER;
        v.widgets.active.weak_bg_fill = HOVER;
        v.widgets.active.bg_fill = HOVER;
    });
}

/// La fuente que trae egui no tiene CJK, muchos símbolos ni emojis (salían
/// cuadrados). Usamos Adwaita Sans como principal y fuentes Noto del sistema
/// como respaldo, buscándolas con fontconfig.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let families = [
        ("Adwaita Sans", true),
        ("Noto Sans Symbols", false),
        ("Noto Sans Symbols 2", false),
        ("Noto Emoji", false),
        ("Noto Sans CJK JP", false),
        ("Noto Sans Arabic", false),
        ("Noto Sans Hebrew", false),
    ];
    for (family, primary) in families {
        let Some((path, index)) = find_font(family) else { continue };
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_err() {
            continue;
        }
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert(family.to_string(), data);
        let list = fonts.families.entry(FontFamily::Proportional).or_default();
        if primary {
            list.insert(0, family.to_string());
        } else {
            list.push(family.to_string());
        }
    }
    ctx.set_fonts(fonts);
}

fn find_font(family: &str) -> Option<(String, u32)> {
    let out = Command::new("fc-list")
        .args(["-f", "%{file}|%{index}\n", family])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut best: Option<(String, u32)> = None;
    for line in text.lines() {
        let Some((file, idx)) = line.split_once('|') else { continue };
        if file.contains("Italic") || !(file.ends_with(".ttf") || file.ends_with(".otf") || file.ends_with(".ttc")) {
            continue;
        }
        // fontconfig codifica la instancia variable en los bits altos.
        let face = idx.parse::<u32>().unwrap_or(0) & 0xFFFF;
        if best.is_none() || file.contains("Regular") {
            best = Some((file.to_string(), face));
        }
    }
    best
}

// ---------------------------------------------------------------- iconos

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Heart(bool),
    ChevronDown,
    ChevronUp,
    Plus,
    Minimize,
    Speaker,
    /// Aleatorio (true: activado).
    Shuffle(bool),
}

pub fn paint_icon(p: &Painter, r: Rect, icon: Icon, c: Color32) {
    let stroke = Stroke::new(1.7_f32, c);
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let (cx, cy, w, h) = (r.center().x, r.center().y, r.width(), r.height());
    let tri = |pts: Vec<Pos2>| Shape::convex_polygon(pts, c, Stroke::NONE);
    match icon {
        Icon::Play => {
            p.add(tri(vec![pos2(l + w * 0.12, t), pos2(rt, cy), pos2(l + w * 0.12, b)]));
        }
        Icon::Pause => {
            let bw = w * 0.3;
            p.rect_filled(Rect::from_min_max(pos2(l + w * 0.08, t), pos2(l + w * 0.08 + bw, b)), 1.5, c);
            p.rect_filled(Rect::from_min_max(pos2(rt - w * 0.08 - bw, t), pos2(rt - w * 0.08, b)), 1.5, c);
        }
        Icon::Prev => {
            let bw = w * 0.14;
            p.rect_filled(Rect::from_min_max(pos2(l, t), pos2(l + bw, b)), 1.0, c);
            p.add(tri(vec![pos2(rt, t), pos2(rt, b), pos2(l + bw, cy)]));
        }
        Icon::Next => {
            let bw = w * 0.14;
            p.rect_filled(Rect::from_min_max(pos2(rt - bw, t), pos2(rt, b)), 1.0, c);
            p.add(tri(vec![pos2(l, t), pos2(rt - bw, cy), pos2(l, b)]));
        }
        Icon::Heart(filled) => {
            let s = w / 34.0;
            let pts: Vec<Pos2> = (0..56)
                .map(|i| {
                    let a = i as f32 / 56.0 * TAU;
                    let x = 16.0 * a.sin().powi(3);
                    let y = -(13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos());
                    pos2(cx + x * s, cy + (y - 2.5) * s)
                })
                .collect();
            if filled {
                let mut mesh = Mesh::default();
                mesh.colored_vertex(pos2(cx, cy + 0.5 * s), c);
                for q in &pts {
                    mesh.colored_vertex(*q, c);
                }
                let n = pts.len() as u32;
                for i in 0..n {
                    mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
                }
                p.add(Shape::mesh(mesh));
            }
            // Segmentos sueltos en vez de una polilínea: las uniones en
            // inglete de egui dibujan pinchos en las puntas del corazón.
            let st = Stroke::new(if filled { 1.0_f32 } else { 1.6 }, c);
            for i in 0..pts.len() {
                p.line_segment([pts[i], pts[(i + 1) % pts.len()]], st);
            }
        }
        Icon::ChevronDown => {
            p.add(Shape::line(vec![pos2(l, t + h * 0.32), pos2(cx, t + h * 0.7), pos2(rt, t + h * 0.32)], stroke));
        }
        Icon::ChevronUp => {
            p.add(Shape::line(vec![pos2(l, t + h * 0.68), pos2(cx, t + h * 0.3), pos2(rt, t + h * 0.68)], stroke));
        }
        Icon::Plus => {
            p.line_segment([pos2(cx, t), pos2(cx, b)], stroke);
            p.line_segment([pos2(l, cy), pos2(rt, cy)], stroke);
        }
        Icon::Minimize => {
            p.line_segment([pos2(l, cy + h * 0.1), pos2(rt, cy + h * 0.1)], stroke);
        }
        Icon::Speaker => {
            p.add(tri(vec![
                pos2(l, cy - h * 0.2),
                pos2(l + w * 0.26, cy - h * 0.2),
                pos2(l + w * 0.56, t + h * 0.04),
                pos2(l + w * 0.56, b - h * 0.04),
                pos2(l + w * 0.26, cy + h * 0.2),
                pos2(l, cy + h * 0.2),
            ]));
            let arc: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = (-45.0 + 9.0 * i as f32).to_radians();
                    pos2(l + w * 0.6 + a.cos() * w * 0.36, cy + a.sin() * w * 0.36)
                })
                .collect();
            p.add(Shape::line(arc, Stroke::new(1.5_f32, c)));
        }
        Icon::Shuffle(on) => {
            // Dos flechas que se cruzan; activado lleva un punto debajo.
            let (y1, y2) = (t + h * 0.22, b - h * 0.22);
            let tip = rt;
            let a = w * 0.2;
            let st = Stroke::new(1.5_f32, c);
            p.add(Shape::line(vec![pos2(l, y2), pos2(l + w * 0.25, y2), pos2(tip - w * 0.25, y1), pos2(tip, y1)], st));
            p.add(Shape::line(vec![pos2(l, y1), pos2(l + w * 0.25, y1), pos2(tip - w * 0.25, y2), pos2(tip, y2)], st));
            for y in [y1, y2] {
                p.line_segment([pos2(tip, y), pos2(tip - a, y - a)], st);
                p.line_segment([pos2(tip, y), pos2(tip - a, y + a)], st);
            }
            if on {
                p.circle_filled(pos2(cx, b + h * 0.42), 1.6, c);
            }
        }
    }
}

fn paint_button(ui: &Ui, rect: Rect, resp: &Response, icon: Icon, hovered: bool) {
    if hovered {
        ui.painter().rect_filled(rect, rect.height() / 2.0, HOVER);
    }
    let color = match icon {
        Icon::Heart(true) => HEART,
        Icon::Shuffle(true) => TEXT,
        _ if hovered || resp.is_pointer_button_down_on() => TEXT,
        _ => MUTED,
    };
    paint_icon(ui.painter(), rect.shrink(rect.width() * 0.28), icon, color);
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_button(ui, rect, &resp, icon, resp.hovered());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Como `icon_button`, pero apagado (tenue y sin clic) si `enabled` es falso.
pub fn icon_button_if(ui: &mut Ui, icon: Icon, size: f32, enabled: bool) -> Response {
    if enabled {
        return icon_button(ui, icon, size);
    }
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_icon(ui.painter(), rect.shrink(size * 0.28), icon, FAINT);
    resp
}

/// Botón de icono en una posición fija (encima de otro widget).
pub fn icon_at(ui: &mut Ui, rect: Rect, id: egui::Id, icon: Icon) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    paint_button(ui, rect, &resp, icon, resp.hovered());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Círculo claro con play/pausa oscuro; con `busy` (cargando) un spinner.
pub fn play_button(ui: &mut Ui, show_play: bool, busy: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let fill = if resp.hovered() { Color32::WHITE } else { TEXT };
    ui.painter().circle_filled(rect.center(), size / 2.0, fill);
    let inner = rect.shrink(size * 0.33);
    if busy {
        egui::Spinner::new().size(size * 0.46).color(BG).paint_at(ui, rect.shrink(size * 0.27));
    } else if show_play {
        paint_icon(ui.painter(), inner.translate(vec2(size * 0.03, 0.0)), Icon::Play, BG);
    } else {
        paint_icon(ui.painter(), inner, Icon::Pause, BG);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// ---------------------------------------------------------------- barra

/// Barra fina (progreso / volumen). `marks` son cortes (fracciones 0–1, p. ej.
/// el inicio de cada capítulo). Devuelve la fracción bajo el puntero mientras
/// se pulsa o arrastra.
pub fn bar(ui: &mut Ui, frac: f32, width: f32, marks: &[f32]) -> (Response, Option<f32>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width.max(20.0), 16.0), Sense::click_and_drag());
    let pointer = resp
        .interact_pointer_pos()
        .map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let f = pointer.filter(|_| resp.dragged()).unwrap_or(frac).clamp(0.0, 1.0);
    let active = resp.hovered() || resp.dragged();
    let th = if active { 4.0 } else { 3.0 };
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y - th / 2.0), pos2(rect.right(), y + th / 2.0));
    let p = ui.painter();
    p.rect_filled(track, th / 2.0, FAINT);
    // Al pasar el ratón, un relleno tenue marca hasta dónde saltarías.
    if let (Some(h), false) = (resp.hover_pos(), resp.dragged()) {
        let x = h.x.clamp(rect.left(), rect.right());
        p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.max.y)), th / 2.0, Color32::from_white_alpha(38));
    }
    let fill = Rect::from_min_max(track.min, pos2(rect.left() + rect.width() * f, track.max.y));
    p.rect_filled(fill, th / 2.0, if active { TEXT } else { Color32::from_gray(200) });
    // Cortes de 2 px del color de fondo, como los capítulos de YouTube.
    for m in marks.iter().filter(|m| **m > 0.005 && **m < 0.995) {
        let x = rect.left() + rect.width() * m;
        p.rect_filled(Rect::from_min_max(pos2(x - 1.0, track.top() - 0.5), pos2(x + 1.0, track.bottom() + 0.5)), 0.0, BG);
    }
    if active {
        p.circle_filled(pos2(fill.right(), y), 5.5, TEXT);
    }
    (resp.on_hover_cursor(CursorIcon::PointingHand), pointer)
}

/// Tapa la franja derecha de `rect` (`solid` px) con el color del campo de
/// texto, precedida de un fundido de `fade` px, para cortar el texto que se
/// mete debajo de un botón. `radius` redondea las esquinas derechas.
pub fn fade_right(ui: &Ui, rect: Rect, solid: f32, fade: f32, radius: f32) {
    let p = ui.painter();
    let x1 = rect.right() - solid;
    let x0 = x1 - fade;
    let mut mesh = Mesh::default();
    let clear = Color32::TRANSPARENT;
    mesh.colored_vertex(pos2(x0, rect.top()), clear);
    mesh.colored_vertex(pos2(x1, rect.top()), SURFACE);
    mesh.colored_vertex(pos2(x1, rect.bottom()), SURFACE);
    mesh.colored_vertex(pos2(x0, rect.bottom()), clear);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
    let rounding = egui::Rounding { nw: 0.0, sw: 0.0, ne: radius, se: radius };
    p.rect_filled(Rect::from_min_max(pos2(x1, rect.top()), rect.max), rounding, SURFACE);
}

/// Burbuja pequeña con texto (p. ej. "12:18") encima de `anchor`, en la capa
/// de tooltips para que nada la tape. No se sale de la ventana.
pub fn bubble(ui: &Ui, anchor: Pos2, text: &str) {
    let ctx = ui.ctx();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("time-bubble")));
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), TEXT);
    let size = galley.size() + vec2(14.0, 8.0);
    let mut rect = Rect::from_center_size(pos2(anchor.x, anchor.y - 6.0 - size.y / 2.0), size);
    let screen = ctx.screen_rect().shrink(6.0);
    rect = rect.translate(vec2((screen.left() - rect.left()).max(0.0) + (screen.right() - rect.right()).min(0.0), 0.0));
    painter.rect_filled(rect, 7.0, HOVER);
    painter.galley(rect.min + vec2(7.0, 4.0), galley, TEXT);
}

// ---------------------------------------------------------------- miniaturas y filas

pub fn thumb(ui: &Ui, rect: Rect, tex: Option<TextureId>, rounding: f32) {
    match tex {
        Some(id) => egui::Image::new((id, rect.size())).rounding(rounding).paint_at(ui, rect),
        None => {
            ui.painter().rect_filled(rect, rounding, SURFACE);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "♪",
                FontId::proportional(rect.height() * 0.42),
                FAINT,
            );
        }
    }
}

/// Coloca un widget en un rectángulo, alineado a la izquierda y centrado en vertical
/// (`ui.put` lo centra también en horizontal).
pub fn put_left(ui: &mut Ui, rect: Rect, widget: impl egui::Widget) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| ui.add(widget));
}

pub fn text(s: &str, size: f32, color: Color32) -> Label {
    Label::new(RichText::new(s).size(size).color(color)).truncate()
}

#[derive(Default)]
pub struct RowOut {
    pub clicked: bool,
    pub heart: bool,
    pub remove: bool,
}

pub const ROW_H: f32 = 48.0;

/// Fila de lista: miniatura, título, subtítulo y (opcional) corazón.
/// `heart`: corazón a la derecha (Some(es favorita)); `remove`: texto del
/// menú del clic derecho para quitar la fila.
#[allow(clippy::too_many_arguments)]
pub fn row(
    ui: &mut Ui,
    id: egui::Id,
    tex: Option<TextureId>,
    title: &str,
    sub: &str,
    active: bool,
    heart: Option<bool>,
    remove: Option<&str>,
) -> RowOut {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    if active {
        ui.painter().rect_filled(rect, 10.0, HOVER);
    } else if hovered {
        ui.painter().rect_filled(rect, 10.0, SURFACE);
    }
    let th = Rect::from_min_size(rect.min + vec2(6.0, 6.0), Vec2::splat(36.0));
    thumb(ui, th, tex, 6.0);

    let right = if heart.is_some() { 40.0 } else { 10.0 };
    let x = th.right() + 10.0;
    let w = (rect.right() - right - x).max(10.0);
    put_left(ui, Rect::from_min_size(pos2(x, rect.top() + 6.0), vec2(w, 18.0)), text(title, 13.0, TEXT));
    put_left(ui, Rect::from_min_size(pos2(x, rect.top() + 25.0), vec2(w, 16.0)), text(sub, 11.5, MUTED));

    let mut out = RowOut::default();
    if let Some(fav) = heart {
        if fav || hovered {
            let hr = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), Vec2::splat(28.0));
            out.heart = icon_at(ui, hr, id.with("heart"), Icon::Heart(fav)).clicked();
        }
    }
    if let Some(label) = remove {
        resp.context_menu(|ui| {
            if ui.button(label).clicked() {
                out.remove = true;
                ui.close_menu();
            }
        });
    }
    out.clicked = resp.clicked() && !out.heart;
    out
}

/// Pestaña de texto con subrayado cuando está activa.
pub fn tab(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let resp = ui.add(
        Label::new(RichText::new(label).size(13.0).color(if selected { TEXT } else { MUTED })).sense(Sense::click()),
    );
    if selected {
        let r = resp.rect;
        ui.painter().line_segment(
            [pos2(r.left(), r.bottom() + 4.0), pos2(r.right(), r.bottom() + 4.0)],
            Stroke::new(2.0_f32, TEXT),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
