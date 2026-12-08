//! Control-panel look: a hardware console lying on a blueprint.
//!
//! Blueprint grid background, brushed metal plates with screws, dark label plates,
//! glowing LEDs, chunky push buttons and a green CRT screen. All of it is drawn by code.

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, Widget, pos2, vec2,
};
use std::sync::OnceLock;

pub const BLUEPRINT: Color32 = Color32::from_rgb(18, 62, 158);
pub const METAL: Color32 = Color32::from_rgb(104, 106, 108);
pub const PLATE: Color32 = Color32::from_rgb(58, 60, 63);
pub const INK: Color32 = Color32::from_rgb(236, 238, 240);
pub const INK_DIM: Color32 = Color32::from_rgb(196, 200, 204);
pub const LED_GREEN: Color32 = Color32::from_rgb(70, 255, 120);
pub const LED_RED: Color32 = Color32::from_rgb(255, 64, 56);
pub const LED_AMBER: Color32 = Color32::from_rgb(255, 176, 40);
pub const LED_CYAN: Color32 = Color32::from_rgb(70, 230, 255);
pub const LED_OFF: Color32 = Color32::from_rgb(60, 62, 64);
pub const CRT_BG: Color32 = Color32::from_rgb(10, 34, 20);
pub const CRT_TEXT: Color32 = Color32::from_rgb(110, 255, 150);

// ---------- blueprint background ----------

/// Blue grid paper: fine lines every 16 px, strong lines every 80 px, plus a title block.
pub fn paint_blueprint(p: &Painter, r: Rect) {
    p.rect_filled(r, CornerRadius::ZERO, BLUEPRINT);
    let fine = Stroke::new(1.0, Color32::from_white_alpha(14));
    let bold = Stroke::new(1.0, Color32::from_white_alpha(36));
    let mut x = r.left();
    let mut i = 0;
    while x < r.right() {
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], if i % 5 == 0 { bold } else { fine });
        x += 16.0;
        i += 1;
    }
    let mut y = r.top();
    i = 0;
    while y < r.bottom() {
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], if i % 5 == 0 { bold } else { fine });
        y += 16.0;
        i += 1;
    }
}

// ---------- brushed metal ----------

static BRUSHED: OnceLock<TextureHandle> = OnceLock::new();

fn brushed_texture(ctx: &egui::Context) -> &'static TextureHandle {
    BRUSHED.get_or_init(|| {
        // horizontal streaks: each row gets its own brightness, each pixel a little noise
        let (w, h) = (256usize, 64usize);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let row = hash(y as u32 * 7919) % 22;
            for x in 0..w {
                let n = hash((x as u32) * 31 + (y as u32) * 1_000_003) % 10;
                let v = 96 + row as u8 + n as u8;
                px.push(Color32::from_rgb(v, v.saturating_add(2), v.saturating_add(4)));
            }
        }
        ctx.load_texture(
            "brushed-metal",
            ColorImage::new([w, h], px),
            TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::LINEAR },
        )
    })
}

fn hash(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

fn screw(shapes: &mut Vec<Shape>, c: Pos2) {
    shapes.push(Shape::circle_filled(c + vec2(0.0, 1.0), 5.5, Color32::from_black_alpha(90)));
    shapes.push(Shape::circle_filled(c, 5.0, Color32::from_rgb(168, 170, 172)));
    shapes.push(Shape::circle_stroke(c, 5.0, Stroke::new(1.0, Color32::from_rgb(60, 62, 64))));
    // a cross slot
    let s = Stroke::new(1.4, Color32::from_rgb(70, 72, 74));
    shapes.push(Shape::line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], s));
    shapes.push(Shape::line_segment([c + vec2(0.0, -3.0), c + vec2(0.0, 3.0)], s));
}

