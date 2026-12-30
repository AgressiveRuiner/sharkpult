//! Значок в трее и плашка на экране. Рисуются сами, без окна egui, поэтому работают и когда оно скрыто.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

use crate::app::{Notice, anc_name};
use crate::headset::{AncMode, BALANCE_MAX};
use crate::i18n::tr;
use crate::mix;

pub const FONT: &[u8] = include_bytes!("../assets/Onest.ttf");

pub const BG: [u8; 3] = [0x19, 0x19, 0x19];
pub const CARD: [u8; 3] = [0x2D, 0x2D, 0x2C];
pub const LINE: [u8; 3] = [0x4C, 0x4C, 0x49];
pub const TEXT: [u8; 3] = [0xEF, 0xEF, 0xEF];
pub const DIM: [u8; 3] = [0xC2, 0xC0, 0xBA];
pub const ACCENT: [u8; 3] = [0xD9, 0x77, 0x57];

pub const OSD_W: u32 = 340;
pub const OSD_H: u32 = 92;

fn paint([r, g, b]: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(r, g, b, 255));
    p.anti_alias = true;
    p
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = r * 0.5523;
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}

fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Option<tiny_skia::Path> {
    let steps = 48;
    let mut b = PathBuilder::new();
    for i in 0..=steps {
        let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    b.finish()
}

/// Наушники, дуга оголовья показывает заряд. `None` — не на связи.
pub fn icon(size: u32, battery: Option<u8>) -> Vec<u8> {
    let mut map = Pixmap::new(size, size).expect("размер значка");
    let s = size as f32;
    let stroke = Stroke { width: s * 0.13, line_cap: LineCap::Round, ..Stroke::default() };
    let (cx, cy, r) = (s * 0.5, s * 0.56, s * 0.37);
    let gray = [0x8A, 0x8A, 0x88];
    let t = Transform::identity();
    if let Some(p) = arc(cx, cy, r, 180.0, 360.0) {
        map.stroke_path(&p, &paint(gray), &stroke, t, None);
    }
    let color = match battery {
        None => gray,
        Some(0..=15) => [0xE5, 0x48, 0x4D],
        Some(_) => ACCENT,
    };
    if let Some(b) = battery
        && let Some(p) = arc(cx, cy, r, 180.0, 180.0 + 180.0 * b.clamp(4, 100) as f32 / 100.0)
    {
        map.stroke_path(&p, &paint(color), &stroke, t, None);
    }
    for x in [0.04, 0.71] {
        if let Some(p) = rounded(s * x, s * 0.54, s * 0.25, s * 0.38, s * 0.1) {
            map.fill_path(&p, &paint(color), FillRule::Winding, t, None);
        }
    }
    map.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect()
}

struct Canvas {
    map: Pixmap,
    k: f32,
    font: FontRef<'static>,
}

impl Canvas {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: [u8; 3]) {
        if let Some(p) = rounded(x, y, w, h, r) {
            self.map.fill_path(&p, &paint(c), FillRule::Winding, Transform::from_scale(self.k, self.k), None);
        }
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let f = self.font.as_scaled(PxScale::from(size * self.k));
        text.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>() / self.k
    }

    /// `y` — середина строки.
    fn text(&mut self, x: f32, y: f32, text: &str, size: f32, [r, g, b]: [u8; 3]) {
        let scale = PxScale::from(size * self.k);
        let (ascent, descent) = {
            let f = self.font.as_scaled(scale);
            (f.ascent(), f.descent())
        };
        let mut pen = x * self.k;
        let base = y * self.k + (ascent + descent) / 2.0;
        let (w, h) = (self.map.width() as i32, self.map.height() as i32);
        for c in text.chars() {
            let id = self.font.glyph_id(c);
            let glyph = id.with_scale_and_position(scale, ab_glyph::point(pen, base));
            pen += self.font.as_scaled(scale).h_advance(id);
            let Some(outline) = self.font.outline_glyph(glyph) else { continue };
            let bounds = outline.px_bounds();
            let pixels = self.map.pixels_mut();
            outline.draw(|gx, gy, cover| {
                let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                let p = &mut pixels[(py * w + px) as usize];
                let a = cover.clamp(0.0, 1.0);
                let mix = |new: u8, old: u8| (new as f32 * a + old as f32 * (1.0 - a)).round() as u8;
                let alpha = mix(255, p.alpha());
                let ch = |new, old| mix(new, old).min(alpha);
                if let Some(q) =
                    PremultipliedColorU8::from_rgba(ch(r, p.red()), ch(g, p.green()), ch(b, p.blue()), alpha)
                {
                    *p = q;
                }
            });
        }
    }

    fn right(&mut self, x: f32, y: f32, text: &str, size: f32, c: [u8; 3]) {
        let w = self.width(text, size);
        self.text(x - w, y, text, size, c);
    }
}