/// Shapes for a metal plate filling `r`: shadow, brushed face, edge highlight and four screws.
pub fn metal_shapes(ctx: &egui::Context, r: Rect, screws: bool) -> Shape {
    let tex = brushed_texture(ctx);
    let rad = CornerRadius::same(7);
    let mut v = vec![
        Shape::rect_filled(r.translate(vec2(0.0, 4.0)).expand(1.0), rad, Color32::from_black_alpha(110)),
        Shape::rect_filled(r, rad, METAL),
    ];
    let inner = r.shrink(3.0);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(inner.width() / 256.0, inner.height() / 64.0));
    v.push(Shape::image(tex.id(), inner, uv, Color32::WHITE));
    v.push(Shape::rect_stroke(r, rad, Stroke::new(2.0, Color32::from_rgb(38, 40, 42)), StrokeKind::Inside));
    v.push(Shape::line_segment(
        [pos2(r.left() + 6.0, r.top() + 2.5), pos2(r.right() - 6.0, r.top() + 2.5)],
        Stroke::new(1.0, Color32::from_white_alpha(70)),
    ));
    if screws && r.width() > 60.0 && r.height() > 40.0 {
        let m = 11.0;
        for c in [
            pos2(r.left() + m, r.top() + m),
            pos2(r.right() - m, r.top() + m),
            pos2(r.left() + m, r.bottom() - m),
            pos2(r.right() - m, r.bottom() - m),
        ] {
            screw(&mut v, c);
        }
    }
    Shape::Vec(v)
}

/// A metal plate behind whatever `add` draws.
pub fn metal<R>(ui: &mut Ui, margin: i8, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin::same(margin)).show(ui, add);
    let shape = metal_shapes(ui.ctx(), inner.response.rect, true);
    ui.painter().set(bg, shape);
    inner
}

// ---------- label plates ----------

/// A dark embossed label plate with light uppercase text (like "BOT-01").
pub fn plate(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_uppercase(), FontId::proportional(size), color);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(16.0, 8.0), Sense::hover());
    let p = ui.painter();
    let rad = CornerRadius::same(3);
    p.rect_filled(rect.translate(vec2(0.0, 1.0)), rad, Color32::from_white_alpha(40));
    p.rect_filled(rect, rad, PLATE);
    p.rect_stroke(rect, rad, Stroke::new(1.0, Color32::from_rgb(28, 30, 32)), StrokeKind::Inside);
    p.line_segment(
        [pos2(rect.left() + 3.0, rect.top() + 1.5), pos2(rect.right() - 3.0, rect.top() + 1.5)],
        Stroke::new(1.0, Color32::from_white_alpha(28)),
    );
    p.galley(rect.min + vec2(8.0, 4.0), galley, color);
    resp
}

// ---------- LEDs ----------

pub fn paint_led(p: &Painter, c: Pos2, color: Color32, on: bool, radius: f32) {
    p.circle_filled(c, radius + 2.5, Color32::from_rgb(30, 32, 34)); // bezel
    if on {
        // halo
        for (k, a) in [(3.2, 18u8), (2.3, 34), (1.6, 60)] {
            p.circle_filled(c, radius * k, color.gamma_multiply(a as f32 / 255.0));
        }
        p.circle_filled(c, radius, color);
        p.circle_filled(c - vec2(radius * 0.3, radius * 0.35), radius * 0.35, Color32::from_white_alpha(200));
    } else {
        p.circle_filled(c, radius, LED_OFF);
        p.circle_filled(c - vec2(radius * 0.3, radius * 0.35), radius * 0.3, Color32::from_white_alpha(40));
    }
}

// ---------- push buttons ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Metal,
    Green,
    Red,
    Amber,
    Cyan,
}

/// A chunky hardware push button sitting in a dark bezel.
pub struct Button {
    text: String,
    kind: Kind,
    min: Vec2,
    size: f32,
}

impl Button {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), kind: Kind::Metal, min: vec2(0.0, 30.0), size: 13.0 }
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn min_size(mut self, v: Vec2) -> Self {
        self.min = v;
        self
    }
    pub fn text_size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let label = self.text.to_uppercase();
        let galley = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(self.size), INK);
        let want = galley.size() + vec2(30.0, 14.0);
        let size = vec2(want.x.max(self.min.x), want.y.max(self.min.y));
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let enabled = ui.is_enabled();
        let hovered = enabled && resp.hovered();
        let pressed = enabled && resp.is_pointer_button_down_on();
        let base = match self.kind {
            Kind::Metal => Color32::from_rgb(150, 152, 155),
            Kind::Green => Color32::from_rgb(34, 150, 64),
            Kind::Red => Color32::from_rgb(178, 40, 36),
            Kind::Amber => Color32::from_rgb(206, 138, 28),
            Kind::Cyan => Color32::from_rgb(22, 140, 168),
        };
        let face = if !enabled {
            Color32::from_rgb(80, 82, 85)
        } else if pressed {
            base.gamma_multiply(0.8)
        } else if hovered {
            base.gamma_multiply(1.12)
        } else {
            base
        };
        let p = ui.painter();
        let bezel = rect;
        let key = rect.shrink2(vec2(3.0, 3.0)).translate(vec2(0.0, if pressed { 1.0 } else { -1.0 }));
        p.rect_filled(bezel, CornerRadius::same(5), Color32::from_rgb(26, 28, 30));
        // key body with a darker lower lip
        p.rect_filled(key.translate(vec2(0.0, 3.0)), CornerRadius::same(4), face.gamma_multiply(0.55));
        p.rect_filled(key, CornerRadius::same(4), face);
        p.line_segment(
            [pos2(key.left() + 4.0, key.top() + 1.5), pos2(key.right() - 4.0, key.top() + 1.5)],
            Stroke::new(1.2, Color32::from_white_alpha(if enabled { 110 } else { 30 })),
        );
        if hovered {
            p.rect_stroke(bezel, CornerRadius::same(5), Stroke::new(1.0, Color32::from_white_alpha(120)), StrokeKind::Inside);
        }
        let text_col = match (enabled, self.kind) {
            (false, _) => Color32::from_rgb(140, 142, 145),
            (true, Kind::Metal) => Color32::from_rgb(28, 30, 32),
            _ => INK,
        };
        let shadow = if self.kind == Kind::Metal { Color32::from_white_alpha(90) } else { Color32::from_black_alpha(140) };
        let font = FontId::proportional(self.size);
        p.text(key.center() + vec2(0.0, 1.0), egui::Align2::CENTER_CENTER, &label, font.clone(), shadow);
        p.text(key.center(), egui::Align2::CENTER_CENTER, &label, font, text_col);
        resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
    }
}

// ---------- CRT screen ----------

/// A green CRT screen in a dark bezel. Content is drawn by `add`; scanlines go on top.
pub fn crt<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin::same(18)).show(ui, add);
    let r = inner.response.rect;
    let screen = r.shrink(8.0);
    let mut v = vec![
        Shape::rect_filled(r, CornerRadius::same(12), Color32::from_rgb(34, 36, 38)),
        Shape::rect_stroke(r, CornerRadius::same(12), Stroke::new(2.0, Color32::from_rgb(18, 20, 22)), StrokeKind::Inside),
        Shape::rect_filled(screen, CornerRadius::same(10), CRT_BG),
    ];
    // soft lighter middle, like a tube
    v.push(Shape::rect_filled(screen.shrink2(vec2(screen.width() * 0.12, screen.height() * 0.15)), CornerRadius::same(30), Color32::from_rgba_premultiplied(18, 60, 34, 60)));
    ui.painter().set(bg, Shape::Vec(v));
    // scanlines over the content
    let p = ui.painter();
    let mut y = screen.top() + 2.0;
    while y < screen.bottom() {
        p.line_segment([pos2(screen.left(), y), pos2(screen.right(), y)], Stroke::new(1.0, Color32::from_black_alpha(38)));
        y += 3.0;
    }
    p.rect_stroke(screen, CornerRadius::same(10), Stroke::new(2.0, Color32::from_black_alpha(160)), StrokeKind::Inside);
    inner
}