/// Плашка с премультиплицированными RGBA. `k` — масштаб экрана.
pub fn osd(notice: &Notice, k: f32) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((OSD_W as f32 * k).round() as u32, (OSD_H as f32 * k).round() as u32);
    let map = Pixmap::new(w.max(1), h.max(1)).expect("размер плашки");
    let mut c = Canvas { map, k, font: FontRef::try_from_slice(FONT).expect("шрифт") };
    let (fw, fh) = (OSD_W as f32, OSD_H as f32);
    c.rect(0.0, 0.0, fw, fh, 18.0, LINE);
    c.rect(1.0, 1.0, fw - 2.0, fh - 2.0, 17.0, BG);
    let (left, right) = (22.0, fw - 22.0);
    match notice {
        Notice::Balance(v) => {
            let (game, chat) = mix::levels(*v);
            let bright = |on: bool| if on { TEXT } else { DIM };
            c.text(left, 27.0, tr("Игра", "Game", "Joc"), 17.0, bright(game >= chat));
            c.right(right, 27.0, tr("Чат", "Chat", "Chat"), 17.0, bright(chat >= game));
            let y = 55.0;
            let span = right - left;
            let x = left + span * *v as f32 / BALANCE_MAX as f32;
            let mid = left + span / 2.0;
            c.rect(left, y - 3.0, span, 6.0, 3.0, LINE);
            c.rect(x.min(mid), y - 3.0, (x - mid).abs().max(0.1), 6.0, 3.0, ACCENT);
            c.rect(mid - 1.0, y - 7.0, 2.0, 14.0, 1.0, DIM);
            c.rect(x - 8.0, y - 8.0, 16.0, 16.0, 8.0, TEXT);
            let percent = |v: f32| format!("{}%", (v * 100.0).round());
            c.text(left, 77.0, &percent(game), 12.0, DIM);
            c.right(right, 77.0, &percent(chat), 12.0, DIM);
        }
        other => {
            let (title, value, color) = match other {
                Notice::Anc(a) => {
                    let title = tr("Шум вокруг", "Surroundings", "Zgomot exterior");
                    let value = match a.mode {
                        AncMode::On => format!("{} {}/4", anc_name(a.mode), a.level),
                        _ => anc_name(a.mode).to_string(),
                    };
                    (title, value, ACCENT)
                }
                Notice::Mic { muted: true } => (
                    tr("Микрофон", "Microphone", "Microfon"),
                    tr("Выключен", "Muted", "Oprit").into(),
                    [0xE5, 0x48, 0x4D],
                ),
                Notice::Mic { muted: false } => {
                    (tr("Микрофон", "Microphone", "Microfon"), tr("Включён", "On", "Pornit").into(), ACCENT)
                }
                Notice::Slot(name) => (tr("Эквалайзер", "Equalizer", "Egalizator"), name.clone(), ACCENT),
                Notice::Battery(v) => (
                    tr("Наушники садятся", "Headset battery is low", "Bateria căștilor e slabă"),
                    format!("{v}%"),
                    [0xE5, 0x48, 0x4D],
                ),
                Notice::Balance(_) => unreachable!(),
            };
            c.rect(left, 26.0, 4.0, 40.0, 2.0, color);
            c.text(left + 18.0, 33.0, title, 13.0, DIM);
            c.text(left + 18.0, 58.0, &value, 20.0, TEXT);
        }
    }
    (w, h, c.map.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osd_fits_every_message_and_has_round_corners() {
        let long = Notice::Battery(100);
        for n in [Notice::Balance(0), Notice::Balance(20), Notice::Mic { muted: true }, long] {
            let (w, h, data) = osd(&n, 1.5);
            assert_eq!(data.len(), (w * h * 4) as usize);
            assert_eq!(data[3], 0, "угол прозрачный");
            assert!(data.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        }
    }

    #[test]
    fn icon_shows_the_charge() {
        assert_eq!(icon(32, None).len(), 32 * 32 * 4);
        assert_ne!(icon(32, Some(20)), icon(32, Some(90)));
    }
}

#[cfg(test)]
mod export {
    /// `cargo test export_images -- --ignored`: значок программы и плашка для README.
    #[test]
    #[ignore]
    fn export_images() {
        for size in [16u32, 24, 32, 48, 64, 128, 256] {
            let data = super::icon(size, Some(100));
            std::fs::write(format!("/tmp/icon-{size}.rgba"), data).unwrap();
        }
        let (w, h, data) = super::osd(&super::Notice::Balance(6), 2.0);
        std::fs::write("/tmp/osd.rgba", data).unwrap();
        println!("{w}x{h}");
    }
}
